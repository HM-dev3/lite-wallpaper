use crate::canvas::Canvas;
use crate::layout::{
    self, Pane, Rect, Scene, BTN_DESKTOP_TAB_EXPLORER, BTN_DESKTOP_TAB_PANELS,
    BTN_DESKTOP_TAB_WHEEL, BTN_EXP_DRIVE_BASE, BTN_EXP_GLASS_ADD, BTN_EXP_GLASS_BACKDROP_BASE,
    BTN_EXP_GLASS_DEL, BTN_EXP_ICON_BASE, BTN_EXP_RESTORE,
    BTN_FOOTER_AUTO_OPT, BTN_GUIDE, BTN_IMPORT_FOLDER, BTN_LS_CHOOSE_WALLPAPER,
    BTN_LS_SOURCE_CURRENT, BTN_PNL_RESTORE, BTN_PNL_TILE_BASE,
    BTN_PREFS_TAB_ABOUT, BTN_PREFS_TAB_AUTOMATION, BTN_PREFS_TAB_GENERAL,
    BTN_PREF_PROF_ADAPTIVE, BTN_PREF_PROF_CINEMA, BTN_PREF_PROF_ECO, BTN_CURSOR_BROWSE,
    BTN_CURSOR_PACK_CUSTOM, BTN_CURSOR_PACK_NATIVE, BTN_REMOVE_DUPLICATES,
    BTN_STUDIO_THEME_DARK, BTN_STUDIO_THEME_LIGHT, BTN_TB_COMBINE_BASE,
    BTN_TB_SUBTAB_STYLE, BTN_TB_SUBTAB_TWEAKS, BTN_TOPBAR_HOTKEY,
    BTN_TOPBAR_HOTKEY_CLEAR, BTN_TOPBAR_MOVEPOS_BASE, BTN_TOPBAR_NOTIF_MODE_BASE,
    BTN_TOPBAR_POS_BASE, BTN_TOPBAR_POS_RESET,
    BTN_TOPBAR_PREVIEW_MODE, BTN_TOPBAR_SUBTAB_BEHAVIOR, BTN_TOPBAR_SUBTAB_STYLE,
    BTN_TOPBAR_TRIGGER_BASE, BTN_WGT_ADD_HTML, CHK_EXP_COMPACT_TABS, CHK_EXP_DIVIDERS,
    CHK_EXP_ENABLED,
    CHK_EXP_SCROLL, CHK_PNL_CC, CHK_PNL_ENABLED, CHK_PNL_HIDE_FOCUS, CHK_PNL_HIDE_PIPS,
    CHK_PNL_HIDE_SCROLL, CHK_PNL_NOTIFS, CHK_PNL_TOASTS, CHK_REPLACE_UNCOMPRESSED,
    CHK_SM_POWER_BUTTONS, CHK_TB_DOCK_ANIM, CHK_TB_HIDE_BELL, CHK_TB_HIDE_CHEVRON,
    CHK_TB_HIDE_CLOCK, CHK_TB_HIDE_DESKTOP, CHK_TB_HIDE_INPUT,
    CHK_TOPBAR_DOWNLOADS, CHK_TOPBAR_FOCUS, CHK_TOPBAR_LIVE_CALLS, CHK_TOPBAR_REACTIVE_EYES,
    CHK_WGT_AUTO_SNAP,
    DESKTOP_TAB_CURSORS, DESKTOP_TAB_EXPLORER, DESKTOP_TAB_LOCK_SCREEN, DESKTOP_TAB_SHELL_PANELS,
    DESKTOP_TAB_START_MENU, DESKTOP_TAB_STATS, DESKTOP_TAB_TASKBAR, DESKTOP_TAB_TASKBAR_TWEAKS,
    DESKTOP_TAB_TOP_BAR,
    DESKTOP_TAB_TOP_BAR_BEHAVIOR, DESKTOP_TAB_WHEEL, EDT_EXP_GLASS_EXE, EDT_TOPBAR_HIDE_APPS,
    EDT_TOPBAR_MOVE_APPS,
    INSPECTOR_TAB_PLAYBACK, LBL_CURSOR_TEXT_SIZE, LBL_EXP_BLUR, LBL_EXP_GLASS_OPACITY,
    LBL_EXP_OPACITY, LBL_EXP_RADIUS,
    LBL_EXP_STATUS,
    LBL_PNL_BLUR,
    LBL_PNL_OPACITY, LBL_PNL_RADIUS, LBL_PNL_STATUS, LBL_TB_DOCK_SCALE, LBL_TB_HEIGHT,
    LBL_TB_ICON_SCALE, LBL_TB_OVERFLOW_COLS, LBL_TB_TRAY_SPACE, LBL_TOPBAR_APPS_TIP, LBL_TOPBAR_DELAY,
    LBL_TOPBAR_POS_HINT, LIBRARY_ROW_HEIGHT, LST_EXP_GLASS_APPS, PAGE_DESKTOP, PAGE_PREFERENCES,
    PLAYLIST_ROW_HEIGHT,
    PREFS_TAB_ABOUT, PREFS_TAB_AUTOMATION, PREFS_TAB_GENERAL, SLD_CURSOR_TEXT_SIZE, SLD_EXP_BLUR,
    SLD_EXP_GLASS_OPACITY, SLD_EXP_OPACITY,
    SLD_EXP_RADIUS,
    SLD_PNL_BLUR, SLD_PNL_OPACITY, SLD_PNL_RADIUS, SLD_TB_DOCK_SCALE, SLD_TB_HEIGHT,
    SLD_TB_ICON_SCALE, SLD_TB_OVERFLOW_COLS, SLD_TB_TRAY_SPACE, SLD_TOPBAR_DELAY, SNOW_BUTTON,
    SOCIAL_BUTTON_BASE, SUPPORT_BUTTON, UPDATE_BUTTON, WALLPAPER_SOURCE_BASE, WHEEL_BUTTON,
    WGT_ACTIVE_ROW_HEIGHT, WGT_CATALOG_ROW_HEIGHT, YT_HELP_BUTTON,
};
use crate::library::{Library, LIMIT};
use crate::media_jobs;
use crate::render::{self, Component, View};
use crate::snow::SnowField;
use crate::social_links::{
    SocialLinks, WallpaperSources, DISCORD_COMMUNITY_LINK, SUPPORT_LINK, YOUTUBE_CHANNEL_LINK,
};
use litewall_core::build;
use litewall_core::config::{Command, Config, OutputAssignment};
use litewall_core::json::Json;
use litewall_core::optimizer::{
    auto_optimizes_on_apply_with_pref, deduplicate_optimized_entries,
    optimizer_actions as compute_optimizer_actions, original_of_automatic_copy,
    unlink_prepared_copy, OptimizerActions, KEEP_ORIGINAL,
};
use litewall_core::setup::{should_show_setup_recommendations, SetupRecommendations};
use litewall_core::output_selection::{resolve_target, PRIMARY_TARGET};
use litewall_core::output_topology::OutputMapping;
use litewall_core::playlist::{Playlist, PLAYLIST_ITEM_LIMIT, PLAYLIST_ROTATION_MODES};
use litewall_core::radial::{
    self, parse_trigger_binding, MouseTriggerButton, RadialItem, RadialSettings, TriggerBinding,
    MAX_RADIAL_ITEMS,
};
use litewall_core::settings::{
    format_pause_apps_csv, parse_hotkey_binding, parse_pause_apps_csv, performance_preset,
    sync_global_behavior, PlaybackSettings,
};
use litewall_core::explorer::{
    CustomGlassAppRule, ExplorerSettings, EXPLORER_DRIVE_SHAPES, EXPLORER_ICON_STYLES,
    GLASS_APP_BACKDROPS, MAX_CUSTOM_GLASS_APPS,
};
use litewall_core::shell_panels::{ShellPanelsSettings, SHELL_PANEL_TILE_SHAPES};
use litewall_core::start_menu::{StartMenuSettings, START_MENU_SIZES, START_MENU_THEMES};
use litewall_core::status::{format_control_error, output_status};
use litewall_core::lock_screen::{
    LockScreenSettings, LOCK_CLOCK_STYLES, LOCK_IDLE_OPTIONS, LOCK_WIDGET_SURFACES,
};
use litewall_core::cursor::{CursorSettings, CURSOR_COLOR_PRESETS, CURSOR_PACKS};
use litewall_core::taskbar::{
    TaskbarSettings, TASKBAR_COMBINE_MODES, UI_TASKBAR_STYLES,
};
use litewall_core::top_bar::{
    format_top_bar_apps, parse_top_bar_apps, TopBarSettings, TOP_BAR_GLOW_THEMES, TOP_BAR_MASCOTS,
    TOP_BAR_MODES, TOP_BAR_NOTIF_MODES, TOP_BAR_POSITIONS, TOP_BAR_SCALES, TOP_BAR_SURFACES,
    TOP_BAR_TRIGGERS,
};
use litewall_core::web_wallpaper::{
    parse_wallpaper_engine_project, parse_web_source, WallpaperEngineImportKind,
};
use litewall_core::taskbar_hud::{
    TaskbarHudSettings, CPU_UNITS, GPU_UNITS, HUD_ACCENT_THEMES, HUD_STYLE_PRESETS, NET_UNITS,
    RAM_UNITS, REFRESH_RATES, SSD_UNITS,
};
use litewall_core::widgets::{
    find_catalog, snap_position, WidgetInstance, WidgetPresetStore, WidgetsSettings, MAX_WIDGETS,
    WIDGET_ACCENT_PRESETS, WIDGET_CATALOG, WIDGET_SNAP_PRESETS, WIDGET_TEXT_MODES,
    WIDGET_VISIBILITY_RULES,
};
use litewall_core::updates::UpdateInfo;
use litewall_core::{Error, Result};
use litewall_win::fileio;
use litewall_win::imaging::Still;
use litewall_win::ipc::{local_identity, send_command, status_timeout};
use litewall_win::startup_task;
use litewall_win::strings::to_wide;
use litewall_win::widgets::render_widget_preview_still;
use litewall_win::{imaging, paths, updates};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EndPaint, FillRect,
    GetMonitorInfoW, InvalidateRect, MonitorFromWindow, ScreenToClient, SelectObject, UpdateWindow,
    BITMAPINFO, BI_RGB, DIB_RGB_COLORS, HBRUSH, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    PAINTSTRUCT,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{IAccessible, LresultFromObject, NotifyWinEvent};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NODEREFERENCELINKS,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use litewall_win::dpi::{adjust_window_rect_ex_for_dpi, dpi_for_window};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LCONTROL, VK_LEFT, VK_LMENU,
    VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN,
    VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, FileOpenDialog, IFileOpenDialog, ShellExecuteW,
    FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST,
    FOS_PICKFOLDERS, HDROP, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::{core::BOOL, Win32::Foundation::COLORREF};

#[path = "app_accessibility.rs"]
mod accessibility;

const COMPLETED_MESSAGE: u32 = WM_APP + 40;
const PROGRESS_MESSAGE: u32 = WM_APP + 41;
const STILL_MESSAGE: u32 = WM_APP + 42;
const UI_REFRESH_MESSAGE: u32 = WM_APP + 43;
const WM_MOUSELEAVE: u32 = 0x02A3;
const LAYOUT_MESSAGE: u32 = WM_APP + 44;
const UPDATE_MESSAGE: u32 = WM_APP + 45;
const WEB_MODAL_PREVIEW_MSG: u32 = WM_APP + 46;
const UPDATE_DL_PROGRESS_MSG: u32 = WM_APP + 47;
const UPDATE_DL_DONE_MSG: u32 = WM_APP + 48;

type WebModalPreviewResult = (u64, String, String, String, Option<Arc<Still>>);
const TIMER_UPDATE_GLOW: usize = 4;
const TIMER_DESKTOP_DEBOUNCE: usize = 5;
const TIMER_WELCOME_COUNTDOWN: usize = 6;
const TIMER_SNOW: usize = 7;
const WELCOME_LOCK_MS: u64 = 2000;

const BROWSE: i32 = 100;
const APPLY: i32 = 101;
const PAUSE_BUTTON: i32 = 102;
const STOP_BUTTON: i32 = 103;
const OUTPUT_COMBO: i32 = 104;
const STATUS_TITLE: i32 = 108;
const STATUS_DETAIL: i32 = 109;
const LIBRARY_LIST: i32 = 110;
const REMOVE_ITEM: i32 = 111;
const FULLSCREEN_COMBO: i32 = 114;
const FOCUS_COMBO: i32 = 115;
const COVERED_COMBO: i32 = 116;
const POWER_COMBO: i32 = 117;
const VISUAL_BRIGHTNESS: i32 = 130;
const VISUAL_CONTRAST: i32 = 131;
const VISUAL_SATURATION: i32 = 132;
const VISUAL_HUE: i32 = 133;
const VISUAL_SHARPNESS: i32 = 134;
const VISUAL_RESET: i32 = 135;
const SEARCH_BOX: i32 = 140;
const SORT_COMBO: i32 = 141;
const FAVORITE_BUTTON: i32 = 142;
const PIN_BUTTON: i32 = 143;
const LIBRARY_UP: i32 = 144;
const LIBRARY_DOWN: i32 = 145;
const PRESET_COMBO: i32 = 146;
const STARTUP_BUTTON: i32 = 147;
const PLAYLIST_COMBO: i32 = 148;
const PLAYLIST_NAME: i32 = 149;
const PLAYLIST_CREATE: i32 = 150;
const PLAYLIST_RENAME: i32 = 151;
const PLAYLIST_DELETE: i32 = 152;
const PLAYLIST_ITEMS: i32 = 153;
const PLAYLIST_ADD: i32 = 154;
const PLAYLIST_REMOVE: i32 = 155;
const PLAYLIST_UP: i32 = 156;
const PLAYLIST_DOWN: i32 = 157;
const PLAYLIST_INTERVAL: i32 = 158;
const PLAYLIST_SAVE: i32 = 159;
const PLAYLIST_SHUFFLE: i32 = 160;
const PLAYLIST_LOOP: i32 = 161;
const PLAYLIST_START: i32 = 162;
const PLAYLIST_PREVIOUS: i32 = 163;
const PLAYLIST_NEXT: i32 = 164;
const OPTIMIZE_BUTTON: i32 = 165;
const CONVERT_BUTTON: i32 = 166;
const OPTIMIZATION_INFO: i32 = 168;
const CANCEL_CONVERSION: i32 = 170;
const PLAY_ORIGINAL: i32 = 171;
const PLAY_PREPARED: i32 = 172;
const REMOVE_PREPARED: i32 = 173;
const RELINK_SOURCE: i32 = 174;
const REFRESH_STATUS: i32 = 175;
const TAB_WALLPAPER: i32 = 180;
const TAB_PLAYLISTS: i32 = 181;
const TAB_TOOLS: i32 = 182;
const TAB_DESKTOP: i32 = 183;
const TAB_WIDGETS: i32 = 184;
const OPTIMIZER_PRESET: i32 = 190;
const AUTO_OPTIMIZE_TOGGLE: i32 = 191;
const FILTER_ALL: i32 = 196;
const FILTER_FAVORITES: i32 = 197;
const FILTER_PINNED: i32 = 198;
const FIT_FILL: i32 = 245;
const FIT_FIT: i32 = 246;
const FIT_STRETCH: i32 = 247;
const SPEED_SLIDER: i32 = 248;
const SPEED_VALUE: i32 = 249;
const FIT_CENTER: i32 = 254;
const ROT_0: i32 = 600;
const ROT_90: i32 = 601;
const ROT_180: i32 = 602;
const ROT_270: i32 = 603;
const MONITOR_MODE_COMBO: i32 = 255;
const FPS_CAP_NATIVE: i32 = 256;
const FPS_CAP_30: i32 = 257;
const FPS_CAP_60: i32 = 258;
const FPS_CAP_120: i32 = 259;
const AUDIO_MUTE: i32 = 260;
const AUDIO_VOLUME: i32 = 261;
const AUDIO_VOLUME_VAL: i32 = 262;
const AUDIO_AUTO_OTHER: i32 = 263;
const AUDIO_AUTO_FS: i32 = 264;
const INSPECTOR_PLAYBACK: i32 = 270;
const INSPECTOR_ADJUST: i32 = 271;
const SPEED_RESET: i32 = 272;
const TRANSITION_OFF: i32 = 273;
const TRANSITION_300: i32 = 274;
const TRANSITION_500: i32 = 275;
const TRANSITION_1000: i32 = 276;
const HOTKEYS_TOGGLE: i32 = 280;
const PAUSE_APPS_CYCLE: i32 = 281;
const AUTO_SWITCH_MODE: i32 = 282;
const SET_DAY_WALLPAPER: i32 = 283;
const SET_NIGHT_WALLPAPER: i32 = 284;
const AUTO_SWITCH_HOURS: i32 = 285;
const HOTKEY_SCHEME_COMBO: i32 = 286;
const PAUSE_APPS_EDIT: i32 = 287;
const PAUSE_APPS_SAVE: i32 = 288;
const AUTO_SWITCH_NIGHT_HOUR: i32 = 289;
const CLEAR_DAY_WALLPAPER: i32 = 290;
const CLEAR_NIGHT_WALLPAPER: i32 = 291;

const BTN_TB_STYLE_ISLANDS: i32 = 620;
const BTN_TB_STYLE_SHELF: i32 = 621;
const BTN_TB_STYLE_NOTCH: i32 = 622;
const LBL_TB_RIM: i32 = 624;
const SLD_TB_RIM: i32 = 625;
const CHK_TB_ADAPTIVE_FROST: i32 = 626;
const CHK_TB_COMPACT: i32 = 627;
const BTN_SM_STYLE_FLOATING: i32 = 628;
const BTN_SM_STYLE_FRAME: i32 = 629;
const BTN_SM_STYLE_OBSIDIAN: i32 = 630;
const LBL_SM_FLOAT_GAP: i32 = 631;
const SLD_SM_FLOAT_GAP: i32 = 632;
const BTN_SM_MINIMAL_PRESET: i32 = 633;

const BTN_DESKTOP_TAB_TOP_BAR: i32 = 640;
const CHK_TOPBAR_ENABLED: i32 = 641;
const BTN_TOPBAR_RESTORE: i32 = 642;
const LBL_TOPBAR_STATUS: i32 = 643;
const BTN_TOPBAR_MODE_BASE: i32 = 644;
const BTN_TOPBAR_SURFACE_BASE: i32 = 647;
const LBL_TOPBAR_OPACITY: i32 = 651;
const SLD_TOPBAR_OPACITY: i32 = 652;
const CHK_TOPBAR_MEDIA: i32 = 653;
const CHK_TOPBAR_MEDIA_PLAYING: i32 = 654;
const CHK_TOPBAR_BRIGHTNESS: i32 = 655;
const CHK_TOPBAR_VOLUME: i32 = 656;
const CHK_TOPBAR_CLOCK: i32 = 657;
const CHK_TOPBAR_CLOCK_24H: i32 = 815;
const CHK_TOPBAR_BATTERY: i32 = 658;
const CHK_TOPBAR_NOTIFS: i32 = 659;
const CHK_TOPBAR_QUICK: i32 = 660;
const CHK_TOPBAR_ALL_MONS: i32 = 661;
const LBL_TOPBAR_HEIGHT: i32 = 662;
const SLD_TOPBAR_HEIGHT: i32 = 663;
const CHK_TOPBAR_HIDE_FS: i32 = 664;

const BTN_ADD_WEB_URL: i32 = 671;
const BTN_DESKTOP_TAB_LOCK_SCREEN: i32 = 672;
const CHK_LS_SYNC_OS: i32 = 673;
const BTN_LS_SYNC_NOW: i32 = 674;
const LBL_LS_STATUS: i32 = 675;
const CHK_LS_LIVE_STANDBY: i32 = 676;
const BTN_LS_PREVIEW_NOW: i32 = 677;
const CHK_LS_LOCK_ON_WAKE: i32 = 678;
const CHK_LS_ALL_MONITORS: i32 = 679;
const CHK_LS_CLOCK: i32 = 680;
const CHK_LS_DATE: i32 = 681;
const CMB_LS_IDLE: i32 = 682;
const CHK_LS_WEATHER: i32 = 683;
const CHK_LS_MEDIA: i32 = 684;
const CHK_LS_BATTERY: i32 = 685;
const CHK_LS_CLOCK_24H: i32 = 686;
const CHK_LS_SCREENSAVER: i32 = 687;
const BTN_LS_RESET: i32 = 688;
const CMB_LS_CLOCK_STYLE: i32 = 689;
const CMB_LS_SURFACE: i32 = 690;
const CHK_LS_NATIVE_LIVE: i32 = 810;
const BTN_LS_SERVICE_ACTION: i32 = 811;
const CHK_LS_FAST_BOOT: i32 = 812;
const CHK_LS_PAUSE_ON_PIN: i32 = 813;

const BTN_DESKTOP_TAB_CURSORS: i32 = 700;
const CHK_CURSOR_ENABLED: i32 = 701;
const BTN_CURSOR_RESTORE: i32 = 702;
const LBL_CURSOR_STATUS: i32 = 703;
const BTN_CURSOR_PACK_BASE: i32 = 704;
const LBL_CURSOR_SIZE: i32 = 714;
const SLD_CURSOR_SIZE: i32 = 715;
const BTN_CURSOR_COLOR_BASE: i32 = 718;
const CHK_CURSOR_RIPPLE: i32 = 731;
const CHK_CURSOR_TRAIL: i32 = 732;

const BTN_TOPBAR_SURFACE_FRAME: i32 = 734;
const BTN_TOPBAR_MASCOT_BASE: i32 = 735;
const BTN_TOPBAR_SCALE_BASE: i32 = 739;
const BTN_TOPBAR_GLOW_BASE: i32 = 743;
const CHK_TOPBAR_SHELF: i32 = 751;
const CHK_TOPBAR_MINIMAL: i32 = 752;
const BTN_TOPBAR_MODE_SPLIT: i32 = 780;
const BTN_TOPBAR_MODE_ORB: i32 = 781;
const TOPBAR_MODE_IDS: [i32; 5] = [
    BTN_TOPBAR_MODE_BASE,
    BTN_TOPBAR_MODE_BASE + 1,
    BTN_TOPBAR_MODE_SPLIT,
    BTN_TOPBAR_MODE_ORB,
    BTN_TOPBAR_MODE_BASE + 2,
];
const TOPBAR_SURFACE_IDS: [i32; 5] = [
    BTN_TOPBAR_SURFACE_BASE,
    BTN_TOPBAR_SURFACE_BASE + 1,
    BTN_TOPBAR_SURFACE_BASE + 2,
    BTN_TOPBAR_SURFACE_BASE + 3,
    BTN_TOPBAR_SURFACE_FRAME,
];

const BTN_HUD_STYLE_BASE: i32 = 753;
const BTN_HUD_THEME_BASE: i32 = 756;
const CHK_HUD_CLOCK: i32 = 759;
const CHK_HUD_BATTERY: i32 = 760;

fn tb_style_btn_id(idx: usize) -> i32 {
    if idx < 3 {
        BTN_TB_STYLE_BASE + idx as i32
    } else {
        BTN_TB_STYLE_ISLANDS + (idx - 3) as i32
    }
}

fn tb_style_index(id: i32) -> Option<usize> {
    if (BTN_TB_STYLE_BASE..BTN_TB_STYLE_BASE + 3).contains(&id) {
        Some((id - BTN_TB_STYLE_BASE) as usize)
    } else if (BTN_TB_STYLE_ISLANDS..=BTN_TB_STYLE_NOTCH).contains(&id) {
        Some(3 + (id - BTN_TB_STYLE_ISLANDS) as usize)
    } else {
        None
    }
}

fn sm_style_btn_id(idx: usize) -> i32 {
    if idx < 3 {
        BTN_SM_STYLE_BASE + idx as i32
    } else {
        BTN_SM_STYLE_FLOATING + (idx - 3) as i32
    }
}

fn sm_style_index(id: i32) -> Option<usize> {
    if (BTN_SM_STYLE_BASE..BTN_SM_STYLE_BASE + 3).contains(&id) {
        Some((id - BTN_SM_STYLE_BASE) as usize)
    } else if (BTN_SM_STYLE_FLOATING..=BTN_SM_STYLE_OBSIDIAN).contains(&id) {
        Some(3 + (id - BTN_SM_STYLE_FLOATING) as usize)
    } else {
        None
    }
}

const CHK_TB_ENABLED: i32 = 400;
const BTN_TB_RESTORE: i32 = 401;
const BTN_TB_STYLE_BASE: i32 = 402;
const LBL_TB_OPACITY: i32 = 407;
const SLD_TB_OPACITY: i32 = 408;
const CHK_TB_FLOATING: i32 = 416;
const CHK_TB_HIDE_BORDER: i32 = 417;
const LBL_TB_STATUS: i32 = 419;
const CHK_TB_MAXIMIZED: i32 = 420;
const LBL_TB_RADIUS: i32 = 422;
const SLD_TB_RADIUS: i32 = 423;

const CHK_RADIAL_ENABLED: i32 = 430;
const BTN_RADIAL_OPEN: i32 = 431;
const BTN_RADIAL_MODE_BASE: i32 = 432;
const CHK_RADIAL_FLICK: i32 = 435;
const CHK_RADIAL_FLOATING_BTN: i32 = 436;
const CMB_RADIAL_ANIM: i32 = 437;
const LBL_RADIAL_RADIUS: i32 = 438;
const SLD_RADIAL_RADIUS: i32 = 439;
const RADIAL_ITEMS_LIST: i32 = 440;
const BTN_RADIAL_ADD_APP: i32 = 441;
const BTN_RADIAL_ADD_FOLDER: i32 = 442;
const BTN_RADIAL_ADD_PRESET: i32 = 443;
const BTN_RADIAL_ITEM_UP: i32 = 444;
const BTN_RADIAL_ITEM_REMOVE: i32 = 445;
const LBL_RADIAL_STATUS: i32 = 446;
const BTN_RADIAL_TRIGGER: i32 = 447;
const LBL_RADIAL_DWELL: i32 = 448;
const SLD_RADIAL_DWELL: i32 = 449;
const BTN_RADIAL_RESET: i32 = 450;
const LBL_RADIAL_TIP: i32 = 451;
const CHK_RADIAL_HIDE_OVERLAP: i32 = 452;
const CHK_RADIAL_HIDE_FULLSCREEN: i32 = 453;

const BTN_DESKTOP_TAB_TB: i32 = 460;
const BTN_DESKTOP_TAB_SM: i32 = 461;
const CHK_SM_ENABLED: i32 = 462;
const BTN_SM_RESTORE: i32 = 463;
const LBL_SM_STATUS: i32 = 464;
const BTN_SM_STYLE_BASE: i32 = 465;
const LBL_SM_OPACITY: i32 = 468;
const SLD_SM_OPACITY: i32 = 469;
const BTN_SM_SIZE_BASE: i32 = 470;
const CHK_SM_HIDE_REC: i32 = 473;
const CHK_SM_HIDE_ALL: i32 = 474;
const CHK_SM_HIDE_SEARCH: i32 = 475;
const CHK_SM_HIDE_FOOTER: i32 = 476;
const LBL_SM_RADIUS: i32 = 477;
const SLD_SM_RADIUS: i32 = 478;

const BTN_DESKTOP_TAB_STATS: i32 = 480;
const CHK_HUD_ENABLED: i32 = 481;
const BTN_HUD_RESET: i32 = 482;
const LBL_HUD_STATUS: i32 = 483;
const CHK_HUD_CPU: i32 = 484;
const CHK_HUD_RAM: i32 = 485;
const CHK_HUD_GPU: i32 = 486;
const CHK_HUD_NET: i32 = 487;
const CHK_HUD_SSD: i32 = 488;
const CMB_HUD_CPU_UNIT: i32 = 489;
const CMB_HUD_RAM_UNIT: i32 = 490;
const CMB_HUD_GPU_UNIT: i32 = 491;
const CMB_HUD_NET_UNIT: i32 = 492;
const CMB_HUD_SSD_UNIT: i32 = 493;
const CMB_HUD_SSD_DRIVE: i32 = 761;
const BTN_HUD_RATE_BASE: i32 = 494;
const CHK_HUD_COMPACT: i32 = 497;
const CHK_HUD_AVOID_WIDGETS: i32 = 498;
const CHK_WGT_ENABLED: i32 = 500;
const BTN_WGT_LOCK_ALL: i32 = 501;
const LBL_WGT_STATUS: i32 = 502;
const BTN_WGT_CAT_BASE: i32 = 503; // 503..=507 + 691
const BTN_WGT_CAT_FOCUS: i32 = 691;

fn wgt_cat_btn_id(idx: usize) -> i32 {
    if idx < 5 {
        BTN_WGT_CAT_BASE + idx as i32
    } else {
        BTN_WGT_CAT_FOCUS
    }
}

fn wgt_cat_index(id: i32) -> Option<i32> {
    if (BTN_WGT_CAT_BASE..BTN_WGT_CAT_BASE + 5).contains(&id) {
        Some(id - BTN_WGT_CAT_BASE)
    } else if id == BTN_WGT_CAT_FOCUS {
        Some(5)
    } else {
        None
    }
}
const LST_WGT_CATALOG: i32 = 508;
const BTN_WGT_ADD: i32 = 509;
const BTN_WGT_STARTER: i32 = 510;
const LST_WGT_ACTIVE: i32 = 511;
const BTN_WGT_TOGGLE_VIS: i32 = 512;
const BTN_WGT_REMOVE: i32 = 513;
const BTN_WGT_CLEAR_ALL: i32 = 514;
const LBL_WGT_SELECTED: i32 = 515;
const CHK_WGT_LOCK_ONE: i32 = 516;
const BTN_WGT_SNAP_CENTER: i32 = 517;
const BTN_WGT_SURF_BASE: i32 = 518; // 518..=521
const BTN_WGT_ACCENT_BASE: i32 = 522; // 522..=527
const CMB_WGT_TEXT_MODE: i32 = 528;
const CMB_WGT_SNAP: i32 = 529;
const LBL_WGT_SCALE: i32 = 530;
const SLD_WGT_SCALE: i32 = 531;
const LBL_WGT_OPACITY: i32 = 532;
const SLD_WGT_OPACITY: i32 = 533;
const LBL_WGT_PARAM: i32 = 534;
const EDT_WGT_PARAM: i32 = 535;
const BTN_WGT_PARAM_SAVE: i32 = 536;
const BTN_WGT_PARAM_BROWSE: i32 = 537;
const BTN_WGT_PARAM_RESET: i32 = 538;
const BTN_WGT_CAT_ALL: i32 = 539;
const CMB_WGT_VISIBILITY: i32 = 540;
const BTN_WGT_SAVE_PRESET: i32 = 541;
const BTN_WGT_LINK_PRESET: i32 = 542;
const BTN_PL_QUICK_MANUAL: i32 = 610;
const BTN_PL_QUICK_30M: i32 = 611;
const BTN_PL_QUICK_1H: i32 = 612;
const BTN_PL_QUICK_6H: i32 = 613;
const BTN_PL_QUICK_12H: i32 = 614;
const CMB_PLAYLIST_MODE: i32 = 615;

/// Returns the fixed pixel row height for each list control.
fn list_row_height(id: i32) -> f32 {
    match id {
        LIBRARY_LIST => LIBRARY_ROW_HEIGHT,
        LST_WGT_CATALOG => WGT_CATALOG_ROW_HEIGHT,
        LST_WGT_ACTIVE => WGT_ACTIVE_ROW_HEIGHT,
        _ => PLAYLIST_ROW_HEIGHT,
    }
}

const WGT_CATEGORIES: &[(&str, &str)] = &[
    ("clocks", "Clocks"),
    ("nothing", "Nothing"),
    ("glass", "Glass"),
    ("audio", "Audio"),
    ("system", "System"),
    ("productivity", "Focus"),
];

const WGT_UI_SURFACES: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("glass", "Glass"),
    ("nothing", "Nothing"),
    ("clear", "Clear"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Label,
    Button,
    Edit,
    Combo,
    Slider,
    List,
}

#[derive(Clone)]
struct Widget {
    id: i32,
    kind: Kind,
    text: String,
    hint: String,
    name: String,
    items: Vec<String>,
    selected: i32,
    top: i32,
    value: i32,
    low: i32,
    high: i32,
    limit: usize,
    enabled: bool,
    visible: bool,
    select_all: bool,
    rect: Rect,
    pane: Pane,
}

impl Widget {
    fn new(id: i32, kind: Kind, text: &str) -> Self {
        Self {
            id,
            kind,
            text: text.into(),
            hint: String::new(),
            name: text.into(),
            items: Vec::new(),
            selected: -1,
            top: 0,
            value: 0,
            low: 0,
            high: 100,
            limit: 512,
            enabled: true,
            visible: false,
            select_all: false,
            rect: Rect::default(),
            pane: Pane::Shell,
        }
    }
}

struct JobResult {
    action: String,
    error: String,
    preview: Json,
    repair_preview: Json,
    prepared_preview: Json,
    applied_path: String,
    applied_source_path: String,
    reply: Json,
    plan: Json,
    outputs: Vec<OutputMapping>,
    mapped: bool,
    startup_enabled: Option<bool>,
    stills: Vec<(String, Arc<Still>)>,
}

struct JobContext {
    path: String,
    repair_path: String,
    poster: String,
    output: String,
    identity: String,
    fit: String,
    rotation: u16,
    monitor_mode: String,
    settings: PlaybackSettings,
    metadata: Json,
    plan: Json,
    playlist_id: String,
    map: bool,
    preset: String,
    choice: String,
    fix_fit: bool,
    auto_optimize: bool,
    existing_prepared_path: String,
    existing_prepared_poster: String,
    display: Option<OutputMapping>,
    stills: Vec<(String, bool)>,
    taskbar: TaskbarSettings,
    taskbar_hud: TaskbarHudSettings,
    top_bar: TopBarSettings,
    cursor: CursorSettings,
    lock_screen: LockScreenSettings,
    start_menu: StartMenuSettings,
    shell_panels: ShellPanelsSettings,
    explorer: ExplorerSettings,
    radial: RadialSettings,
    widgets: WidgetsSettings,
    startup_target: Option<bool>,
    cancellation: Arc<AtomicBool>,
}

struct JobApartment {
    uninitialize: bool,
}

impl JobApartment {
    fn new() -> Result<Self> {
        let result = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let changed_mode = windows::core::HRESULT(0x8001_0106u32 as i32);
        if result.is_err() && result != changed_mode {
            return Err(Error::new("Background COM apartment"));
        }
        Ok(Self {
            uninitialize: result.is_ok(),
        })
    }
}

impl Drop for JobApartment {
    fn drop(&mut self) {
        if self.uninitialize {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

const WIN10_START_MENU_NOTE: &str = "Windows 11 required · Native Windows 10 Start Menu is kept";

fn start_menu_supported() -> bool {
    litewall_win::session::windows_build() >= 22000
}

fn default_start_menu_status() -> String {
    if start_menu_supported() {
        "Default Windows Start Menu".into()
    } else {
        WIN10_START_MENU_NOTE.into()
    }
}

struct App {
    window: HWND,
    dpi: u32,
    directory: PathBuf,
    identity: litewall_win::ipc::Identity,
    library: Library,
    path: String,
    relinking: String,
    relink_selection: String,
    selected_output: String,
    fit: String,
    rotation: u16,
    monitor_mode: String,
    startup_enabled: bool,
    selection_error: String,
    current_asset: String,
    preview: Json,
    optimization: Json,
    optimizer_choice: String,
    outputs: Vec<OutputMapping>,
    library_view: Vec<usize>,
    playlists: Vec<Playlist>,
    drafts: BTreeMap<String, OutputAssignment>,
    settings: PlaybackSettings,
    running: bool,
    paused_now: bool,
    playback_active: bool,
    busy: bool,
    active_job: String,
    pending_action: String,
    closing: bool,
    close_requested: bool,
    initialized: bool,
    mapping_dirty: bool,
    still_dirty: bool,
    live_pending: bool,
    tb_pending: bool,
    top_bar_pending: bool,
    cursor_pending: bool,
    sm_pending: bool,
    panels_pending: bool,
    explorer_pending: bool,
    radial_pending: bool,
    widgets_pending: bool,
    queued_taskbar_action: Option<&'static str>,
    queued_top_bar_action: Option<&'static str>,
    queued_cursor_action: Option<&'static str>,
    queued_lock_screen_action: Option<&'static str>,
    queued_hud_action: Option<&'static str>,
    queued_start_menu_action: Option<&'static str>,
    queued_shell_panels_action: Option<&'static str>,
    queued_explorer_action: Option<&'static str>,
    queued_radial_action: Option<&'static str>,
    queued_widgets_action: Option<&'static str>,
    queued_startup_target: Option<bool>,
    queued_status: bool,
    pending_startup_target: Option<bool>,
    last_ui_refresh_poll: Option<Instant>,
    conversion_serial: u32,
    cancel: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
    result: Arc<Mutex<Option<JobResult>>>,
    canvas: Canvas,
    scene: Scene,
    controls: BTreeMap<i32, Widget>,
    center_scroll: [i32; 5],
    right_scroll: [i32; 5],
    taskbar: TaskbarSettings,
    taskbar_hud: TaskbarHudSettings,
    top_bar: TopBarSettings,
    cursor: CursorSettings,
    lock_screen: LockScreenSettings,
    start_menu: StartMenuSettings,
    shell_panels: ShellPanelsSettings,
    explorer: ExplorerSettings,
    radial: RadialSettings,
    widgets: WidgetsSettings,
    taskbar_status_text: String,
    top_bar_status_text: String,
    cursor_status_text: String,
    lock_screen_status_text: String,
    native_lock_service_installed: bool,
    native_lock_service_running: bool,
    native_lock_crash_guard_tripped: bool,
    native_lock_inject_blocked: bool,
    taskbar_hud_status_text: String,
    hud_drive_choices: Vec<String>,
    start_menu_status_text: String,
    shell_panels_status_text: String,
    explorer_status_text: String,
    exp_glass_backdrop: String,
    exp_glass_opacity: u8,
    radial_status_text: String,
    widgets_status_text: String,
    recording_radial_trigger: bool,
    recording_top_bar_hotkey: bool,
    wgt_category_filter: i32,
    wgt_catalog_view: Vec<usize>,
    wgt_loaded_uid: String,
    wgt_inspect_catalog: bool,
    wgt_thumbs: BTreeMap<&'static str, Arc<Still>>,
    wgt_preview_key: String,
    wgt_preview_still: Option<Arc<Still>>,
    wgt_preview_summary: String,
    page: i32,
    inspector_tab: i32,
    desktop_tab: i32,
    prefs_tab: i32,
    top_bar_preview_expanded: bool,
    ls_custom_preview: Option<Arc<Still>>,
    radial_icon_cache: std::collections::HashMap<String, Option<Arc<Still>>>,
    shell_preview_icons: Vec<(String, Option<Arc<Still>>)>,
    shell_preview_loaded: bool,
    library_filter: i32,
    focused: i32,
    hovered: i32,
    hovered_item: i32,
    pressed: i32,
    popup: i32,
    popup_top: i32,
    popup_selected: i32,
    popup_rect: Rect,
    drag_pane: i32,
    drag_start: f32,
    drag_offset: f32,
    last_status: Json,
    brand: Option<Arc<Still>>,
    thumbnail: Option<Arc<Still>>,
    preview_bitmap: Option<Arc<Still>>,
    preview_path: String,
    library_bitmaps: BTreeMap<String, Arc<Still>>,
    import_queue: Vec<String>,
    repair_queue: Vec<String>,
    repair_target: String,
    pending_selection: String,
    pending_selection_apply: bool,
    fix_fit_pending: bool,
    pending_high_surrogate: Option<u16>,
    accessible: Option<IAccessible>,
    accessibility_state: Arc<accessibility::AccessibilityState>,
    available_update: Option<UpdateInfo>,
    update_pending: Arc<Mutex<Option<Option<UpdateInfo>>>>,
    update_anim_epoch: Instant,
    update_modal_open: bool,
    update_modal_hover: i32,
    update_modal_pressed: i32,
    update_install_state: render::UpdateInstallState,
    update_dl_progress: Arc<Mutex<(u64, u64)>>,
    update_dl_result: Arc<Mutex<Option<std::result::Result<PathBuf, String>>>>,
    guide_modal_open: bool,
    guide_modal_tab: i32,
    guide_modal_hover: i32,
    guide_modal_pressed: i32,
    welcome_modal_open: bool,
    welcome_is_update: bool,
    welcome_subscribed_at: Option<Instant>,
    welcome_modal_hover: i32,
    welcome_modal_pressed: i32,
    auto_optimize_wallpapers: bool,
    replace_uncompressed_on_optimize: bool,
    setup_modal_open: bool,
    setup_draft: SetupRecommendations,
    setup_modal_hover: i32,
    setup_modal_pressed: i32,
    web_url_modal_open: bool,
    web_url_input: String,
    web_url_hover: i32,
    web_url_pressed: i32,
    web_modal_preview_key: String,
    web_modal_preview_gen: u64,
    web_modal_preview_loading: bool,
    web_modal_preview_still: Option<Arc<Still>>,
    web_modal_preview_title: String,
    web_modal_preview_poster: String,
    web_modal_preview_rx: Arc<Mutex<Option<WebModalPreviewResult>>>,
    capture_mode: bool,
    static_capture_glow: bool,
    minimized: bool,
    window_active: bool,
    paint_retries: u8,
    snow: SnowField,
    snow_enabled: bool,
    light_theme: bool,
    snow_epoch: Instant,
    snow_last_tick: Instant,
    cursor_pos: (f32, f32),
    cursor_vel: (f32, f32),
    cursor_last_move: Instant,
    cursor_inside: bool,
    _com: UiCom,
}

static OBSERVED: AtomicPtr<App> = AtomicPtr::new(std::ptr::null_mut());
static LAYOUT_PENDING: AtomicBool = AtomicBool::new(false);
static CLOSE_PENDING: AtomicBool = AtomicBool::new(false);
static PAINT_DEFERRED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static UI_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static DEFERRED_MESSAGES: RefCell<Vec<(u32, WPARAM, LPARAM)>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn ui_active() -> bool {
    UI_ACTIVE.with(|active| active.get())
}

fn original_source_candidate(
    entries: &[Json],
    path: &str,
    preview: &Json,
) -> Option<(Option<usize>, String)> {
    if let Some(orig_idx) = original_of_automatic_copy(entries, path) {
        let orig = text(&entries[orig_idx], "path", "");
        if !orig.is_empty() {
            return Some((Some(orig_idx), orig));
        }
    }
    let orig = text(preview, "original_path", "");
    if !orig.is_empty() {
        let idx = entries.iter().position(|entry| text(entry, "path", "") == orig);
        return Some((idx, orig));
    }
    None
}

fn clamp_list_scroll(top: i32, selected: i32, item_count: usize, visible_rows: i32) -> i32 {
    let rows = visible_rows.max(1);
    let max_top = (item_count as i32 - rows).max(0);
    let mut next = top.clamp(0, max_top);
    if selected >= 0 && (selected as usize) < item_count {
        if selected < next {
            next = selected;
        } else if selected >= next + rows {
            next = (selected - rows + 1).clamp(0, max_top);
        }
    }
    next
}

struct UiCom {
    uninitialize: bool,
}

impl UiCom {
    fn new() -> Result<Self> {
        let result = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let changed_mode = windows::core::HRESULT(0x8001_0106u32 as i32);
        if result.is_err() && result != changed_mode {
            return Err(Error::new("Control COM apartment"));
        }
        Ok(Self {
            uninitialize: result.is_ok(),
        })
    }
}

impl Drop for UiCom {
    fn drop(&mut self) {
        if self.uninitialize {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

struct UiGuard;

impl UiGuard {
    fn enter() -> Self {
        UI_ACTIVE.with(|active| active.set(true));
        Self
    }
}

impl Drop for UiGuard {
    fn drop(&mut self) {
        UI_ACTIVE.with(|active| active.set(false));
    }
}

fn lo_word(value: LPARAM) -> i32 {
    (value.0 as u32 & 0xFFFF) as u16 as i16 as i32
}

fn hi_word(value: LPARAM) -> i32 {
    ((value.0 as u32 >> 16) & 0xFFFF) as u16 as i16 as i32
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn decode_char(unit: u16, pending_high: &mut Option<u16>) -> Option<char> {
    if (0xD800..=0xDBFF).contains(&unit) {
        *pending_high = Some(unit);
        return None;
    }
    if (0xDC00..=0xDFFF).contains(&unit) {
        let high = pending_high.take()?;
        let scalar = 0x10000 + ((u32::from(high) - 0xD800) << 10) + (u32::from(unit) - 0xDC00);
        return char::from_u32(scalar);
    }
    *pending_high = None;
    char::from_u32(u32::from(unit))
}

fn clean_pasted_text(raw: &str, limit: usize) -> String {
    let mut result = String::new();
    for ch in raw.chars() {
        if ch.is_control() {
            if (ch == '\r' || ch == '\n' || ch == '\t')
                && !result.is_empty()
                && !result.ends_with(' ')
            {
                result.push(' ');
            }
            continue;
        }
        if utf16_len(&result) + ch.len_utf16() > limit {
            break;
        }
        result.push(ch);
    }
    result
}

fn clipboard_text(window: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(Some(window)).is_err() {
            return None;
        }
        let value = (|| {
            let handle = GetClipboardData(u32::from(CF_UNICODETEXT.0)).ok()?;
            let pointer = GlobalLock(HGLOBAL(handle.0)) as *const u16;
            if pointer.is_null() {
                return None;
            }
            let mut length = 0usize;
            while length < 1_048_576 && *pointer.add(length) != 0 {
                length += 1;
            }
            let slice = std::slice::from_raw_parts(pointer, length);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(HGLOBAL(handle.0));
            Some(text)
        })();
        let _ = CloseClipboard();
        value
    }
}

fn set_clipboard_text(window: HWND, text: &str) {
    unsafe {
        if OpenClipboard(Some(window)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        wide.push(0);
        if let Ok(handle) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) {
            let pointer = GlobalLock(handle) as *mut u16;
            if !pointer.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), pointer, wide.len());
                let _ = GlobalUnlock(handle);
                if SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(handle.0))).is_err() {
                    let _ = windows::Win32::Foundation::GlobalFree(Some(handle));
                }
            } else {
                let _ = windows::Win32::Foundation::GlobalFree(Some(handle));
            }
        }
        let _ = CloseClipboard();
    }
}

fn text(value: &Json, key: &str, fallback: &str) -> String {
    value
        .str_field(key)
        .map(str::to_string)
        .unwrap_or_else(|| fallback.to_string())
}

fn sanitize_desktop_tab(raw: i32) -> i32 {
    if (0..=8).contains(&raw)
        || raw == DESKTOP_TAB_TOP_BAR_BEHAVIOR
        || raw == DESKTOP_TAB_TASKBAR_TWEAKS
    {
        raw
    } else {
        DESKTOP_TAB_TASKBAR
    }
}

fn number(value: &Json, key: &str) -> f64 {
    value.num_field(key).unwrap_or(0.0)
}

#[cfg(test)]
fn selected_output_row(row: &Json, selected: &str) -> bool {
    selected_output_row_in(row, selected, 0)
}

fn selected_output_row_in(row: &Json, selected: &str, total_outputs: usize) -> bool {
    selected.is_empty()
        || (selected == PRIMARY_TARGET && (flag(row, "primary") || total_outputs == 1))
        || text(row, "monitor", "") == selected
        || text(row, "target", "") == selected
}

fn flag(value: &Json, key: &str) -> bool {
    value.bool_field(key).unwrap_or(false)
}

fn executable() -> Result<PathBuf> {
    paths::executable()
}

fn guid_string() -> String {
    let guid = unsafe { windows::Win32::System::Com::CoCreateGuid() }.unwrap_or_default();
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        guid.data1,
        guid.data2,
        guid.data3,
        guid.data4[0],
        guid.data4[1],
        guid.data4[2],
        guid.data4[3],
        guid.data4[4],
        guid.data4[5],
        guid.data4[6],
        guid.data4[7]
    )
}

impl App {
    fn create(capture_mode: bool) -> Result<Box<Self>> {
        let com = UiCom::new()?;
        let accessibility_state = Arc::new(accessibility::AccessibilityState::default());
        let directory = paths::data_directory()?;
        let identity = local_identity()?;
        let library = Library::open()?;
        let mut app = Box::new(Self {
            window: HWND::default(),
            dpi: 96,
            directory,
            identity,
            library,
            path: String::new(),
            relinking: String::new(),
            relink_selection: String::new(),
            selected_output: String::new(),
            fit: "fill".into(),
            rotation: 0,
            monitor_mode: "per-monitor".into(),
            startup_enabled: false,
            selection_error: String::new(),
            current_asset: String::new(),
            preview: Json::Null,
            optimization: Json::Null,
            optimizer_choice: "efficient".into(),
            outputs: Vec::new(),
            library_view: Vec::new(),
            playlists: Vec::new(),
            drafts: BTreeMap::new(),
            settings: PlaybackSettings::default(),
            running: false,
            paused_now: false,
            playback_active: false,
            busy: false,
            active_job: String::new(),
            pending_action: String::new(),
            closing: false,
            close_requested: false,
            initialized: false,
            mapping_dirty: false,
            still_dirty: true,
            live_pending: false,
            tb_pending: false,
            top_bar_pending: false,
            cursor_pending: false,
            sm_pending: false,
            panels_pending: false,
            explorer_pending: false,
            radial_pending: false,
            widgets_pending: false,
            queued_taskbar_action: None,
            queued_top_bar_action: None,
            queued_cursor_action: None,
            queued_lock_screen_action: None,
            queued_hud_action: None,
            queued_start_menu_action: None,
            queued_shell_panels_action: None,
            queued_explorer_action: None,
            queued_radial_action: None,
            queued_widgets_action: None,
            queued_startup_target: None,
            queued_status: false,
            pending_startup_target: None,
            last_ui_refresh_poll: None,
            conversion_serial: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            worker: None,
            result: Arc::new(Mutex::new(None)),
            canvas: Canvas::new(),
            scene: Scene::default(),
            controls: BTreeMap::new(),
            center_scroll: [0; 5],
            right_scroll: [0; 5],
            taskbar: TaskbarSettings::default(),
            taskbar_hud: TaskbarHudSettings::default(),
            top_bar: TopBarSettings::default(),
            cursor: CursorSettings::default(),
            lock_screen: LockScreenSettings::default(),
            start_menu: StartMenuSettings::default(),
            shell_panels: ShellPanelsSettings::default(),
            explorer: ExplorerSettings::default(),
            radial: RadialSettings::default(),
            widgets: WidgetsSettings::default(),
            taskbar_status_text: "Taskbar Glass · Ready".into(),
            top_bar_status_text: "Dynamic Island · Ready".into(),
            cursor_status_text: "Custom Cursor · Ready".into(),
            lock_screen_status_text: "Win+L static poster sync · Enable True Win+L Live Video (Admin) for real video".into(),
            native_lock_service_installed: false,
            native_lock_service_running: false,
            native_lock_crash_guard_tripped: false,
            native_lock_inject_blocked: false,
            taskbar_hud_status_text: "Taskbar Live Stats · Ready".into(),
            hud_drive_choices: vec!["all".into()],
            start_menu_status_text: default_start_menu_status(),
            shell_panels_status_text: "Ready · Notification & Control Center".into(),
            explorer_status_text: "Ready · Open File Explorer to attach".into(),
            exp_glass_backdrop: "acrylic".into(),
            exp_glass_opacity: 90,
            radial_status_text: "5 shortcuts · Ctrl+Alt+Space".into(),
            widgets_status_text: "Desktop Widgets · Ready".into(),
            recording_radial_trigger: false,
            recording_top_bar_hotkey: false,
            wgt_category_filter: -1,
            wgt_catalog_view: Vec::new(),
            wgt_loaded_uid: String::new(),
            wgt_inspect_catalog: true,
            wgt_thumbs: BTreeMap::new(),
            wgt_preview_key: String::new(),
            wgt_preview_still: None,
            wgt_preview_summary: String::new(),
            page: 0,
            inspector_tab: INSPECTOR_TAB_PLAYBACK,
            desktop_tab: DESKTOP_TAB_TASKBAR,
            prefs_tab: PREFS_TAB_GENERAL,
            top_bar_preview_expanded: true,
            ls_custom_preview: None,
            radial_icon_cache: std::collections::HashMap::new(),
            shell_preview_icons: Vec::new(),
            shell_preview_loaded: false,
            library_filter: 0,
            focused: 0,
            hovered: 0,
            hovered_item: -1,
            pressed: 0,
            popup: 0,
            popup_top: 0,
            popup_selected: 0,
            popup_rect: Rect::default(),
            drag_pane: 0,
            drag_start: 0.0,
            drag_offset: 0.0,
            last_status: Json::Object(Default::default()),
            brand: None,
            thumbnail: None,
            preview_bitmap: None,
            preview_path: String::new(),
            library_bitmaps: BTreeMap::new(),
            import_queue: Vec::new(),
            repair_queue: Vec::new(),
            repair_target: String::new(),
            pending_selection: String::new(),
            pending_selection_apply: false,
            fix_fit_pending: false,
            pending_high_surrogate: None,
            accessible: None,
            accessibility_state: accessibility_state.clone(),
            available_update: updates::load_state().available,
            update_pending: Arc::new(Mutex::new(None)),
            update_anim_epoch: Instant::now(),
            update_modal_open: false,
            update_modal_hover: 0,
            update_modal_pressed: 0,
            update_install_state: render::UpdateInstallState::Idle,
            update_dl_progress: Arc::new(Mutex::new((0, 0))),
            update_dl_result: Arc::new(Mutex::new(None)),
            guide_modal_open: false,
            guide_modal_tab: 0,
            guide_modal_hover: 0,
            guide_modal_pressed: 0,
            welcome_modal_open: false,
            welcome_is_update: false,
            welcome_subscribed_at: None,
            welcome_modal_hover: 0,
            welcome_modal_pressed: 0,
            auto_optimize_wallpapers: true,
            replace_uncompressed_on_optimize: false,
            setup_modal_open: false,
            setup_draft: SetupRecommendations::defaults_for_platform(
                litewall_win::session::windows_build(),
            ),
            setup_modal_hover: 0,
            setup_modal_pressed: 0,
            web_url_modal_open: false,
            web_url_input: String::new(),
            web_url_hover: 0,
            web_url_pressed: 0,
            web_modal_preview_key: String::new(),
            web_modal_preview_gen: 0,
            web_modal_preview_loading: false,
            web_modal_preview_still: None,
            web_modal_preview_title: String::new(),
            web_modal_preview_poster: String::new(),
            web_modal_preview_rx: Arc::new(Mutex::new(None)),
            capture_mode,
            static_capture_glow: false,
            minimized: false,
            window_active: true,
            paint_retries: 0,
            snow: SnowField::new(),
            snow_enabled: default_snow_enabled_for_capture(capture_mode),
            light_theme: false,
            snow_epoch: Instant::now(),
            snow_last_tick: Instant::now(),
            cursor_pos: (0.0, 0.0),
            cursor_vel: (0.0, 0.0),
            cursor_last_move: Instant::now(),
            cursor_inside: false,
            _com: com,
        });
        app.read_selection()?;
        if !app.capture_mode {
            app.load_ui_state();
        }
        OBSERVED.store(&mut *app as *mut App, Ordering::SeqCst);
        let app_pointer = &mut *app as *mut App;
        app.accessibility_state
            .app
            .store(app_pointer, Ordering::Release);
        if let Err(error) = app.initialize() {
            OBSERVED.store(std::ptr::null_mut(), Ordering::SeqCst);
            return Err(error);
        }
        Ok(app)
    }

    fn initialize(&mut self) -> Result<()> {
        let _active = UiGuard::enter();
        let class_name = to_wide("LiteWallpaperControl");
        let module = unsafe { GetModuleHandleW(None) }.map_err(|_| Error::new("App location"))?;
        let instance = windows::Win32::Foundation::HINSTANCE(module.0);
        let (big_icon, small_icon) = litewall_win::icon::load_app_icons(instance);
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            hInstance: instance,
            lpfnWndProc: Some(window_proc),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            hIcon: big_icon,
            hIconSm: small_icon,
            style: CS_DBLCLKS,
            ..Default::default()
        };
        let atom = unsafe { RegisterClassExW(&class) };
        if atom == 0 && litewall_win::error::last_error() != 1410 {
            return Err(litewall_win::error::win32_error(
                "Register control app",
                litewall_win::error::last_error(),
            ));
        }
        let title = to_wide("Lite Wallpaper");
        self.window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1080,
                790,
                None,
                None,
                Some(instance),
                None,
            )
        }
        .map_err(|_| {
            litewall_win::error::win32_error(
                "Open Lite Wallpaper",
                litewall_win::error::last_error(),
            )
        })?;
        litewall_win::icon::apply_window_icons(self.window, big_icon, small_icon);
        self.dpi = dpi_for_window(self.window);
        unsafe {
            DragAcceptFiles(self.window, true);
        }
        self.create_controls();
        self.read_still_branding();
        self.place();
        self.size_window(None);
        self.place();
        let mut wr = RECT::default();
        let mut cr = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.window, &mut wr);
            let _ = GetClientRect(self.window, &mut cr);
        }
        self.canvas.set_light_ui(self.light_theme);
        self.apply_dark_chrome();
        self.set_controls();
        self.refresh_library();
        self.queue_library_repairs();
        self.refresh_playlists("");
        if let Some(index) = self.library.find(&self.path) {
            self.select_library(index, false);
        }
        self.enabled();
        self.initialized = true;
        self.sync_update_badge();
        self.spawn_update_check();
        self.check_welcome_state();
        if !self.welcome_modal_open {
            self.maybe_open_setup_modal();
        }
        unsafe {
            let _ = ShowWindow(self.window, SW_SHOW);
        }
        self.sync_anim_timer();
        self.repaint();
        LAYOUT_PENDING.store(false, Ordering::Release);
        self.job("status", true);
        Ok(())
    }

    fn apply_dark_chrome(&self) {
        let dark: BOOL = BOOL(if self.light_theme { 0 } else { 1 });
        if unsafe {
            DwmSetWindowAttribute(
                self.window,
                DWMWINDOWATTRIBUTE(20),
                &dark as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<BOOL>() as u32,
            )
        }
        .is_err()
        {
            let _ = unsafe {
                DwmSetWindowAttribute(
                    self.window,
                    DWMWINDOWATTRIBUTE(19),
                    &dark as *const _ as *const core::ffi::c_void,
                    std::mem::size_of::<BOOL>() as u32,
                )
            };
        }
        let (caption, caption_text, border) = if self.light_theme {
            (
                COLORREF(0x00F4F4F4),
                COLORREF(0x00121212),
                COLORREF(0x00D8D8D8),
            )
        } else {
            (
                COLORREF(0x00050505),
                COLORREF(0x00F5F5F5),
                COLORREF(0x00262626),
            )
        };
        let corner: u32 = 2;
        let _ = unsafe {
            DwmSetWindowAttribute(
                self.window,
                DWMWINDOWATTRIBUTE(33),
                &corner as *const _ as *const core::ffi::c_void,
                4,
            )
        };
        let _ = unsafe {
            DwmSetWindowAttribute(
                self.window,
                DWMWINDOWATTRIBUTE(35),
                &caption as *const _ as *const core::ffi::c_void,
                4,
            )
        };
        let _ = unsafe {
            DwmSetWindowAttribute(
                self.window,
                DWMWINDOWATTRIBUTE(36),
                &caption_text as *const _ as *const core::ffi::c_void,
                4,
            )
        };
        let _ = unsafe {
            DwmSetWindowAttribute(
                self.window,
                DWMWINDOWATTRIBUTE(34),
                &border as *const _ as *const core::ffi::c_void,
                4,
            )
        };
    }

    fn read_still_branding(&mut self) {
        self.brand =
            imaging::load_branding_png(include_bytes!("../../../assets/branding.png"))
                .ok()
                .map(Arc::new);
    }

    fn add(&mut self, kind: Kind, title: &str, id: i32) -> &mut Widget {
        let widget = Widget::new(id, kind, title);
        self.controls.insert(id, widget);
        self.controls.get_mut(&id).unwrap()
    }

    fn control(&self, id: i32) -> Option<&Widget> {
        self.controls.get(&id)
    }

    fn control_mut(&mut self, id: i32) -> Option<&mut Widget> {
        self.controls.get_mut(&id)
    }
}

fn control_specs() -> Vec<(Kind, &'static str, i32)> {
    vec![
        (Kind::Button, "+ Add Files", BROWSE),
        (Kind::Button, "+ Folder", BTN_IMPORT_FOLDER),
        (Kind::Button, "Remove", REMOVE_ITEM),
        (Kind::List, "", LIBRARY_LIST),
        (Kind::Combo, "", OUTPUT_COMBO),
        (Kind::Button, "Apply", APPLY),
        (Kind::Label, "Checking status…", STATUS_TITLE),
        (Kind::Label, "", STATUS_DETAIL),
        (Kind::Button, "Pause", PAUSE_BUTTON),
        (Kind::Button, "Restore", STOP_BUTTON),
        (Kind::Button, "Refresh status", REFRESH_STATUS),
        (Kind::Combo, "", FULLSCREEN_COMBO),
        (Kind::Combo, "", FOCUS_COMBO),
        (Kind::Combo, "", COVERED_COMBO),
        (Kind::Combo, "", POWER_COMBO),
        (Kind::Edit, "", SEARCH_BOX),
        (Kind::Combo, "", SORT_COMBO),
        (Kind::Button, "Favorite", FAVORITE_BUTTON),
        (Kind::Button, "Pin", PIN_BUTTON),
        (Kind::Button, "Up", LIBRARY_UP),
        (Kind::Button, "Down", LIBRARY_DOWN),
        (Kind::Combo, "", PRESET_COMBO),
        (Kind::Button, "Start with Windows", STARTUP_BUTTON),
        (Kind::Combo, "", PLAYLIST_COMBO),
        (Kind::Edit, "", PLAYLIST_NAME),
        (Kind::Button, "Create", PLAYLIST_CREATE),
        (Kind::Button, "Rename", PLAYLIST_RENAME),
        (Kind::Button, "Delete", PLAYLIST_DELETE),
        (Kind::List, "", PLAYLIST_ITEMS),
        (Kind::Button, "Add", PLAYLIST_ADD),
        (Kind::Button, "Remove", PLAYLIST_REMOVE),
        (Kind::Button, "Up", PLAYLIST_UP),
        (Kind::Button, "Down", PLAYLIST_DOWN),
        (Kind::Edit, "0", PLAYLIST_INTERVAL),
        (Kind::Button, "Save interval", PLAYLIST_SAVE),
        (Kind::Button, "Man", BTN_PL_QUICK_MANUAL),
        (Kind::Button, "30m", BTN_PL_QUICK_30M),
        (Kind::Button, "1h", BTN_PL_QUICK_1H),
        (Kind::Button, "6h", BTN_PL_QUICK_6H),
        (Kind::Button, "12h", BTN_PL_QUICK_12H),
        (Kind::Combo, "", CMB_PLAYLIST_MODE),
        (Kind::Button, "Shuffle", PLAYLIST_SHUFFLE),
        (Kind::Button, "Loop", PLAYLIST_LOOP),
        (Kind::Button, "Play playlist", PLAYLIST_START),
        (Kind::Button, "Previous", PLAYLIST_PREVIOUS),
        (Kind::Button, "Next", PLAYLIST_NEXT),
        (Kind::Combo, "", OPTIMIZER_PRESET),
        (Kind::Button, "[x] Auto-optimize", AUTO_OPTIMIZE_TOGGLE),
        (Kind::Button, "Cancel", CANCEL_CONVERSION),
        (Kind::Button, "Use original", PLAY_ORIGINAL),
        (Kind::Button, "Use copy", PLAY_PREPARED),
        (Kind::Button, "Remove copy", REMOVE_PREPARED),
        (Kind::Button, "Relink", RELINK_SOURCE),
        (Kind::Button, "Analyze", OPTIMIZE_BUTTON),
        (Kind::Button, "Create copy", CONVERT_BUTTON),
        (
            Kind::Label,
            "Creates an optional lightweight copy for lower GPU use. Original stays untouched.",
            OPTIMIZATION_INFO,
        ),
        (Kind::Button, "Fill", FIT_FILL),
        (Kind::Button, "Fit", FIT_FIT),
        (Kind::Button, "Stretch", FIT_STRETCH),
        (Kind::Button, "Center", FIT_CENTER),
        (Kind::Button, "0°", ROT_0),
        (Kind::Button, "90°", ROT_90),
        (Kind::Button, "180°", ROT_180),
        (Kind::Button, "270°", ROT_270),
        (Kind::Combo, "", MONITOR_MODE_COMBO),
        (Kind::Button, "Native", FPS_CAP_NATIVE),
        (Kind::Button, "30", FPS_CAP_30),
        (Kind::Button, "60", FPS_CAP_60),
        (Kind::Button, "120", FPS_CAP_120),
        (Kind::Button, "Off", TRANSITION_OFF),
        (Kind::Button, "300ms", TRANSITION_300),
        (Kind::Button, "500ms", TRANSITION_500),
        (Kind::Button, "1s", TRANSITION_1000),
        (Kind::Button, "[x] Mute audio", AUDIO_MUTE),
        (Kind::Slider, "", AUDIO_VOLUME),
        (Kind::Label, "50%", AUDIO_VOLUME_VAL),
        (Kind::Button, "[x] Auto-mute on other audio", AUDIO_AUTO_OTHER),
        (Kind::Button, "[x] Auto-mute in fullscreen", AUDIO_AUTO_FS),
        (Kind::Slider, "", SPEED_SLIDER),
        (Kind::Label, "0", 225),
        (Kind::Label, "0", 226),
        (Kind::Label, "0", 227),
        (Kind::Label, "0", 228),
        (Kind::Label, "0", 229),
        (Kind::Slider, "", VISUAL_BRIGHTNESS),
        (Kind::Slider, "", VISUAL_CONTRAST),
        (Kind::Slider, "", VISUAL_SATURATION),
        (Kind::Slider, "", VISUAL_HUE),
        (Kind::Slider, "", VISUAL_SHARPNESS),
        (Kind::Button, "Reset picture", VISUAL_RESET),
        (Kind::Button, "All", FILTER_ALL),
        (Kind::Button, "Favorites", FILTER_FAVORITES),
        (Kind::Button, "Pinned", FILTER_PINNED),
        (Kind::Button, "Stage", TAB_WALLPAPER),
        (Kind::Button, "Lists", TAB_PLAYLISTS),
        (Kind::Button, "Prefs", TAB_TOOLS),
        (Kind::Button, "Desktop", TAB_DESKTOP),
        (Kind::Button, "Widgets", TAB_WIDGETS),
        (Kind::Edit, "1.00", SPEED_VALUE),
        (Kind::Button, "Playback", INSPECTOR_PLAYBACK),
        (Kind::Button, "Adjust", INSPECTOR_ADJUST),
        (Kind::Button, "1×", SPEED_RESET),
        (Kind::Button, "[x] Global hotkeys", HOTKEYS_TOGGLE),
        (Kind::Combo, "", HOTKEY_SCHEME_COMBO),
        (Kind::Edit, "", PAUSE_APPS_EDIT),
        (Kind::Button, "Apply", PAUSE_APPS_SAVE),
        (Kind::Button, "Presets", PAUSE_APPS_CYCLE),
        (Kind::Combo, "", AUTO_SWITCH_MODE),
        (Kind::Combo, "", AUTO_SWITCH_HOURS),
        (Kind::Combo, "", AUTO_SWITCH_NIGHT_HOUR),
        (Kind::Button, "Set Day", SET_DAY_WALLPAPER),
        (Kind::Button, "×", CLEAR_DAY_WALLPAPER),
        (Kind::Button, "Set Night", SET_NIGHT_WALLPAPER),
        (Kind::Button, "×", CLEAR_NIGHT_WALLPAPER),
        (Kind::Button, "", UPDATE_BUTTON),
        (Kind::Button, SUPPORT_LINK.label, SUPPORT_BUTTON),
        (Kind::Button, "Wheel", WHEEL_BUTTON),
        (Kind::Button, "Snowfall", SNOW_BUTTON),
        (Kind::Button, "Guide", BTN_GUIDE),
        (Kind::Button, "Help", YT_HELP_BUTTON),
        (Kind::Button, "Auto-Optimize", BTN_FOOTER_AUTO_OPT),
        (Kind::Button, "[x] Enable taskbar", CHK_TB_ENABLED),
        (Kind::Button, "Reset", BTN_TB_RESTORE),
        (Kind::Button, "Clear", BTN_TB_STYLE_BASE),
        (Kind::Button, "Unified", BTN_TB_STYLE_BASE + 1),
        (Kind::Button, "Tiles", BTN_TB_STYLE_BASE + 2),
        (Kind::Button, "Smooth", BTN_TB_STYLE_ISLANDS),
        (Kind::Button, "Shelf", BTN_TB_STYLE_SHELF),
        (Kind::Button, "Notch", BTN_TB_STYLE_NOTCH),
        (Kind::Label, "Tint / Opacity · 0% (Crystal)", LBL_TB_OPACITY),
        (Kind::Slider, "", SLD_TB_OPACITY),
        (Kind::Label, "Rim Glow · 50%", LBL_TB_RIM),
        (Kind::Slider, "", SLD_TB_RIM),
        (Kind::Button, "[ ] Floating bar", CHK_TB_FLOATING),
        (Kind::Button, "[x] Hide top line", CHK_TB_HIDE_BORDER),
        (Kind::Label, "Default Windows taskbar", LBL_TB_STATUS),
        (Kind::Button, "[ ] Solid when maximized", CHK_TB_MAXIMIZED),
        (Kind::Button, "[x] Adaptive frost", CHK_TB_ADAPTIVE_FROST),
        (Kind::Button, "[ ] Compact height", CHK_TB_COMPACT),
        (Kind::Label, "Corner roundness · Auto", LBL_TB_RADIUS),
        (Kind::Slider, "", SLD_TB_RADIUS),
        (Kind::Button, "Style", BTN_TB_SUBTAB_STYLE),
        (Kind::Button, "Tweaks", BTN_TB_SUBTAB_TWEAKS),
        (Kind::Button, "Icons Only", BTN_TB_COMBINE_BASE),
        (Kind::Button, "When Full", BTN_TB_COMBINE_BASE + 1),
        (Kind::Button, "With Labels", BTN_TB_COMBINE_BASE + 2),
        (Kind::Button, "[ ] Hover dock zoom", CHK_TB_DOCK_ANIM),
        (Kind::Label, "Zoom scale · 128%", LBL_TB_DOCK_SCALE),
        (Kind::Slider, "", SLD_TB_DOCK_SCALE),
        (Kind::Label, "Bar height · Auto", LBL_TB_HEIGHT),
        (Kind::Slider, "", SLD_TB_HEIGHT),
        (Kind::Label, "Icon scale · 100%", LBL_TB_ICON_SCALE),
        (Kind::Slider, "", SLD_TB_ICON_SCALE),
        (Kind::Button, "[ ] Show desktop btn", CHK_TB_HIDE_DESKTOP),
        (Kind::Button, "[ ] Notification bell", CHK_TB_HIDE_BELL),
        (Kind::Button, "[ ] Clock", CHK_TB_HIDE_CLOCK),
        (Kind::Button, "[ ] Language switcher", CHK_TB_HIDE_INPUT),
        (Kind::Button, "[ ] Hidden icons (^)", CHK_TB_HIDE_CHEVRON),
        (Kind::Label, "Tray spacing · 0 px", LBL_TB_TRAY_SPACE),
        (Kind::Slider, "", SLD_TB_TRAY_SPACE),
        (Kind::Label, "Overflow cols · Auto", LBL_TB_OVERFLOW_COLS),
        (Kind::Slider, "", SLD_TB_OVERFLOW_COLS),
        (Kind::Button, "[x] Enable App Launcher", CHK_RADIAL_ENABLED),
        (Kind::Button, "Open", BTN_RADIAL_OPEN),
        (Kind::Button, "Hover", BTN_RADIAL_MODE_BASE),
        (Kind::Button, "Dwell", BTN_RADIAL_MODE_BASE + 1),
        (Kind::Button, "Click", BTN_RADIAL_MODE_BASE + 2),
        (Kind::Button, "[x] Outer flick launch", CHK_RADIAL_FLICK),
        (Kind::Button, "[x] Floating edge tab", CHK_RADIAL_FLOATING_BTN),
        (Kind::Button, "[x] Hide on overlap", CHK_RADIAL_HIDE_OVERLAP),
        (Kind::Button, "[x] Hide in fullscreen", CHK_RADIAL_HIDE_FULLSCREEN),
        (Kind::Combo, "", CMB_RADIAL_ANIM),
        (Kind::Label, "Spread · 138 px", LBL_RADIAL_RADIUS),
        (Kind::Slider, "", SLD_RADIAL_RADIUS),
        (Kind::List, "", RADIAL_ITEMS_LIST),
        (Kind::Button, "+ App", BTN_RADIAL_ADD_APP),
        (Kind::Button, "+ Folder", BTN_RADIAL_ADD_FOLDER),
        (Kind::Button, "+ Preset", BTN_RADIAL_ADD_PRESET),
        (Kind::Button, "Up", BTN_RADIAL_ITEM_UP),
        (Kind::Button, "Remove", BTN_RADIAL_ITEM_REMOVE),
        (Kind::Label, "8 shortcuts · Ctrl+Alt+Space", LBL_RADIAL_STATUS),
        (Kind::Button, "Ctrl+Alt+Space", BTN_RADIAL_TRIGGER),
        (Kind::Label, "Dwell · 140 ms", LBL_RADIAL_DWELL),
        (Kind::Slider, "", SLD_RADIAL_DWELL),
        (Kind::Button, "Reset Defaults", BTN_RADIAL_RESET),
        (Kind::Label, "Move mouse onto icon to launch", LBL_RADIAL_TIP),
        (Kind::Button, "Taskbar", BTN_DESKTOP_TAB_TB),
        (Kind::Button, "Island", BTN_DESKTOP_TAB_TOP_BAR),
        (Kind::Button, "Cursors", BTN_DESKTOP_TAB_CURSORS),
        (Kind::Button, "[ ] Enable custom cursor", CHK_CURSOR_ENABLED),
        (Kind::Button, "Restore", BTN_CURSOR_RESTORE),
        (Kind::Label, "Default Windows cursor", LBL_CURSOR_STATUS),
        (Kind::Button, "Azure Chrome", BTN_CURSOR_PACK_BASE),
        (Kind::Button, "Sakura Aurora", BTN_CURSOR_PACK_BASE + 1),
        (Kind::Button, "My Melody", BTN_CURSOR_PACK_BASE + 2),
        (Kind::Button, "Matrix", BTN_CURSOR_PACK_BASE + 3),
        (Kind::Button, "Kagamine Rin", BTN_CURSOR_PACK_BASE + 4),
        (Kind::Button, "Black Cat", BTN_CURSOR_PACK_BASE + 5),
        (Kind::Button, "Floating Pixel", BTN_CURSOR_PACK_BASE + 6),
        (Kind::Button, "Old School", BTN_CURSOR_PACK_BASE + 7),
        (Kind::Button, "Windows Native", BTN_CURSOR_PACK_NATIVE),
        (Kind::Button, "Custom Folder", BTN_CURSOR_PACK_CUSTOM),
        (Kind::Button, "Browse…", BTN_CURSOR_BROWSE),
        (Kind::Label, "Size · 44 px", LBL_CURSOR_SIZE),
        (Kind::Slider, "", SLD_CURSOR_SIZE),
        (Kind::Label, "Text · 75%", LBL_CURSOR_TEXT_SIZE),
        (Kind::Slider, "", SLD_CURSOR_TEXT_SIZE),
        (Kind::Button, "[ ] Remove original entry after optimize", CHK_REPLACE_UNCOMPRESSED),
        (Kind::Button, "Remove Uncompressed Duplicates", BTN_REMOVE_DUPLICATES),
        (Kind::Button, "", BTN_CURSOR_COLOR_BASE),
        (Kind::Button, "", BTN_CURSOR_COLOR_BASE + 1),
        (Kind::Button, "", BTN_CURSOR_COLOR_BASE + 2),
        (Kind::Button, "", BTN_CURSOR_COLOR_BASE + 3),
        (Kind::Button, "", BTN_CURSOR_COLOR_BASE + 4),
        (Kind::Button, "", BTN_CURSOR_COLOR_BASE + 5),
        (Kind::Button, "", BTN_CURSOR_COLOR_BASE + 6),
        (Kind::Button, "", BTN_CURSOR_COLOR_BASE + 7),
        (Kind::Button, "[x] Click ripple FX", CHK_CURSOR_RIPPLE),
        (Kind::Button, "[ ] Motion trail", CHK_CURSOR_TRAIL),
        (Kind::Button, "Lock", BTN_DESKTOP_TAB_LOCK_SCREEN),
        (Kind::Button, "URL", BTN_ADD_WEB_URL),
        (Kind::Button, "General", BTN_PREFS_TAB_GENERAL),
        (Kind::Button, "Automation", BTN_PREFS_TAB_AUTOMATION),
        (Kind::Button, "Discover & Links", BTN_PREFS_TAB_ABOUT),
        (Kind::Button, "Adaptive", BTN_PREF_PROF_ADAPTIVE),
        (Kind::Button, "Eco", BTN_PREF_PROF_ECO),
        (Kind::Button, "Cinema", BTN_PREF_PROF_CINEMA),
        (Kind::Button, "Dark", BTN_STUDIO_THEME_DARK),
        (Kind::Button, "Light", BTN_STUDIO_THEME_LIGHT),
        (Kind::Button, "Match Desktop", BTN_LS_SOURCE_CURRENT),
        (Kind::Button, "Choose Wallpaper…", BTN_LS_CHOOSE_WALLPAPER),
        (Kind::Button, "Preview: Expanded", BTN_TOPBAR_PREVIEW_MODE),
        (Kind::Button, "[x] Sync static poster to Win+L", CHK_LS_SYNC_OS),
        (Kind::Button, "Sync Now", BTN_LS_SYNC_NOW),
        (Kind::Button, "[ ] True Win+L Live Video (Admin)", CHK_LS_NATIVE_LIVE),
        (Kind::Button, "Install (Admin)", BTN_LS_SERVICE_ACTION),
        (Kind::Button, "[x] Instant Boot Launch", CHK_LS_FAST_BOOT),
        (Kind::Button, "[ ] Pause on PIN screen", CHK_LS_PAUSE_ON_PIN),
        (Kind::Label, "Win+L static poster sync · Enable True Win+L Live Video (Admin) for real video", LBL_LS_STATUS),
        (Kind::Button, "[ ] Live Lock Screen (Ctrl+Alt+L)", CHK_LS_LIVE_STANDBY),
        (Kind::Button, "Test Live Lock", BTN_LS_PREVIEW_NOW),
        (Kind::Button, "[ ] Lock Win on wake", CHK_LS_LOCK_ON_WAKE),
        (Kind::Button, "[x] All monitors", CHK_LS_ALL_MONITORS),
        (Kind::Button, "[x] Clock", CHK_LS_CLOCK),
        (Kind::Button, "[x] Date", CHK_LS_DATE),
        (Kind::Combo, "", CMB_LS_IDLE),
        (Kind::Button, "[x] Weather", CHK_LS_WEATHER),
        (Kind::Button, "[x] Media controls", CHK_LS_MEDIA),
        (Kind::Button, "[x] Battery", CHK_LS_BATTERY),
        (Kind::Button, "[ ] 24-hour clock", CHK_LS_CLOCK_24H),
        (Kind::Button, "[ ] Screensaver mode", CHK_LS_SCREENSAVER),
        (Kind::Button, "Reset", BTN_LS_RESET),
        (Kind::Combo, "", CMB_LS_CLOCK_STYLE),
        (Kind::Combo, "", CMB_LS_SURFACE),
        (Kind::Button, "Stats", BTN_DESKTOP_TAB_STATS),
        (Kind::Button, "Start", BTN_DESKTOP_TAB_SM),
        (Kind::Button, "Panels", BTN_DESKTOP_TAB_PANELS),
        (Kind::Button, "Explorer", BTN_DESKTOP_TAB_EXPLORER),
        (Kind::Button, "Wheel", BTN_DESKTOP_TAB_WHEEL),
        (Kind::Button, "[ ] Enable Dynamic Island", CHK_TOPBAR_ENABLED),
        (Kind::Button, "Reset", BTN_TOPBAR_RESTORE),
        (Kind::Label, "Dynamic Island off", LBL_TOPBAR_STATUS),
        (Kind::Button, "Notch", BTN_TOPBAR_MODE_BASE),
        (Kind::Button, "Dynamic", BTN_TOPBAR_MODE_BASE + 1),
        (Kind::Button, "Twin", BTN_TOPBAR_MODE_SPLIT),
        (Kind::Button, "Orb", BTN_TOPBAR_MODE_ORB),
        (Kind::Button, "Edge", BTN_TOPBAR_MODE_BASE + 2),
        (Kind::Button, "Glass", BTN_TOPBAR_SURFACE_BASE),
        (Kind::Button, "Adaptive", BTN_TOPBAR_SURFACE_BASE + 1),
        (Kind::Button, "Obsidian", BTN_TOPBAR_SURFACE_BASE + 2),
        (Kind::Button, "Clear", BTN_TOPBAR_SURFACE_BASE + 3),
        (Kind::Button, "Frame", BTN_TOPBAR_SURFACE_FRAME),
        (Kind::Button, "Eyes", BTN_TOPBAR_MASCOT_BASE),
        (Kind::Button, "Cat", BTN_TOPBAR_MASCOT_BASE + 1),
        (Kind::Button, "Pulse", BTN_TOPBAR_MASCOT_BASE + 2),
        (Kind::Button, "Off", BTN_TOPBAR_MASCOT_BASE + 3),
        (Kind::Button, "85%", BTN_TOPBAR_SCALE_BASE),
        (Kind::Button, "100%", BTN_TOPBAR_SCALE_BASE + 1),
        (Kind::Button, "115%", BTN_TOPBAR_SCALE_BASE + 2),
        (Kind::Button, "130%", BTN_TOPBAR_SCALE_BASE + 3),
        (Kind::Button, "", BTN_TOPBAR_GLOW_BASE),
        (Kind::Button, "", BTN_TOPBAR_GLOW_BASE + 1),
        (Kind::Button, "", BTN_TOPBAR_GLOW_BASE + 2),
        (Kind::Button, "", BTN_TOPBAR_GLOW_BASE + 3),
        (Kind::Button, "", BTN_TOPBAR_GLOW_BASE + 4),
        (Kind::Button, "", BTN_TOPBAR_GLOW_BASE + 5),
        (Kind::Button, "", BTN_TOPBAR_GLOW_BASE + 6),
        (Kind::Button, "", BTN_TOPBAR_GLOW_BASE + 7),
        (Kind::Button, "[x] File Drop Shelf", CHK_TOPBAR_SHELF),
        (Kind::Button, "[ ] Minimal idle", CHK_TOPBAR_MINIMAL),
        (Kind::Label, "Opacity · 78%", LBL_TOPBAR_OPACITY),
        (Kind::Slider, "", SLD_TOPBAR_OPACITY),
        (Kind::Button, "[x] Media controls", CHK_TOPBAR_MEDIA),
        (Kind::Button, "[x] Only while playing", CHK_TOPBAR_MEDIA_PLAYING),
        (Kind::Button, "[x] Brightness slider", CHK_TOPBAR_BRIGHTNESS),
        (Kind::Button, "[x] Volume slider", CHK_TOPBAR_VOLUME),
        (Kind::Button, "[x] Clock", CHK_TOPBAR_CLOCK),
        (Kind::Button, "24h", CHK_TOPBAR_CLOCK_24H),
        (Kind::Button, "[x] Reactive eyes & mood", CHK_TOPBAR_REACTIVE_EYES),
        (Kind::Button, "[x] Focus timer tab", CHK_TOPBAR_FOCUS),
        (Kind::Button, "[x] Battery", CHK_TOPBAR_BATTERY),
        (Kind::Button, "[x] Notifications", CHK_TOPBAR_NOTIFS),
        (Kind::Button, "[x] Quick actions", CHK_TOPBAR_QUICK),
        (Kind::Button, "Style & Modules", BTN_TOPBAR_SUBTAB_STYLE),
        (Kind::Button, "Trigger & Placement", BTN_TOPBAR_SUBTAB_BEHAVIOR),
        (Kind::Button, "Hover", BTN_TOPBAR_TRIGGER_BASE),
        (Kind::Button, "Ctrl+Hover", BTN_TOPBAR_TRIGGER_BASE + 1),
        (Kind::Button, "Alt+Hover", BTN_TOPBAR_TRIGGER_BASE + 2),
        (Kind::Button, "Click Only", BTN_TOPBAR_TRIGGER_BASE + 3),
        (Kind::Label, "Hover delay · 180 ms", LBL_TOPBAR_DELAY),
        (Kind::Slider, "", SLD_TOPBAR_DELAY),
        (Kind::Button, "None · Click to set hotkey", BTN_TOPBAR_HOTKEY),
        (Kind::Button, "Clear", BTN_TOPBAR_HOTKEY_CLEAR),
        (Kind::Button, "Top L", BTN_TOPBAR_POS_BASE),
        (Kind::Button, "Top C", BTN_TOPBAR_POS_BASE + 1),
        (Kind::Button, "Top R", BTN_TOPBAR_POS_BASE + 2),
        (Kind::Button, "Left", BTN_TOPBAR_POS_BASE + 3),
        (Kind::Button, "Bot L", BTN_TOPBAR_POS_BASE + 4),
        (Kind::Button, "Bot C", BTN_TOPBAR_POS_BASE + 5),
        (Kind::Button, "Bot R", BTN_TOPBAR_POS_BASE + 6),
        (Kind::Button, "Right", BTN_TOPBAR_POS_BASE + 7),
        (Kind::Label, "Tip: Click and drag the Island anywhere anytime", LBL_TOPBAR_POS_HINT),
        (Kind::Button, "Reset Position", BTN_TOPBAR_POS_RESET),
        (Kind::Button, "Island Only", BTN_TOPBAR_NOTIF_MODE_BASE),
        (Kind::Button, "Both", BTN_TOPBAR_NOTIF_MODE_BASE + 1),
        (Kind::Button, "Windows Only", BTN_TOPBAR_NOTIF_MODE_BASE + 2),
        (Kind::Button, "[x] Live downloads", CHK_TOPBAR_DOWNLOADS),
        (Kind::Button, "[x] Live calls", CHK_TOPBAR_LIVE_CALLS),
        (Kind::Edit, "", EDT_TOPBAR_HIDE_APPS),
        (Kind::Edit, "", EDT_TOPBAR_MOVE_APPS),
        (Kind::Button, "Top L", BTN_TOPBAR_MOVEPOS_BASE),
        (Kind::Button, "Top C", BTN_TOPBAR_MOVEPOS_BASE + 1),
        (Kind::Button, "Top R", BTN_TOPBAR_MOVEPOS_BASE + 2),
        (Kind::Button, "Left", BTN_TOPBAR_MOVEPOS_BASE + 3),
        (Kind::Button, "Bot L", BTN_TOPBAR_MOVEPOS_BASE + 4),
        (Kind::Button, "Bot C", BTN_TOPBAR_MOVEPOS_BASE + 5),
        (Kind::Button, "Bot R", BTN_TOPBAR_MOVEPOS_BASE + 6),
        (Kind::Button, "Right", BTN_TOPBAR_MOVEPOS_BASE + 7),
        (Kind::Label, "Examples: chrome, brave, code (press Enter to save)", LBL_TOPBAR_APPS_TIP),
        (Kind::Button, "[ ] All monitors", CHK_TOPBAR_ALL_MONS),
        (Kind::Button, "[x] Hide in fullscreen", CHK_TOPBAR_HIDE_FS),
        (Kind::Label, "Bar height · 32 px", LBL_TOPBAR_HEIGHT),
        (Kind::Slider, "", SLD_TOPBAR_HEIGHT),
        (Kind::Button, "[x] Enable Taskbar Stats", CHK_HUD_ENABLED),
        (Kind::Button, "Reset", BTN_HUD_RESET),
        (Kind::Label, "Taskbar Live Stats active", LBL_HUD_STATUS),
        (Kind::Button, "[x] CPU monitor", CHK_HUD_CPU),
        (Kind::Button, "[x] RAM memory", CHK_HUD_RAM),
        (Kind::Button, "[x] GPU engine", CHK_HUD_GPU),
        (Kind::Button, "[x] Network speed", CHK_HUD_NET),
        (Kind::Button, "[x] SSD / Disk", CHK_HUD_SSD),
        (Kind::Combo, "", CMB_HUD_CPU_UNIT),
        (Kind::Combo, "", CMB_HUD_RAM_UNIT),
        (Kind::Combo, "", CMB_HUD_GPU_UNIT),
        (Kind::Combo, "", CMB_HUD_NET_UNIT),
        (Kind::Combo, "", CMB_HUD_SSD_UNIT),
        (Kind::Combo, "", CMB_HUD_SSD_DRIVE),
        (Kind::Button, "Minimal", BTN_HUD_STYLE_BASE),
        (Kind::Button, "Bento Glass", BTN_HUD_STYLE_BASE + 1),
        (Kind::Button, "Dot Matrix", BTN_HUD_STYLE_BASE + 2),
        (Kind::Button, "Monochrome", BTN_HUD_THEME_BASE),
        (Kind::Button, "Status LED", BTN_HUD_THEME_BASE + 1),
        (Kind::Button, "Wallpaper", BTN_HUD_THEME_BASE + 2),
        (Kind::Button, "[ ] Dot-Matrix Clock", CHK_HUD_CLOCK),
        (Kind::Button, "[ ] Battery Ring", CHK_HUD_BATTERY),
        (Kind::Button, "0.5s Fast", BTN_HUD_RATE_BASE),
        (Kind::Button, "1s Normal", BTN_HUD_RATE_BASE + 1),
        (Kind::Button, "2s Eco", BTN_HUD_RATE_BASE + 2),
        (Kind::Button, "[ ] Compact layout", CHK_HUD_COMPACT),
        (Kind::Button, "[ ] Offset for Widgets", CHK_HUD_AVOID_WIDGETS),
        (Kind::Button, "[x] Enable Start Menu", CHK_SM_ENABLED),
        (Kind::Button, "Reset", BTN_SM_RESTORE),
        (Kind::Label, "Default Windows Start Menu", LBL_SM_STATUS),
        (Kind::Button, "Bento", BTN_SM_STYLE_BASE),
        (Kind::Button, "Frosted", BTN_SM_STYLE_BASE + 1),
        (Kind::Button, "Crystal", BTN_SM_STYLE_BASE + 2),
        (Kind::Button, "Docked", BTN_SM_STYLE_FLOATING),
        (Kind::Button, "Wireframe", BTN_SM_STYLE_FRAME),
        (Kind::Button, "Obsidian", BTN_SM_STYLE_OBSIDIAN),
        (Kind::Label, "Surface tint · 0% (Crystal)", LBL_SM_OPACITY),
        (Kind::Slider, "", SLD_SM_OPACITY),
        (Kind::Button, "Compact", BTN_SM_SIZE_BASE),
        (Kind::Button, "Standard", BTN_SM_SIZE_BASE + 1),
        (Kind::Button, "Wide", BTN_SM_SIZE_BASE + 2),
        (Kind::Button, "Minimal", BTN_SM_MINIMAL_PRESET),
        (Kind::Button, "[x] Pinned only", CHK_SM_HIDE_REC),
        (Kind::Button, "[x] Hide All Apps", CHK_SM_HIDE_ALL),
        (Kind::Button, "[ ] Hide search bar", CHK_SM_HIDE_SEARCH),
        (Kind::Button, "[ ] Hide power & account", CHK_SM_HIDE_FOOTER),
        (Kind::Button, "[ ] Quick power buttons", CHK_SM_POWER_BUTTONS),
        (Kind::Label, "Corner roundness · 28 px", LBL_SM_RADIUS),
        (Kind::Slider, "", SLD_SM_RADIUS),
        (Kind::Label, "Float gap · 0 px", LBL_SM_FLOAT_GAP),
        (Kind::Slider, "", SLD_SM_FLOAT_GAP),
        (Kind::Button, "[x] Enable Panels", CHK_PNL_ENABLED),
        (Kind::Button, "Reset", BTN_PNL_RESTORE),
        (Kind::Label, "Ready · Notification & Control Center", LBL_PNL_STATUS),
        (Kind::Label, "Tint · 24%", LBL_PNL_OPACITY),
        (Kind::Slider, "", SLD_PNL_OPACITY),
        (Kind::Label, "Blur · 18 px", LBL_PNL_BLUR),
        (Kind::Slider, "", SLD_PNL_BLUR),
        (Kind::Label, "Corners · 18 px", LBL_PNL_RADIUS),
        (Kind::Slider, "", SLD_PNL_RADIUS),
        (Kind::Button, "Rounded", BTN_PNL_TILE_BASE),
        (Kind::Button, "Pill", BTN_PNL_TILE_BASE + 1),
        (Kind::Button, "Sharp", BTN_PNL_TILE_BASE + 2),
        (Kind::Button, "[x] Notifications & Cal.", CHK_PNL_NOTIFS),
        (Kind::Button, "[x] Control Center", CHK_PNL_CC),
        (Kind::Button, "[x] Toasts", CHK_PNL_TOASTS),
        (Kind::Button, "[ ] Hide Focus bar", CHK_PNL_HIDE_FOCUS),
        (Kind::Button, "[x] Clean scrollbars", CHK_PNL_HIDE_SCROLL),
        (Kind::Button, "[ ] Hide pager dots", CHK_PNL_HIDE_PIPS),
        (Kind::Button, "[x] Enable Explorer", CHK_EXP_ENABLED),
        (Kind::Button, "Reset", BTN_EXP_RESTORE),
        (Kind::Label, "Ready · Open File Explorer to attach", LBL_EXP_STATUS),
        (Kind::Label, "Blur · 16 px", LBL_EXP_BLUR),
        (Kind::Slider, "", SLD_EXP_BLUR),
        (Kind::Label, "Tint · 14%", LBL_EXP_OPACITY),
        (Kind::Slider, "", SLD_EXP_OPACITY),
        (Kind::Label, "Corners · 10 px", LBL_EXP_RADIUS),
        (Kind::Slider, "", SLD_EXP_RADIUS),
        (Kind::Button, "Capsule", BTN_EXP_DRIVE_BASE),
        (Kind::Button, "Segs", BTN_EXP_DRIVE_BASE + 1),
        (Kind::Button, "Line", BTN_EXP_DRIVE_BASE + 2),
        (Kind::Button, "Angled", BTN_EXP_DRIVE_BASE + 3),
        (Kind::Button, "Classic", BTN_EXP_DRIVE_BASE + 4),
        (Kind::Button, "Default", BTN_EXP_ICON_BASE),
        (Kind::Button, "Pill", BTN_EXP_ICON_BASE + 1),
        (Kind::Button, "[x] Clean scrollbars", CHK_EXP_SCROLL),
        (Kind::Button, "[ ] Hide cmd dividers", CHK_EXP_DIVIDERS),
        (Kind::Button, "[ ] Compact tabs", CHK_EXP_COMPACT_TABS),
        (Kind::Edit, "", EDT_EXP_GLASS_EXE),
        (Kind::Button, "+ Add", BTN_EXP_GLASS_ADD),
        (Kind::Button, "Remove", BTN_EXP_GLASS_DEL),
        (Kind::Button, "Acrylic", BTN_EXP_GLASS_BACKDROP_BASE),
        (Kind::Button, "Mica", BTN_EXP_GLASS_BACKDROP_BASE + 1),
        (Kind::Button, "Tabbed", BTN_EXP_GLASS_BACKDROP_BASE + 2),
        (Kind::Label, "Opacity · 90%", LBL_EXP_GLASS_OPACITY),
        (Kind::Slider, "", SLD_EXP_GLASS_OPACITY),
        (Kind::List, "", LST_EXP_GLASS_APPS),
        (Kind::Button, "+ HTML Widget", BTN_WGT_ADD_HTML),
        (Kind::Button, "[ ] Enable Desktop Widgets", CHK_WGT_ENABLED),
        (Kind::Button, "Lock All", BTN_WGT_LOCK_ALL),
        (Kind::Label, "Desktop Widgets off · Pick a widget below", LBL_WGT_STATUS),
        (Kind::Button, "All", BTN_WGT_CAT_ALL),
        (Kind::Button, WGT_CATEGORIES[0].1, BTN_WGT_CAT_BASE),
        (Kind::Button, WGT_CATEGORIES[1].1, BTN_WGT_CAT_BASE + 1),
        (Kind::Button, WGT_CATEGORIES[2].1, BTN_WGT_CAT_BASE + 2),
        (Kind::Button, WGT_CATEGORIES[3].1, BTN_WGT_CAT_BASE + 3),
        (Kind::Button, WGT_CATEGORIES[4].1, BTN_WGT_CAT_BASE + 4),
        (Kind::Button, WGT_CATEGORIES[5].1, BTN_WGT_CAT_FOCUS),
        (Kind::List, "", LST_WGT_CATALOG),
        (Kind::Button, "+ Add to Desktop", BTN_WGT_ADD),
        (Kind::Button, "Starter Pack", BTN_WGT_STARTER),
        (Kind::List, "", LST_WGT_ACTIVE),
        (Kind::Button, "Hide", BTN_WGT_TOGGLE_VIS),
        (Kind::Button, "Remove", BTN_WGT_REMOVE),
        (Kind::Button, "Clear All", BTN_WGT_CLEAR_ALL),
        (Kind::Button, "Save Set", BTN_WGT_SAVE_PRESET),
        (Kind::Button, "Link Set", BTN_WGT_LINK_PRESET),
        (Kind::Combo, "", CMB_WGT_VISIBILITY),
        (Kind::Label, "Select an active widget", LBL_WGT_SELECTED),
        (Kind::Button, "[ ] Lock widget", CHK_WGT_LOCK_ONE),
        (Kind::Button, "[x] Auto-snap", CHK_WGT_AUTO_SNAP),
        (Kind::Button, "Center", BTN_WGT_SNAP_CENTER),
        (Kind::Button, WGT_UI_SURFACES[0].1, BTN_WGT_SURF_BASE),
        (Kind::Button, WGT_UI_SURFACES[1].1, BTN_WGT_SURF_BASE + 1),
        (Kind::Button, WGT_UI_SURFACES[2].1, BTN_WGT_SURF_BASE + 2),
        (Kind::Button, WGT_UI_SURFACES[3].1, BTN_WGT_SURF_BASE + 3),
        (Kind::Button, WIDGET_ACCENT_PRESETS[0].0, BTN_WGT_ACCENT_BASE),
        (Kind::Button, WIDGET_ACCENT_PRESETS[1].0, BTN_WGT_ACCENT_BASE + 1),
        (Kind::Button, WIDGET_ACCENT_PRESETS[2].0, BTN_WGT_ACCENT_BASE + 2),
        (Kind::Button, WIDGET_ACCENT_PRESETS[3].0, BTN_WGT_ACCENT_BASE + 3),
        (Kind::Button, WIDGET_ACCENT_PRESETS[4].0, BTN_WGT_ACCENT_BASE + 4),
        (Kind::Button, WIDGET_ACCENT_PRESETS[5].0, BTN_WGT_ACCENT_BASE + 5),
        (Kind::Combo, "", CMB_WGT_TEXT_MODE),
        (Kind::Combo, "", CMB_WGT_SNAP),
        (Kind::Label, "Scale · 100%", LBL_WGT_SCALE),
        (Kind::Slider, "", SLD_WGT_SCALE),
        (Kind::Label, "Surface Opacity · 85%", LBL_WGT_OPACITY),
        (Kind::Slider, "", SLD_WGT_OPACITY),
        (Kind::Label, "Widget Option", LBL_WGT_PARAM),
        (Kind::Edit, "", EDT_WGT_PARAM),
        (Kind::Button, "Save", BTN_WGT_PARAM_SAVE),
        (Kind::Button, "Browse…", BTN_WGT_PARAM_BROWSE),
        (Kind::Button, "Reset", BTN_WGT_PARAM_RESET),
    ]
}

impl App {
    fn create_controls(&mut self) {
        let specs = control_specs();
        self.init_controls_from(specs);
    }

    fn init_controls_from(&mut self, specs: Vec<(Kind, &'static str, i32)>) {
        for (kind, title, id) in specs {
            self.add(kind, title, id);
        }
        for (index, link) in SocialLinks::all.iter().enumerate() {
            let widget = self.add(Kind::Button, link.name, SOCIAL_BUTTON_BASE + index as i32);
            widget.name = link.name.into();
            widget.hint = link.subtitle.into();
        }
        for (index, source) in WallpaperSources::all.iter().enumerate() {
            let widget = self.add(Kind::Button, source.name, WALLPAPER_SOURCE_BASE + index as i32);
            widget.name = source.name.into();
            widget.hint = source.subtitle.into();
        }
        if let Some(widget) = self.control_mut(SUPPORT_BUTTON) {
            widget.name = "Support Lite Wallpaper (Buy Me a Coffee)".into();
            widget.hint = SUPPORT_LINK.subtitle.into();
        }
        if let Some(widget) = self.control_mut(FULLSCREEN_COMBO) {
            widget.items = vec![
                "Pause wallpaper".into(),
                "Keep running".into(),
                "Release resources".into(),
            ];
        }
        if let Some(widget) = self.control_mut(FOCUS_COMBO) {
            widget.items = vec!["Keep running".into(), "Pause wallpaper".into()];
        }
        if let Some(widget) = self.control_mut(COVERED_COMBO) {
            widget.items = vec!["Pause automatically".into(), "Keep running".into()];
        }
        if let Some(widget) = self.control_mut(POWER_COMBO) {
            widget.items = vec![
                "Normal".into(),
                "Reduce (half speed)".into(),
                "Pause wallpaper".into(),
            ];
        }
        if let Some(widget) = self.control_mut(SORT_COMBO) {
            widget.items = vec!["Manual".into(), "Name".into(), "Recent".into()];
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(PRESET_COMBO) {
            widget.items = vec![
                "Auto (Adaptive)".into(),
                "Eco (Ultra-Light)".into(),
                "Quality (No Scaling)".into(),
                "Always running".into(),
                "Custom".into(),
            ];
            widget.selected = 4;
        }
        let optimizer_index = if self.optimizer_choice == "quality" {
            2
        } else if self.optimizer_choice == "balanced" {
            1
        } else {
            0
        };
        if let Some(widget) = self.control_mut(OPTIMIZER_PRESET) {
            widget.items = vec![
                "Efficiency · up to 30 FPS".into(),
                "Balanced · monitor size".into(),
                "High quality · up to 4K".into(),
            ];
            widget.selected = optimizer_index;
        }
        let mode_index = match self.monitor_mode.as_str() {
            "duplicate" => 1,
            "span" => 2,
            _ => 0,
        };
        if let Some(widget) = self.control_mut(MONITOR_MODE_COMBO) {
            widget.items = vec![
                "Per-Monitor (Independent)".into(),
                "Duplicate (All Displays)".into(),
                "Span (Ultra-Wide)".into(),
            ];
            widget.selected = mode_index;
        }
        if let Some(widget) = self.control_mut(SEARCH_BOX) {
            widget.hint = "Search…".into();
            widget.name = "Search wallpapers".into();
        }
        if let Some(widget) = self.control_mut(SPEED_SLIDER) {
            widget.low = 100;
            widget.high = 4000;
            widget.value = 1000;
        }
        let audio_volume = self.settings.audio.volume.clamp(0, 100);
        if let Some(widget) = self.control_mut(AUDIO_VOLUME) {
            widget.low = 0;
            widget.high = 100;
            widget.value = audio_volume;
        }
        for index in 0..5 {
            if let Some(widget) = self.control_mut(VISUAL_BRIGHTNESS + index) {
                widget.low = if index == 4 { 0 } else { -100 };
                widget.high = 100;
            }
        }
        if let Some(widget) = self.control_mut(PLAYLIST_INTERVAL) {
            widget.limit = 5;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_NAME) {
            widget.limit = 128;
            widget.hint = "Playlist name".into();
        }
        if let Some(widget) = self.control_mut(SPEED_VALUE) {
            widget.limit = 5;
        }
        if let Some(widget) = self.control_mut(HOTKEY_SCHEME_COMBO) {
            widget.items = vec![
                "Ctrl + Alt".into(),
                "Ctrl + Shift".into(),
                "Alt + Shift".into(),
                "Win + Alt".into(),
            ];
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(PAUSE_APPS_EDIT) {
            widget.limit = 512;
            widget.hint = "e.g. obs64.exe, blender.exe, game.exe".into();
        }
        if let Some(widget) = self.control_mut(AUTO_SWITCH_MODE) {
            widget.items = vec![
                "Off".into(),
                "Windows Theme".into(),
                "Day/Night Schedule".into(),
            ];
            widget.selected = 0;
        }
        let hour_labels: Vec<String> = (0..24).map(|h| format!("{h:02}:00")).collect();
        if let Some(widget) = self.control_mut(AUTO_SWITCH_HOURS) {
            widget.items = hour_labels.clone();
            widget.selected = 6;
        }
        if let Some(widget) = self.control_mut(AUTO_SWITCH_NIGHT_HOUR) {
            widget.items = hour_labels;
            widget.selected = 18;
        }
        let tb_opacity = i32::from(self.taskbar.opacity);
        let tb_rim = i32::from(self.taskbar.rim_intensity);
        let tb_radius = i32::from(self.taskbar.corner_radius);
        let sm_opacity = i32::from(self.start_menu.opacity);
        let sm_radius = i32::from(self.start_menu.corner_radius);
        let sm_float_gap = i32::from(self.start_menu.float_gap);
        let pnl_opacity = i32::from(self.shell_panels.opacity);
        let pnl_blur = i32::from(self.shell_panels.blur_amount);
        let pnl_radius = i32::from(self.shell_panels.corner_radius);
        let exp_blur = i32::from(self.explorer.blur_amount);
        let exp_opacity = i32::from(self.explorer.opacity);
        let exp_radius = i32::from(self.explorer.corner_radius);
        for (id, low, high, value) in [
            (SLD_PNL_OPACITY, 0, 100, pnl_opacity),
            (SLD_PNL_BLUR, 0, 40, pnl_blur),
            (SLD_PNL_RADIUS, 0, 28, pnl_radius),
            (SLD_EXP_BLUR, 0, 40, exp_blur),
            (SLD_EXP_OPACITY, 0, 100, exp_opacity),
            (SLD_EXP_RADIUS, 0, 20, exp_radius),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.low = low;
                widget.high = high;
                widget.value = value;
            }
        }
        let rw_radius = i32::from(self.radial.radius_dip);
        let rw_dwell = i32::from(self.radial.dwell_ms);
        if let Some(widget) = self.control_mut(SLD_TB_OPACITY) {
            widget.low = 0;
            widget.high = 100;
            widget.value = tb_opacity;
        }
        if let Some(widget) = self.control_mut(SLD_TB_RIM) {
            widget.low = 0;
            widget.high = 100;
            widget.value = tb_rim;
        }
        if let Some(widget) = self.control_mut(SLD_TB_RADIUS) {
            widget.low = 0;
            widget.high = 24;
            widget.value = tb_radius;
        }
        let tb_dock_scale = i32::from(self.taskbar.dock_max_scale_pct);
        let tb_height = if self.taskbar.height_px == 0 {
            32
        } else {
            i32::from(self.taskbar.height_px)
        };
        let tb_icon_scale = i32::from(self.taskbar.icon_scale_pct);
        let tb_tray_space = i32::from(self.taskbar.tray_icon_spacing);
        let tb_overflow_cols = if self.taskbar.overflow_grid_cols == 0 {
            2
        } else {
            i32::from(self.taskbar.overflow_grid_cols)
        };
        if let Some(widget) = self.control_mut(SLD_TB_DOCK_SCALE) {
            widget.low = 110;
            widget.high = 155;
            widget.value = tb_dock_scale;
        }
        if let Some(widget) = self.control_mut(SLD_TB_HEIGHT) {
            widget.low = 32;
            widget.high = 68;
            widget.value = tb_height;
        }
        if let Some(widget) = self.control_mut(SLD_TB_ICON_SCALE) {
            widget.low = 75;
            widget.high = 140;
            widget.value = tb_icon_scale;
        }
        if let Some(widget) = self.control_mut(SLD_TB_TRAY_SPACE) {
            widget.low = 0;
            widget.high = 16;
            widget.value = tb_tray_space;
        }
        if let Some(widget) = self.control_mut(SLD_TB_OVERFLOW_COLS) {
            widget.low = 2;
            widget.high = 8;
            widget.value = tb_overflow_cols;
        }
        let bar_opacity = i32::from(self.top_bar.opacity);
        let bar_height = i32::from(self.top_bar.height_px);
        if let Some(widget) = self.control_mut(SLD_TOPBAR_OPACITY) {
            widget.low = 0;
            widget.high = 100;
            widget.value = bar_opacity;
        }
        if let Some(widget) = self.control_mut(SLD_TOPBAR_HEIGHT) {
            widget.low = 28;
            widget.high = 44;
            widget.value = bar_height;
        }
        let cursor_size = i32::from(self.cursor.size_px);
        if let Some(widget) = self.control_mut(SLD_CURSOR_SIZE) {
            widget.low = 24;
            widget.high = 64;
            widget.value = cursor_size;
        }
        let cursor_text_pct = i32::from(self.cursor.text_size_pct);
        if let Some(widget) = self.control_mut(SLD_CURSOR_TEXT_SIZE) {
            widget.low = 50;
            widget.high = 100;
            widget.value = cursor_text_pct;
        }
        if let Some(widget) = self.control_mut(SLD_SM_OPACITY) {
            widget.low = 0;
            widget.high = 100;
            widget.value = sm_opacity;
        }
        if let Some(widget) = self.control_mut(SLD_SM_RADIUS) {
            widget.low = 0;
            widget.high = 28;
            widget.value = sm_radius;
        }
        if let Some(widget) = self.control_mut(SLD_SM_FLOAT_GAP) {
            widget.low = 0;
            widget.high = 24;
            widget.value = sm_float_gap;
        }
        if let Some(widget) = self.control_mut(SLD_RADIAL_RADIUS) {
            widget.low = 105;
            widget.high = 190;
            widget.value = rw_radius;
        }
        if let Some(widget) = self.control_mut(SLD_RADIAL_DWELL) {
            widget.low = 80;
            widget.high = 600;
            widget.value = rw_dwell;
        }
        if let Some(widget) = self.control_mut(CMB_RADIAL_ANIM) {
            widget.items = vec![
                "Instant".into(),
                "Snappy".into(),
                "Smooth".into(),
                "Cinematic".into(),
            ];
            widget.selected = 1;
        }
        if let Some(widget) = self.control_mut(CMB_HUD_CPU_UNIT) {
            widget.items = CPU_UNITS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_HUD_RAM_UNIT) {
            widget.items = RAM_UNITS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_HUD_GPU_UNIT) {
            widget.items = GPU_UNITS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_HUD_NET_UNIT) {
            widget.items = NET_UNITS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_HUD_SSD_UNIT) {
            widget.items = SSD_UNITS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        let detected_drives = litewall_win::telemetry::enumerate_fixed_drive_letters();
        let mut drive_values = vec!["all".to_string()];
        let mut drive_labels = if detected_drives.len() >= 2 {
            vec![format!(
                "All Drives ({} & {})",
                detected_drives[0], detected_drives[1]
            )]
        } else {
            vec!["All Drives".to_string()]
        };
        for drv in detected_drives {
            drive_labels.push(format!("SSD ({drv})"));
            drive_values.push(drv);
        }
        self.hud_drive_choices = drive_values;
        if let Some(widget) = self.control_mut(CMB_HUD_SSD_DRIVE) {
            widget.items = drive_labels;
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_WGT_TEXT_MODE) {
            widget.items = WIDGET_TEXT_MODES.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_WGT_SNAP) {
            widget.items = WIDGET_SNAP_PRESETS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_WGT_VISIBILITY) {
            widget.items = WIDGET_VISIBILITY_RULES
                .iter()
                .map(|&(_, l)| l.into())
                .collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_LS_IDLE) {
            widget.items = LOCK_IDLE_OPTIONS
                .iter()
                .map(|&(_, l)| l.into())
                .collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_LS_CLOCK_STYLE) {
            widget.items = LOCK_CLOCK_STYLES
                .iter()
                .map(|&(_, l)| l.into())
                .collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_LS_SURFACE) {
            widget.items = LOCK_WIDGET_SURFACES
                .iter()
                .map(|&(_, l)| l.into())
                .collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_PLAYLIST_MODE) {
            widget.items = PLAYLIST_ROTATION_MODES
                .iter()
                .map(|&(_, l)| l.into())
                .collect();
            widget.selected = 1;
        }
        if let Some(widget) = self.control_mut(SLD_WGT_SCALE) {
            widget.low = 70;
            widget.high = 180;
            widget.value = 100;
        }
        if let Some(widget) = self.control_mut(SLD_WGT_OPACITY) {
            widget.low = 0;
            widget.high = 100;
            widget.value = 85;
        }
        if let Some(widget) = self.control_mut(EDT_WGT_PARAM) {
            widget.limit = 320;
            widget.hint = "Widget option…".into();
        }
        if let Some(widget) = self.control_mut(SLD_TOPBAR_DELAY) {
            widget.low = 0;
            widget.high = 1000;
            widget.value = 180;
        }
        if let Some(widget) = self.control_mut(EDT_TOPBAR_HIDE_APPS) {
            widget.limit = 320;
            widget.hint = "e.g. chrome, brave".into();
        }
        if let Some(widget) = self.control_mut(EDT_TOPBAR_MOVE_APPS) {
            widget.limit = 320;
            widget.hint = "e.g. chrome, brave, code".into();
        }
        if let Some(widget) = self.control_mut(EDT_EXP_GLASS_EXE) {
            widget.limit = 96;
            widget.hint = "e.g. notepad.exe".into();
        }
        if let Some(widget) = self.control_mut(SLD_EXP_GLASS_OPACITY) {
            widget.low = 55;
            widget.high = 100;
            widget.value = 90;
        }
        for (id, name) in [
            (OUTPUT_COMBO, "Display"),
            (MONITOR_MODE_COMBO, "Multi-monitor mode"),
            (FIT_CENTER, "Center"),
            (ROT_0, "Rotate 0 degrees"),
            (ROT_90, "Rotate 90 degrees"),
            (ROT_180, "Rotate 180 degrees"),
            (ROT_270, "Rotate 270 degrees"),
            (FPS_CAP_NATIVE, "Native FPS"),
            (FPS_CAP_30, "30 FPS cap"),
            (FPS_CAP_60, "60 FPS cap"),
            (FPS_CAP_120, "120 FPS cap"),
            (TRANSITION_OFF, "Instant switch (no crossfade)"),
            (TRANSITION_300, "300 ms crossfade transition"),
            (TRANSITION_500, "500 ms crossfade transition"),
            (TRANSITION_1000, "1 second crossfade transition"),
            (AUDIO_MUTE, "Mute wallpaper audio"),
            (AUDIO_VOLUME, "Audio volume"),
            (AUDIO_AUTO_OTHER, "Auto-mute on other app audio"),
            (AUDIO_AUTO_FS, "Auto-mute in fullscreen"),
            (FULLSCREEN_COMBO, "Fullscreen or maximized app policy"),
            (FOCUS_COMBO, "Focused app policy"),
            (COVERED_COMBO, "Covered desktop policy"),
            (POWER_COMBO, "Battery and Energy Saver policy"),
            (SORT_COMBO, "Library sort"),
            (PRESET_COMBO, "Performance preset"),
            (PLAYLIST_COMBO, "Playlist"),
            (PLAYLIST_ITEMS, "Playlist items"),
            (PLAYLIST_NAME, "Playlist name"),
            (PLAYLIST_INTERVAL, "Rotation seconds"),
            (SEARCH_BOX, "Search wallpapers"),
            (OPTIMIZER_PRESET, "Optimizer preset"),
            (AUTO_OPTIMIZE_TOGGLE, "Automatic wallpaper optimization on Apply"),
            (REFRESH_STATUS, "Refresh status"),
            (INSPECTOR_PLAYBACK, "Playback controls"),
            (INSPECTOR_ADJUST, "Visual and audio adjustments"),
            (SPEED_RESET, "Reset playback speed to 1×"),
            (FAVORITE_BUTTON, "Favorite wallpaper"),
            (PIN_BUTTON, "Pin wallpaper"),
            (LIBRARY_UP, "Move wallpaper up"),
            (LIBRARY_DOWN, "Move wallpaper down"),
            (REMOVE_ITEM, "Remove wallpaper"),
            (HOTKEYS_TOGGLE, "Toggle global hotkeys"),
            (HOTKEY_SCHEME_COMBO, "Hotkey modifier scheme"),
            (PAUSE_APPS_EDIT, "Processes that pause wallpaper"),
            (PAUSE_APPS_SAVE, "Apply pause app rules"),
            (PAUSE_APPS_CYCLE, "Cycle pause app presets"),
            (AUTO_SWITCH_MODE, "Auto-switch mode"),
            (AUTO_SWITCH_HOURS, "Day auto-switch start hour"),
            (AUTO_SWITCH_NIGHT_HOUR, "Night auto-switch start hour"),
            (SET_DAY_WALLPAPER, "Assign current wallpaper to Day or Light slot"),
            (CLEAR_DAY_WALLPAPER, "Clear Day or Light wallpaper slot"),
            (SET_NIGHT_WALLPAPER, "Assign current wallpaper to Night or Dark slot"),
            (CLEAR_NIGHT_WALLPAPER, "Clear Night or Dark wallpaper slot"),
            (TAB_DESKTOP, "Desktop studio: Custom taskbar and Radial app launcher"),
            (WHEEL_BUTTON, "Open Radial App Launcher"),
            (CHK_TB_ENABLED, "Enable custom taskbar"),
            (BTN_TB_RESTORE, "Reset taskbar to default"),
            (BTN_TB_STYLE_BASE, "Clear transparent taskbar over your wallpaper"),
            (BTN_TB_STYLE_BASE + 1, "Unified center dock merging apps and system tray into one frosted pill"),
            (BTN_TB_STYLE_BASE + 2, "Individual floating frosted glass tiles for apps and system tray modules"),
            (BTN_TB_STYLE_ISLANDS, "Smooth centered floating glass islands with 3D shadows and live telemetry pills"),
            (BTN_TB_STYLE_SHELF, "Bottom-anchored curved frosted glass shelf"),
            (BTN_TB_STYLE_NOTCH, "Bottom-anchored matte black OLED center notch"),
            (SLD_TB_OPACITY, "Taskbar tint strength"),
            (SLD_TB_RIM, "Taskbar border and hairline glow intensity"),
            (CHK_TB_FLOATING, "Floating rounded taskbar shape"),
            (CHK_TB_HIDE_BORDER, "Hide top taskbar hairline"),
            (CHK_TB_MAXIMIZED, "Make taskbar solid when a window is maximized"),
            (CHK_TB_ADAPTIVE_FROST, "Enable adaptive backdrop blur frost on glass taskbar styles"),
            (CHK_TB_COMPACT, "Tighten vertical padding on floating taskbar styles"),
            (SLD_TB_RADIUS, "Floating taskbar corner roundness"),
            (BTN_TB_SUBTAB_STYLE, "Taskbar style and visual presets"),
            (BTN_TB_SUBTAB_TWEAKS, "App grouping, hover dock zoom, sizing, and system tray tweaks"),
            (BTN_TB_COMBINE_BASE, "Show compact icons only and group matching windows"),
            (BTN_TB_COMBINE_BASE + 1, "Show window labels until the taskbar fills up"),
            (BTN_TB_COMBINE_BASE + 2, "Never group buttons — always show app titles"),
            (CHK_TB_DOCK_ANIM, "Smooth macOS-style dock magnification on hover"),
            (SLD_TB_DOCK_SCALE, "Maximum icon magnification percentage on hover"),
            (SLD_TB_HEIGHT, "Custom taskbar height in DIPs (leftmost for Auto)"),
            (SLD_TB_ICON_SCALE, "Taskbar icon scale percentage"),
            (CHK_TB_HIDE_DESKTOP, "Hide the Show Desktop corner sliver"),
            (CHK_TB_HIDE_BELL, "Hide the Notification Center bell icon"),
            (CHK_TB_HIDE_CLOCK, "Hide the taskbar clock"),
            (CHK_TB_HIDE_INPUT, "Hide the language / keyboard switcher"),
            (CHK_TB_HIDE_CHEVRON, "Hide the hidden-icons overflow chevron"),
            (SLD_TB_TRAY_SPACE, "Extra horizontal spacing between tray icons"),
            (SLD_TB_OVERFLOW_COLS, "Columns in hidden-icons overflow popup (leftmost for Auto)"),
            (CHK_RADIAL_ENABLED, "Enable Radial App Launcher"),
            (BTN_RADIAL_OPEN, "Open Radial App Launcher now"),
            (CHK_RADIAL_FLICK, "Launch when cursor flicks past outer edge"),
            (CHK_RADIAL_FLOATING_BTN, "Show minimal floating desktop launcher tab"),
            (CHK_RADIAL_HIDE_OVERLAP, "Hide floating launcher tab whenever an app window overlaps it"),
            (CHK_RADIAL_HIDE_FULLSCREEN, "Hide floating tab and wheel when a fullscreen app or game is active"),
            (CMB_RADIAL_ANIM, "Launcher spring animation speed"),
            (BTN_RADIAL_TRIGGER, "Click to record any key or mouse shortcut"),
            (SLD_RADIAL_RADIUS, "Launcher icon spread in DIPs"),
            (SLD_RADIAL_DWELL, "Dwell launch timeout in milliseconds"),
            (RADIAL_ITEMS_LIST, "Shortcuts shown on Radial App Launcher"),
            (BTN_RADIAL_ADD_APP, "Add application or shortcut to Launcher"),
            (BTN_RADIAL_ADD_FOLDER, "Add folder to Launcher"),
            (BTN_RADIAL_ADD_PRESET, "Add preset action or tool to Launcher"),
            (BTN_RADIAL_ITEM_UP, "Move selected shortcut earlier"),
            (BTN_RADIAL_ITEM_REMOVE, "Remove selected shortcut"),
            (BTN_RADIAL_RESET, "Reset launcher shortcuts to default"),
            (BTN_DESKTOP_TAB_TB, "Taskbar customization settings"),
            (BTN_DESKTOP_TAB_TOP_BAR, "Dynamic Island and top control bar"),
            (BTN_DESKTOP_TAB_CURSORS, "8 animated custom mouse cursor packs"),
            (CHK_CURSOR_ENABLED, "Enable animated custom mouse cursor pack"),
            (BTN_CURSOR_RESTORE, "Restore default Windows cursors"),
            (BTN_CURSOR_PACK_NATIVE, "Keep native Windows cursors while keeping ripple or trail FX"),
            (BTN_CURSOR_PACK_CUSTOM, "Apply your own .cur/.ani cursor folder"),
            (BTN_CURSOR_BROWSE, "Choose a folder containing .cur or .ani cursor files"),
            (SLD_CURSOR_SIZE, "Custom cursor size in pixels (24–64)"),
            (SLD_CURSOR_TEXT_SIZE, "Text I-beam cursor scale relative to main cursor size (50–100%)"),
            (CHK_REPLACE_UNCOMPRESSED, "Remove duplicate original library entry after optimization (source files on disk stay untouched)"),
            (BTN_REMOVE_DUPLICATES, "Remove uncompressed duplicate entries from Library when an optimized copy exists (files on disk stay untouched)"),
            (CHK_CURSOR_RIPPLE, "Show lightweight click ripple FX overlay"),
            (CHK_CURSOR_TRAIL, "Show lightweight motion trail behind cursor"),
            (BTN_ADD_WEB_URL, "Add YouTube/web URL from clipboard (or pick local .html file)"),
            (BTN_PREFS_TAB_GENERAL, "Smart performance profiles, startup, hotkeys, and GPU optimizer"),
            (BTN_PREFS_TAB_AUTOMATION, "Per-app pause rules and Day/Night wallpaper scheduling"),
            (BTN_PREFS_TAB_ABOUT, "Curated live wallpaper sources and creator community links"),
            (BTN_IMPORT_FOLDER, "Import all supported wallpapers inside a folder"),
            (BTN_PREF_PROF_ADAPTIVE, "Recommended balanced adaptive performance profile"),
            (BTN_STUDIO_THEME_DARK, "Use monochrome Obsidian Dark Studio theme"),
            (BTN_STUDIO_THEME_LIGHT, "Use monochrome Light Studio theme"),
            (BTN_PREF_PROF_ECO, "Ultra-light efficiency profile for low GPU and battery use"),
            (BTN_PREF_PROF_CINEMA, "Maximum quality playback profile"),
            (BTN_LS_SOURCE_CURRENT, "Use your active desktop wallpaper for the Lock Screen"),
            (BTN_LS_CHOOSE_WALLPAPER, "Pick any image or video file as your dedicated Lock Screen wallpaper"),
            (BTN_TOPBAR_PREVIEW_MODE, "Toggle Dynamic Island preview between idle notch and expanded hub"),
            (BTN_DESKTOP_TAB_LOCK_SCREEN, "Lock Screen wallpaper picker, Win+L sync, and Live Lock overlay"),
            (CHK_LS_SYNC_OS, "Sync active wallpaper poster to the real Windows Win+L lock screen"),
            (BTN_LS_SYNC_NOW, "Push active poster to Windows Lock Screen now"),
            (CHK_LS_NATIVE_LIVE, "Play live video directly on Windows Win+L & boot lock screen (requires one-time Admin service)"),
            (BTN_LS_SERVICE_ACTION, "Install, remove, or reset the optional Win+L Live Engine service"),
            (CHK_LS_FAST_BOOT, "Launch wallpaper, taskbar & island immediately at logon via the service"),
            (CHK_LS_PAUSE_ON_PIN, "Pause lock screen video while the blurred PIN / password box is open"),
            (CHK_LS_LIVE_STANDBY, "Enable live animated Lock Screen standby overlay (Ctrl+Alt+L)"),
            (BTN_LS_PREVIEW_NOW, "Launch Live Standby Lock Screen overlay now"),
            (CMB_LS_IDLE, "Auto-activate Live Standby after idle duration"),
            (CHK_LS_LOCK_ON_WAKE, "Invoke LockWorkStation when waking from Live Standby"),
            (CHK_LS_ALL_MONITORS, "Cover all connected monitors in Live Standby"),
            (BTN_LS_RESET, "Reset Lock Screen settings to defaults"),
            (CMB_LS_CLOCK_STYLE, "Lock Screen clock typography"),
            (CMB_LS_SURFACE, "Lock Screen widget surface style"),
            (BTN_DESKTOP_TAB_STATS, "Left-side taskbar live hardware telemetry settings"),
            (BTN_DESKTOP_TAB_SM, "Start Menu transparency and layout settings"),
            (BTN_DESKTOP_TAB_PANELS, "Notification Center, Calendar, Toasts & Quick Settings (Control Center) Liquid Glass"),
            (BTN_DESKTOP_TAB_EXPLORER, "Deep File Explorer glass, drive storage shapes, typography & icon framing"),
            (BTN_DESKTOP_TAB_WHEEL, "Radial app and shortcut launcher wheel"),
            (CHK_TOPBAR_REACTIVE_EYES, "Eyes & Cat follow your cursor everywhere and react to typing, coding, mic/cam, clipboard, shake & idle"),
            (CHK_TOPBAR_FOCUS, "Show or hide the Focus timer & goals tab in the Dynamic Island Hub"),
            (BTN_TOPBAR_POS_RESET, "Reset Dynamic Island back to Top Center"),
            (BTN_TOPBAR_NOTIF_MODE_BASE, "Show notifications only in Dynamic Island and hide default Windows banners"),
            (BTN_TOPBAR_NOTIF_MODE_BASE + 1, "Show notifications in both Dynamic Island and default Windows banners"),
            (BTN_TOPBAR_NOTIF_MODE_BASE + 2, "Use only default Windows banners (disable Dynamic Island popups)"),
            (CHK_TOPBAR_DOWNLOADS, "Show live browser and system download progress in the Island"),
            (CHK_TOPBAR_LIVE_CALLS, "Show live call mic, speaker, and timer controls in the Island"),
            (CHK_PNL_ENABLED, "Enable glass styling for Notification Center, Toasts & Quick Settings"),
            (BTN_PNL_RESTORE, "Restore default Windows Notification & Control Center"),
            (CHK_EXP_ENABLED, "Enable deep glass, drive bar, font & icon customization for File Explorer"),
            (BTN_EXP_RESTORE, "Restore default Windows File Explorer"),
            (SNOW_BUTTON, "Toggle ambient winter snowfall effect"),
            (BTN_GUIDE, "Open animated section guide & performance tips"),
            (YT_HELP_BUTTON, "Need help? Watch setup & troubleshooting guides on YouTube (@Hasib_on)"),
            (BTN_FOOTER_AUTO_OPT, "Auto-Optimize on Apply (ON = tune heavy videos to 1080p 30 FPS for lower GPU & RAM; OFF = apply untouched original)"),
            (CHK_TOPBAR_ENABLED, "Enable Dynamic Island / Top Control Bar"),
            (BTN_TOPBAR_RESTORE, "Disable and reset Dynamic Island settings"),
            (BTN_TOPBAR_MODE_BASE, "Concave living notch flush at top edge with ears and aura glow"),
            (BTN_TOPBAR_MODE_BASE + 1, "Floating Apple-style morphing Dynamic Island"),
            (BTN_TOPBAR_MODE_SPLIT, "Dual floating twin pills that merge smoothly on hover"),
            (BTN_TOPBAR_MODE_ORB, "Minimal floating companion jewel with reactive mascot"),
            (BTN_TOPBAR_MODE_BASE + 2, "Whisper top-edge hairline revealed on top center hover"),
            (BTN_TOPBAR_SURFACE_BASE, "Tinted frosted liquid glass surface"),
            (BTN_TOPBAR_SURFACE_BASE + 1, "Auto light/dark glass adapting to your wallpaper"),
            (BTN_TOPBAR_SURFACE_BASE + 2, "Deep matte obsidian surface"),
            (BTN_TOPBAR_SURFACE_BASE + 3, "Floating typography with minimal tint"),
            (BTN_TOPBAR_SURFACE_FRAME, "Sharp transparent frame with crisp hairline"),
            (CHK_TOPBAR_SHELF, "Enable drag-and-drop File Shelf page inside Notch"),
            (CHK_TOPBAR_MINIMAL, "Shrink idle Notch to a compact pill when nothing is playing"),
            (SLD_TOPBAR_OPACITY, "Top Bar background opacity"),
            (SLD_TOPBAR_HEIGHT, "Top Bar height in pixels (28–44)"),
            (CHK_HUD_ENABLED, "Enable style-matched left-side taskbar Live Stats"),
            (BTN_HUD_RESET, "Reset Live Stats to default"),
            (CHK_HUD_CPU, "Show CPU monitor on taskbar"),
            (CHK_HUD_RAM, "Show RAM memory on taskbar"),
            (CHK_HUD_GPU, "Show GPU usage or VRAM on taskbar"),
            (CHK_HUD_NET, "Show Network upload/download speed on taskbar"),
            (CHK_HUD_SSD, "Show SSD / Disk speed or activity on taskbar"),
            (CMB_HUD_CPU_UNIT, "CPU display unit"),
            (CMB_HUD_RAM_UNIT, "RAM display format"),
            (CMB_HUD_GPU_UNIT, "GPU display format"),
            (CMB_HUD_NET_UNIT, "Network speed format"),
            (CMB_HUD_SSD_UNIT, "SSD / Disk display format"),
            (CMB_HUD_SSD_DRIVE, "Choose which SSD drive(s) to show in Free Space mode (All Drives shows C: & D:)"),
            (BTN_HUD_RATE_BASE, "Fast 0.5 second refresh interval"),
            (BTN_HUD_RATE_BASE + 1, "Balanced 1 second refresh interval"),
            (BTN_HUD_RATE_BASE + 2, "Eco 2 second refresh interval"),
            (CHK_HUD_COMPACT, "Use compact single-line metric layout"),
            (CHK_HUD_AVOID_WIDGETS, "Shift HUD right to leave space for Windows Widgets"),
            (CHK_SM_ENABLED, "Enable custom Windows 11 Start Menu"),
            (BTN_SM_RESTORE, "Reset Start Menu to default"),
            (BTN_SM_STYLE_BASE, "Liquid Bento Start Menu with frosted card sections, pill headers, and matching Search"),
            (BTN_SM_STYLE_BASE + 1, "Seamless creamy bokeh frosted glass Start Menu and matching Search"),
            (BTN_SM_STYLE_BASE + 2, "Crystal ultra-translucent glass Start Menu and matching Search"),
            (BTN_SM_STYLE_FLOATING, "Bottom-docked flat-base Start Menu with bright top crown edge"),
            (BTN_SM_STYLE_FRAME, "Sharp wireframe Start Menu with crisp white border and matching Search"),
            (BTN_SM_STYLE_OBSIDIAN, "Matte pitch-black OLED monolith Start Menu and matching Search"),
            (SLD_SM_OPACITY, "Start Menu surface tint or opacity strength"),
            (BTN_SM_SIZE_BASE, "Compact Start Menu panel width"),
            (BTN_SM_SIZE_BASE + 1, "Standard Start Menu panel width"),
            (BTN_SM_SIZE_BASE + 2, "Wide Start Menu panel width"),
            (BTN_SM_MINIMAL_PRESET, "Apply clean minimal layout (Compact, Pinned only, keeps Power & Account)"),
            (CHK_SM_HIDE_REC, "Hide Recommended / Recent files section in Start Menu"),
            (CHK_SM_HIDE_ALL, "Hide All Apps navigation button"),
            (CHK_SM_HIDE_SEARCH, "Hide Start Menu top search box"),
            (CHK_SM_HIDE_FOOTER, "Hide Start Menu bottom bar (Account, Places, and Power button)"),
            (CHK_SM_POWER_BUTTONS, "Show floating Lock, Sleep, Restart & Shut Down pill on Start Menu"),
            (SLD_SM_RADIUS, "Start Menu frame corner roundness in pixels"),
            (SLD_SM_FLOAT_GAP, "Vertical lift gap above taskbar in pixels"),
            (TAB_WIDGETS, "Desktop Widgets catalog and live widget customization"),
            (CHK_WGT_ENABLED, "Enable native interactive Desktop Widgets"),
            (BTN_WGT_LOCK_ALL, "Toggle global lock across all widgets"),
            (BTN_WGT_CAT_ALL, "Show all 55 Desktop Widgets"),
            (BTN_WGT_CAT_BASE, "Filter catalog to Clocks widgets"),
            (BTN_WGT_CAT_BASE + 1, "Filter catalog to Nothing OS widgets"),
            (BTN_WGT_CAT_BASE + 2, "Filter catalog to Liquid Glass widgets"),
            (BTN_WGT_CAT_BASE + 3, "Filter catalog to Audio widgets"),
            (BTN_WGT_CAT_BASE + 4, "Filter catalog to System widgets"),
            (BTN_WGT_CAT_FOCUS, "Filter catalog to Focus, Productivity & Utility widgets"),
            (LST_WGT_CATALOG, "55 available Desktop Widgets"),
            (BTN_WGT_ADD, "Add selected widget to desktop"),
            (BTN_WGT_ADD_HTML, "Add custom HTML/CSS/JS desktop widget folder"),
            (EDT_EXP_GLASS_EXE, "Process executable name such as notepad.exe"),
            (BTN_EXP_GLASS_ADD, "Add or update per-app glass rule"),
            (BTN_EXP_GLASS_DEL, "Remove selected per-app glass rule"),
            (BTN_EXP_GLASS_BACKDROP_BASE, "Use DWM Acrylic backdrop for app rule"),
            (BTN_EXP_GLASS_BACKDROP_BASE + 1, "Use DWM Mica backdrop for app rule"),
            (BTN_EXP_GLASS_BACKDROP_BASE + 2, "Use DWM Tabbed backdrop for app rule"),
            (SLD_EXP_GLASS_OPACITY, "Window opacity for per-app glass rule (55–100%)"),
            (LST_EXP_GLASS_APPS, "Active per-app glass rules"),
            (BTN_WGT_STARTER, "Load curated 5-widget Starter Pack"),
            (LST_WGT_ACTIVE, "Active desktop widgets"),
            (BTN_WGT_TOGGLE_VIS, "Show or hide selected active widget"),
            (BTN_WGT_REMOVE, "Remove selected active widget"),
            (BTN_WGT_CLEAR_ALL, "Remove all active widgets"),
            (BTN_WGT_SAVE_PRESET, "Save current widget layout preset for this wallpaper"),
            (BTN_WGT_LINK_PRESET, "Link saved widget preset to current wallpaper"),
            (CMB_WGT_VISIBILITY, "Conditional widget visibility rule"),
            (BTN_PL_QUICK_MANUAL, "Manual playlist switching"),
            (BTN_PL_QUICK_30M, "Rotate every 30 minutes"),
            (BTN_PL_QUICK_1H, "Rotate every 1 hour"),
            (BTN_PL_QUICK_6H, "Rotate every 6 hours"),
            (BTN_PL_QUICK_12H, "Rotate every 12 hours"),
            (CMB_PLAYLIST_MODE, "Automatic playlist rotation trigger"),
            (CHK_WGT_LOCK_ONE, "Lock selected widget position on desktop"),
            (CHK_WGT_AUTO_SNAP, "Auto-snap this widget to other widgets' start, center, or end on X/Y axes while dragging (hold Alt to bypass)"),
            (BTN_WGT_SNAP_CENTER, "Snap selected widget to monitor center"),
            (BTN_WGT_SURF_BASE, "Use widget default surface style"),
            (BTN_WGT_SURF_BASE + 1, "Liquid glass surface style"),
            (BTN_WGT_SURF_BASE + 2, "Nothing monochrome dot-matrix surface style"),
            (BTN_WGT_SURF_BASE + 3, "Clear borderless surface style"),
            (BTN_WGT_ACCENT_BASE, "Ice blue accent swatch"),
            (BTN_WGT_ACCENT_BASE + 1, "Pure white accent swatch"),
            (BTN_WGT_ACCENT_BASE + 2, "Crimson red accent swatch"),
            (BTN_WGT_ACCENT_BASE + 3, "Emerald green accent swatch"),
            (BTN_WGT_ACCENT_BASE + 4, "Violet accent swatch"),
            (BTN_WGT_ACCENT_BASE + 5, "Amber gold accent swatch"),
            (CMB_WGT_TEXT_MODE, "Widget foreground text ink mode"),
            (CMB_WGT_SNAP, "Snap selected widget to preset screen position"),
            (SLD_WGT_SCALE, "Selected widget scale from 70% to 180%"),
            (SLD_WGT_OPACITY, "Selected widget surface opacity from 0% to 100%"),
            (EDT_WGT_PARAM, "Widget-specific option (note/quote text, cities, ticker, image path, or apps)"),
            (BTN_WGT_PARAM_SAVE, "Save widget option"),
            (BTN_WGT_PARAM_BROWSE, "Browse image/app or toggle 12h/24h clock format"),
            (BTN_WGT_PARAM_RESET, "Reset widget option to default"),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.name = name.into();
            }
        }
    }

    fn px(&self, value: i32) -> i32 {
        (value * self.dpi as i32 + 48) / 96
    }

    fn repaint(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.window), None, false);
        }
    }

    fn place(&mut self) {
        if unsafe { IsIconic(self.window).as_bool() } {
            return;
        }
        let mut rect = RECT::default();
        unsafe {
            let _ = GetClientRect(self.window, &mut rect);
        }
        if rect.right <= 0 || rect.bottom <= 0 {
            return;
        }
        self.scene = layout::layout(
            rect.right as f32 * 96.0 / self.dpi as f32,
            rect.bottom as f32 * 96.0 / self.dpi as f32,
            self.page,
            if self.page == PAGE_DESKTOP {
                self.desktop_tab
            } else if self.page == PAGE_PREFERENCES {
                self.prefs_tab
            } else {
                self.inspector_tab
            },
        );
        for widget in self.controls.values_mut() {
            widget.visible = false;
        }
        for placement in &self.scene.controls {
            if let Some(widget) = self.controls.get_mut(&placement.id) {
                widget.rect = placement.rect;
                widget.pane = placement.pane;
                widget.visible = placement.visible;
            }
        }
        for id in [
            LIBRARY_LIST,
            PLAYLIST_ITEMS,
            RADIAL_ITEMS_LIST,
            LST_WGT_CATALOG,
            LST_WGT_ACTIVE,
            LST_EXP_GLASS_APPS,
        ] {
            let row_h = list_row_height(id);
            if let Some(widget) = self.controls.get_mut(&id) {
                if widget.rect.h > 0.0 && row_h > 0.0 {
                    let rows = ((widget.rect.h / row_h) as i32).max(1);
                    widget.top =
                        clamp_list_scroll(widget.top, widget.selected, widget.items.len(), rows);
                }
            }
        }
        if self.page == layout::PAGE_WIDGETS {
            self.ensure_wgt_previews();
        } else if !self.wgt_thumbs.is_empty() || self.wgt_preview_still.is_some() {
            self.clear_widget_previews();
        }
        if self.page == PAGE_DESKTOP && self.desktop_tab == DESKTOP_TAB_WHEEL {
            self.ensure_radial_icons();
        } else if self.page == PAGE_DESKTOP
            && matches!(self.desktop_tab, DESKTOP_TAB_TASKBAR | DESKTOP_TAB_START_MENU)
        {
            self.ensure_shell_preview_icons();
        }
        self.popup = 0;
        self.sync_update_badge();
        self.scroll_panes();
    }

    fn current_update_glow(&self) -> f32 {
        if self.static_capture_glow {
            return 0.85;
        }
        let secs = self.update_anim_epoch.elapsed().as_secs_f32();
        0.5 + 0.5 * (secs * 3.0).sin()
    }

    fn sync_update_badge(&mut self) {
        let header_right = self.scene.right.right();
        let telemetry = self.telemetry_text();
        let update_opt = self.available_update.clone();
        let update_short = update_opt
            .as_ref()
            .map(|info| litewall_core::updates::short_version(&info.version))
            .unwrap_or_default();
        let pill_w = render::telemetry_pill_w(&telemetry, &update_short, &self.scene, header_right);

        let (visible, rect, short, name) = if let Some(info) = update_opt {
            let short = update_short;
            let uw = render::update_pill_w(&short);
            let ux = if pill_w > 0.0 {
                header_right - pill_w - 10.0 - uw
            } else {
                header_right - uw
            };
            let tip = if info.notes.trim().is_empty() {
                format!("Lite Wallpaper {short} is available · Click to see what's new & update")
            } else {
                format!(
                    "Lite Wallpaper {short}: {} · Click to see changes & update",
                    info.notes.trim()
                )
            };
            (
                true,
                Rect::new(ux, 17.0, uw, 26.0),
                short,
                tip,
            )
        } else {
            (false, Rect::default(), String::new(), "Update".to_string())
        };

        let sw = render::SUPPORT_PILL_W;
        let sx = if visible {
            rect.x - 10.0 - sw
        } else if pill_w > 0.0 {
            header_right - pill_w - 10.0 - sw
        } else {
            header_right - sw
        };
        let support_rect = Rect::new(sx, 15.0, sw, 28.0);
        let ww = render::WHEEL_PILL_W;
        let wheel_rect = Rect::new(support_rect.x - 8.0 - ww, 15.0, ww, 28.0);
        let snw = render::SNOW_PILL_W;
        let snow_rect = Rect::new(wheel_rect.x - 8.0 - snw, 15.0, snw, 28.0);
        let gw = render::GUIDE_PILL_W;
        let guide_rect = Rect::new(snow_rect.x - 8.0 - gw, 15.0, gw, 28.0);
        let ytw = render::YOUTUBE_PILL_W;
        let yt_rect = Rect::new(guide_rect.x - 8.0 - ytw, 15.0, ytw, 28.0);

        for placement in &mut self.scene.controls {
            if placement.id == UPDATE_BUTTON {
                placement.visible = visible;
                if visible {
                    placement.rect = Rect::new(rect.x, 15.0, rect.w, 28.0);
                }
            } else if placement.id == SUPPORT_BUTTON {
                placement.visible = true;
                placement.rect = support_rect;
            } else if placement.id == WHEEL_BUTTON {
                placement.visible = true;
                placement.rect = wheel_rect;
            } else if placement.id == SNOW_BUTTON {
                placement.visible = true;
                placement.rect = snow_rect;
            } else if placement.id == BTN_GUIDE {
                placement.visible = true;
                placement.rect = guide_rect;
            } else if placement.id == YT_HELP_BUTTON {
                placement.visible = true;
                placement.rect = yt_rect;
            }
        }
        if let Some(widget) = self.controls.get_mut(&UPDATE_BUTTON) {
            widget.visible = visible;
            if visible {
                widget.rect = Rect::new(rect.x, 15.0, rect.w, 28.0);
                widget.text = short;
                widget.name = name;
            }
        }
        if let Some(widget) = self.controls.get_mut(&SUPPORT_BUTTON) {
            widget.visible = true;
            widget.rect = support_rect;
        }
        if let Some(widget) = self.controls.get_mut(&WHEEL_BUTTON) {
            widget.visible = true;
            widget.rect = wheel_rect;
        }
        if let Some(widget) = self.controls.get_mut(&SNOW_BUTTON) {
            widget.visible = true;
            widget.rect = snow_rect;
        }
        if let Some(widget) = self.controls.get_mut(&BTN_GUIDE) {
            widget.visible = true;
            widget.rect = guide_rect;
        }
        if let Some(widget) = self.controls.get_mut(&YT_HELP_BUTTON) {
            widget.visible = true;
            widget.rect = yt_rect;
            widget.name = "Need help? YouTube guides (@Hasib_on)".into();
            widget.hint = YOUTUBE_CHANNEL_LINK.subtitle.into();
        }
        if !self.window.0.is_null() {
            unsafe {
                if visible && !self.static_capture_glow && self.window_active {
                    let _ = SetTimer(Some(self.window), TIMER_UPDATE_GLOW, 180, None);
                } else {
                    let _ = KillTimer(Some(self.window), TIMER_UPDATE_GLOW);
                }
            }
        }
    }

    fn start_update_download(&mut self) {
        let Some(info) = self.available_update.clone() else {
            return;
        };
        if info.installer_url.is_empty() {
            return;
        }
        self.update_install_state = render::UpdateInstallState::Downloading {
            downloaded: 0,
            total: 0,
        };
        if let Ok(mut g) = self.update_dl_progress.lock() {
            *g = (0, 0);
        }
        if let Ok(mut g) = self.update_dl_result.lock() {
            *g = None;
        }
        let hwnd_raw = self.window.0 as isize;
        let prog_arc = self.update_dl_progress.clone();
        let res_arc = self.update_dl_result.clone();
        std::thread::spawn(move || {
            let last_post = std::cell::Cell::new(Instant::now() - Duration::from_secs(1));
            let res = litewall_win::updates::download_verified_installer(
                &info,
                false,
                |downloaded, total| {
                    if let Ok(mut g) = prog_arc.lock() {
                        *g = (downloaded, total);
                    }
                    let finished = total > 0 && downloaded >= total;
                    if finished || last_post.get().elapsed() >= Duration::from_millis(80) {
                        last_post.set(Instant::now());
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd_raw as *mut core::ffi::c_void)),
                                UPDATE_DL_PROGRESS_MSG,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                },
            )
            .map_err(|e| e.to_string());
            if let Ok(mut g) = res_arc.lock() {
                *g = Some(res);
            }
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut core::ffi::c_void)),
                    UPDATE_DL_DONE_MSG,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    fn welcome_subscribed_elapsed_ms(&self) -> Option<u64> {
        self.welcome_subscribed_at
            .map(|t| t.elapsed().as_millis() as u64)
    }

    fn welcome_unlock_ready(&self) -> bool {
        self.welcome_subscribed_elapsed_ms()
            .is_some_and(|ms| ms >= WELCOME_LOCK_MS)
    }

    fn trigger_welcome_subscribe(&mut self) {
        if self.welcome_subscribed_at.is_none() {
            self.welcome_subscribed_at = Some(Instant::now());
            if !self.window.0.is_null() {
                unsafe {
                    let _ = SetTimer(Some(self.window), TIMER_WELCOME_COUNTDOWN, 50, None);
                }
            }
        }
        self.repaint();
        if !self.window.0.is_null() {
            unsafe {
                let _ = UpdateWindow(self.window);
            }
        }
        self.open_external(YOUTUBE_CHANNEL_LINK.url);
    }

    fn check_welcome_state(&mut self) {
        if self.capture_mode {
            return;
        }
        let welcome_path = self.directory.join("welcome-state.json");
        let doc = fileio::read_json(&welcome_path, fileio::MESSAGE_LIMIT).ok();
        let last_seen_version = doc
            .as_ref()
            .map(|d| text(d, "last_seen_version", ""))
            .unwrap_or_default();
        let last_seen_commit = doc
            .as_ref()
            .map(|d| text(d, "last_seen_commit", ""))
            .unwrap_or_default();
        if litewall_core::updates::should_show_welcome_screen_for_build(
            &last_seen_version,
            &last_seen_commit,
            build::VERSION,
            build::COMMIT,
        ) {
            self.welcome_is_update = !last_seen_version.is_empty()
                || self.directory.join("config.json").is_file()
                || !self.library.entries.is_empty();
            self.welcome_modal_open = true;
            self.welcome_subscribed_at = None;
            self.welcome_modal_hover = 0;
            self.welcome_modal_pressed = 0;
        }
    }

    fn dismiss_welcome_modal(&mut self) {
        let mut state = Json::object();
        state
            .set("schema", 1)
            .set("last_seen_version", build::VERSION)
            .set("last_seen_commit", build::COMMIT);
        let _ = fileio::write_json(&self.directory.join("welcome-state.json"), &state);
        if !self.window.0.is_null() {
            unsafe {
                let _ = KillTimer(Some(self.window), TIMER_WELCOME_COUNTDOWN);
            }
        }
        self.welcome_modal_open = false;
        self.welcome_subscribed_at = None;
        self.welcome_modal_hover = 0;
        self.welcome_modal_pressed = 0;
        self.maybe_open_setup_modal();
        self.repaint();
    }

    fn maybe_open_setup_modal(&mut self) {
        if self.capture_mode {
            return;
        }
        let setup_path = self.directory.join("setup-recommendations.json");
        let parsed = fileio::read_json(&setup_path, fileio::MESSAGE_LIMIT)
            .ok()
            .and_then(|v| SetupRecommendations::parse(&v).ok());
        let completed = parsed.as_ref().is_some_and(|s| s.completed);
        let is_fresh = !self.directory.join("config.json").is_file()
            && self.library.entries.is_empty();
        if should_show_setup_recommendations(completed, is_fresh && !completed) {
            let is_win11 = litewall_win::session::windows_build() >= 22000;
            let mut draft = parsed.unwrap_or_else(|| {
                let mut d = SetupRecommendations::defaults_for_platform(
                    litewall_win::session::windows_build(),
                );
                if !is_fresh {
                    d.apply_taskbar = self.taskbar.enabled;
                    d.apply_start_menu = is_win11 && self.start_menu.enabled;
                    d.auto_optimize_wallpapers = self.auto_optimize_wallpapers;
                }
                d
            });
            if !is_win11 {
                draft.apply_start_menu = false;
            }
            self.setup_draft = draft;
            self.setup_modal_open = true;
            self.setup_modal_hover = 0;
            self.setup_modal_pressed = 0;
        }
    }

    fn sync_anim_timer(&self) {
        unsafe {
            if (self.snow_enabled || self.guide_modal_open)
                && !self.capture_mode
                && !self.minimized
                && self.window_active
            {
                let _ = SetTimer(Some(self.window), TIMER_SNOW, 33, None);
            } else {
                let _ = KillTimer(Some(self.window), TIMER_SNOW);
            }
        }
    }

    fn resolve_original_if_prepared(&mut self) -> bool {
        let Some((orig_idx_opt, orig_path)) =
            original_source_candidate(&self.library.entries, &self.path, &self.preview)
        else {
            return false;
        };
        if !Path::new(&orig_path).is_file() {
            return false;
        }
        self.path = orig_path.clone();
        if let Some(orig_idx) = orig_idx_opt {
            let entry = self.library.entries[orig_idx].clone();
            let poster = text(&entry, "poster", "");
            self.preview = entry;
            if let Some(view_index) = self
                .library_view
                .iter()
                .position(|&entry_idx| entry_idx == orig_idx)
            {
                let row_h = list_row_height(LIBRARY_LIST);
                if let Some(widget) = self.controls.get_mut(&LIBRARY_LIST) {
                    widget.selected = view_index as i32;
                    if widget.rect.h > 0.0 && row_h > 0.0 {
                        let rows = ((widget.rect.h / row_h) as i32).max(1);
                        widget.top = clamp_list_scroll(
                            widget.top,
                            widget.selected,
                            widget.items.len(),
                            rows,
                        );
                    }
                }
            }
            if !poster.is_empty() {
                if let Some(still) = self.library_bitmaps.get(&poster) {
                    self.preview_bitmap = Some(still.clone());
                    self.thumbnail = Some(still.clone());
                    self.preview_path = poster;
                } else {
                    self.still_dirty = true;
                }
            }
        } else {
            self.preview.set("path", orig_path.clone());
            self.preview.set("original_path", "");
            if let Ok(facts) = fileio::file_facts(Path::new(&orig_path)) {
                self.preview.set("bytes", facts.size as f64);
                self.preview.set("revision", facts.modified.to_string());
            } else {
                self.preview = Json::Null;
            }
            self.still_dirty = true;
        }
        true
    }

    fn toggle_auto_optimize(&mut self) {
        self.auto_optimize_wallpapers = !self.auto_optimize_wallpapers;
        self.setup_draft.auto_optimize_wallpapers = self.auto_optimize_wallpapers;
        if !self.auto_optimize_wallpapers {
            self.resolve_original_if_prepared();
        } else if let Some(idx) = self.selected_library() {
            if flag(&self.library.entries[idx], KEEP_ORIGINAL) {
                self.library.entries[idx].set(KEEP_ORIGINAL, false);
                let _ = self.library.save();
            }
        }
        self.set_controls();
        self.enabled();
        self.save();
        self.repaint();
    }

    fn apply_setup_recommendations(&mut self) {
        let is_win11 = litewall_win::session::windows_build() >= 22000;
        self.setup_draft.completed = true;
        if !is_win11 {
            self.setup_draft.apply_start_menu = false;
        }
        let _ = fileio::write_json(
            &self.directory.join("setup-recommendations.json"),
            &self.setup_draft.json(),
        );
        self.taskbar.enabled = self.setup_draft.apply_taskbar;
        self.save_taskbar();
        self.start_menu.enabled = is_win11 && self.setup_draft.apply_start_menu;
        self.save_start_menu();
        self.auto_optimize_wallpapers = self.setup_draft.auto_optimize_wallpapers;
        self.save();
        self.set_controls();
        self.setup_modal_open = false;
        self.setup_modal_hover = 0;
        self.setup_modal_pressed = 0;
        if self.taskbar.enabled {
            self.job("taskbar-config", false);
        } else {
            self.job("taskbar-restore", false);
        }
        if is_win11 {
            if self.start_menu.enabled {
                self.job("start-menu-config", false);
            } else {
                self.job("start-menu-restore", false);
            }
        }
        self.repaint();
    }

    fn spawn_update_check(&self) {
        let hwnd_raw = self.window.0 as isize;
        let slot = Arc::clone(&self.update_pending);
        std::thread::spawn(move || {
            let info = updates::check_for_update(false);
            if let Ok(mut guard) = slot.lock() {
                *guard = Some(info);
            }
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    UPDATE_MESSAGE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    fn scroll_panes(&mut self) {
        let clamp = |value: &mut i32, total: f32, height: f32| {
            *value = (*value).clamp(0, (total - height).max(0.0) as i32);
        };
        let page = self.page as usize;
        clamp(
            &mut self.center_scroll[page],
            self.scene.center_height,
            self.scene.center.h,
        );
        clamp(
            &mut self.right_scroll[page],
            self.scene.right_height,
            self.scene.right.h,
        );
        self.popup_layout();
        self.repaint();
    }

    fn popup_layout(&mut self) {
        let Some(widget) = self.control(self.popup).cloned() else {
            self.popup_rect = Rect::default();
            return;
        };
        let rect = self.screen_rect(&widget);
        let rows = 8.min(widget.items.len() as i32);
        let height = rows as f32 * 34.0;
        let mut y = rect.y + rect.h + 4.0;
        if y + height > self.scene.footer_y {
            y = (rect.y - height - 4.0).max(8.0);
        }
        self.popup_rect = Rect::new(rect.x, y, rect.w, height);
        let max = (widget.items.len() as i32 - rows).max(0);
        self.popup_top = self.popup_top.clamp(0, max);
    }

    fn screen_rect(&self, widget: &Widget) -> Rect {
        let mut rect = widget.rect;
        if widget.pane != Pane::Shell {
            let viewport = self.viewport(widget.pane);
            let scroll = if widget.pane == Pane::Center {
                self.center_scroll[self.page as usize]
            } else {
                self.right_scroll[self.page as usize]
            };
            rect.x += viewport.x;
            rect.y += viewport.y - scroll as f32;
        }
        rect
    }

    fn viewport(&self, pane: Pane) -> Rect {
        match pane {
            Pane::Center => self.scene.center,
            Pane::Right => self.scene.right,
            Pane::Shell => Rect::new(0.0, 0.0, self.scene.width, self.scene.height),
        }
    }

    fn hit(&self, x: f32, y: f32) -> i32 {
        for placement in self.scene.controls.iter().rev() {
            if let Some(widget) = self.control(placement.id) {
                if widget.visible
                    && widget.kind != Kind::Label
                    && self.viewport(widget.pane).contains(x, y)
                    && self.screen_rect(widget).contains(x, y)
                {
                    return widget.id;
                }
            }
        }
        0
    }

    fn selected_library(&self) -> Option<usize> {
        let widget = self.control(LIBRARY_LIST)?;
        if widget.selected < 0 {
            return None;
        }
        self.library_view.get(widget.selected as usize).copied()
    }

    fn canonical_output_key(&self, raw: &str) -> String {
        if raw.is_empty() {
            return "*".into();
        }
        if raw == PRIMARY_TARGET {
            if let Some(mapping) = resolve_target(PRIMARY_TARGET, "", &self.outputs, true) {
                return mapping.monitor.clone();
            }
        }
        raw.to_string()
    }

    fn reconcile_drafts(&mut self) {
        if self.outputs.is_empty() {
            return;
        }
        if let Some(primary) = resolve_target(PRIMARY_TARGET, "", &self.outputs, true).cloned() {
            if let Some(primary_draft) = self.drafts.remove(PRIMARY_TARGET) {
                let replace_existing = self.selected_output == PRIMARY_TARGET
                    || !self.drafts.contains_key(&primary.monitor);
                if replace_existing {
                    let mut migrated = primary_draft;
                    migrated.monitor = primary.monitor.clone();
                    migrated.identity = primary.stable_identity.clone();
                    self.drafts.insert(primary.monitor.clone(), migrated);
                }
            }
        }
        for draft in self.drafts.values_mut() {
            if draft.monitor != "*" {
                if let Some(mapping) =
                    resolve_target(&draft.monitor, &draft.identity, &self.outputs, false)
                {
                    draft.identity = mapping.stable_identity.clone();
                }
            }
            sync_global_behavior(&mut draft.settings.behavior, &self.settings.behavior);
        }
    }

    fn save_taskbar(&self) {
        let _ = fileio::write_json(&self.directory.join("taskbar.json"), &self.taskbar.json());
    }

    fn save_top_bar(&self) {
        let _ = fileio::write_json(&self.directory.join("top-bar.json"), &self.top_bar.json());
    }

    fn save_cursor(&self) {
        let _ = fileio::write_json(&self.directory.join("cursor.json"), &self.cursor.json());
    }

    fn refresh_native_lock_status_text(&mut self) {
        self.lock_screen_status_text = if self.native_lock_crash_guard_tripped {
            "Win+L Live Video paused by 2-session crash guard · Click Reset Guard".into()
        } else if self.native_lock_inject_blocked {
            "Win+L Live Video blocked by Windows security policy · Click Reset Guard".into()
        } else if self.native_lock_service_running && self.lock_screen.native_live_lock_enabled {
            format!(
                "Win+L Live Video active · Auto-start service · Instant boot {}",
                if self.lock_screen.fast_boot_launch { "ON" } else { "OFF" }
            )
        } else if self.native_lock_service_installed {
            "Win+L service ready (paused) · Toggle True Win+L Live Video to enable".into()
        } else {
            "Win+L static poster sync · Enable True Win+L Live Video (Admin) for real video".into()
        };
    }

    fn save_lock_screen(&self) {
        let _ = fileio::write_json(
            &self.directory.join("lock-screen.json"),
            &self.lock_screen.json(),
        );
    }

    fn save_taskbar_hud(&self) {
        let _ = fileio::write_json(
            &self.directory.join("taskbar-hud.json"),
            &self.taskbar_hud.json(),
        );
    }

    fn save_start_menu(&self) {
        let _ = fileio::write_json(
            &self.directory.join("start-menu.json"),
            &self.start_menu.json(),
        );
    }

    fn save_shell_panels(&self) {
        let _ = fileio::write_json(
            &self.directory.join("shell-panels.json"),
            &self.shell_panels.json(),
        );
    }

    fn save_explorer(&self) {
        let _ = fileio::write_json(&self.directory.join("explorer.json"), &self.explorer.json());
    }

    fn save_radial(&self) {
        let _ = fileio::write_json(&self.directory.join("radial-wheel.json"), &self.radial.json());
    }

    fn save_widgets(&self) {
        let _ = fileio::write_json(&self.directory.join("widgets.json"), &self.widgets.json());
    }

    fn primary_work_area_dip(&self) -> (i32, i32, i32, i32) {
        let dpi = self.dpi.max(96) as i32;
        let monitor = unsafe { MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            let l = info.rcWork.left * 96 / dpi;
            let t = info.rcWork.top * 96 / dpi;
            let w = ((info.rcWork.right - info.rcWork.left) * 96 / dpi).max(640);
            let h = ((info.rcWork.bottom - info.rcWork.top) * 96 / dpi).max(480);
            (l, t, w, h)
        } else {
            (0, 0, 1280, 720)
        }
    }

    fn selected_widget_index(&self) -> Option<usize> {
        let sel = self.control(LST_WGT_ACTIVE)?.selected;
        if sel < 0 {
            return None;
        }
        let idx = sel as usize;
        (idx < self.widgets.widgets.len()).then_some(idx)
    }

    fn inspected_catalog_entry(&self) -> Option<&'static litewall_core::widgets::WidgetCatalogEntry> {
        let sel = self
            .control(LST_WGT_CATALOG)
            .map(|w| w.selected)
            .unwrap_or(0);
        let idx = if sel >= 0 {
            self.wgt_catalog_view.get(sel as usize).copied()
        } else {
            self.wgt_catalog_view.first().copied()
        };
        idx.and_then(|i| WIDGET_CATALOG.get(i))
            .or_else(|| WIDGET_CATALOG.first())
    }

    /// Lazily generates visible catalog/active thumbnails and right-pane Hero Preview only on Widgets page.
    fn ensure_wgt_previews(&mut self) {
        if self.page != layout::PAGE_WIDGETS {
            return;
        }
        let mut needed: Vec<&'static litewall_core::widgets::WidgetCatalogEntry> = Vec::new();
        if let Some(cat) = self.control(LST_WGT_CATALOG) {
            let start = cat.top.max(0) as usize;
            let end = (start + 4).min(self.wgt_catalog_view.len());
            for &entry_idx in &self.wgt_catalog_view[start..end] {
                if let Some(entry) = WIDGET_CATALOG.get(entry_idx) {
                    if !self.wgt_thumbs.contains_key(entry.slug) {
                        needed.push(entry);
                    }
                }
            }
        }
        if let Some(act) = self.control(LST_WGT_ACTIVE) {
            let start = act.top.max(0) as usize;
            let end = (start + 3).min(self.widgets.widgets.len());
            for w in &self.widgets.widgets[start..end] {
                if let Some(entry) = find_catalog(&w.kind) {
                    if !self.wgt_thumbs.contains_key(entry.slug) {
                        needed.push(entry);
                    }
                }
            }
        }
        for entry in needed {
            if !self.wgt_thumbs.contains_key(entry.slug) {
                if let Some(still) = render_widget_preview_still(entry, None) {
                    self.wgt_thumbs.insert(entry.slug, Arc::new(still));
                }
            }
        }
        // Keep widget thumbnail cache bounded to 12 entries so RAM stays tiny.
        if self.wgt_thumbs.len() > 12 {
            let selected_slug = self.inspected_catalog_entry().map(|e| e.slug);
            let active_slug = self
                .selected_widget_index()
                .and_then(|i| self.widgets.widgets.get(i))
                .map(|w| w.kind.as_str());
            let mut drop_keys = Vec::new();
            for &slug in self.wgt_thumbs.keys() {
                if self.wgt_thumbs.len() - drop_keys.len() <= 12 {
                    break;
                }
                if Some(slug) != selected_slug && Some(slug) != active_slug {
                    drop_keys.push(slug);
                }
            }
            for k in drop_keys {
                if let Some(still) = self.wgt_thumbs.remove(k) {
                    if self.wgt_preview_still.as_ref().is_none_or(|p| p.id != still.id) {
                        self.canvas.remove_image(still.id);
                    }
                }
            }
        }

        let active_target = if !self.wgt_inspect_catalog {
            self.selected_widget_index()
                .and_then(|idx| self.widgets.widgets.get(idx))
        } else {
            None
        };
        if let Some(w) = active_target {
            if let Some(entry) = find_catalog(&w.kind) {
                let key = format!(
                    "inst:{}:{}:{}:{}:{}:{}",
                    w.kind, w.surface, w.accent_rgb, w.text_mode, w.opacity_pct, w.param
                );
                if self.wgt_preview_key != key {
                    let next = render_widget_preview_still(entry, Some(w)).map(Arc::new);
                    self.set_wgt_preview_still(next);
                    self.wgt_preview_key = key;
                }
                self.wgt_preview_summary = entry.summary.to_string();
                return;
            }
        }
        if let Some(entry) = self.inspected_catalog_entry() {
            let key = format!("cat:{}", entry.slug);
            if self.wgt_preview_key != key {
                let cached = self
                    .wgt_thumbs
                    .get(entry.slug)
                    .cloned()
                    .or_else(|| {
                        render_widget_preview_still(entry, None).map(|still| {
                            let arc = Arc::new(still);
                            self.wgt_thumbs.insert(entry.slug, arc.clone());
                            arc
                        })
                    });
                self.set_wgt_preview_still(cached);
                self.wgt_preview_key = key;
            }
            let active = self
                .widgets
                .widgets
                .iter()
                .any(|w| w.kind == entry.slug && w.enabled);
            self.wgt_preview_summary = if active {
                format!("{} · Active on desktop", entry.summary)
            } else {
                format!("{} · Click + Add Widget", entry.summary)
            };
        } else {
            self.wgt_preview_key.clear();
            self.set_wgt_preview_still(None);
            self.wgt_preview_summary.clear();
        }
    }

    fn set_wgt_preview_still(&mut self, next: Option<Arc<Still>>) {
        let next_id = next.as_ref().map(|still| still.id);
        if let Some(prev) = self.wgt_preview_still.take() {
            if Some(prev.id) != next_id
                && !self.wgt_thumbs.values().any(|still| still.id == prev.id)
            {
                self.canvas.remove_image(prev.id);
            }
        }
        self.wgt_preview_still = next;
    }

    fn clear_widget_previews(&mut self) {
        let thumbs = std::mem::take(&mut self.wgt_thumbs);
        for still in thumbs.into_values() {
            self.canvas.remove_image(still.id);
        }
        self.set_wgt_preview_still(None);
        self.wgt_preview_key.clear();
        self.wgt_preview_summary.clear();
        litewall_win::widgets::release_widget_preview_canvas();
    }

    fn clear_desktop_preview_caches(&mut self) {
        let icons = std::mem::take(&mut self.shell_preview_icons);
        for (_, opt) in icons {
            if let Some(still) = opt {
                self.canvas.remove_image(still.id);
            }
        }
        self.shell_preview_loaded = false;
        let radial_icons = std::mem::take(&mut self.radial_icon_cache);
        for still in radial_icons.into_values().flatten() {
            self.canvas.remove_image(still.id);
        }
        if let Some(still) = self.ls_custom_preview.take() {
            self.canvas.remove_image(still.id);
        }
    }

    fn on_minimized(&mut self) {
        self.minimized = true;
        unsafe {
            let _ = KillTimer(Some(self.window), TIMER_SNOW);
        }
        self.library_bitmaps.clear();
        self.preview_bitmap = None;
        self.thumbnail = None;
        self.preview_path.clear();
        self.clear_widget_previews();
        self.clear_desktop_preview_caches();
        self.still_dirty = true;
        self.canvas.release_render_target();
        litewall_win::d2d_shared::release_target();
        litewall_win::process::trim_working_set();
    }

    fn refresh_wgt_catalog(&mut self) {
        let cat_filter = WGT_CATEGORIES.get(self.wgt_category_filter as usize).map(|x| x.0);
        self.wgt_catalog_view.clear();
        let mut items = Vec::new();
        for (idx, entry) in WIDGET_CATALOG.iter().enumerate() {
            if let Some(cat) = cat_filter {
                if entry.category != cat {
                    continue;
                }
            }
            self.wgt_catalog_view.push(idx);
            let active = self.widgets.widgets.iter().any(|w| w.kind == entry.slug && w.enabled);
            items.push(format!(
                "#{}  {}{}",
                entry.number,
                entry.name,
                if active { "  ✓" } else { "" }
            ));
        }
        if let Some(widget) = self.control_mut(LST_WGT_CATALOG) {
            let prev_sel = widget.selected;
            let prev_top = widget.top;
            widget.items = items;
            if widget.items.is_empty() {
                widget.selected = -1;
                widget.top = 0;
            } else {
                widget.selected = if prev_sel >= 0 && (prev_sel as usize) < widget.items.len() {
                    prev_sel
                } else {
                    0
                };
                let rows = ((widget.rect.h / list_row_height(LST_WGT_CATALOG)) as i32).max(1);
                let max_top = (widget.items.len() as i32 - rows).max(0);
                widget.top = prev_top.clamp(0, max_top);
            }
        }
    }

    fn choose_widget_image(&self) -> Option<String> {
        let mut buffer = vec![0u16; 1024];
        let filter: Vec<u16> =
            "Images & GIFs\0*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif\0All files\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide("Choose image for Photo Frame widget");
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.window,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buffer.as_mut_ptr()),
            nMaxFile: buffer.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER,
            ..Default::default()
        };
        if !unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
            return None;
        }
        let end = buffer.iter().position(|u| *u == 0).unwrap_or(0);
        let path = String::from_utf16_lossy(&buffer[..end]);
        (!path.is_empty()).then_some(path)
    }

    fn save(&mut self) {
        let mut value = Json::object();
        value
            .set("schema", 1)
            .set("defaults_version", 1)
            .set("optimizer_preset", self.optimizer_choice.clone())
            .set("auto_optimize_wallpapers", self.auto_optimize_wallpapers)
            .set("replace_uncompressed_on_optimize", self.replace_uncompressed_on_optimize)
            .set("snow_enabled", self.snow_enabled)
            .set("studio_theme", if self.light_theme { "light" } else { "dark" })
            .set("path", self.path.clone())
            .set("output", self.selected_output.clone())
            .set("fit", self.fit.clone())
            .set("rotation", f64::from(self.rotation))
            .set("monitor_mode", self.monitor_mode.clone())
            .set("settings", self.settings.json());
        for other in self.drafts.values_mut() {
            sync_global_behavior(&mut other.settings.behavior, &self.settings.behavior);
        }
        if !self.path.is_empty() && self.preview.is_object() {
            let key = self.canonical_output_key(&self.selected_output);
            let mut draft = OutputAssignment::default();
            draft.monitor = key.clone();
            draft.path = self.path.clone();
            draft.poster = text(&self.preview, "poster", "");
            draft.fit = self.fit.clone();
            draft.rotation = self.rotation;
            draft.settings = self.settings.clone();
            if key != "*" {
                if let Some(mapping) = resolve_target(&key, "", &self.outputs, key == PRIMARY_TARGET)
                {
                    draft.identity = mapping.stable_identity.clone();
                }
            }
            self.drafts.insert(key, draft);
        }
        let mut drafts = Json::array();
        for draft in self.drafts.values() {
            drafts.push(draft.json());
        }
        value.set("drafts", drafts);
        let _ = fileio::write_json(&self.directory.join("selection.json"), &value);
    }

    fn save_ui_state(&self) {
        if self.capture_mode {
            return;
        }
        let mut center = Json::array();
        for v in self.center_scroll {
            center.push(Json::from(f64::from(v.max(0))));
        }
        let mut right = Json::array();
        for v in self.right_scroll {
            right.push(Json::from(f64::from(v.max(0))));
        }
        let mut value = Json::object();
        value
            .set("schema", 1)
            .set("page", f64::from(self.page.clamp(0, 4)))
            .set("inspector_tab", f64::from(self.inspector_tab.clamp(0, 3)))
            .set("desktop_tab", f64::from(sanitize_desktop_tab(self.desktop_tab)))
            .set("prefs_tab", f64::from(self.prefs_tab.clamp(0, 2)))
            .set("guide_modal_tab", f64::from(self.guide_modal_tab.clamp(0, 4)))
            .set("center_scroll", center)
            .set("right_scroll", right);
        let _ = fileio::write_json(&self.directory.join("ui-state.json"), &value);
    }

    fn load_ui_state(&mut self) {
        let Ok(val) = fileio::read_json(&self.directory.join("ui-state.json"), fileio::MESSAGE_LIMIT)
        else {
            return;
        };
        if let Some(p) = val.get("page").and_then(Json::as_f64) {
            self.page = (p as i32).clamp(0, 4);
        }
        if let Some(t) = val.get("inspector_tab").and_then(Json::as_f64) {
            self.inspector_tab = (t as i32).clamp(0, 3);
        }
        if let Some(t) = val.get("desktop_tab").and_then(Json::as_f64) {
            self.desktop_tab = sanitize_desktop_tab(t as i32);
        }
        if let Some(t) = val.get("prefs_tab").and_then(Json::as_f64) {
            self.prefs_tab = (t as i32).clamp(0, 2);
        }
        if let Some(t) = val.get("guide_modal_tab").and_then(Json::as_f64) {
            self.guide_modal_tab = (t as i32).clamp(0, 4);
        }
        if let Some(arr) = val.get("center_scroll").and_then(Json::as_array) {
            for (slot, item) in self.center_scroll.iter_mut().zip(arr.iter()) {
                if let Some(n) = item.as_f64() {
                    if n.is_finite() {
                        *slot = (n as i32).clamp(0, 100_000);
                    }
                }
            }
        }
        if let Some(arr) = val.get("right_scroll").and_then(Json::as_array) {
            for (slot, item) in self.right_scroll.iter_mut().zip(arr.iter()) {
                if let Some(n) = item.as_f64() {
                    if n.is_finite() {
                        *slot = (n as i32).clamp(0, 100_000);
                    }
                }
            }
        }
    }

    fn read_selection(&mut self) -> Result<()> {
        let selection_path = self.directory.join("selection.json");
        let config_path = self.directory.join("config.json");
        let has_selection = selection_path.is_file();
        let has_config = config_path.is_file();
        let mut selection_broken = false;
        let selection = if has_selection {
            match fileio::read_json(&selection_path, fileio::MESSAGE_LIMIT) {
                Ok(val) => Some(val),
                Err(_) => {
                    selection_broken = true;
                    None
                }
            }
        } else {
            None
        };
        if let Some(ref selection) = selection {
            let choice = text(selection, "optimizer_preset", "efficient");
            self.optimizer_choice = if matches!(choice.as_str(), "efficient" | "quality" | "balanced")
            {
                choice
            } else {
                "efficient".into()
            };
            self.auto_optimize_wallpapers = selection
                .get("auto_optimize_wallpapers")
                .and_then(Json::as_bool)
                .unwrap_or(true);
            self.replace_uncompressed_on_optimize = selection
                .get("replace_uncompressed_on_optimize")
                .and_then(Json::as_bool)
                .unwrap_or(false);
            self.snow_enabled = if self.capture_mode {
                false
            } else {
                selection
                    .get("snow_enabled")
                    .and_then(Json::as_bool)
                    .unwrap_or(false)
            };
            self.light_theme =
                text(selection, "studio_theme", "dark").eq_ignore_ascii_case("light");
            self.path = text(selection, "path", "");
            self.selected_output = text(selection, "output", "");
            self.fit = text(selection, "fit", "fill");
            let rot = number(selection, "rotation") as u16;
            self.rotation = if matches!(rot, 0 | 90 | 180 | 270) { rot } else { 0 };
            let mode = text(selection, "monitor_mode", "per-monitor");
            self.monitor_mode = if matches!(mode.as_str(), "per-monitor" | "duplicate" | "span") {
                mode
            } else {
                "per-monitor".into()
            };
            if let Some(settings) = selection.get("settings") {
                match PlaybackSettings::parse(settings) {
                    Ok(parsed) => self.settings = parsed,
                    Err(_) => selection_broken = true,
                }
            }
            if let Some(drafts) = selection.get("drafts").and_then(Json::as_array) {
                for item in drafts {
                    if let Ok(assignment) = OutputAssignment::parse(item) {
                        self.drafts.insert(assignment.monitor.clone(), assignment);
                    }
                }
            }
            if selection.get("settings").is_none() {
                let key = if self.selected_output.is_empty() {
                    "*".to_string()
                } else {
                    self.selected_output.clone()
                };
                if let Some(active) = self.drafts.get(&key) {
                    if active.path == self.path {
                        self.settings = active.settings.clone();
                    }
                }
            }
        }
        if has_config {
            if let Ok(config) =
                fileio::read_json(&config_path, fileio::MESSAGE_LIMIT).and_then(|v| Config::parse(&v))
            {
                if selection.is_none() {
                    self.path = config.path.clone();
                    self.selected_output = config.output.clone();
                    self.fit = config.fit.clone();
                    self.rotation = config.rotation;
                    self.monitor_mode = if matches!(
                        config.monitor_mode.as_str(),
                        "per-monitor" | "duplicate" | "span"
                    ) {
                        config.monitor_mode.clone()
                    } else {
                        "per-monitor".into()
                    };
                    self.settings = config.settings.clone();
                }
                if selection.is_none() || self.drafts.is_empty() {
                    if config.assignments.is_empty() && !config.path.is_empty() {
                        let assignment = config.assignment(if self.selected_output.is_empty() {
                            "*"
                        } else {
                            &self.selected_output
                        });
                        self.drafts.insert(assignment.monitor.clone(), assignment);
                    } else {
                        for assignment in &config.assignments {
                            self.drafts
                                .insert(assignment.monitor.clone(), assignment.clone());
                        }
                    }
                }
            } else {
                selection_broken = true;
            }
        }
        let lib_err = self.library.load().is_err();
        let pl_err = match load_playlists() {
            Ok(lists) => {
                self.playlists = lists;
                false
            }
            Err(_) => true,
        };
        let fresh_store = !has_selection
            && !has_config
            && !self
                .directory
                .join("Library")
                .join("library.json")
                .is_file()
            && !self.directory.join("playlists.json").is_file();
        if fresh_store {
            if startup_task::task_startup_enabled() || startup_task::legacy_startup_enabled() {
                self.startup_enabled = true;
            } else if let Ok(runtime) = runtime_executable() {
                if startup_task::configure_startup_task(true, &runtime).is_ok() {
                    self.startup_enabled = true;
                }
            }
            self.save();
            let is_win11 = litewall_win::session::windows_build() >= 22000;
            if !self.directory.join("taskbar.json").is_file() {
                self.save_taskbar();
            }
            if !self.directory.join("taskbar-hud.json").is_file() {
                self.save_taskbar_hud();
            }
            if !self.directory.join("start-menu.json").is_file() {
                self.start_menu.enabled = is_win11;
                self.save_start_menu();
            }
            if !self.directory.join("shell-panels.json").is_file() {
                self.shell_panels.enabled = is_win11;
                self.save_shell_panels();
            }
            if !self.directory.join("explorer.json").is_file() {
                self.explorer.enabled = is_win11;
                self.save_explorer();
            }
            if !self.directory.join("top-bar.json").is_file() {
                self.save_top_bar();
            }
        }
        if !matches!(self.fit.as_str(), "fill" | "fit" | "stretch" | "center") {
            self.fit = "fill".into();
        }
        let tb_path = self.directory.join("taskbar.json");
        if tb_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&tb_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| TaskbarSettings::parse(&v))
            {
                self.taskbar = parsed;
            }
        }
        let top_bar_path = self.directory.join("top-bar.json");
        if top_bar_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&top_bar_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| TopBarSettings::parse(&v))
            {
                self.top_bar = parsed;
            }
        }
        let cursor_path = self.directory.join("cursor.json");
        if cursor_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&cursor_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| CursorSettings::parse(&v))
            {
                self.cursor = parsed;
            }
        }
        let ls_path = self.directory.join("lock-screen.json");
        if ls_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&ls_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| LockScreenSettings::parse(&v))
            {
                self.lock_screen = parsed;
            }
        }
        let svc_st = litewall_win::lock_service::query_service_status();
        self.native_lock_service_installed = svc_st.installed;
        self.native_lock_service_running = svc_st.running;
        self.native_lock_crash_guard_tripped = svc_st.crash_guard_tripped;
        self.native_lock_inject_blocked = svc_st.last_inject_blocked;
        self.refresh_native_lock_status_text();
        if self.lock_screen.sync_source == "custom" && !self.lock_screen.custom_poster.is_empty() {
            let p = Path::new(&self.lock_screen.custom_poster);
            if p.is_file() {
                self.ls_custom_preview = imaging::read_still(p, 640, 360).ok().map(Arc::new);
            }
        }
        let hud_path = self.directory.join("taskbar-hud.json");
        if hud_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&hud_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| TaskbarHudSettings::parse(&v))
            {
                self.taskbar_hud = parsed;
            }
        }
        let sm_path = self.directory.join("start-menu.json");
        if sm_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&sm_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| StartMenuSettings::parse(&v))
            {
                self.start_menu = parsed;
            }
        }
        let pnl_path = self.directory.join("shell-panels.json");
        if pnl_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&pnl_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| ShellPanelsSettings::parse(&v))
            {
                self.shell_panels = parsed;
            }
        }
        let exp_path = self.directory.join("explorer.json");
        if exp_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&exp_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| ExplorerSettings::parse(&v))
            {
                self.explorer = parsed;
            }
        }
        let rw_path = self.directory.join("radial-wheel.json");
        if rw_path.is_file() {
            if let Ok(parsed) = fileio::read_json(&rw_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| RadialSettings::parse(&v))
            {
                self.radial = parsed;
            }
        }
        let w_path = self.directory.join("widgets.json");
        if w_path.is_file() {
            if let Ok(mut parsed) = fileio::read_json(&w_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| WidgetsSettings::parse(&v))
            {
                let work_w = self.primary_work_area_dip().2;
                if parsed.migrate_legacy_default_clock(work_w) {
                    let _ = fileio::write_json(&w_path, &parsed.json());
                }
                self.widgets = parsed;
            }
        } else {
            let work_w = self.primary_work_area_dip().2;
            self.widgets = WidgetsSettings::default_centered(work_w);
        }
        if selection_broken || lib_err || pl_err {
            self.selection_error =
                "Some saved settings could not be read cleanly; library was preserved.".into();
        }
        Ok(())
    }
}
impl App {
    fn size_window(&mut self, position: Option<RECT>) {
        self.size_window_to(position, 1580, 900);
    }

    fn size_window_to(&mut self, position: Option<RECT>, client_w: i32, client_h: i32) {
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: self.px(client_w),
            bottom: self.px(client_h),
        };
        let style = unsafe { GetWindowLongPtrW(self.window, GWL_STYLE) } as u32;
        let _ = adjust_window_rect_ex_for_dpi(
            &mut bounds,
            WINDOW_STYLE(style),
            false,
            WINDOW_EX_STYLE(0),
            self.dpi,
        );
        let monitor = unsafe { MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            let _ = GetMonitorInfoW(monitor, &mut info);
        }
        let work_width = info.rcWork.right - info.rcWork.left;
        let work_height = info.rcWork.bottom - info.rcWork.top;
        let width = (bounds.right - bounds.left).min(work_width - 24);
        let height = (bounds.bottom - bounds.top).min(work_height - 24);
        let x = position
            .map(|value| value.left)
            .unwrap_or(info.rcWork.left + (work_width - width) / 2);
        let y = position
            .map(|value| value.top)
            .unwrap_or(info.rcWork.top + (work_height - height) / 2);
        unsafe {
            let _ = SetWindowPos(
                self.window,
                None,
                x,
                y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn set(&mut self, id: i32, value: &str) {
        if let Some(widget) = self.control_mut(id) {
            if widget.text != value {
                widget.text = value.to_string();
                self.repaint();
            }
        }
    }

    fn optimizer_state(&self) -> OptimizerActions {
        let available = !self.busy
            || matches!(
                self.active_job.as_str(),
                "status"
                    | "startup-query"
                    | "repair-preview"
                    | "preview"
                    | "preview-still"
                    | "settings"
                    | "live"
                    | "taskbar-config"
                    | "taskbar-restore"
                    | "top-bar-config"
                    | "top-bar-restore"
                    | "top-bar-capture-on"
                    | "top-bar-capture-off"
                    | "cursor-config"
                    | "cursor-restore"
                    | "lock-screen-config"
                    | "lock-screen-activate"
                    | "lock-screen-sync-now"
                    | "lock-screen-service-install"
                    | "lock-screen-service-uninstall"
                    | "lock-screen-guard-reset"
                    | "taskbar-hud-config"
                    | "taskbar-hud-restore"
                    | "start-menu-config"
                    | "start-menu-restore"
                    | "shell-panels-config"
                    | "shell-panels-restore"
                    | "explorer-config"
                    | "explorer-restore"
                    | "radial-config"
                    | "radial-config-commit"
                    | "radial-capture-on"
                    | "radial-capture-off"
                    | "radial-toggle"
                    | "widgets-config"
                    | "widgets-restore"
            );
        compute_optimizer_actions(
            &self.library.entries,
            &self.path,
            |item| self.library.evidence(item),
            available,
            false,
            self.busy && matches!(self.active_job.as_str(), "convert" | "apply" | "apply-playlist"),
            &self.optimization,
        )
    }

    fn is_ui_available_for_job(busy: bool, active_job: &str) -> bool {
        !busy
            || matches!(
                active_job,
                "status"
                    | "startup-query"
                    | "repair-preview"
                    | "preview"
                    | "preview-still"
                    | "apply"
                    | "apply-playlist"
                    | "settings"
                    | "live"
                    | "taskbar-config"
                    | "taskbar-restore"
                    | "top-bar-config"
                    | "top-bar-restore"
                    | "top-bar-capture-on"
                    | "top-bar-capture-off"
                    | "cursor-config"
                    | "cursor-restore"
                    | "lock-screen-config"
                    | "lock-screen-activate"
                    | "lock-screen-sync-now"
                    | "lock-screen-service-install"
                    | "lock-screen-service-uninstall"
                    | "lock-screen-guard-reset"
                    | "taskbar-hud-config"
                    | "taskbar-hud-restore"
                    | "start-menu-config"
                    | "start-menu-restore"
                    | "shell-panels-config"
                    | "shell-panels-restore"
                    | "explorer-config"
                    | "explorer-restore"
                    | "radial-config"
                    | "radial-config-commit"
                    | "radial-capture-on"
                    | "radial-capture-off"
                    | "radial-toggle"
                    | "widgets-config"
                    | "widgets-restore"
            )
    }

    fn enabled(&mut self) {
        let optimizer = self.optimizer_state();
        let available = Self::is_ui_available_for_job(self.busy, &self.active_job);
        let selected = self.selected_library();
        let sort = self
            .control(SORT_COMBO)
            .map(|widget| widget.selected)
            .unwrap_or(0);
        let playlist_len = self.playlists.len();
        let playlist_info = self
            .selected_playlist()
            .map(|playlist| playlist.items.len());
        let playlist_item_sel = self
            .control(PLAYLIST_ITEMS)
            .map(|widget| widget.selected)
            .unwrap_or(-1);
        let has_preview = self.preview.is_object()
            || (!self.path.is_empty() && self.selection_error.is_empty());
        let speed_modified = self.settings.rate_milli != 1000;
        let visual_modified = self.settings.visual.values.iter().any(|&v| v != 0);
        for widget in self.controls.values_mut() {
            widget.enabled = available;
        }
        let outputs_ready = !self.outputs.is_empty();
        let running = self.running;
        if let Some(widget) = self.control_mut(APPLY) {
            widget.enabled = available && has_preview && outputs_ready;
        }
        if let Some(widget) = self.control_mut(BTN_FOOTER_AUTO_OPT) {
            widget.enabled = available;
        }
        if let Some(widget) = self.control_mut(BTN_GUIDE) {
            widget.enabled = true;
        }
        if let Some(widget) = self.control_mut(SNOW_BUTTON) {
            widget.enabled = true;
        }
        if let Some(widget) = self.control_mut(BTN_STUDIO_THEME_DARK) {
            widget.enabled = true;
        }
        if let Some(widget) = self.control_mut(BTN_STUDIO_THEME_LIGHT) {
            widget.enabled = true;
        }
        if let Some(widget) = self.control_mut(BTN_IMPORT_FOLDER) {
            widget.enabled = available;
        }
        if let Some(widget) = self.control_mut(PAUSE_BUTTON) {
            widget.enabled = available && running;
        }
        if let Some(widget) = self.control_mut(STOP_BUTTON) {
            widget.enabled = available && running;
        }
        if let Some(widget) = self.control_mut(REMOVE_ITEM) {
            widget.enabled = available && selected.is_some();
        }
        if let Some(widget) = self.control_mut(FAVORITE_BUTTON) {
            widget.enabled = available && selected.is_some();
        }
        if let Some(widget) = self.control_mut(PIN_BUTTON) {
            widget.enabled = available && selected.is_some();
        }
        if let Some(widget) = self.control_mut(LIBRARY_UP) {
            widget.enabled =
                available && sort == 0 && selected.is_some_and(|index| index > 0);
        }
        let library_len = self.library.entries.len();
        if let Some(widget) = self.control_mut(LIBRARY_DOWN) {
            widget.enabled =
                available && sort == 0 && selected.is_some_and(|index| index + 1 < library_len);
        }
        if let Some(widget) = self.control_mut(SPEED_RESET) {
            widget.enabled = available && speed_modified;
        }
        if let Some(widget) = self.control_mut(VISUAL_RESET) {
            widget.enabled = available && visual_modified;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_COMBO) {
            widget.enabled = available && playlist_len > 0;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_CREATE) {
            widget.enabled = available && playlist_len < 16;
        }
        let has_playlist = playlist_info.is_some();
        let item_count = playlist_info.unwrap_or(0);
        for id in [
            PLAYLIST_RENAME,
            PLAYLIST_DELETE,
            PLAYLIST_INTERVAL,
            PLAYLIST_SAVE,
            PLAYLIST_SHUFFLE,
            PLAYLIST_LOOP,
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && has_playlist;
            }
        }
        if let Some(widget) = self.control_mut(PLAYLIST_ADD) {
            widget.enabled = available && has_playlist && selected.is_some();
        }
        if let Some(widget) = self.control_mut(PLAYLIST_REMOVE) {
            widget.enabled = available
                && has_playlist
                && playlist_item_sel >= 0
                && (playlist_item_sel as usize) < item_count;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_UP) {
            widget.enabled = available && has_playlist && playlist_item_sel > 0;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_DOWN) {
            widget.enabled = available
                && has_playlist
                && playlist_item_sel >= 0
                && (playlist_item_sel as usize + 1) < item_count;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_START) {
            widget.enabled = available && has_playlist && item_count > 0;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_PREVIOUS) {
            widget.enabled = available && running && has_playlist && item_count > 1;
        }
        if let Some(widget) = self.control_mut(PLAYLIST_NEXT) {
            widget.enabled = available && running && has_playlist && item_count > 1;
        }
        for (id, enabled) in [
            (PLAY_ORIGINAL, optimizer.play_original),
            (PLAY_PREPARED, optimizer.play_prepared),
            (REMOVE_PREPARED, optimizer.remove),
            (RELINK_SOURCE, optimizer.relink),
            (OPTIMIZE_BUTTON, optimizer.analyze),
            (CONVERT_BUTTON, optimizer.convert),
            (CANCEL_CONVERSION, optimizer.cancel),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = enabled;
            }
        }
        let has_opt_dups = self.library.entries.iter().any(|copy| {
            let orig = text(copy, "original_path", "");
            let cp = text(copy, "path", "");
            !orig.is_empty()
                && !cp.is_empty()
                && orig != cp
                && self.library.entries.iter().any(|e| text(e, "path", "") == orig)
        });
        if let Some(widget) = self.control_mut(CHK_REPLACE_UNCOMPRESSED) {
            widget.enabled = available;
        }
        if let Some(widget) = self.control_mut(BTN_REMOVE_DUPLICATES) {
            widget.enabled = available && has_opt_dups;
        }
        let startup_enabled = self.queued_startup_target.unwrap_or(self.startup_enabled);
        let startup_queued = self.queued_startup_target.is_some();
        if let Some(widget) = self.control_mut(STARTUP_BUTTON) {
            widget.enabled = available && !startup_queued;
            widget.text = if startup_enabled {
                "[x] Start with Windows".into()
            } else {
                "[ ] Start with Windows".into()
            };
        }
        let audio_muted = self.settings.audio.muted;
        if let Some(widget) = self.control_mut(AUDIO_VOLUME) {
            widget.enabled = available && !audio_muted;
        }
        let has_day = !self.settings.behavior.day_path.is_empty();
        if let Some(widget) = self.control_mut(CLEAR_DAY_WALLPAPER) {
            widget.enabled = available && has_day;
        }
        let has_night = !self.settings.behavior.night_path.is_empty();
        if let Some(widget) = self.control_mut(CLEAR_NIGHT_WALLPAPER) {
            widget.enabled = available && has_night;
        }
        let tb_on = self.taskbar.enabled;
        let tb_clear = self.taskbar.style == "clear";
        let tb_float = self.taskbar.floating;
        for i in 0..UI_TASKBAR_STYLES.len() {
            if let Some(widget) = self.control_mut(tb_style_btn_id(i)) {
                widget.enabled = available && tb_on;
            }
        }
        if let Some(widget) = self.control_mut(CHK_TB_FLOATING) {
            widget.enabled = available && tb_on && tb_clear;
        }
        for id in [
            CHK_TB_HIDE_BORDER,
            CHK_TB_MAXIMIZED,
            CHK_TB_ADAPTIVE_FROST,
            CHK_TB_COMPACT,
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && tb_on;
            }
        }
        for id in [SLD_TB_OPACITY, SLD_TB_RIM] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && tb_on;
            }
        }
        if let Some(widget) = self.control_mut(SLD_TB_RADIUS) {
            widget.enabled = available && tb_on && (tb_float || !tb_clear);
        }
        for id in [BTN_TB_SUBTAB_STYLE, BTN_TB_SUBTAB_TWEAKS] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available;
            }
        }
        for i in 0..TASKBAR_COMBINE_MODES.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_TB_COMBINE_BASE + i) {
                widget.enabled = available && tb_on;
            }
        }
        for id in [
            CHK_TB_DOCK_ANIM,
            SLD_TB_HEIGHT,
            SLD_TB_ICON_SCALE,
            CHK_TB_HIDE_DESKTOP,
            CHK_TB_HIDE_BELL,
            CHK_TB_HIDE_CLOCK,
            CHK_TB_HIDE_INPUT,
            CHK_TB_HIDE_CHEVRON,
            SLD_TB_TRAY_SPACE,
            SLD_TB_OVERFLOW_COLS,
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && tb_on;
            }
        }
        let tb_dock_anim = self.taskbar.dock_animation;
        if let Some(widget) = self.control_mut(SLD_TB_DOCK_SCALE) {
            widget.enabled = available && tb_on && tb_dock_anim;
        }
        let sm_supported = start_menu_supported();
        let sm_on = sm_supported && self.start_menu.enabled;
        let hud_on = self.taskbar_hud.enabled;
        for id in [
            BTN_DESKTOP_TAB_TB,
            BTN_DESKTOP_TAB_TOP_BAR,
            BTN_DESKTOP_TAB_CURSORS,
            BTN_DESKTOP_TAB_LOCK_SCREEN,
            BTN_DESKTOP_TAB_STATS,
            BTN_DESKTOP_TAB_SM,
            BTN_DESKTOP_TAB_PANELS,
            BTN_DESKTOP_TAB_EXPLORER,
            BTN_DESKTOP_TAB_WHEEL,
            BTN_PREFS_TAB_GENERAL,
            BTN_PREFS_TAB_AUTOMATION,
            BTN_PREFS_TAB_ABOUT,
            BTN_PREF_PROF_ADAPTIVE,
            BTN_STUDIO_THEME_DARK,
            BTN_STUDIO_THEME_LIGHT,
            BTN_PREF_PROF_ECO,
            BTN_PREF_PROF_CINEMA,
            BTN_LS_SOURCE_CURRENT,
            BTN_LS_CHOOSE_WALLPAPER,
            BTN_TOPBAR_PREVIEW_MODE,
            BTN_TOPBAR_SUBTAB_STYLE,
            BTN_TOPBAR_SUBTAB_BEHAVIOR,
            BTN_ADD_WEB_URL,
            CHK_TOPBAR_ENABLED,
            BTN_TOPBAR_RESTORE,
            CHK_CURSOR_ENABLED,
            BTN_CURSOR_RESTORE,
            CHK_LS_SYNC_OS,
            BTN_LS_SYNC_NOW,
            CHK_LS_NATIVE_LIVE,
            BTN_LS_SERVICE_ACTION,
            CHK_LS_FAST_BOOT,
            CHK_LS_PAUSE_ON_PIN,
            CHK_LS_LIVE_STANDBY,
            BTN_LS_PREVIEW_NOW,
            CHK_LS_LOCK_ON_WAKE,
            CHK_LS_ALL_MONITORS,
            CHK_LS_CLOCK,
            CHK_LS_DATE,
            CMB_LS_IDLE,
            CHK_LS_WEATHER,
            CHK_LS_MEDIA,
            CHK_LS_BATTERY,
            CHK_LS_CLOCK_24H,
            CHK_LS_SCREENSAVER,
            BTN_LS_RESET,
            CMB_LS_CLOCK_STYLE,
            CMB_LS_SURFACE,
            CHK_HUD_ENABLED,
            BTN_HUD_RESET,
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available;
            }
        }
        let bar_on = self.top_bar.enabled;
        for id in TOPBAR_MODE_IDS
            .into_iter()
            .chain(TOPBAR_SURFACE_IDS)
            .chain(BTN_TOPBAR_MASCOT_BASE..BTN_TOPBAR_MASCOT_BASE + TOP_BAR_MASCOTS.len() as i32)
            .chain(BTN_TOPBAR_SCALE_BASE..BTN_TOPBAR_SCALE_BASE + TOP_BAR_SCALES.len() as i32)
            .chain(BTN_TOPBAR_GLOW_BASE..BTN_TOPBAR_GLOW_BASE + TOP_BAR_GLOW_THEMES.len() as i32)
            .chain([
                SLD_TOPBAR_OPACITY,
                SLD_TOPBAR_HEIGHT,
                CHK_TOPBAR_MEDIA,
                CHK_TOPBAR_MEDIA_PLAYING,
                CHK_TOPBAR_BRIGHTNESS,
                CHK_TOPBAR_VOLUME,
                CHK_TOPBAR_CLOCK,
                CHK_TOPBAR_CLOCK_24H,
                CHK_TOPBAR_REACTIVE_EYES,
                CHK_TOPBAR_FOCUS,
                CHK_TOPBAR_BATTERY,
                CHK_TOPBAR_NOTIFS,
                CHK_TOPBAR_QUICK,
                CHK_TOPBAR_SHELF,
                CHK_TOPBAR_MINIMAL,
                CHK_TOPBAR_ALL_MONS,
                CHK_TOPBAR_HIDE_FS,
                BTN_TOPBAR_TRIGGER_BASE,
                BTN_TOPBAR_TRIGGER_BASE + 1,
                BTN_TOPBAR_TRIGGER_BASE + 2,
                BTN_TOPBAR_TRIGGER_BASE + 3,
                SLD_TOPBAR_DELAY,
                BTN_TOPBAR_HOTKEY,
                BTN_TOPBAR_HOTKEY_CLEAR,
                BTN_TOPBAR_POS_BASE,
                BTN_TOPBAR_POS_BASE + 1,
                BTN_TOPBAR_POS_BASE + 2,
                BTN_TOPBAR_POS_BASE + 3,
                BTN_TOPBAR_POS_BASE + 4,
                BTN_TOPBAR_POS_BASE + 5,
                BTN_TOPBAR_POS_BASE + 6,
                BTN_TOPBAR_POS_BASE + 7,
                BTN_TOPBAR_POS_RESET,
                BTN_TOPBAR_NOTIF_MODE_BASE,
                BTN_TOPBAR_NOTIF_MODE_BASE + 1,
                BTN_TOPBAR_NOTIF_MODE_BASE + 2,
                CHK_TOPBAR_DOWNLOADS,
                CHK_TOPBAR_LIVE_CALLS,
                EDT_TOPBAR_HIDE_APPS,
                EDT_TOPBAR_MOVE_APPS,
                BTN_TOPBAR_MOVEPOS_BASE,
                BTN_TOPBAR_MOVEPOS_BASE + 1,
                BTN_TOPBAR_MOVEPOS_BASE + 2,
                BTN_TOPBAR_MOVEPOS_BASE + 3,
                BTN_TOPBAR_MOVEPOS_BASE + 4,
                BTN_TOPBAR_MOVEPOS_BASE + 5,
                BTN_TOPBAR_MOVEPOS_BASE + 6,
                BTN_TOPBAR_MOVEPOS_BASE + 7,
            ])
        {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && bar_on;
            }
        }
        let cur_on = self.cursor.enabled;
        for id in (BTN_CURSOR_PACK_BASE..BTN_CURSOR_PACK_BASE + CURSOR_PACKS.len() as i32)
            .chain(BTN_CURSOR_COLOR_BASE..BTN_CURSOR_COLOR_BASE + CURSOR_COLOR_PRESETS.len() as i32)
            .chain([
                BTN_CURSOR_PACK_NATIVE,
                BTN_CURSOR_PACK_CUSTOM,
                BTN_CURSOR_BROWSE,
                SLD_CURSOR_SIZE,
                SLD_CURSOR_TEXT_SIZE,
                CHK_CURSOR_RIPPLE,
                CHK_CURSOR_TRAIL,
            ])
        {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && cur_on;
            }
        }
        for id in [CHK_SM_ENABLED, BTN_SM_RESTORE] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && sm_supported;
            }
        }
        let pnl_on = self.shell_panels.enabled;
        for id in [CHK_PNL_ENABLED, BTN_PNL_RESTORE] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available;
            }
        }
        for id in (BTN_PNL_TILE_BASE..=BTN_PNL_TILE_BASE + 2).chain([
            SLD_PNL_OPACITY,
            SLD_PNL_BLUR,
            SLD_PNL_RADIUS,
            CHK_PNL_NOTIFS,
            CHK_PNL_CC,
            CHK_PNL_TOASTS,
            CHK_PNL_HIDE_FOCUS,
            CHK_PNL_HIDE_SCROLL,
            CHK_PNL_HIDE_PIPS,
        ])
        {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && pnl_on;
            }
        }
        let exp_on = self.explorer.enabled;
        for id in [CHK_EXP_ENABLED, BTN_EXP_RESTORE] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available;
            }
        }
        for id in (BTN_EXP_DRIVE_BASE..=BTN_EXP_DRIVE_BASE + 4)
            .chain(BTN_EXP_ICON_BASE..=BTN_EXP_ICON_BASE + 1)
            .chain([
                SLD_EXP_BLUR,
                SLD_EXP_OPACITY,
                SLD_EXP_RADIUS,
                CHK_EXP_SCROLL,
                CHK_EXP_DIVIDERS,
                CHK_EXP_COMPACT_TABS,
            ])
        {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && exp_on;
            }
        }
        let has_glass_sel = self
            .control(LST_EXP_GLASS_APPS)
            .is_some_and(|w| w.selected >= 0 && (w.selected as usize) < self.explorer.custom_glass_apps.len());
        for id in (BTN_EXP_GLASS_BACKDROP_BASE..=BTN_EXP_GLASS_BACKDROP_BASE + 2).chain([
            EDT_EXP_GLASS_EXE,
            BTN_EXP_GLASS_ADD,
            SLD_EXP_GLASS_OPACITY,
            LST_EXP_GLASS_APPS,
        ]) {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available;
            }
        }
        if let Some(widget) = self.control_mut(BTN_EXP_GLASS_DEL) {
            widget.enabled = available && has_glass_sel;
        }
        if let Some(widget) = self.control_mut(BTN_WGT_ADD_HTML) {
            widget.enabled = available;
        }
        let metric_flags = [
            self.taskbar_hud.show_cpu,
            self.taskbar_hud.show_ram,
            self.taskbar_hud.show_gpu,
            self.taskbar_hud.show_net,
            self.taskbar_hud.show_ssd,
        ];
        for i in 0..5 {
            if let Some(widget) = self.control_mut(CHK_HUD_CPU + i as i32) {
                widget.enabled = available && hud_on;
            }
            if let Some(widget) = self.control_mut(CMB_HUD_CPU_UNIT + i as i32) {
                widget.enabled = available && hud_on && metric_flags[i];
            }
        }
        let ssd_drive_on = available
            && hud_on
            && self.taskbar_hud.show_ssd
            && self.taskbar_hud.ssd_unit == "free";
        if let Some(widget) = self.control_mut(CMB_HUD_SSD_DRIVE) {
            widget.enabled = ssd_drive_on;
        }
        for i in 0..REFRESH_RATES.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_HUD_RATE_BASE + i) {
                widget.enabled = available && hud_on;
            }
        }
        for id in (BTN_HUD_STYLE_BASE..BTN_HUD_STYLE_BASE + HUD_STYLE_PRESETS.len() as i32)
            .chain(BTN_HUD_THEME_BASE..BTN_HUD_THEME_BASE + HUD_ACCENT_THEMES.len() as i32)
            .chain([
                CHK_HUD_COMPACT,
                CHK_HUD_AVOID_WIDGETS,
                CHK_HUD_CLOCK,
                CHK_HUD_BATTERY,
            ])
        {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && hud_on;
            }
        }
        for i in 0..START_MENU_THEMES.len() {
            if let Some(widget) = self.control_mut(sm_style_btn_id(i)) {
                widget.enabled = available && sm_on;
            }
        }
        for i in 0..START_MENU_SIZES.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_SM_SIZE_BASE + i) {
                widget.enabled = available && sm_on;
            }
        }
        for id in [
            BTN_SM_MINIMAL_PRESET,
            CHK_SM_HIDE_REC,
            CHK_SM_HIDE_ALL,
            CHK_SM_HIDE_SEARCH,
            CHK_SM_HIDE_FOOTER,
            CHK_SM_POWER_BUTTONS,
            SLD_SM_OPACITY,
            SLD_SM_RADIUS,
            SLD_SM_FLOAT_GAP,
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && sm_on;
            }
        }
        let rw_count = self.radial.items.len();
        let rw_sel = self
            .control(RADIAL_ITEMS_LIST)
            .map(|w| w.selected)
            .unwrap_or(-1);
        let rw_dwell = self.radial.launch_mode == "hover-dwell";
        if let Some(widget) = self.control_mut(SLD_RADIAL_DWELL) {
            widget.enabled = available && rw_dwell;
        }
        for id in [BTN_RADIAL_ADD_APP, BTN_RADIAL_ADD_FOLDER, BTN_RADIAL_ADD_PRESET] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && rw_count < MAX_RADIAL_ITEMS;
            }
        }
        if let Some(widget) = self.control_mut(BTN_RADIAL_ITEM_UP) {
            widget.enabled = available && rw_sel > 0 && (rw_sel as usize) < rw_count;
        }
        if let Some(widget) = self.control_mut(BTN_RADIAL_ITEM_REMOVE) {
            widget.enabled = available && rw_sel >= 0 && (rw_sel as usize) < rw_count;
        }
        let cat_sel_ok = self
            .control(LST_WGT_CATALOG)
            .map(|w| w.selected >= 0 && (w.selected as usize) < self.wgt_catalog_view.len())
            .unwrap_or(false);
        let wgt_len = self.widgets.widgets.len();
        if let Some(widget) = self.control_mut(BTN_WGT_ADD) {
            widget.enabled = available && cat_sel_ok && wgt_len < MAX_WIDGETS;
        }
        if let Some(widget) = self.control_mut(BTN_WGT_CLEAR_ALL) {
            widget.enabled = available && wgt_len > 0;
        }
        if let Some(widget) = self.control_mut(BTN_WGT_SAVE_PRESET) {
            widget.enabled = available && wgt_len > 0;
        }
        let has_path = !self.path.is_empty();
        if let Some(widget) = self.control_mut(BTN_WGT_LINK_PRESET) {
            widget.enabled = available && has_path;
        }
        let wgt_sel = self.selected_widget_index();
        let has_wgt_sel = wgt_sel.is_some();
        let can_browse = wgt_sel
            .and_then(|i| self.widgets.widgets.get(i))
            .is_some_and(|w| {
                w.kind == "photo_frame"
                    || w.kind == "app_dock"
                    || litewall_core::widgets::is_clock_format_widget(&w.kind)
            });
        for id in [
            BTN_WGT_TOGGLE_VIS,
            BTN_WGT_REMOVE,
            CHK_WGT_LOCK_ONE,
            CHK_WGT_AUTO_SNAP,
            BTN_WGT_SNAP_CENTER,
            CMB_WGT_TEXT_MODE,
            CMB_WGT_SNAP,
            CMB_WGT_VISIBILITY,
            SLD_WGT_SCALE,
            SLD_WGT_OPACITY,
            EDT_WGT_PARAM,
            BTN_WGT_PARAM_SAVE,
            BTN_WGT_PARAM_RESET,
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && has_wgt_sel;
            }
        }
        for i in 0..4 {
            if let Some(widget) = self.control_mut(BTN_WGT_SURF_BASE + i) {
                widget.enabled = available && has_wgt_sel;
            }
        }
        for i in 0..WIDGET_ACCENT_PRESETS.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_WGT_ACCENT_BASE + i) {
                widget.enabled = available && has_wgt_sel;
            }
        }
        if let Some(widget) = self.control_mut(BTN_WGT_PARAM_BROWSE) {
            widget.enabled = available && can_browse;
        }
        self.repaint();
    }

    fn refresh_library(&mut self) {
        self.still_dirty = true;
        self.library_view.clear();
        let needle = self
            .control(SEARCH_BOX)
            .map(|widget| widget.text.to_lowercase())
            .unwrap_or_default();
        let sort = self
            .control(SORT_COMBO)
            .map(|widget| widget.selected)
            .unwrap_or(0);
        for (index, entry) in self.library.entries.iter().enumerate() {
            let title = text(entry, "path", "").to_lowercase();
            if !title.contains(&needle)
                || ((sort == 3 || self.library_filter == 1) && !flag(entry, "favorite"))
                || (self.library_filter == 2 && !flag(entry, "pinned"))
            {
                continue;
            }
            self.library_view.push(index);
        }
        let entries = self.library.entries.clone();
        self.library_view.sort_by(|a, b| {
            let x = &entries[*a];
            let y = &entries[*b];
            if flag(x, "pinned") != flag(y, "pinned") {
                return flag(y, "pinned").cmp(&flag(x, "pinned"));
            }
            if sort == 1 {
                let name = |entry: &Json| {
                    Path::new(&text(entry, "path", ""))
                        .file_name()
                        .map(|value| value.to_string_lossy().to_lowercase())
                        .unwrap_or_default()
                };
                name(x).cmp(&name(y))
            } else if sort == 2 {
                number(y, "recent")
                    .partial_cmp(&number(x, "recent"))
                    .unwrap_or(std::cmp::Ordering::Equal)
            } else {
                a.cmp(b)
            }
        });
        let preview_poster = text(&self.preview, "poster", "");
        let entries = self.library.entries.clone();
        self.library_bitmaps.retain(|key, _| {
            key == &preview_poster
                || entries
                    .iter()
                    .any(|entry| text(entry, "poster", "") == *key)
        });
        let mut items = Vec::new();
        let mut selected = -1;
        for (view_index, library_index) in self.library_view.iter().enumerate() {
            let entry = &self.library.entries[*library_index];
            let entry_path = text(entry, "path", "");
            let name = if entry.str_field("kind") == Some("web")
                || litewall_core::web_wallpaper::is_web_source_path(&entry_path)
            {
                text(entry, "name", &entry_path)
            } else {
                Path::new(&entry_path)
                    .file_name()
                    .map(|value| value.to_string_lossy().to_string())
                    .unwrap_or_default()
            };
            let prefix = if flag(entry, "pinned") { "↑ " } else { "" };
            let star = if flag(entry, "favorite") { "★ " } else { "" };
            items.push(format!("{prefix}{star}{name}"));
            if entry_path == self.path {
                selected = view_index as i32;
            }
        }
        let saved_top = self
            .control(LIBRARY_LIST)
            .map(|widget| widget.top)
            .unwrap_or(0);
        let view_len = self.library_view.len();
        if let Some(widget) = self.control_mut(LIBRARY_LIST) {
            widget.items = items;
            widget.selected = selected;
            let rows = ((widget.rect.h / list_row_height(LIBRARY_LIST)) as i32).max(1);
            let max_top = (view_len as i32 - rows).max(0);
            widget.top = saved_top.clamp(0, max_top);
            if selected >= 0 {
                if selected < widget.top {
                    widget.top = selected;
                } else if selected >= widget.top + rows {
                    widget.top = selected - rows + 1;
                }
            }
        }
        self.enabled();
        self.repaint();
    }

    fn queue_library_repairs(&mut self) {
        for entry in &self.library.entries {
            let p = text(entry, "path", "");
            let is_web = entry.str_field("kind") == Some("web")
                || litewall_core::web_wallpaper::is_web_source_path(&p);
            let source_ok = if is_web {
                let low = p.to_ascii_lowercase();
                low.starts_with("https://") || low.starts_with("http://") || Path::new(&p).is_file()
            } else {
                Path::new(&p).is_file()
            };
            if !p.is_empty()
                && p != self.path
                && source_ok
                && !self.library.fresh(entry)
                && !self.repair_queue.contains(&p)
            {
                self.repair_queue.push(p);
            }
        }
    }

    fn load_thumbnail(&mut self) {
        self.still_dirty = true;
        self.job("status", false);
    }

    fn select_library(&mut self, index: usize, apply_now: bool) {
        if index >= self.library.entries.len() {
            return;
        }
        if self.busy {
            self.pending_selection = text(&self.library.entries[index], "path", "");
            self.pending_selection_apply |= apply_now;
            return;
        }
        let item = self.library.entries[index].clone();
        self.path = text(&item, "path", "");
        if let Some(view_index) = self
            .library_view
            .iter()
            .position(|&entry_idx| entry_idx == index)
        {
            let row_h = list_row_height(LIBRARY_LIST);
            if let Some(widget) = self.controls.get_mut(&LIBRARY_LIST) {
                widget.selected = view_index as i32;
                if widget.rect.h > 0.0 && row_h > 0.0 {
                    let rows = ((widget.rect.h / row_h) as i32).max(1);
                    widget.top =
                        clamp_list_scroll(widget.top, widget.selected, widget.items.len(), rows);
                }
            }
        }
        self.selection_error.clear();
        self.save();
        let is_web = item.str_field("kind") == Some("web")
            || litewall_core::web_wallpaper::is_web_source_path(&self.path);
        if is_web {
            let local_missing = {
                let low = self.path.to_ascii_lowercase();
                !low.starts_with("https://")
                    && !low.starts_with("http://")
                    && !Path::new(&self.path).is_file()
            };
            if local_missing {
                self.preview = Json::Null;
                self.preview_bitmap = None;
                self.thumbnail = None;
                self.selection_error = "Local HTML file is missing or moved.".into();
                self.set(STATUS_TITLE, "Source file is missing");
                let missing = self.selection_error.clone();
                self.set(STATUS_DETAIL, &missing);
                self.enabled();
                return;
            }
            self.optimization = Json::Null;
            self.preview = item.clone();
            let poster = text(&item, "poster", "");
            let has_poster = !poster.is_empty() && Path::new(&poster).is_file();
            let title = text(&item, "name", "Web Wallpaper");
            let detail = self.path.clone();
            self.set(STATUS_TITLE, &title);
            self.set(STATUS_DETAIL, &detail);
            self.enabled();
            if has_poster {
                if let Some(still) = self.library_bitmaps.get(&poster) {
                    self.preview_bitmap = Some(still.clone());
                    self.thumbnail = Some(still.clone());
                    self.preview_path = poster;
                } else {
                    self.preview_bitmap = None;
                    self.thumbnail = None;
                    self.preview_path.clear();
                    self.still_dirty = true;
                    self.job("preview-still", false);
                }
                self.job("status", false);
                if apply_now {
                    self.job("apply", false);
                }
            } else {
                self.preview_bitmap = None;
                self.thumbnail = None;
                self.preview_path.clear();
                self.set(STATUS_TITLE, "Fetching web preview...");
                if apply_now {
                    self.pending_action = "apply".into();
                }
                self.job("preview", false);
            }
            return;
        }
        if !Path::new(&self.path).is_file() {
            self.preview = Json::Null;
            self.preview_bitmap = None;
            self.thumbnail = None;
            self.selection_error =
                "Source file is missing or moved. Relink its new location; originals are never moved."
                    .into();
            self.set(STATUS_TITLE, "Source file is missing");
            let missing = self.selection_error.clone();
            self.set(STATUS_DETAIL, &missing);
            self.enabled();
            return;
        }
        if !self.library.fresh(&item) {
            self.preview = Json::Null;
            self.preview_bitmap = None;
            self.thumbnail = None;
            self.selection_error.clear();
            self.set(STATUS_TITLE, "Refreshing wallpaper preview...");
            self.set(STATUS_DETAIL, &paths::file_name(&self.path));
            if apply_now {
                self.pending_action = "apply".into();
            }
            self.enabled();
            self.job("preview", false);
            return;
        }
        self.optimization = Json::Null;
        self.preview = item.clone();
        let poster = text(&item, "poster", "");
        if !poster.is_empty() {
            if let Some(still) = self.library_bitmaps.get(&poster) {
                self.preview_bitmap = Some(still.clone());
                self.thumbnail = Some(still.clone());
            }
            if self.preview_path != poster {
                self.still_dirty = true;
                self.job("preview-still", false);
            }
        }
        self.job("status", false);
        if apply_now {
            self.job("apply", false);
        }
    }

    fn refresh_playlists(&mut self, chosen: &str) {
        let mut selected = if self.playlists.is_empty() { -1 } else { 0 };
        for (index, playlist) in self.playlists.iter().enumerate() {
            if playlist.id == chosen {
                selected = index as i32;
            }
        }
        let names: Vec<String> = self.playlists.iter().map(|p| p.name.clone()).collect();
        if let Some(widget) = self.control_mut(PLAYLIST_COMBO) {
            widget.items = names;
            widget.selected = selected;
        }
        self.refresh_playlist();
    }

    fn selected_playlist(&self) -> Option<&Playlist> {
        let index = self.control(PLAYLIST_COMBO)?.selected;
        if index < 0 {
            return None;
        }
        self.playlists.get(index as usize)
    }

    fn selected_playlist_mut(&mut self) -> Option<&mut Playlist> {
        let index = self.control(PLAYLIST_COMBO)?.selected;
        if index < 0 {
            return None;
        }
        self.playlists.get_mut(index as usize)
    }

    fn refresh_playlist(&mut self) {
        let playlist = self.selected_playlist().cloned();
        if let Some(widget) = self.control_mut(PLAYLIST_ITEMS) {
            widget.items = playlist
                .as_ref()
                .map(|playlist| {
                    playlist
                        .items
                        .iter()
                        .map(|source| paths::file_name(source))
                        .collect()
                })
                .unwrap_or_default();
            widget.selected = -1;
            widget.top = 0;
        }
        self.set(
            PLAYLIST_NAME,
            playlist.as_ref().map(|p| p.name.as_str()).unwrap_or(""),
        );
        if let Some(widget) = self.control_mut(CMB_PLAYLIST_MODE) {
            let eff = playlist
                .as_ref()
                .map(|p| p.effective_rotation_mode())
                .unwrap_or("manual");
            widget.selected = PLAYLIST_ROTATION_MODES
                .iter()
                .position(|&(k, _)| k == eff)
                .unwrap_or(0) as i32;
        }
        self.set(
            PLAYLIST_INTERVAL,
            &playlist
                .as_ref()
                .map(|p| p.seconds)
                .unwrap_or(0)
                .to_string(),
        );
        self.set(
            PLAYLIST_SHUFFLE,
            if playlist.as_ref().map(|p| p.shuffle).unwrap_or(false) {
                "[x] Shuffle"
            } else {
                "[ ] Shuffle"
            },
        );
        self.set(
            PLAYLIST_LOOP,
            if playlist.as_ref().map(|p| p.looped).unwrap_or(true) {
                "[x] Loop"
            } else {
                "[ ] Loop"
            },
        );
        self.enabled();
    }

    fn set_controls(&mut self) {
        self.sync_preset();
        let visuals = self.settings.visual.values;
        for index in 0..5 {
            if let Some(widget) = self.control_mut(VISUAL_BRIGHTNESS + index) {
                widget.value = visuals[index as usize];
            }
            self.set(225 + index, &visuals[index as usize].to_string());
        }
        let mode_index = match self.monitor_mode.as_str() {
            "duplicate" => 1,
            "span" => 2,
            _ => 0,
        };
        if let Some(widget) = self.control_mut(MONITOR_MODE_COMBO) {
            widget.selected = mode_index;
        }
        let muted = self.settings.audio.muted;
        let auto_other = self.settings.audio.auto_mute_other_audio;
        let auto_fs = self.settings.audio.auto_mute_fullscreen;
        let vol = self.settings.audio.volume.clamp(0, 100);
        if let Some(widget) = self.control_mut(AUDIO_MUTE) {
            widget.text = if muted {
                "[x] Mute audio".into()
            } else {
                "[ ] Mute audio".into()
            };
        }
        if let Some(widget) = self.control_mut(AUDIO_VOLUME) {
            widget.value = vol;
        }
        self.set(AUDIO_VOLUME_VAL, &format!("{vol}%"));
        if let Some(widget) = self.control_mut(AUDIO_AUTO_OTHER) {
            widget.text = if auto_other {
                "[x] Auto-mute on other audio".into()
            } else {
                "[ ] Auto-mute on other audio".into()
            };
        }
        if let Some(widget) = self.control_mut(AUDIO_AUTO_FS) {
            widget.text = if auto_fs {
                "[x] Auto-mute in fullscreen".into()
            } else {
                "[ ] Auto-mute in fullscreen".into()
            };
        }
        let rate = self.settings.rate_milli;
        if let Some(widget) = self.control_mut(SPEED_SLIDER) {
            widget.value = rate;
        }
        self.set(SPEED_VALUE, &format!("{:.2}", rate as f64 / 1000.0));
        let fullscreen = if self.settings.behavior.fullscreen == "keep" {
            1
        } else if self.settings.behavior.fullscreen == "release" {
            2
        } else {
            0
        };
        if let Some(widget) = self.control_mut(FULLSCREEN_COMBO) {
            widget.selected = fullscreen;
        }
        let focus = if self.settings.behavior.focus == "pause" {
            1
        } else {
            0
        };
        if let Some(widget) = self.control_mut(FOCUS_COMBO) {
            widget.selected = focus;
        }
        let covered = if self.settings.behavior.covered == "keep" {
            1
        } else {
            0
        };
        if let Some(widget) = self.control_mut(COVERED_COMBO) {
            widget.selected = covered;
        }
        let power = if self.settings.behavior.power == "normal" {
            0
        } else if self.settings.behavior.power == "reduce" {
            1
        } else {
            2
        };
        if let Some(widget) = self.control_mut(POWER_COMBO) {
            widget.selected = power;
        }
        let hotkeys_on = self.settings.behavior.hotkeys;
        if let Some(widget) = self.control_mut(HOTKEYS_TOGGLE) {
            widget.text = if hotkeys_on {
                "[x] Global hotkeys".into()
            } else {
                "[ ] Global hotkeys".into()
            };
        }
        let auto_opt_on = self.auto_optimize_wallpapers;
        if let Some(widget) = self.control_mut(AUTO_OPTIMIZE_TOGGLE) {
            widget.text = if auto_opt_on {
                "[x] Auto-optimize".into()
            } else {
                "[ ] Auto-optimize".into()
            };
        }
        let scheme_idx = self.detected_hotkey_scheme();
        if let Some(widget) = self.control_mut(HOTKEY_SCHEME_COMBO) {
            let mut items = vec![
                "Ctrl + Alt".into(),
                "Ctrl + Shift".into(),
                "Alt + Shift".into(),
                "Win + Alt".into(),
            ];
            if scheme_idx == 4 {
                items.push("Custom".into());
            }
            widget.items = items;
            widget.selected = scheme_idx;
        }
        let pause_csv = format_pause_apps_csv(&self.settings.behavior.pause_apps);
        if self.focused != PAUSE_APPS_EDIT {
            if let Some(widget) = self.control_mut(PAUSE_APPS_EDIT) {
                widget.text = pause_csv;
            }
        }
        if let Some(widget) = self.control_mut(PAUSE_APPS_CYCLE) {
            widget.text = "Presets".into();
        }
        let mode_sel = match self.settings.behavior.auto_switch_mode.as_str() {
            "theme" => 1,
            "schedule" => 2,
            _ => 0,
        };
        if let Some(widget) = self.control_mut(AUTO_SWITCH_MODE) {
            widget.selected = mode_sel;
        }
        let day_h = self.settings.behavior.day_hour.min(23);
        let night_h = self.settings.behavior.night_hour.min(23);
        if let Some(widget) = self.control_mut(AUTO_SWITCH_HOURS) {
            widget.selected = i32::from(day_h);
        }
        if let Some(widget) = self.control_mut(AUTO_SWITCH_NIGHT_HOUR) {
            widget.selected = i32::from(night_h);
        }
        let day_name = if self.settings.behavior.day_path.is_empty() {
            "Set Day Wallpaper".into()
        } else {
            format!("Day: {}", paths::file_name(&self.settings.behavior.day_path))
        };
        if let Some(widget) = self.control_mut(SET_DAY_WALLPAPER) {
            widget.text = day_name;
        }
        let night_name = if self.settings.behavior.night_path.is_empty() {
            "Set Night Wallpaper".into()
        } else {
            format!(
                "Night: {}",
                paths::file_name(&self.settings.behavior.night_path)
            )
        };
        if let Some(widget) = self.control_mut(SET_NIGHT_WALLPAPER) {
            widget.text = night_name;
        }
        // Taskbar Studio controls
        let check_text = |on: bool, label: &str| {
            if on {
                format!("[x] {label}")
            } else {
                format!("[ ] {label}")
            }
        };
        let tb = self.taskbar.clone();
        if let Some(widget) = self.control_mut(CHK_TB_ENABLED) {
            widget.text = check_text(tb.enabled, "Enable taskbar");
        }
        if let Some(widget) = self.control_mut(CHK_TB_FLOATING) {
            widget.text = check_text(tb.floating, "Floating bar");
        }
        if let Some(widget) = self.control_mut(CHK_TB_HIDE_BORDER) {
            widget.text = check_text(tb.hide_border, "Hide top line");
        }
        if let Some(widget) = self.control_mut(CHK_TB_MAXIMIZED) {
            widget.text = check_text(tb.maximized_style != "same", "Solid when maximized");
        }
        if let Some(widget) = self.control_mut(CHK_TB_ADAPTIVE_FROST) {
            widget.text = check_text(tb.adaptive_frost, "Adaptive frost");
        }
        if let Some(widget) = self.control_mut(CHK_TB_COMPACT) {
            widget.text = check_text(tb.compact_height, "Compact height");
        }
        if let Some(widget) = self.control_mut(SLD_TB_OPACITY) {
            widget.value = i32::from(tb.opacity);
        }
        self.set(
            LBL_TB_OPACITY,
            &if tb.opacity == 0 {
                if tb.style == "clear" {
                    "Tint / Opacity · 0% (Clear)".to_string()
                } else {
                    "Tint / Opacity · 0% (Crystal)".to_string()
                }
            } else {
                format!("Tint / Opacity · {}%", tb.opacity)
            },
        );
        if let Some(widget) = self.control_mut(SLD_TB_RIM) {
            widget.value = i32::from(tb.rim_intensity);
        }
        self.set(LBL_TB_RIM, &format!("Rim Glow · {}%", tb.rim_intensity));
        if let Some(widget) = self.control_mut(SLD_TB_RADIUS) {
            widget.value = i32::from(tb.corner_radius);
        }
        self.set(
            LBL_TB_RADIUS,
            &if tb.corner_radius == 0 && tb.style != "clear" {
                "Corner roundness · Auto".to_string()
            } else {
                format!("Corner roundness · {} px", tb.corner_radius)
            },
        );
        let tb_status = self.taskbar_status_text.clone();
        self.set(LBL_TB_STATUS, &tb_status);
        if let Some(widget) = self.control_mut(CHK_TB_DOCK_ANIM) {
            widget.text = check_text(tb.dock_animation, "Hover dock zoom");
        }
        if let Some(widget) = self.control_mut(SLD_TB_DOCK_SCALE) {
            widget.value = i32::from(tb.dock_max_scale_pct);
        }
        self.set(
            LBL_TB_DOCK_SCALE,
            &format!("Zoom scale · {}%", tb.dock_max_scale_pct),
        );
        if let Some(widget) = self.control_mut(SLD_TB_HEIGHT) {
            widget.value = if tb.height_px == 0 {
                32
            } else {
                i32::from(tb.height_px)
            };
        }
        self.set(
            LBL_TB_HEIGHT,
            &if tb.height_px == 0 {
                "Bar height · Auto".to_string()
            } else {
                format!("Bar height · {} px", tb.height_px)
            },
        );
        if let Some(widget) = self.control_mut(SLD_TB_ICON_SCALE) {
            widget.value = i32::from(tb.icon_scale_pct);
        }
        self.set(
            LBL_TB_ICON_SCALE,
            &format!("Icon scale · {}%", tb.icon_scale_pct),
        );
        for (id, checked, label) in [
            (CHK_TB_HIDE_DESKTOP, tb.hide_tray_show_desktop, "Hide Show Desktop"),
            (CHK_TB_HIDE_BELL, tb.hide_tray_bell, "Hide Bell"),
            (CHK_TB_HIDE_CLOCK, tb.hide_tray_clock, "Hide Clock"),
            (CHK_TB_HIDE_INPUT, tb.hide_tray_input, "Hide Language"),
            (CHK_TB_HIDE_CHEVRON, tb.hide_tray_chevron, "Hide Chevron (^)"),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.text = check_text(checked, label);
            }
        }
        if let Some(widget) = self.control_mut(SLD_TB_TRAY_SPACE) {
            widget.value = i32::from(tb.tray_icon_spacing);
        }
        self.set(
            LBL_TB_TRAY_SPACE,
            &format!("Tray spacing · {} px", tb.tray_icon_spacing),
        );
        if let Some(widget) = self.control_mut(SLD_TB_OVERFLOW_COLS) {
            widget.value = if tb.overflow_grid_cols == 0 {
                2
            } else {
                i32::from(tb.overflow_grid_cols)
            };
        }
        self.set(
            LBL_TB_OVERFLOW_COLS,
            &if tb.overflow_grid_cols == 0 {
                "Overflow cols · Auto".to_string()
            } else {
                format!("Overflow cols · {}", tb.overflow_grid_cols)
            },
        );

        let bar = self.top_bar.clone();
        for (id, checked, label) in [
            (CHK_TOPBAR_ENABLED, bar.enabled, "Enable Dynamic Island"),
            (CHK_TOPBAR_MEDIA, bar.show_media, "Media controls"),
            (CHK_TOPBAR_MEDIA_PLAYING, bar.media_only_when_playing, "Only while playing"),
            (CHK_TOPBAR_BRIGHTNESS, bar.show_brightness, "Brightness slider"),
            (CHK_TOPBAR_VOLUME, bar.show_volume, "Volume slider"),
            (CHK_TOPBAR_CLOCK, bar.show_clock, "Clock"),
            (CHK_TOPBAR_BATTERY, bar.show_battery, "Battery"),
            (CHK_TOPBAR_NOTIFS, bar.show_notifications, "Notifications"),
            (CHK_TOPBAR_QUICK, bar.show_quick_actions, "Quick actions"),
            (CHK_TOPBAR_SHELF, bar.show_shelf, "File Drop Shelf"),
            (CHK_TOPBAR_MINIMAL, bar.minimal_notch, "Minimal idle"),
            (CHK_TOPBAR_ALL_MONS, bar.all_monitors, "All monitors"),
            (CHK_TOPBAR_HIDE_FS, bar.hide_in_fullscreen, "Hide in fullscreen"),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.text = check_text(checked, label);
            }
        }
        if let Some(widget) = self.control_mut(CHK_TOPBAR_CLOCK_24H) {
            widget.text = if bar.clock_24h { "24h" } else { "12h" }.into();
        }
        if let Some(widget) = self.control_mut(CHK_TOPBAR_REACTIVE_EYES) {
            widget.text = check_text(bar.reactive_eyes, "Reactive eyes & mood");
        }
        if let Some(widget) = self.control_mut(CHK_TOPBAR_FOCUS) {
            widget.text = check_text(bar.show_focus, "Focus timer tab");
        }
        if let Some(widget) = self.control_mut(SLD_TOPBAR_OPACITY) {
            widget.value = i32::from(bar.opacity);
        }
        self.set(LBL_TOPBAR_OPACITY, &format!("Opacity · {}%", bar.opacity));
        if let Some(widget) = self.control_mut(SLD_TOPBAR_HEIGHT) {
            widget.value = i32::from(bar.height_px);
        }
        self.set(LBL_TOPBAR_HEIGHT, &format!("Bar height · {} px", bar.height_px));
        if let Some(widget) = self.control_mut(SLD_TOPBAR_DELAY) {
            widget.value = i32::from(bar.hover_delay_ms.min(1000));
        }
        self.set(
            LBL_TOPBAR_DELAY,
            &if bar.trigger_mode == "click" {
                "Hover delay · disabled in Click Only mode".into()
            } else if bar.hover_delay_ms == 0 {
                "Hover delay · 0 ms (instant)".into()
            } else {
                format!("Hover delay · {} ms", bar.hover_delay_ms)
            },
        );
        let rec_tb_hk = self.recording_top_bar_hotkey;
        if let Some(widget) = self.control_mut(BTN_TOPBAR_HOTKEY) {
            widget.text = if rec_tb_hk {
                "Press shortcut keys… (Esc cancels)".into()
            } else if bar.hotkey.trim().is_empty() {
                "None · Click to set hotkey".into()
            } else {
                bar.hotkey.clone()
            };
        }
        let pos_hint = if bar.position == "custom" {
            format!(
                "Custom ({}%, {}%) · Click & drag Island anywhere",
                bar.custom_x_pct, bar.custom_y_pct
            )
        } else {
            "Tip: Click and drag the Island anywhere anytime".into()
        };
        self.set(LBL_TOPBAR_POS_HINT, &pos_hint);
        if let Some(widget) = self.control_mut(CHK_TOPBAR_DOWNLOADS) {
            widget.text = check_text(bar.show_downloads, "Live downloads");
        }
        if let Some(widget) = self.control_mut(CHK_TOPBAR_LIVE_CALLS) {
            widget.text = check_text(bar.show_live_calls, "Live calls");
        }
        if self.focused != EDT_TOPBAR_HIDE_APPS {
            if let Some(widget) = self.control_mut(EDT_TOPBAR_HIDE_APPS) {
                widget.text = format_top_bar_apps(&bar.hide_apps);
            }
        }
        if self.focused != EDT_TOPBAR_MOVE_APPS {
            if let Some(widget) = self.control_mut(EDT_TOPBAR_MOVE_APPS) {
                widget.text = format_top_bar_apps(&bar.reposition_apps);
            }
        }
        let top_bar_status = self.top_bar_status_text.clone();
        self.set(LBL_TOPBAR_STATUS, &top_bar_status);

        let cur = self.cursor.clone();
        for (id, checked, label) in [
            (CHK_CURSOR_ENABLED, cur.enabled, "Enable custom cursor"),
            (CHK_CURSOR_RIPPLE, cur.click_ripple, "Click ripple FX"),
            (CHK_CURSOR_TRAIL, cur.cursor_trail, "Motion trail"),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.text = check_text(checked, label);
            }
        }
        if let Some(widget) = self.control_mut(SLD_CURSOR_SIZE) {
            widget.value = i32::from(cur.size_px);
        }
        self.set(LBL_CURSOR_SIZE, &format!("Size · {} px", cur.size_px));
        if let Some(widget) = self.control_mut(SLD_CURSOR_TEXT_SIZE) {
            widget.value = i32::from(cur.text_size_pct);
        }
        self.set(LBL_CURSOR_TEXT_SIZE, &format!("Text · {}%", cur.text_size_pct));
        if let Some(widget) = self.control_mut(BTN_CURSOR_PACK_CUSTOM) {
            widget.text = if cur.custom_dir.is_empty() {
                "Custom Folder".into()
            } else {
                format!("Custom · {}", paths::file_name(&cur.custom_dir))
            };
        }
        let replace_uncompressed = self.replace_uncompressed_on_optimize;
        if let Some(widget) = self.control_mut(CHK_REPLACE_UNCOMPRESSED) {
            widget.text = check_text(
                replace_uncompressed,
                "Remove original entry after optimize",
            );
        }
        let cur_status = self.cursor_status_text.clone();
        self.set(LBL_CURSOR_STATUS, &cur_status);

        let ls = self.lock_screen.clone();
        for (id, checked, label) in [
            (CHK_LS_SYNC_OS, ls.sync_os_lock_wallpaper, "Sync static poster to Win+L"),
            (CHK_LS_NATIVE_LIVE, ls.native_live_lock_enabled && self.native_lock_service_installed, "True Win+L Live Video (Admin)"),
            (CHK_LS_FAST_BOOT, ls.fast_boot_launch, "Instant Boot Launch"),
            (CHK_LS_PAUSE_ON_PIN, ls.native_pause_on_pin, "Pause on PIN screen"),
            (CHK_LS_LIVE_STANDBY, ls.live_standby_enabled, "Live Lock Screen (Ctrl+Alt+L)"),
            (CHK_LS_LOCK_ON_WAKE, ls.lock_windows_on_wake, "Lock Win on wake"),
            (CHK_LS_ALL_MONITORS, ls.all_monitors, "All monitors"),
            (CHK_LS_CLOCK, ls.show_clock, "Clock"),
            (CHK_LS_DATE, ls.show_date, "Date"),
            (CHK_LS_WEATHER, ls.show_weather, "Weather"),
            (CHK_LS_MEDIA, ls.show_media, "Media controls"),
            (CHK_LS_BATTERY, ls.show_battery, "Battery"),
            (CHK_LS_CLOCK_24H, ls.clock_24h, "24-hour clock"),
            (CHK_LS_SCREENSAVER, ls.screensaver_mode, "Screensaver mode"),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.text = check_text(checked, label);
            }
        }
        if let Some(widget) = self.control_mut(CMB_LS_IDLE) {
            widget.selected = LOCK_IDLE_OPTIONS
                .iter()
                .position(|&(m, _)| m == ls.idle_minutes)
                .unwrap_or(0) as i32;
        }
        if let Some(widget) = self.control_mut(CMB_LS_CLOCK_STYLE) {
            widget.selected = LOCK_CLOCK_STYLES
                .iter()
                .position(|&(id, _)| id == ls.clock_style)
                .unwrap_or(0) as i32;
        }
        if let Some(widget) = self.control_mut(CMB_LS_SURFACE) {
            widget.selected = LOCK_WIDGET_SURFACES
                .iter()
                .position(|&(id, _)| id == ls.widget_surface)
                .unwrap_or(0) as i32;
        }
        let svc_action_label = if self.native_lock_crash_guard_tripped || self.native_lock_inject_blocked {
            "Reset Guard"
        } else if self.native_lock_service_installed {
            "Remove Service"
        } else {
            "Install (Admin)"
        };
        if let Some(widget) = self.control_mut(BTN_LS_SERVICE_ACTION) {
            widget.text = svc_action_label.into();
        }
        let ls_status = self.lock_screen_status_text.clone();
        self.set(LBL_LS_STATUS, &ls_status);
        let tb_expanded = self.top_bar_preview_expanded;
        if let Some(widget) = self.control_mut(BTN_TOPBAR_PREVIEW_MODE) {
            widget.text = if tb_expanded {
                "Preview: Expanded".into()
            } else {
                "Preview: Idle".into()
            };
        }

        let sm = self.start_menu.clone();
        if let Some(widget) = self.control_mut(CHK_SM_ENABLED) {
            widget.text = check_text(start_menu_supported() && sm.enabled, "Enable Start Menu");
        }
        if let Some(widget) = self.control_mut(SLD_SM_OPACITY) {
            widget.value = i32::from(sm.opacity);
        }
        self.set(
            LBL_SM_OPACITY,
            &if sm.opacity == 0 {
                if sm.style == "clear" {
                    "Surface tint · 0% (Clear)".to_string()
                } else {
                    "Surface tint · 0% (Crystal)".to_string()
                }
            } else {
                format!("Surface tint · {}%", sm.opacity)
            },
        );
        if let Some(widget) = self.control_mut(CHK_SM_HIDE_REC) {
            widget.text = check_text(sm.hide_recommended, "Pinned only");
        }
        if let Some(widget) = self.control_mut(CHK_SM_HIDE_ALL) {
            widget.text = check_text(sm.hide_all_apps, "Hide All Apps");
        }
        if let Some(widget) = self.control_mut(CHK_SM_HIDE_SEARCH) {
            widget.text = check_text(sm.hide_search, "Hide search bar");
        }
        if let Some(widget) = self.control_mut(CHK_SM_HIDE_FOOTER) {
            widget.text = check_text(sm.hide_footer, "Hide power & account");
        }
        if let Some(widget) = self.control_mut(CHK_SM_POWER_BUTTONS) {
            widget.text = check_text(sm.power_buttons, "Quick power buttons");
        }
        if let Some(widget) = self.control_mut(SLD_SM_RADIUS) {
            widget.value = i32::from(sm.corner_radius);
        }
        self.set(
            LBL_SM_RADIUS,
            &format!("Corner roundness · {} px", sm.corner_radius),
        );
        if let Some(widget) = self.control_mut(SLD_SM_FLOAT_GAP) {
            widget.value = i32::from(sm.float_gap);
        }
        self.set(
            LBL_SM_FLOAT_GAP,
            &format!("Float gap · {} px", sm.float_gap),
        );
        let sm_status = self.start_menu_status_text.clone();
        self.set(LBL_SM_STATUS, &sm_status);

        let pnl = self.shell_panels.clone();
        if let Some(w) = self.control_mut(CHK_PNL_ENABLED) {
            w.text = check_text(pnl.enabled, "Enable Panels");
        }
        for (id, v) in [
            (SLD_PNL_OPACITY, i32::from(pnl.opacity)),
            (SLD_PNL_BLUR, i32::from(pnl.blur_amount)),
            (SLD_PNL_RADIUS, i32::from(pnl.corner_radius)),
        ] {
            if let Some(w) = self.control_mut(id) {
                w.value = v;
            }
        }
        self.set(LBL_PNL_OPACITY, &format!("Tint · {}%", pnl.opacity));
        let pnl_blur_label = if pnl.blur_amount == 0 {
            "Blur · Off".to_string()
        } else {
            format!("Blur · {} px", pnl.blur_amount)
        };
        self.set(LBL_PNL_BLUR, &pnl_blur_label);
        self.set(LBL_PNL_RADIUS, &format!("Corners · {} px", pnl.corner_radius));
        for (id, checked, lbl) in [
            (CHK_PNL_NOTIFS, pnl.style_notifications, "Notifications & Cal."),
            (CHK_PNL_CC, pnl.style_control_center, "Control Center"),
            (CHK_PNL_TOASTS, pnl.style_toasts, "Toasts"),
            (CHK_PNL_HIDE_FOCUS, pnl.hide_focus_section, "Hide Focus bar"),
            (CHK_PNL_HIDE_SCROLL, pnl.hide_scrollbars, "Clean scrollbars"),
            (CHK_PNL_HIDE_PIPS, pnl.hide_pipspager, "Hide pager dots"),
        ] {
            if let Some(w) = self.control_mut(id) {
                w.text = check_text(checked, lbl);
            }
        }
        let pnl_status = self.shell_panels_status_text.clone();
        self.set(LBL_PNL_STATUS, &pnl_status);

        let exp = self.explorer.clone();
        if let Some(w) = self.control_mut(CHK_EXP_ENABLED) {
            w.text = check_text(exp.enabled, "Enable Explorer");
        }
        for (id, v) in [
            (SLD_EXP_BLUR, i32::from(exp.blur_amount)),
            (SLD_EXP_OPACITY, i32::from(exp.opacity)),
            (SLD_EXP_RADIUS, i32::from(exp.corner_radius)),
        ] {
            if let Some(w) = self.control_mut(id) {
                w.value = v;
            }
        }
        let blur_label = if exp.blur_amount == 0 {
            "Blur · Off".to_string()
        } else {
            format!("Blur · {} px", exp.blur_amount)
        };
        self.set(LBL_EXP_BLUR, &blur_label);
        let tint_label = if exp.opacity == 0 {
            "Tint · 0% (Clear)".to_string()
        } else {
            format!("Tint · {}%", exp.opacity)
        };
        self.set(LBL_EXP_OPACITY, &tint_label);
        self.set(LBL_EXP_RADIUS, &format!("Corners · {} px", exp.corner_radius));
        for (id, checked, lbl) in [
            (CHK_EXP_SCROLL, exp.clean_scrollbars, "Clean scrollbars"),
            (CHK_EXP_DIVIDERS, exp.hide_command_dividers, "Hide cmd dividers"),
            (CHK_EXP_COMPACT_TABS, exp.compact_tabs, "Compact tabs"),
        ] {
            if let Some(w) = self.control_mut(id) {
                w.text = check_text(checked, lbl);
            }
        }
        let exp_status = self.explorer_status_text.clone();
        self.set(LBL_EXP_STATUS, &exp_status);
        let glass_op = self.exp_glass_opacity.clamp(55, 100);
        if let Some(w) = self.control_mut(SLD_EXP_GLASS_OPACITY) {
            w.value = i32::from(glass_op);
        }
        self.set(LBL_EXP_GLASS_OPACITY, &format!("Opacity · {glass_op}%"));
        let glass_rows: Vec<String> = exp
            .custom_glass_apps
            .iter()
            .map(|r| format!("{} · {} · {}%", r.exe, r.backdrop, r.opacity_pct))
            .collect();
        if let Some(w) = self.control_mut(LST_EXP_GLASS_APPS) {
            let prev = w.selected;
            w.items = glass_rows;
            if w.items.is_empty() {
                w.selected = -1;
            } else if prev >= w.items.len() as i32 {
                w.selected = w.items.len() as i32 - 1;
            }
        }

        let hud = self.taskbar_hud.clone();
        if let Some(widget) = self.control_mut(CHK_HUD_ENABLED) {
            widget.text = check_text(hud.enabled, "Enable Taskbar Stats");
        }
        for (id, checked, label) in [
            (CHK_HUD_CPU, hud.show_cpu, "CPU monitor"),
            (CHK_HUD_RAM, hud.show_ram, "RAM memory"),
            (CHK_HUD_GPU, hud.show_gpu, "GPU engine"),
            (CHK_HUD_NET, hud.show_net, "Network speed"),
            (CHK_HUD_SSD, hud.show_ssd, "SSD / Disk"),
            (CHK_HUD_COMPACT, hud.compact, "Compact layout"),
            (CHK_HUD_AVOID_WIDGETS, hud.avoid_widgets, "Offset for Widgets"),
            (CHK_HUD_CLOCK, hud.show_clock, "Dot-Matrix Clock"),
            (CHK_HUD_BATTERY, hud.show_battery, "Battery Ring"),
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.text = check_text(checked, label);
            }
        }
        let unit_sel = |list: &[(&str, &str)], val: &str| -> i32 {
            list.iter().position(|&(k, _)| k == val).unwrap_or(0) as i32
        };
        if let Some(widget) = self.control_mut(CMB_HUD_CPU_UNIT) {
            widget.selected = unit_sel(CPU_UNITS, &hud.cpu_unit);
        }
        if let Some(widget) = self.control_mut(CMB_HUD_RAM_UNIT) {
            widget.selected = unit_sel(RAM_UNITS, &hud.ram_unit);
        }
        if let Some(widget) = self.control_mut(CMB_HUD_GPU_UNIT) {
            widget.selected = unit_sel(GPU_UNITS, &hud.gpu_unit);
        }
        if let Some(widget) = self.control_mut(CMB_HUD_NET_UNIT) {
            widget.selected = unit_sel(NET_UNITS, &hud.net_unit);
        }
        if let Some(widget) = self.control_mut(CMB_HUD_SSD_UNIT) {
            widget.selected = unit_sel(SSD_UNITS, &hud.ssd_unit);
        }
        let sel_drive = self
            .hud_drive_choices
            .iter()
            .position(|d| d.eq_ignore_ascii_case(&hud.ssd_drive))
            .unwrap_or(0) as i32;
        if let Some(widget) = self.control_mut(CMB_HUD_SSD_DRIVE) {
            widget.selected = sel_drive;
            widget.enabled = hud.enabled && hud.show_ssd && hud.ssd_unit == "free";
        }
        let hud_status = self.taskbar_hud_status_text.clone();
        self.set(LBL_HUD_STATUS, &hud_status);

        // Radial App Launcher controls
        let rw = self.radial.clone();
        if let Some(widget) = self.control_mut(CHK_RADIAL_ENABLED) {
            widget.text = check_text(rw.enabled, "Enable App Launcher");
        }
        if let Some(widget) = self.control_mut(CHK_RADIAL_FLICK) {
            widget.text = check_text(rw.outer_flick_launch, "Outer flick launch");
        }
        if let Some(widget) = self.control_mut(CHK_RADIAL_FLOATING_BTN) {
            widget.text = check_text(rw.floating_button, "Floating edge tab");
        }
        if let Some(widget) = self.control_mut(CHK_RADIAL_HIDE_OVERLAP) {
            widget.text = check_text(rw.hide_on_overlap, "Hide on overlap");
        }
        if let Some(widget) = self.control_mut(CHK_RADIAL_HIDE_FULLSCREEN) {
            widget.text = check_text(rw.hide_in_fullscreen, "Hide in fullscreen");
        }
        let anim_sel = match rw.anim_speed.as_str() {
            "instant" => 0,
            "smooth" => 2,
            "cinematic" => 3,
            _ => 1,
        };
        if let Some(widget) = self.control_mut(CMB_RADIAL_ANIM) {
            widget.selected = anim_sel;
        }
        let trigger_text = if self.recording_radial_trigger {
            "Press key or mouse...".to_string()
        } else if rw.hotkey.trim().is_empty() {
            "Click to set...".to_string()
        } else {
            parse_trigger_binding(&rw.hotkey)
                .map(|b| b.display_label())
                .unwrap_or_else(|| rw.hotkey.clone())
        };
        if let Some(widget) = self.control_mut(BTN_RADIAL_TRIGGER) {
            widget.text = trigger_text;
        }
        if let Some(widget) = self.control_mut(SLD_RADIAL_RADIUS) {
            widget.value = i32::from(rw.radius_dip);
        }
        self.set(LBL_RADIAL_RADIUS, &format!("Spread · {} px", rw.radius_dip));
        if let Some(widget) = self.control_mut(SLD_RADIAL_DWELL) {
            widget.value = i32::from(rw.dwell_ms);
        }
        self.set(LBL_RADIAL_DWELL, &format!("Dwell · {} ms", rw.dwell_ms));
        if !self.recording_radial_trigger {
            let tip = match rw.launch_mode.as_str() {
                "hover-dwell" => format!("Hold cursor on tile for {} ms to open", rw.dwell_ms),
                "click" => "Move onto tile and click to open".into(),
                _ => "Move cursor onto icon to launch instantly".into(),
            };
            self.set(LBL_RADIAL_TIP, &tip);
        }
        let rw_status = self.radial_status_text.clone();
        self.set(LBL_RADIAL_STATUS, &rw_status);
        if let Some(widget) = self.control_mut(RADIAL_ITEMS_LIST) {
            let prev_sel = widget.selected;
            widget.items = rw
                .items
                .iter()
                .map(|item| {
                    let badge = match item.kind.as_str() {
                        "folder" => "Folder",
                        "url" => "URL",
                        "action" => "Action",
                        _ => "App",
                    };
                    format!("{}  ·  {}", item.label, badge)
                })
                .collect();
            if widget.items.is_empty() {
                widget.selected = -1;
                widget.top = 0;
            } else if prev_sel >= 0 && (prev_sel as usize) < widget.items.len() {
                widget.selected = prev_sel;
            } else {
                widget.selected = 0;
            }
        }

        // Desktop Widgets controls
        let wgt_enabled = self.widgets.enabled;
        let wgt_global_lock = self.widgets.global_locked;
        if let Some(widget) = self.control_mut(CHK_WGT_ENABLED) {
            widget.text = check_text(wgt_enabled, "Enable Desktop Widgets");
        }
        if let Some(widget) = self.control_mut(BTN_WGT_LOCK_ALL) {
            widget.text = if wgt_global_lock {
                "Unlock All".into()
            } else {
                "Lock All".into()
            };
        }
        let wgt_status = self.widgets_status_text.clone();
        self.set(LBL_WGT_STATUS, &wgt_status);
        self.refresh_wgt_catalog();
        let active_items: Vec<String> = self
            .widgets
            .widgets
            .iter()
            .map(|w| {
                let entry = find_catalog(&w.kind);
                let num = entry.map(|e| e.number).unwrap_or(0);
                let name = entry.map(|e| e.name).unwrap_or(w.kind.as_str());
                let state = if w.enabled { "On" } else { "Off" };
                let lock = if w.locked || wgt_global_lock {
                    " · Locked"
                } else {
                    ""
                };
                format!("#{num}  {name} · {state}{lock}")
            })
            .collect();
        if let Some(widget) = self.control_mut(LST_WGT_ACTIVE) {
            let prev_sel = widget.selected;
            let prev_top = widget.top;
            widget.items = active_items;
            if widget.items.is_empty() {
                widget.selected = -1;
                widget.top = 0;
            } else {
                widget.selected = if prev_sel >= 0 && (prev_sel as usize) < widget.items.len() {
                    prev_sel
                } else {
                    0
                };
                let rows = ((widget.rect.h / list_row_height(LST_WGT_ACTIVE)) as i32).max(1);
                let max_top = (widget.items.len() as i32 - rows).max(0);
                widget.top = prev_top.clamp(0, max_top);
            }
        }
        let sel_w = self
            .selected_widget_index()
            .and_then(|i| self.widgets.widgets.get(i))
            .cloned();
        if let Some(w) = sel_w {
            let entry = find_catalog(&w.kind);
            let num = entry.map(|e| e.number).unwrap_or(0);
            let name = entry.map(|e| e.name).unwrap_or(w.kind.as_str());
            let param_label = entry.map(|e| e.param_label).unwrap_or("Widget Option");
            if self.wgt_inspect_catalog {
                if let Some(cat_entry) = self.inspected_catalog_entry() {
                    self.set(
                        LBL_WGT_SELECTED,
                        &format!("#{} {} · Preview", cat_entry.number, cat_entry.name),
                    );
                } else {
                    self.set(LBL_WGT_SELECTED, &format!("#{num} {name} ({}, {})", w.x, w.y));
                }
            } else {
                self.set(LBL_WGT_SELECTED, &format!("#{num} {name} · ({}, {})", w.x, w.y));
            }
            if let Some(widget) = self.control_mut(CHK_WGT_LOCK_ONE) {
                widget.text = check_text(w.locked, "Lock widget");
            }
            if let Some(widget) = self.control_mut(CHK_WGT_AUTO_SNAP) {
                widget.text = check_text(w.auto_snap, "Auto-snap");
            }
            if let Some(widget) = self.control_mut(BTN_WGT_TOGGLE_VIS) {
                widget.text = if w.enabled { "Hide" } else { "Show" }.into();
            }
            if let Some(widget) = self.control_mut(CMB_WGT_TEXT_MODE) {
                widget.selected = WIDGET_TEXT_MODES
                    .iter()
                    .position(|&(k, _)| k == w.text_mode)
                    .unwrap_or(0) as i32;
            }
            if let Some(widget) = self.control_mut(CMB_WGT_SNAP) {
                widget.selected = 0;
            }
            if let Some(widget) = self.control_mut(CMB_WGT_VISIBILITY) {
                widget.selected = WIDGET_VISIBILITY_RULES
                    .iter()
                    .position(|&(k, _)| k == w.visibility)
                    .unwrap_or(0) as i32;
            }
            if let Some(widget) = self.control_mut(SLD_WGT_SCALE) {
                widget.value = i32::from(w.scale_pct);
            }
            self.set(LBL_WGT_SCALE, &format!("Scale · {}%", w.scale_pct));
            if let Some(widget) = self.control_mut(SLD_WGT_OPACITY) {
                widget.value = i32::from(w.opacity_pct);
            }
            self.set(LBL_WGT_OPACITY, &format!("Surface Opacity · {}%", w.opacity_pct));
            self.set(LBL_WGT_PARAM, param_label);
            if self.focused != EDT_WGT_PARAM || self.wgt_loaded_uid != w.uid {
                if let Some(widget) = self.control_mut(EDT_WGT_PARAM) {
                    widget.text = w.param.clone();
                    widget.select_all = false;
                }
                self.wgt_loaded_uid = w.uid.clone();
            }
            if let Some(widget) = self.control_mut(BTN_WGT_PARAM_BROWSE) {
                widget.text = if litewall_core::widgets::is_clock_format_widget(&w.kind) {
                    if litewall_core::widgets::parse_is_12h_param(&w.param) {
                        "Use 24h"
                    } else {
                        "Use 12h"
                    }
                } else {
                    "Browse…"
                }
                .into();
            }
        } else {
            if let Some(entry) = self.inspected_catalog_entry() {
                self.set(
                    LBL_WGT_SELECTED,
                    &format!("#{} {} · Preview", entry.number, entry.name),
                );
            } else {
                self.set(LBL_WGT_SELECTED, "Select a widget");
            }
            if let Some(widget) = self.control_mut(CHK_WGT_LOCK_ONE) {
                widget.text = "[ ] Lock widget".into();
            }
            if let Some(widget) = self.control_mut(CHK_WGT_AUTO_SNAP) {
                widget.text = "[x] Auto-snap".into();
            }
            if let Some(widget) = self.control_mut(BTN_WGT_TOGGLE_VIS) {
                widget.text = "Hide".into();
            }
            if let Some(widget) = self.control_mut(CMB_WGT_TEXT_MODE) {
                widget.selected = 0;
            }
            if let Some(widget) = self.control_mut(CMB_WGT_SNAP) {
                widget.selected = 0;
            }
            if let Some(widget) = self.control_mut(CMB_WGT_VISIBILITY) {
                widget.selected = 0;
            }
            if let Some(widget) = self.control_mut(SLD_WGT_SCALE) {
                widget.value = 100;
            }
            self.set(LBL_WGT_SCALE, "Scale · 100%");
            if let Some(widget) = self.control_mut(SLD_WGT_OPACITY) {
                widget.value = 85;
            }
            self.set(LBL_WGT_OPACITY, "Surface Opacity · 85%");
            self.set(LBL_WGT_PARAM, "Widget Option");
            if let Some(widget) = self.control_mut(BTN_WGT_PARAM_BROWSE) {
                widget.text = "Browse…".into();
            }
            if self.focused != EDT_WGT_PARAM {
                if let Some(widget) = self.control_mut(EDT_WGT_PARAM) {
                    widget.text.clear();
                    widget.select_all = false;
                }
            }
            self.wgt_loaded_uid.clear();
        }
        self.ensure_wgt_previews();
    }

    fn read_controls(&mut self, persist: bool) {
        let selected = |widget: Option<&Widget>| widget.map(|widget| widget.selected).unwrap_or(-1);
        if let Some(widget) = self.control(SPEED_SLIDER) {
            self.settings.rate_milli = widget.value;
        }
        if let Some(widget) = self.control(AUDIO_VOLUME) {
            self.settings.audio.volume = widget.value.clamp(0, 100);
        }
        for index in 0..5 {
            if let Some(widget) = self.control(VISUAL_BRIGHTNESS + index) {
                self.settings.visual.values[index as usize] = widget.value;
            }
        }
        let full = selected(self.control(FULLSCREEN_COMBO));
        self.settings.behavior.fullscreen = if full == 1 {
            "keep".into()
        } else if full == 2 {
            "release".into()
        } else {
            "pause".into()
        };
        self.settings.behavior.focus = if selected(self.control(FOCUS_COMBO)) == 1 {
            "pause".into()
        } else {
            "keep".into()
        };
        self.settings.behavior.covered = if selected(self.control(COVERED_COMBO)) == 1 {
            "keep".into()
        } else {
            "pause".into()
        };
        let power = selected(self.control(POWER_COMBO));
        self.settings.behavior.power = if power == 0 {
            "normal".into()
        } else if power == 1 {
            "reduce".into()
        } else {
            "pause".into()
        };
        self.sync_preset();
        if persist {
            self.save();
        }
    }

    fn sync_preset(&mut self) {
        let mut selected = 4;
        let cur = &self.settings.behavior;
        for (index, name) in ["balanced", "efficiency", "quality", "always"]
            .iter()
            .enumerate()
        {
            if let Ok(preset) = performance_preset(name) {
                let p = &preset.behavior;
                if p.fullscreen == cur.fullscreen
                    && p.focus == cur.focus
                    && p.covered == cur.covered
                    && p.power == cur.power
                    && p.adaptive_mode == cur.adaptive_mode
                {
                    selected = index as i32;
                }
            }
        }
        if let Some(widget) = self.control_mut(PRESET_COMBO) {
            widget.selected = selected;
        }
    }

    fn switch_output(&mut self, monitor: &str) {
        self.save();
        self.selected_output = monitor.to_string();
        let canonical = self.canonical_output_key(monitor);
        let raw_key = if monitor.is_empty() { "*" } else { monitor };
        if let Some(draft) = self
            .drafts
            .get(&canonical)
            .or_else(|| self.drafts.get(raw_key))
            .cloned()
        {
            self.path = draft.path;
            self.fit = draft.fit;
            self.rotation = draft.rotation;
            self.settings = draft.settings;
            self.set_controls();
            if let Some(index) = self.library.find(&self.path) {
                self.select_library(index, false);
            } else {
                self.preview = Json::Null;
                self.preview_bitmap = None;
                self.thumbnail = None;
                if !self.path.is_empty() {
                    self.selection_error = "Add this source to the library before applying.".into();
                }
            }
        }
        self.save();
        self.job("status", false);
    }

    fn live_settings(&mut self) {
        if !self.live_pending {
            unsafe {
                let _ = SetTimer(Some(self.window), 2, 40, None);
            }
        }
        self.live_pending = true;
        self.repaint();
    }

    fn map_outputs(&mut self, outputs: Vec<OutputMapping>) {
        self.outputs = outputs;
        self.reconcile_drafts();
        let mut items = Vec::new();
        let primary = resolve_target(PRIMARY_TARGET, "", &self.outputs, true);
        let mut primary_label = "Primary display".to_string();
        if let Some(primary) = primary {
            primary_label += &format!(
                "   ·   {} × {}",
                primary.bounds.right - primary.bounds.left,
                primary.bounds.bottom - primary.bounds.top
            );
        } else {
            primary_label += " · waiting";
        }
        items.push(primary_label);
        items.push("All supported displays".into());
        let mut selected = if self.selected_output == PRIMARY_TARGET {
            0
        } else {
            1
        };
        let mut resolved =
            self.selected_output.is_empty() || self.selected_output == PRIMARY_TARGET;
        let identity = self
            .drafts
            .get(&self.selected_output)
            .map(|draft| draft.identity.clone())
            .unwrap_or_default();
        let outputs_snapshot = self.outputs.clone();
        let chosen = if self.selected_output.is_empty() {
            None
        } else {
            resolve_target(&self.selected_output, &identity, &outputs_snapshot, true)
        };
        if let Some(chosen) = chosen {
            if self.selected_output != PRIMARY_TARGET
                && !identity.is_empty()
                && chosen.stable_identity == identity
                && chosen.monitor != self.selected_output
            {
                if let Some(mut draft) = self.drafts.remove(&self.selected_output) {
                    draft.monitor = chosen.monitor.clone();
                    self.drafts.insert(draft.monitor.clone(), draft);
                }
                self.selected_output = chosen.monitor.clone();
                self.save();
            }
        }
        for (index, mapping) in self.outputs.iter().enumerate() {
            let mw = mapping.bounds.right - mapping.bounds.left;
            let mh = mapping.bounds.bottom - mapping.bounds.top;
            let orient = if mh > mw { "Portrait" } else { "Landscape" };
            items.push(format!(
                "Display {}{} · {}×{} {}",
                index + 1,
                if mapping.primary { " (Primary)" } else { "" },
                mw,
                mh,
                orient
            ));
            if self.selected_output != PRIMARY_TARGET
                && chosen
                    .map(|chosen| chosen.monitor == mapping.monitor)
                    .unwrap_or(false)
            {
                selected = index as i32 + 2;
                resolved = true;
            }
        }
        if !resolved {
            items.push("Selected display unresolved · waiting".into());
            selected = self.outputs.len() as i32 + 2;
        }
        if let Some(widget) = self.control_mut(OUTPUT_COMBO) {
            widget.items = items;
            widget.selected = selected;
        }
    }

    fn view(&self) -> View {
        let has_meta = self.preview.is_object()
            && number(&self.preview, "width") > 0.0
            && number(&self.preview, "height") > 0.0;
        let mut view = View {
            page: self.page,
            inspector_tab: if self.page == PAGE_DESKTOP {
                self.desktop_tab
            } else {
                self.inspector_tab
            },
            prefs_tab: self.prefs_tab,
            library_count: self.library_view.len() as i32,
            library_total: self.library.entries.len() as i32,
            running: self.running,
            playing: self.playback_active,
            paused: self.paused_now,
            busy: self.busy,
            playlist_count: self.playlists.len() as i32,
            playlist_items: self
                .control(PLAYLIST_ITEMS)
                .map(|widget| widget.items.len() as i32)
                .unwrap_or(0),
            playlist_open: self.selected_playlist().is_some(),
            error: self.selection_error.clone(),
            fit: self.fit.clone(),
            filename: if self.path.is_empty() {
                "No wallpaper selected".into()
            } else if self.preview.str_field("kind") == Some("web")
                || litewall_core::web_wallpaper::is_web_source_path(&self.path)
            {
                let name = text(&self.preview, "name", "");
                if !name.is_empty() {
                    name
                } else {
                    self.path.clone()
                }
            } else {
                paths::file_name(&self.path)
            },
            brand: self.brand.clone(),
            preview: self.thumbnail.clone(),
            has_meta,
            ..Default::default()
        };
        if let Some(playlist) = self.selected_playlist() {
            view.playlist_title = playlist.name.clone();
            view.playlist_seconds = playlist.seconds;
        }
        if has_meta {
            view.resolution = format!(
                "{} × {}",
                number(&self.preview, "width") as i64,
                number(&self.preview, "height") as i64
            );
            view.rate = format!("{:.2} FPS", number(&self.preview, "fps"));
            let seconds = number(&self.preview, "seconds") as i64;
            view.duration = format!("{}:{:02}", seconds / 60, seconds % 60);
            let bytes = number(&self.preview, "bytes");
            view.size = if bytes < 1_048_576.0 {
                format!("{:.1} KB", bytes / 1024.0)
            } else {
                format!("{:.1} MB", bytes / 1_048_576.0)
            };
            view.codec = text(&self.preview, "codec", "—");
            view.compatibility = text(&self.preview, "compatibility", "Checked on Apply");
        } else {
            view.resolution = "—".into();
            view.rate = "—".into();
            view.duration = "—".into();
            view.size = "—".into();
            view.codec = "—".into();
            view.compatibility = if self.path.is_empty() {
                "—".into()
            } else if self.busy && self.selection_error.is_empty() {
                "Loading…".into()
            } else {
                "Unavailable".into()
            };
        }
        view.telemetry = self.telemetry_text();
        if let Some(info) = &self.available_update {
            view.update_version = litewall_core::updates::short_version(&info.version);
            view.update_glow = self.current_update_glow();
        }
        let rules_str = if self.settings.behavior.pause_apps.is_empty() {
            "None".into()
        } else {
            format_pause_apps_csv(&self.settings.behavior.pause_apps)
        };
        let day_str = if self.settings.behavior.day_path.is_empty() {
            "Unassigned".into()
        } else {
            paths::file_name(&self.settings.behavior.day_path)
        };
        let night_str = if self.settings.behavior.night_path.is_empty() {
            "Unassigned".into()
        } else {
            paths::file_name(&self.settings.behavior.night_path)
        };
        let hk_summary = if !self.settings.behavior.hotkeys {
            "Hotkeys: Disabled".into()
        } else {
            let (p, m, n, prev) = self.effective_hotkey_tuple();
            let reg_info = if self.running {
                let count = self.last_status.num_field("hotkeys_registered").unwrap_or(0.0) as u32;
                format!(" ({count}/4 active)")
            } else {
                String::new()
            };
            format!("Hotkeys: {p}, {m}, {n}, {prev}{reg_info}")
        };
        let slot = text(&self.last_status, "auto_switch_active_slot", "");
        view.automation_summary = format!(
            "{hk_summary}\nPause apps: {rules_str}\nDay: {day_str}   ·   Night: {night_str}{}",
            if slot.is_empty() {
                String::new()
            } else {
                format!("   ·   Active: {slot}")
            }
        );
        view.taskbar_style = self.taskbar.style.clone();
        view.widget_preview = self.wgt_preview_still.clone();
        view.widget_preview_summary = self.wgt_preview_summary.clone();
        view.widget_enabled = self.widgets.enabled;
        if let Some(w) = self
            .selected_widget_index()
            .and_then(|idx| self.widgets.widgets.get(idx))
        {
            view.widget_scale_pct = w.scale_pct;
            view.widget_active_surface = WGT_UI_SURFACES
                .iter()
                .find(|&&(k, _)| k == w.surface)
                .map(|&(_, l)| l)
                .unwrap_or("Clear")
                .to_string();
            view.widget_preview_name = find_catalog(&w.kind)
                .map(|e| e.name)
                .unwrap_or(w.kind.as_str())
                .to_string();
        } else if let Some(entry) = self
            .control(LST_WGT_CATALOG)
            .map(|c| c.selected)
            .and_then(|sel| self.wgt_catalog_view.get(sel as usize))
            .and_then(|&ei| WIDGET_CATALOG.get(ei))
        {
            view.widget_scale_pct = 100;
            view.widget_active_surface = entry.default_surface.to_string();
            view.widget_preview_name = entry.name.to_string();
        }
        let kind = text(&self.preview, "kind", "");
        let is_video = if kind.is_empty() {
            media_jobs::media_kind_for_path(Path::new(&self.path)) == "video"
        } else {
            kind == "video"
        };
        view.auto_optimize_wallpapers = self.auto_optimize_wallpapers;
        view.adaptive_mode = self.settings.behavior.adaptive_mode.clone();
        view.is_high_load_source = has_meta
            && is_video
            && (number(&self.preview, "width") > 1920.0
                || number(&self.preview, "height") > 1080.0
                || number(&self.preview, "fps") > 35.0);
        view.snow_enabled = self.snow_enabled;
        view.snow_time = self.snow_epoch.elapsed().as_secs_f32();
        view.cursor_x = self.cursor_pos.0;
        view.cursor_y = self.cursor_pos.1;
        view.cursor_active = self.cursor_inside;
        view.tb_enabled = self.taskbar.enabled;
        view.tb_opacity = self.taskbar.opacity;
        view.tb_radius = self.taskbar.corner_radius.min(255) as u8;
        view.tb_floating = self.taskbar.floating;
        view.tb_compact = self.taskbar.compact_height;
        view.tb_rim = self.taskbar.rim_intensity;
        view.tb_hide_border = self.taskbar.hide_border;
        view.tb_adaptive_frost = self.taskbar.adaptive_frost;
        view.tb_solid_maximized = self.taskbar.maximized_style != "same";
        view.tb_combine_mode = self.taskbar.combine_mode.clone();
        view.tb_dock_animation = self.taskbar.dock_animation;
        view.tb_dock_max_scale_pct = self.taskbar.dock_max_scale_pct;
        view.tb_height_px = self.taskbar.height_px;
        view.tb_icon_scale_pct = self.taskbar.icon_scale_pct;
        view.tb_hide_tray_show_desktop = self.taskbar.hide_tray_show_desktop;
        view.tb_hide_tray_bell = self.taskbar.hide_tray_bell;
        view.tb_hide_tray_clock = self.taskbar.hide_tray_clock;
        view.tb_hide_tray_input = self.taskbar.hide_tray_input;
        view.tb_hide_tray_chevron = self.taskbar.hide_tray_chevron;
        view.tb_tray_icon_spacing = self.taskbar.tray_icon_spacing;
        view.tb_overflow_grid_cols = self.taskbar.overflow_grid_cols;
        view.sm_enabled = self.start_menu.enabled;
        view.sm_style = self.start_menu.style.clone();
        view.sm_opacity = self.start_menu.opacity;
        view.sm_radius = self.start_menu.corner_radius.min(255) as u8;
        view.sm_float_gap = self.start_menu.float_gap.min(255) as u8;
        view.sm_size = self.start_menu.size.clone();
        view.sm_hide_rec = self.start_menu.hide_recommended;
        view.sm_hide_all_apps = self.start_menu.hide_all_apps;
        view.sm_hide_search = self.start_menu.hide_search;
        view.sm_hide_footer = self.start_menu.hide_footer;
        view.pnl_enabled = self.shell_panels.enabled;
        view.pnl_style = self.shell_panels.style.clone();
        view.pnl_cc_style = self.shell_panels.control_center_style.clone();
        view.pnl_opacity = self.shell_panels.opacity;
        view.pnl_blur = self.shell_panels.blur_amount;
        view.pnl_radius = self.shell_panels.corner_radius.min(255) as u8;
        view.pnl_tile_shape = self.shell_panels.tile_shape.clone();
        view.pnl_hide_focus = self.shell_panels.hide_focus_section;
        view.exp_enabled = self.explorer.enabled;
        view.exp_blur = self.explorer.blur_amount;
        view.exp_opacity = self.explorer.opacity;
        view.exp_radius = self.explorer.corner_radius.min(255) as u8;
        view.exp_drive_shape = self.explorer.drive_shape.clone();
        view.exp_icon_style = self.explorer.icon_style.clone();
        view.exp_compact_tabs = self.explorer.compact_tabs;
        view.sm_username = std::env::var("USERNAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "User".into());
        view.shell_preview_icons = self.shell_preview_icons.clone();
        view.top_bar_enabled = self.top_bar.enabled;
        view.top_bar_mode = self.top_bar.mode.clone();
        view.top_bar_surface = self.top_bar.surface.clone();
        view.top_bar_mascot = self.top_bar.mascot.clone();
        view.top_bar_opacity = self.top_bar.opacity;
        view.top_bar_scale = self.top_bar.scale_pct.min(255) as u8;
        view.top_bar_glow_rgb = litewall_core::top_bar::TOP_BAR_GLOW_THEMES
            .iter()
            .find(|&&(id, _, _)| id == self.top_bar.glow_theme)
            .map(|&(_, _, rgb)| rgb)
            .unwrap_or(0xFFFFFF);
        view.top_bar_position = self.top_bar.position.clone();
        view.top_bar_custom_x_pct = self.top_bar.custom_x_pct;
        view.top_bar_custom_y_pct = self.top_bar.custom_y_pct;
        view.top_bar_preview_expanded = self.top_bar_preview_expanded;
        view.top_bar_show_media = self.top_bar.show_media;
        view.top_bar_show_brightness = self.top_bar.show_brightness;
        view.top_bar_show_volume = self.top_bar.show_volume;
        view.top_bar_show_shelf = self.top_bar.show_shelf;
        view.top_bar_show_focus = self.top_bar.show_focus;
        view.top_bar_show_notifs = self.top_bar.show_notifications;
        view.top_bar_show_quick = self.top_bar.show_quick_actions;
        view.top_bar_show_battery = self.top_bar.show_battery;
        view.cursor_enabled = self.cursor.enabled;
        if self.cursor.pack == "native" {
            view.cursor_pack_idx = 0;
            view.cursor_pack_label = "Windows Native".into();
        } else if self.cursor.pack == "custom" {
            view.cursor_pack_idx = 0;
            view.cursor_pack_label = if self.cursor.custom_dir.is_empty() {
                "Custom Folder".into()
            } else {
                format!("Custom · {}", paths::file_name(&self.cursor.custom_dir))
            };
        } else if let Some((idx, &(_, label, _))) = CURSOR_PACKS
            .iter()
            .enumerate()
            .find(|(_, &(pk, _, _))| pk == self.cursor.pack)
        {
            view.cursor_pack_idx = idx as i32;
            view.cursor_pack_label = label.to_string();
        }
        view.cursor_size_px = self.cursor.size_px;
        view.cursor_ripple = self.cursor.click_ripple;
        view.cursor_trail = self.cursor.cursor_trail;
        view.ls_standby = self.lock_screen.live_standby_enabled;
        view.ls_clock = self.lock_screen.show_clock;
        view.ls_date = self.lock_screen.show_date;
        view.ls_weather = self.lock_screen.show_weather;
        view.ls_media = self.lock_screen.show_media;
        view.ls_battery = self.lock_screen.show_battery;
        view.ls_clock_style = self.lock_screen.clock_style.clone();
        view.ls_24h = self.lock_screen.clock_24h;
        view.ls_surface = self.lock_screen.widget_surface.clone();
        if self.lock_screen.sync_source == "custom" && !self.lock_screen.custom_path.is_empty() {
            view.ls_preview = self.ls_custom_preview.clone();
            view.ls_source_label = format!("Custom · {}", paths::file_name(&self.lock_screen.custom_path));
        } else {
            view.ls_preview = None;
            view.ls_source_label = if self.path.is_empty() {
                "Desktop Wallpaper".into()
            } else {
                format!("Desktop · {}", paths::file_name(&self.path))
            };
        }
        view.hud_enabled = self.taskbar_hud.enabled;
        view.hud_style = self.taskbar_hud.style_preset.clone();
        view.hud_theme = self.taskbar_hud.accent_theme.clone();
        view.hud_cpu = self.taskbar_hud.show_cpu;
        view.hud_ram = self.taskbar_hud.show_ram;
        view.hud_gpu = self.taskbar_hud.show_gpu;
        view.hud_net = self.taskbar_hud.show_net;
        view.hud_ssd = self.taskbar_hud.show_ssd;
        view.hud_clock = self.taskbar_hud.show_clock;
        view.hud_battery = self.taskbar_hud.show_battery;
        view.radial_enabled = self.radial.enabled;
        view.radial_radius = self.radial.radius_dip;
        view.radial_selected_idx = self
            .control(RADIAL_ITEMS_LIST)
            .map(|c| c.selected)
            .unwrap_or(-1);
        view.radial_preview_items = self
            .radial
            .items
            .iter()
            .map(|it| {
                let key = format!("{}|{}", it.kind, it.target);
                let icon = self.radial_icon_cache.get(&key).cloned().flatten();
                (it.label.clone(), it.kind.clone(), icon)
            })
            .collect();
        view
    }

    fn telemetry_text(&self) -> String {
        let priv_ws_mb = self
            .last_status
            .get("process_memory")
            .and_then(|m| m.num_field("private_working_set_bytes"))
            .unwrap_or(0.0)
            / 1_048_576.0;
        let app_rule_paused = self.last_status.bool_field("paused_by_app_rule") == Some(true);
        let fg_app = text(&self.last_status, "foreground_app", "");
        let slot = text(&self.last_status, "auto_switch_active_slot", "");
        if self.running {
            let mut badge = if app_rule_paused && !fg_app.is_empty() {
                format!("App Rule ({fg_app})")
            } else if self.paused_now {
                "Paused".into()
            } else if self.playback_active {
                "Live".into()
            } else {
                "Suspended".into()
            };
            if self.settings.behavior.hotkeys {
                badge.push_str("  ·  HK");
            }
            if !slot.is_empty() {
                badge.push_str(&format!("  ·  {slot}"));
            }
            format!("{badge}  ·  RAM {priv_ws_mb:.1} MB")
        } else if self.settings.behavior.hotkeys {
            "Engine Idle  ·  Hotkeys Ready".into()
        } else {
            "Engine Idle  ·  RAM 0.0 MB".into()
        }
    }

    fn paint_widget(&mut self, widget: &Widget) {
        let mut component = Component {
            id: widget.id,
            enabled: widget.enabled,
            focus: self.focused == widget.id,
            hover: self.hovered == widget.id,
            pressed: self.pressed == widget.id,
            label: widget.text.clone(),
            value: widget.value,
            low: widget.low,
            high: widget.high,
            ..Default::default()
        };
        let rect = widget.rect;
        let social_end = SOCIAL_BUTTON_BASE + SocialLinks::all.len() as i32;
        if (SOCIAL_BUTTON_BASE..social_end).contains(&widget.id) {
            if let Some(link) = SocialLinks::all.get((widget.id - SOCIAL_BUTTON_BASE) as usize) {
                render::social_row(&mut self.canvas, rect, &component, link);
                return;
            }
        }
        let source_end = WALLPAPER_SOURCE_BASE + WallpaperSources::all.len() as i32;
        if (WALLPAPER_SOURCE_BASE..source_end).contains(&widget.id) {
            if let Some(source) =
                WallpaperSources::all.get((widget.id - WALLPAPER_SOURCE_BASE) as usize)
            {
                render::source_row(&mut self.canvas, rect, &component, source);
                return;
            }
        }
        if widget.id == UPDATE_BUTTON {
            let glow = self.current_update_glow();
            render::update_pill(&mut self.canvas, rect, &component, glow);
            return;
        }
        if widget.id == SUPPORT_BUTTON {
            render::support_pill(&mut self.canvas, rect, &component);
            return;
        }
        if widget.id == WHEEL_BUTTON {
            render::wheel_pill(&mut self.canvas, rect, &component);
            return;
        }
        if widget.id == SNOW_BUTTON {
            render::snow_pill(&mut self.canvas, rect, &component, self.snow_enabled);
            return;
        }
        if widget.id == BTN_GUIDE {
            render::guide_pill(&mut self.canvas, rect, &component, self.guide_modal_open);
            return;
        }
        if widget.id == YT_HELP_BUTTON {
            render::youtube_help_pill(&mut self.canvas, rect, &component);
            return;
        }
        if widget.id == BTN_FOOTER_AUTO_OPT {
            let cinema_override = self.settings.behavior.adaptive_mode == "quality";
            render::auto_opt_footer_pill(
                &mut self.canvas,
                rect,
                &component,
                self.auto_optimize_wallpapers,
                cinema_override,
            );
            return;
        }
        match widget.kind {
            Kind::Slider => render::slider(&mut self.canvas, rect, &component),
            Kind::Combo => {
                component.label =
                    if widget.selected >= 0 && (widget.selected as usize) < widget.items.len() {
                        widget.items[widget.selected as usize].clone()
                    } else if widget.id == PLAYLIST_COMBO && widget.items.is_empty() {
                        "No playlists".into()
                    } else {
                        "Select…".into()
                    };
                component.pressed = self.popup == widget.id;
                render::dropdown(&mut self.canvas, rect, &component);
            }
            Kind::Edit => {
                self.canvas.fill_rgba(
                    rect,
                    render::WHITE,
                    if !component.enabled {
                        0.020
                    } else if component.hover || component.focus {
                        0.068
                    } else {
                        0.045
                    },
                    8.0,
                );
                if component.focus {
                    self.canvas.line_rgba(
                        rect.x + 8.0,
                        rect.bottom() - 1.0,
                        rect.right() - 8.0,
                        rect.bottom() - 1.0,
                        render::WHITE,
                        0.72,
                        1.5,
                    );
                }
                if component.focus && widget.select_all {
                    self.canvas.fill(
                        Rect::new(rect.x + 8.0, rect.y + 6.0, rect.w - 16.0, rect.h - 12.0),
                        render::SURFACE_ACTIVE,
                        5.0,
                    );
                }
                let label = if widget.text.is_empty() {
                    widget.hint.clone()
                } else {
                    widget.text.clone()
                };
                self.canvas.label(
                    &label,
                    Rect::new(rect.x + 12.0, rect.y, rect.w - 24.0, rect.h),
                    11.5,
                    if !widget.enabled {
                        render::FAINT
                    } else if widget.text.is_empty() {
                        render::MUTED
                    } else {
                        render::TEXT
                    },
                    false,
                    false,
                );
                if component.focus && !widget.select_all {
                    let caret = rect.x + 12.0 + (rect.w - 28.0).min(widget.text.len() as f32 * 6.4);
                    self.canvas.line(
                        caret,
                        rect.y + 7.0,
                        caret,
                        rect.y + rect.h - 7.0,
                        render::WHITE,
                        1.2,
                    );
                }
            }
            Kind::Label => {
                let size = if widget.id == STATUS_DETAIL {
                    10.5
                } else {
                    11.5
                };
                self.canvas.label(
                    &widget.text,
                    rect,
                    size,
                    if widget.id == STATUS_TITLE {
                        render::TEXT
                    } else {
                        render::TEXT2
                    },
                    widget.id == STATUS_TITLE,
                    false,
                );
            }
            Kind::List => {
                self.canvas.clip(rect);
                let row = list_row_height(widget.id);
                let list_focused = component.focus;
                if widget.id == LST_WGT_ACTIVE && widget.items.is_empty() {
                    self.canvas.label(
                        "No active widgets · Pick one above and click + Add Widget",
                        rect,
                        10.5,
                        render::MUTED,
                        false,
                        true,
                    );
                }
                for index in widget.top.max(0)..widget.items.len() as i32 {
                    let y = rect.y + (index - widget.top) as f32 * row;
                    if y >= rect.bottom() {
                        break;
                    }
                    let item = Rect::new(rect.x, y, rect.w - 4.0, row - 4.0);
                    component.selected = index == widget.selected;
                    component.focus = list_focused && component.selected;
                    component.hover = index == self.hovered_item;
                    component.label = widget.items[index as usize].clone();
                    if widget.id == LIBRARY_LIST {
                        if let Some(library_index) = self.library_view.get(index as usize) {
                            let entry = &self.library.entries[*library_index];
                            let poster = text(entry, "poster", "");
                            let kind = text(entry, "kind", "video");
                            component.image = self
                                .library_bitmaps
                                .get(&poster)
                                .cloned()
                                .or_else(|| {
                                    (poster == self.preview_path)
                                        .then(|| self.preview_bitmap.clone())
                                        .flatten()
                                });
                            let width = number(entry, "width") as i32;
                            let height = number(entry, "height") as i32;
                            let detail = if width > 0 && height > 0 {
                                if kind == "image" {
                                    format!("{width} × {height} · Image")
                                } else if kind == "gif" {
                                    format!("{width} × {height} · GIF ({:.0} FPS)", number(entry, "fps"))
                                } else {
                                    format!("{width} × {height} · {} FPS", number(entry, "fps"))
                                }
                            } else if entry.get("error").is_some() {
                                "Unavailable".into()
                            } else {
                                "Metadata pending".into()
                            };
                            let status = if entry.get("error").is_some() {
                                "Needs attention"
                            } else if text(entry, "path", "") == self.current_asset {
                                if self.playback_active {
                                    "Playing"
                                } else {
                                    "Current"
                                }
                            } else if kind == "image" {
                                "Image"
                            } else if kind == "gif" {
                                "GIF"
                            } else {
                                "Video"
                            };
                            render::library_item(
                                &mut self.canvas,
                                item,
                                &component,
                                &detail,
                                status,
                            );
                        }
                    } else if widget.id == LST_WGT_CATALOG || widget.id == LST_WGT_ACTIVE {
                        if component.selected {
                            self.canvas.fill_rgba(item, render::WHITE, 0.088, 10.0);
                            self.canvas.fill(
                                Rect::new(item.x + 2.0, item.y + 9.0, 2.5, item.h - 18.0),
                                render::WHITE,
                                1.2,
                            );
                        } else if component.hover {
                            self.canvas.fill_rgba(item, render::WHITE, 0.042, 10.0);
                        }
                        let is_cat = widget.id == LST_WGT_CATALOG;
                        let thumb_w = if is_cat { 74.0 } else { 60.0 };
                        let thumb_box = Rect::new(item.x + 10.0, item.y + 5.0, thumb_w, item.h - 10.0);
                        self.canvas.fill_rgba(thumb_box, render::PURE_BLACK, 0.45, 7.0);
                        let (title, subtitle, badge, slug_opt): (String, String, &'static str, Option<&'static str>) = if is_cat {
                            if let Some(entry) = self
                                .wgt_catalog_view
                                .get(index as usize)
                                .and_then(|&ei| WIDGET_CATALOG.get(ei))
                            {
                                let active = self
                                    .widgets
                                    .widgets
                                    .iter()
                                    .any(|w| w.kind == entry.slug && w.enabled);
                                (
                                    format!("#{}  {}", entry.number, entry.name),
                                    entry.summary.to_string(),
                                    if active { "ACTIVE" } else { "" },
                                    Some(entry.slug),
                                )
                            } else {
                                (component.label.clone(), String::new(), "", None)
                            }
                        } else if let Some(w) = self.widgets.widgets.get(index as usize) {
                            let entry = find_catalog(&w.kind);
                            let name = entry.map(|e| e.name).unwrap_or(w.kind.as_str());
                            let num = entry.map(|e| e.number).unwrap_or(0);
                            let vis = if w.enabled { "Live" } else { "Hidden" };
                            let lock = if w.locked || self.widgets.global_locked {
                                " · Locked"
                            } else {
                                ""
                            };
                            (
                                format!("#{num}  {name}"),
                                format!("{vis}{lock} · ({}, {}) · {}%", w.x, w.y, w.opacity_pct),
                                if w.enabled { "ON" } else { "OFF" },
                                entry.map(|e| e.slug),
                            )
                        } else {
                            (component.label.clone(), String::new(), "", None)
                        };
                        if let Some(still) = slug_opt.and_then(|s| self.wgt_thumbs.get(s)) {
                            self.canvas.image_fit(
                                still,
                                Rect::new(
                                    thumb_box.x + 4.0,
                                    thumb_box.y + 3.0,
                                    thumb_box.w - 8.0,
                                    thumb_box.h - 6.0,
                                ),
                                "fit",
                            );
                        }
                        let tx = thumb_box.right() + 10.0;
                        let badge_w = if badge.is_empty() { 0.0 } else { 44.0 };
                        let tw = (item.right() - tx - badge_w - 8.0).max(40.0);
                        let title_y = item.y + if is_cat { 6.0 } else { 4.0 };
                        let sub_y = title_y + 18.0;
                        self.canvas.label(
                            &title,
                            Rect::new(tx, title_y, tw, 17.0),
                            11.5,
                            if component.selected {
                                render::WHITE
                            } else {
                                render::TEXT
                            },
                            component.selected,
                            false,
                        );
                        self.canvas.label(
                            &subtitle,
                            Rect::new(tx, sub_y, (item.right() - tx - 10.0).max(40.0), 15.0),
                            9.5,
                            if component.selected {
                                render::TEXT2
                            } else {
                                render::MUTED
                            },
                            false,
                            false,
                        );
                        if !badge.is_empty() {
                            self.canvas.label(
                                badge,
                                Rect::new(item.right() - badge_w - 8.0, title_y, badge_w, 16.0),
                                9.0,
                                if badge == "ACTIVE" || badge == "ON" {
                                    render::WHITE
                                } else {
                                    render::MUTED
                                },
                                true,
                                true,
                            );
                        }
                    } else {
                        if component.selected {
                            self.canvas.fill_rgba(item, render::WHITE, 0.088, 8.0);
                            self.canvas.fill(
                                Rect::new(item.x + 2.0, item.y + 7.0, 2.5, item.h - 14.0),
                                render::WHITE,
                                1.2,
                            );
                        } else if component.hover {
                            self.canvas.fill_rgba(item, render::WHITE, 0.042, 8.0);
                        }
                        let (badge, title_text) =
                            if (widget.id == LST_WGT_CATALOG || widget.id == LST_WGT_ACTIVE)
                                && component.label.starts_with('#')
                            {
                                component
                                    .label
                                    .split_once("  ")
                                    .map(|(b, r)| (b.to_string(), r))
                                    .unwrap_or_else(|| (String::new(), component.label.as_str()))
                            } else {
                                ((index + 1).to_string(), component.label.as_str())
                            };
                        let badge_w = if badge.starts_with('#') { 30.0 } else { 24.0 };
                        self.canvas.label(
                            &badge,
                            Rect::new(item.x + 10.0, item.y, badge_w, item.h),
                            9.5,
                            render::MUTED,
                            false,
                            false,
                        );
                        self.canvas.label(
                            title_text,
                            Rect::new(
                                item.x + 12.0 + badge_w,
                                item.y,
                                item.w - (22.0 + badge_w),
                                item.h,
                            ),
                            11.5,
                            if component.selected {
                                render::WHITE
                            } else {
                                render::TEXT2
                            },
                            component.selected,
                            false,
                        );
                    }
                }
                let rows = if row > 0.0 {
                    ((rect.h / row) as i32).max(1)
                } else {
                    1
                };
                let total = widget.items.len() as i32;
                if total > rows {
                    let track_h = (rect.h - 8.0).max(12.0);
                    let thumb_h = ((rows as f32 / total as f32) * track_h).clamp(18.0, track_h.max(18.0));
                    let max_top = (total - rows).max(1) as f32;
                    let frac = (widget.top as f32 / max_top).clamp(0.0, 1.0);
                    let thumb_y = rect.y + 4.0 + frac * (track_h - thumb_h);
                    self.canvas.fill_rgba(
                        Rect::new(rect.right() - 4.0, thumb_y, 3.0, thumb_h),
                        render::MUTED,
                        0.55,
                        1.5,
                    );
                }
                self.canvas.unclip();
            }
            Kind::Button => {
                component.toggle = widget.text.starts_with("[x]") || widget.text.starts_with("[ ]");
                component.selected = widget.text.starts_with("[x]");
                if component.toggle {
                    component.label = widget.text[4..].to_string();
                }
                component.selected |= ((180..=184).contains(&widget.id)
                    && widget.id - 180 == self.page)
                    || ((196..=198).contains(&widget.id) && widget.id - 196 == self.library_filter)
                    || (widget.id == INSPECTOR_PLAYBACK && self.inspector_tab == 0)
                    || (widget.id == INSPECTOR_ADJUST && self.inspector_tab == 1)
                    || (widget.id == FIT_FILL && self.fit == "fill")
                    || (widget.id == FIT_FIT && self.fit == "fit")
                    || (widget.id == FIT_STRETCH && self.fit == "stretch")
                    || (widget.id == FIT_CENTER && self.fit == "center")
                    || (widget.id == ROT_0 && self.rotation == 0)
                    || (widget.id == ROT_90 && self.rotation == 90)
                    || (widget.id == ROT_180 && self.rotation == 180)
                    || (widget.id == ROT_270 && self.rotation == 270)
                    || (widget.id == FPS_CAP_NATIVE && self.settings.fps_cap == 0)
                    || (widget.id == FPS_CAP_30 && self.settings.fps_cap == 30)
                    || (widget.id == FPS_CAP_60 && self.settings.fps_cap == 60)
                    || (widget.id == FPS_CAP_120 && self.settings.fps_cap == 120)
                    || (widget.id == TRANSITION_OFF && self.settings.behavior.transition_ms == 0)
                    || (widget.id == TRANSITION_300 && self.settings.behavior.transition_ms == 300)
                    || (widget.id == TRANSITION_500
                        && self.settings.behavior.transition_ms != 0
                        && self.settings.behavior.transition_ms != 300
                        && self.settings.behavior.transition_ms != 1000)
                    || (widget.id == TRANSITION_1000
                        && self.settings.behavior.transition_ms == 1000)
                    || (widget.id == BTN_RADIAL_TRIGGER && self.recording_radial_trigger)
                    || (widget.id == BTN_RADIAL_MODE_BASE && self.radial.launch_mode == "hover-instant")
                    || (widget.id == BTN_RADIAL_MODE_BASE + 1
                        && self.radial.launch_mode == "hover-dwell")
                    || (widget.id == BTN_RADIAL_MODE_BASE + 2 && self.radial.launch_mode == "click")
                    || (widget.id == BTN_DESKTOP_TAB_TB
                        && (self.desktop_tab == DESKTOP_TAB_TASKBAR
                            || self.desktop_tab == DESKTOP_TAB_TASKBAR_TWEAKS))
                    || (widget.id == BTN_TB_SUBTAB_STYLE
                        && self.desktop_tab == DESKTOP_TAB_TASKBAR)
                    || (widget.id == BTN_TB_SUBTAB_TWEAKS
                        && self.desktop_tab == DESKTOP_TAB_TASKBAR_TWEAKS)
                    || TASKBAR_COMBINE_MODES.iter().enumerate().any(|(i, &(mode, _))| {
                        widget.id == BTN_TB_COMBINE_BASE + i as i32
                            && self.taskbar.combine_mode == mode
                    })
                    || (widget.id == BTN_DESKTOP_TAB_TOP_BAR
                        && (self.desktop_tab == DESKTOP_TAB_TOP_BAR
                            || self.desktop_tab == DESKTOP_TAB_TOP_BAR_BEHAVIOR))
                    || (widget.id == BTN_TOPBAR_SUBTAB_STYLE
                        && self.desktop_tab == DESKTOP_TAB_TOP_BAR)
                    || (widget.id == BTN_TOPBAR_SUBTAB_BEHAVIOR
                        && self.desktop_tab == DESKTOP_TAB_TOP_BAR_BEHAVIOR)
                    || (widget.id == BTN_TOPBAR_HOTKEY && self.recording_top_bar_hotkey)
                    || TOP_BAR_TRIGGERS.iter().enumerate().any(|(i, &(tr, _))| {
                        widget.id == BTN_TOPBAR_TRIGGER_BASE + i as i32
                            && self.top_bar.trigger_mode == tr
                    })
                    || TOP_BAR_NOTIF_MODES.iter().enumerate().any(|(i, &(mode, _))| {
                        widget.id == BTN_TOPBAR_NOTIF_MODE_BASE + i as i32
                            && self.top_bar.notification_mode() == mode
                    })
                    || TOP_BAR_POSITIONS.iter().enumerate().any(|(i, &(pos, _))| {
                        widget.id == BTN_TOPBAR_POS_BASE + i as i32 && self.top_bar.position == pos
                    })
                    || TOP_BAR_POSITIONS.iter().enumerate().any(|(i, &(pos, _))| {
                        widget.id == BTN_TOPBAR_MOVEPOS_BASE + i as i32
                            && self.top_bar.reposition_position == pos
                    })
                    || (widget.id == BTN_DESKTOP_TAB_CURSORS && self.desktop_tab == DESKTOP_TAB_CURSORS)
                    || (widget.id == BTN_DESKTOP_TAB_LOCK_SCREEN && self.desktop_tab == DESKTOP_TAB_LOCK_SCREEN)
                    || (widget.id == BTN_DESKTOP_TAB_STATS && self.desktop_tab == DESKTOP_TAB_STATS)
                    || (widget.id == BTN_DESKTOP_TAB_SM && self.desktop_tab == DESKTOP_TAB_START_MENU)
                    || (widget.id == BTN_DESKTOP_TAB_PANELS && self.desktop_tab == DESKTOP_TAB_SHELL_PANELS)
                    || (widget.id == BTN_DESKTOP_TAB_EXPLORER && self.desktop_tab == DESKTOP_TAB_EXPLORER)
                    || (widget.id == BTN_DESKTOP_TAB_WHEEL && self.desktop_tab == DESKTOP_TAB_WHEEL)
                    || (widget.id == BTN_PREFS_TAB_GENERAL && self.prefs_tab == PREFS_TAB_GENERAL)
                    || (widget.id == BTN_PREFS_TAB_AUTOMATION && self.prefs_tab == PREFS_TAB_AUTOMATION)
                    || (widget.id == BTN_PREFS_TAB_ABOUT && self.prefs_tab == PREFS_TAB_ABOUT)
                    || (widget.id == BTN_PREF_PROF_ADAPTIVE
                        && self.control(PRESET_COMBO).map(|c| c.selected) == Some(0))
                    || (widget.id == BTN_PREF_PROF_ECO
                        && self.control(PRESET_COMBO).map(|c| c.selected) == Some(1))
                    || (widget.id == BTN_PREF_PROF_CINEMA
                        && self.control(PRESET_COMBO).map(|c| c.selected) == Some(2))
                    || (widget.id == BTN_STUDIO_THEME_DARK && !self.light_theme)
                    || (widget.id == BTN_STUDIO_THEME_LIGHT && self.light_theme)
                    || (widget.id == BTN_LS_SOURCE_CURRENT && self.lock_screen.sync_source != "custom")
                    || (widget.id == BTN_LS_CHOOSE_WALLPAPER && self.lock_screen.sync_source == "custom")
                    || (widget.id == BTN_TOPBAR_PREVIEW_MODE && self.top_bar_preview_expanded)
                    || (widget.id == BTN_CURSOR_PACK_NATIVE && self.cursor.pack == "native")
                    || (widget.id == BTN_CURSOR_PACK_CUSTOM && self.cursor.pack == "custom")
                    || CURSOR_PACKS.iter().enumerate().any(|(i, &(pk, _, _))| {
                        widget.id == BTN_CURSOR_PACK_BASE + i as i32 && self.cursor.pack == pk
                    })
                    || CURSOR_COLOR_PRESETS.iter().enumerate().any(|(i, &(_, pri, acc))| {
                        widget.id == BTN_CURSOR_COLOR_BASE + i as i32
                            && self.cursor.primary_rgb == pri
                            && self.cursor.accent_rgb == acc
                    })
                    || TOP_BAR_MODES.iter().enumerate().any(|(i, &(m, _))| {
                        TOPBAR_MODE_IDS.get(i).copied() == Some(widget.id) && self.top_bar.mode == m
                    })
                    || TOP_BAR_SURFACES.iter().enumerate().any(|(i, &(s, _))| {
                        TOPBAR_SURFACE_IDS.get(i).copied() == Some(widget.id)
                            && self.top_bar.surface == s
                    })
                    || TOP_BAR_MASCOTS.iter().enumerate().any(|(i, &(m, _))| {
                        widget.id == BTN_TOPBAR_MASCOT_BASE + i as i32 && self.top_bar.mascot == m
                    })
                    || TOP_BAR_SCALES.iter().enumerate().any(|(i, &sc)| {
                        widget.id == BTN_TOPBAR_SCALE_BASE + i as i32 && self.top_bar.scale_pct == sc
                    })
                    || TOP_BAR_GLOW_THEMES.iter().enumerate().any(|(i, &(g, _, _))| {
                        widget.id == BTN_TOPBAR_GLOW_BASE + i as i32 && self.top_bar.glow_theme == g
                    })
                    || HUD_STYLE_PRESETS.iter().enumerate().any(|(i, &(p, _))| {
                        widget.id == BTN_HUD_STYLE_BASE + i as i32
                            && self.taskbar_hud.style_preset == p
                    })
                    || HUD_ACCENT_THEMES.iter().enumerate().any(|(i, &(th, _))| {
                        widget.id == BTN_HUD_THEME_BASE + i as i32
                            && self.taskbar_hud.accent_theme == th
                    })
                    || REFRESH_RATES
                        .iter()
                        .enumerate()
                        .any(|(i, &(ms, _))| {
                            widget.id == BTN_HUD_RATE_BASE + i as i32
                                && self.taskbar_hud.refresh_ms == ms
                        })
                    || UI_TASKBAR_STYLES
                        .iter()
                        .enumerate()
                        .any(|(i, &(style_id, _))| {
                            widget.id == tb_style_btn_id(i) && self.taskbar.style == style_id
                        })
                    || START_MENU_THEMES
                        .iter()
                        .enumerate()
                        .any(|(i, &(style_id, _))| {
                            widget.id == sm_style_btn_id(i) && self.start_menu.style == style_id
                        })
                    || (widget.id == BTN_SM_MINIMAL_PRESET
                        && self.start_menu.size == "compact"
                        && self.start_menu.hide_recommended
                        && self.start_menu.hide_all_apps
                        && !self.start_menu.hide_search
                        && !self.start_menu.hide_footer)
                    || START_MENU_SIZES
                        .iter()
                        .enumerate()
                        .any(|(i, &(size_id, _))| {
                            widget.id == BTN_SM_SIZE_BASE + i as i32
                                && self.start_menu.size == size_id
                        })
                    || SHELL_PANEL_TILE_SHAPES.iter().enumerate().any(|(i, &(s, _))| {
                        widget.id == BTN_PNL_TILE_BASE + i as i32
                            && self.shell_panels.tile_shape == s
                    })
                    || EXPLORER_DRIVE_SHAPES.iter().enumerate().any(|(i, &(s, _))| {
                        widget.id == BTN_EXP_DRIVE_BASE + i as i32
                            && self.explorer.drive_shape == s
                    })
                    || EXPLORER_ICON_STYLES.iter().enumerate().any(|(i, &(s, _))| {
                        widget.id == BTN_EXP_ICON_BASE + i as i32 && self.explorer.icon_style == s
                    })
                    || GLASS_APP_BACKDROPS.iter().enumerate().any(|(i, &(b, _))| {
                        widget.id == BTN_EXP_GLASS_BACKDROP_BASE + i as i32
                            && self.exp_glass_backdrop == b
                    })
                    || (widget.id == BTN_WGT_LOCK_ALL && self.widgets.global_locked)
                    || (widget.id == BTN_WGT_CAT_ALL && self.wgt_category_filter == -1)
                    || (0..WGT_CATEGORIES.len())
                        .any(|i| widget.id == wgt_cat_btn_id(i) && self.wgt_category_filter == i as i32)
                    || self
                        .selected_widget_index()
                        .and_then(|idx| self.widgets.widgets.get(idx))
                        .is_some_and(|w| {
                            (0..WGT_UI_SURFACES.len() as i32).any(|i| {
                                widget.id == BTN_WGT_SURF_BASE + i
                                    && w.surface == WGT_UI_SURFACES[i as usize].0
                            }) || (0..WIDGET_ACCENT_PRESETS.len() as i32).any(|i| {
                                widget.id == BTN_WGT_ACCENT_BASE + i
                                    && w.accent_rgb == WIDGET_ACCENT_PRESETS[i as usize].1
                            })
                        });
                if let Some(index) = self.selected_library() {
                    if widget.id == FAVORITE_BUTTON || widget.id == PIN_BUTTON {
                        component.selected = flag(
                            &self.library.entries[index],
                            if widget.id == FAVORITE_BUTTON {
                                "favorite"
                            } else {
                                "pinned"
                            },
                        );
                    }
                }
                component.primary =
                    widget.id == APPLY
                        || widget.id == PLAYLIST_START
                        || widget.id == BTN_WGT_ADD
                        || widget.id == BTN_LS_PREVIEW_NOW
                        || widget.id == PAUSE_APPS_SAVE
                        || (widget.id == BTN_RADIAL_TRIGGER && self.recording_radial_trigger);
                render::button(&mut self.canvas, rect, &component);
            }
        }
    }

    fn paint(&mut self, supplied: Option<HDC>) {
        let mut paint = PAINTSTRUCT::default();
        let dc = match supplied {
            Some(dc) => dc,
            None => unsafe { BeginPaint(self.window, &mut paint) },
        };
        let mut bounds = RECT::default();
        unsafe {
            let _ = GetClientRect(self.window, &mut bounds);
        }
        let began = if supplied.is_none() {
            self.canvas.begin_window(self.window, bounds, self.dpi)
                || self.canvas.begin(dc, bounds, self.dpi)
        } else {
            self.canvas.begin(dc, bounds, self.dpi)
        };
        let paint_ok = if began {
            let scene = self.scene.clone();
            let view = self.view();
            render::shell(&mut self.canvas, &scene, &view, &self.snow);
            for placement in &scene.controls {
                if placement.visible && placement.pane == Pane::Shell {
                    if let Some(widget) = self.control(placement.id).cloned() {
                        self.paint_widget(&widget);
                    }
                }
            }
            for pane in [Pane::Center, Pane::Right] {
                let viewport = self.viewport(pane);
                let right = pane == Pane::Right;
                let offset = if right {
                    self.right_scroll[self.page as usize] as f32
                } else {
                    self.center_scroll[self.page as usize] as f32
                };
                self.canvas.offset(0.0, 0.0);
                self.canvas.clip(viewport);
                self.canvas.offset(viewport.x, viewport.y - offset);
                render::content(&mut self.canvas, &scene, &view, right);
                for placement in &scene.controls {
                    if placement.visible && placement.pane == pane {
                        if let Some(widget) = self.control(placement.id).cloned() {
                            self.paint_widget(&widget);
                        }
                    }
                }
                self.canvas.offset(0.0, 0.0);
                self.canvas.unclip();
                let total = if right {
                    scene.right_height
                } else {
                    scene.center_height
                };
                if total > viewport.h {
                    let thumb = (24.0f32).max(viewport.h * viewport.h / total);
                    let y = viewport.y + (viewport.h - thumb) * offset / (total - viewport.h);
                    self.canvas.fill(
                        Rect::new(viewport.x + viewport.w - 5.0, y, 4.0, thumb),
                        render::LINE,
                        2.0,
                    );
                }
            }
            if self.snow_enabled {
                self.snow.paint_foreground_glints(
                    &mut self.canvas,
                    scene.rail.w,
                    58.0,
                    scene.width,
                    scene.height,
                    view.snow_time,
                );
            }
            if self.popup != 0 {
                if let Some(widget) = self.control(self.popup).cloned() {
                    let rect = self.popup_rect;
                    self.canvas.fill_rgba(
                        Rect::new(rect.x + 2.0, rect.y + 4.0, rect.w, rect.h),
                        render::PURE_BLACK,
                        0.45,
                        9.0,
                    );
                    self.canvas.fill(rect, render::SURFACE, 9.0);
                    self.canvas.border_sunlit(
                        rect,
                        9.0,
                        1.0,
                        (render::WHITE, 0.35),
                        (render::WHITE, 0.14),
                        (render::WHITE, 0.05),
                    );
                    self.canvas.clip(rect);
                    for index in self.popup_top..widget.items.len() as i32 {
                        if index >= self.popup_top + 8 {
                            break;
                        }
                        let row = Rect::new(
                            rect.x + 4.0,
                            rect.y + 4.0 + (index - self.popup_top) as f32 * 34.0,
                            rect.w - 8.0,
                            32.0,
                        );
                        if index == self.popup_selected {
                            self.canvas.fill(row, render::SURFACE_ACTIVE, 6.0);
                        }
                        self.canvas.label(
                            &widget.items[index as usize],
                            Rect::new(row.x + 10.0, row.y, row.w - 20.0, row.h),
                            11.5,
                            if index == self.popup_selected {
                                render::WHITE
                            } else {
                                render::TEXT2
                            },
                            index == self.popup_selected,
                            false,
                        );
                    }
                    self.canvas.unclip();
                }
            }
            if self.update_modal_open {
                if let Some(info) = &self.available_update {
                    render::update_modal(
                        &mut self.canvas,
                        self.scene.width,
                        self.scene.height,
                        info,
                        &self.update_install_state,
                        self.update_modal_hover,
                        self.update_modal_pressed,
                    );
                }
            }
            if self.welcome_modal_open {
                let state = render::WelcomeModalState {
                    version: build::VERSION,
                    is_update: self.welcome_is_update,
                    subscribed_elapsed_ms: self.welcome_subscribed_elapsed_ms(),
                    hover_hit: self.welcome_modal_hover,
                    pressed_hit: self.welcome_modal_pressed,
                };
                render::welcome_modal(
                    &mut self.canvas,
                    self.scene.width,
                    self.scene.height,
                    &state,
                );
            } else if self.setup_modal_open {
                let state = render::SetupModalState {
                    apply_taskbar: self.setup_draft.apply_taskbar,
                    apply_start_menu: self.setup_draft.apply_start_menu,
                    auto_optimize_wallpapers: self.setup_draft.auto_optimize_wallpapers,
                    is_win11: litewall_win::session::windows_build() >= 22000,
                    hover_hit: self.setup_modal_hover,
                    pressed_hit: self.setup_modal_pressed,
                };
                render::setup_modal(
                    &mut self.canvas,
                    self.scene.width,
                    self.scene.height,
                    &state,
                );
            } else if self.web_url_modal_open {
                let parsed = parse_web_source(&self.web_url_input);
                let (hint, badge, preview_title, is_valid) = match parsed {
                    Ok(src) => {
                        let same_key = self.web_modal_preview_key == src.raw_url;
                        let title_show = if same_key && !self.web_modal_preview_title.is_empty() {
                            self.web_modal_preview_title.clone()
                        } else {
                            src.title.clone()
                        };
                        let badge_label = if src.is_youtube {
                            "YOUTUBE · HD"
                        } else if src.resolved_url.starts_with("file://") {
                            "LOCAL HTML"
                        } else {
                            "WEB PAGE"
                        };
                        let label = if same_key && self.web_modal_preview_loading {
                            format!("Loading live preview for {}…", src.title)
                        } else if src.is_youtube {
                            format!("YouTube · ID {} · zero-chrome live wallpaper", src.youtube_id.as_deref().unwrap_or(""))
                        } else if src.resolved_url.starts_with("file://") {
                            format!("Local HTML · {}", src.title)
                        } else {
                            format!("HTTPS Wallpaper · {}", src.title)
                        };
                        (label, badge_label, title_show, true)
                    }
                    Err(err) => {
                        let msg = if self.web_url_input.trim().is_empty() {
                            "Paste a URL from YouTube, any HTTPS webpage, or choose a local .html file.".to_string()
                        } else {
                            err.to_string()
                        };
                        (msg, "", String::new(), false)
                    }
                };
                let state = render::WebUrlModalState {
                    text: &self.web_url_input,
                    status_hint: &hint,
                    is_valid,
                    hover_hit: self.web_url_hover,
                    pressed_hit: self.web_url_pressed,
                    preview_loading: is_valid && self.web_modal_preview_loading,
                    preview_title: &preview_title,
                    preview_badge: badge,
                    preview_still: if is_valid {
                        self.web_modal_preview_still.as_deref()
                    } else {
                        None
                    },
                };
                render::web_url_modal(
                    &mut self.canvas,
                    self.scene.width,
                    self.scene.height,
                    &state,
                );
            } else if self.guide_modal_open {
                let state = render::GuideModalState {
                    active_tab: self.guide_modal_tab,
                    time_sec: self.snow_epoch.elapsed().as_secs_f32(),
                    auto_optimize: self.auto_optimize_wallpapers,
                    hover_hit: self.guide_modal_hover,
                    pressed_hit: self.guide_modal_pressed,
                };
                render::guide_modal(
                    &mut self.canvas,
                    self.scene.width,
                    self.scene.height,
                    &state,
                );
            }
            let ended = self.canvas.end();
            if ended {
                self.paint_retries = 0;
            }
            ended
        } else {
            unsafe {
                let _ = FillRect(dc, &bounds, HBRUSH::default());
            }
            true
        };
        if supplied.is_none() {
            unsafe {
                let _ = EndPaint(self.window, &paint);
            }
        }
        if !paint_ok && self.paint_retries < 2 && supplied.is_none() && !self.window.0.is_null() {
            self.paint_retries = self.paint_retries.saturating_add(1);
            unsafe {
                let _ = InvalidateRect(Some(self.window), None, false);
            }
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        OBSERVED.store(std::ptr::null_mut(), Ordering::SeqCst);
        self.accessibility_state
            .app
            .store(std::ptr::null_mut(), Ordering::Release);
        self.accessible = None;
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            if worker.is_finished() {
                let _ = worker.join();
            }
        }
        self.library_bitmaps.clear();
        self.preview_bitmap = None;
        self.thumbnail = None;
        self.brand = None;
        self.canvas.release_all();
        litewall_win::widgets::release_widget_preview_canvas();
        litewall_win::d2d_shared::release_all();
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let pointer = OBSERVED.load(Ordering::Acquire);
    if pointer.is_null() {
        return unsafe { DefWindowProcW(hwnd, message, w, l) };
    }
    if message == WM_NCCREATE {
        return unsafe { DefWindowProcW(hwnd, message, w, l) };
    }
    if UI_ACTIVE.with(|active| active.get()) {
        if message == WM_PAINT {
            let mut paint = PAINTSTRUCT::default();
            unsafe {
                let _ = BeginPaint(hwnd, &mut paint);
                let _ = EndPaint(hwnd, &paint);
            }
            PAINT_DEFERRED.store(true, Ordering::Release);
            return LRESULT(0);
        }
        if message == LAYOUT_MESSAGE {
            // A layout message is already pending. Do not re-post it from a
            // nested modal loop; the outer handler will post it once after
            // releasing the application borrow.
            return LRESULT(0);
        }
        if message == WM_CLOSE {
            // DefWindowProc would destroy the window without running the
            // application's close path, leaving a windowless process behind.
            CLOSE_PENDING.store(true, Ordering::Release);
            return LRESULT(0);
        }
        if message == WM_DESTROY {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        if matches!(
            message,
            WM_SIZE | WM_DPICHANGED | WM_EXITSIZEMOVE | WM_DISPLAYCHANGE | WM_WINDOWPOSCHANGED
        ) && !LAYOUT_PENDING.swap(true, Ordering::AcqRel)
        {
            unsafe {
                let _ = PostMessageW(Some(hwnd), LAYOUT_MESSAGE, WPARAM(0), LPARAM(0));
            }
        }
        if message >= WM_APP {
            DEFERRED_MESSAGES.with(|queue| {
                let mut queue = queue.borrow_mut();
                if queue.len() < 64 {
                    queue.push((message, w, l));
                }
            });
            return LRESULT(0);
        }
        return unsafe { DefWindowProcW(hwnd, message, w, l) };
    }
    let app = unsafe { &mut *pointer };
    let _active = UiGuard::enter();
    let result = app.message(hwnd, message, w, l);
    drop(_active);
    if CLOSE_PENDING.swap(false, Ordering::AcqRel) {
        DEFERRED_MESSAGES.with(|queue| queue.borrow_mut().clear());
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    } else {
        let deferred = DEFERRED_MESSAGES.with(|queue| std::mem::take(&mut *queue.borrow_mut()));
        for (message, w, l) in deferred {
            unsafe {
                let _ = PostMessageW(Some(hwnd), message, w, l);
            }
        }
        if PAINT_DEFERRED.swap(false, Ordering::AcqRel) {
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
    }
    result
}

pub fn run(args: &[String]) -> Result<i32> {
    let capture_mode = args.iter().any(|value| value == "--capture");
    let _instance_mutex = if !capture_mode {
        let mutex_name = to_wide("Local\\LiteWallpaperControlSingleInstance");
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) }
            .map_err(|_| Error::new("UI single-instance lock"))?;
        let owned = litewall_win::OwnedHandle::new(handle)
            .ok_or_else(|| Error::new("UI single-instance handle"))?;
        if litewall_win::error::last_error() == 183 {
            let class_name = to_wide("LiteWallpaperControl");
            for _ in 0..30 {
                if let Ok(existing) = unsafe { FindWindowW(PCWSTR(class_name.as_ptr()), None) } {
                    if !existing.0.is_null() {
                        unsafe {
                            let cmd = if IsIconic(existing).as_bool() {
                                SW_RESTORE
                            } else {
                                SW_SHOW
                            };
                            let _ = ShowWindow(existing, cmd);
                            let _ = SetForegroundWindow(existing);
                        }
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            return Ok(0);
        }
        Some(owned)
    } else {
        None
    };
    let mut message = MSG::default();
    let mut app = App::create(capture_mode)?;
    if let Some(index) = args.iter().position(|value| value == "--capture") {
        let path = args
            .get(index + 1)
            .ok_or_else(|| Error::new("--capture requires a PNG path"))?;
        let page = args
            .iter()
            .position(|value| value == "--page")
            .and_then(|position| args.get(position + 1))
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(0)
            .clamp(0, 4);
        let tab = args
            .iter()
            .position(|value| value == "--tab")
            .and_then(|position| args.get(position + 1))
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(0)
            .clamp(0, DESKTOP_TAB_TASKBAR_TWEAKS);
        let size = args
            .iter()
            .position(|value| value == "--size")
            .and_then(|position| args.get(position + 1))
            .and_then(|raw| {
                let (w, h) = raw.split_once('x').or_else(|| raw.split_once('X'))?;
                Some((w.parse::<i32>().ok()?.max(1100), h.parse::<i32>().ok()?.max(660)))
            });
        let guide = args
            .iter()
            .position(|value| value == "--guide")
            .and_then(|position| args.get(position + 1))
            .and_then(|value| value.parse::<i32>().ok())
            .map(|value| value.clamp(0, 4));
        app.prepare_capture(page, tab, size);
        if let Some(guide_tab) = guide {
            app.guide_modal_open = true;
            app.guide_modal_tab = guide_tab;
            app.snow_epoch = Instant::now() - Duration::from_secs(2);
        }
        let started = Instant::now();
        let mut message = MSG::default();
        while started.elapsed() < Duration::from_millis(3500) {
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            if started.elapsed() > Duration::from_millis(600) && !app.busy {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        app.capture_window(Path::new(path))?;
        app.canvas.release_render_target();
        litewall_win::widgets::release_widget_preview_canvas();
        litewall_win::d2d_shared::release_all();
        unsafe {
            let _ = DestroyWindow(app.window);
        }
        return Ok(0);
    }
    let open_update = args.iter().any(|value| value == "--open-update");
    if open_update && app.available_update.is_some() {
        app.update_modal_open = true;
        app.update_modal_hover = 0;
        app.update_modal_pressed = 0;
        app.repaint();
    }
    let hwnd = app.window;
    unsafe {
        let _ = SetFocus(Some(hwnd));
    }
    loop {
        let result = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if result.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(0)
}
impl App {
    fn message(&mut self, hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message == WM_GETOBJECT {
            return self.accessibility_result(hwnd, w, l);
        }
        if message == WM_NCCREATE {
            return unsafe { DefWindowProcW(hwnd, message, w, l) };
        }
        match message {
            WM_GETMINMAXINFO => {
                let limits = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
                let mut bounds = RECT {
                    left: 0,
                    top: 0,
                    right: self.px(1100),
                    bottom: self.px(660),
                };
                let style = unsafe { GetWindowLongPtrW(self.window, GWL_STYLE) } as u32;
                let ok = adjust_window_rect_ex_for_dpi(
                    &mut bounds,
                    WINDOW_STYLE(style),
                    false,
                    WINDOW_EX_STYLE(0),
                    self.dpi.max(96),
                );
                if ok {
                    limits.ptMinTrackSize.x = bounds.right - bounds.left;
                    limits.ptMinTrackSize.y = bounds.bottom - bounds.top;
                } else {
                    limits.ptMinTrackSize.x = self.px(1100) + 16;
                    limits.ptMinTrackSize.y = self.px(660) + 39;
                }
                LRESULT(0)
            }
            WM_SIZE => {
                if w.0 as u32 == SIZE_MINIMIZED {
                    self.on_minimized();
                } else {
                    self.minimized = false;
                    self.place();
                    self.sync_anim_timer();
                    if self.initialized && self.still_dirty && !self.busy {
                        self.job("preview-still", false);
                    }
                }
                LRESULT(0)
            }
            WM_DROPFILES => {
                self.handle_drop_files(HDROP(w.0 as *mut core::ffi::c_void));
                LRESULT(0)
            }
            LAYOUT_MESSAGE => {
                LAYOUT_PENDING.store(false, Ordering::Release);
                if unsafe { IsIconic(self.window).as_bool() } {
                    if !self.minimized {
                        self.on_minimized();
                    }
                    return LRESULT(0);
                }
                self.minimized = false;
                self.dpi = dpi_for_window(self.window);
                self.place();
                self.repaint();
                if self.initialized && self.still_dirty && !self.busy {
                    self.job("preview-still", false);
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                self.dpi = ((w.0 as u32) >> 16) & 0xFFFF;
                let rect = unsafe { &*(l.0 as *const RECT) };
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOZORDER,
                    );
                }
                self.place();
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                self.wheel(w, l);
                LRESULT(0)
            }
            WM_PAINT => {
                self.paint(None);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PRINTCLIENT => {
                self.paint(Some(HDC(w.0 as *mut core::ffi::c_void)));
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = lo_word(l) as f32 * 96.0 / self.dpi as f32;
                let y = hi_word(l) as f32 * 96.0 / self.dpi as f32;
                let now = Instant::now();
                let dt = now
                    .saturating_duration_since(self.cursor_last_move)
                    .as_secs_f32()
                    .clamp(0.004, 0.25);
                if self.cursor_inside {
                    let vx = ((x - self.cursor_pos.0) / dt).clamp(-900.0, 900.0);
                    let vy = ((y - self.cursor_pos.1) / dt).clamp(-900.0, 900.0);
                    self.cursor_vel = (vx, vy);
                } else {
                    self.cursor_vel = (0.0, 0.0);
                }
                self.cursor_last_move = now;
                self.cursor_pos = (x, y);
                self.cursor_inside = true;
                self.pointer(message, x, y);
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut track);
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                self.cursor_inside = false;
                self.hovered = 0;
                self.hovered_item = -1;
                self.update_modal_hover = 0;
                self.welcome_modal_hover = 0;
                self.repaint();
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                let x = lo_word(l) as f32 * 96.0 / self.dpi as f32;
                let y = hi_word(l) as f32 * 96.0 / self.dpi as f32;
                if message == WM_LBUTTONDOWN && self.recording_radial_trigger {
                    let (ctrl, alt, shift, win) = self.current_modifiers();
                    if ctrl || alt || shift || win {
                        self.handle_radial_record_mouse(MouseTriggerButton::Left);
                        return LRESULT(0);
                    }
                    if self.hit(x, y) != BTN_RADIAL_TRIGGER {
                        self.stop_radial_recording(true);
                    }
                }
                if message == WM_LBUTTONDOWN
                    && self.recording_top_bar_hotkey
                    && self.hit(x, y) != BTN_TOPBAR_HOTKEY
                {
                    self.stop_top_bar_hotkey_recording(true);
                }
                self.pointer(message, x, y);
                if message == WM_LBUTTONUP
                    && (self.tb_pending
                        || self.top_bar_pending
                        || self.cursor_pending
                        || self.sm_pending
                        || self.panels_pending
                        || self.explorer_pending
                        || self.radial_pending
                        || self.widgets_pending)
                {
                    self.flush_desktop_debounce();
                self.save_ui_state();
                }
                LRESULT(0)
            }
            WM_MBUTTONDOWN => {
                if self.recording_radial_trigger {
                    self.handle_radial_record_mouse(MouseTriggerButton::Middle);
                    LRESULT(0)
                } else {
                    unsafe { DefWindowProcW(hwnd, message, w, l) }
                }
            }
            WM_RBUTTONDOWN => {
                if self.recording_radial_trigger {
                    self.handle_radial_record_mouse(MouseTriggerButton::Right);
                    LRESULT(0)
                } else {
                    unsafe { DefWindowProcW(hwnd, message, w, l) }
                }
            }
            WM_XBUTTONDOWN => {
                if self.recording_radial_trigger {
                    let xbutton = ((w.0 >> 16) & 0xFFFF) as u16;
                    if let Some(btn) = match xbutton {
                        1 => Some(MouseTriggerButton::X1),
                        2 => Some(MouseTriggerButton::X2),
                        _ => None,
                    } {
                        self.handle_radial_record_mouse(btn);
                    }
                    LRESULT(1)
                } else {
                    unsafe { DefWindowProcW(hwnd, message, w, l) }
                }
            }
            WM_CAPTURECHANGED => {
                self.pressed = 0;
                self.drag_pane = 0;
                self.welcome_modal_pressed = 0;
                if self.tb_pending
                    || self.top_bar_pending
                    || self.cursor_pending
                    || self.sm_pending
                    || self.panels_pending
                    || self.explorer_pending
                    || self.radial_pending
                    || self.widgets_pending
                {
                    self.flush_desktop_debounce();
                self.save_ui_state();
                }
                self.repaint();
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if self.recording_radial_trigger {
                    self.handle_radial_record_key(w.0 as u32);
                } else if self.recording_top_bar_hotkey {
                    self.handle_top_bar_record_key(w.0 as u32);
                } else {
                    self.key(w.0 as u32);
                }
                LRESULT(0)
            }
            WM_SYSKEYDOWN => {
                if self.recording_radial_trigger {
                    self.handle_radial_record_key(w.0 as u32);
                    LRESULT(0)
                } else if self.recording_top_bar_hotkey {
                    self.handle_top_bar_record_key(w.0 as u32);
                    LRESULT(0)
                } else {
                    unsafe { DefWindowProcW(hwnd, message, w, l) }
                }
            }
            WM_CHAR => {
                if self.web_url_modal_open {
                    let unit = w.0 as u16;
                    if unit >= 0x20 && unit != 0x7F {
                        if let Some(ch) = char::from_u32(u32::from(unit)) {
                            if !ch.is_control() && self.web_url_input.len() < 1024 {
                                self.web_url_input.push(ch);
                                self.trigger_web_modal_preview();
                                self.repaint();
                            }
                        }
                    }
                } else if !self.recording_radial_trigger
                    && !self.recording_top_bar_hotkey
                    && !self.welcome_modal_open
                    && !self.setup_modal_open
                    && !self.update_modal_open
                {
                    self.character(w.0 as u16);
                }
                LRESULT(0)
            }
            WM_SETFOCUS => {
                self.repaint();
                LRESULT(0)
            }
            WM_KILLFOCUS => {
                if self.recording_radial_trigger {
                    self.stop_radial_recording(true);
                }
                if self.recording_top_bar_hotkey {
                    self.stop_top_bar_hotkey_recording(true);
                }
                self.repaint();
                LRESULT(0)
            }
            WM_ACTIVATE => {
                if (w.0 as u32) & 0xFFFF == WA_INACTIVE {
                    self.window_active = false;
                    self.sync_anim_timer();
                    self.sync_update_badge();
                    if self.recording_radial_trigger {
                        self.stop_radial_recording(true);
                    }
                    if self.recording_top_bar_hotkey {
                        self.stop_top_bar_hotkey_recording(true);
                    }
                } else {
                    self.window_active = true;
                    self.sync_anim_timer();
                    self.sync_update_badge();
                    if self.initialized {
                        if self.welcome_modal_open && self.welcome_unlock_ready() {
                            self.dismiss_welcome_modal();
                        }
                        self.job("status", false);
                    }
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                self.mapping_dirty = true;
                self.job("status", true);
                LRESULT(0)
            }
            WM_TIMER => {
                if w.0 == 3 {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), 3);
                    }
                    self.job("status", false);
                } else if w.0 == 2 {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), 2);
                    }
                    if self.live_pending {
                        self.live_pending = false;
                        self.save();
                        self.job("live", false);
                    }
                } else if w.0 == TIMER_DESKTOP_DEBOUNCE {
                    self.flush_desktop_debounce();
                self.save_ui_state();
                } else if w.0 == TIMER_WELCOME_COUNTDOWN {
                    if !self.welcome_modal_open {
                        unsafe {
                            let _ = KillTimer(Some(hwnd), TIMER_WELCOME_COUNTDOWN);
                        }
                    } else if self.welcome_unlock_ready() {
                        self.dismiss_welcome_modal();
                    } else {
                        self.repaint();
                    }
                } else if w.0 == TIMER_SNOW {
                    if (self.snow_enabled || self.guide_modal_open) && !self.minimized {
                        let visible = unsafe {
                            !IsIconic(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool()
                        };
                        if visible {
                            if self.snow_enabled {
                                let now = Instant::now();
                                let dt = now
                                    .saturating_duration_since(self.snow_last_tick)
                                    .as_secs_f32()
                                    .min(0.06);
                                self.snow_last_tick = now;
                                let wind = if self.cursor_inside && self.scene.width > 1.0 {
                                    ((self.cursor_pos.0 / self.scene.width) - 0.5) * 1.1
                                } else {
                                    0.0
                                };
                                let wake = if self.cursor_inside
                                    && self.cursor_last_move.elapsed() < Duration::from_millis(180)
                                {
                                    let c = Some((
                                        self.cursor_pos.0,
                                        self.cursor_pos.1,
                                        self.cursor_vel.0,
                                        self.cursor_vel.1,
                                    ));
                                    self.cursor_vel.0 *= 0.72;
                                    self.cursor_vel.1 *= 0.72;
                                    c
                                } else {
                                    None
                                };
                                self.snow.step(dt, self.scene.width, self.scene.height, wind, wake);
                            }
                            self.repaint();
                        }
                    }
                } else if w.0 == TIMER_UPDATE_GLOW {
                    let window_visible = unsafe {
                        !IsIconic(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool()
                    };
                    if window_visible
                        && !self.update_modal_open
                        && !self.welcome_modal_open
                        && !self.setup_modal_open
                    {
                        if let Some(widget) = self.controls.get(&UPDATE_BUTTON) {
                            if widget.visible {
                                let s = self.dpi as f32 / 96.0;
                                let r = widget.rect;
                                let dirty = RECT {
                                    left: ((r.x - 22.0) * s).floor() as i32,
                                    top: ((r.y - 14.0) * s).floor() as i32,
                                    right: ((r.right() + 22.0) * s).ceil() as i32,
                                    bottom: ((r.bottom() + 14.0) * s).ceil() as i32,
                                };
                                unsafe {
                                    let _ = InvalidateRect(Some(hwnd), Some(&dirty), false);
                                }
                            }
                        }
                    }
                }
                LRESULT(0)
            }
            UPDATE_MESSAGE => {
                let taken = self
                    .update_pending
                    .lock()
                    .ok()
                    .and_then(|mut guard| guard.take());
                if let Some(info) = taken {
                    self.available_update = info;
                    self.sync_update_badge();
                    self.repaint();
                }
                LRESULT(0)
            }
            UPDATE_DL_PROGRESS_MSG => {
                if matches!(
                    self.update_install_state,
                    render::UpdateInstallState::Downloading { .. }
                        | render::UpdateInstallState::Verifying
                ) {
                    if let Ok(guard) = self.update_dl_progress.lock() {
                        let (downloaded, total) = *guard;
                        self.update_install_state = if total > 0 && downloaded >= total {
                            render::UpdateInstallState::Verifying
                        } else {
                            render::UpdateInstallState::Downloading { downloaded, total }
                        };
                    }
                    self.repaint();
                }
                LRESULT(0)
            }
            UPDATE_DL_DONE_MSG => {
                let result = self
                    .update_dl_result
                    .lock()
                    .ok()
                    .and_then(|mut g| g.take());
                if let Some(res) = result {
                    match res {
                        Ok(path) => {
                            self.update_install_state = render::UpdateInstallState::Launching;
                            self.repaint();
                            if litewall_win::updates::launch_downloaded_installer(
                                Some(self.window),
                                &path,
                                true,
                            ) {
                                unsafe {
                                    let _ = PostMessageW(
                                        Some(self.window),
                                        WM_CLOSE,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            } else {
                                self.update_install_state = render::UpdateInstallState::Error(
                                    "Could not launch installer — use Go to Release.".into(),
                                );
                                self.repaint();
                            }
                        }
                        Err(msg) => {
                            self.update_install_state = render::UpdateInstallState::Error(msg);
                            self.repaint();
                        }
                    }
                }
                LRESULT(0)
            }
            COMPLETED_MESSAGE => {
                self.complete();
                LRESULT(0)
            }
            STILL_MESSAGE => {
                self.still_dirty = true;
                self.job("status", false);
                LRESULT(0)
            }
            WEB_MODAL_PREVIEW_MSG => {
                if let Ok(mut guard) = self.web_modal_preview_rx.lock() {
                    if let Some((gen, key, title, poster, still)) = guard.take() {
                        if gen == self.web_modal_preview_gen && key == self.web_modal_preview_key {
                            self.web_modal_preview_loading = false;
                            self.web_modal_preview_title = title;
                            self.web_modal_preview_poster = poster.clone();
                            if let Some(ref s) = still {
                                if !poster.is_empty() {
                                    self.library_bitmaps.insert(poster, s.clone());
                                }
                            }
                            self.web_modal_preview_still = still;
                            self.repaint();
                        }
                    }
                }
                LRESULT(0)
            }
            UI_REFRESH_MESSAGE => {
                let throttled = self
                    .last_ui_refresh_poll
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(250));
                if self.busy {
                    self.queued_status = true;
                } else if throttled {
                    unsafe {
                        let _ = SetTimer(Some(hwnd), 3, 250, None);
                    }
                } else {
                    self.job("status", false);
                }
                LRESULT(0)
            }
            PROGRESS_MESSAGE => {
                if self.busy
                    && matches!(self.active_job.as_str(), "convert" | "apply" | "apply-playlist")
                    && w.0 as u32 == self.conversion_serial
                {
                    if self.active_job == "convert" {
                        self.set(
                            OPTIMIZATION_INFO,
                            &format!("Offline conversion / {}% · original untouched", l.0),
                        );
                    } else {
                        self.set(
                            OPTIMIZATION_INFO,
                            &format!("Efficient optimization · {}%", l.0),
                        );
                        self.set(
                            STATUS_DETAIL,
                            &format!("Optimizing video in efficient mode ({}%)…", l.0),
                        );
                    }
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                unsafe {
                    let _ = KillTimer(Some(hwnd), 2);
                    let _ = KillTimer(Some(hwnd), 3);
                    let _ = KillTimer(Some(hwnd), TIMER_UPDATE_GLOW);
                    let _ = KillTimer(Some(hwnd), TIMER_DESKTOP_DEBOUNCE);
                    let _ = KillTimer(Some(hwnd), TIMER_WELCOME_COUNTDOWN);
                    let _ = KillTimer(Some(hwnd), TIMER_SNOW);
                }
                if self.live_pending {
                    self.live_pending = false;
                    self.save();
                    self.job("live", false);
                }
                self.flush_desktop_debounce();
                self.save_ui_state();
                if self.recording_radial_trigger {
                    self.stop_radial_recording(true);
                }
                if self.recording_top_bar_hotkey {
                    self.stop_top_bar_hotkey_recording(true);
                }
                self.closing = true;
                self.cancel.store(true, Ordering::Relaxed);
                self.clear_widget_previews();
                self.clear_desktop_preview_caches();
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                self.finish_worker(Duration::from_millis(800));
                self.canvas.release_render_target();
                litewall_win::widgets::release_widget_preview_canvas();
                litewall_win::d2d_shared::release_all();
                unsafe {
                    let _ = DestroyWindow(hwnd);
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, message, w, l) },
        }
    }

    fn notify_accessibility_focus(&self) {
        if self.focused == 0 {
            return;
        }
        let mut child = 0i32;
        for placement in &self.scene.controls {
            if !placement.visible || self.control(placement.id).is_none() {
                continue;
            }
            child += 1;
            if placement.id == self.focused {
                unsafe {
                    NotifyWinEvent(EVENT_OBJECT_FOCUS, self.window, OBJID_CLIENT.0, child);
                }
                return;
            }
        }
    }

    fn accessibility_result(&mut self, hwnd: HWND, w: WPARAM, l: LPARAM) -> LRESULT {
        if l.0 as i32 != OBJID_CLIENT.0 {
            return unsafe { DefWindowProcW(hwnd, WM_GETOBJECT, w, l) };
        }
        if self.accessible.is_none() {
            let object: IAccessible =
                accessibility::Accessible::new(self.accessibility_state.clone()).into();
            self.accessible = Some(object);
        }
        if let Some(object) = &self.accessible {
            if let Ok(unknown) = object.cast::<windows::core::IUnknown>() {
                return unsafe { LresultFromObject(&IAccessible::IID, w, &unknown) };
            }
        }
        LRESULT(0)
    }

    fn edit_commit(&mut self, id: i32) {
        let Some(widget) = self.control(id).cloned() else {
            return;
        };
        match id {
            SPEED_VALUE => {
                if let Ok(rate) = widget.text.parse::<f64>() {
                    if (0.10..=4.0).contains(&rate) {
                        self.settings.rate_milli = (rate * 1000.0).round() as i32;
                        let milli = self.settings.rate_milli;
                        if let Some(slider) = self.control_mut(SPEED_SLIDER) {
                            slider.value = milli;
                        }
                        self.set_controls();
                        self.save();
                        self.live_settings();
                    } else {
                        self.selection_error = "Speed must be 0.10–4.00".into();
                    }
                }
            }
            PLAYLIST_INTERVAL => {
                let text = widget.text.trim().to_string();
                if let Ok(seconds) = text.parse::<u32>() {
                    if seconds == 0 || (10..=86400).contains(&seconds) {
                        let chosen_id = self
                            .selected_playlist()
                            .map(|p| p.id.clone())
                            .unwrap_or_default();
                        if let Some(playlist) = self.selected_playlist_mut() {
                            playlist.seconds = seconds;
                            if seconds > 0 {
                                match playlist.rotation_mode.as_str() {
                                    "" | "manual" | "logon" => {
                                        playlist.rotation_mode = "interval".into();
                                    }
                                    "startup" => {
                                        playlist.rotation_mode = "both".into();
                                    }
                                    _ => {}
                                }
                            } else {
                                match playlist.rotation_mode.as_str() {
                                    "interval" => {
                                        playlist.rotation_mode = "manual".into();
                                    }
                                    "both" => {
                                        playlist.rotation_mode = "startup".into();
                                    }
                                    _ => {}
                                }
                            }
                        }
                        self.selection_error.clear();
                        self.save_playlists();
                        if !chosen_id.is_empty() {
                            self.refresh_playlists(&chosen_id);
                        }
                    } else {
                        self.selection_error =
                            "Rotation: 0 for manual, or 10..86400 seconds".into();
                    }
                } else {
                    self.selection_error =
                        "Rotation: 0 for manual, or 10..86400 seconds".into();
                }
            }
            PAUSE_APPS_EDIT => self.commit_pause_apps(),
            EDT_TOPBAR_HIDE_APPS => {
                self.top_bar.hide_apps = parse_top_bar_apps(&widget.text);
                let formatted = format_top_bar_apps(&self.top_bar.hide_apps);
                if let Some(w) = self.control_mut(EDT_TOPBAR_HIDE_APPS) {
                    w.text = formatted;
                    w.select_all = false;
                }
                self.save_top_bar();
                self.job("top-bar-config", false);
            }
            EDT_TOPBAR_MOVE_APPS => {
                self.top_bar.reposition_apps = parse_top_bar_apps(&widget.text);
                let formatted = format_top_bar_apps(&self.top_bar.reposition_apps);
                if let Some(w) = self.control_mut(EDT_TOPBAR_MOVE_APPS) {
                    w.text = formatted;
                    w.select_all = false;
                }
                self.save_top_bar();
                self.job("top-bar-config", false);
            }
            EDT_EXP_GLASS_EXE => {
                if let Some(w) = self.control_mut(EDT_EXP_GLASS_EXE) {
                    w.text = widget.text.trim().to_string();
                }
            }
            EDT_WGT_PARAM => {
                if let Some(idx) = self.selected_widget_index() {
                    self.wgt_inspect_catalog = false;
                    self.widgets.widgets[idx].param = widget.text.trim().to_string();
                    self.wgt_loaded_uid.clear();
                    self.save_widgets();
                    self.set_controls();
                    self.enabled();
                    if self.widgets.any_active() {
                        self.job("widgets-config", false);
                    }
                }
            }
            PLAYLIST_NAME => {}
            _ => {}
        }
    }

    fn effective_hotkey_tuple(&self) -> (String, String, String, String) {
        let b = &self.settings.behavior;
        let norm = |raw: &str, def: &str| {
            if raw.trim().is_empty() {
                def.to_string()
            } else {
                parse_hotkey_binding(raw)
                    .map(|h| h.canonical())
                    .unwrap_or_else(|| def.to_string())
            }
        };
        (
            norm(&b.hotkey_pause, "Ctrl+Alt+P"),
            norm(&b.hotkey_mute, "Ctrl+Alt+M"),
            norm(&b.hotkey_next, "Ctrl+Alt+Right"),
            norm(&b.hotkey_prev, "Ctrl+Alt+Left"),
        )
    }

    fn detected_hotkey_scheme(&self) -> i32 {
        let cur = self.effective_hotkey_tuple();
        if cur
            == (
                "Ctrl+Alt+P".into(),
                "Ctrl+Alt+M".into(),
                "Ctrl+Alt+Right".into(),
                "Ctrl+Alt+Left".into(),
            )
        {
            0
        } else if cur
            == (
                "Ctrl+Shift+P".into(),
                "Ctrl+Shift+M".into(),
                "Ctrl+Shift+Right".into(),
                "Ctrl+Shift+Left".into(),
            )
        {
            1
        } else if cur
            == (
                "Alt+Shift+P".into(),
                "Alt+Shift+M".into(),
                "Alt+Shift+Right".into(),
                "Alt+Shift+Left".into(),
            )
        {
            2
        } else if cur
            == (
                "Win+Alt+P".into(),
                "Win+Alt+M".into(),
                "Win+Alt+Right".into(),
                "Win+Alt+Left".into(),
            )
        {
            3
        } else {
            4
        }
    }

    fn apply_hotkey_scheme(&mut self, index: i32) {
        let scheme = match index {
            0 => ("", "", "", ""),
            1 => (
                "Ctrl+Shift+P",
                "Ctrl+Shift+M",
                "Ctrl+Shift+Right",
                "Ctrl+Shift+Left",
            ),
            2 => (
                "Alt+Shift+P",
                "Alt+Shift+M",
                "Alt+Shift+Right",
                "Alt+Shift+Left",
            ),
            3 => (
                "Win+Alt+P",
                "Win+Alt+M",
                "Win+Alt+Right",
                "Win+Alt+Left",
            ),
            _ => return,
        };
        self.settings.behavior.hotkey_pause = scheme.0.into();
        self.settings.behavior.hotkey_mute = scheme.1.into();
        self.settings.behavior.hotkey_next = scheme.2.into();
        self.settings.behavior.hotkey_prev = scheme.3.into();
    }

    fn commit_pause_apps(&mut self) {
        let raw = self
            .control(PAUSE_APPS_EDIT)
            .map(|w| w.text.clone())
            .unwrap_or_default();
        self.settings.behavior.pause_apps = parse_pause_apps_csv(&raw);
        let formatted = format_pause_apps_csv(&self.settings.behavior.pause_apps);
        if let Some(widget) = self.control_mut(PAUSE_APPS_EDIT) {
            widget.text = formatted;
            widget.select_all = false;
        }
        self.set_controls();
        self.enabled();
        self.save();
        if self.running {
            self.job("settings", false);
        }
        self.repaint();
    }

    fn sync_preset_values(&mut self) {
        let selected = self
            .control(PRESET_COMBO)
            .map(|widget| widget.selected)
            .unwrap_or(4);
        if (0..4).contains(&selected) {
            let visual = self.settings.visual;
            let rate = self.settings.rate_milli;
            let fps_cap = self.settings.fps_cap;
            let audio = self.settings.audio.clone();
            let hotkeys = self.settings.behavior.hotkeys;
            let hk_pause = self.settings.behavior.hotkey_pause.clone();
            let hk_mute = self.settings.behavior.hotkey_mute.clone();
            let hk_next = self.settings.behavior.hotkey_next.clone();
            let hk_prev = self.settings.behavior.hotkey_prev.clone();
            let pause_apps = self.settings.behavior.pause_apps.clone();
            let transition_ms = self.settings.behavior.transition_ms;
            let auto_mode = self.settings.behavior.auto_switch_mode.clone();
            let day_path = self.settings.behavior.day_path.clone();
            let day_poster = self.settings.behavior.day_poster.clone();
            let night_path = self.settings.behavior.night_path.clone();
            let night_poster = self.settings.behavior.night_poster.clone();
            let day_hour = self.settings.behavior.day_hour;
            let night_hour = self.settings.behavior.night_hour;
            let name = match selected {
                0 => "balanced",
                1 => "efficiency",
                2 => "quality",
                _ => "always",
            };
            if let Ok(mut preset) = performance_preset(name) {
                preset.visual = visual;
                preset.rate_milli = rate;
                preset.fps_cap = fps_cap;
                preset.audio = audio;
                preset.behavior.hotkeys = hotkeys;
                preset.behavior.hotkey_pause = hk_pause;
                preset.behavior.hotkey_mute = hk_mute;
                preset.behavior.hotkey_next = hk_next;
                preset.behavior.hotkey_prev = hk_prev;
                preset.behavior.pause_apps = pause_apps;
                preset.behavior.transition_ms = transition_ms;
                preset.behavior.auto_switch_mode = auto_mode;
                preset.behavior.day_path = day_path;
                preset.behavior.day_poster = day_poster;
                preset.behavior.night_path = night_path;
                preset.behavior.night_poster = night_poster;
                preset.behavior.day_hour = day_hour;
                preset.behavior.night_hour = night_hour;
                self.settings = preset;
            }
        }
    }

    fn activate(&mut self, id: i32, notification: u32) {
        if id == SPEED_SLIDER
            || id == AUDIO_VOLUME
            || (VISUAL_BRIGHTNESS..=VISUAL_SHARPNESS).contains(&id)
        {
            self.read_controls(false);
            self.set_controls();
            self.live_settings();
            return;
        }
        if id == SLD_TB_DOCK_SCALE
            || id == SLD_TB_HEIGHT
            || id == SLD_TB_ICON_SCALE
            || id == SLD_TB_TRAY_SPACE
            || id == SLD_TB_OVERFLOW_COLS
        {
            if let Some(widget) = self.control(SLD_TB_DOCK_SCALE) {
                self.taskbar.dock_max_scale_pct = widget.value.clamp(110, 155) as u8;
            }
            if let Some(widget) = self.control(SLD_TB_HEIGHT) {
                let v = widget.value.clamp(32, 68);
                self.taskbar.height_px = if v <= 34 { 0 } else { v as u8 };
            }
            if let Some(widget) = self.control(SLD_TB_ICON_SCALE) {
                self.taskbar.icon_scale_pct = widget.value.clamp(75, 140) as u8;
            }
            if let Some(widget) = self.control(SLD_TB_TRAY_SPACE) {
                self.taskbar.tray_icon_spacing = widget.value.clamp(0, 16) as u8;
            }
            if let Some(widget) = self.control(SLD_TB_OVERFLOW_COLS) {
                let v = widget.value.clamp(2, 8);
                self.taskbar.overflow_grid_cols = if v <= 2 { 0 } else { v as u8 };
            }
            self.set_controls();
            self.tb_pending = true;
            unsafe {
                let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 90, None);
            }
            return;
        }
        if id == SLD_TB_OPACITY || id == SLD_TB_RADIUS || id == SLD_TB_RIM {
            self.taskbar.tint_rgb = 0;
            self.taskbar.use_accent_color = false;
            self.taskbar.start_menu_style = "same".into();
            if let Some(widget) = self.control(SLD_TB_OPACITY) {
                self.taskbar.opacity = widget.value.clamp(0, 100) as u8;
            }
            if let Some(widget) = self.control(SLD_TB_RIM) {
                self.taskbar.rim_intensity = widget.value.clamp(0, 100) as u8;
            }
            if let Some(widget) = self.control(SLD_TB_RADIUS) {
                self.taskbar.corner_radius = widget.value.clamp(0, 24) as u16;
            }
            self.set_controls();
            self.tb_pending = true;
            unsafe {
                let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 90, None);
            }
            return;
        }
        if id == SLD_CURSOR_SIZE || id == SLD_CURSOR_TEXT_SIZE {
            if let Some(widget) = self.control(SLD_CURSOR_SIZE) {
                self.cursor.size_px = widget.value.clamp(24, 64) as u16;
            }
            if let Some(widget) = self.control(SLD_CURSOR_TEXT_SIZE) {
                self.cursor.text_size_pct = widget.value.clamp(50, 100) as u8;
            }
            self.set_controls();
            self.cursor_pending = true;
            unsafe {
                let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 140, None);
            }
            return;
        }
        if id == SLD_TOPBAR_OPACITY || id == SLD_TOPBAR_HEIGHT || id == SLD_TOPBAR_DELAY {
            if let Some(widget) = self.control(SLD_TOPBAR_OPACITY) {
                self.top_bar.opacity = widget.value.clamp(0, 100) as u8;
            }
            if let Some(widget) = self.control(SLD_TOPBAR_HEIGHT) {
                self.top_bar.height_px = widget.value.clamp(28, 44) as u16;
            }
            if let Some(widget) = self.control(SLD_TOPBAR_DELAY) {
                self.top_bar.hover_delay_ms = widget.value.clamp(0, 1000) as u16;
            }
            self.set_controls();
            self.top_bar_pending = true;
            unsafe {
                let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 90, None);
            }
            return;
        }
        if id == SLD_SM_OPACITY || id == SLD_SM_RADIUS || id == SLD_SM_FLOAT_GAP {
            if let Some(widget) = self.control(SLD_SM_OPACITY) {
                self.start_menu.opacity = widget.value.clamp(0, 100) as u8;
            }
            if let Some(widget) = self.control(SLD_SM_RADIUS) {
                self.start_menu.corner_radius = widget.value.clamp(0, 28) as u16;
            }
            if let Some(widget) = self.control(SLD_SM_FLOAT_GAP) {
                self.start_menu.float_gap = widget.value.clamp(0, 24) as u16;
            }
            self.set_controls();
            self.sm_pending = true;
            unsafe {
                let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 90, None);
            }
            return;
        }
        if matches!(id, SLD_PNL_OPACITY | SLD_PNL_BLUR | SLD_PNL_RADIUS) {
            if let Some(w) = self.control(SLD_PNL_OPACITY) {
                self.shell_panels.opacity = w.value.clamp(0, 100) as u8;
            }
            if let Some(w) = self.control(SLD_PNL_BLUR) {
                self.shell_panels.blur_amount = w.value.clamp(0, 40) as u8;
            }
            if let Some(w) = self.control(SLD_PNL_RADIUS) {
                self.shell_panels.corner_radius = w.value.clamp(0, 28) as u16;
            }
            self.set_controls();
            self.panels_pending = true;
            unsafe {
                let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 90, None);
            }
            return;
        }
        if id == SLD_EXP_GLASS_OPACITY {
            if let Some(w) = self.control(SLD_EXP_GLASS_OPACITY) {
                self.exp_glass_opacity = w.value.clamp(55, 100) as u8;
            }
            if let Some(sel) = self
                .control(LST_EXP_GLASS_APPS)
                .map(|w| w.selected)
                .filter(|&i| i >= 0)
            {
                if let Some(rule) = self.explorer.custom_glass_apps.get_mut(sel as usize) {
                    rule.opacity_pct = self.exp_glass_opacity;
                    self.explorer_pending = true;
                    unsafe {
                        let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 90, None);
                    }
                }
            }
            self.set_controls();
            return;
        }
        if matches!(id, SLD_EXP_BLUR | SLD_EXP_OPACITY | SLD_EXP_RADIUS) {
            if let Some(w) = self.control(SLD_EXP_BLUR) {
                self.explorer.blur_amount = w.value.clamp(0, 40) as u8;
            }
            if let Some(w) = self.control(SLD_EXP_OPACITY) {
                self.explorer.opacity = w.value.clamp(0, 100) as u8;
            }
            if let Some(w) = self.control(SLD_EXP_RADIUS) {
                self.explorer.corner_radius = w.value.clamp(0, 20) as u16;
            }
            self.set_controls();
            self.explorer_pending = true;
            unsafe {
                let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 90, None);
            }
            return;
        }
        if id == SLD_RADIAL_RADIUS || id == SLD_RADIAL_DWELL {
            if let Some(widget) = self.control(SLD_RADIAL_RADIUS) {
                self.radial.radius_dip = widget.value.clamp(105, 190) as u16;
            }
            if let Some(widget) = self.control(SLD_RADIAL_DWELL) {
                self.radial.dwell_ms = widget.value.clamp(80, 600) as u16;
            }
            self.set_controls();
            self.radial_pending = true;
            unsafe {
                let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 60, None);
            }
            return;
        }
        if id == SLD_WGT_SCALE || id == SLD_WGT_OPACITY {
            if let Some(idx) = self.selected_widget_index() {
                self.wgt_inspect_catalog = false;
                if let Some(widget) = self.control(SLD_WGT_SCALE) {
                    self.widgets.widgets[idx].scale_pct = widget.value.clamp(70, 180) as u16;
                }
                if let Some(widget) = self.control(SLD_WGT_OPACITY) {
                    self.widgets.widgets[idx].opacity_pct = widget.value.clamp(0, 100) as u8;
                }
                self.set_controls();
                self.widgets_pending = true;
                unsafe {
                    let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 60, None);
                }
            }
            return;
        }
        if id == VISUAL_RESET {
            self.settings.visual.values = [0; 5];
            self.set_controls();
            self.live_settings();
            return;
        }
        if id == LIBRARY_LIST && (notification == LBN_SELCHANGE || notification == LBN_DBLCLK) {
            if let Some(index) = self.selected_library() {
                self.select_library(index, notification == LBN_DBLCLK);
            }
            return;
        }
        if id == PLAYLIST_ITEMS || id == RADIAL_ITEMS_LIST {
            self.enabled();
            return;
        }
        if id == LST_EXP_GLASS_APPS {
            if let Some(sel) = self
                .control(LST_EXP_GLASS_APPS)
                .map(|w| w.selected)
                .filter(|&i| i >= 0)
            {
                if let Some(rule) = self.explorer.custom_glass_apps.get(sel as usize).cloned() {
                    self.exp_glass_backdrop = rule.backdrop;
                    self.exp_glass_opacity = rule.opacity_pct;
                    if let Some(e) = self.control_mut(EDT_EXP_GLASS_EXE) {
                        e.text = rule.exe;
                    }
                    self.set_controls();
                }
            }
            self.enabled();
            return;
        }
        if id == LST_WGT_CATALOG {
            if notification == LBN_DBLCLK {
                self.add_selected_catalog_widget();
            } else {
                self.wgt_inspect_catalog = true;
                self.set_controls();
                self.enabled();
            }
            return;
        }
        if id == LST_WGT_ACTIVE {
            self.wgt_inspect_catalog = false;
            self.set_controls();
            self.enabled();
            return;
        }
        if id == SEARCH_BOX {
            self.refresh_library();
            return;
        }
        if notification == CBN_SELCHANGE {
            let index = self.control(id).map(|widget| widget.selected).unwrap_or(-1);
            match id {
                MONITOR_MODE_COMBO => {
                    self.monitor_mode = match index {
                        1 => "duplicate",
                        2 => "span",
                        _ => "per-monitor",
                    }
                    .into();
                    self.save();
                    if self.running {
                        self.job("monitor-mode", false);
                    }
                }
                OUTPUT_COMBO => {
                    let monitor = if index == 0 {
                        PRIMARY_TARGET.to_string()
                    } else if index == 1 {
                        String::new()
                    } else {
                        self.outputs
                            .get((index - 2).max(0) as usize)
                            .map(|mapping| mapping.monitor.clone())
                            .unwrap_or_default()
                    };
                    self.switch_output(&monitor);
                }
                OPTIMIZER_PRESET => {
                    self.optimizer_choice = if index == 0 {
                        "efficient"
                    } else if index == 2 {
                        "quality"
                    } else {
                        "balanced"
                    }
                    .into();
                    self.optimization = Json::Null;
                    self.save();
                    self.set(
                        OPTIMIZATION_INFO,
                        "Preset updated. Click Analyze to estimate size and encoding target.",
                    );
                    self.enabled();
                }
                SORT_COMBO => self.refresh_library(),
                PLAYLIST_COMBO => self.refresh_playlist(),
                PRESET_COMBO => {
                    if (0..4).contains(&index) {
                        self.sync_preset_values();
                        self.set_controls();
                        self.save();
                        if index == 1 {
                            let copy = text(&self.preview, "prepared_path", "");
                            if let Some(prepared) = self.library.find(&copy) {
                                let fps = number(&self.library.entries[prepared], "fps");
                                if fps > 0.0
                                    && fps <= 30.0
                                    && self.library.fresh(&self.library.entries[prepared])
                                {
                                    self.select_library(prepared, false);
                                }
                            }
                        }
                        self.job("settings", false);
                        if self.settings.behavior.adaptive_mode == "quality" {
                            if let Some(original) =
                                original_of_automatic_copy(&self.library.entries, &self.path)
                            {
                                if self.library.fresh(&self.library.entries[original]) {
                                    self.select_library(original, self.running);
                                }
                            }
                        }
                    }
                }
                FULLSCREEN_COMBO | FOCUS_COMBO | COVERED_COMBO | POWER_COMBO => {
                    self.read_controls(true);
                    if let Some(widget) = self.control_mut(PRESET_COMBO) {
                        widget.selected = 4;
                    }
                    self.job("settings", false);
                }
                HOTKEY_SCHEME_COMBO if (0..=3).contains(&index) => {
                    self.apply_hotkey_scheme(index);
                    self.set_controls();
                    self.save();
                    if self.running {
                        self.job("settings", false);
                    }
                }
                AUTO_SWITCH_MODE => {
                    self.settings.behavior.auto_switch_mode = match index {
                        1 => "theme",
                        2 => "schedule",
                        _ => "off",
                    }
                    .into();
                    self.set_controls();
                    self.save();
                    if self.running {
                        self.job("settings", false);
                    }
                }
                AUTO_SWITCH_HOURS if (0..24).contains(&index) => {
                    self.settings.behavior.day_hour = index as u8;
                    self.set_controls();
                    self.save();
                    if self.running {
                        self.job("settings", false);
                    }
                }
                AUTO_SWITCH_NIGHT_HOUR if (0..24).contains(&index) => {
                    self.settings.behavior.night_hour = index as u8;
                    self.set_controls();
                    self.save();
                    if self.running {
                        self.job("settings", false);
                    }
                }
                CMB_RADIAL_ANIM => {
                    self.radial.anim_speed = match index {
                        0 => "instant",
                        2 => "smooth",
                        3 => "cinematic",
                        _ => "snappy",
                    }
                    .into();
                    self.save_radial();
                    self.set_controls();
                    self.job("radial-config", false);
                }
                CMB_HUD_CPU_UNIT => {
                    if let Some(&(u, _)) = CPU_UNITS.get(index as usize) {
                        self.taskbar_hud.cpu_unit = u.into();
                        self.save_taskbar_hud();
                        self.set_controls();
                        self.job("taskbar-hud-config", false);
                    }
                }
                CMB_HUD_RAM_UNIT => {
                    if let Some(&(u, _)) = RAM_UNITS.get(index as usize) {
                        self.taskbar_hud.ram_unit = u.into();
                        self.save_taskbar_hud();
                        self.set_controls();
                        self.job("taskbar-hud-config", false);
                    }
                }
                CMB_HUD_GPU_UNIT => {
                    if let Some(&(u, _)) = GPU_UNITS.get(index as usize) {
                        self.taskbar_hud.gpu_unit = u.into();
                        self.save_taskbar_hud();
                        self.set_controls();
                        self.job("taskbar-hud-config", false);
                    }
                }
                CMB_HUD_NET_UNIT => {
                    if let Some(&(u, _)) = NET_UNITS.get(index as usize) {
                        self.taskbar_hud.net_unit = u.into();
                        self.save_taskbar_hud();
                        self.set_controls();
                        self.job("taskbar-hud-config", false);
                    }
                }
                CMB_HUD_SSD_UNIT => {
                    if let Some(&(u, _)) = SSD_UNITS.get(index as usize) {
                        self.taskbar_hud.ssd_unit = u.into();
                        self.save_taskbar_hud();
                        self.set_controls();
                        self.enabled();
                        self.job("taskbar-hud-config", false);
                    }
                }
                CMB_HUD_SSD_DRIVE => {
                    if let Some(drv) = self.hud_drive_choices.get(index as usize) {
                        self.taskbar_hud.ssd_drive = drv.clone();
                        self.save_taskbar_hud();
                        self.set_controls();
                        self.job("taskbar-hud-config", false);
                    }
                }
                CMB_WGT_TEXT_MODE => {
                    if let Some(&(mode, _)) = WIDGET_TEXT_MODES.get(index as usize) {
                        if let Some(idx) = self.selected_widget_index() {
                            self.wgt_inspect_catalog = false;
                            self.widgets.widgets[idx].text_mode = mode.into();
                            self.save_widgets();
                            self.set_controls();
                            if self.widgets.any_active() {
                                self.job("widgets-config", false);
                            }
                        }
                    }
                }
                CMB_WGT_VISIBILITY => {
                    if let Some(&(vis, _)) = WIDGET_VISIBILITY_RULES.get(index as usize) {
                        if let Some(idx) = self.selected_widget_index() {
                            self.wgt_inspect_catalog = false;
                            self.widgets.widgets[idx].visibility = vis.into();
                            self.save_widgets();
                            self.set_controls();
                            if self.widgets.any_active() {
                                self.job("widgets-config", false);
                            }
                        }
                    }
                }
                CMB_LS_IDLE => {
                    if let Some(&(mins, _)) = LOCK_IDLE_OPTIONS.get(index as usize) {
                        self.lock_screen.idle_minutes = mins;
                        self.save_lock_screen();
                        self.set_controls();
                        self.job("lock-screen-config", false);
                    }
                }
                CMB_LS_CLOCK_STYLE => {
                    if let Some(&(st, _)) = LOCK_CLOCK_STYLES.get(index as usize) {
                        self.lock_screen.clock_style = st.into();
                        self.save_lock_screen();
                        self.set_controls();
                        self.job("lock-screen-config", false);
                    }
                }
                CMB_LS_SURFACE => {
                    if let Some(&(sf, _)) = LOCK_WIDGET_SURFACES.get(index as usize) {
                        self.lock_screen.widget_surface = sf.into();
                        self.save_lock_screen();
                        self.set_controls();
                        self.job("lock-screen-config", false);
                    }
                }
                CMB_PLAYLIST_MODE => {
                    if let Some(&(mode, _)) = PLAYLIST_ROTATION_MODES.get(index as usize) {
                        let chosen_id = self
                            .selected_playlist()
                            .map(|p| p.id.clone())
                            .unwrap_or_default();
                        if let Some(pl) = self.selected_playlist_mut() {
                            pl.rotation_mode = mode.into();
                            if matches!(mode, "interval" | "both") && pl.seconds == 0 {
                                pl.seconds = 3600;
                            }
                        }
                        self.save_playlists();
                        self.refresh_playlists(&chosen_id);
                    }
                }
                CMB_WGT_SNAP if index > 0 => {
                    if let Some(&(preset, _)) = WIDGET_SNAP_PRESETS.get(index as usize) {
                        if let Some(idx) = self.selected_widget_index() {
                            self.wgt_inspect_catalog = false;
                            let (wl, wt, ww, wh) = self.primary_work_area_dip();
                            let (sw, sh) = self.widgets.widgets[idx].scaled_size();
                            let (nx, ny) = snap_position(
                                preset,
                                i32::from(sw),
                                i32::from(sh),
                                wl,
                                wt,
                                ww,
                                wh,
                            );
                            self.widgets.widgets[idx].x = nx;
                            self.widgets.widgets[idx].y = ny;
                            self.save_widgets();
                            self.set_controls();
                            if self.widgets.any_active() {
                                self.job("widgets-config", false);
                            }
                        }
                    }
                }
                _ => {}
            }
            self.repaint();
            return;
        }
        if notification == BN_CLICKED || notification == 0 {
            if (TAB_WALLPAPER..=TAB_WIDGETS).contains(&id) {
                if self.recording_radial_trigger {
                    self.stop_radial_recording(true);
                }
                if self.recording_top_bar_hotkey {
                    self.stop_top_bar_hotkey_recording(true);
                }
                self.page = id - TAB_WALLPAPER;
                self.place();
                if self.page == layout::PAGE_PREFERENCES && !self.busy {
                    self.job("startup-query", false);
                }
                return;
            }
            if id == INSPECTOR_PLAYBACK || id == INSPECTOR_ADJUST {
                self.inspector_tab = id - INSPECTOR_PLAYBACK;
                self.place();
                return;
            }
            if id == BTN_PREFS_TAB_GENERAL
                || id == BTN_PREFS_TAB_AUTOMATION
                || id == BTN_PREFS_TAB_ABOUT
            {
                self.prefs_tab = if id == BTN_PREFS_TAB_AUTOMATION {
                    PREFS_TAB_AUTOMATION
                } else if id == BTN_PREFS_TAB_ABOUT {
                    PREFS_TAB_ABOUT
                } else {
                    PREFS_TAB_GENERAL
                };
                self.place();
                self.repaint();
                return;
            }
            if id == BTN_PREF_PROF_ADAPTIVE
                || id == BTN_PREF_PROF_ECO
                || id == BTN_PREF_PROF_CINEMA
            {
                let idx = if id == BTN_PREF_PROF_ECO {
                    1
                } else if id == BTN_PREF_PROF_CINEMA {
                    2
                } else {
                    0
                };
                if let Some(combo) = self.control_mut(PRESET_COMBO) {
                    combo.selected = idx;
                }
                self.sync_preset_values();
                self.set_controls();
                self.save();
                if self.running {
                    self.job("settings", false);
                }
                self.repaint();
                return;
            }
            if id == BTN_STUDIO_THEME_DARK || id == BTN_STUDIO_THEME_LIGHT {
                let want_light = id == BTN_STUDIO_THEME_LIGHT;
                if self.light_theme != want_light {
                    self.light_theme = want_light;
                    self.canvas.set_light_ui(self.light_theme);
                    self.apply_dark_chrome();
                    self.save();
                    self.repaint();
                }
                return;
            }
            if id == BTN_TOPBAR_PREVIEW_MODE {
                self.top_bar_preview_expanded = !self.top_bar_preview_expanded;
                self.set_controls();
                self.repaint();
                return;
            }
            if id == BTN_LS_SOURCE_CURRENT {
                self.lock_screen.sync_source = "current".into();
                self.ls_custom_preview = None;
                self.save_lock_screen();
                self.set_controls();
                self.job("lock-screen-config", false);
                self.repaint();
                return;
            }
            if id == BTN_LS_CHOOSE_WALLPAPER {
                self.choose_lock_screen_wallpaper();
                return;
            }
            if id == BTN_DESKTOP_TAB_TB
                || id == BTN_DESKTOP_TAB_TOP_BAR
                || id == BTN_DESKTOP_TAB_CURSORS
                || id == BTN_DESKTOP_TAB_LOCK_SCREEN
                || id == BTN_DESKTOP_TAB_STATS
                || id == BTN_DESKTOP_TAB_SM
                || id == BTN_DESKTOP_TAB_PANELS
                || id == BTN_DESKTOP_TAB_EXPLORER
                || id == BTN_DESKTOP_TAB_WHEEL
            {
                if self.recording_top_bar_hotkey {
                    self.stop_top_bar_hotkey_recording(true);
                }
                self.desktop_tab = if id == BTN_DESKTOP_TAB_SM {
                    DESKTOP_TAB_START_MENU
                } else if id == BTN_DESKTOP_TAB_PANELS {
                    DESKTOP_TAB_SHELL_PANELS
                } else if id == BTN_DESKTOP_TAB_EXPLORER {
                    DESKTOP_TAB_EXPLORER
                } else if id == BTN_DESKTOP_TAB_TOP_BAR {
                    DESKTOP_TAB_TOP_BAR
                } else if id == BTN_DESKTOP_TAB_CURSORS {
                    DESKTOP_TAB_CURSORS
                } else if id == BTN_DESKTOP_TAB_LOCK_SCREEN {
                    DESKTOP_TAB_LOCK_SCREEN
                } else if id == BTN_DESKTOP_TAB_STATS {
                    DESKTOP_TAB_STATS
                } else if id == BTN_DESKTOP_TAB_WHEEL {
                    DESKTOP_TAB_WHEEL
                } else {
                    DESKTOP_TAB_TASKBAR
                };
                self.place();
                self.repaint();
                return;
            }
            if id == SPEED_RESET {
                self.settings.rate_milli = 1000;
                if let Some(slider) = self.control_mut(SPEED_SLIDER) {
                    slider.value = 1000;
                }
                self.set_controls();
                self.save();
                self.live_settings();
                self.enabled();
                return;
            }
            if self.product_action(id, notification) {
                return;
            }
        }
        if id == BROWSE {
            self.choose();
        } else if id == BTN_IMPORT_FOLDER {
            self.choose_import_folder();
        } else if id == APPLY {
            if let Some(blocked) = self.position_blocked_text() {
                let message = format!(
                    "Windows wallpaper is set to 'Span', which blocks per-display wallpapers.\n\nSet the fit to 'Fill' and continue?\n\n{blocked}"
                );
                let title = to_wide("Lite Wallpaper");
                let message = to_wide(&message);
                let answer = unsafe {
                    MessageBoxW(
                        Some(self.window),
                        PCWSTR(message.as_ptr()),
                        PCWSTR(title.as_ptr()),
                        MB_YESNO | MB_ICONWARNING,
                    )
                };
                if answer == IDYES {
                    self.fix_fit_pending = true;
                }
            }
            self.save();
            self.job("apply", false);
        } else if id == PAUSE_BUTTON {
            self.job(if self.paused_now { "resume" } else { "pause" }, false);
        } else if id == STOP_BUTTON {
            self.job("restore", false);
        } else if id == REMOVE_ITEM {
            if let Some(index) = self.selected_library() {
                let selected = self.library.find(&self.path) == Some(index);
                self.library.remove(index);
                if selected {
                    self.path.clear();
                    self.preview = Json::Null;
                    self.preview_bitmap = None;
                    self.thumbnail = None;
                    self.save();
                }
                self.refresh_library();
                self.enabled();
            }
        }
        self.repaint();
    }

    fn pointer(&mut self, message: u32, x: f32, y: f32) {
        if self.welcome_modal_open {
            if self.welcome_unlock_ready() {
                self.dismiss_welcome_modal();
                return;
            }
            let hit = render::welcome_modal_hit(x, y, self.scene.width, self.scene.height);
            if message == WM_MOUSEMOVE {
                let hover = if hit == 1 || hit == 2 { hit } else { 0 };
                if self.welcome_modal_hover != hover {
                    self.welcome_modal_hover = hover;
                    self.repaint();
                }
            } else if message == WM_LBUTTONDOWN || message == WM_LBUTTONDBLCLK {
                if hit == 1 || hit == 2 {
                    self.welcome_modal_pressed = hit;
                    unsafe {
                        SetCapture(self.window);
                    }
                } else {
                    self.welcome_modal_pressed = 0;
                }
                self.repaint();
            } else if message == WM_LBUTTONUP {
                unsafe {
                    let _ = ReleaseCapture();
                }
                let pressed = std::mem::take(&mut self.welcome_modal_pressed);
                if pressed == 1 && hit == 1 {
                    self.trigger_welcome_subscribe();
                } else if pressed == 2 && hit == 2 {
                    self.open_external(DISCORD_COMMUNITY_LINK.url);
                    self.repaint();
                } else {
                    self.repaint();
                }
            }
            return;
        }
        if self.web_url_modal_open {
            let hit = render::web_url_modal_hit(x, y, self.scene.width, self.scene.height);
            if message == WM_MOUSEMOVE {
                let hover = hit.max(0);
                if self.web_url_hover != hover {
                    self.web_url_hover = hover;
                    self.repaint();
                }
            } else if message == WM_LBUTTONDOWN || message == WM_LBUTTONDBLCLK {
                self.web_url_pressed = hit.max(0);
                if (1..=5).contains(&hit) {
                    unsafe { SetCapture(self.window); }
                }
                self.repaint();
            } else if message == WM_LBUTTONUP {
                unsafe { let _ = ReleaseCapture(); }
                let pressed = std::mem::take(&mut self.web_url_pressed);
                if pressed == hit {
                    match hit {
                        1 => self.submit_web_url_modal(true),
                        2 => self.submit_web_url_modal(false),
                        3 => {
                            if let Some(clip) = clipboard_text(self.window) {
                                self.web_url_input = clean_pasted_text(&clip, 1024).trim().to_string();
                                self.trigger_web_modal_preview();
                                self.repaint();
                            }
                        }
                        4 => self.choose_local_html_for_modal(),
                        5 | -1 => {
                            self.web_url_modal_open = false;
                            self.repaint();
                        }
                        _ => {}
                    }
                } else {
                    self.repaint();
                }
            }
            return;
        }
        if self.setup_modal_open {
            let hit = render::setup_modal_hit(x, y, self.scene.width, self.scene.height);
            let is_win11 = litewall_win::session::windows_build() >= 22000;
            if message == WM_MOUSEMOVE {
                let hover = hit.max(0);
                if self.setup_modal_hover != hover {
                    self.setup_modal_hover = hover;
                    self.repaint();
                }
            } else if message == WM_LBUTTONDOWN || message == WM_LBUTTONDBLCLK {
                self.setup_modal_pressed = hit.max(0);
                if (1..=4).contains(&hit) {
                    unsafe {
                        SetCapture(self.window);
                    }
                }
                self.repaint();
            } else if message == WM_LBUTTONUP {
                unsafe {
                    let _ = ReleaseCapture();
                }
                let pressed = std::mem::take(&mut self.setup_modal_pressed);
                if pressed == hit {
                    match hit {
                        1 => self.setup_draft.apply_taskbar = !self.setup_draft.apply_taskbar,
                        2 if is_win11 => {
                            self.setup_draft.apply_start_menu = !self.setup_draft.apply_start_menu
                        }
                        3 => {
                            self.setup_draft.auto_optimize_wallpapers =
                                !self.setup_draft.auto_optimize_wallpapers
                        }
                        4 => {
                            self.apply_setup_recommendations();
                            return;
                        }
                        _ => {}
                    }
                }
                self.repaint();
            }
            return;
        }
        if self.update_modal_open {
            let has_installer = self
                .available_update
                .as_ref()
                .is_some_and(|i| !i.installer_url.is_empty());
            let busy = matches!(
                self.update_install_state,
                render::UpdateInstallState::Downloading { .. }
                    | render::UpdateInstallState::Verifying
                    | render::UpdateInstallState::Launching
            );
            let hit = render::update_modal_hit_for(
                x,
                y,
                self.scene.width,
                self.scene.height,
                has_installer,
            );
            if message == WM_MOUSEMOVE {
                let hover = hit.max(0);
                if self.update_modal_hover != hover {
                    self.update_modal_hover = hover;
                    self.repaint();
                }
            } else if message == WM_LBUTTONDOWN {
                if hit == -1 {
                    if !busy {
                        self.update_modal_open = false;
                        self.update_modal_hover = 0;
                        self.update_modal_pressed = 0;
                    }
                } else {
                    self.update_modal_pressed = hit;
                }
                self.repaint();
            } else if message == WM_LBUTTONUP {
                let pressed = std::mem::take(&mut self.update_modal_pressed);
                if pressed != 0 && pressed == hit {
                    match pressed {
                        1 if has_installer && !busy => {
                            self.start_update_download();
                        }
                        2 => {
                            if let Some(info) = self.available_update.clone() {
                                self.open_external(&litewall_core::updates::release_page_url(
                                    &info.url,
                                    &info.version,
                                ));
                            }
                            if !busy {
                                self.update_modal_open = false;
                                self.update_modal_hover = 0;
                            }
                        }
                        3 if !busy => {
                            self.update_modal_open = false;
                            self.update_modal_hover = 0;
                        }
                        _ => {}
                    }
                }
                self.repaint();
            }
            return;
        }
        if self.guide_modal_open {
            let hit = render::guide_modal_hit(x, y, self.scene.width, self.scene.height);
            if message == WM_MOUSEMOVE {
                let hover = hit.max(0);
                if self.guide_modal_hover != hover {
                    self.guide_modal_hover = hover;
                    self.repaint();
                }
            } else if message == WM_LBUTTONDOWN || message == WM_LBUTTONDBLCLK {
                if hit == -1 {
                    self.guide_modal_open = false;
                    self.guide_modal_hover = 0;
                    self.guide_modal_pressed = 0;
                    self.sync_anim_timer();
                } else {
                    self.guide_modal_pressed = hit;
                }
                self.repaint();
            } else if message == WM_LBUTTONUP {
                let pressed = std::mem::take(&mut self.guide_modal_pressed);
                if pressed != 0 && pressed == hit {
                    match pressed {
                        1..=5 => self.guide_modal_tab = pressed - 1,
                        11 => self.guide_modal_tab = (self.guide_modal_tab + 4) % 5,
                        12 => self.guide_modal_tab = (self.guide_modal_tab + 1) % 5,
                        10 | 13 => {
                            self.guide_modal_open = false;
                            self.guide_modal_hover = 0;
                            self.sync_anim_timer();
                        }
                        _ => {}
                    }
                }
                self.repaint();
            }
            return;
        }
        if message == WM_MOUSEMOVE {
            if self.popup != 0 && self.popup_rect.contains(x, y) {
                if let Some(widget) = self.control(self.popup) {
                    let item = self.popup_top + ((y - self.popup_rect.y - 4.0) / 34.0) as i32;
                    if item >= 0 && item < widget.items.len() as i32 && item != self.popup_selected
                    {
                        self.popup_selected = item;
                        self.repaint();
                    }
                }
                return;
            }
            let id = self.hit(x, y);
            let mut row = -1;
            if id == LIBRARY_LIST
                || id == PLAYLIST_ITEMS
                || id == RADIAL_ITEMS_LIST
                || id == LST_WGT_CATALOG
                || id == LST_WGT_ACTIVE
            {
                if let Some(widget) = self.control(id) {
                    let rect = self.screen_rect(widget);
                    let row_height = list_row_height(id);
                    let candidate = widget.top + ((y - rect.y) / row_height) as i32;
                    if candidate >= 0 && candidate < widget.items.len() as i32 {
                        row = candidate;
                    }
                }
            }
            if self.hovered != id || self.hovered_item != row {
                self.hovered = id;
                self.hovered_item = row;
                self.repaint();
            }
            if self.pressed != 0 {
                if let Some(widget) = self.control(self.pressed).cloned() {
                    if widget.kind == Kind::Slider {
                        let rect = self.screen_rect(&widget);
                        let t = ((x - rect.x - 8.0) / (rect.w - 16.0)).clamp(0.0, 1.0);
                        let step = if widget.id == SPEED_SLIDER { 10 } else { 1 };
                        let value = if widget.id == SPEED_SLIDER {
                            litewall_core::speed::speed_from_fraction(t as f64)
                        } else {
                            widget.low
                                + ((widget.high - widget.low) as f32 * t / step as f32).round()
                                    as i32
                                    * step
                        };
                        if let Some(slider) = self.control_mut(widget.id) {
                            if slider.value != value {
                                slider.value = value;
                                self.activate(widget.id, 0);
                                self.repaint();
                            }
                        }
                    }
                }
            }
            if self.drag_pane != 0 {
                let viewport = if self.drag_pane == 1 {
                    self.scene.center
                } else {
                    self.scene.right
                };
                let total = if self.drag_pane == 1 {
                    self.scene.center_height
                } else {
                    self.scene.right_height
                };
                let thumb = (24.0f32).max(viewport.h * viewport.h / total);
                let offset = self.drag_offset
                    + (y - self.drag_start) * (total - viewport.h) / (viewport.h - thumb);
                if self.drag_pane == 1 {
                    self.center_scroll[self.page as usize] = offset as i32;
                } else {
                    self.right_scroll[self.page as usize] = offset as i32;
                }
                self.scroll_panes();
            }
            return;
        }
        if message == WM_LBUTTONDOWN {
            unsafe {
                let _ = SetFocus(Some(self.window));
            }
            if self.popup != 0 {
                if self.popup_rect.contains(x, y) {
                    let id = self.popup;
                    let item = self.popup_top + ((y - self.popup_rect.y - 4.0) / 34.0) as i32;
                    let count = self
                        .control(id)
                        .map(|widget| widget.items.len() as i32)
                        .unwrap_or(0);
                    self.popup = 0;
                    if item >= 0 && item < count {
                        if let Some(widget) = self.control_mut(id) {
                            widget.selected = item;
                        }
                        self.activate(id, CBN_SELCHANGE);
                    }
                    self.repaint();
                    return;
                }
                self.popup = 0;
                self.repaint();
            }
            for pane in 1..=2 {
                let viewport = if pane == 1 {
                    self.scene.center
                } else {
                    self.scene.right
                };
                let total = if pane == 1 {
                    self.scene.center_height
                } else {
                    self.scene.right_height
                };
                if total > viewport.h
                    && Rect::new(viewport.right() - 10.0, viewport.y, 10.0, viewport.h)
                        .contains(x, y)
                {
                    self.drag_pane = pane;
                    self.drag_start = y;
                    self.drag_offset = if pane == 1 {
                        self.center_scroll[self.page as usize] as f32
                    } else {
                        self.right_scroll[self.page as usize] as f32
                    };
                    unsafe {
                        SetCapture(self.window);
                    }
                    return;
                }
            }
            let id = self.hit(x, y);
            let Some(widget) = self.control(id).cloned() else {
                return;
            };
            if !widget.enabled {
                return;
            }
            if self.focused != id {
                self.edit_commit(self.focused);
            }
            let focus_changed = self.focused != id;
            self.focused = id;
            if focus_changed {
                self.focus_visible();
                self.notify_accessibility_focus();
            }
            if widget.kind == Kind::Combo {
                self.popup = id;
                self.popup_selected = widget.selected.max(0);
                self.popup_top = (self.popup_selected - 3).max(0);
                self.popup_layout();
                self.repaint();
                return;
            }
            if widget.kind == Kind::List {
                let rect = self.screen_rect(&widget);
                let row_height = list_row_height(id);
                let row = widget.top + ((y - rect.y) / row_height) as i32;
                if row >= 0 && row < widget.items.len() as i32 {
                    if let Some(list) = self.control_mut(id) {
                        list.selected = row;
                    }
                    self.activate(id, LBN_SELCHANGE);
                }
                self.repaint();
                return;
            }
            if widget.kind == Kind::Edit {
                if let Some(edit) = self.control_mut(id) {
                    edit.select_all = true;
                }
                self.repaint();
                return;
            }
            self.pressed = id;
            unsafe {
                SetCapture(self.window);
            }
            if widget.kind == Kind::Slider {
                self.pointer(WM_MOUSEMOVE, x, y);
            }
            self.repaint();
            return;
        }
        if message == WM_LBUTTONUP {
            let id = std::mem::take(&mut self.pressed);
            self.drag_pane = 0;
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(widget) = self.control(id).cloned() {
                if widget.enabled && widget.kind == Kind::Button && self.hit(x, y) == id {
                    self.activate(id, BN_CLICKED);
                }
            }
            self.repaint();
            return;
        }
        if message == WM_LBUTTONDBLCLK {
            let hit_id = self.hit(x, y);
            if hit_id == LIBRARY_LIST {
                self.activate(LIBRARY_LIST, LBN_DBLCLK);
            } else if hit_id == LST_WGT_CATALOG {
                self.activate(LST_WGT_CATALOG, LBN_DBLCLK);
            }
        }
    }

    fn key(&mut self, key: u32) {
        if self.welcome_modal_open {
            if self.welcome_unlock_ready() {
                self.dismiss_welcome_modal();
            }
            return;
        }
        if self.web_url_modal_open {
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            if key == VK_ESCAPE.0 as u32 {
                self.web_url_modal_open = false;
                self.repaint();
            } else if key == VK_RETURN.0 as u32 {
                self.submit_web_url_modal(true);
            } else if key == 0x08u32 {
                self.web_url_input.pop();
                self.trigger_web_modal_preview();
                self.repaint();
            } else if ctrl && (key == b'V' as u32 || key == b'v' as u32) {
                if let Some(clip) = clipboard_text(self.window) {
                    self.web_url_input = clean_pasted_text(&clip, 1024).trim().to_string();
                    self.trigger_web_modal_preview();
                    self.repaint();
                }
            } else if ctrl && (key == b'A' as u32 || key == b'a' as u32) {
                self.web_url_input.clear();
                self.trigger_web_modal_preview();
                self.repaint();
            }
            return;
        }
        if self.setup_modal_open {
            if key == VK_RETURN.0 as u32 {
                self.apply_setup_recommendations();
            }
            return;
        }
        if self.update_modal_open {
            let busy = matches!(
                self.update_install_state,
                render::UpdateInstallState::Downloading { .. }
                    | render::UpdateInstallState::Verifying
                    | render::UpdateInstallState::Launching
            );
            if key == VK_ESCAPE.0 as u32 && !busy {
                self.update_modal_open = false;
                self.update_modal_hover = 0;
                self.update_modal_pressed = 0;
                self.repaint();
            } else if key == VK_RETURN.0 as u32 && !busy {
                if let Some(info) = self.available_update.clone() {
                    if !info.installer_url.is_empty() {
                        self.start_update_download();
                    } else {
                        self.open_external(&litewall_core::updates::release_page_url(
                            &info.url,
                            &info.version,
                        ));
                        self.update_modal_open = false;
                        self.update_modal_hover = 0;
                        self.update_modal_pressed = 0;
                    }
                }
                self.repaint();
            }
            return;
        }
        if self.guide_modal_open {
            if key == VK_ESCAPE.0 as u32 || key == VK_RETURN.0 as u32 {
                self.guide_modal_open = false;
                self.guide_modal_hover = 0;
                self.guide_modal_pressed = 0;
                self.sync_anim_timer();
                self.repaint();
            } else if key == VK_LEFT.0 as u32 {
                self.guide_modal_tab = (self.guide_modal_tab + 4) % 5;
                self.repaint();
            } else if key == VK_RIGHT.0 as u32 {
                self.guide_modal_tab = (self.guide_modal_tab + 1) % 5;
                self.repaint();
            }
            return;
        }
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        if key == VK_ESCAPE.0 as u32 {
            if self.popup != 0 {
                self.popup = 0;
                self.repaint();
            } else if self
                .control(self.focused)
                .is_some_and(|widget| widget.kind == Kind::Edit)
            {
                if self.focused == SPEED_VALUE {
                    self.set_controls();
                }
                if let Some(edit) = self.control_mut(self.focused) {
                    edit.select_all = false;
                }
                self.pending_high_surrogate = None;
                self.repaint();
            }
            return;
        }
        if self.popup != 0 {
            let Some(widget) = self.control(self.popup).cloned() else {
                return;
            };
            let len = widget.items.len() as i32;
            if key == VK_UP.0 as u32
                || key == VK_DOWN.0 as u32
                || key == VK_HOME.0 as u32
                || key == VK_END.0 as u32
            {
                self.popup_selected = if key == VK_HOME.0 as u32 {
                    0
                } else if key == VK_END.0 as u32 {
                    len - 1
                } else {
                    (self.popup_selected + if key == VK_UP.0 as u32 { -1 } else { 1 })
                        .clamp(0, (len - 1).max(0))
                };
                if self.popup_selected < self.popup_top {
                    self.popup_top = self.popup_selected;
                }
                if self.popup_selected >= self.popup_top + 8 {
                    self.popup_top = self.popup_selected - 7;
                }
                self.popup_layout();
                self.repaint();
            }
            if key == VK_RETURN.0 as u32 || key == VK_SPACE.0 as u32 {
                let id = self.popup;
                let chosen = self.popup_selected;
                self.popup = 0;
                if let Some(widget) = self.control_mut(id) {
                    widget.selected = chosen;
                }
                self.activate(id, CBN_SELCHANGE);
                self.repaint();
            }
            return;
        }
        if key == VK_TAB.0 as u32 {
            self.edit_commit(self.focused);
            let mut order = Vec::new();
            for placement in &self.scene.controls {
                if let Some(widget) = self.control(placement.id) {
                    if widget.visible && widget.enabled && widget.kind != Kind::Label {
                        order.push(widget.id);
                    }
                }
            }
            if order.is_empty() {
                return;
            }
            let position = order.iter().position(|id| *id == self.focused);
            let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            let next = match position {
                None => 0,
                Some(index) => {
                    (index as i32 + if shift { -1 } else { 1 } + order.len() as i32) as usize
                        % order.len()
                }
            };
            self.focused = order[next];
            self.focus_visible();
            self.notify_accessibility_focus();
            return;
        }
        let Some(widget) = self.control(self.focused).cloned() else {
            return;
        };
        if !widget.enabled {
            return;
        }
        if widget.kind == Kind::Edit {
            if ctrl && key == b'A' as u32 {
                if let Some(edit) = self.control_mut(widget.id) {
                    edit.select_all = true;
                }
                self.repaint();
            }
            if ctrl && key == b'C' as u32 {
                set_clipboard_text(self.window, &widget.text);
            }
            if ctrl && key == b'V' as u32 {
                if let Some(raw) = clipboard_text(self.window) {
                    let pasted = clean_pasted_text(&raw, widget.limit);
                    let mut text = widget.text.clone();
                    if widget.select_all {
                        text.clear();
                    }
                    text.push_str(&pasted);
                    if let Some(edit) = self.control_mut(widget.id) {
                        edit.text = text;
                        edit.select_all = false;
                    }
                    if widget.id == SEARCH_BOX {
                        self.refresh_library();
                    }
                    self.repaint();
                }
            }
            if key == VK_RETURN.0 as u32 {
                self.edit_commit(widget.id);
            }
            if key == VK_DELETE.0 as u32 {
                if let Some(edit) = self.control_mut(widget.id) {
                    edit.text.clear();
                }
                if widget.id == SEARCH_BOX {
                    self.refresh_library();
                }
                self.repaint();
            }
            return;
        }
        if widget.kind == Kind::List && (key == VK_UP.0 as u32 || key == VK_DOWN.0 as u32) {
            if let Some(list) = self.control_mut(widget.id) {
                list.selected = (list.selected + if key == VK_UP.0 as u32 { -1 } else { 1 })
                    .clamp(0, (list.items.len() as i32 - 1).max(0));
                let rows = ((list.rect.h / list_row_height(widget.id)) as i32).max(1);
                if list.selected < list.top {
                    list.top = list.selected;
                }
                if list.selected >= list.top + rows {
                    list.top = list.selected - rows + 1;
                }
            }
            self.activate(widget.id, LBN_SELCHANGE);
            self.repaint();
            return;
        }
        if widget.kind == Kind::Slider
            && [
                VK_LEFT.0 as u32,
                VK_RIGHT.0 as u32,
                VK_HOME.0 as u32,
                VK_END.0 as u32,
            ]
            .contains(&key)
        {
            if let Some(slider) = self.control_mut(widget.id) {
                slider.value = if key == VK_HOME.0 as u32 {
                    slider.low
                } else if key == VK_END.0 as u32 {
                    slider.high
                } else {
                    (slider.value
                        + if key == VK_LEFT.0 as u32 { -1 } else { 1 }
                            * if slider.id == SPEED_SLIDER { 10 } else { 1 })
                    .clamp(slider.low, slider.high)
                };
            }
            self.activate(widget.id, 0);
            self.repaint();
            return;
        }
        if key == VK_SPACE.0 as u32
            || key == VK_RETURN.0 as u32
            || (widget.kind == Kind::Combo && key == VK_DOWN.0 as u32)
        {
            if widget.kind == Kind::Combo {
                self.popup = widget.id;
                self.popup_selected = widget.selected.max(0);
                self.popup_top = (self.popup_selected - 3).max(0);
                self.popup_layout();
            } else {
                self.activate(
                    widget.id,
                    if widget.kind == Kind::List {
                        LBN_DBLCLK
                    } else {
                        BN_CLICKED
                    },
                );
            }
            self.repaint();
        }
    }

    fn character(&mut self, unit: u16) {
        let Some(widget) = self.control(self.focused).cloned() else {
            return;
        };
        if !widget.enabled || widget.kind != Kind::Edit {
            return;
        }
        if unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 {
            return;
        }
        let mut text = widget.text.clone();
        if unit == 0x8 {
            self.pending_high_surrogate = None;
            if widget.select_all {
                text.clear();
            } else {
                text.pop();
            }
        } else if let Some(ch) = decode_char(unit, &mut self.pending_high_surrogate) {
            if ch < ' ' {
                return;
            }
            if widget.select_all {
                text.clear();
            }
            if utf16_len(&text) + ch.len_utf16() > widget.limit {
                return;
            }
            text.push(ch);
        } else {
            return;
        }
        if let Some(edit) = self.control_mut(widget.id) {
            edit.text = text;
            edit.select_all = false;
        }
        if widget.id == SEARCH_BOX {
            self.refresh_library();
        }
        self.repaint();
    }

    fn wheel(&mut self, w: WPARAM, l: LPARAM) {
        if self.welcome_modal_open || self.setup_modal_open || self.update_modal_open {
            return;
        }
        let mut point = POINT {
            x: lo_word(l),
            y: hi_word(l),
        };
        unsafe {
            let _ = ScreenToClient(self.window, &mut point);
        }
        let x = point.x as f32 * 96.0 / self.dpi as f32;
        let y = point.y as f32 * 96.0 / self.dpi as f32;
        let raw = ((w.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
        let mut delta = raw / WHEEL_DELTA as i32;
        if delta == 0 && raw != 0 {
            delta = if raw > 0 { 1 } else { -1 };
        }
        if self.popup != 0 {
            self.popup_top -= delta;
            self.popup_layout();
            self.repaint();
            return;
        }
        let id = self.hit(x, y);
        if let Some(widget) = self.control(id) {
            if widget.kind == Kind::List {
                let rows = ((widget.rect.h / list_row_height(id)) as i32).max(1);
                let top = (widget.top - delta).clamp(0, (widget.items.len() as i32 - rows).max(0));
                if let Some(list) = self.control_mut(id) {
                    list.top = top;
                }
                if id == LIBRARY_LIST {
                    self.still_dirty = true;
                    self.job("status", false);
                } else if id == LST_WGT_CATALOG || id == LST_WGT_ACTIVE {
                    self.ensure_wgt_previews();
                }
                self.repaint();
                return;
            }
        }
        let right = self.scene.right.contains(x, y);
        if !right && !self.scene.center.contains(x, y) {
            return;
        }
        let step = raw * 48 / WHEEL_DELTA as i32;
        let step = if step == 0 && raw != 0 {
            if raw > 0 {
                12
            } else {
                -12
            }
        } else {
            step
        };
        if right {
            self.right_scroll[self.page as usize] -= step;
        } else {
            self.center_scroll[self.page as usize] -= step;
        }
        self.scroll_panes();
    }

    fn focus_visible(&mut self) {
        let Some(widget) = self.control(self.focused).cloned() else {
            return;
        };
        if widget.pane == Pane::Shell {
            return;
        }
        let viewport = self.viewport(widget.pane);
        let scroll = if widget.pane == Pane::Center {
            &mut self.center_scroll[self.page as usize]
        } else {
            &mut self.right_scroll[self.page as usize]
        };
        if widget.rect.y < *scroll as f32 {
            *scroll = widget.rect.y as i32 - 8;
        } else if widget.rect.bottom() > *scroll as f32 + viewport.h {
            *scroll = (widget.rect.bottom() - viewport.h) as i32 + 8;
        }
        self.scroll_panes();
    }

    fn position_blocked_text(&self) -> Option<String> {
        if text(&self.last_status, "blocker", "") == "wallpaper-position" {
            return Some(text(&self.last_status, "blocker_text", ""));
        }
        if let Some(rows) = self.last_status.get("outputs").and_then(Json::as_array) {
            for row in rows {
                if text(row, "blocker", "") == "wallpaper-position" {
                    return Some(text(row, "blocker_text", ""));
                }
            }
        }
        None
    }

    fn open_external(&mut self, url: &str) {
        if !build::safe_link(url) {
            self.selection_error = "Official HTTPS link is not configured".into();
            return;
        }
        let operation = to_wide("open");
        let file = to_wide(url);
        let result = unsafe {
            ShellExecuteW(
                Some(self.window),
                PCWSTR(operation.as_ptr()),
                PCWSTR(file.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize <= 32 {
            self.selection_error = "Open default browser".into();
        }
    }

    fn current_modifiers(&self) -> (bool, bool, bool, bool) {
        unsafe {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0
                || GetKeyState(VK_LCONTROL.0 as i32) < 0
                || GetKeyState(VK_RCONTROL.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0
                || GetKeyState(VK_LMENU.0 as i32) < 0
                || GetKeyState(VK_RMENU.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0
                || GetKeyState(VK_LSHIFT.0 as i32) < 0
                || GetKeyState(VK_RSHIFT.0 as i32) < 0;
            let win = GetKeyState(VK_LWIN.0 as i32) < 0 || GetKeyState(VK_RWIN.0 as i32) < 0;
            (ctrl, alt, shift, win)
        }
    }

    fn stop_top_bar_hotkey_recording(&mut self, notify_runtime: bool) {
        if !self.recording_top_bar_hotkey {
            return;
        }
        self.recording_top_bar_hotkey = false;
        self.set_controls();
        self.repaint();
        if notify_runtime {
            self.job("top-bar-capture-off", false);
        }
    }

    fn handle_top_bar_record_key(&mut self, vk: u32) {
        if vk == VK_ESCAPE.0 as u32 {
            self.stop_top_bar_hotkey_recording(true);
            return;
        }
        let is_modifier_only = [
            VK_SHIFT.0,
            VK_LSHIFT.0,
            VK_RSHIFT.0,
            VK_CONTROL.0,
            VK_LCONTROL.0,
            VK_RCONTROL.0,
            VK_MENU.0,
            VK_LMENU.0,
            VK_RMENU.0,
            VK_LWIN.0,
            VK_RWIN.0,
        ]
        .iter()
        .any(|&m| u32::from(m) == vk);
        if is_modifier_only {
            self.set(
                LBL_TOPBAR_POS_HINT,
                "Hold Ctrl/Alt/Shift/Win + press a key (Esc cancels)",
            );
            return;
        }
        let (ctrl, alt, shift, win) = self.current_modifiers();
        if !(ctrl || alt || shift || win) {
            self.set(
                LBL_TOPBAR_POS_HINT,
                "Add Ctrl, Alt, Shift, or Win to avoid hijacking typing",
            );
            self.repaint();
            return;
        }
        if let Some(binding) = TriggerBinding::from_vk(ctrl, alt, shift, win, vk) {
            if let Some(parsed) = parse_hotkey_binding(&binding.canonical()) {
                self.recording_top_bar_hotkey = false;
                self.top_bar.hotkey = parsed.canonical();
                self.save_top_bar();
                self.set_controls();
                self.enabled();
                self.repaint();
                self.job("top-bar-config", false);
                return;
            }
        }
        self.set(LBL_TOPBAR_POS_HINT, "Unsupported key combination (Esc cancels)");
        self.repaint();
    }

    fn stop_radial_recording(&mut self, notify_runtime: bool) {
        if !self.recording_radial_trigger {
            return;
        }
        self.recording_radial_trigger = false;
        self.set_controls();
        self.repaint();
        if notify_runtime {
            self.job("radial-capture-off", false);
        }
    }

    fn commit_radial_trigger(&mut self, binding: TriggerBinding) {
        self.recording_radial_trigger = false;
        self.radial.hotkey = binding.canonical();
        self.save_radial();
        self.set_controls();
        self.enabled();
        self.repaint();
        self.job("radial-config-commit", false);
    }

    fn handle_radial_record_key(&mut self, vk: u32) {
        if vk == VK_ESCAPE.0 as u32 {
            self.stop_radial_recording(true);
            return;
        }
        let is_modifier_only = [
            VK_SHIFT.0,
            VK_LSHIFT.0,
            VK_RSHIFT.0,
            VK_CONTROL.0,
            VK_LCONTROL.0,
            VK_RCONTROL.0,
            VK_MENU.0,
            VK_LMENU.0,
            VK_RMENU.0,
            VK_LWIN.0,
            VK_RWIN.0,
        ]
        .iter()
        .any(|&m| u32::from(m) == vk);
        if is_modifier_only {
            self.set(
                LBL_RADIAL_TIP,
                "Hold modifiers + press a key or mouse button (Esc cancels)",
            );
            return;
        }
        let (ctrl, alt, shift, win) = self.current_modifiers();
        if let Some(binding) = TriggerBinding::from_vk(ctrl, alt, shift, win, vk) {
            self.commit_radial_trigger(binding);
        } else {
            self.set(
                LBL_RADIAL_TIP,
                "Add Ctrl/Alt/Shift/Win for letters, or press F1-F24 / Mouse4 / Middle click",
            );
            self.repaint();
        }
    }

    fn handle_radial_record_mouse(&mut self, button: MouseTriggerButton) {
        let (ctrl, alt, shift, win) = self.current_modifiers();
        if let Some(binding) = TriggerBinding::from_mouse(ctrl, alt, shift, win, button) {
            self.commit_radial_trigger(binding);
        } else {
            self.set(
                LBL_RADIAL_TIP,
                "Hold Ctrl/Alt/Shift/Win for Left/Right click, or press Middle / Mouse4 / Mouse5",
            );
            self.repaint();
        }
    }

    fn product_action(&mut self, id: i32, _notification: u32) -> bool {
        if (FIT_FILL..=FIT_STRETCH).contains(&id) || id == FIT_CENTER {
            self.fit = match id {
                FIT_FILL => "fill",
                FIT_FIT => "fit",
                FIT_STRETCH => "stretch",
                _ => "center",
            }
            .into();
            self.save();
            if self.running {
                self.job("fit", false);
            }
            self.repaint();
            return true;
        }
        if (ROT_0..=ROT_270).contains(&id) {
            self.rotation = match id {
                ROT_90 => 90,
                ROT_180 => 180,
                ROT_270 => 270,
                _ => 0,
            };
            self.save();
            if self.running {
                self.job("rotation", false);
            }
            self.repaint();
            return true;
        }
        if (FPS_CAP_NATIVE..=FPS_CAP_120).contains(&id) {
            self.settings.fps_cap = match id {
                FPS_CAP_30 => 30,
                FPS_CAP_60 => 60,
                FPS_CAP_120 => 120,
                _ => 0,
            };
            self.save();
            if self.running {
                self.job("settings", false);
            }
            self.repaint();
            return true;
        }
        if (TRANSITION_OFF..=TRANSITION_1000).contains(&id) {
            self.settings.behavior.transition_ms = match id {
                TRANSITION_OFF => 0,
                TRANSITION_300 => 300,
                TRANSITION_1000 => 1000,
                _ => 500,
            };
            self.save();
            if self.running {
                self.job("settings", false);
            }
            self.repaint();
            return true;
        }
        if id == AUDIO_MUTE || id == AUDIO_AUTO_OTHER || id == AUDIO_AUTO_FS {
            match id {
                AUDIO_MUTE => self.settings.audio.muted = !self.settings.audio.muted,
                AUDIO_AUTO_OTHER => {
                    self.settings.audio.auto_mute_other_audio =
                        !self.settings.audio.auto_mute_other_audio;
                }
                _ => {
                    self.settings.audio.auto_mute_fullscreen =
                        !self.settings.audio.auto_mute_fullscreen;
                }
            }
            self.set_controls();
            self.save();
            self.enabled();
            if self.running {
                self.job("live", false);
            }
            return true;
        }
        if (FILTER_ALL..=FILTER_PINNED).contains(&id) {
            self.library_filter = id - FILTER_ALL;
            self.refresh_library();
            self.repaint();
            return true;
        }
        let social_end = SOCIAL_BUTTON_BASE + SocialLinks::all.len() as i32;
        if (SOCIAL_BUTTON_BASE..social_end).contains(&id) {
            if let Some(link) = SocialLinks::all.get((id - SOCIAL_BUTTON_BASE) as usize) {
                let url = link.url.to_string();
                self.open_external(&url);
            }
            return true;
        }
        let source_end = WALLPAPER_SOURCE_BASE + WallpaperSources::all.len() as i32;
        if (WALLPAPER_SOURCE_BASE..source_end).contains(&id) {
            if let Some(source) = WallpaperSources::all.get((id - WALLPAPER_SOURCE_BASE) as usize)
            {
                let url = source.url.to_string();
                self.open_external(&url);
            }
            return true;
        }
        if id == UPDATE_BUTTON {
            if self.available_update.is_some() {
                self.popup = 0;
                self.update_modal_open = true;
                self.update_modal_hover = 0;
                self.update_modal_pressed = 0;
            }
            return true;
        }
        if id == SUPPORT_BUTTON {
            self.open_external(SUPPORT_LINK.url);
            return true;
        }
        if id == YT_HELP_BUTTON {
            self.open_external(YOUTUBE_CHANNEL_LINK.url);
            return true;
        }
        if id == WHEEL_BUTTON || id == BTN_RADIAL_OPEN {
            self.save_radial();
            self.job("radial-toggle", false);
            return true;
        }
        if id == SNOW_BUTTON {
            self.snow_enabled = !self.snow_enabled;
            self.snow_last_tick = Instant::now();
            self.save();
            self.sync_anim_timer();
            self.repaint();
            return true;
        }
        if id == BTN_GUIDE {
            self.popup = 0;
            self.guide_modal_open = true;
            self.guide_modal_tab = match self.page {
                layout::PAGE_WALLPAPER => 0,
                layout::PAGE_PLAYLISTS => 1,
                layout::PAGE_DESKTOP => 2,
                layout::PAGE_WIDGETS => 3,
                _ => 4,
            };
            self.guide_modal_hover = 0;
            self.guide_modal_pressed = 0;
            self.sync_anim_timer();
            self.repaint();
            return true;
        }
        if id == BTN_FOOTER_AUTO_OPT {
            self.toggle_auto_optimize();
            return true;
        }
        if id == CHK_TB_ENABLED {
            self.taskbar.enabled = !self.taskbar.enabled;
            self.taskbar.tint_rgb = 0;
            self.taskbar.use_accent_color = false;
            self.taskbar.start_menu_style = "same".into();
            self.save_taskbar();
            self.set_controls();
            self.enabled();
            self.job(
                if self.taskbar.enabled {
                    "taskbar-config"
                } else {
                    "taskbar-restore"
                },
                false,
            );
            return true;
        }
        if id == BTN_TB_RESTORE {
            self.taskbar = TaskbarSettings {
                enabled: false,
                ..TaskbarSettings::default()
            };
            self.save_taskbar();
            self.set_controls();
            self.enabled();
            self.job("taskbar-restore", false);
            return true;
        }
        if let Some(idx) = tb_style_index(id) {
            if let Some(&(style_id, _)) = UI_TASKBAR_STYLES.get(idx) {
                self.taskbar.style = style_id.into();
                self.taskbar.opacity = 0;
                self.taskbar.corner_radius = 0;
                self.taskbar.tint_rgb = 0;
                self.taskbar.use_accent_color = false;
                self.taskbar.start_menu_style = "same".into();
                self.save_taskbar();
                self.set_controls();
                self.enabled();
                self.job("taskbar-config", false);
            }
            return true;
        }
        if id == BTN_TB_SUBTAB_STYLE || id == BTN_TB_SUBTAB_TWEAKS {
            self.desktop_tab = if id == BTN_TB_SUBTAB_TWEAKS {
                DESKTOP_TAB_TASKBAR_TWEAKS
            } else {
                DESKTOP_TAB_TASKBAR
            };
            self.place();
            self.set_controls();
            self.repaint();
            return true;
        }
        if (BTN_TB_COMBINE_BASE..BTN_TB_COMBINE_BASE + TASKBAR_COMBINE_MODES.len() as i32)
            .contains(&id)
        {
            if let Some(&(mode, _)) = TASKBAR_COMBINE_MODES.get((id - BTN_TB_COMBINE_BASE) as usize)
            {
                self.taskbar.combine_mode = mode.into();
                self.save_taskbar();
                self.set_controls();
                self.enabled();
                self.job("taskbar-config", false);
            }
            return true;
        }
        if matches!(
            id,
            CHK_TB_DOCK_ANIM
                | CHK_TB_HIDE_DESKTOP
                | CHK_TB_HIDE_BELL
                | CHK_TB_HIDE_CLOCK
                | CHK_TB_HIDE_INPUT
                | CHK_TB_HIDE_CHEVRON
        ) {
            match id {
                CHK_TB_DOCK_ANIM => self.taskbar.dock_animation = !self.taskbar.dock_animation,
                CHK_TB_HIDE_DESKTOP => {
                    self.taskbar.hide_tray_show_desktop = !self.taskbar.hide_tray_show_desktop
                }
                CHK_TB_HIDE_BELL => self.taskbar.hide_tray_bell = !self.taskbar.hide_tray_bell,
                CHK_TB_HIDE_CLOCK => self.taskbar.hide_tray_clock = !self.taskbar.hide_tray_clock,
                CHK_TB_HIDE_INPUT => self.taskbar.hide_tray_input = !self.taskbar.hide_tray_input,
                CHK_TB_HIDE_CHEVRON => {
                    self.taskbar.hide_tray_chevron = !self.taskbar.hide_tray_chevron
                }
                _ => {}
            }
            self.save_taskbar();
            self.set_controls();
            self.enabled();
            self.job("taskbar-config", false);
            return true;
        }
        if matches!(
            id,
            CHK_TB_FLOATING
                | CHK_TB_HIDE_BORDER
                | CHK_TB_MAXIMIZED
                | CHK_TB_ADAPTIVE_FROST
                | CHK_TB_COMPACT
        ) {
            self.taskbar.tint_rgb = 0;
            self.taskbar.use_accent_color = false;
            self.taskbar.start_menu_style = "same".into();
            match id {
                CHK_TB_FLOATING => self.taskbar.floating = !self.taskbar.floating,
                CHK_TB_HIDE_BORDER => self.taskbar.hide_border = !self.taskbar.hide_border,
                CHK_TB_MAXIMIZED => {
                    self.taskbar.maximized_style = if self.taskbar.maximized_style == "same" {
                        "opaque".into()
                    } else {
                        "same".into()
                    };
                }
                CHK_TB_ADAPTIVE_FROST => {
                    self.taskbar.adaptive_frost = !self.taskbar.adaptive_frost;
                }
                CHK_TB_COMPACT => {
                    self.taskbar.compact_height = !self.taskbar.compact_height;
                }
                _ => {}
            }
            self.save_taskbar();
            self.set_controls();
            self.enabled();
            self.job("taskbar-config", false);
            return true;
        }
        if id == BTN_ADD_WEB_URL {
            self.web_url_input.clear();
            if let Some(clip) = clipboard_text(self.window) {
                let cleaned = clean_pasted_text(&clip, 1024).trim().to_string();
                if parse_web_source(&cleaned).is_ok() {
                    self.web_url_input = cleaned;
                }
            }
            self.web_url_hover = 0;
            self.web_url_pressed = 0;
            self.web_url_modal_open = true;
            self.trigger_web_modal_preview();
            self.repaint();
            return true;
        }
        if id == CHK_LS_NATIVE_LIVE {
            let turning_on = !(self.lock_screen.native_live_lock_enabled
                && self.native_lock_service_installed);
            if turning_on && !self.native_lock_service_running {
                self.job("lock-screen-service-install", false);
            } else {
                self.lock_screen.native_live_lock_enabled = turning_on;
                self.save_lock_screen();
                self.refresh_native_lock_status_text();
                self.set_controls();
                self.enabled();
                self.job("lock-screen-config", false);
            }
            return true;
        }
        if id == BTN_LS_SERVICE_ACTION {
            if self.native_lock_crash_guard_tripped || self.native_lock_inject_blocked {
                self.job("lock-screen-guard-reset", false);
            } else if self.native_lock_service_installed {
                self.job("lock-screen-service-uninstall", false);
            } else {
                self.job("lock-screen-service-install", false);
            }
            return true;
        }
        if id == CHK_LS_FAST_BOOT {
            self.lock_screen.fast_boot_launch = !self.lock_screen.fast_boot_launch;
            self.save_lock_screen();
            self.refresh_native_lock_status_text();
            self.set_controls();
            self.enabled();
            self.job("lock-screen-config", false);
            return true;
        }
        if id == CHK_LS_PAUSE_ON_PIN {
            self.lock_screen.native_pause_on_pin = !self.lock_screen.native_pause_on_pin;
            self.save_lock_screen();
            self.set_controls();
            self.enabled();
            self.job("lock-screen-config", false);
            return true;
        }
        if id == CHK_LS_SYNC_OS
            || id == CHK_LS_LIVE_STANDBY
            || id == CHK_LS_LOCK_ON_WAKE
            || id == CHK_LS_ALL_MONITORS
            || id == CHK_LS_CLOCK
            || id == CHK_LS_DATE
            || id == CHK_LS_WEATHER
            || id == CHK_LS_MEDIA
            || id == CHK_LS_BATTERY
            || id == CHK_LS_CLOCK_24H
            || id == CHK_LS_SCREENSAVER
        {
            match id {
                CHK_LS_SYNC_OS => {
                    self.lock_screen.sync_os_lock_wallpaper =
                        !self.lock_screen.sync_os_lock_wallpaper;
                }
                CHK_LS_LIVE_STANDBY => {
                    self.lock_screen.live_standby_enabled = !self.lock_screen.live_standby_enabled;
                }
                CHK_LS_LOCK_ON_WAKE => {
                    self.lock_screen.lock_windows_on_wake = !self.lock_screen.lock_windows_on_wake;
                }
                CHK_LS_ALL_MONITORS => self.lock_screen.all_monitors = !self.lock_screen.all_monitors,
                CHK_LS_CLOCK => self.lock_screen.show_clock = !self.lock_screen.show_clock,
                CHK_LS_DATE => self.lock_screen.show_date = !self.lock_screen.show_date,
                CHK_LS_WEATHER => self.lock_screen.show_weather = !self.lock_screen.show_weather,
                CHK_LS_MEDIA => self.lock_screen.show_media = !self.lock_screen.show_media,
                CHK_LS_BATTERY => self.lock_screen.show_battery = !self.lock_screen.show_battery,
                CHK_LS_CLOCK_24H => self.lock_screen.clock_24h = !self.lock_screen.clock_24h,
                CHK_LS_SCREENSAVER => {
                    self.lock_screen.screensaver_mode = !self.lock_screen.screensaver_mode;
                    if self.lock_screen.screensaver_mode {
                        self.lock_screen.live_standby_enabled = true;
                        if self.lock_screen.idle_minutes == 0 {
                            self.lock_screen.idle_minutes = 5;
                        }
                    }
                }
                _ => {}
            }
            self.save_lock_screen();
            self.set_controls();
            self.enabled();
            self.job("lock-screen-config", false);
            return true;
        }
        if id == BTN_LS_RESET {
            self.lock_screen = LockScreenSettings::default();
            self.save_lock_screen();
            self.set_controls();
            self.enabled();
            self.job("lock-screen-config", false);
            return true;
        }
        if id == BTN_LS_SYNC_NOW {
            self.job("lock-screen-sync-now", false);
            return true;
        }
        if id == BTN_LS_PREVIEW_NOW {
            // Allow the background runtime process to raise Live Lock Screen above the taskbar.
            allow_set_foreground_any();
            self.job("lock-screen-activate", false);
            return true;
        }
        if id == CHK_CURSOR_ENABLED {
            self.cursor.enabled = !self.cursor.enabled;
            self.save_cursor();
            self.set_controls();
            self.enabled();
            self.job(
                if self.cursor.enabled {
                    "cursor-config"
                } else {
                    "cursor-restore"
                },
                false,
            );
            return true;
        }
        if id == BTN_CURSOR_RESTORE {
            self.cursor = CursorSettings {
                enabled: false,
                ..CursorSettings::default()
            };
            self.save_cursor();
            self.set_controls();
            self.enabled();
            self.job("cursor-restore", false);
            return true;
        }
        if id == BTN_CURSOR_PACK_NATIVE {
            self.cursor.pack = "native".into();
            self.save_cursor();
            self.set_controls();
            self.enabled();
            self.job("cursor-config", false);
            return true;
        }
        if id == BTN_CURSOR_PACK_CUSTOM || id == BTN_CURSOR_BROWSE {
            let need_pick = id == BTN_CURSOR_BROWSE || self.cursor.custom_dir.is_empty();
            if need_pick {
                if let Some(folder) =
                    self.choose_folder_with_title("Choose a folder containing .cur or .ani cursors")
                {
                    self.cursor.custom_dir = folder;
                    self.cursor.pack = "custom".into();
                } else if id == BTN_CURSOR_PACK_CUSTOM && self.cursor.custom_dir.is_empty() {
                    return true;
                }
            } else {
                self.cursor.pack = "custom".into();
            }
            self.save_cursor();
            self.set_controls();
            self.enabled();
            self.job("cursor-config", false);
            return true;
        }
        if (BTN_CURSOR_PACK_BASE..BTN_CURSOR_PACK_BASE + CURSOR_PACKS.len() as i32).contains(&id) {
            let idx = (id - BTN_CURSOR_PACK_BASE) as usize;
            if let Some(&(pk, _, _)) = CURSOR_PACKS.get(idx) {
                self.cursor.pack = pk.into();
                self.save_cursor();
                self.set_controls();
                self.enabled();
                self.job("cursor-config", false);
            }
            return true;
        }
        if (BTN_CURSOR_COLOR_BASE..BTN_CURSOR_COLOR_BASE + CURSOR_COLOR_PRESETS.len() as i32)
            .contains(&id)
        {
            let idx = (id - BTN_CURSOR_COLOR_BASE) as usize;
            if let Some(&(_, pri, acc)) = CURSOR_COLOR_PRESETS.get(idx) {
                self.cursor.primary_rgb = pri;
                self.cursor.accent_rgb = acc;
                self.save_cursor();
                self.set_controls();
                self.enabled();
                self.job("cursor-config", false);
            }
            return true;
        }
        if matches!(id, CHK_CURSOR_RIPPLE | CHK_CURSOR_TRAIL) {
            match id {
                CHK_CURSOR_RIPPLE => self.cursor.click_ripple = !self.cursor.click_ripple,
                CHK_CURSOR_TRAIL => self.cursor.cursor_trail = !self.cursor.cursor_trail,
                _ => {}
            }
            self.save_cursor();
            self.set_controls();
            self.enabled();
            self.job("cursor-config", false);
            return true;
        }
        if id == BTN_TOPBAR_SUBTAB_STYLE || id == BTN_TOPBAR_SUBTAB_BEHAVIOR {
            if self.recording_top_bar_hotkey {
                self.stop_top_bar_hotkey_recording(true);
            }
            self.desktop_tab = if id == BTN_TOPBAR_SUBTAB_BEHAVIOR {
                DESKTOP_TAB_TOP_BAR_BEHAVIOR
            } else {
                DESKTOP_TAB_TOP_BAR
            };
            self.place();
            self.set_controls();
            self.repaint();
            return true;
        }
        if (BTN_TOPBAR_TRIGGER_BASE..BTN_TOPBAR_TRIGGER_BASE + TOP_BAR_TRIGGERS.len() as i32)
            .contains(&id)
        {
            if let Some(&(tr, _)) = TOP_BAR_TRIGGERS.get((id - BTN_TOPBAR_TRIGGER_BASE) as usize) {
                self.top_bar.trigger_mode = tr.into();
                self.save_top_bar();
                self.set_controls();
                self.enabled();
                self.job("top-bar-config", false);
            }
            return true;
        }
        if id == BTN_TOPBAR_HOTKEY {
            if self.recording_top_bar_hotkey {
                self.stop_top_bar_hotkey_recording(true);
            } else {
                self.stop_radial_recording(true);
                self.recording_top_bar_hotkey = true;
                self.set_controls();
                self.repaint();
                self.job("top-bar-capture-on", false);
            }
            return true;
        }
        if id == BTN_TOPBAR_HOTKEY_CLEAR {
            self.recording_top_bar_hotkey = false;
            self.top_bar.hotkey.clear();
            self.save_top_bar();
            self.set_controls();
            self.enabled();
            self.job("top-bar-config", false);
            return true;
        }
        if id == BTN_TOPBAR_POS_RESET {
            self.top_bar.position = "top-center".into();
            self.top_bar.custom_x_pct = 50;
            self.top_bar.custom_y_pct = 0;
            self.save_top_bar();
            self.set_controls();
            self.enabled();
            self.job("top-bar-config", false);
            return true;
        }
        if (BTN_TOPBAR_POS_BASE..BTN_TOPBAR_POS_BASE + TOP_BAR_POSITIONS.len() as i32)
            .contains(&id)
        {
            if let Some(&(pos, _)) = TOP_BAR_POSITIONS.get((id - BTN_TOPBAR_POS_BASE) as usize) {
                self.top_bar.position = pos.into();
                self.save_top_bar();
                self.set_controls();
                self.enabled();
                self.job("top-bar-config", false);
            }
            return true;
        }
        if (BTN_TOPBAR_MOVEPOS_BASE..BTN_TOPBAR_MOVEPOS_BASE + TOP_BAR_POSITIONS.len() as i32)
            .contains(&id)
        {
            if let Some(&(pos, _)) = TOP_BAR_POSITIONS.get((id - BTN_TOPBAR_MOVEPOS_BASE) as usize)
            {
                self.top_bar.reposition_position = pos.into();
                self.save_top_bar();
                self.set_controls();
                self.enabled();
                self.job("top-bar-config", false);
            }
            return true;
        }
        if id == CHK_TOPBAR_ENABLED {
            self.top_bar.enabled = !self.top_bar.enabled;
            self.save_top_bar();
            self.set_controls();
            self.enabled();
            self.job(
                if self.top_bar.enabled {
                    "top-bar-config"
                } else {
                    "top-bar-restore"
                },
                false,
            );
            return true;
        }
        if id == BTN_TOPBAR_RESTORE {
            self.top_bar = TopBarSettings {
                enabled: false,
                ..TopBarSettings::default()
            };
            self.save_top_bar();
            self.set_controls();
            self.enabled();
            self.job("top-bar-restore", false);
            return true;
        }
        if let Some(idx) = TOPBAR_MODE_IDS.iter().position(|&mid| mid == id) {
            if let Some(&(m, _)) = TOP_BAR_MODES.get(idx) {
                self.top_bar.mode = m.into();
                self.save_top_bar();
                self.set_controls();
                self.enabled();
                self.job("top-bar-config", false);
            }
            return true;
        }
        if let Some(idx) = TOPBAR_SURFACE_IDS.iter().position(|&sid| sid == id) {
            if let Some(&(s, _)) = TOP_BAR_SURFACES.get(idx) {
                self.top_bar.surface = s.into();
                self.save_top_bar();
                self.set_controls();
                self.enabled();
                self.job("top-bar-config", false);
            }
            return true;
        }
        if (BTN_TOPBAR_MASCOT_BASE..BTN_TOPBAR_MASCOT_BASE + TOP_BAR_MASCOTS.len() as i32)
            .contains(&id)
        {
            if let Some(&(m, _)) = TOP_BAR_MASCOTS.get((id - BTN_TOPBAR_MASCOT_BASE) as usize) {
                self.top_bar.mascot = m.into();
                self.save_top_bar();
                self.set_controls();
                self.enabled();
                self.job("top-bar-config", false);
            }
            return true;
        }
        if (BTN_TOPBAR_SCALE_BASE..BTN_TOPBAR_SCALE_BASE + TOP_BAR_SCALES.len() as i32)
            .contains(&id)
        {
            if let Some(&sc) = TOP_BAR_SCALES.get((id - BTN_TOPBAR_SCALE_BASE) as usize) {
                self.top_bar.scale_pct = sc;
                self.save_top_bar();
                self.set_controls();
                self.enabled();
                self.job("top-bar-config", false);
            }
            return true;
        }
        if (BTN_TOPBAR_GLOW_BASE..BTN_TOPBAR_GLOW_BASE + TOP_BAR_GLOW_THEMES.len() as i32)
            .contains(&id)
        {
            if let Some(&(g, _, _)) = TOP_BAR_GLOW_THEMES.get((id - BTN_TOPBAR_GLOW_BASE) as usize)
            {
                self.top_bar.glow_theme = g.into();
                self.save_top_bar();
                self.set_controls();
                self.enabled();
                self.job("top-bar-config", false);
            }
            return true;
        }
        if (BTN_TOPBAR_NOTIF_MODE_BASE
            ..BTN_TOPBAR_NOTIF_MODE_BASE + TOP_BAR_NOTIF_MODES.len() as i32)
            .contains(&id)
        {
            if let Some(&(mode, _)) =
                TOP_BAR_NOTIF_MODES.get((id - BTN_TOPBAR_NOTIF_MODE_BASE) as usize)
            {
                self.top_bar.set_notification_mode(mode);
                self.save_top_bar();
                self.set_controls();
                self.enabled();
                self.job("top-bar-config", false);
            }
            return true;
        }
        if matches!(
            id,
            CHK_TOPBAR_MEDIA
                | CHK_TOPBAR_MEDIA_PLAYING
                | CHK_TOPBAR_BRIGHTNESS
                | CHK_TOPBAR_VOLUME
                | CHK_TOPBAR_CLOCK
                | CHK_TOPBAR_CLOCK_24H
                | CHK_TOPBAR_REACTIVE_EYES
                | CHK_TOPBAR_DOWNLOADS
                | CHK_TOPBAR_LIVE_CALLS
                | CHK_TOPBAR_FOCUS
                | CHK_TOPBAR_BATTERY
                | CHK_TOPBAR_NOTIFS
                | CHK_TOPBAR_QUICK
                | CHK_TOPBAR_SHELF
                | CHK_TOPBAR_MINIMAL
                | CHK_TOPBAR_ALL_MONS
                | CHK_TOPBAR_HIDE_FS
        ) {
            match id {
                CHK_TOPBAR_MEDIA => self.top_bar.show_media = !self.top_bar.show_media,
                CHK_TOPBAR_MEDIA_PLAYING => {
                    self.top_bar.media_only_when_playing = !self.top_bar.media_only_when_playing;
                }
                CHK_TOPBAR_BRIGHTNESS => {
                    self.top_bar.show_brightness = !self.top_bar.show_brightness;
                }
                CHK_TOPBAR_VOLUME => self.top_bar.show_volume = !self.top_bar.show_volume,
                CHK_TOPBAR_CLOCK => self.top_bar.show_clock = !self.top_bar.show_clock,
                CHK_TOPBAR_CLOCK_24H => self.top_bar.clock_24h = !self.top_bar.clock_24h,
                CHK_TOPBAR_REACTIVE_EYES => {
                    self.top_bar.reactive_eyes = !self.top_bar.reactive_eyes;
                }
                CHK_TOPBAR_DOWNLOADS => {
                    self.top_bar.show_downloads = !self.top_bar.show_downloads;
                }
                CHK_TOPBAR_LIVE_CALLS => {
                    self.top_bar.show_live_calls = !self.top_bar.show_live_calls;
                }
                CHK_TOPBAR_FOCUS => {
                    self.top_bar.show_focus = !self.top_bar.show_focus;
                }
                CHK_TOPBAR_BATTERY => self.top_bar.show_battery = !self.top_bar.show_battery,
                CHK_TOPBAR_NOTIFS => {
                    if self.top_bar.show_notifications {
                        self.top_bar.set_notification_mode("windows");
                    } else {
                        self.top_bar.set_notification_mode("island");
                    }
                }
                CHK_TOPBAR_QUICK => {
                    self.top_bar.show_quick_actions = !self.top_bar.show_quick_actions;
                }
                CHK_TOPBAR_SHELF => self.top_bar.show_shelf = !self.top_bar.show_shelf,
                CHK_TOPBAR_MINIMAL => self.top_bar.minimal_notch = !self.top_bar.minimal_notch,
                CHK_TOPBAR_ALL_MONS => self.top_bar.all_monitors = !self.top_bar.all_monitors,
                CHK_TOPBAR_HIDE_FS => {
                    self.top_bar.hide_in_fullscreen = !self.top_bar.hide_in_fullscreen;
                }
                _ => {}
            }
            self.save_top_bar();
            self.set_controls();
            self.enabled();
            self.job("top-bar-config", false);
            return true;
        }
        if id == CHK_SM_ENABLED {
            self.start_menu.enabled = !self.start_menu.enabled;
            self.save_start_menu();
            self.set_controls();
            self.enabled();
            self.job(
                if self.start_menu.enabled {
                    "start-menu-config"
                } else {
                    "start-menu-restore"
                },
                false,
            );
            return true;
        }
        if id == BTN_SM_RESTORE {
            self.start_menu = StartMenuSettings {
                enabled: false,
                ..StartMenuSettings::default()
            };
            self.save_start_menu();
            self.set_controls();
            self.enabled();
            self.job("start-menu-restore", false);
            return true;
        }
        if let Some(idx) = sm_style_index(id) {
            if let Some(&(style_id, _)) = START_MENU_THEMES.get(idx) {
                self.start_menu.style = style_id.into();
                self.start_menu.opacity = 0;
                self.save_start_menu();
                self.set_controls();
                self.enabled();
                self.job("start-menu-config", false);
            }
            return true;
        }
        if id == BTN_SM_MINIMAL_PRESET {
            self.start_menu.size = "compact".into();
            self.start_menu.hide_recommended = true;
            self.start_menu.hide_all_apps = true;
            self.start_menu.hide_search = false;
            self.start_menu.hide_footer = false;
            self.save_start_menu();
            self.set_controls();
            self.enabled();
            self.job("start-menu-config", false);
            return true;
        }
        if (BTN_SM_SIZE_BASE..BTN_SM_SIZE_BASE + START_MENU_SIZES.len() as i32).contains(&id) {
            let idx = (id - BTN_SM_SIZE_BASE) as usize;
            if let Some(&(size_id, _)) = START_MENU_SIZES.get(idx) {
                self.start_menu.size = size_id.into();
                self.save_start_menu();
                self.set_controls();
                self.enabled();
                self.job("start-menu-config", false);
            }
            return true;
        }
        if matches!(
            id,
            CHK_SM_HIDE_REC
                | CHK_SM_HIDE_ALL
                | CHK_SM_HIDE_SEARCH
                | CHK_SM_HIDE_FOOTER
                | CHK_SM_POWER_BUTTONS
        ) {
            match id {
                CHK_SM_HIDE_REC => {
                    self.start_menu.hide_recommended = !self.start_menu.hide_recommended;
                }
                CHK_SM_HIDE_ALL => {
                    self.start_menu.hide_all_apps = !self.start_menu.hide_all_apps;
                }
                CHK_SM_HIDE_SEARCH => {
                    self.start_menu.hide_search = !self.start_menu.hide_search;
                }
                CHK_SM_HIDE_FOOTER => {
                    self.start_menu.hide_footer = !self.start_menu.hide_footer;
                }
                CHK_SM_POWER_BUTTONS => {
                    self.start_menu.power_buttons = !self.start_menu.power_buttons;
                }
                _ => {}
            }
            self.save_start_menu();
            self.set_controls();
            self.enabled();
            self.job("start-menu-config", false);
            return true;
        }
        if id == CHK_PNL_ENABLED {
            self.shell_panels.enabled = !self.shell_panels.enabled;
            self.save_shell_panels();
            self.set_controls();
            self.enabled();
            self.job(
                if self.shell_panels.enabled {
                    "shell-panels-config"
                } else {
                    "shell-panels-restore"
                },
                false,
            );
            return true;
        }
        if id == BTN_PNL_RESTORE {
            self.shell_panels = ShellPanelsSettings {
                enabled: false,
                ..ShellPanelsSettings::default()
            };
            self.save_shell_panels();
            self.set_controls();
            self.enabled();
            self.job("shell-panels-restore", false);
            return true;
        }
        if (BTN_PNL_TILE_BASE..BTN_PNL_TILE_BASE + SHELL_PANEL_TILE_SHAPES.len() as i32)
            .contains(&id)
        {
            let idx = (id - BTN_PNL_TILE_BASE) as usize;
            if let Some(&(s, _)) = SHELL_PANEL_TILE_SHAPES.get(idx) {
                self.shell_panels.tile_shape = s.into();
                self.save_shell_panels();
                self.set_controls();
                self.enabled();
                self.job("shell-panels-config", false);
            }
            return true;
        }
        if matches!(
            id,
            CHK_PNL_NOTIFS
                | CHK_PNL_CC
                | CHK_PNL_TOASTS
                | CHK_PNL_HIDE_FOCUS
                | CHK_PNL_HIDE_SCROLL
                | CHK_PNL_HIDE_PIPS
        ) {
            match id {
                CHK_PNL_NOTIFS => {
                    self.shell_panels.style_notifications = !self.shell_panels.style_notifications;
                }
                CHK_PNL_CC => {
                    self.shell_panels.style_control_center =
                        !self.shell_panels.style_control_center;
                }
                CHK_PNL_TOASTS => {
                    self.shell_panels.style_toasts = !self.shell_panels.style_toasts;
                }
                CHK_PNL_HIDE_FOCUS => {
                    self.shell_panels.hide_focus_section = !self.shell_panels.hide_focus_section;
                }
                CHK_PNL_HIDE_SCROLL => {
                    self.shell_panels.hide_scrollbars = !self.shell_panels.hide_scrollbars;
                }
                CHK_PNL_HIDE_PIPS => {
                    self.shell_panels.hide_pipspager = !self.shell_panels.hide_pipspager;
                }
                _ => {}
            }
            self.save_shell_panels();
            self.set_controls();
            self.enabled();
            self.job("shell-panels-config", false);
            return true;
        }
        if id == CHK_EXP_ENABLED {
            self.explorer.enabled = !self.explorer.enabled;
            self.save_explorer();
            self.set_controls();
            self.enabled();
            self.job(
                if self.explorer.enabled {
                    "explorer-config"
                } else {
                    "explorer-restore"
                },
                false,
            );
            return true;
        }
        if id == BTN_EXP_RESTORE {
            self.explorer = ExplorerSettings {
                enabled: false,
                ..ExplorerSettings::default()
            };
            self.save_explorer();
            self.set_controls();
            self.enabled();
            self.job("explorer-restore", false);
            return true;
        }
        if (BTN_EXP_DRIVE_BASE..BTN_EXP_DRIVE_BASE + EXPLORER_DRIVE_SHAPES.len() as i32)
            .contains(&id)
        {
            let idx = (id - BTN_EXP_DRIVE_BASE) as usize;
            if let Some(&(s, _)) = EXPLORER_DRIVE_SHAPES.get(idx) {
                self.explorer.drive_shape = s.into();
                self.save_explorer();
                self.set_controls();
                self.enabled();
                self.job("explorer-config", false);
            }
            return true;
        }
        if (BTN_EXP_ICON_BASE..BTN_EXP_ICON_BASE + EXPLORER_ICON_STYLES.len() as i32).contains(&id)
        {
            let idx = (id - BTN_EXP_ICON_BASE) as usize;
            if let Some(&(s, _)) = EXPLORER_ICON_STYLES.get(idx) {
                self.explorer.icon_style = s.into();
                self.save_explorer();
                self.set_controls();
                self.enabled();
                self.job("explorer-config", false);
            }
            return true;
        }
        if matches!(id, CHK_EXP_SCROLL | CHK_EXP_DIVIDERS | CHK_EXP_COMPACT_TABS) {
            match id {
                CHK_EXP_SCROLL => {
                    self.explorer.clean_scrollbars = !self.explorer.clean_scrollbars;
                }
                CHK_EXP_DIVIDERS => {
                    self.explorer.hide_command_dividers = !self.explorer.hide_command_dividers;
                }
                CHK_EXP_COMPACT_TABS => {
                    self.explorer.compact_tabs = !self.explorer.compact_tabs;
                }
                _ => {}
            }
            self.save_explorer();
            self.set_controls();
            self.enabled();
            self.job("explorer-config", false);
            return true;
        }
        if (BTN_EXP_GLASS_BACKDROP_BASE..BTN_EXP_GLASS_BACKDROP_BASE + GLASS_APP_BACKDROPS.len() as i32)
            .contains(&id)
        {
            let idx = (id - BTN_EXP_GLASS_BACKDROP_BASE) as usize;
            if let Some(&(bd, _)) = GLASS_APP_BACKDROPS.get(idx) {
                self.exp_glass_backdrop = bd.into();
                if let Some(sel) = self
                    .control(LST_EXP_GLASS_APPS)
                    .map(|w| w.selected)
                    .filter(|&i| i >= 0)
                {
                    if let Some(rule) = self.explorer.custom_glass_apps.get_mut(sel as usize) {
                        rule.backdrop = bd.into();
                        self.save_explorer();
                        self.job("explorer-config", false);
                    }
                }
                self.set_controls();
            }
            return true;
        }
        if id == BTN_EXP_GLASS_ADD {
            let exe_raw = self
                .control(EDT_EXP_GLASS_EXE)
                .map(|w| w.text.clone())
                .unwrap_or_default();
            match CustomGlassAppRule::normalize(&exe_raw, &self.exp_glass_backdrop, self.exp_glass_opacity) {
                Ok(rule) => {
                    if let Some(existing) = self
                        .explorer
                        .custom_glass_apps
                        .iter_mut()
                        .find(|r| r.exe == rule.exe)
                    {
                        *existing = rule;
                    } else if self.explorer.custom_glass_apps.len() < MAX_CUSTOM_GLASS_APPS {
                        self.explorer.custom_glass_apps.push(rule);
                    }
                    if let Some(w) = self.control_mut(EDT_EXP_GLASS_EXE) {
                        w.text.clear();
                    }
                    self.save_explorer();
                    self.set_controls();
                    self.enabled();
                    self.job("explorer-config", false);
                }
                Err(err) => {
                    self.selection_error = err.to_string();
                    self.repaint();
                }
            }
            return true;
        }
        if id == BTN_EXP_GLASS_DEL {
            if let Some(sel) = self
                .control(LST_EXP_GLASS_APPS)
                .map(|w| w.selected)
                .filter(|&i| i >= 0)
            {
                let idx = sel as usize;
                if idx < self.explorer.custom_glass_apps.len() {
                    self.explorer.custom_glass_apps.remove(idx);
                    self.save_explorer();
                    self.set_controls();
                    self.enabled();
                    self.job("explorer-config", false);
                }
            }
            return true;
        }
        if id == CHK_HUD_ENABLED {
            self.taskbar_hud.enabled = !self.taskbar_hud.enabled;
            self.save_taskbar_hud();
            self.set_controls();
            self.enabled();
            self.job(
                if self.taskbar_hud.enabled {
                    "taskbar-hud-config"
                } else {
                    "taskbar-hud-restore"
                },
                false,
            );
            return true;
        }
        if id == BTN_HUD_RESET {
            self.taskbar_hud = TaskbarHudSettings::default();
            self.save_taskbar_hud();
            self.set_controls();
            self.enabled();
            self.job("taskbar-hud-config", false);
            return true;
        }
        if (BTN_HUD_STYLE_BASE..BTN_HUD_STYLE_BASE + HUD_STYLE_PRESETS.len() as i32).contains(&id)
        {
            if let Some(&(p, _)) = HUD_STYLE_PRESETS.get((id - BTN_HUD_STYLE_BASE) as usize) {
                self.taskbar_hud.style_preset = p.into();
                self.save_taskbar_hud();
                self.set_controls();
                self.enabled();
                self.job("taskbar-hud-config", false);
            }
            return true;
        }
        if (BTN_HUD_THEME_BASE..BTN_HUD_THEME_BASE + HUD_ACCENT_THEMES.len() as i32).contains(&id)
        {
            if let Some(&(th, _)) = HUD_ACCENT_THEMES.get((id - BTN_HUD_THEME_BASE) as usize) {
                self.taskbar_hud.accent_theme = th.into();
                self.save_taskbar_hud();
                self.set_controls();
                self.enabled();
                self.job("taskbar-hud-config", false);
            }
            return true;
        }
        if matches!(
            id,
            CHK_HUD_CPU
                | CHK_HUD_RAM
                | CHK_HUD_GPU
                | CHK_HUD_NET
                | CHK_HUD_SSD
                | CHK_HUD_COMPACT
                | CHK_HUD_AVOID_WIDGETS
                | CHK_HUD_CLOCK
                | CHK_HUD_BATTERY
        ) {
            match id {
                CHK_HUD_CPU => self.taskbar_hud.show_cpu = !self.taskbar_hud.show_cpu,
                CHK_HUD_RAM => self.taskbar_hud.show_ram = !self.taskbar_hud.show_ram,
                CHK_HUD_GPU => self.taskbar_hud.show_gpu = !self.taskbar_hud.show_gpu,
                CHK_HUD_NET => self.taskbar_hud.show_net = !self.taskbar_hud.show_net,
                CHK_HUD_SSD => self.taskbar_hud.show_ssd = !self.taskbar_hud.show_ssd,
                CHK_HUD_COMPACT => self.taskbar_hud.compact = !self.taskbar_hud.compact,
                CHK_HUD_AVOID_WIDGETS => {
                    self.taskbar_hud.avoid_widgets = !self.taskbar_hud.avoid_widgets;
                }
                CHK_HUD_CLOCK => self.taskbar_hud.show_clock = !self.taskbar_hud.show_clock,
                CHK_HUD_BATTERY => self.taskbar_hud.show_battery = !self.taskbar_hud.show_battery,
                _ => {}
            }
            self.save_taskbar_hud();
            self.set_controls();
            self.enabled();
            self.job("taskbar-hud-config", false);
            return true;
        }
        if (BTN_HUD_RATE_BASE..BTN_HUD_RATE_BASE + REFRESH_RATES.len() as i32).contains(&id) {
            let idx = (id - BTN_HUD_RATE_BASE) as usize;
            if let Some(&(ms, _)) = REFRESH_RATES.get(idx) {
                self.taskbar_hud.refresh_ms = ms;
                self.save_taskbar_hud();
                self.set_controls();
                self.enabled();
                self.job("taskbar-hud-config", false);
            }
            return true;
        }
        if id == BTN_RADIAL_TRIGGER {
            if self.recording_radial_trigger {
                self.stop_radial_recording(true);
            } else {
                self.recording_radial_trigger = true;
                self.set(
                    LBL_RADIAL_TIP,
                    "Press any key, combo, or mouse button (Esc cancels)",
                );
                self.set_controls();
                self.repaint();
                unsafe {
                    let _ = SetFocus(Some(self.window));
                }
                self.job("radial-capture-on", false);
            }
            return true;
        }
        if matches!(
            id,
            CHK_RADIAL_ENABLED
                | CHK_RADIAL_FLICK
                | CHK_RADIAL_FLOATING_BTN
                | CHK_RADIAL_HIDE_OVERLAP
                | CHK_RADIAL_HIDE_FULLSCREEN
        ) {
            match id {
                CHK_RADIAL_ENABLED => self.radial.enabled = !self.radial.enabled,
                CHK_RADIAL_FLICK => self.radial.outer_flick_launch = !self.radial.outer_flick_launch,
                CHK_RADIAL_FLOATING_BTN => self.radial.floating_button = !self.radial.floating_button,
                CHK_RADIAL_HIDE_OVERLAP => self.radial.hide_on_overlap = !self.radial.hide_on_overlap,
                CHK_RADIAL_HIDE_FULLSCREEN => {
                    self.radial.hide_in_fullscreen = !self.radial.hide_in_fullscreen
                }
                _ => {}
            }
            self.save_radial();
            self.set_controls();
            self.enabled();
            self.job("radial-config", false);
            return true;
        }
        if (BTN_RADIAL_MODE_BASE..BTN_RADIAL_MODE_BASE + 3).contains(&id) {
            self.radial.launch_mode = match id - BTN_RADIAL_MODE_BASE {
                1 => "hover-dwell",
                2 => "click",
                _ => "hover-instant",
            }
            .into();
            self.save_radial();
            self.set_controls();
            self.enabled();
            self.job("radial-config", false);
            return true;
        }
        if id == BTN_RADIAL_ADD_APP {
            if self.radial.items.len() < MAX_RADIAL_ITEMS {
                if let Some(path) = self.choose_radial_app() {
                    let stem = Path::new(&path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("App")
                        .trim();
                    let label = if stem.is_empty() { "App" } else { stem };
                    let id_str = format!("app-{}", self.radial.items.len() + 1);
                    if radial::validate_radial_target("app", &path).is_ok() {
                        self.radial.items.push(RadialItem::new(&id_str, label, &path, "", "app"));
                        let next_sel = self.radial.items.len() as i32 - 1;
                        if let Some(w) = self.control_mut(RADIAL_ITEMS_LIST) {
                            w.selected = next_sel;
                        }
                        self.shell_preview_loaded = false;
                        self.save_radial();
                        self.set_controls();
                        self.enabled();
                        self.job("radial-config", false);
                    }
                }
            }
            return true;
        }
        if id == BTN_RADIAL_ADD_FOLDER {
            if self.radial.items.len() < MAX_RADIAL_ITEMS {
                if let Some(folder) = self.choose_radial_folder() {
                    let name = Path::new(&folder)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Folder");
                    let id_str = format!("folder-{}", self.radial.items.len() + 1);
                    if radial::validate_radial_target("folder", &folder).is_ok() {
                        self.radial
                            .items
                            .push(RadialItem::new(&id_str, name, &folder, "", "folder"));
                        let next_sel = self.radial.items.len() as i32 - 1;
                        if let Some(w) = self.control_mut(RADIAL_ITEMS_LIST) {
                            w.selected = next_sel;
                        }
                        self.save_radial();
                        self.set_controls();
                        self.enabled();
                        self.job("radial-config", false);
                    }
                }
            }
            return true;
        }
        if id == BTN_RADIAL_ADD_PRESET {
            if self.radial.items.len() < MAX_RADIAL_ITEMS {
                const RADIAL_PRESETS: [(&str, &str, &str); 10] = [
                    ("This PC", "action:thispc", "action"),
                    ("Browser", "action:browser", "action"),
                    ("Task Manager", "action:taskmgr", "action"),
                    ("Drive D", "action:drive_d", "action"),
                    ("Settings", "action:settings", "action"),
                    ("Files", "action:explorer", "action"),
                    ("Terminal", "action:terminal", "action"),
                    ("Calculator", "action:calc", "action"),
                    ("Notepad", "action:notepad", "action"),
                    ("Lite Wall", "action:litewall", "action"),
                ];
                let chosen = RADIAL_PRESETS.iter().find(|(_, target, _)| {
                    !self
                        .radial
                        .items
                        .iter()
                        .any(|it| it.target.eq_ignore_ascii_case(target))
                });
                if let Some(&(label, target, kind)) = chosen {
                    let id_str = format!("preset-{}", self.radial.items.len() + 1);
                    self.radial
                        .items
                        .push(RadialItem::new(&id_str, label, target, "", kind));
                    let next_sel = self.radial.items.len() as i32 - 1;
                    if let Some(w) = self.control_mut(RADIAL_ITEMS_LIST) {
                        w.selected = next_sel;
                    }
                    self.save_radial();
                    self.set_controls();
                    self.enabled();
                    self.job("radial-config", false);
                }
            }
            return true;
        }
        if id == BTN_RADIAL_ITEM_UP {
            let sel = self.control(RADIAL_ITEMS_LIST).map(|w| w.selected).unwrap_or(-1);
            if sel > 0 && (sel as usize) < self.radial.items.len() {
                let idx = sel as usize;
                self.radial.items.swap(idx - 1, idx);
                if let Some(w) = self.control_mut(RADIAL_ITEMS_LIST) {
                    w.selected = (idx - 1) as i32;
                }
                self.save_radial();
                self.set_controls();
                self.enabled();
                self.job("radial-config", false);
            }
            return true;
        }
        if id == BTN_RADIAL_ITEM_REMOVE {
            let sel = self.control(RADIAL_ITEMS_LIST).map(|w| w.selected).unwrap_or(-1);
            if sel >= 0 && (sel as usize) < self.radial.items.len() {
                let idx = sel as usize;
                self.radial.items.remove(idx);
                let next_sel = if self.radial.items.is_empty() {
                    -1
                } else {
                    idx.min(self.radial.items.len() - 1) as i32
                };
                if let Some(w) = self.control_mut(RADIAL_ITEMS_LIST) {
                    w.selected = next_sel;
                }
                self.shell_preview_loaded = false;
                self.save_radial();
                self.set_controls();
                self.enabled();
                self.job("radial-config", false);
            }
            return true;
        }
        if id == BTN_RADIAL_RESET {
            self.radial.items = radial::default_items();
            let next_sel = if self.radial.items.is_empty() { -1 } else { 0 };
            if let Some(w) = self.control_mut(RADIAL_ITEMS_LIST) {
                w.selected = next_sel;
            }
            self.shell_preview_loaded = false;
            self.save_radial();
            self.set_controls();
            self.enabled();
            self.job("radial-config", false);
            return true;
        }
        if id == CHK_WGT_ENABLED {
            self.widgets.enabled = !self.widgets.enabled;
            self.save_widgets();
            self.set_controls();
            self.enabled();
            self.job("widgets-config", false);
            return true;
        }
        if id == BTN_WGT_ADD_HTML {
            if let Some(folder) = self.choose_folder_with_title("Select custom HTML/CSS/JS widget folder") {
                match litewall_core::widgets::parse_custom_widget_manifest(Path::new(&folder)) {
                    Ok(manifest) => {
                        if let Some(entry) = litewall_core::widgets::find_catalog("custom_web") {
                            let (wl, wt, ww, wh) = self.primary_work_area_dip();
                            let (x, y) = self.widgets.suggest_position(
                                i32::from(manifest.width),
                                i32::from(manifest.height),
                                ww,
                                wh,
                            );
                            let uid = self.widgets.next_uid("custom_web");
                            let mut inst = litewall_core::widgets::WidgetInstance::from_catalog(
                                entry,
                                uid,
                                wl + x,
                                wt + y,
                            );
                            inst.param = folder;
                            self.widgets.enabled = true;
                            self.widgets.widgets.push(inst);
                            self.wgt_inspect_catalog = false;
                            self.wgt_loaded_uid.clear();
                            let new_sel = self.widgets.widgets.len() as i32 - 1;
                            if let Some(w) = self.control_mut(LST_WGT_ACTIVE) {
                                w.selected = new_sel;
                            }
                            self.save_widgets();
                            self.set_controls();
                            self.enabled();
                            self.job("widgets-config", false);
                        }
                    }
                    Err(err) => {
                        self.selection_error = err.to_string();
                        self.repaint();
                    }
                }
            }
            return true;
        }
        if id == BTN_WGT_LOCK_ALL {
            self.widgets.global_locked = !self.widgets.global_locked;
            self.save_widgets();
            self.set_controls();
            self.enabled();
            if self.widgets.any_active() {
                self.job("widgets-config", false);
            }
            return true;
        }
        if id == BTN_WGT_CAT_ALL {
            self.wgt_category_filter = -1;
            self.wgt_inspect_catalog = true;
            if let Some(w) = self.control_mut(LST_WGT_CATALOG) {
                w.selected = 0;
                w.top = 0;
            }
            self.set_controls();
            self.enabled();
            return true;
        }
        if let Some(idx) = wgt_cat_index(id) {
            self.wgt_category_filter = if self.wgt_category_filter == idx { -1 } else { idx };
            self.wgt_inspect_catalog = true;
            if let Some(w) = self.control_mut(LST_WGT_CATALOG) {
                w.selected = 0;
                w.top = 0;
            }
            self.set_controls();
            self.enabled();
            return true;
        }
        if id == BTN_WGT_ADD {
            self.add_selected_catalog_widget();
            return true;
        }
        if id == BTN_WGT_STARTER {
            let (wl, wt, ww, wh) = self.primary_work_area_dip();
            let mut pack = WidgetsSettings::starter_pack(ww, wh);
            for w in &mut pack.widgets {
                w.x += wl;
                w.y += wt;
            }
            self.widgets = pack;
            self.wgt_loaded_uid.clear();
            self.wgt_inspect_catalog = false;
            if let Some(w) = self.control_mut(LST_WGT_ACTIVE) {
                w.selected = 0;
                w.top = 0;
            }
            self.save_widgets();
            self.set_controls();
            self.enabled();
            self.job("widgets-config", false);
            return true;
        }
        if id == BTN_WGT_TOGGLE_VIS {
            if let Some(idx) = self.selected_widget_index() {
                self.wgt_inspect_catalog = false;
                self.widgets.widgets[idx].enabled = !self.widgets.widgets[idx].enabled;
                self.save_widgets();
                self.set_controls();
                self.enabled();
                self.job("widgets-config", false);
            }
            return true;
        }
        if id == BTN_WGT_REMOVE {
            if let Some(idx) = self.selected_widget_index() {
                self.widgets.widgets.remove(idx);
                self.wgt_loaded_uid.clear();
                let next_sel = if self.widgets.widgets.is_empty() {
                    -1
                } else {
                    idx.min(self.widgets.widgets.len() - 1) as i32
                };
                if let Some(w) = self.control_mut(LST_WGT_ACTIVE) {
                    w.selected = next_sel;
                }
                self.save_widgets();
                self.set_controls();
                self.enabled();
                self.job("widgets-config", false);
            }
            return true;
        }
        if id == BTN_WGT_CLEAR_ALL {
            self.widgets.widgets.clear();
            self.widgets.enabled = false;
            self.wgt_loaded_uid.clear();
            if let Some(w) = self.control_mut(LST_WGT_ACTIVE) {
                w.selected = -1;
                w.top = 0;
            }
            self.save_widgets();
            self.set_controls();
            self.enabled();
            self.job("widgets-config", false);
            return true;
        }
        if id == CHK_WGT_LOCK_ONE {
            if let Some(idx) = self.selected_widget_index() {
                self.widgets.widgets[idx].locked = !self.widgets.widgets[idx].locked;
                self.save_widgets();
                self.set_controls();
                self.enabled();
                if self.widgets.any_active() {
                    self.job("widgets-config", false);
                }
            }
            return true;
        }
        if id == CHK_WGT_AUTO_SNAP {
            if let Some(idx) = self.selected_widget_index() {
                self.widgets.widgets[idx].auto_snap = !self.widgets.widgets[idx].auto_snap;
                self.save_widgets();
                self.set_controls();
                self.enabled();
                if self.widgets.any_active() {
                    self.job("widgets-config", false);
                }
            }
            return true;
        }
        if id == BTN_WGT_SNAP_CENTER {
            if let Some(idx) = self.selected_widget_index() {
                self.wgt_inspect_catalog = false;
                let (wl, wt, ww, wh) = self.primary_work_area_dip();
                let (sw, sh) = self.widgets.widgets[idx].scaled_size();
                let (nx, ny) = snap_position("center", i32::from(sw), i32::from(sh), wl, wt, ww, wh);
                self.widgets.widgets[idx].x = nx;
                self.widgets.widgets[idx].y = ny;
                self.save_widgets();
                self.set_controls();
                self.enabled();
                if self.widgets.any_active() {
                    self.job("widgets-config", false);
                }
            }
            return true;
        }
        if (BTN_WGT_SURF_BASE..BTN_WGT_SURF_BASE + WGT_UI_SURFACES.len() as i32).contains(&id) {
            let sidx = (id - BTN_WGT_SURF_BASE) as usize;
            if let Some(&(surface_id, _)) = WGT_UI_SURFACES.get(sidx) {
                if let Some(idx) = self.selected_widget_index() {
                    self.wgt_inspect_catalog = false;
                    let w = &mut self.widgets.widgets[idx];
                    w.surface = surface_id.into();
                    if surface_id == "clear" && w.opacity_pct == 85 {
                        w.opacity_pct = 0;
                    } else if matches!(surface_id, "glass" | "nothing") && w.opacity_pct == 0 {
                        w.opacity_pct = 85;
                    } else if surface_id == "auto" {
                        if let Some(entry) = find_catalog(&w.kind) {
                            w.opacity_pct = if entry.default_surface == "clear" { 0 } else { 85 };
                        }
                    }
                    self.save_widgets();
                    self.set_controls();
                    self.enabled();
                    if self.widgets.any_active() {
                        self.job("widgets-config", false);
                    }
                }
            }
            return true;
        }
        if (BTN_WGT_ACCENT_BASE..BTN_WGT_ACCENT_BASE + WIDGET_ACCENT_PRESETS.len() as i32)
            .contains(&id)
        {
            let aidx = (id - BTN_WGT_ACCENT_BASE) as usize;
            if let Some(&(_, rgb)) = WIDGET_ACCENT_PRESETS.get(aidx) {
                if let Some(idx) = self.selected_widget_index() {
                    self.wgt_inspect_catalog = false;
                    self.widgets.widgets[idx].accent_rgb = rgb;
                    self.save_widgets();
                    self.set_controls();
                    self.enabled();
                    if self.widgets.any_active() {
                        self.job("widgets-config", false);
                    }
                }
            }
            return true;
        }
        if id == BTN_WGT_PARAM_SAVE {
            self.edit_commit(EDT_WGT_PARAM);
            return true;
        }
        if id == BTN_WGT_PARAM_BROWSE {
            if let Some(idx) = self.selected_widget_index() {
                self.wgt_inspect_catalog = false;
                let kind = self.widgets.widgets[idx].kind.clone();
                if litewall_core::widgets::is_clock_format_widget(&kind) {
                    if let Some(w) = self.widgets.widgets.get_mut(idx) {
                        let next_12h = !litewall_core::widgets::parse_is_12h_param(&w.param);
                        w.param = if next_12h { "12h" } else { "24h" }.into();
                        self.wgt_loaded_uid.clear();
                        self.save_widgets();
                        self.set_controls();
                        self.enabled();
                        if self.widgets.any_active() {
                            self.job("widgets-config", false);
                        }
                    }
                    return true;
                }
                let picked = if kind == "photo_frame" {
                    self.choose_widget_image()
                } else if kind == "app_dock" {
                    self.choose_radial_app()
                } else {
                    None
                };
                if let Some(path) = picked {
                    if let Some(w) = self.widgets.widgets.get_mut(idx) {
                        if kind == "photo_frame" {
                            w.param = path;
                        } else {
                            let combined = if w.param.trim().is_empty() {
                                path
                            } else {
                                format!("{}, {}", w.param.trim(), path)
                            };
                            if combined.len() <= 260 {
                                w.param = combined;
                            }
                        }
                        self.wgt_loaded_uid.clear();
                        self.save_widgets();
                        self.set_controls();
                        self.enabled();
                        if self.widgets.any_active() {
                            self.job("widgets-config", false);
                        }
                    }
                }
            }
            return true;
        }
        if id == BTN_WGT_PARAM_RESET {
            if let Some(idx) = self.selected_widget_index() {
                self.wgt_inspect_catalog = false;
                let default_param = find_catalog(&self.widgets.widgets[idx].kind)
                    .map(|e| e.default_param)
                    .unwrap_or("");
                self.widgets.widgets[idx].param = default_param.into();
                self.wgt_loaded_uid.clear();
                self.save_widgets();
                self.set_controls();
                self.enabled();
                if self.widgets.any_active() {
                    self.job("widgets-config", false);
                }
            }
            return true;
        }
        if (BTN_PL_QUICK_MANUAL..=BTN_PL_QUICK_12H).contains(&id) {
            let secs = match id {
                BTN_PL_QUICK_30M => 1800,
                BTN_PL_QUICK_1H => 3600,
                BTN_PL_QUICK_6H => 21600,
                BTN_PL_QUICK_12H => 43200,
                _ => 0,
            };
            let chosen_id = self
                .selected_playlist()
                .map(|p| p.id.clone())
                .unwrap_or_default();
            if let Some(pl) = self.selected_playlist_mut() {
                pl.seconds = secs;
                if secs == 0 {
                    if matches!(pl.rotation_mode.as_str(), "interval" | "") {
                        pl.rotation_mode = "manual".into();
                    }
                } else if matches!(pl.rotation_mode.as_str(), "manual" | "") {
                    pl.rotation_mode = "interval".into();
                }
            }
            self.save_playlists();
            self.refresh_playlists(&chosen_id);
            return true;
        }
        if id == BTN_WGT_SAVE_PRESET || id == BTN_WGT_LINK_PRESET {
            let preset_name = if !self.path.is_empty() {
                paths::file_name(&self.path)
            } else {
                "Default".into()
            };
            let store_path = self.directory.join("widget-presets.json");
            let mut store = fileio::read_json(&store_path, fileio::MESSAGE_LIMIT)
                .ok()
                .and_then(|v| WidgetPresetStore::parse(&v).ok())
                .unwrap_or_default();
            if id == BTN_WGT_SAVE_PRESET {
                store.save_preset(&preset_name, self.widgets.widgets.clone());
                let _ = fileio::write_json(&store_path, &store.json());
                if let Some(idx) = self.library.find(&self.path) {
                    self.library.entries[idx].set("widget_preset", preset_name.clone());
                    let _ = self.library.save();
                }
                self.set(
                    LBL_WGT_STATUS,
                    &format!("Saved & linked preset '{preset_name}'"),
                );
            } else if let Some(idx) = self.library.find(&self.path) {
                let current_link = text(&self.library.entries[idx], "widget_preset", "");
                if current_link.is_empty() {
                    if store.find(&preset_name).is_none() && !self.widgets.widgets.is_empty() {
                        store.save_preset(&preset_name, self.widgets.widgets.clone());
                        let _ = fileio::write_json(&store_path, &store.json());
                    }
                    self.library.entries[idx].set("widget_preset", preset_name.clone());
                    self.set(LBL_WGT_STATUS, &format!("Linked preset '{preset_name}'"));
                } else {
                    self.library.entries[idx].set("widget_preset", "");
                    self.set(LBL_WGT_STATUS, "Unlinked wallpaper widget preset");
                }
                let _ = self.library.save();
            }
            self.repaint();
            return true;
        }
        if id == AUTO_OPTIMIZE_TOGGLE {
            self.toggle_auto_optimize();
            return true;
        }
        if id == CHK_REPLACE_UNCOMPRESSED {
            self.replace_uncompressed_on_optimize = !self.replace_uncompressed_on_optimize;
            self.save();
            self.set_controls();
            self.repaint();
            return true;
        }
        if id == BTN_REMOVE_DUPLICATES {
            let prev_path = self.path.clone();
            let redirect = self
                .library
                .entries
                .iter()
                .find(|e| text(e, "original_path", "") == prev_path && !text(e, "path", "").is_empty())
                .map(|e| text(e, "path", ""));
            let removed = deduplicate_optimized_entries(&mut self.library.entries);
            if removed > 0 {
                if let Some(new_p) = redirect {
                    self.path = new_p;
                    self.save();
                }
                let _ = self.library.save();
                self.refresh_library();
                self.set(
                    STATUS_DETAIL,
                    &format!(
                        "Removed {removed} uncompressed duplicate{} from Library (original files on disk untouched)",
                        if removed == 1 { "" } else { "s" }
                    ),
                );
            } else {
                self.set(STATUS_DETAIL, "No uncompressed duplicate entries found in Library");
            }
            self.enabled();
            self.repaint();
            return true;
        }
        if id == HOTKEYS_TOGGLE {
            self.settings.behavior.hotkeys = !self.settings.behavior.hotkeys;
            self.set_controls();
            self.save();
            if self.running {
                self.job("settings", false);
            }
            self.repaint();
            return true;
        }
        if id == PAUSE_APPS_SAVE {
            self.commit_pause_apps();
            return true;
        }
        if id == PAUSE_APPS_CYCLE {
            const PRESETS: [&str; 4] = [
                "",
                "obs64.exe, blender.exe, premiere.exe",
                "obs64.exe, blender.exe, premiere.exe, davinciresolve.exe, afterfx.exe",
                "code.exe, devenv.exe, obs64.exe",
            ];
            let current = format_pause_apps_csv(&self.settings.behavior.pause_apps);
            let idx = PRESETS
                .iter()
                .position(|&p| p.eq_ignore_ascii_case(&current))
                .map(|i| (i + 1) % PRESETS.len())
                .unwrap_or(1);
            self.settings.behavior.pause_apps = parse_pause_apps_csv(PRESETS[idx]);
            let next_csv = format_pause_apps_csv(&self.settings.behavior.pause_apps);
            if let Some(widget) = self.control_mut(PAUSE_APPS_EDIT) {
                widget.text = next_csv;
                widget.select_all = false;
            }
            self.set_controls();
            self.save();
            if self.running {
                self.job("settings", false);
            }
            self.repaint();
            return true;
        }
        if id == SET_DAY_WALLPAPER || id == SET_NIGHT_WALLPAPER {
            if self.path.is_empty() || !Path::new(&self.path).is_file() {
                self.selection_error = "Select a wallpaper from the library first.".into();
                self.repaint();
                return true;
            }
            let mut poster = text(&self.preview, "poster", "");
            if poster.is_empty() {
                poster = self
                    .selected_library()
                    .map(|idx| text(&self.library.entries[idx], "poster", ""))
                    .unwrap_or_default();
            }
            if poster.is_empty() && litewall_core::config::infer_media_kind(&self.path) != "video" {
                poster = self.path.clone();
            }
            if id == SET_DAY_WALLPAPER {
                self.settings.behavior.day_path = self.path.clone();
                self.settings.behavior.day_poster = poster;
            } else {
                self.settings.behavior.night_path = self.path.clone();
                self.settings.behavior.night_poster = poster;
            }
            self.set_controls();
            self.enabled();
            self.save();
            if self.running {
                self.job("settings", false);
            }
            self.repaint();
            return true;
        }
        if id == CLEAR_DAY_WALLPAPER || id == CLEAR_NIGHT_WALLPAPER {
            if id == CLEAR_DAY_WALLPAPER {
                self.settings.behavior.day_path.clear();
                self.settings.behavior.day_poster.clear();
            } else {
                self.settings.behavior.night_path.clear();
                self.settings.behavior.night_poster.clear();
            }
            self.set_controls();
            self.enabled();
            self.save();
            if self.running {
                self.job("settings", false);
            }
            self.repaint();
            return true;
        }
        if id == REFRESH_STATUS {
            self.job("status", true);
            return true;
        }
        if id == STARTUP_BUTTON {
            let target = !self.startup_enabled;
            self.pending_startup_target = Some(target);
            self.job("startup-toggle", false);
            return true;
        }
        if id == FAVORITE_BUTTON || id == PIN_BUTTON {
            if let Some(index) = self.selected_library() {
                let key = if id == FAVORITE_BUTTON {
                    "favorite"
                } else {
                    "pinned"
                };
                let value = flag(&self.library.entries[index], key);
                self.library.entries[index].set(key, !value);
                let _ = self.library.save();
                self.refresh_library();
            }
            return true;
        }
        if id == LIBRARY_UP || id == LIBRARY_DOWN {
            if let Some(index) = self.selected_library() {
                let target = index as i32 + if id == LIBRARY_UP { -1 } else { 1 };
                if target >= 0 && (target as usize) < self.library.entries.len() {
                    self.library.entries.swap(index, target as usize);
                    if let Some(widget) = self.control_mut(SORT_COMBO) {
                        widget.selected = 0;
                    }
                    let _ = self.library.save();
                    self.refresh_library();
                }
            }
            return true;
        }
        if id == PLAYLIST_CREATE {
            if self.playlists.len() >= 16 {
                self.selection_error = "Maximum 16 playlists".into();
                return true;
            }
            let name = self
                .control(PLAYLIST_NAME)
                .map(|widget| widget.text.clone())
                .unwrap_or_default();
            let mut playlist = Playlist::default();
            playlist.id = guid_string();
            playlist.name = if name.is_empty() {
                "New playlist".into()
            } else {
                name
            };
            playlist.looped = true;
            self.playlists.push(playlist.clone());
            self.save_playlists();
            self.refresh_playlists(&playlist.id);
            return true;
        }
        if (PLAYLIST_RENAME..=PLAYLIST_NEXT).contains(&id) {
            let chosen = self.selected_playlist().map(|playlist| playlist.id.clone());
            let Some(chosen_id) = chosen else {
                self.selection_error = "Create or select a playlist first".into();
                return true;
            };
            match id {
                PLAYLIST_RENAME => {
                    let name = self
                        .control(PLAYLIST_NAME)
                        .map(|widget| widget.text.clone())
                        .unwrap_or_default();
                    if name.is_empty() {
                        self.selection_error = "Playlist name is required".into();
                    } else if let Some(playlist) = self.selected_playlist_mut() {
                        playlist.name = name;
                    }
                }
                PLAYLIST_DELETE => {
                    self.playlists.retain(|playlist| playlist.id != chosen_id);
                }
                PLAYLIST_ADD => {
                    if let Some(index) = self.selected_library() {
                        let source = text(&self.library.entries[index], "path", "");
                        if let Some(playlist) = self.selected_playlist_mut() {
                            if playlist.items.len() >= PLAYLIST_ITEM_LIMIT {
                                self.selection_error =
                                    format!("Playlist limit is {PLAYLIST_ITEM_LIMIT} items");
                            } else if !playlist.items.contains(&source) {
                                playlist.items.push(source);
                            }
                        }
                    }
                }
                PLAYLIST_REMOVE | PLAYLIST_UP | PLAYLIST_DOWN => {
                    let selected = self
                        .control(PLAYLIST_ITEMS)
                        .map(|widget| widget.selected)
                        .unwrap_or(-1);
                    if selected >= 0 {
                        if let Some(playlist) = self.selected_playlist_mut() {
                            let selected = selected as usize;
                            if selected < playlist.items.len() {
                                if id == PLAYLIST_REMOVE {
                                    playlist.items.remove(selected);
                                } else {
                                    let target =
                                        selected as i32 + if id == PLAYLIST_UP { -1 } else { 1 };
                                    if target >= 0 && (target as usize) < playlist.items.len() {
                                        playlist.items.swap(selected, target as usize);
                                    }
                                }
                            }
                        }
                    }
                }
                PLAYLIST_SAVE => {
                    self.edit_commit(PLAYLIST_INTERVAL);
                }
                PLAYLIST_SHUFFLE => {
                    if let Some(playlist) = self.selected_playlist_mut() {
                        playlist.shuffle = !playlist.shuffle;
                    }
                }
                PLAYLIST_LOOP => {
                    if let Some(playlist) = self.selected_playlist_mut() {
                        playlist.looped = !playlist.looped;
                    }
                }
                PLAYLIST_START | PLAYLIST_PREVIOUS | PLAYLIST_NEXT => {
                    self.edit_commit(PLAYLIST_INTERVAL);
                    self.save_playlists();
                    if id == PLAYLIST_START {
                        if let Some(playlist) = self.selected_playlist().cloned() {
                            if playlist.items.is_empty() {
                                self.selection_error = "Add wallpapers to this playlist".into();
                            } else if self.running {
                                self.job("playlist", false);
                            } else if let Some(index) = self.library.find(&playlist.items[0]) {
                                self.select_library(index, false);
                                self.job("apply-playlist", false);
                            } else {
                                self.selection_error =
                                    "Playlist item is missing from the library".into();
                            }
                        }
                    } else {
                        self.job(
                            if id == PLAYLIST_PREVIOUS {
                                "previous"
                            } else {
                                "next"
                            },
                            false,
                        );
                    }
                    return true;
                }
                _ => {}
            }
            self.save_playlists();
            self.refresh_playlists(&chosen_id);
            return true;
        }
        let optimizer = self.optimizer_state();
        if id == CANCEL_CONVERSION {
            if optimizer.cancel {
                self.cancel.store(true, Ordering::Relaxed);
                self.set(OPTIMIZATION_INFO, "Cancelling offline conversion…");
            }
            return true;
        }
        if id == RELINK_SOURCE {
            if optimizer.relink && optimizer.original >= 0 {
                let index = optimizer.original as usize;
                self.relinking = text(&self.library.entries[index], "path", "");
                self.relink_selection = self.path.clone();
                self.choose();
            }
            return true;
        }
        if id == PLAY_ORIGINAL || id == PLAY_PREPARED {
            let target = if id == PLAY_ORIGINAL {
                optimizer.play_original.then_some(optimizer.original)
            } else {
                optimizer.play_prepared.then_some(optimizer.prepared)
            };
            if let Some(target) = target.filter(|index| *index >= 0) {
                // Remember the choice with the wallpaper so every later Apply honors it.
                if let Ok(original) = usize::try_from(optimizer.original) {
                    self.library.entries[original].set(KEEP_ORIGINAL, id == PLAY_ORIGINAL);
                    let _ = self.library.save();
                }
                self.select_library(target as usize, true);
            }
            return true;
        }
        if id == REMOVE_PREPARED {
            if !optimizer.remove || optimizer.original < 0 {
                return true;
            }
            let index = optimizer.original as usize;
            let original = text(&self.library.entries[index], "path", "");
            let copy = text(&self.library.entries[index], "prepared_path", "");
            let prepared_root = std::fs::canonicalize(self.directory.join("Prepared")).ok();
            let target = std::fs::canonicalize(&copy).ok();
            if let (Some(prepared), Some(target)) = (prepared_root, target) {
                if target.parent() == Some(prepared.as_path()) {
                    if let Err(error) = std::fs::remove_file(&target) {
                        self.set(
                            OPTIMIZATION_INFO,
                            &format!("Prepared copy could not be removed: {error}"),
                        );
                        return true;
                    }
                    if let Some(entry) = self.library.find(&copy) {
                        self.library.remove(entry);
                    }
                    let restored = unlink_prepared_copy(&mut self.library.entries, &original);
                    let _ = self.library.save();
                    self.refresh_library();
                    if self.path == copy {
                        if let Some(index) = restored {
                            self.select_library(index, false);
                        }
                    }
                    self.set(
                        OPTIMIZATION_INFO,
                        "Prepared copy removed. Original file and library entry retained.",
                    );
                }
            }
            return true;
        }
        if id == OPTIMIZE_BUTTON {
            if optimizer.analyze {
                let original = text(&self.preview, "original_path", "");
                if !original.is_empty() {
                    if let Some(index) = self.library.find(&original) {
                        self.select_library(index, false);
                    }
                }
                self.job("analyze", false);
            }
            return true;
        }
        if id == CONVERT_BUTTON {
            if optimizer.convert {
                self.job("convert", false);
            }
            return true;
        }
        false
    }

    fn add_selected_catalog_widget(&mut self) {
        if self.widgets.widgets.len() >= MAX_WIDGETS {
            return;
        }
        let cat_sel = self
            .control(LST_WGT_CATALOG)
            .map(|w| w.selected)
            .unwrap_or(-1);
        if cat_sel < 0 {
            return;
        }
        let Some(&entry_idx) = self.wgt_catalog_view.get(cat_sel as usize) else {
            return;
        };
        let Some(entry) = WIDGET_CATALOG.get(entry_idx) else {
            return;
        };
        let uid = self.widgets.next_uid(entry.slug);
        let (wl, wt, ww, wh) = self.primary_work_area_dip();
        let (sx, sy) = self.widgets.suggest_position(
            i32::from(entry.default_w),
            i32::from(entry.default_h),
            ww,
            wh,
        );
        self.widgets
            .widgets
            .push(WidgetInstance::from_catalog(entry, uid, wl + sx, wt + sy));
        self.widgets.enabled = true;
        self.wgt_loaded_uid.clear();
        self.wgt_inspect_catalog = false;
        let next_sel = self.widgets.widgets.len() as i32 - 1;
        if let Some(w) = self.control_mut(LST_WGT_ACTIVE) {
            w.selected = next_sel;
        }
        self.save_widgets();
        self.set_controls();
        self.enabled();
        self.job("widgets-config", false);
    }

    fn ensure_radial_icons(&mut self) {
        for item in &self.radial.items {
            let key = format!("{}|{}", item.kind, item.target);
            if self.radial_icon_cache.contains_key(&key) {
                continue;
            }
            let icon = litewall_win::shell_icons::resolve_icon_source(item)
                .and_then(|src| litewall_win::shell_icons::extract_shell_icon(&src))
                .map(Arc::new);
            self.radial_icon_cache.insert(key, icon);
        }
    }

    fn ensure_shell_preview_icons(&mut self) {
        if self.shell_preview_loaded {
            return;
        }
        self.shell_preview_loaded = true;
        let old = std::mem::take(&mut self.shell_preview_icons);
        for (_, opt) in old {
            if let Some(still) = opt {
                if !self
                    .radial_icon_cache
                    .values()
                    .any(|r| r.as_ref().is_some_and(|s| s.id == still.id))
                {
                    self.canvas.remove_image(still.id);
                }
            }
        }
        const CORE_SHELL: [(&str, &str); 8] = [
            ("Files", "action:explorer"),
            ("Browser", "action:browser"),
            ("Terminal", "action:terminal"),
            ("Settings", "action:settings"),
            ("Notepad", "action:notepad"),
            ("LiteWall", "action:litewall"),
            ("TaskMgr", "action:taskmgr"),
            ("Calc", "action:calc"),
        ];
        let mut out: Vec<(String, Option<Arc<Still>>)> = Vec::with_capacity(12);
        let mut seen_targets = std::collections::HashSet::new();
        for (label, target) in CORE_SHELL {
            let item = RadialItem::new(label, label, target, "", "action");
            let icon = litewall_win::shell_icons::resolve_icon_source(&item)
                .and_then(|src| {
                    seen_targets.insert(src.to_ascii_lowercase());
                    litewall_win::shell_icons::extract_shell_icon(&src)
                })
                .map(Arc::new);
            out.push((label.to_string(), icon));
        }
        for item in &self.radial.items {
            if out.len() >= 12 {
                break;
            }
            if item.kind != "app" {
                continue;
            }
            if seen_targets.contains(&item.target.to_ascii_lowercase()) {
                continue;
            }
            let key = format!("{}|{}", item.kind, item.target);
            let icon = if let Some(cached) = self.radial_icon_cache.get(&key) {
                cached.clone()
            } else {
                let extracted = litewall_win::shell_icons::resolve_icon_source(item)
                    .and_then(|src| litewall_win::shell_icons::extract_shell_icon(&src))
                    .map(Arc::new);
                self.radial_icon_cache.insert(key, extracted.clone());
                extracted
            };
            seen_targets.insert(item.target.to_ascii_lowercase());
            out.push((item.label.clone(), icon));
        }
        self.shell_preview_icons = out;
    }

    fn choose_lock_screen_wallpaper(&mut self) {
        let mut buffer = vec![0u16; 1024];
        let filter: Vec<u16> =
            "Wallpapers (Images & Videos)\0*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.gif;*.mp4;*.mkv;*.webm;*.mov;*.avi;*.wmv\0Images\0*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.gif\0Videos\0*.mp4;*.mkv;*.webm;*.mov;*.avi;*.wmv\0All files\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide("Choose a Lock Screen wallpaper (image or video)");
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.window,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buffer.as_mut_ptr()),
            nMaxFile: buffer.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER,
            ..Default::default()
        };
        if !unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
            return;
        }
        let end = buffer.iter().position(|u| *u == 0).unwrap_or(0);
        let picked = String::from_utf16_lossy(&buffer[..end]);
        if picked.is_empty() {
            return;
        }
        let src = Path::new(&picked);
        let ext = src
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_direct_img = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp");
        let mut warn_note = String::new();
        let custom_poster = if is_direct_img {
            picked.clone()
        } else {
            let dir = paths::poster_directory().unwrap_or_else(|_| self.directory.join("posters"));
            let _ = std::fs::create_dir_all(&dir);
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let out_name = format!("lock-custom-{stamp}.png");
            let out = dir.join(&out_name);
            match media_jobs::make_lock_poster(src, &out) {
                Ok(info) => {
                    let compat = text(&info, "compatibility", "Native");
                    if compat != "Native" {
                        let reason = text(&info, "compatibility_reason", "");
                        warn_note = if reason.is_empty() {
                            format!("Warning: {compat}")
                        } else {
                            reason
                        };
                    }
                    if let Ok(entries) = std::fs::read_dir(&dir) {
                        for entry in entries.flatten() {
                            let name = entry.file_name().to_string_lossy().to_string();
                            if name.starts_with("lock-custom")
                                && name.ends_with(".png")
                                && name != out_name
                            {
                                let _ = std::fs::remove_file(entry.path());
                            }
                        }
                    }
                    out.to_string_lossy().to_string()
                }
                Err(err) => {
                    self.lock_screen_status_text = format!("Could not read Lock wallpaper: {err}");
                    self.set_controls();
                    self.repaint();
                    return;
                }
            }
        };
        self.lock_screen.sync_source = "custom".into();
        self.lock_screen.custom_path = picked.clone();
        self.lock_screen.custom_poster = custom_poster.clone();
        self.ls_custom_preview = imaging::read_still(Path::new(&custom_poster), 640, 360)
            .ok()
            .map(Arc::new);
        self.lock_screen_status_text = if !warn_note.is_empty() {
            format!("{} · {}", paths::file_name(&picked), warn_note)
        } else {
            format!(
                "Lock wallpaper set to {} · Syncing Win+L (Ctrl+Alt+L for Live Lock)",
                paths::file_name(&picked)
            )
        };
        self.save_lock_screen();
        self.set_controls();
        self.enabled();
        self.job("lock-screen-config", false);
        self.repaint();
    }

    fn choose_radial_app(&self) -> Option<String> {
        let mut buffer = vec![0u16; 1024];
        let filter: Vec<u16> =
            "Applications & Shortcuts\0*.exe;*.lnk;*.bat;*.cmd\0All files\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide("Choose an application or shortcut for Radial Wheel");
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.window,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buffer.as_mut_ptr()),
            nMaxFile: buffer.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NODEREFERENCELINKS | OFN_EXPLORER,
            ..Default::default()
        };
        if !unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
            return None;
        }
        let end = buffer.iter().position(|u| *u == 0).unwrap_or(0);
        let path = String::from_utf16_lossy(&buffer[..end]);
        (!path.is_empty()).then_some(path)
    }

    fn trigger_web_modal_preview(&mut self) {
        let Ok(src) = parse_web_source(&self.web_url_input) else {
            self.web_modal_preview_gen = self.web_modal_preview_gen.wrapping_add(1);
            self.web_modal_preview_key.clear();
            self.web_modal_preview_loading = false;
            self.web_modal_preview_still = None;
            self.web_modal_preview_title.clear();
            self.web_modal_preview_poster.clear();
            return;
        };
        if self.web_modal_preview_key == src.raw_url
            && (self.web_modal_preview_loading || self.web_modal_preview_still.is_some())
        {
            return;
        }
        self.web_modal_preview_gen = self.web_modal_preview_gen.wrapping_add(1);
        let gen = self.web_modal_preview_gen;
        let key = src.raw_url.clone();
        self.web_modal_preview_key = key.clone();
        self.web_modal_preview_loading = true;
        self.web_modal_preview_still = None;
        self.web_modal_preview_title = src.title.clone();
        self.web_modal_preview_poster.clear();
        let rx = self.web_modal_preview_rx.clone();
        let hwnd_raw = self.window.0 as isize;
        let lib_dir = self.library.directory.clone();
        std::thread::spawn(move || {
            let _com = JobApartment::new();
            let cache_png = lib_dir.join(format!("{}.png", guid_string()));
            let (title, poster, still) = match media_jobs::make_web_preview(&key, &cache_png) {
                Ok(meta) => {
                    let t = text(&meta, "name", "");
                    let p = text(&meta, "poster", "");
                    let s = if !p.is_empty() {
                        imaging::read_still(Path::new(&p), 640, 360).ok().map(Arc::new)
                    } else {
                        None
                    };
                    (t, p, s)
                }
                Err(_) => (String::new(), String::new(), None),
            };
            if let Ok(mut guard) = rx.lock() {
                *guard = Some((gen, key, title, poster, still));
            }
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WEB_MODAL_PREVIEW_MSG,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    fn submit_web_url_modal(&mut self, apply_now: bool) {
        let Ok(src) = parse_web_source(&self.web_url_input) else {
            return;
        };
        let mut entry = Json::object();
        let reused_preview = self.web_modal_preview_key == src.raw_url
            && !self.web_modal_preview_poster.is_empty()
            && Path::new(&self.web_modal_preview_poster).is_file();
        let title = if reused_preview && !self.web_modal_preview_title.is_empty() {
            self.web_modal_preview_title.clone()
        } else {
            src.title.clone()
        };
        entry
            .set("path", src.raw_url.clone())
            .set("name", title)
            .set("kind", "web");
        if reused_preview {
            entry
                .set("poster", self.web_modal_preview_poster.clone())
                .set("width", 1920.0)
                .set("height", 1080.0)
                .set("fps", 60.0)
                .set("codec", if src.is_youtube { "YouTube" } else { "Web" })
                .set("compatibility", "WebView2")
                .set("preview_available", true)
                .set("revision", "web-v1")
                .set("compatibility_version", 7);
        }
        if let Err(err) = self.library.upsert(entry) {
            self.selection_error = err.to_string();
            self.web_url_modal_open = false;
            self.repaint();
            return;
        }
        let _ = self.library.save();
        self.web_url_modal_open = false;
        self.web_url_hover = 0;
        self.web_url_pressed = 0;
        self.selection_error.clear();
        self.refresh_library();
        if let Some(idx) = self.library.find(&src.raw_url) {
            self.select_library(idx, apply_now);
        }
        self.set_controls();
        self.enabled();
        self.repaint();
    }

    fn choose_local_html_for_modal(&mut self) {
        let mut buffer = vec![0u16; 32768];
        let filter: Vec<u16> = "HTML wallpapers (*.html;*.htm)\0*.html;*.htm\0All files\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = to_wide("Choose a local HTML wallpaper");
        let default_ext = to_wide("html");
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.window,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buffer.as_mut_ptr()),
            nMaxFile: buffer.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            lpstrDefExt: PCWSTR(default_ext.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER,
            ..Default::default()
        };
        if unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
            let end = buffer.iter().position(|u| *u == 0).unwrap_or(0);
            let path = String::from_utf16_lossy(&buffer[..end]);
            if !path.is_empty() {
                self.web_url_input = path;
                self.trigger_web_modal_preview();
                self.repaint();
            }
        }
    }

    fn choose_folder_with_title(&self, dialog_title: &str) -> Option<String> {
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let opts = dialog.GetOptions().ok()?;
            dialog
                .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
                .ok()?;
            let title = to_wide(dialog_title);
            let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
            if dialog.Show(Some(self.window)).is_err() {
                return None;
            }
            let item = dialog.GetResult().ok()?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let mut len = 0usize;
            while *pwstr.0.add(len) != 0 {
                len += 1;
            }
            let path = String::from_utf16_lossy(std::slice::from_raw_parts(pwstr.0, len));
            CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
            (!path.is_empty()).then_some(path)
        }
    }

    fn choose_radial_folder(&self) -> Option<String> {
        self.choose_folder_with_title("Choose a folder for Radial Wheel")
    }

    fn save_playlists(&mut self) {
        self.edit_commit(PLAYLIST_NAME);
        let mut array = Json::array();
        for playlist in &self.playlists {
            array.push(playlist.json());
        }
        let _ = fileio::write_json(&self.directory.join("playlists.json"), &array);
    }

    fn choose_media_files_dialog(&self) -> Option<Vec<String>> {
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let opts = dialog.GetOptions().ok()?;
            dialog
                .SetOptions(
                    opts | FOS_ALLOWMULTISELECT
                        | FOS_FILEMUSTEXIST
                        | FOS_PATHMUSTEXIST
                        | FOS_FORCEFILESYSTEM,
                )
                .ok()?;
            let n1 = to_wide("Media files (Video, GIF, Image)");
            let s1 = to_wide("*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm;*.gif;*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.tif;*.tiff");
            let n2 = to_wide("Video files");
            let s2 = to_wide("*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm");
            let n3 = to_wide("GIF & Images");
            let s3 = to_wide("*.gif;*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.tif;*.tiff");
            let n4 = to_wide("All files");
            let s4 = to_wide("*.*");
            let filters = [
                COMDLG_FILTERSPEC {
                    pszName: PCWSTR(n1.as_ptr()),
                    pszSpec: PCWSTR(s1.as_ptr()),
                },
                COMDLG_FILTERSPEC {
                    pszName: PCWSTR(n2.as_ptr()),
                    pszSpec: PCWSTR(s2.as_ptr()),
                },
                COMDLG_FILTERSPEC {
                    pszName: PCWSTR(n3.as_ptr()),
                    pszSpec: PCWSTR(s3.as_ptr()),
                },
                COMDLG_FILTERSPEC {
                    pszName: PCWSTR(n4.as_ptr()),
                    pszSpec: PCWSTR(s4.as_ptr()),
                },
            ];
            let _ = dialog.SetFileTypes(&filters);
            let title = to_wide(if self.relinking.is_empty() {
                "Choose local wallpaper media files"
            } else {
                "Relink the missing wallpaper"
            });
            let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
            if dialog.Show(Some(self.window)).is_err() {
                return Some(Vec::new());
            }
            let results = dialog.GetResults().ok()?;
            let count = results.GetCount().ok()?;
            let mut paths = Vec::with_capacity(count as usize);
            for i in 0..count {
                if let Ok(item) = results.GetItemAt(i) {
                    if let Ok(pwstr) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                        let mut len = 0usize;
                        while *pwstr.0.add(len) != 0 {
                            len += 1;
                        }
                        let path =
                            String::from_utf16_lossy(std::slice::from_raw_parts(pwstr.0, len));
                        CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
                        if !path.is_empty() {
                            paths.push(path);
                        }
                    }
                }
            }
            Some(paths)
        }
    }

    fn choose_import_folder(&mut self) {
        let Some(folder) = self.choose_folder_with_title("Import all wallpapers from folder")
        else {
            return;
        };
        let paths = scan_supported_media_in_folder(Path::new(&folder), LIMIT);
        if paths.is_empty() {
            self.selection_error =
                "No supported videos (.mp4, .mkv, .webm), GIFs, or images found in that folder."
                    .into();
            self.repaint();
            return;
        }
        self.relinking.clear();
        self.relink_selection.clear();
        self.enqueue_import_paths(paths);
    }

    fn enqueue_import_paths(&mut self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let additions = paths
            .iter()
            .filter(|path| self.library.find(path).is_none())
            .count();
        if self.relinking.is_empty() && self.library.entries.len() + additions > LIMIT {
            self.selection_error = format!(
                "Library limit is {LIMIT} items; remove items before adding more"
            );
            self.repaint();
            return;
        }
        let mut web_paths = Vec::new();
        let mut media_paths = Vec::new();
        for p in paths {
            let lower = p.to_ascii_lowercase();
            if lower.ends_with(".html") || lower.ends_with(".htm") {
                web_paths.push(p);
            } else {
                media_paths.push(p);
            }
        }
        if !web_paths.is_empty() && self.relinking.is_empty() {
            for wp in web_paths {
                if let Ok(src) = parse_web_source(&wp) {
                    let mut entry = Json::object();
                    entry
                        .set("path", src.raw_url.clone())
                        .set("name", src.title.clone())
                        .set("kind", "web")
                        .set("codec", "Web")
                        .set("compatibility", "WebView2")
                        .set("revision", "web-v1")
                        .set("compatibility_version", 7);
                    let _ = self.library.upsert(entry);
                }
            }
            let _ = self.library.save();
            self.refresh_library();
            self.repaint();
        }
        if media_paths.is_empty() {
            return;
        }
        self.import_queue = media_paths;
        if !self.relinking.is_empty() {
            let first = self.import_queue.remove(0);
            self.path = first;
            self.preview = Json::Null;
            self.job("preview", false);
            return;
        }
        let mut queue = std::mem::take(&mut self.import_queue);
        let (last_cached, first_needed) = next_uncached_import_path(&mut queue, |candidate| {
            self.library.find(candidate).is_some_and(|index| {
                self.library.fresh(&self.library.entries[index])
                    && number(&self.library.entries[index], "compatibility_version") == 7.0
            })
        });
        self.import_queue = queue;
        if let Some(first) = first_needed {
            self.path = first;
            self.preview = Json::Null;
            self.save();
            self.job("preview", false);
        } else if let Some(cached_path) = last_cached {
            if let Some(index) = self.library.find(&cached_path) {
                self.select_library(index, false);
            }
        }
    }

    fn choose(&mut self) {
        let paths = match self.choose_media_files_dialog() {
            Some(list) => list,
            None => {
                let mut buffer = vec![0u16; 32768];
                let filter: Vec<u16> =
                    "Media files (Video, GIF, Image)\0*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm;*.gif;*.png;*.jpg;*.jpeg;*.bmp;*.webp\0Video files\0*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm\0GIF & Images\0*.gif;*.png;*.jpg;*.jpeg;*.bmp;*.webp\0All files\0*.*\0\0"
                        .encode_utf16()
                        .collect();
                let title = to_wide(if self.relinking.is_empty() {
                    "Choose a local wallpaper media file"
                } else {
                    "Relink the missing wallpaper"
                });
                let default_ext = to_wide("mp4");
                let mut dialog = OPENFILENAMEW {
                    lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
                    hwndOwner: self.window,
                    lpstrFilter: PCWSTR(filter.as_ptr()),
                    lpstrFile: windows::core::PWSTR(buffer.as_mut_ptr()),
                    nMaxFile: buffer.len() as u32,
                    lpstrTitle: PCWSTR(title.as_ptr()),
                    lpstrDefExt: PCWSTR(default_ext.as_ptr()),
                    Flags: OFN_ALLOWMULTISELECT
                        | OFN_FILEMUSTEXIST
                        | OFN_PATHMUSTEXIST
                        | OFN_EXPLORER,
                    ..Default::default()
                };
                if !unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
                    self.relinking.clear();
                    self.relink_selection.clear();
                    return;
                }
                let first_end = buffer.iter().position(|unit| *unit == 0).unwrap_or(0);
                let first = String::from_utf16_lossy(&buffer[..first_end]);
                let mut fallback = Vec::new();
                let rest = &buffer[first_end + 1..];
                if rest.first().copied().unwrap_or(0) != 0 {
                    let mut start = 0;
                    for (index, unit) in rest.iter().enumerate() {
                        if *unit == 0 {
                            if index == start {
                                break;
                            }
                            let name = String::from_utf16_lossy(&rest[start..index]);
                            fallback
                                .push(Path::new(&first).join(name).to_string_lossy().to_string());
                            start = index + 1;
                        }
                    }
                } else if !first.is_empty() {
                    fallback.push(first);
                }
                fallback
            }
        };
        if paths.is_empty() {
            self.relinking.clear();
            self.relink_selection.clear();
            return;
        }
        self.enqueue_import_paths(paths);
    }

    fn handle_drop_files(&mut self, hdrop: HDROP) {
        if self.welcome_modal_open || self.setup_modal_open {
            unsafe {
                DragFinish(hdrop);
            }
            return;
        }
        let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
        let mut paths = Vec::new();
        for index in 0..count {
            let len = unsafe { DragQueryFileW(hdrop, index, None) };
            if len == 0 {
                continue;
            }
            let mut buffer = vec![0u16; len as usize + 1];
            let copied = unsafe { DragQueryFileW(hdrop, index, Some(&mut buffer)) };
            if copied == 0 {
                continue;
            }
            let raw = String::from_utf16_lossy(&buffer[..copied as usize]);
            let candidate = Path::new(&raw);
            if candidate.is_dir() {
                let remaining = LIMIT.saturating_sub(paths.len());
                if remaining > 0 {
                    paths.extend(scan_supported_media_in_folder(candidate, remaining));
                }
                if paths.len() >= LIMIT {
                    break;
                }
                continue;
            }
            if candidate.is_file() && is_supported_media_file(candidate) {
                paths.push(raw);
                if paths.len() >= LIMIT {
                    break;
                }
            }
        }
        unsafe {
            DragFinish(hdrop);
        }
        if paths.is_empty() {
            self.selection_error =
                "Drop a supported video (.mp4, .mkv, .webm), GIF, or image file.".into();
            self.repaint();
            return;
        }
        self.relinking.clear();
        self.relink_selection.clear();
        self.enqueue_import_paths(paths);
    }

    fn flush_desktop_debounce(&mut self) {
        if !self.window.0.is_null() {
            unsafe {
                let _ = KillTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE);
            }
        }
        if std::mem::take(&mut self.tb_pending) {
            self.save_taskbar();
            self.job("taskbar-config", false);
        }
        if std::mem::take(&mut self.top_bar_pending) {
            self.save_top_bar();
            self.job("top-bar-config", false);
        }
        if std::mem::take(&mut self.cursor_pending) {
            self.save_cursor();
            self.job("cursor-config", false);
        }
        if std::mem::take(&mut self.sm_pending) {
            self.save_start_menu();
            self.job("start-menu-config", false);
        }
        if std::mem::take(&mut self.panels_pending) {
            self.save_shell_panels();
            self.job("shell-panels-config", false);
        }
        if std::mem::take(&mut self.explorer_pending) {
            self.save_explorer();
            self.job("explorer-config", false);
        }
        if std::mem::take(&mut self.radial_pending) {
            self.save_radial();
            self.job("radial-config", false);
        }
        if std::mem::take(&mut self.widgets_pending) {
            self.save_widgets();
            self.job("widgets-config", false);
        }
    }

    fn finish_worker(&mut self, wait: Duration) {
        let Some(worker) = self.worker.take() else {
            return;
        };
        let deadline = Instant::now() + wait;
        while !worker.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        if worker.is_finished() {
            let _ = worker.join();
        }
    }

    fn job(&mut self, action: &str, map: bool) {
        if self.closing {
            return;
        }
        if self.busy {
            if map {
                self.mapping_dirty = true;
            }
            match action {
                "status" => {
                    self.queued_status = true;
                }
                "startup-query" => {}
                "startup-toggle" => {
                    let target = self
                        .pending_startup_target
                        .take()
                        .unwrap_or(!self.startup_enabled);
                    self.queued_startup_target = Some(target);
                    self.enabled();
                }
                "taskbar-config" => {
                    self.queued_taskbar_action = Some("taskbar-config");
                }
                "taskbar-restore" => {
                    self.queued_taskbar_action = Some("taskbar-restore");
                }
                "top-bar-config" => {
                    self.queued_top_bar_action = Some("top-bar-config");
                }
                "top-bar-restore" => {
                    self.queued_top_bar_action = Some("top-bar-restore");
                }
                "top-bar-capture-on" => {
                    self.queued_top_bar_action = Some("top-bar-capture-on");
                }
                "top-bar-capture-off" => {
                    self.queued_top_bar_action = Some("top-bar-capture-off");
                }
                "cursor-config" => {
                    self.queued_cursor_action = Some("cursor-config");
                }
                "cursor-restore" => {
                    self.queued_cursor_action = Some("cursor-restore");
                }
                "lock-screen-config" => {
                    self.queued_lock_screen_action = Some("lock-screen-config");
                }
                "lock-screen-activate" => {
                    self.queued_lock_screen_action = Some("lock-screen-activate");
                }
                "lock-screen-sync-now" => {
                    self.queued_lock_screen_action = Some("lock-screen-sync-now");
                }
                "lock-screen-service-install" => {
                    self.queued_lock_screen_action = Some("lock-screen-service-install");
                }
                "lock-screen-service-uninstall" => {
                    self.queued_lock_screen_action = Some("lock-screen-service-uninstall");
                }
                "lock-screen-guard-reset" => {
                    self.queued_lock_screen_action = Some("lock-screen-guard-reset");
                }
                "taskbar-hud-config" => {
                    self.queued_hud_action = Some("taskbar-hud-config");
                }
                "taskbar-hud-restore" => {
                    self.queued_hud_action = Some("taskbar-hud-restore");
                }
                "start-menu-config" => {
                    self.queued_start_menu_action = Some("start-menu-config");
                }
                "start-menu-restore" => {
                    self.queued_start_menu_action = Some("start-menu-restore");
                }
                "shell-panels-config" => {
                    self.queued_shell_panels_action = Some("shell-panels-config");
                }
                "shell-panels-restore" => {
                    self.queued_shell_panels_action = Some("shell-panels-restore");
                }
                "explorer-config" => {
                    self.queued_explorer_action = Some("explorer-config");
                }
                "explorer-restore" => {
                    self.queued_explorer_action = Some("explorer-restore");
                }
                "radial-config" => {
                    if !matches!(
                        self.queued_radial_action,
                        Some("radial-config-commit" | "radial-capture-on" | "radial-capture-off")
                    ) {
                        self.queued_radial_action = Some("radial-config");
                    }
                }
                "radial-config-commit" => {
                    self.queued_radial_action = Some("radial-config-commit");
                }
                "radial-capture-on" => {
                    self.queued_radial_action = Some("radial-capture-on");
                }
                "radial-capture-off" => {
                    self.queued_radial_action = Some("radial-capture-off");
                }
                "radial-toggle" => {
                    self.queued_radial_action = Some("radial-toggle");
                }
                "radial-open" => {
                    self.queued_radial_action = Some("radial-open");
                }
                "widgets-config" => {
                    self.queued_widgets_action = Some("widgets-config");
                }
                "widgets-restore" => {
                    self.queued_widgets_action = Some("widgets-restore");
                }
                _ => {
                    let interrupting_preview = matches!(
                        action,
                        "preview" | "apply" | "apply-playlist"
                    ) && matches!(
                        self.active_job.as_str(),
                        "preview" | "preview-still"
                    );
                    if interrupting_preview {
                        self.cancel.store(true, Ordering::Relaxed);
                        self.pending_action = action.to_string();
                    } else if matches!(action, "apply" | "apply-playlist")
                        || action == "settings"
                        || (self.pending_action != "settings"
                            && !matches!(self.pending_action.as_str(), "apply" | "apply-playlist")
                            && (action == "live"
                                || matches!(
                                    self.active_job.as_str(),
                                    "status"
                                        | "startup-query"
                                        | "repair-preview"
                                        | "preview"
                                        | "preview-still"
                                        | "live"
                                        | "taskbar-config"
                                        | "taskbar-restore"
                                        | "taskbar-hud-config"
                                        | "taskbar-hud-restore"
                                        | "start-menu-config"
                                        | "start-menu-restore"
                                        | "shell-panels-config"
                                        | "shell-panels-restore"
                                        | "explorer-config"
                                        | "explorer-restore"
                                        | "radial-config"
                                        | "radial-config-commit"
                                        | "radial-capture-on"
                                        | "radial-capture-off"
                                        | "radial-toggle"
                                        | "widgets-config"
                                        | "widgets-restore"
                                )))
                    {
                        self.pending_action = action.to_string();
                    }
                }
            }
            return;
        }
        if action == "status" {
            self.last_ui_refresh_poll = Some(Instant::now());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.busy = true;
        self.active_job = action.into();
        self.enabled();
        let map = map || self.mapping_dirty;
        if map {
            self.mapping_dirty = false;
        }
        if action == "apply" && !self.auto_optimize_wallpapers {
            self.resolve_original_if_prepared();
        }
        let is_already_prepared = !text(&self.preview, "original_path", "").is_empty();
        let auto_optimize = matches!(action, "apply" | "apply-playlist")
            && auto_optimizes_on_apply_with_pref(
                &self.library.entries,
                &self.path,
                &self.settings.behavior.adaptive_mode,
                self.auto_optimize_wallpapers,
            )
            && !is_already_prepared;
        let (existing_prepared_path, existing_prepared_poster) = if auto_optimize {
            let prepared_path = text(&self.preview, "prepared_path", "");
            let prepared_rev = text(&self.preview, "prepared_revision", "");
            if !prepared_path.is_empty() {
                if let Some(idx) = self.library.find(&prepared_path) {
                    let entry = &self.library.entries[idx];
                    let entry_preset = text(entry, "optimizer_preset", "");
                    if self.library.fresh(entry)
                        && (prepared_rev.is_empty()
                            || text(entry, "revision", "") == prepared_rev)
                        && (entry_preset == "efficient"
                            || (entry_preset.is_empty() && number(entry, "fps") <= 30.5))
                    {
                        (prepared_path, text(entry, "poster", ""))
                    } else {
                        (String::new(), String::new())
                    }
                } else {
                    (String::new(), String::new())
                }
            } else {
                (String::new(), String::new())
            }
        } else {
            (String::new(), String::new())
        };
        if !matches!(action, "status" | "startup-query" | "repair-preview") {
            self.selection_error.clear();
            if !matches!(
                action,
                "live"
                    | "taskbar-config"
                    | "taskbar-restore"
                    | "top-bar-config"
                    | "top-bar-restore"
                    | "top-bar-capture-on"
                    | "top-bar-capture-off"
                    | "cursor-config"
                    | "cursor-restore"
                    | "lock-screen-config"
                    | "lock-screen-activate"
                    | "lock-screen-sync-now"
                    | "lock-screen-service-install"
                    | "lock-screen-service-uninstall"
                    | "lock-screen-guard-reset"
                    | "taskbar-hud-config"
                    | "taskbar-hud-restore"
                    | "start-menu-config"
                    | "start-menu-restore"
                    | "shell-panels-config"
                    | "shell-panels-restore"
                    | "explorer-config"
                    | "explorer-restore"
                    | "radial-config"
                    | "radial-config-commit"
                    | "radial-capture-on"
                    | "radial-capture-off"
                    | "radial-toggle"
                    | "widgets-config"
                    | "widgets-restore"
            ) {
                let title = if action == "preview" {
                    "Reading video…"
                } else if action == "startup-toggle" {
                    "Updating Windows startup…"
                } else if auto_optimize
                    && media_jobs::media_kind_for_path(Path::new(&self.path)) == "video"
                {
                    "Analyzing & applying wallpaper…"
                } else {
                    "Updating wallpaper…"
                };
                self.set(STATUS_TITLE, title);
                self.set(STATUS_DETAIL, "This should only take a moment.");
            }
        }
        let identity = self.identity.clone();
        let repair_path = if action == "repair-preview" {
            std::mem::take(&mut self.repair_target)
        } else {
            String::new()
        };
        let stills = if matches!(action, "status" | "preview-still") {
            let list = self.pending_stills();
            self.still_dirty = false;
            list
        } else {
            Vec::new()
        };
        let startup_target = if action == "startup-toggle" {
            self.pending_startup_target.take()
        } else {
            None
        };
        let context = JobContext {
            path: self.path.clone(),
            repair_path,
            poster: text(&self.preview, "poster", ""),
            output: self.apply_output(),
            identity: self.apply_identity(),
            fit: self.fit.clone(),
            rotation: self.rotation,
            monitor_mode: self.monitor_mode.clone(),
            settings: self.settings.clone(),
            metadata: self.preview.clone(),
            plan: self.optimization.clone(),
            playlist_id: self
                .selected_playlist()
                .map(|playlist| playlist.id.clone())
                .unwrap_or_default(),
            map,
            preset: self.optimizer_choice.clone(),
            choice: self.fit.clone(),
            fix_fit: std::mem::take(&mut self.fix_fit_pending),
            auto_optimize,
            existing_prepared_path,
            existing_prepared_poster,
            display: self.analysis_display(),
            stills,
            taskbar: self.taskbar.clone(),
            taskbar_hud: self.taskbar_hud.clone(),
            top_bar: self.top_bar.clone(),
            cursor: self.cursor.clone(),
            lock_screen: self.lock_screen.clone(),
            start_menu: self.start_menu.clone(),
            shell_panels: self.shell_panels.clone(),
            explorer: self.explorer.clone(),
            radial: self.radial.clone(),
            widgets: self.widgets.clone(),
            startup_target,
            cancellation: self.cancel.clone(),
        };
        let serial = {
            self.conversion_serial = self.conversion_serial.wrapping_add(1);
            self.conversion_serial
        };
        self.cancel.store(false, Ordering::Relaxed);
        let result = self.result.clone();
        let window = self.window.0 as isize;
        let directory = self.directory.clone();
        let action_owned = action.to_string();
        let worker = std::thread::spawn(move || {
            let outcome = run_job(
                &action_owned,
                &context,
                &identity,
                &directory,
                window,
                serial,
            );
            *result.lock().unwrap() = Some(outcome);
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(window as *mut core::ffi::c_void)),
                    COMPLETED_MESSAGE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
        self.worker = Some(worker);
    }

    fn apply_output(&self) -> String {
        if self.selected_output == PRIMARY_TARGET {
            PRIMARY_TARGET.to_string()
        } else {
            self.selected_output.clone()
        }
    }

    fn apply_identity(&self) -> String {
        let key = if self.selected_output.is_empty() {
            PRIMARY_TARGET.to_string()
        } else {
            self.selected_output.clone()
        };
        if let Some(mapping) = resolve_target(
            &key,
            self.drafts
                .get(&key)
                .map(|draft| draft.identity.as_str())
                .unwrap_or(""),
            &self.outputs,
            true,
        ) {
            return mapping.stable_identity.clone();
        }
        self.drafts
            .get(&key)
            .map(|draft| draft.identity.clone())
            .unwrap_or_default()
    }

    fn analysis_display(&self) -> Option<OutputMapping> {
        if let Some(mapping) = resolve_target(
            &self.apply_output(),
            &self.apply_identity(),
            &self.outputs,
            true,
        ) {
            return Some(mapping.clone());
        }
        self.outputs
            .iter()
            .find(|mapping| mapping.primary)
            .cloned()
            .or_else(|| {
                if self.outputs.len() == 1 {
                    Some(self.outputs[0].clone())
                } else {
                    None
                }
            })
    }

    fn pending_stills(&self) -> Vec<(String, bool)> {
        let mut paths = Vec::new();
        if !self.still_dirty {
            return paths;
        }
        let main = text(&self.preview, "poster", "");
        if !main.is_empty() && Path::new(&main).is_file() && self.preview_path != main {
            paths.push((main.clone(), true));
        }
        let first = self
            .control(LIBRARY_LIST)
            .map(|widget| widget.top.max(0) as usize)
            .unwrap_or(0);
        for index in first..(first + 16).min(self.library_view.len()) {
            let poster = text(
                &self.library.entries[self.library_view[index]],
                "poster",
                "",
            );
            if poster.is_empty() || poster == main || self.library_bitmaps.contains_key(&poster) {
                continue;
            }
            if !paths.iter().any(|(path, _)| path == &poster) {
                paths.push((poster, false));
            }
        }
        paths
    }

    fn complete(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let Some(result) = self.result.lock().unwrap().take() else {
            self.busy = false;
            self.enabled();
            return;
        };
        self.busy = false;
        self.cancel.store(false, Ordering::Relaxed);
        if result.mapped {
            self.map_outputs(result.outputs.clone());
        }
        if let Some(enabled) = result.startup_enabled {
            self.startup_enabled = enabled;
        }
        if !result.stills.is_empty() {
            let main = text(&self.preview, "poster", "");
            for (path, still) in &result.stills {
                if *path == main && still.width > 320 {
                    // Never pin 1280x720 hero previews inside the compact library_bitmaps cache.
                    self.preview_bitmap = Some(still.clone());
                    self.thumbnail = Some(still.clone());
                    self.preview_path = path.clone();
                } else {
                    self.library_bitmaps.insert(path.clone(), still.clone());
                    if *path == main {
                        self.preview_bitmap = Some(still.clone());
                        self.thumbnail = Some(still.clone());
                        self.preview_path = path.clone();
                    }
                }
            }
            // Bound in-memory 160x90 library thumbnails to 24 entries nearest the scroll window.
            if self.library_bitmaps.len() > 24 {
                let first = self
                    .control(LIBRARY_LIST)
                    .map(|widget| widget.top.max(0) as usize)
                    .unwrap_or(0);
                let mut keep = std::collections::HashSet::new();
                for idx in first.saturating_sub(4)..(first + 20).min(self.library_view.len()) {
                    let poster = text(
                        &self.library.entries[self.library_view[idx]],
                        "poster",
                        "",
                    );
                    if !poster.is_empty() {
                        keep.insert(poster);
                    }
                }
                while self.library_bitmaps.len() > 24 {
                    let victim = self
                        .library_bitmaps
                        .keys()
                        .find(|k| !keep.contains(*k))
                        .cloned()
                        .or_else(|| self.library_bitmaps.keys().next().cloned());
                    if let Some(k) = victim {
                        self.library_bitmaps.remove(&k);
                    } else {
                        break;
                    }
                }
            }
            self.canvas.prune_images(|id| {
                self.brand.as_ref().is_some_and(|still| still.id == id)
                    || self.thumbnail.as_ref().is_some_and(|still| still.id == id)
                    || self
                        .wgt_preview_still
                        .as_ref()
                        .is_some_and(|still| still.id == id)
                    || self.wgt_thumbs.values().any(|still| still.id == id)
                    || self.library_bitmaps.values().any(|still| still.id == id)
            });
        }
        if !result.error.is_empty() {
            if result.repair_preview.is_object() {
                let poster = text(&result.repair_preview, "poster", "");
                if !poster.is_empty() {
                    let _ = std::fs::remove_file(poster);
                }
            }
            if result.action == "repair-preview" {
                self.enabled();
                self.pump_repair_queue();
                return;
            }
            let message = format_control_error(result.error.clone());
            if result.preview.is_object() {
                let poster = text(&result.preview, "poster", "");
                if !poster.is_empty() {
                    let _ = std::fs::remove_file(poster);
                }
            }
            self.selection_error = message.clone();
            if result.action == "preview" {
                self.preview = Json::Null;
                self.preview_bitmap = None;
                self.thumbnail = None;
            }
            self.set(STATUS_TITLE, "Could not complete this action");
            self.set(STATUS_DETAIL, &message);
            if !self.relinking.is_empty() {
                if !self.relink_selection.is_empty() {
                    self.path = self.relink_selection.clone();
                }
                self.relinking.clear();
                self.relink_selection.clear();
            }
            if result.action == "startup-toggle" {
                self.queued_startup_target = None;
            }
            self.enabled();
            if !self.import_queue.is_empty() {
                let mut queue = std::mem::take(&mut self.import_queue);
                let (last_cached, first_needed) = next_uncached_import_path(&mut queue, |candidate| {
                    self.library.find(candidate).is_some_and(|index| {
                        self.library.fresh(&self.library.entries[index])
                            && number(&self.library.entries[index], "compatibility_version") == 7.0
                    })
                });
                self.import_queue = queue;
                if let Some(next_path) = first_needed {
                    self.path = next_path;
                    self.preview = Json::Null;
                    self.save();
                    self.job("preview", false);
                } else if let Some(cached_path) = last_cached {
                    if let Some(index) = self.library.find(&cached_path) {
                        self.select_library(index, false);
                    }
                }
            } else if !self.dispatch_next_queued_desktop_job() {
                if let Some(target) = self.queued_startup_target.take() {
                    self.pending_startup_target = Some(target);
                    self.job("startup-toggle", false);
                } else if std::mem::take(&mut self.queued_status) {
                    self.job("status", false);
                }
            }
            return;
        }
        if is_desktop_tool_action(&result.action) {
            self.selection_error.clear();
        }
        if matches!(
            result.action.as_str(),
            "analyze" | "apply" | "apply-playlist"
        ) && result.plan.is_object()
        {
            self.optimization = result.plan.clone();
            let description = format_optimization_summary(&self.optimization);
            self.set(OPTIMIZATION_INFO, &description);
        }
        if result.action == "convert" && result.preview.is_object() {
            if let Some(entry) = self.library.find(&self.path) {
                let copy = text(&result.preview, "path", "");
                let revision = text(&result.preview, "revision", "");
                self.library.entries[entry].set("prepared_path", copy);
                self.library.entries[entry].set("prepared_revision", revision);
                self.library.entries[entry].set(KEEP_ORIGINAL, false);
                if self.replace_uncompressed_on_optimize {
                    deduplicate_optimized_entries(&mut self.library.entries);
                }
                let _ = self.library.save();
            }
            self.path = text(&result.preview, "path", "");
            self.save();
        }
        if matches!(result.action.as_str(), "apply" | "apply-playlist") {
            if result.prepared_preview.is_object() {
                let mut item = result.prepared_preview.clone();
                item.remove("error");
                if !result.applied_source_path.is_empty() {
                    if let Some(entry) = self.library.find(&result.applied_source_path) {
                        if flag(&self.library.entries[entry], "favorite") {
                            item.set("favorite", true);
                        }
                        if flag(&self.library.entries[entry], "pinned") {
                            item.set("pinned", true);
                        }
                    }
                }
                let _ = self.library.upsert(item.clone());
                if !result.applied_source_path.is_empty() {
                    if let Some(entry) = self.library.find(&result.applied_source_path) {
                        let rev = text(&result.prepared_preview, "revision", "");
                        self.library.entries[entry]
                            .set("prepared_path", result.applied_path.clone());
                        self.library.entries[entry].set("prepared_revision", rev);
                    }
                }
                if self.replace_uncompressed_on_optimize
                    && deduplicate_optimized_entries(&mut self.library.entries) > 0
                {
                    let _ = self.library.save();
                }
                self.path = result.applied_path.clone();
                self.preview = item;
                self.still_dirty = true;
            } else if !result.applied_path.is_empty() {
                self.path = result.applied_path.clone();
                if let Some(idx) = self.library.find(&result.applied_path) {
                    self.preview = self.library.entries[idx].clone();
                }
                self.still_dirty = true;
            }
        }
        if result.action == "preview" && !self.relinking.is_empty() && result.preview.is_object() {
            let mut replacement = result.preview.clone();
            let missing = self.relinking.clone();
            if self.library.relink(&missing, &mut replacement).is_ok() {
                for playlist in &mut self.playlists {
                    for item in &mut playlist.items {
                        if *item == missing {
                            *item = self.path.clone();
                        }
                    }
                }
                self.save_playlists();
                for draft in self.drafts.values_mut() {
                    if draft.path == missing {
                        draft.path = self.path.clone();
                        draft.poster = text(&replacement, "poster", "");
                    }
                }
            }
            self.relinking.clear();
            self.relink_selection.clear();
            self.save();
        }
        if result.preview.is_object() {
            self.preview = result.preview.clone();
            let mut item = result.preview.clone();
            item.remove("error");
            let _ = self.library.upsert(item);
            self.refresh_library();
            let poster = text(&self.preview, "poster", "");
            if !poster.is_empty() {
                if let Some(still) = self.library_bitmaps.get(&poster).cloned() {
                    self.preview_bitmap = Some(still.clone());
                    self.thumbnail = Some(still);
                    self.preview_path = poster;
                }
            }
            self.load_thumbnail();
        }
        if result.repair_preview.is_object() {
            let mut item = result.repair_preview.clone();
            item.remove("error");
            let repaired_path = text(&item, "path", "");
            let _ = self.library.upsert(item.clone());
            self.refresh_library();
            self.still_dirty = false;
            if repaired_path == self.path && !self.preview.is_object() {
                self.preview = item;
                self.load_thumbnail();
            }
        }
        if !result.reply.is_null() {
            self.display_status(&result.reply);
            self.sync_update_badge();
        }
        if matches!(
            result.action.as_str(),
            "apply" | "playlist" | "next" | "previous" | "apply-playlist"
        ) {
            self.library.refresh_recent();
            self.library.last_used = self.current_asset.clone();
            let _ = self.library.save();
            self.refresh_library();
            self.save();
        }
        self.enabled();
        if (result.action == "apply" || result.action == "settings") && result.error.is_empty() {
            unsafe {
                let _ = SetTimer(Some(self.window), 3, 250, None);
            }
        }
        if result.action == "apply-playlist" {
            self.job("playlist", false);
            return;
        }
        if !self.pending_action.is_empty() {
            let next = std::mem::take(&mut self.pending_action);
            self.job(&next, false);
            return;
        }
        if self.dispatch_next_queued_desktop_job() {
            return;
        }
        if let Some(target) = self.queued_startup_target.take() {
            self.pending_startup_target = Some(target);
            self.job("startup-toggle", false);
            return;
        }
        if std::mem::take(&mut self.queued_status) {
            self.job("status", false);
            return;
        }
        if self.close_requested {
            unsafe {
                let _ = PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            return;
        }
        if self.mapping_dirty {
            self.job("status", true);
            return;
        }
        if !self.pending_selection.is_empty() {
            let selected = std::mem::take(&mut self.pending_selection);
            let apply_now = std::mem::take(&mut self.pending_selection_apply);
            if let Some(index) = self.library.find(&selected) {
                self.select_library(index, apply_now);
            }
            return;
        }
        if (result.action == "preview" || result.action == "apply") && !self.import_queue.is_empty()
        {
            let mut queue = std::mem::take(&mut self.import_queue);
            let (last_cached, first_needed) = next_uncached_import_path(&mut queue, |candidate| {
                self.library.find(candidate).is_some_and(|index| {
                    self.library.fresh(&self.library.entries[index])
                        && number(&self.library.entries[index], "compatibility_version") == 7.0
                })
            });
            self.import_queue = queue;
            if let Some(next_path) = first_needed {
                self.path = next_path;
                self.preview = Json::Null;
                self.save();
                self.job("preview", false);
                return;
            } else if let Some(cached_path) = last_cached {
                if let Some(index) = self.library.find(&cached_path) {
                    self.select_library(index, false);
                }
            }
        }
        if self.still_dirty && !self.busy {
            self.job("preview-still", false);
            return;
        }
        if !self.busy {
            self.pump_repair_queue();
        }
    }

    fn pump_repair_queue(&mut self) {
        if self.busy || self.closing {
            return;
        }
        while let Some(next_path) = self.repair_queue.first().cloned() {
            self.repair_queue.remove(0);
            if !Path::new(&next_path).is_file() {
                continue;
            }
            let needs_repair = self
                .library
                .find(&next_path)
                .is_some_and(|i| !self.library.fresh(&self.library.entries[i]));
            if needs_repair {
                self.repair_target = next_path;
                self.job("repair-preview", false);
                return;
            }
        }
    }

    fn display_status(&mut self, status: &Json) {
        self.last_status = status.clone();
        let mut active = if status.contains("configuration") {
            status
                .get("configuration")
                .map(|value| text(value, "path", ""))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let state = text(status, "state", "not-running");
        if state == "not-running" || state == "stopped" {
            active.clear();
        }
        if !self.selected_output.is_empty() {
            if let Some(outputs) = status.get("outputs").and_then(Json::as_array) {
                let total = outputs.len();
                for row in outputs {
                    if selected_output_row_in(row, &self.selected_output, total) {
                        if let Some(assignment) = row.get("assignment") {
                            active = text(assignment, "path", "");
                        }
                    }
                }
            }
        }
        if self.current_asset != active {
            self.current_asset = active;
            self.library.refresh_recent();
            self.repaint();
        }
        self.running = state != "not-running" && state != "stopped";
        self.paused_now = (number(status, "gates") as u32 & 1) != 0;
        let mut title = if self.running {
            "Starting wallpaper".to_string()
        } else {
            "Stopped · static wallpaper".to_string()
        };
        let mut details = String::new();
        self.playback_active = false;
        let mut selected_status = false;
        if self.running {
            if let Some(outputs) = status.get("outputs").and_then(Json::as_array) {
                let total = outputs.len();
                for row in outputs {
                    let mask = number(row, "gates") as u32;
                    let value = output_status(row, mask, flag(status, "restoring"));
                    let selected = selected_output_row_in(row, &self.selected_output, total);
                    if selected {
                        self.playback_active |= value == "Playing" || value == "Reducing activity";
                        if !selected_status || value != "Playing" {
                            title = value.to_string();
                            selected_status = true;
                        }
                    }
                    if !details.is_empty() {
                        details.push('\n');
                    }
                    details.push_str(&format!("Display · {}", value));
                    if !flag(row, "dynamic") && !text(row, "fallback_reason", "").is_empty() {
                        details.push_str(&format!(" · {}", text(row, "fallback_reason", "")));
                    }
                    if value != "Playing"
                        && value != "Reducing activity"
                        && !text(row, "blocker_text", "").is_empty()
                        && selected
                    {
                        details = text(row, "blocker_text", "");
                    }
                }
            }
            if !selected_status {
                if !text(status, "blocker_text", "").is_empty() {
                    details = text(status, "blocker_text", "");
                } else if !text(status, "error", "").is_empty() {
                    details = text(status, "error", "");
                }
                title = if state == "waiting-desktop" {
                    "Waiting for desktop".into()
                } else if state == "suspended-system" {
                    "Suspended: system".into()
                } else if state == "quiescent-hibernated" {
                    "Paused · Desktop covered".into()
                } else {
                    "Static fallback / display unavailable".into()
                };
                if details.is_empty() {
                    details = if state == "quiescent-hibernated" {
                        "Desktop is covered by a window; video is paused at zero GPU memory.".into()
                    } else {
                        "Waiting for an available display and desktop.".into()
                    };
                }
            }
        } else {
            let compatibility = text(&self.preview, "compatibility_reason", "");
            details = if compatibility.is_empty() {
                "Select a wallpaper and click Apply.".to_string()
            } else {
                compatibility
            };
        }
        if details == format!("Display · {title}") {
            details = if self.playback_active {
                format!(
                    "{} display{} · {}",
                    self.outputs.len().max(1),
                    if self.outputs.len() <= 1 { "" } else { "s" },
                    self.monitor_mode
                )
            } else if title == "Suspended: display" {
                "Waiting for active display or desktop".into()
            } else {
                self.monitor_mode.clone()
            };
        }
        let last_exit = status
            .get("last_exit")
            .filter(|value| value.get("commit").and_then(Json::as_str) == Some(build::COMMIT));
        if !self.running {
            if let Some(last_exit) = last_exit {
                details = "Lite Wallpaper stopped after a terminal media failure".to_string();
                let reason = text(last_exit, "reason", "");
                if !reason.is_empty() {
                    details.push_str(": ");
                    details.push_str(&reason);
                }
            }
        }
        if let Some(restore) = status.get("static_restore") {
            if number(restore, "pending") > 0.0 {
                details = "Some displays could not be restored. Reconnect displays and retry Stop."
                    .into();
            } else {
                details =
                    "Previous static wallpaper restored. Changes made in Windows were preserved."
                        .into();
            }
        }
        if !self.selection_error.is_empty() {
            title = "Error".into();
            details = self.selection_error.clone();
        }
        if let Some(tb) = status.get("taskbar") {
            let note = text(tb, "status_note", "");
            let tap = text(tb, "tap_status", "");
            self.taskbar_status_text = if !self.taskbar.enabled {
                "Default Windows taskbar".into()
            } else if !note.is_empty() {
                note
            } else if !tap.is_empty() {
                tap
            } else {
                "Custom taskbar active".into()
            };
        } else {
            self.taskbar_status_text = if self.taskbar.enabled {
                "Custom taskbar active".into()
            } else {
                "Default Windows taskbar".into()
            };
        }
        if let Some(bar_st) = status.get("top_bar") {
            let note = text(bar_st, "status_note", "");
            self.top_bar_status_text = if !self.top_bar.enabled {
                "Dynamic Island off".into()
            } else if !note.is_empty() {
                note
            } else {
                "Dynamic Island active".into()
            };
        } else {
            self.top_bar_status_text = if self.top_bar.enabled {
                "Dynamic Island active".into()
            } else {
                "Dynamic Island off".into()
            };
        }
        if let Some(cur_st) = status.get("cursor") {
            let note = text(cur_st, "status_note", "");
            self.cursor_status_text = if !self.cursor.enabled {
                "Default Windows cursor".into()
            } else if !note.is_empty() {
                note
            } else {
                format!("Active · {}", CursorSettings::pack_display_name(&self.cursor.pack))
            };
        } else {
            self.cursor_status_text = if self.cursor.enabled {
                format!("Active · {}", CursorSettings::pack_display_name(&self.cursor.pack))
            } else {
                "Default Windows cursor".into()
            };
        }
        if let Some(ls_st) = status.get("lock_screen") {
            if let Some(v) = ls_st.bool_field("native_service_installed") {
                self.native_lock_service_installed = v;
            }
            if let Some(v) = ls_st.bool_field("native_service_running") {
                self.native_lock_service_running = v;
            }
            if let Some(v) = ls_st.bool_field("native_crash_guard_tripped") {
                self.native_lock_crash_guard_tripped = v;
            }
            if let Some(v) = ls_st.bool_field("native_last_inject_blocked") {
                self.native_lock_inject_blocked = v;
            }
            let vid_err = text(ls_st, "last_video_error", "");
            let note = text(ls_st, "status_note", "");
            if !vid_err.is_empty() {
                self.lock_screen_status_text = format!("Live video fallback: {vid_err}");
            } else if self.native_lock_crash_guard_tripped || self.native_lock_inject_blocked || self.native_lock_service_installed {
                self.refresh_native_lock_status_text();
            } else if !note.is_empty() {
                self.lock_screen_status_text = note;
            }
        }
        if !start_menu_supported() {
            self.start_menu_status_text = WIN10_START_MENU_NOTE.into();
        } else if let Some(sm) = status.get("start_menu") {
            let note = text(sm, "status_note", "");
            let tap = text(sm, "tap_status", "");
            self.start_menu_status_text = if !self.start_menu.enabled {
                "Default Windows Start Menu".into()
            } else if !note.is_empty() {
                note
            } else if !tap.is_empty() {
                tap
            } else {
                "Custom Start Menu active".into()
            };
        } else {
            self.start_menu_status_text = if self.start_menu.enabled {
                "Custom Start Menu active".into()
            } else {
                "Default Windows Start Menu".into()
            };
        }
        if let Some(sp) = status.get("shell_panels") {
            let note = text(sp, "status_note", "");
            self.shell_panels_status_text = if !self.shell_panels.enabled {
                "Default Windows Panels".into()
            } else if !note.is_empty() {
                note
            } else {
                "Custom Panels active".into()
            };
        }
        if let Some(ex) = status.get("explorer") {
            let note = text(ex, "status_note", "");
            self.explorer_status_text = if !self.explorer.enabled {
                "Default Windows File Explorer".into()
            } else if !note.is_empty() {
                note
            } else {
                "Custom Explorer active".into()
            };
        }
        let trigger_label = if self.radial.hotkey.trim().is_empty() {
            "Edge tab only".to_string()
        } else {
            parse_trigger_binding(&self.radial.hotkey)
                .map(|b| b.display_label())
                .unwrap_or_else(|| self.radial.hotkey.clone())
        };
        if let Some(rw) = status.get("radial") {
            let count = number(rw, "item_count") as usize;
            let launches = number(rw, "launches") as u64;
            let last = text(rw, "last_launched", "");
            self.radial_status_text = if !last.is_empty() {
                format!("{count} items · Last: {last} ({launches}×)")
            } else {
                format!("{count} shortcuts · {trigger_label}")
            };
        } else {
            self.radial_status_text = format!(
                "{} shortcuts · {trigger_label}",
                self.radial.items.len(),
            );
        }
        if let Some(hud) = status.get("taskbar_hud") {
            let note = text(hud, "status_note", "");
            self.taskbar_hud_status_text = if !self.taskbar_hud.enabled {
                "Taskbar Live Stats off".into()
            } else if !note.is_empty() {
                note
            } else {
                "Taskbar Live Stats active".into()
            };
        } else {
            self.taskbar_hud_status_text = if self.taskbar_hud.enabled {
                "Taskbar Live Stats active".into()
            } else {
                "Taskbar Live Stats off".into()
            };
        }
        if let Some(wg) = status.get("widgets") {
            let vis = number(wg, "visible_count") as u64;
            let on = flag(wg, "enabled") && self.widgets.any_active();
            self.widgets_status_text = if !on {
                if self.widgets.widgets.is_empty() {
                    "Desktop Widgets off · Choose a widget or Starter Pack".into()
                } else {
                    format!("Desktop Widgets off · {} saved", self.widgets.widgets.len())
                }
            } else if self.widgets.global_locked {
                format!("{vis} live · All locked in place")
            } else {
                format!("{vis} live · Drag on desktop to move")
            };
        } else {
            self.widgets_status_text = if self.widgets.any_active() {
                format!("{} widgets configured", self.widgets.widgets.len())
            } else {
                "Desktop Widgets off".into()
            };
        }
        if !self.widgets_pending
            && !matches!(
                self.active_job.as_str(),
                "widgets-config" | "widgets-restore"
            )
        {
            let w_path = self.directory.join("widgets.json");
            if w_path.is_file() {
                if let Ok(disk) = fileio::read_json(&w_path, fileio::MESSAGE_LIMIT)
                    .and_then(|v| WidgetsSettings::parse(&v))
                {
                    let mut moved = false;
                    for cur in &mut self.widgets.widgets {
                        if let Some(dw) = disk.widgets.iter().find(|d| d.uid == cur.uid) {
                            if cur.x != dw.x
                                || cur.y != dw.y
                                || cur.monitor != dw.monitor
                                || cur.param != dw.param
                                || cur.enabled != dw.enabled
                            {
                                cur.x = dw.x;
                                cur.y = dw.y;
                                cur.monitor = dw.monitor.clone();
                                cur.param = dw.param.clone();
                                cur.enabled = dw.enabled;
                                moved = true;
                            }
                        }
                    }
                    if moved {
                        self.set_controls();
                    }
                }
            }
        }
        let tb_status = self.taskbar_status_text.clone();
        let top_bar_status = self.top_bar_status_text.clone();
        let cur_status = self.cursor_status_text.clone();
        let ls_status = self.lock_screen_status_text.clone();
        let hud_status = self.taskbar_hud_status_text.clone();
        let sm_status = self.start_menu_status_text.clone();
        let pnl_status = self.shell_panels_status_text.clone();
        let exp_status = self.explorer_status_text.clone();
        let rw_status = self.radial_status_text.clone();
        let wgt_status = self.widgets_status_text.clone();
        self.set(LBL_TB_STATUS, &tb_status);
        self.set(LBL_TOPBAR_STATUS, &top_bar_status);
        self.set(LBL_CURSOR_STATUS, &cur_status);
        self.set(LBL_LS_STATUS, &ls_status);
        self.set(LBL_HUD_STATUS, &hud_status);
        self.set(LBL_SM_STATUS, &sm_status);
        self.set(LBL_PNL_STATUS, &pnl_status);
        self.set(LBL_EXP_STATUS, &exp_status);
        self.set(LBL_RADIAL_STATUS, &rw_status);
        self.set(LBL_WGT_STATUS, &wgt_status);
        self.set(STATUS_TITLE, &title);
        self.set(STATUS_DETAIL, &details);
        self.set(
            PAUSE_BUTTON,
            if self.paused_now { "Resume" } else { "Pause" },
        );
        self.enabled();
        self.repaint();
    }

    fn dispatch_next_queued_desktop_job(&mut self) -> bool {
        if let Some(next_tb) = self.queued_taskbar_action.take() {
            self.job(next_tb, false);
            return true;
        }
        if let Some(next_bar) = self.queued_top_bar_action.take() {
            self.job(next_bar, false);
            return true;
        }
        if let Some(next_cur) = self.queued_cursor_action.take() {
            self.job(next_cur, false);
            return true;
        }
        if let Some(next_ls) = self.queued_lock_screen_action.take() {
            self.job(next_ls, false);
            return true;
        }
        if let Some(next_hud) = self.queued_hud_action.take() {
            self.job(next_hud, false);
            return true;
        }
        if let Some(next_sm) = self.queued_start_menu_action.take() {
            self.job(next_sm, false);
            return true;
        }
        if let Some(next_pnl) = self.queued_shell_panels_action.take() {
            self.job(next_pnl, false);
            return true;
        }
        if let Some(next_exp) = self.queued_explorer_action.take() {
            self.job(next_exp, false);
            return true;
        }
        if let Some(next_rad) = self.queued_radial_action.take() {
            self.job(next_rad, false);
            return true;
        }
        if let Some(next_wgt) = self.queued_widgets_action.take() {
            self.job(next_wgt, false);
            return true;
        }
        false
    }
}

fn default_snow_enabled_for_capture(capture_mode: bool) -> bool {
    let _ = capture_mode;
    false
}

fn is_supported_media_file(candidate: &Path) -> bool {
    let ext = candidate
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "mp4"
            | "m4v"
            | "mov"
            | "wmv"
            | "avi"
            | "mkv"
            | "webm"
            | "gif"
            | "png"
            | "jpg"
            | "jpeg"
            | "bmp"
            | "webp"
            | "tif"
            | "tiff"
    )
}

fn scan_supported_media_in_folder(root: &Path, cap: usize) -> Vec<String> {
    fn walk(dir: &Path, depth: usize, cap: usize, out: &mut Vec<String>) {
        if out.len() >= cap || depth > 6 {
            return;
        }
        let proj_json = dir.join("project.json");
        if proj_json.is_file() {
            if let Ok(text) = std::fs::read_to_string(&proj_json) {
                if let Ok(proj) = parse_wallpaper_engine_project(dir, &text) {
                    let target = match proj.kind {
                        WallpaperEngineImportKind::Video(p)
                        | WallpaperEngineImportKind::Web(p)
                        | WallpaperEngineImportKind::SceneExtracted { media_path: p, .. } => p,
                    };
                    out.push(target.to_string_lossy().to_string());
                    return;
                }
            }
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut children: Vec<(PathBuf, std::fs::FileType)> = Vec::new();
        for entry in entries.flatten() {
            if let Ok(ft) = entry.file_type() {
                children.push((entry.path(), ft));
            }
        }
        children.sort_by(|a, b| {
            a.0.to_string_lossy()
                .to_ascii_lowercase()
                .cmp(&b.0.to_string_lossy().to_ascii_lowercase())
        });
        for (path, ft) in children {
            if out.len() >= cap {
                break;
            }
            if ft.is_dir() {
                walk(&path, depth + 1, cap, out);
            } else if ft.is_file() && is_supported_media_file(&path) {
                out.push(path.to_string_lossy().to_string());
            }
        }
    }
    let mut out = Vec::new();
    if cap > 0 && root.is_dir() {
        walk(root, 0, cap, &mut out);
    }
    out
}

fn next_uncached_import_path<F>(
    queue: &mut Vec<String>,
    mut is_cached_fresh: F,
) -> (Option<String>, Option<String>)
where
    F: FnMut(&str) -> bool,
{
    let mut last_cached = None;
    while !queue.is_empty() {
        let candidate = queue.remove(0);
        if is_cached_fresh(&candidate) {
            last_cached = Some(candidate);
        } else {
            return (last_cached, Some(candidate));
        }
    }
    (last_cached, None)
}

fn allow_set_foreground_any() {
    type AllowFn = unsafe extern "system" fn(u32) -> i32;
    let user32 = to_wide("user32.dll");
    if let Ok(module) =
        unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(PCWSTR(user32.as_ptr())) }
    {
        if let Some(proc) = unsafe {
            windows::Win32::System::LibraryLoader::GetProcAddress(
                module,
                windows::core::PCSTR(c"AllowSetForegroundWindow".as_ptr().cast()),
            )
        } {
            let f: AllowFn = unsafe { std::mem::transmute::<usize, AllowFn>(proc as usize) };
            unsafe {
                let _ = f(0xFFFF_FFFF);
            }
        }
    }
}

fn is_desktop_tool_action(action: &str) -> bool {
    matches!(
        action,
        "taskbar-config"
            | "taskbar-restore"
            | "top-bar-config"
            | "top-bar-restore"
            | "top-bar-capture-on"
            | "top-bar-capture-off"
            | "cursor-config"
            | "cursor-restore"
            | "lock-screen-config"
            | "lock-screen-activate"
            | "lock-screen-sync-now"
            | "lock-screen-service-install"
            | "lock-screen-service-uninstall"
            | "lock-screen-guard-reset"
            | "taskbar-hud-config"
            | "taskbar-hud-restore"
            | "start-menu-config"
            | "start-menu-restore"
            | "shell-panels-config"
            | "shell-panels-restore"
            | "explorer-config"
            | "explorer-restore"
            | "radial-config"
            | "radial-config-commit"
            | "radial-capture-on"
            | "radial-capture-off"
            | "radial-toggle"
            | "radial-open"
            | "widgets-config"
            | "widgets-restore"
    )
}

fn load_playlists() -> Result<Vec<Playlist>> {
    let file = paths::data_directory()?.join("playlists.json");
    if !file.is_file() {
        return Ok(Vec::new());
    }
    let value = fileio::read_json(&file, 4 * 1024 * 1024)?;
    let array = value
        .as_array()
        .ok_or_else(|| Error::new("Playlist limit"))?;
    if array.len() > 16 {
        return Err(Error::new("Playlist limit"));
    }
    let mut lists = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    for item in array {
        let playlist = Playlist::parse(item)?;
        if !ids.insert(playlist.id.clone()) {
            return Err(Error::new("Duplicate playlist ID"));
        }
        lists.push(playlist);
    }
    Ok(lists)
}

fn resolve_analysis_display(context: &JobContext) -> (u32, u32, u64, f64, &str) {
    let display = context.display.as_ref();
    let mut width = display
        .map(|mapping| (mapping.bounds.right - mapping.bounds.left) as u32)
        .unwrap_or(0);
    let mut height = display
        .map(|mapping| (mapping.bounds.bottom - mapping.bounds.top) as u32)
        .unwrap_or(0);
    if width == 0 || height == 0 {
        width = 1920;
        height = 1080;
    }
    let refresh = display
        .filter(|mapping| mapping.refresh_denominator != 0)
        .map(|mapping| f64::from(mapping.refresh_numerator) / f64::from(mapping.refresh_denominator))
        .unwrap_or(60.0);
    let adapter = display.map(|mapping| mapping.adapter).unwrap_or(0);
    let monitor = display.map(|mapping| mapping.monitor.as_str()).unwrap_or("");
    (width, height, adapter, refresh, monitor)
}

fn format_optimization_summary(plan: &Json) -> String {
    let mut description = format!(
        "Original / {}×{} · {:.2} FPS · {:.1} Mbps · {} MiB\nCopy / {}×{} · {:.2} FPS · {:.1} Mbps · ~{} MiB\n{}",
        number(plan, "source_width") as i64,
        number(plan, "source_height") as i64,
        number(plan, "source_fps"),
        number(plan, "source_bitrate") / 1_000_000.0,
        (number(plan, "bytes") / 1_048_576.0) as i64,
        number(plan, "width") as i64,
        number(plan, "height") as i64,
        number(plan, "fps"),
        number(plan, "bitrate") / 1_000_000.0,
        (number(plan, "estimated_bytes") / 1_048_576.0) as i64,
        text(plan, "expected_benefit", "")
    );
    if number(plan, "attached_displays") > 0.0 {
        description += &format!(
            "\nSized for {} × {} at {:.0} Hz, fit '{}'",
            number(plan, "monitor_width") as i64,
            number(plan, "monitor_height") as i64,
            number(plan, "monitor_refresh"),
            text(plan, "monitor_fit", "fill")
        );
    }
    description
}

fn startup_status_after_job<FQuery>(action: &str, mapped: bool, query: FQuery) -> Option<bool>
where
    FQuery: FnOnce() -> bool,
{
    if action == "startup-toggle" || action == "startup-query" || (action == "status" && mapped) {
        Some(query())
    } else {
        None
    }
}

fn apply_startup_toggle<FPath, FConfig>(
    enable: bool,
    resolve_runtime: FPath,
    configure: FConfig,
) -> Result<()>
where
    FPath: FnOnce() -> Result<PathBuf>,
    FConfig: FnOnce(bool, &Path) -> Result<()>,
{
    if enable {
        let runtime = resolve_runtime()?;
        configure(true, &runtime)
    } else {
        configure(false, Path::new(""))
    }
}

fn fnv1a_thumb_hash(poster_path: &str, size: u64, modified: u64) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in poster_path.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    for b in size.to_le_bytes().into_iter().chain(modified.to_le_bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn load_or_cache_library_thumb(directory: &Path, poster_path: &str) -> Option<imaging::Still> {
    let src = Path::new(poster_path);
    if !src.is_file() {
        return None;
    }
    let facts = fileio::file_facts(src).ok()?;
    let thumbs_dir = directory.join("thumbs");
    let thumb_path = thumbs_dir.join(format!(
        "{:016x}.png",
        fnv1a_thumb_hash(poster_path, facts.size, facts.modified)
    ));
    if thumb_path.is_file() {
        if let Ok(still) = imaging::read_still(&thumb_path, 160, 90) {
            return Some(still);
        }
    }
    let still = imaging::read_still(src, 160, 90).ok()?;
    if std::fs::create_dir_all(&thumbs_dir).is_ok() {
        let tmp = thumbs_dir.join(format!(
            "{:016x}.tmp",
            fnv1a_thumb_hash(poster_path, facts.size, facts.modified)
        ));
        if imaging::save_png_from_bgra(&still.pixels, still.width, still.height, &tmp, 160, 90)
            .is_ok()
        {
            let _ = std::fs::remove_file(&thumb_path);
            let _ = std::fs::rename(&tmp, &thumb_path);
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    Some(still)
}

fn wait_for_runtime_ready_with<F>(
    max_wait: Duration,
    poll_interval: Duration,
    mut probe: F,
) -> Json
where
    F: FnMut() -> Json,
{
    let deadline = Instant::now() + max_wait;
    loop {
        let current = probe();
        if text(&current, "state", "not-running") != "not-running" || Instant::now() >= deadline {
            return current;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(remaining.min(poll_interval));
    }
}

fn wait_for_runtime_ready(identity: &litewall_win::ipc::Identity, max_wait: Duration) -> Json {
    wait_for_runtime_ready_with(max_wait, Duration::from_millis(25), || {
        status_timeout(identity, Duration::from_millis(1500)).unwrap_or_else(|_| {
            let mut value = Json::object();
            value.set("state", "not-running");
            value
        })
    })
}

fn wait_while_video_starting(identity: &litewall_win::ipc::Identity, max_wait: Duration) -> Json {
    let deadline = Instant::now() + max_wait;
    loop {
        let polled = status_timeout(identity, Duration::from_millis(1500)).unwrap_or_else(|_| {
            let mut value = Json::object();
            value.set("state", "not-running");
            value
        });
        if text(&polled, "state", "not-running") != "video-starting" || Instant::now() >= deadline {
            return polled;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(remaining.min(Duration::from_millis(25)));
    }
}

fn run_job(
    action: &str,
    context: &JobContext,
    identity: &litewall_win::ipc::Identity,
    directory: &Path,
    window: isize,
    serial: u32,
) -> JobResult {
    let mut result = JobResult {
        action: action.into(),
        error: String::new(),
        preview: Json::Null,
        repair_preview: Json::Null,
        prepared_preview: Json::Null,
        applied_path: String::new(),
        applied_source_path: String::new(),
        reply: Json::Null,
        plan: Json::Null,
        outputs: Vec::new(),
        mapped: false,
        startup_enabled: None,
        stills: Vec::new(),
    };
    let status_value = |identity: &litewall_win::ipc::Identity| {
        status_timeout(identity, Duration::from_millis(2500)).unwrap_or_else(|_| {
            let mut value = Json::object();
            value.set("state", "not-running");
            value
        })
    };
    let outcome = (|| -> Result<()> {
        let _apartment = JobApartment::new()?;
        if context.map {
            let topology = litewall_win::desktop::inspect_topology(false);
            result.outputs = if !topology.outputs.is_empty() {
                topology.outputs
            } else {
                litewall_win::mapping::inspect_output_mapping(&topology)
            };
            result.mapped = true;
        }
        match action {
            "status" | "preview-still" => {
                for (path, main) in &context.stills {
                    let loaded = if *main {
                        imaging::read_still(Path::new(path), 1280, 720).ok()
                    } else {
                        load_or_cache_library_thumb(directory, path)
                    };
                    if let Some(still) = loaded {
                        result.stills.push((path.clone(), Arc::new(still)));
                    }
                }
                result.startup_enabled =
                    startup_status_after_job(action, context.map, media_jobs::query_startup_status);
                result.reply = status_value(identity);
            }
            "startup-query" => {
                result.startup_enabled =
                    startup_status_after_job(action, context.map, media_jobs::query_startup_status);
            }
            "startup-toggle" => {
                let enable = context
                    .startup_target
                    .unwrap_or_else(|| !media_jobs::query_startup_status());
                let toggle_res = apply_startup_toggle(enable, runtime_executable, |en, path| {
                    startup_task::configure_startup_task(en, path)
                });
                result.startup_enabled =
                    startup_status_after_job(action, context.map, media_jobs::query_startup_status);
                toggle_res?;
                result.reply = status_value(identity);
            }
            "preview" => {
                let cache = directory.join("Library");
                std::fs::create_dir_all(&cache)
                    .map_err(|error| Error::new(format!("preview cache: {error}")))?;
                let image = cache.join(format!("{}.png", guid_string()));
                let preview = media_jobs::make_preview(Path::new(&context.path), &image)?;
                let still_path = text(&preview, "poster", "");
                if let Ok(still) = imaging::read_still(Path::new(&still_path), 1280, 720) {
                    result.stills.push((still_path.clone(), Arc::new(still)));
                }
                result.preview = preview;
                result.reply = status_value(identity);
            }
            "repair-preview" => {
                let repair_is_web = !context.repair_path.is_empty()
                    && media_jobs::media_kind_for_path(Path::new(&context.repair_path)) == "web";
                let repair_exists = !context.repair_path.is_empty()
                    && (repair_is_web && {
                        let low = context.repair_path.to_ascii_lowercase();
                        low.starts_with("https://") || low.starts_with("http://")
                    } || Path::new(&context.repair_path).is_file());
                if repair_exists {
                    let cache = directory.join("Library");
                    std::fs::create_dir_all(&cache)
                        .map_err(|error| Error::new(format!("preview cache: {error}")))?;
                    let image = cache.join(format!("{}.png", guid_string()));
                    let preview =
                        media_jobs::make_preview(Path::new(&context.repair_path), &image)?;
                    let still_path = text(&preview, "poster", "");
                    if let Some(still) = load_or_cache_library_thumb(directory, &still_path) {
                        result.stills.push((still_path.clone(), Arc::new(still)));
                    }
                    result.repair_preview = preview;
                }
            }
            "apply" | "apply-playlist" => {
                let kind = media_jobs::media_kind_for_path(Path::new(&context.path));
                let metadata = &context.metadata;
                if kind != "web" && metadata.is_object() {
                    let facts = fileio::file_facts(Path::new(&context.path))?;
                    if number(metadata, "bytes") != facts.size as f64
                        || text(metadata, "revision", "") != facts.modified.to_string()
                    {
                        return Err(Error::new("Video changed; choose it again before applying"));
                    }
                }
                let mut target_path = context.path.clone();
                let mut target_poster = context.poster.clone();
                let mut new_prepared_preview: Option<Json> = None;
                let mut reused_prepared = false;
                if kind == "video" && context.auto_optimize {
                    let (mon_w, mon_h, adapter, mon_hz, target_mon) =
                        resolve_analysis_display(context);
                    if let Ok(plan) = media_jobs::optimization_plan(
                        Path::new(&context.path),
                        mon_w,
                        mon_h,
                        "efficient",
                        adapter,
                        mon_hz,
                        &context.fit,
                        target_mon,
                        context.outputs_len(),
                    ) {
                        result.plan = plan.clone();
                        if plan.bool_field("conversion_useful") == Some(true)
                            && plan.bool_field("target_device_supported") == Some(true)
                        {
                            if !context.existing_prepared_path.is_empty()
                                && Path::new(&context.existing_prepared_path).is_file()
                            {
                                target_path = context.existing_prepared_path.clone();
                                if !context.existing_prepared_poster.is_empty() {
                                    target_poster = context.existing_prepared_poster.clone();
                                }
                                reused_prepared = true;
                            } else {
                                let prepared = directory.join("Prepared");
                                if std::fs::create_dir_all(&prepared).is_ok() {
                                    let stem = Path::new(&context.path)
                                        .file_stem()
                                        .map(|value| value.to_string_lossy().to_string())
                                        .unwrap_or_default();
                                    let copy_path =
                                        prepared.join(format!("{stem}-lite-{}.mp4", guid_string()));
                                    let poster_path = prepared.join(format!("{}.png", guid_string()));
                                    let window_value = window;
                                    match media_jobs::optimize_copy_with_lock(
                                        Path::new(&context.path),
                                        &copy_path,
                                        &plan,
                                        |percent| unsafe {
                                            let _ = PostMessageW(
                                                Some(HWND(window_value as *mut core::ffi::c_void)),
                                                PROGRESS_MESSAGE,
                                                WPARAM(serial as usize),
                                                LPARAM(percent as isize),
                                            );
                                        },
                                        &context.cancellation,
                                        false,
                                    ) {
                                        Ok(_) => {
                                            if let Ok(mut preview) =
                                                media_jobs::make_preview(&copy_path, &poster_path)
                                            {
                                                preview.set("original_path", context.path.clone());
                                                preview.set("optimizer_preset", "efficient");
                                                target_path =
                                                    copy_path.to_string_lossy().to_string();
                                                target_poster =
                                                    poster_path.to_string_lossy().to_string();
                                                new_prepared_preview = Some(preview);
                                            } else {
                                                let _ = std::fs::remove_file(&copy_path);
                                                let _ = std::fs::remove_file(&poster_path);
                                            }
                                        }
                                        Err(_) => {
                                            let _ = std::fs::remove_file(&copy_path);
                                            if context.cancellation.load(Ordering::Relaxed) {
                                                return Err(Error::new("Cancelled"));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let (cli_flag, ipc_verb) = match kind {
                    "gif" => ("--set-gif", "set-gif"),
                    "image" => ("--set-image", "set-image"),
                    "web" => ("--set-web", "set-web"),
                    _ => ("--set-video", "set-video"),
                };
                let current = status_value(identity);
                let apply_outcome: Result<()> = if text(&current, "state", "not-running")
                    == "not-running"
                {
                    let engine = runtime_executable()?;
                    let settings_file = directory.join("launch-settings.json");
                    fileio::write_json(&settings_file, &context.settings.json())?;
                    let mut command = std::process::Command::new(&engine);
                    command
                        .arg(cli_flag)
                        .arg(&target_path)
                        .arg("--fit")
                        .arg(&context.fit)
                        .arg("--monitor-mode")
                        .arg(&context.monitor_mode);
                    if kind != "image" && !target_poster.is_empty() && Path::new(&target_poster).is_file() {
                        command.arg("--poster").arg(&target_poster);
                    }
                    if !context.output.is_empty() {
                        command.arg("--output").arg(&context.output);
                    }
                    if !context.identity.is_empty() {
                        command.arg("--identity").arg(&context.identity);
                    }
                    if context.fix_fit {
                        command.arg("--fix-fit");
                    }
                    command.arg("--settings-file").arg(&settings_file);
                    use std::os::windows::process::CommandExt;
                    command
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| {
                            Error::new(format!("Launch Lite Wallpaper runtime: {error}"))
                        })?;
                    let current = wait_for_runtime_ready(identity, Duration::from_secs(6));
                    if text(&current, "product", "") != "Lite Wallpaper" {
                        return Err(Error::new("Packaged runtime did not become ready"));
                    }
                    result.reply = wait_while_video_starting(identity, Duration::from_secs(4));
                    Ok(())
                } else {
                    if context.fix_fit {
                        let mut fix = Command::default();
                        fix.verb = "fix-fit".into();
                        let reply = send_command(identity, &fix)?;
                        if reply.bool_field("ok") == Some(false) {
                            return Err(Error::new(text(
                                &reply,
                                "error",
                                "Wallpaper fit change failed",
                            )));
                        }
                    }
                    let mut command = Command::default();
                    command.verb = ipc_verb.into();
                    command.path = target_path.clone();
                    if kind != "image" {
                        command.poster = target_poster.clone();
                    }
                    command.fit = context.fit.clone();
                    command.rotation = context.rotation;
                    command.monitor_mode = context.monitor_mode.clone();
                    command.output = context.output.clone();
                    command.identity = context.identity.clone();
                    command.settings = context.settings.clone();
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        Err(Error::new(text(&reply, "error", "Runtime command failed")))
                    } else {
                        result.reply = status_value(identity);
                        Ok(())
                    }
                };
                if let Err(err) = apply_outcome {
                    if new_prepared_preview.is_some() {
                        let _ = std::fs::remove_file(&target_path);
                        let _ = std::fs::remove_file(&target_poster);
                    }
                    return Err(err);
                }
                if let Some(preview) = new_prepared_preview {
                    result.prepared_preview = preview;
                    result.applied_path = target_path;
                    result.applied_source_path = context.path.clone();
                } else if reused_prepared {
                    result.applied_path = target_path;
                    result.applied_source_path = context.path.clone();
                }
            }
            "rotation" => {
                let current = status_value(identity);
                if text(&current, "state", "not-running") != "not-running" {
                    let mut command = Command::default();
                    command.verb = "rotation".into();
                    command.rotation = context.rotation;
                    command.output = context.output.clone();
                    command.identity = context.identity.clone();
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Live rotation update rejected",
                        )));
                    }
                    result.reply = status_value(identity);
                } else {
                    result.reply = current;
                }
            }
            "fit" => {
                let current = status_value(identity);
                if text(&current, "state", "not-running") != "not-running" {
                    let mut command = Command::default();
                    command.verb = "fit".into();
                    command.fit = context.fit.clone();
                    command.output = context.output.clone();
                    command.identity = context.identity.clone();
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Live framing update rejected",
                        )));
                    }
                    result.reply = status_value(identity);
                } else {
                    result.reply = current;
                }
            }
            "monitor-mode" => {
                let current = status_value(identity);
                if text(&current, "state", "not-running") != "not-running" {
                    let mut command = Command::default();
                    command.verb = "monitor-mode".into();
                    command.monitor_mode = context.monitor_mode.clone();
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Monitor mode update rejected",
                        )));
                    }
                    result.reply = status_value(identity);
                } else {
                    result.reply = current;
                }
            }
            "settings" | "live" => {
                let current = status_value(identity);
                if text(&current, "state", "not-running") != "not-running" {
                    let mut command = Command::default();
                    command.verb = "settings".into();
                    command.output = context.output.clone();
                    command.identity = context.identity.clone();
                    command.settings = context.settings.clone();
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Live output settings rejected",
                        )));
                    }
                    result.reply = status_value(identity);
                } else {
                    result.reply = current;
                }
            }
            "pause" | "resume" | "restore" | "stop" => {
                let current = status_value(identity);
                if text(&current, "state", "not-running") != "not-running" {
                    let mut command = Command::default();
                    command.verb = action.into();
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(&reply, "error", "Runtime command failed")));
                    }
                    if action == "restore" || action == "stop" {
                        for _ in 0..60 {
                            if !litewall_win::ipc::pipe_present(identity) {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(25));
                        }
                    }
                    result.reply = status_value(identity);
                } else {
                    result.reply = current;
                }
            }
            "playlist" | "next" | "previous" => {
                let current = status_value(identity);
                if text(&current, "state", "not-running") != "not-running" {
                    let mut command = Command::default();
                    command.verb = action.into();
                    command.output = context.output.clone();
                    command.identity = context.identity.clone();
                    if action == "playlist" {
                        command.playlist = context.playlist_id.clone();
                    }
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(&reply, "error", "Runtime command failed")));
                    }
                    result.reply = status_value(identity);
                } else {
                    return Err(Error::new("Apply a wallpaper before starting a playlist"));
                }
            }
            "analyze" => {
                let (width, height, adapter, refresh, target_monitor) =
                    resolve_analysis_display(context);
                result.plan = media_jobs::optimization_plan(
                    Path::new(&context.path),
                    width,
                    height,
                    &context.preset,
                    adapter,
                    refresh,
                    &context.choice,
                    target_monitor,
                    context.outputs_len(),
                )?;
                result.reply = status_value(identity);
            }
            "convert" => {
                if !context.plan.is_object() {
                    return Err(Error::new("Analyze this source before conversion"));
                }
                let prepared = directory.join("Prepared");
                std::fs::create_dir_all(&prepared)
                    .map_err(|error| Error::new(format!("Prepared directory: {error}")))?;
                let stem = Path::new(&context.path)
                    .file_stem()
                    .map(|value| value.to_string_lossy().to_string())
                    .unwrap_or_default();
                let copy = prepared.join(format!("{stem}-lite-{}.mp4", guid_string()));
                let window_value = window;
                result.preview = {
                    let copy_path = copy.clone();
                    let info = media_jobs::optimize_copy_with_lock(
                        Path::new(&context.path),
                        &copy_path,
                        &context.plan,
                        |percent| unsafe {
                            let _ = PostMessageW(
                                Some(HWND(window_value as *mut core::ffi::c_void)),
                                PROGRESS_MESSAGE,
                                WPARAM(serial as usize),
                                LPARAM(percent as isize),
                            );
                        },
                        &context.cancellation,
                        false,
                    )?;
                    let mut preview = media_jobs::make_preview(
                        &copy_path,
                        &prepared.join(format!("{}.png", guid_string())),
                    )?;
                    let _ = info;
                    preview.set("original_path", context.path.clone());
                    preview.set("optimizer_preset", context.preset.clone());
                    preview
                };
                result.plan = context.plan.clone();
                result.reply = status_value(identity);
            }
            "taskbar-config" => {
                fileio::write_json(&directory.join("taskbar.json"), &context.taskbar.json())?;
                let mut command = Command::default();
                command.verb = "taskbar-config".into();
                command.payload = context.taskbar.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Taskbar update failed",
                        )));
                    }
                    result.reply = reply;
                } else if context.taskbar.enabled {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    result.reply = wait_for_runtime_ready(identity, Duration::from_secs(4));
                } else {
                    litewall_win::taskbar::TaskbarController::new().restore();
                    result.reply = status_value(identity);
                }
            }
            "taskbar-restore" => {
                let mut disabled = context.taskbar.clone();
                disabled.enabled = false;
                fileio::write_json(&directory.join("taskbar.json"), &disabled.json())?;
                let mut command = Command::default();
                command.verb = "taskbar-restore".into();
                command.payload = disabled.json();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    litewall_win::taskbar::TaskbarController::new().restore();
                    result.reply = status_value(identity);
                }
            }
            "top-bar-config" => {
                fileio::write_json(&directory.join("top-bar.json"), &context.top_bar.json())?;
                let mut command = Command::default();
                command.verb = "top-bar-config".into();
                command.payload = context.top_bar.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(&reply, "error", "Top Bar update failed")));
                    }
                    result.reply = reply;
                } else if context.top_bar.enabled {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    result.reply = wait_for_runtime_ready(identity, Duration::from_secs(4));
                } else {
                    result.reply = status_value(identity);
                }
            }
            "top-bar-restore" => {
                let mut disabled = context.top_bar.clone();
                disabled.enabled = false;
                fileio::write_json(&directory.join("top-bar.json"), &disabled.json())?;
                let mut command = Command::default();
                command.verb = "top-bar-restore".into();
                command.payload = disabled.json();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    result.reply = status_value(identity);
                }
            }
            "top-bar-capture-on" | "top-bar-capture-off" => {
                let mut payload = Json::object();
                payload.set("capturing", action == "top-bar-capture-on");
                let mut command = Command::default();
                command.verb = "top-bar-capture".into();
                command.payload = payload;
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    result.reply = status_value(identity);
                }
            }
            "cursor-config" => {
                fileio::write_json(&directory.join("cursor.json"), &context.cursor.json())?;
                let mut command = Command::default();
                command.verb = "cursor-config".into();
                command.payload = context.cursor.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(&reply, "error", "Cursor update failed")));
                    }
                    result.reply = reply;
                } else if context.cursor.enabled {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    result.reply = wait_for_runtime_ready(identity, Duration::from_secs(4));
                } else {
                    result.reply = status_value(identity);
                }
            }
            "cursor-restore" => {
                let mut disabled = context.cursor.clone();
                disabled.enabled = false;
                fileio::write_json(&directory.join("cursor.json"), &disabled.json())?;
                let mut command = Command::default();
                command.verb = "cursor-restore".into();
                command.payload = disabled.json();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    result.reply = status_value(identity);
                }
            }
            "lock-screen-config" => {
                fileio::write_json(
                    &directory.join("lock-screen.json"),
                    &context.lock_screen.json(),
                )?;
                let mut command = Command::default();
                command.verb = "lock-screen-config".into();
                command.payload = context.lock_screen.json();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else if context.lock_screen.sync_os_lock_wallpaper
                    || context.lock_screen.live_standby_enabled
                {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    let ready = wait_for_runtime_ready(identity, Duration::from_secs(4));
                    result.reply = send_command(identity, &command).unwrap_or(ready);
                } else {
                    result.reply = status_value(identity);
                }
            }
            "lock-screen-activate"
            | "lock-screen-sync-now"
            | "lock-screen-service-install"
            | "lock-screen-service-uninstall"
            | "lock-screen-guard-reset" => {
                let mut command = Command::default();
                command.verb = action.into();
                if action == "lock-screen-activate" {
                    let mut payload = Json::object();
                    payload.set("preview", true);
                    command.payload = payload;
                }
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    let ready = wait_for_runtime_ready(identity, Duration::from_secs(4));
                    result.reply = send_command(identity, &command).unwrap_or(ready);
                }
            }
            "taskbar-hud-config" => {
                fileio::write_json(
                    &directory.join("taskbar-hud.json"),
                    &context.taskbar_hud.json(),
                )?;
                let mut command = Command::default();
                command.verb = "taskbar-hud-config".into();
                command.payload = context.taskbar_hud.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Taskbar Live Stats update failed",
                        )));
                    }
                    result.reply = reply;
                } else if context.taskbar_hud.enabled {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    result.reply = wait_for_runtime_ready(identity, Duration::from_secs(4));
                } else {
                    result.reply = status_value(identity);
                }
            }
            "taskbar-hud-restore" => {
                let mut disabled = context.taskbar_hud.clone();
                disabled.enabled = false;
                fileio::write_json(&directory.join("taskbar-hud.json"), &disabled.json())?;
                let mut command = Command::default();
                command.verb = "taskbar-hud-restore".into();
                command.payload = disabled.json();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    result.reply = status_value(identity);
                }
            }
            "start-menu-config" => {
                fileio::write_json(&directory.join("start-menu.json"), &context.start_menu.json())?;
                let mut command = Command::default();
                command.verb = "start-menu-config".into();
                command.payload = context.start_menu.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Start Menu update failed",
                        )));
                    }
                    result.reply = reply;
                } else if context.start_menu.enabled {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    result.reply = wait_for_runtime_ready(identity, Duration::from_secs(4));
                } else {
                    litewall_win::start_menu::StartMenuController::new().restore();
                    result.reply = status_value(identity);
                }
            }
            "start-menu-restore" => {
                let mut disabled = context.start_menu.clone();
                disabled.enabled = false;
                fileio::write_json(&directory.join("start-menu.json"), &disabled.json())?;
                let mut command = Command::default();
                command.verb = "start-menu-restore".into();
                command.payload = disabled.json();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    litewall_win::start_menu::StartMenuController::new().restore();
                    result.reply = status_value(identity);
                }
            }
            "shell-panels-config" => {
                fileio::write_json(
                    &directory.join("shell-panels.json"),
                    &context.shell_panels.json(),
                )?;
                let mut command = Command::default();
                command.verb = "shell-panels-config".into();
                command.payload = context.shell_panels.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(&reply, "error", "Panels update failed")));
                    }
                    result.reply = reply;
                } else if context.shell_panels.enabled {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    result.reply = wait_for_runtime_ready(identity, Duration::from_secs(4));
                } else {
                    litewall_win::shell_panels::ShellPanelsController::new().restore();
                    result.reply = status_value(identity);
                }
            }
            "shell-panels-restore" => {
                let mut disabled = context.shell_panels.clone();
                disabled.enabled = false;
                fileio::write_json(&directory.join("shell-panels.json"), &disabled.json())?;
                let mut command = Command::default();
                command.verb = "shell-panels-restore".into();
                command.payload = disabled.json();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    litewall_win::shell_panels::ShellPanelsController::new().restore();
                    result.reply = status_value(identity);
                }
            }
            "explorer-config" => {
                fileio::write_json(&directory.join("explorer.json"), &context.explorer.json())?;
                let mut command = Command::default();
                command.verb = "explorer-config".into();
                command.payload = context.explorer.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(&reply, "error", "Explorer update failed")));
                    }
                    result.reply = reply;
                } else if context.explorer.enabled {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    result.reply = wait_for_runtime_ready(identity, Duration::from_secs(4));
                } else {
                    litewall_win::explorer::ExplorerController::new().restore();
                    result.reply = status_value(identity);
                }
            }
            "explorer-restore" => {
                let mut disabled = context.explorer.clone();
                disabled.enabled = false;
                fileio::write_json(&directory.join("explorer.json"), &disabled.json())?;
                let mut command = Command::default();
                command.verb = "explorer-restore".into();
                command.payload = disabled.json();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    litewall_win::explorer::ExplorerController::new().restore();
                    result.reply = status_value(identity);
                }
            }
            "radial-capture-on" | "radial-capture-off" => {
                let mut payload = Json::object();
                payload.set("capturing", action == "radial-capture-on");
                let mut command = Command::default();
                command.verb = "radial-capture".into();
                command.payload = payload;
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    result.reply = status_value(identity);
                }
            }
            "radial-config" | "radial-config-commit" => {
                fileio::write_json(&directory.join("radial-wheel.json"), &context.radial.json())?;
                if action == "radial-config-commit" {
                    let mut cap_payload = Json::object();
                    cap_payload.set("capturing", false);
                    let mut cap_cmd = Command::default();
                    cap_cmd.verb = "radial-capture".into();
                    cap_cmd.payload = cap_payload;
                    let _ = send_command(identity, &cap_cmd);
                }
                let mut command = Command::default();
                command.verb = "radial-config".into();
                command.payload = context.radial.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Radial wheel update failed",
                        )));
                    }
                    result.reply = reply;
                } else if context.radial.enabled && context.radial.floating_button {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    result.reply = wait_for_runtime_ready(identity, Duration::from_secs(4));
                } else {
                    result.reply = status_value(identity);
                }
            }
            "radial-toggle" | "radial-open" => {
                fileio::write_json(&directory.join("radial-wheel.json"), &context.radial.json())?;
                let mut command = Command::default();
                command.verb = action.into();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--radial-open")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Open Radial Wheel: {error}")))?;
                    result.reply = wait_for_runtime_ready(identity, Duration::from_secs(4));
                }
            }
            "widgets-config" => {
                fileio::write_json(&directory.join("widgets.json"), &context.widgets.json())?;
                let mut command = Command::default();
                command.verb = "widgets-config".into();
                command.payload = context.widgets.json();
                if let Ok(reply) = send_command(identity, &command) {
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(
                            &reply,
                            "error",
                            "Desktop Widgets update failed",
                        )));
                    }
                    result.reply = reply;
                } else if context.widgets.any_active() {
                    let engine = runtime_executable()?;
                    use std::os::windows::process::CommandExt;
                    std::process::Command::new(&engine)
                        .arg("--start")
                        .creation_flags(0x08000000)
                        .spawn()
                        .map_err(|error| Error::new(format!("Launch desktop runtime: {error}")))?;
                    result.reply = wait_for_runtime_ready(identity, Duration::from_secs(4));
                } else {
                    result.reply = status_value(identity);
                }
            }
            "widgets-restore" => {
                let mut disabled = context.widgets.clone();
                disabled.enabled = false;
                fileio::write_json(&directory.join("widgets.json"), &disabled.json())?;
                let mut command = Command::default();
                command.verb = "widgets-restore".into();
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    result.reply = status_value(identity);
                }
            }
            _ => return Err(Error::new("unknown UI action")),
        }
        Ok(())
    })();
    if let Err(error) = outcome {
        result.error = error.to_string();
    }
    result
}

impl JobContext {
    fn outputs_len(&self) -> u32 {
        if self.display.is_some() {
            1
        } else {
            0
        }
    }
}

impl App {
    fn prepare_capture(&mut self, page: i32, tab: i32, size: Option<(i32, i32)>) {
        self.static_capture_glow = true;
        if let Some((w, h)) = size {
            self.size_window_to(None, w, h);
        }
        self.page = page.clamp(0, 4);
        self.inspector_tab = tab.clamp(0, 1);
        if self.page == PAGE_DESKTOP {
            self.desktop_tab =
                if tab == DESKTOP_TAB_TOP_BAR_BEHAVIOR || tab == DESKTOP_TAB_TASKBAR_TWEAKS {
                    tab
                } else {
                    tab.clamp(0, 8)
                };
        }
        if std::env::var_os("LITEWALLPAPER_UPDATE_URL").is_some() {
            self.available_update = updates::check_for_update(true);
            if self.available_update.is_some()
                && std::env::var_os("LITEWALLPAPER_CAPTURE_UPDATE_MODAL").is_some()
            {
                self.update_modal_open = true;
            }
        }
        if let Some(mode) = std::env::var_os("LITEWALLPAPER_CAPTURE_WELCOME_MODAL") {
            self.welcome_modal_open = true;
            self.welcome_is_update = true;
            if mode == "countdown" {
                self.welcome_subscribed_at = Some(Instant::now() - Duration::from_millis(900));
            } else {
                self.welcome_subscribed_at = None;
            }
        }
        self.place();
    }

    fn capture_window(&mut self, path: &Path) -> Result<()> {
        let mut rect = RECT::default();
        unsafe {
            let _ = GetClientRect(self.window, &mut rect);
        }
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of_val(&info.bmiHeader) as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB.0;
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }
            .map_err(|_| Error::new("Create screenshot surface"))?;
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.0.is_null() {
            return Err(Error::new("Create screenshot context"));
        }
        let old = unsafe { SelectObject(dc, HGDIOBJ(bitmap.0)) };
        self.paint(Some(dc));
        unsafe {
            SelectObject(dc, old);
        }
        let length = (width as usize) * (height as usize) * 4;
        if bits.is_null() {
            return Err(Error::new("Screenshot pixels"));
        }
        let mut pixels = unsafe { std::slice::from_raw_parts(bits as *const u8, length) }.to_vec();
        for alpha in pixels.iter_mut().skip(3).step_by(4) {
            *alpha = 255;
        }
        unsafe {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            let _ = DeleteDC(dc);
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| Error::new(format!("Screenshot folder: {error}")))?;
        }
        imaging::save_png_from_bgra(
            &pixels,
            width as u32,
            height as u32,
            path,
            width as u32,
            height as u32,
        )?;
        Ok(())
    }
}

fn runtime_executable() -> Result<PathBuf> {
    let directory = executable()?
        .parent()
        .map(|value| value.to_path_buf())
        .ok_or_else(|| Error::new("Runtime location"))?;
    for name in ["LiteWallpaper.Runtime.exe", "LiteWallpaperRuntime.exe"] {
        let candidate = directory.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(Error::new(
        "LiteWallpaper.Runtime.exe is missing next to the control app",
    ))
}

#[cfg(test)]
mod unicode_tests {
    use super::{clean_pasted_text, decode_char};

    #[test]
    fn surrogate_pairs_become_one_scalar() {
        let mut pending = None;
        assert_eq!(decode_char(0xD83D, &mut pending), None);
        assert_eq!(decode_char(0xDE00, &mut pending), Some('😀'));
        assert_eq!(pending, None);
    }

    #[test]
    fn lone_low_surrogate_is_rejected() {
        let mut pending = None;
        assert_eq!(decode_char(0xDE00, &mut pending), None);
        assert_eq!(decode_char(0x4E2D, &mut pending), Some('中'));
    }

    #[test]
    fn pasted_text_is_single_line_and_bounded() {
        assert_eq!(clean_pasted_text("one\r\ntwo", 20), "one two");
        assert_eq!(clean_pasted_text("abcdef", 4), "abcd");
    }
}

#[cfg(test)]
mod output_selection_tests {
    use super::{selected_output_row, PRIMARY_TARGET};
    use litewall_core::Json;

    #[test]
    fn primary_target_matches_the_primary_runtime_row() {
        let mut row = Json::object();
        row.set("primary", true)
            .set("monitor", r"\?\display#one")
            .set("target", r"\?\display#one");
        assert!(selected_output_row(&row, PRIMARY_TARGET));
    }

    #[test]
    fn concrete_monitor_and_empty_selection_still_match() {
        let mut row = Json::object();
        row.set("primary", false)
            .set("monitor", r"\?\display#two")
            .set("target", r"\?\display#two");
        assert!(selected_output_row(&row, r"\?\display#two"));
        assert!(selected_output_row(&row, ""));
        assert!(!selected_output_row(&row, r"\?\display#one"));
        let unflagged_single = Json::parse(r#"{"primary":false,"monitor":"DISPLAY1","target":"DISPLAY1"}"#).unwrap();
        assert!(super::selected_output_row_in(&unflagged_single, PRIMARY_TARGET, 1));
        assert!(!super::selected_output_row_in(&unflagged_single, PRIMARY_TARGET, 2));
    }
}

#[cfg(test)]
mod wiring_tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_placed_control_is_registered_and_wired() {
        let specs = control_specs();
        let mut by_id: std::collections::BTreeMap<i32, Kind> = specs
            .iter()
            .map(|(kind, _, id)| (*id, *kind))
            .collect();
        for index in 0..SocialLinks::all.len() as i32 {
            by_id.insert(SOCIAL_BUTTON_BASE + index, Kind::Button);
        }
        for index in 0..WallpaperSources::all.len() as i32 {
            by_id.insert(WALLPAPER_SOURCE_BASE + index, Kind::Button);
        }

        let handled_buttons: HashSet<i32> = [
            TAB_WALLPAPER,
            TAB_PLAYLISTS,
            TAB_TOOLS,
            TAB_DESKTOP,
            INSPECTOR_PLAYBACK,
            INSPECTOR_ADJUST,
            SPEED_RESET,
            BROWSE,
            BTN_IMPORT_FOLDER,
            APPLY,
            PAUSE_BUTTON,
            STOP_BUTTON,
            REMOVE_ITEM,
            FAVORITE_BUTTON,
            PIN_BUTTON,
            LIBRARY_UP,
            LIBRARY_DOWN,
            REFRESH_STATUS,
            FILTER_ALL,
            FILTER_FAVORITES,
            FILTER_PINNED,
            FIT_FILL,
            FIT_FIT,
            FIT_STRETCH,
            FIT_CENTER,
            ROT_0,
            ROT_90,
            ROT_180,
            ROT_270,
            FPS_CAP_NATIVE,
            FPS_CAP_30,
            FPS_CAP_60,
            FPS_CAP_120,
            TRANSITION_OFF,
            TRANSITION_300,
            TRANSITION_500,
            TRANSITION_1000,
            AUDIO_MUTE,
            AUDIO_AUTO_OTHER,
            AUDIO_AUTO_FS,
            VISUAL_RESET,
            STARTUP_BUTTON,
            HOTKEYS_TOGGLE,
            PAUSE_APPS_SAVE,
            PAUSE_APPS_CYCLE,
            SET_DAY_WALLPAPER,
            CLEAR_DAY_WALLPAPER,
            SET_NIGHT_WALLPAPER,
            CLEAR_NIGHT_WALLPAPER,
            PLAYLIST_CREATE,
            PLAYLIST_RENAME,
            PLAYLIST_DELETE,
            PLAYLIST_ADD,
            PLAYLIST_REMOVE,
            PLAYLIST_UP,
            PLAYLIST_DOWN,
            PLAYLIST_SAVE,
            PLAYLIST_SHUFFLE,
            PLAYLIST_LOOP,
            PLAYLIST_START,
            PLAYLIST_PREVIOUS,
            PLAYLIST_NEXT,
            OPTIMIZE_BUTTON,
            AUTO_OPTIMIZE_TOGGLE,
            CONVERT_BUTTON,
            CANCEL_CONVERSION,
            PLAY_ORIGINAL,
            PLAY_PREPARED,
            REMOVE_PREPARED,
            RELINK_SOURCE,
            UPDATE_BUTTON,
            SUPPORT_BUTTON,
            WHEEL_BUTTON,
            SNOW_BUTTON,
            BTN_GUIDE,
            BTN_FOOTER_AUTO_OPT,
            CHK_TB_ENABLED,
            BTN_TB_RESTORE,
            BTN_TB_STYLE_BASE,
            BTN_TB_STYLE_BASE + 1,
            BTN_TB_STYLE_BASE + 2,
            BTN_TB_STYLE_ISLANDS,
            BTN_TB_STYLE_SHELF,
            BTN_TB_STYLE_NOTCH,
            CHK_TB_FLOATING,
            CHK_TB_HIDE_BORDER,
            CHK_TB_MAXIMIZED,
            CHK_TB_ADAPTIVE_FROST,
            CHK_TB_COMPACT,
            BTN_TB_SUBTAB_STYLE,
            BTN_TB_SUBTAB_TWEAKS,
            BTN_TB_COMBINE_BASE,
            BTN_TB_COMBINE_BASE + 1,
            BTN_TB_COMBINE_BASE + 2,
            CHK_TB_DOCK_ANIM,
            CHK_TB_HIDE_DESKTOP,
            CHK_TB_HIDE_BELL,
            CHK_TB_HIDE_CLOCK,
            CHK_TB_HIDE_INPUT,
            CHK_TB_HIDE_CHEVRON,
            BTN_DESKTOP_TAB_TB,
            BTN_DESKTOP_TAB_TOP_BAR,
            BTN_DESKTOP_TAB_CURSORS,
            CHK_CURSOR_ENABLED,
            BTN_CURSOR_RESTORE,
            BTN_CURSOR_PACK_BASE,
            BTN_CURSOR_PACK_BASE + 1,
            BTN_CURSOR_PACK_BASE + 2,
            BTN_CURSOR_PACK_BASE + 3,
            BTN_CURSOR_PACK_BASE + 4,
            BTN_CURSOR_PACK_BASE + 5,
            BTN_CURSOR_PACK_BASE + 6,
            BTN_CURSOR_PACK_BASE + 7,
            BTN_CURSOR_PACK_NATIVE,
            BTN_CURSOR_PACK_CUSTOM,
            BTN_CURSOR_BROWSE,
            CHK_REPLACE_UNCOMPRESSED,
            BTN_REMOVE_DUPLICATES,
            BTN_CURSOR_COLOR_BASE,
            BTN_CURSOR_COLOR_BASE + 1,
            BTN_CURSOR_COLOR_BASE + 2,
            BTN_CURSOR_COLOR_BASE + 3,
            BTN_CURSOR_COLOR_BASE + 4,
            BTN_CURSOR_COLOR_BASE + 5,
            BTN_CURSOR_COLOR_BASE + 6,
            BTN_CURSOR_COLOR_BASE + 7,
            CHK_CURSOR_RIPPLE,
            CHK_CURSOR_TRAIL,
            BTN_DESKTOP_TAB_LOCK_SCREEN,
            BTN_ADD_WEB_URL,
            CHK_LS_SYNC_OS,
            BTN_LS_SYNC_NOW,
            CHK_LS_NATIVE_LIVE,
            BTN_LS_SERVICE_ACTION,
            CHK_LS_FAST_BOOT,
            CHK_LS_PAUSE_ON_PIN,
            CHK_LS_LIVE_STANDBY,
            BTN_LS_PREVIEW_NOW,
            CHK_LS_LOCK_ON_WAKE,
            CHK_LS_ALL_MONITORS,
            CHK_LS_CLOCK,
            CHK_LS_DATE,
            CHK_LS_WEATHER,
            CHK_LS_MEDIA,
            CHK_LS_BATTERY,
            CHK_LS_CLOCK_24H,
            CHK_LS_SCREENSAVER,
            BTN_LS_RESET,
            BTN_DESKTOP_TAB_STATS,
            BTN_DESKTOP_TAB_SM,
            BTN_DESKTOP_TAB_PANELS,
            BTN_DESKTOP_TAB_EXPLORER,
            BTN_DESKTOP_TAB_WHEEL,
            BTN_PREFS_TAB_GENERAL,
            BTN_PREFS_TAB_AUTOMATION,
            BTN_PREFS_TAB_ABOUT,
            BTN_PREF_PROF_ADAPTIVE,
            BTN_STUDIO_THEME_DARK,
            BTN_STUDIO_THEME_LIGHT,
            BTN_PREF_PROF_ECO,
            BTN_PREF_PROF_CINEMA,
            BTN_LS_SOURCE_CURRENT,
            BTN_LS_CHOOSE_WALLPAPER,
            BTN_TOPBAR_PREVIEW_MODE,
            CHK_TOPBAR_ENABLED,
            BTN_TOPBAR_RESTORE,
            BTN_TOPBAR_MODE_BASE,
            BTN_TOPBAR_MODE_BASE + 1,
            BTN_TOPBAR_MODE_SPLIT,
            BTN_TOPBAR_MODE_ORB,
            BTN_TOPBAR_MODE_BASE + 2,
            BTN_TOPBAR_SURFACE_BASE,
            BTN_TOPBAR_SURFACE_BASE + 1,
            BTN_TOPBAR_SURFACE_BASE + 2,
            BTN_TOPBAR_SURFACE_BASE + 3,
            BTN_TOPBAR_SURFACE_FRAME,
            BTN_TOPBAR_MASCOT_BASE,
            BTN_TOPBAR_MASCOT_BASE + 1,
            BTN_TOPBAR_MASCOT_BASE + 2,
            BTN_TOPBAR_MASCOT_BASE + 3,
            BTN_TOPBAR_SCALE_BASE,
            BTN_TOPBAR_SCALE_BASE + 1,
            BTN_TOPBAR_SCALE_BASE + 2,
            BTN_TOPBAR_SCALE_BASE + 3,
            BTN_TOPBAR_GLOW_BASE,
            BTN_TOPBAR_GLOW_BASE + 1,
            BTN_TOPBAR_GLOW_BASE + 2,
            BTN_TOPBAR_GLOW_BASE + 3,
            BTN_TOPBAR_GLOW_BASE + 4,
            BTN_TOPBAR_GLOW_BASE + 5,
            BTN_TOPBAR_GLOW_BASE + 6,
            BTN_TOPBAR_GLOW_BASE + 7,
            CHK_TOPBAR_SHELF,
            CHK_TOPBAR_MINIMAL,
            CHK_TOPBAR_MEDIA,
            CHK_TOPBAR_MEDIA_PLAYING,
            CHK_TOPBAR_BRIGHTNESS,
            CHK_TOPBAR_VOLUME,
            CHK_TOPBAR_CLOCK,
            CHK_TOPBAR_CLOCK_24H,
            CHK_TOPBAR_REACTIVE_EYES,
            CHK_TOPBAR_FOCUS,
            CHK_TOPBAR_BATTERY,
            CHK_TOPBAR_NOTIFS,
            CHK_TOPBAR_QUICK,
            CHK_TOPBAR_ALL_MONS,
            CHK_TOPBAR_HIDE_FS,
            BTN_TOPBAR_SUBTAB_STYLE,
            BTN_TOPBAR_SUBTAB_BEHAVIOR,
            BTN_TOPBAR_TRIGGER_BASE,
            BTN_TOPBAR_TRIGGER_BASE + 1,
            BTN_TOPBAR_TRIGGER_BASE + 2,
            BTN_TOPBAR_TRIGGER_BASE + 3,
            BTN_TOPBAR_HOTKEY,
            BTN_TOPBAR_HOTKEY_CLEAR,
            BTN_TOPBAR_POS_BASE,
            BTN_TOPBAR_POS_BASE + 1,
            BTN_TOPBAR_POS_BASE + 2,
            BTN_TOPBAR_POS_BASE + 3,
            BTN_TOPBAR_POS_BASE + 4,
            BTN_TOPBAR_POS_BASE + 5,
            BTN_TOPBAR_POS_BASE + 6,
            BTN_TOPBAR_POS_BASE + 7,
            BTN_TOPBAR_POS_RESET,
            BTN_TOPBAR_NOTIF_MODE_BASE,
            BTN_TOPBAR_NOTIF_MODE_BASE + 1,
            BTN_TOPBAR_NOTIF_MODE_BASE + 2,
            CHK_TOPBAR_DOWNLOADS,
            CHK_TOPBAR_LIVE_CALLS,
            BTN_TOPBAR_MOVEPOS_BASE,
            BTN_TOPBAR_MOVEPOS_BASE + 1,
            BTN_TOPBAR_MOVEPOS_BASE + 2,
            BTN_TOPBAR_MOVEPOS_BASE + 3,
            BTN_TOPBAR_MOVEPOS_BASE + 4,
            BTN_TOPBAR_MOVEPOS_BASE + 5,
            BTN_TOPBAR_MOVEPOS_BASE + 6,
            BTN_TOPBAR_MOVEPOS_BASE + 7,
            CHK_HUD_ENABLED,
            BTN_HUD_RESET,
            CHK_HUD_CPU,
            CHK_HUD_RAM,
            CHK_HUD_GPU,
            CHK_HUD_NET,
            CHK_HUD_SSD,
            BTN_HUD_STYLE_BASE,
            BTN_HUD_STYLE_BASE + 1,
            BTN_HUD_STYLE_BASE + 2,
            BTN_HUD_THEME_BASE,
            BTN_HUD_THEME_BASE + 1,
            BTN_HUD_THEME_BASE + 2,
            CHK_HUD_CLOCK,
            CHK_HUD_BATTERY,
            BTN_HUD_RATE_BASE,
            BTN_HUD_RATE_BASE + 1,
            BTN_HUD_RATE_BASE + 2,
            CHK_HUD_COMPACT,
            CHK_HUD_AVOID_WIDGETS,
            CHK_SM_ENABLED,
            BTN_SM_RESTORE,
            BTN_SM_STYLE_BASE,
            BTN_SM_STYLE_BASE + 1,
            BTN_SM_STYLE_BASE + 2,
            BTN_SM_STYLE_FLOATING,
            BTN_SM_STYLE_FRAME,
            BTN_SM_STYLE_OBSIDIAN,
            BTN_SM_SIZE_BASE,
            BTN_SM_SIZE_BASE + 1,
            BTN_SM_SIZE_BASE + 2,
            BTN_SM_MINIMAL_PRESET,
            CHK_SM_HIDE_REC,
            CHK_SM_HIDE_ALL,
            CHK_SM_HIDE_SEARCH,
            CHK_SM_HIDE_FOOTER,
            CHK_SM_POWER_BUTTONS,
            CHK_PNL_ENABLED,
            BTN_PNL_RESTORE,
            BTN_PNL_TILE_BASE,
            BTN_PNL_TILE_BASE + 1,
            BTN_PNL_TILE_BASE + 2,
            CHK_PNL_NOTIFS,
            CHK_PNL_CC,
            CHK_PNL_TOASTS,
            CHK_PNL_HIDE_FOCUS,
            CHK_PNL_HIDE_SCROLL,
            CHK_PNL_HIDE_PIPS,
            CHK_EXP_ENABLED,
            BTN_EXP_RESTORE,
            BTN_EXP_DRIVE_BASE,
            BTN_EXP_DRIVE_BASE + 1,
            BTN_EXP_DRIVE_BASE + 2,
            BTN_EXP_DRIVE_BASE + 3,
            BTN_EXP_DRIVE_BASE + 4,
            BTN_EXP_ICON_BASE,
            BTN_EXP_ICON_BASE + 1,
            CHK_EXP_SCROLL,
            CHK_EXP_DIVIDERS,
            CHK_EXP_COMPACT_TABS,
            BTN_EXP_GLASS_ADD,
            BTN_EXP_GLASS_DEL,
            BTN_EXP_GLASS_BACKDROP_BASE,
            BTN_EXP_GLASS_BACKDROP_BASE + 1,
            BTN_EXP_GLASS_BACKDROP_BASE + 2,
            CHK_RADIAL_ENABLED,
            BTN_RADIAL_OPEN,
            BTN_RADIAL_MODE_BASE,
            BTN_RADIAL_MODE_BASE + 1,
            BTN_RADIAL_MODE_BASE + 2,
            CHK_RADIAL_FLICK,
            CHK_RADIAL_FLOATING_BTN,
            CHK_RADIAL_HIDE_OVERLAP,
            CHK_RADIAL_HIDE_FULLSCREEN,
            BTN_RADIAL_TRIGGER,
            BTN_RADIAL_ADD_APP,
            BTN_RADIAL_ADD_FOLDER,
            BTN_RADIAL_ADD_PRESET,
            BTN_RADIAL_ITEM_UP,
            BTN_RADIAL_ITEM_REMOVE,
            BTN_RADIAL_RESET,
            TAB_WIDGETS,
            CHK_WGT_ENABLED,
            BTN_WGT_LOCK_ALL,
            BTN_WGT_CAT_ALL,
            BTN_WGT_CAT_BASE,
            BTN_WGT_CAT_BASE + 1,
            BTN_WGT_CAT_BASE + 2,
            BTN_WGT_CAT_BASE + 3,
            BTN_WGT_CAT_BASE + 4,
            BTN_WGT_CAT_FOCUS,
            BTN_WGT_ADD,
            BTN_WGT_ADD_HTML,
            BTN_WGT_STARTER,
            BTN_WGT_TOGGLE_VIS,
            BTN_WGT_REMOVE,
            BTN_WGT_CLEAR_ALL,
            BTN_WGT_SAVE_PRESET,
            BTN_WGT_LINK_PRESET,
            BTN_PL_QUICK_MANUAL,
            BTN_PL_QUICK_30M,
            BTN_PL_QUICK_1H,
            BTN_PL_QUICK_6H,
            BTN_PL_QUICK_12H,
            CHK_WGT_LOCK_ONE,
            CHK_WGT_AUTO_SNAP,
            BTN_WGT_SNAP_CENTER,
            BTN_WGT_SURF_BASE,
            BTN_WGT_SURF_BASE + 1,
            BTN_WGT_SURF_BASE + 2,
            BTN_WGT_SURF_BASE + 3,
            BTN_WGT_ACCENT_BASE,
            BTN_WGT_ACCENT_BASE + 1,
            BTN_WGT_ACCENT_BASE + 2,
            BTN_WGT_ACCENT_BASE + 3,
            BTN_WGT_ACCENT_BASE + 4,
            BTN_WGT_ACCENT_BASE + 5,
            BTN_WGT_PARAM_SAVE,
            BTN_WGT_PARAM_BROWSE,
            BTN_WGT_PARAM_RESET,
            YT_HELP_BUTTON,
        ]
        .into_iter()
        .chain((0..SocialLinks::all.len() as i32).map(|i| SOCIAL_BUTTON_BASE + i))
        .chain((0..WallpaperSources::all.len() as i32).map(|i| WALLPAPER_SOURCE_BASE + i))
        .collect();

        let handled_combos: HashSet<i32> = [
            OUTPUT_COMBO,
            MONITOR_MODE_COMBO,
            SORT_COMBO,
            PLAYLIST_COMBO,
            PRESET_COMBO,
            FULLSCREEN_COMBO,
            FOCUS_COMBO,
            COVERED_COMBO,
            POWER_COMBO,
            OPTIMIZER_PRESET,
            HOTKEY_SCHEME_COMBO,
            AUTO_SWITCH_MODE,
            AUTO_SWITCH_HOURS,
            AUTO_SWITCH_NIGHT_HOUR,
            CMB_RADIAL_ANIM,
            CMB_HUD_CPU_UNIT,
            CMB_HUD_RAM_UNIT,
            CMB_HUD_GPU_UNIT,
            CMB_HUD_NET_UNIT,
            CMB_HUD_SSD_UNIT,
            CMB_HUD_SSD_DRIVE,
            CMB_WGT_TEXT_MODE,
            CMB_WGT_SNAP,
            CMB_WGT_VISIBILITY,
            CMB_PLAYLIST_MODE,
            CMB_LS_IDLE,
            CMB_LS_CLOCK_STYLE,
            CMB_LS_SURFACE,
        ]
        .into_iter()
        .collect();

        let handled_edits: HashSet<i32> = [
            SEARCH_BOX,
            SPEED_VALUE,
            PLAYLIST_NAME,
            PLAYLIST_INTERVAL,
            PAUSE_APPS_EDIT,
            EDT_TOPBAR_HIDE_APPS,
            EDT_TOPBAR_MOVE_APPS,
            EDT_EXP_GLASS_EXE,
            EDT_WGT_PARAM,
        ]
        .into_iter()
        .collect();

        let handled_sliders: HashSet<i32> = [
            SPEED_SLIDER,
            AUDIO_VOLUME,
            VISUAL_BRIGHTNESS,
            VISUAL_CONTRAST,
            VISUAL_SATURATION,
            VISUAL_HUE,
            VISUAL_SHARPNESS,
            SLD_TB_OPACITY,
            SLD_TB_RIM,
            SLD_TB_RADIUS,
            SLD_TB_DOCK_SCALE,
            SLD_TB_HEIGHT,
            SLD_TB_ICON_SCALE,
            SLD_TB_TRAY_SPACE,
            SLD_TB_OVERFLOW_COLS,
            SLD_TOPBAR_OPACITY,
            SLD_TOPBAR_HEIGHT,
            SLD_TOPBAR_DELAY,
            SLD_CURSOR_SIZE,
            SLD_CURSOR_TEXT_SIZE,
            SLD_SM_OPACITY,
            SLD_SM_RADIUS,
            SLD_SM_FLOAT_GAP,
            SLD_PNL_OPACITY,
            SLD_PNL_BLUR,
            SLD_PNL_RADIUS,
            SLD_EXP_BLUR,
            SLD_EXP_OPACITY,
            SLD_EXP_RADIUS,
            SLD_EXP_GLASS_OPACITY,
            SLD_RADIAL_RADIUS,
            SLD_RADIAL_DWELL,
            SLD_WGT_SCALE,
            SLD_WGT_OPACITY,
        ]
        .into_iter()
        .collect();

        let handled_lists: HashSet<i32> = [
            LIBRARY_LIST,
            PLAYLIST_ITEMS,
            RADIAL_ITEMS_LIST,
            LST_WGT_CATALOG,
            LST_WGT_ACTIVE,
            LST_EXP_GLASS_APPS,
        ]
        .into_iter()
        .collect();

        for page in 0..=4 {
            let tabs = if page == layout::PAGE_WALLPAPER {
                &[layout::INSPECTOR_TAB_PLAYBACK, layout::INSPECTOR_TAB_ADJUST][..]
            } else if page == layout::PAGE_DESKTOP {
                &[
                    layout::DESKTOP_TAB_TASKBAR,
                    layout::DESKTOP_TAB_TASKBAR_TWEAKS,
                    layout::DESKTOP_TAB_TOP_BAR,
                    layout::DESKTOP_TAB_TOP_BAR_BEHAVIOR,
                    layout::DESKTOP_TAB_CURSORS,
                    layout::DESKTOP_TAB_LOCK_SCREEN,
                    layout::DESKTOP_TAB_STATS,
                    layout::DESKTOP_TAB_START_MENU,
                    layout::DESKTOP_TAB_SHELL_PANELS,
                    layout::DESKTOP_TAB_EXPLORER,
                    layout::DESKTOP_TAB_WHEEL,
                ][..]
            } else if page == layout::PAGE_PREFERENCES {
                &[
                    layout::PREFS_TAB_GENERAL,
                    layout::PREFS_TAB_AUTOMATION,
                    layout::PREFS_TAB_ABOUT,
                ][..]
            } else {
                &[0][..]
            };
            for &tab in tabs {
                let scene = layout::layout(1580.0, 900.0, page, tab);
                for placement in scene.controls {
                    let kind = by_id.get(&placement.id).copied().unwrap_or_else(|| {
                        panic!("Placed control {} is not registered in control_specs()", placement.id)
                    });
                    match kind {
                        Kind::Label => {}
                        Kind::Button => assert!(
                            handled_buttons.contains(&placement.id),
                            "Placed button {} has no click handler",
                            placement.id
                        ),
                        Kind::Combo => assert!(
                            handled_combos.contains(&placement.id),
                            "Placed combo {} has no selection handler",
                            placement.id
                        ),
                        Kind::Edit => assert!(
                            handled_edits.contains(&placement.id),
                            "Placed edit {} has no input/commit handler",
                            placement.id
                        ),
                        Kind::Slider => assert!(
                            handled_sliders.contains(&placement.id),
                            "Placed slider {} has no slide handler",
                            placement.id
                        ),
                        Kind::List => assert!(
                            handled_lists.contains(&placement.id),
                            "Placed list {} has no list handler",
                            placement.id
                        ),
                    }
                }
            }
        }
    }

    #[test]
    fn clamp_list_scroll_restores_upper_wallpapers_after_minimize() {
        // Simulates minimize shrinking viewport to 1 visible row with item 3 selected
        // (`top = 3`), then restoring the window to 5 visible rows with 4 items.
        let top_while_minimized = clamp_list_scroll(0, 3, 4, 1);
        assert_eq!(top_while_minimized, 3);
        let top_after_restore = clamp_list_scroll(top_while_minimized, 3, 4, 5);
        assert_eq!(top_after_restore, 0);
    }

    #[test]
    fn original_source_candidate_resolves_prepared_copy() {
        let mut orig = Json::object();
        orig.set("path", r"C:\Walls\4k.mp4");
        orig.set("kind", "video");

        let mut prepared = Json::object();
        prepared.set("path", r"C:\App\Prepared\4k-lite-123.mp4");
        prepared.set("original_path", r"C:\Walls\4k.mp4");

        let entries = vec![orig.clone(), prepared.clone()];
        assert_eq!(
            super::original_source_candidate(&entries, r"C:\App\Prepared\4k-lite-123.mp4", &prepared),
            Some((Some(0), r"C:\Walls\4k.mp4".to_string()))
        );

        // Even if the user previously forced a manual copy (keep_original = false on original),
        // explicitly turning Auto-Optimize OFF must still resolve back to original_path.
        let mut orig_manual = orig;
        orig_manual.set(litewall_core::optimizer::KEEP_ORIGINAL, false);
        let entries_manual = vec![orig_manual, prepared.clone()];
        assert_eq!(
            super::original_source_candidate(
                &entries_manual,
                r"C:\App\Prepared\4k-lite-123.mp4",
                &prepared
            ),
            Some((Some(0), r"C:\Walls\4k.mp4".to_string()))
        );

        assert_eq!(
            super::original_source_candidate(&entries, r"C:\Walls\4k.mp4", &entries[0]),
            None
        );
    }

    #[test]
    fn clamp_list_scroll_tracks_selection_and_bounds() {
        // Clamps above max_top when list shrinks, and scrolls selection into view.
        assert_eq!(clamp_list_scroll(10, 1, 10, 4), 1);
        assert_eq!(clamp_list_scroll(0, 7, 10, 4), 4);
        assert_eq!(clamp_list_scroll(4, -1, 0, 5), 0);
        assert_eq!(clamp_list_scroll(5, -1, 6, 4), 2);
    }
}

#[cfg(test)]
mod startup_toggle_tests {
    use super::{apply_startup_toggle, startup_status_after_job};
    use litewall_core::Error;
    use std::path::{Path, PathBuf};

    #[test]
    fn startup_status_updates_after_toggle_and_query_without_map() {
        assert_eq!(
            startup_status_after_job("startup-toggle", false, || true),
            Some(true)
        );
        assert_eq!(
            startup_status_after_job("startup-toggle", false, || false),
            Some(false)
        );
        assert_eq!(
            startup_status_after_job("startup-query", false, || true),
            Some(true)
        );
        assert_eq!(
            startup_status_after_job("status", true, || false),
            Some(false)
        );
        assert_eq!(startup_status_after_job("status", false, || true), None);
        assert_eq!(startup_status_after_job("settings", false, || true), None);
    }

    #[test]
    fn apply_startup_toggle_disables_without_requiring_runtime_exe() {
        let mut called = None;
        let res = apply_startup_toggle(
            false,
            || Err(Error::new("runtime missing")),
            |enable, path| {
                called = Some((enable, path.to_path_buf()));
                Ok(())
            },
        );
        assert!(res.is_ok());
        assert_eq!(called, Some((false, PathBuf::new())));
    }

    #[test]
    fn apply_startup_toggle_enables_with_resolved_runtime_and_propagates_errors() {
        let expected = PathBuf::from(r"C:\Program Files\LiteWallpaper\LiteWallpaper.Runtime.exe");
        let mut seen = None;
        let ok_res = apply_startup_toggle(
            true,
            || Ok(expected.clone()),
            |enable, path| {
                seen = Some((enable, path.to_path_buf()));
                Ok(())
            },
        );
        assert!(ok_res.is_ok());
        assert_eq!(seen, Some((true, expected)));

        let err_res = apply_startup_toggle(
            true,
            || Err(Error::new("missing runtime")),
            |_, _: &Path| Ok(()),
        );
        assert!(err_res.is_err());
    }

    #[test]
    fn stage_buttons_stay_enabled_during_wallpaper_apply_and_preview() {
        assert!(super::App::is_ui_available_for_job(true, "apply"));
        assert!(super::App::is_ui_available_for_job(true, "apply-playlist"));
        assert!(super::App::is_ui_available_for_job(true, "preview"));
        assert!(super::App::is_ui_available_for_job(true, "preview-still"));
        assert!(super::App::is_ui_available_for_job(false, "convert"));
        assert!(!super::App::is_ui_available_for_job(true, "convert"));
    }

    #[test]
    fn snow_defaults_to_off_even_outside_capture_mode() {
        assert!(!super::default_snow_enabled_for_capture(false));
        assert!(!super::default_snow_enabled_for_capture(true));
    }

    #[test]
    fn bulk_folder_scan_collects_supported_media_recursively_and_caps() {
        let root = std::env::temp_dir().join(format!(
            "lw-bulk-scan-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let sub = root.join("nested");
        let _ = std::fs::create_dir_all(&sub);
        let _ = std::fs::write(root.join("a.mp4"), b"x");
        let _ = std::fs::write(root.join("b.txt"), b"x");
        let _ = std::fs::write(sub.join("c.PNG"), b"x");
        let _ = std::fs::write(sub.join("d.webm"), b"x");
        let all = super::scan_supported_media_in_folder(&root, 10);
        assert_eq!(all.len(), 3);
        let capped = super::scan_supported_media_in_folder(&root, 2);
        assert_eq!(capped.len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn import_queue_skips_cached_items_without_dropping_remaining() {
        let mut queue = vec!["a.mp4".into(), "b.mp4".into(), "c.mp4".into()];
        let (last_cached, first_needed) =
            super::next_uncached_import_path(&mut queue, |p| p == "a.mp4");
        assert_eq!(last_cached.as_deref(), Some("a.mp4"));
        assert_eq!(first_needed.as_deref(), Some("b.mp4"));
        assert_eq!(queue, vec!["c.mp4"]);

        let mut all_cached = vec!["x.png".into(), "y.png".into()];
        let (last_cached2, first_needed2) =
            super::next_uncached_import_path(&mut all_cached, |_| true);
        assert_eq!(last_cached2.as_deref(), Some("y.png"));
        assert_eq!(first_needed2, None);
        assert!(all_cached.is_empty());
    }

    #[test]
    fn wait_for_runtime_ready_respects_wall_clock_deadline() {
        let mut calls = 0u32;
        let started = std::time::Instant::now();
        let value = super::wait_for_runtime_ready_with(
            std::time::Duration::from_millis(150),
            std::time::Duration::from_millis(25),
            || {
                calls += 1;
                let mut v = litewall_core::Json::object();
                v.set("state", "not-running");
                v
            },
        );
        let elapsed = started.elapsed();
        assert_eq!(super::text(&value, "state", ""), "not-running");
        assert!(calls >= 2);
        assert!(
            elapsed >= std::time::Duration::from_millis(130)
                && elapsed < std::time::Duration::from_millis(500),
            "unexpected wait duration: {elapsed:?}"
        );
    }

    #[test]
    fn sanitize_desktop_tab_preserves_subtab_ids_30_and_31() {
        for tab in 0..=8 {
            assert_eq!(super::sanitize_desktop_tab(tab), tab);
        }
        assert_eq!(super::sanitize_desktop_tab(30), 30);
        assert_eq!(super::sanitize_desktop_tab(31), 31);
        assert_eq!(super::sanitize_desktop_tab(-1), 0);
        assert_eq!(super::sanitize_desktop_tab(12), 0);
        assert_eq!(super::sanitize_desktop_tab(99), 0);
    }
}
