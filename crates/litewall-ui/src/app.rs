use crate::canvas::Canvas;
use crate::layout::{
    self, Pane, Rect, Scene, DESKTOP_TAB_START_MENU, DESKTOP_TAB_STATS, DESKTOP_TAB_TASKBAR,
    INSPECTOR_TAB_PLAYBACK, LIBRARY_ROW_HEIGHT, PAGE_DESKTOP, PLAYLIST_ROW_HEIGHT,
    SOCIAL_BUTTON_BASE, SUPPORT_BUTTON, UPDATE_BUTTON, WALLPAPER_SOURCE_BASE, WHEEL_BUTTON,
    WGT_ACTIVE_ROW_HEIGHT, WGT_CATALOG_ROW_HEIGHT,
};
use crate::library::{Library, LIMIT};
use crate::media_jobs;
use crate::render::{self, Component, View};
use crate::social_links::{SocialLinks, WallpaperSources, SUPPORT_LINK, YOUTUBE_CHANNEL_LINK};
use litewall_core::build;
use litewall_core::config::{Command, Config, OutputAssignment};
use litewall_core::json::Json;
use litewall_core::optimizer::{
    auto_optimizes_on_apply, optimizer_actions as compute_optimizer_actions,
    original_of_automatic_copy, unlink_prepared_copy, OptimizerActions, KEEP_ORIGINAL,
};
use litewall_core::output_selection::{resolve_target, PRIMARY_TARGET};
use litewall_core::output_topology::OutputMapping;
use litewall_core::playlist::Playlist;
use litewall_core::radial::{
    self, parse_trigger_binding, MouseTriggerButton, RadialItem, RadialSettings, TriggerBinding,
    MAX_RADIAL_ITEMS,
};
use litewall_core::settings::{
    format_pause_apps_csv, parse_hotkey_binding, parse_pause_apps_csv, performance_preset,
    sync_global_behavior, PlaybackSettings,
};
use litewall_core::start_menu::{StartMenuSettings, START_MENU_SIZES, START_MENU_THEMES};
use litewall_core::status::{format_control_error, output_status};
use litewall_core::taskbar::{TaskbarSettings, UI_TASKBAR_STYLES};
use litewall_core::taskbar_hud::{
    TaskbarHudSettings, CPU_UNITS, GPU_UNITS, NET_UNITS, RAM_UNITS, REFRESH_RATES, SSD_UNITS,
};
use litewall_core::widgets::{
    find_catalog, snap_position, WidgetInstance, WidgetsSettings, MAX_WIDGETS,
    WIDGET_ACCENT_PRESETS, WIDGET_CATALOG, WIDGET_SNAP_PRESETS, WIDGET_TEXT_MODES,
};
use litewall_core::updates::UpdateInfo;
use litewall_core::{Error, Result};
use litewall_win::fileio;
use litewall_win::imaging::Still;
use litewall_win::ipc::{local_identity, send_command, status};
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
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, FileOpenDialog, IFileOpenDialog, ShellExecuteW,
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, HDROP, SIGDN_FILESYSPATH,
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
const TIMER_UPDATE_GLOW: usize = 4;
const TIMER_DESKTOP_DEBOUNCE: usize = 5;
const TIMER_WELCOME_COUNTDOWN: usize = 6;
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
const FILTER_ALL: i32 = 196;
const FILTER_FAVORITES: i32 = 197;
const FILTER_PINNED: i32 = 198;
const FIT_FILL: i32 = 245;
const FIT_FIT: i32 = 246;
const FIT_STRETCH: i32 = 247;
const SPEED_SLIDER: i32 = 248;
const SPEED_VALUE: i32 = 249;
const FIT_CENTER: i32 = 254;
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
const BTN_HUD_RATE_BASE: i32 = 494;
const CHK_HUD_COMPACT: i32 = 497;
const CHK_HUD_AVOID_WIDGETS: i32 = 498;
const CHK_WGT_ENABLED: i32 = 500;
const BTN_WGT_LOCK_ALL: i32 = 501;
const LBL_WGT_STATUS: i32 = 502;
const BTN_WGT_CAT_BASE: i32 = 503; // 503..=507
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
    start_menu: StartMenuSettings,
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
    sm_pending: bool,
    radial_pending: bool,
    widgets_pending: bool,
    queued_taskbar_action: Option<&'static str>,
    queued_hud_action: Option<&'static str>,
    queued_start_menu_action: Option<&'static str>,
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
    start_menu: StartMenuSettings,
    radial: RadialSettings,
    widgets: WidgetsSettings,
    taskbar_status_text: String,
    taskbar_hud_status_text: String,
    start_menu_status_text: String,
    radial_status_text: String,
    widgets_status_text: String,
    recording_radial_trigger: bool,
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
    welcome_modal_open: bool,
    welcome_is_update: bool,
    welcome_subscribed_at: Option<Instant>,
    welcome_modal_hover: i32,
    welcome_modal_pressed: i32,
    capture_mode: bool,
    static_capture_glow: bool,
    minimized: bool,
    paint_retries: u8,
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
            sm_pending: false,
            radial_pending: false,
            widgets_pending: false,
            queued_taskbar_action: None,
            queued_hud_action: None,
            queued_start_menu_action: None,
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
            start_menu: StartMenuSettings::default(),
            radial: RadialSettings::default(),
            widgets: WidgetsSettings::default(),
            taskbar_status_text: "Default Windows taskbar".into(),
            taskbar_hud_status_text: "Taskbar Live Stats active".into(),
            start_menu_status_text: default_start_menu_status(),
            radial_status_text: "8 shortcuts · Ctrl+Alt+Space".into(),
            widgets_status_text: "Desktop Widgets off · Pick a widget below".into(),
            recording_radial_trigger: false,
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
            welcome_modal_open: false,
            welcome_is_update: false,
            welcome_subscribed_at: None,
            welcome_modal_hover: 0,
            welcome_modal_pressed: 0,
            capture_mode,
            static_capture_glow: false,
            minimized: false,
            paint_retries: 0,
            _com: com,
        });
        app.read_selection()?;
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
        unsafe {
            let _ = ShowWindow(self.window, SW_SHOW);
        }
        self.repaint();
        LAYOUT_PENDING.store(false, Ordering::Release);
        self.job("status", true);
        Ok(())
    }

    fn apply_dark_chrome(&self) {
        let dark: BOOL = BOOL(1);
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
        let caption = COLORREF(0x00050505);
        let caption_text = COLORREF(0x00F5F5F5);
        let border = COLORREF(0x00262626);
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
        (Kind::Button, "Add wallpaper", BROWSE),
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
        (Kind::Button, "Shuffle", PLAYLIST_SHUFFLE),
        (Kind::Button, "Loop", PLAYLIST_LOOP),
        (Kind::Button, "Play playlist", PLAYLIST_START),
        (Kind::Button, "Previous", PLAYLIST_PREVIOUS),
        (Kind::Button, "Next", PLAYLIST_NEXT),
        (Kind::Combo, "", OPTIMIZER_PRESET),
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
        (Kind::Button, "Wallpaper", TAB_WALLPAPER),
        (Kind::Button, "Playlists", TAB_PLAYLISTS),
        (Kind::Button, "Preferences", TAB_TOOLS),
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
        (Kind::Button, "[x] Enable taskbar", CHK_TB_ENABLED),
        (Kind::Button, "Reset", BTN_TB_RESTORE),
        (Kind::Button, "Clear", BTN_TB_STYLE_BASE),
        (Kind::Button, "Pill", BTN_TB_STYLE_BASE + 1),
        (Kind::Button, "Islands", BTN_TB_STYLE_BASE + 2),
        (Kind::Button, "Shelf", BTN_TB_STYLE_BASE + 3),
        (Kind::Button, "Prism", BTN_TB_STYLE_BASE + 4),
        (Kind::Label, "Tint / Opacity · 0% (Crystal)", LBL_TB_OPACITY),
        (Kind::Slider, "", SLD_TB_OPACITY),
        (Kind::Button, "[ ] Floating bar", CHK_TB_FLOATING),
        (Kind::Button, "[x] Hide top line", CHK_TB_HIDE_BORDER),
        (Kind::Label, "Default Windows taskbar", LBL_TB_STATUS),
        (Kind::Button, "[ ] Solid when maximized", CHK_TB_MAXIMIZED),
        (Kind::Label, "Corner roundness · Auto", LBL_TB_RADIUS),
        (Kind::Slider, "", SLD_TB_RADIUS),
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
        (Kind::Button, "Live Stats", BTN_DESKTOP_TAB_STATS),
        (Kind::Button, "Start Menu", BTN_DESKTOP_TAB_SM),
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
        (Kind::Button, "0.5s Fast", BTN_HUD_RATE_BASE),
        (Kind::Button, "1s Normal", BTN_HUD_RATE_BASE + 1),
        (Kind::Button, "2s Eco", BTN_HUD_RATE_BASE + 2),
        (Kind::Button, "[ ] Compact layout", CHK_HUD_COMPACT),
        (Kind::Button, "[ ] Offset for Widgets", CHK_HUD_AVOID_WIDGETS),
        (Kind::Button, "[x] Enable Start Menu", CHK_SM_ENABLED),
        (Kind::Button, "Reset", BTN_SM_RESTORE),
        (Kind::Label, "Default Windows Start Menu", LBL_SM_STATUS),
        (Kind::Button, "Clear", BTN_SM_STYLE_BASE),
        (Kind::Button, "Glass", BTN_SM_STYLE_BASE + 1),
        (Kind::Button, "Prism", BTN_SM_STYLE_BASE + 2),
        (Kind::Label, "Surface tint · 0% (Crystal)", LBL_SM_OPACITY),
        (Kind::Slider, "", SLD_SM_OPACITY),
        (Kind::Button, "Compact", BTN_SM_SIZE_BASE),
        (Kind::Button, "Standard", BTN_SM_SIZE_BASE + 1),
        (Kind::Button, "Wide", BTN_SM_SIZE_BASE + 2),
        (Kind::Button, "[x] Pinned only", CHK_SM_HIDE_REC),
        (Kind::Button, "[x] Hide All Apps", CHK_SM_HIDE_ALL),
        (Kind::Button, "[ ] Hide search bar", CHK_SM_HIDE_SEARCH),
        (Kind::Button, "[ ] Hide footer", CHK_SM_HIDE_FOOTER),
        (Kind::Label, "Corner roundness · 28 px", LBL_SM_RADIUS),
        (Kind::Slider, "", SLD_SM_RADIUS),
        (Kind::Button, "[ ] Enable Desktop Widgets", CHK_WGT_ENABLED),
        (Kind::Button, "Lock All", BTN_WGT_LOCK_ALL),
        (Kind::Label, "Desktop Widgets off · Pick a widget below", LBL_WGT_STATUS),
        (Kind::Button, "All", BTN_WGT_CAT_ALL),
        (Kind::Button, WGT_CATEGORIES[0].1, BTN_WGT_CAT_BASE),
        (Kind::Button, WGT_CATEGORIES[1].1, BTN_WGT_CAT_BASE + 1),
        (Kind::Button, WGT_CATEGORIES[2].1, BTN_WGT_CAT_BASE + 2),
        (Kind::Button, WGT_CATEGORIES[3].1, BTN_WGT_CAT_BASE + 3),
        (Kind::Button, WGT_CATEGORIES[4].1, BTN_WGT_CAT_BASE + 4),
        (Kind::List, "", LST_WGT_CATALOG),
        (Kind::Button, "+ Add Widget", BTN_WGT_ADD),
        (Kind::Button, "Starter Pack", BTN_WGT_STARTER),
        (Kind::List, "", LST_WGT_ACTIVE),
        (Kind::Button, "Hide", BTN_WGT_TOGGLE_VIS),
        (Kind::Button, "Remove", BTN_WGT_REMOVE),
        (Kind::Button, "Clear All", BTN_WGT_CLEAR_ALL),
        (Kind::Label, "Select an active widget", LBL_WGT_SELECTED),
        (Kind::Button, "[ ] Lock widget", CHK_WGT_LOCK_ONE),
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
        let tb_radius = i32::from(self.taskbar.corner_radius);
        let sm_opacity = i32::from(self.start_menu.opacity);
        let sm_radius = i32::from(self.start_menu.corner_radius);
        let rw_radius = i32::from(self.radial.radius_dip);
        let rw_dwell = i32::from(self.radial.dwell_ms);
        if let Some(widget) = self.control_mut(SLD_TB_OPACITY) {
            widget.low = 0;
            widget.high = 100;
            widget.value = tb_opacity;
        }
        if let Some(widget) = self.control_mut(SLD_TB_RADIUS) {
            widget.low = 0;
            widget.high = 24;
            widget.value = tb_radius;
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
        if let Some(widget) = self.control_mut(CMB_WGT_TEXT_MODE) {
            widget.items = WIDGET_TEXT_MODES.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
        }
        if let Some(widget) = self.control_mut(CMB_WGT_SNAP) {
            widget.items = WIDGET_SNAP_PRESETS.iter().map(|&(_, l)| l.into()).collect();
            widget.selected = 0;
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
            widget.limit = 260;
            widget.hint = "Widget option…".into();
        }
        for (id, name) in [
            (OUTPUT_COMBO, "Display"),
            (MONITOR_MODE_COMBO, "Multi-monitor mode"),
            (FIT_CENTER, "Center"),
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
            (BTN_TB_STYLE_BASE, "Clear taskbar style"),
            (BTN_TB_STYLE_BASE + 1, "Floating full-width pill taskbar style"),
            (BTN_TB_STYLE_BASE + 2, "Split floating taskbar and system tray islands"),
            (BTN_TB_STYLE_BASE + 3, "Bottom-anchored curved glass shelf taskbar style"),
            (BTN_TB_STYLE_BASE + 4, "Futuristic edge-to-edge prismatic crystal HUD taskbar style"),
            (SLD_TB_OPACITY, "Taskbar tint strength"),
            (CHK_TB_FLOATING, "Floating rounded taskbar shape"),
            (CHK_TB_HIDE_BORDER, "Hide top taskbar hairline"),
            (CHK_TB_MAXIMIZED, "Make taskbar solid when a window is maximized"),
            (SLD_TB_RADIUS, "Floating taskbar corner roundness"),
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
            (BTN_DESKTOP_TAB_STATS, "Left-side taskbar live hardware telemetry settings"),
            (BTN_DESKTOP_TAB_SM, "Start Menu transparency and layout settings"),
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
            (BTN_HUD_RATE_BASE, "Fast 0.5 second refresh interval"),
            (BTN_HUD_RATE_BASE + 1, "Balanced 1 second refresh interval"),
            (BTN_HUD_RATE_BASE + 2, "Eco 2 second refresh interval"),
            (CHK_HUD_COMPACT, "Use compact single-line metric layout"),
            (CHK_HUD_AVOID_WIDGETS, "Shift HUD right to leave space for Windows Widgets"),
            (CHK_SM_ENABLED, "Enable custom Windows 11 Start Menu"),
            (BTN_SM_RESTORE, "Reset Start Menu to default"),
            (BTN_SM_STYLE_BASE, "Clear Start Menu surface"),
            (BTN_SM_STYLE_BASE + 1, "Liquid glass Start Menu surface"),
            (BTN_SM_STYLE_BASE + 2, "Futuristic panoramic Prism HUD Start Menu style"),
            (SLD_SM_OPACITY, "Start Menu surface tint or opacity strength"),
            (BTN_SM_SIZE_BASE, "Compact Start Menu panel width"),
            (BTN_SM_SIZE_BASE + 1, "Standard Start Menu panel width"),
            (BTN_SM_SIZE_BASE + 2, "Wide Start Menu panel width"),
            (CHK_SM_HIDE_REC, "Hide Recommended / Recent files section in Start Menu"),
            (CHK_SM_HIDE_ALL, "Hide All Apps navigation button"),
            (CHK_SM_HIDE_SEARCH, "Hide Start Menu top search box"),
            (CHK_SM_HIDE_FOOTER, "Hide Start Menu bottom account and power footer"),
            (SLD_SM_RADIUS, "Start Menu frame corner roundness in pixels"),
            (TAB_WIDGETS, "Desktop Widgets catalog and live widget customization"),
            (CHK_WGT_ENABLED, "Enable native interactive Desktop Widgets"),
            (BTN_WGT_LOCK_ALL, "Toggle global lock across all widgets"),
            (BTN_WGT_CAT_ALL, "Show all 31 Desktop Widgets"),
            (BTN_WGT_CAT_BASE, "Filter catalog to Clocks widgets"),
            (BTN_WGT_CAT_BASE + 1, "Filter catalog to Nothing OS widgets"),
            (BTN_WGT_CAT_BASE + 2, "Filter catalog to Liquid Glass widgets"),
            (BTN_WGT_CAT_BASE + 3, "Filter catalog to Audio widgets"),
            (BTN_WGT_CAT_BASE + 4, "Filter catalog to System widgets"),
            (LST_WGT_CATALOG, "31 available Desktop Widgets"),
            (BTN_WGT_ADD, "Add selected widget to desktop"),
            (BTN_WGT_STARTER, "Load curated 5-widget Starter Pack"),
            (LST_WGT_ACTIVE, "Active desktop widgets"),
            (BTN_WGT_TOGGLE_VIS, "Show or hide selected active widget"),
            (BTN_WGT_REMOVE, "Remove selected active widget"),
            (BTN_WGT_CLEAR_ALL, "Remove all active widgets"),
            (CHK_WGT_LOCK_ONE, "Lock selected widget position on desktop"),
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
            (EDT_WGT_PARAM, "Widget-specific option (cities, ticker, image path, or apps)"),
            (BTN_WGT_PARAM_SAVE, "Save widget option"),
            (BTN_WGT_PARAM_BROWSE, "Browse image file or application for selected widget"),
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
            let _ = InvalidateRect(Some(self.window), None, true);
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
        let pill_w = render::telemetry_pill_w(&telemetry, &self.scene, header_right);
        let update_opt = self.available_update.clone();

        let (visible, rect, short, name) = if let Some(info) = update_opt {
            let short = litewall_core::updates::short_version(&info.version);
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
        let support_rect = Rect::new(sx, 17.0, sw, 26.0);
        let ww = render::WHEEL_PILL_W;
        let wheel_rect = Rect::new(support_rect.x - 8.0 - ww, 17.0, ww, 26.0);

        for placement in &mut self.scene.controls {
            if placement.id == UPDATE_BUTTON {
                placement.visible = visible;
                if visible {
                    placement.rect = rect;
                }
            } else if placement.id == SUPPORT_BUTTON {
                placement.visible = true;
                placement.rect = support_rect;
            } else if placement.id == WHEEL_BUTTON {
                placement.visible = true;
                placement.rect = wheel_rect;
            }
        }
        if let Some(widget) = self.controls.get_mut(&UPDATE_BUTTON) {
            widget.visible = visible;
            if visible {
                widget.rect = rect;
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
        if !self.window.0.is_null() {
            unsafe {
                if visible && !self.static_capture_glow {
                    let _ = SetTimer(Some(self.window), TIMER_UPDATE_GLOW, 180, None);
                } else {
                    let _ = KillTimer(Some(self.window), TIMER_UPDATE_GLOW);
                }
            }
        }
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

    fn on_minimized(&mut self) {
        self.minimized = true;
        self.library_bitmaps.clear();
        self.preview_bitmap = None;
        self.thumbnail = None;
        self.preview_path.clear();
        self.clear_widget_previews();
        self.still_dirty = true;
        self.canvas.release_render_target();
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
            .set("path", self.path.clone())
            .set("output", self.selected_output.clone())
            .set("fit", self.fit.clone())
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
            self.path = text(selection, "path", "");
            self.selected_output = text(selection, "output", "");
            self.fit = text(selection, "fit", "fill");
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
            if !self.directory.join("taskbar.json").is_file() {
                self.save_taskbar();
            }
            if !self.directory.join("taskbar-hud.json").is_file() {
                self.save_taskbar_hud();
            }
            if !self.directory.join("start-menu.json").is_file() {
                self.save_start_menu();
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
            if let Ok(parsed) = fileio::read_json(&w_path, fileio::MESSAGE_LIMIT)
                .and_then(|v| WidgetsSettings::parse(&v))
            {
                self.widgets = parsed;
            }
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
                    | "settings"
                    | "live"
                    | "taskbar-config"
                    | "taskbar-restore"
                    | "taskbar-hud-config"
                    | "taskbar-hud-restore"
                    | "start-menu-config"
                    | "start-menu-restore"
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

    fn enabled(&mut self) {
        let optimizer = self.optimizer_state();
        let available = !self.busy
            || matches!(
                self.active_job.as_str(),
                "status"
                    | "startup-query"
                    | "repair-preview"
                    | "settings"
                    | "live"
                    | "taskbar-config"
                    | "taskbar-restore"
                    | "taskbar-hud-config"
                    | "taskbar-hud-restore"
                    | "start-menu-config"
                    | "start-menu-restore"
                    | "radial-config"
                    | "radial-config-commit"
                    | "radial-capture-on"
                    | "radial-capture-off"
                    | "radial-toggle"
                    | "widgets-config"
                    | "widgets-restore"
            );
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
        let has_preview = self.preview.is_object();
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
        for i in 0..UI_TASKBAR_STYLES.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_TB_STYLE_BASE + i) {
                widget.enabled = available && tb_on;
            }
        }
        if let Some(widget) = self.control_mut(CHK_TB_FLOATING) {
            widget.enabled = available && tb_on && tb_clear;
        }
        for id in [CHK_TB_HIDE_BORDER, CHK_TB_MAXIMIZED] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && tb_on;
            }
        }
        if let Some(widget) = self.control_mut(SLD_TB_OPACITY) {
            widget.enabled = available && tb_on;
        }
        if let Some(widget) = self.control_mut(SLD_TB_RADIUS) {
            widget.enabled = available && tb_on && (tb_float || !tb_clear);
        }
        let sm_supported = start_menu_supported();
        let sm_on = sm_supported && self.start_menu.enabled;
        let hud_on = self.taskbar_hud.enabled;
        for id in [
            BTN_DESKTOP_TAB_TB,
            BTN_DESKTOP_TAB_STATS,
            BTN_DESKTOP_TAB_SM,
            CHK_HUD_ENABLED,
            BTN_HUD_RESET,
        ] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available;
            }
        }
        for id in [CHK_SM_ENABLED, BTN_SM_RESTORE] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && sm_supported;
            }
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
        for i in 0..REFRESH_RATES.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_HUD_RATE_BASE + i) {
                widget.enabled = available && hud_on;
            }
        }
        for id in [CHK_HUD_COMPACT, CHK_HUD_AVOID_WIDGETS] {
            if let Some(widget) = self.control_mut(id) {
                widget.enabled = available && hud_on;
            }
        }
        for i in 0..START_MENU_THEMES.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_SM_STYLE_BASE + i) {
                widget.enabled = available && sm_on;
            }
        }
        for i in 0..START_MENU_SIZES.len() as i32 {
            if let Some(widget) = self.control_mut(BTN_SM_SIZE_BASE + i) {
                widget.enabled = available && sm_on;
            }
        }
        for id in [
            CHK_SM_HIDE_REC,
            CHK_SM_HIDE_ALL,
            CHK_SM_HIDE_SEARCH,
            CHK_SM_HIDE_FOOTER,
            SLD_SM_OPACITY,
            SLD_SM_RADIUS,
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
        let wgt_sel = self.selected_widget_index();
        let has_wgt_sel = wgt_sel.is_some();
        let can_browse = wgt_sel
            .and_then(|i| self.widgets.widgets.get(i))
            .is_some_and(|w| w.kind == "photo_frame" || w.kind == "app_dock");
        for id in [
            BTN_WGT_TOGGLE_VIS,
            BTN_WGT_REMOVE,
            CHK_WGT_LOCK_ONE,
            BTN_WGT_SNAP_CENTER,
            CMB_WGT_TEXT_MODE,
            CMB_WGT_SNAP,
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
            let name = Path::new(&text(entry, "path", ""))
                .file_name()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_default();
            let prefix = if flag(entry, "pinned") { "↑ " } else { "" };
            let star = if flag(entry, "favorite") { "★ " } else { "" };
            items.push(format!("{prefix}{star}{name}"));
            if text(entry, "path", "") == self.path {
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
            if !p.is_empty()
                && p != self.path
                && Path::new(&p).is_file()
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
            widget.text = check_text(sm.hide_footer, "Hide footer");
        }
        if let Some(widget) = self.control_mut(SLD_SM_RADIUS) {
            widget.value = i32::from(sm.corner_radius);
        }
        self.set(
            LBL_SM_RADIUS,
            &format!("Corner roundness · {} px", sm.corner_radius),
        );
        let sm_status = self.start_menu_status_text.clone();
        self.set(LBL_SM_STATUS, &sm_status);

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
            if let Some(widget) = self.control_mut(BTN_WGT_TOGGLE_VIS) {
                widget.text = "Hide".into();
            }
            if let Some(widget) = self.control_mut(CMB_WGT_TEXT_MODE) {
                widget.selected = 0;
            }
            if let Some(widget) = self.control_mut(CMB_WGT_SNAP) {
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
            items.push(format!(
                "Display {}{}   ·   {} × {}",
                index + 1,
                if mapping.primary { " (Primary)" } else { "" },
                mapping.bounds.right - mapping.bounds.left,
                mapping.bounds.bottom - mapping.bounds.top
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
        view.taskbar_status = self.taskbar_status_text.clone();
        view.radial_status = self.radial_status_text.clone();
        view.widget_preview = self.wgt_preview_still.clone();
        view.widget_preview_summary = self.wgt_preview_summary.clone();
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
                self.canvas.fill(rect, render::WELL, 7.0);
                self.canvas.border(
                    rect,
                    if !component.enabled {
                        render::LINE_SOFT
                    } else if component.focus {
                        render::WHITE
                    } else if component.hover {
                        render::LINE_LIT
                    } else {
                        render::LINE
                    },
                    if component.focus { 1.5 } else { 1.0 },
                    7.0,
                );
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
                        self.canvas.fill(
                            item,
                            if component.selected {
                                render::SURFACE_ACTIVE
                            } else if component.hover {
                                render::SURFACE_HI
                            } else {
                                render::SURFACE
                            },
                            9.0,
                        );
                        if component.selected {
                            self.canvas.border(item, render::LINE_LIT, 1.1, 9.0);
                            self.canvas.fill(
                                Rect::new(item.x + 1.0, item.y + 8.0, 2.5, item.h - 16.0),
                                render::WHITE,
                                1.2,
                            );
                        }
                        let is_cat = widget.id == LST_WGT_CATALOG;
                        let thumb_w = if is_cat { 74.0 } else { 60.0 };
                        let thumb_box = Rect::new(item.x + 8.0, item.y + 5.0, thumb_w, item.h - 10.0);
                        self.canvas.fill(thumb_box, render::WELL, 6.0);
                        self.canvas.border(
                            thumb_box,
                            if component.selected {
                                render::LINE_LIT
                            } else {
                                render::LINE_SOFT
                            },
                            1.0,
                            6.0,
                        );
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
                        self.canvas.fill(
                            item,
                            if component.selected {
                                render::SURFACE_ACTIVE
                            } else if component.hover {
                                render::SURFACE_HI
                            } else {
                                render::SURFACE
                            },
                            6.0,
                        );
                        if component.selected {
                            self.canvas.border(item, render::LINE_LIT, 1.0, 6.0);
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
                    let thumb_h = ((rows as f32 / total as f32) * track_h).clamp(18.0, track_h);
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
                    || (widget.id == BTN_DESKTOP_TAB_TB && self.desktop_tab == DESKTOP_TAB_TASKBAR)
                    || (widget.id == BTN_DESKTOP_TAB_STATS && self.desktop_tab == DESKTOP_TAB_STATS)
                    || (widget.id == BTN_DESKTOP_TAB_SM && self.desktop_tab == DESKTOP_TAB_START_MENU)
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
                            widget.id == BTN_TB_STYLE_BASE + i as i32
                                && self.taskbar.style == style_id
                        })
                    || START_MENU_THEMES
                        .iter()
                        .enumerate()
                        .any(|(i, &(style_id, _))| {
                            widget.id == BTN_SM_STYLE_BASE + i as i32
                                && self.start_menu.style == style_id
                        })
                    || START_MENU_SIZES
                        .iter()
                        .enumerate()
                        .any(|(i, &(size_id, _))| {
                            widget.id == BTN_SM_SIZE_BASE + i as i32
                                && self.start_menu.size == size_id
                        })
                    || (widget.id == BTN_WGT_LOCK_ALL && self.widgets.global_locked)
                    || (widget.id == BTN_WGT_CAT_ALL && self.wgt_category_filter == -1)
                    || (0..WGT_CATEGORIES.len() as i32)
                        .any(|i| widget.id == BTN_WGT_CAT_BASE + i && self.wgt_category_filter == i)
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
        let began = self.canvas.begin(dc, bounds, self.dpi);
        let paint_ok = if began {
            let scene = self.scene.clone();
            let view = self.view();
            render::shell(&mut self.canvas, &scene, &view);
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
        self.canvas.clear_images();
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
            .clamp(0, 2);
        let size = args
            .iter()
            .position(|value| value == "--size")
            .and_then(|position| args.get(position + 1))
            .and_then(|raw| {
                let (w, h) = raw.split_once('x').or_else(|| raw.split_once('X'))?;
                Some((w.parse::<i32>().ok()?.max(1100), h.parse::<i32>().ok()?.max(660)))
            });
        app.prepare_capture(page, tab, size);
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
        unsafe {
            let _ = DestroyWindow(app.window);
        }
        return Ok(0);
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
                self.pointer(message, x, y);
                if message == WM_LBUTTONUP
                    && (self.tb_pending
                        || self.sm_pending
                        || self.radial_pending
                        || self.widgets_pending)
                {
                    self.flush_desktop_debounce();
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
                    || self.sm_pending
                    || self.radial_pending
                    || self.widgets_pending
                {
                    self.flush_desktop_debounce();
                }
                self.repaint();
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if self.recording_radial_trigger {
                    self.handle_radial_record_key(w.0 as u32);
                } else {
                    self.key(w.0 as u32);
                }
                LRESULT(0)
            }
            WM_SYSKEYDOWN => {
                if self.recording_radial_trigger {
                    self.handle_radial_record_key(w.0 as u32);
                    LRESULT(0)
                } else {
                    unsafe { DefWindowProcW(hwnd, message, w, l) }
                }
            }
            WM_CHAR => {
                if !self.recording_radial_trigger
                    && !self.welcome_modal_open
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
                self.repaint();
                LRESULT(0)
            }
            WM_ACTIVATE => {
                if (w.0 as u32) & 0xFFFF == WA_INACTIVE {
                    if self.recording_radial_trigger {
                        self.stop_radial_recording(true);
                    }
                } else if self.initialized {
                    if self.welcome_modal_open && self.welcome_unlock_ready() {
                        self.dismiss_welcome_modal();
                    }
                    self.job("status", false);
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
                } else if w.0 == TIMER_UPDATE_GLOW {
                    let window_visible = unsafe {
                        !IsIconic(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool()
                    };
                    if window_visible && !self.update_modal_open && !self.welcome_modal_open {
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
            COMPLETED_MESSAGE => {
                self.complete();
                LRESULT(0)
            }
            STILL_MESSAGE => {
                self.still_dirty = true;
                self.job("status", false);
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
                }
                if self.live_pending {
                    self.live_pending = false;
                    self.save();
                    self.job("live", false);
                }
                self.flush_desktop_debounce();
                if self.recording_radial_trigger {
                    self.stop_radial_recording(true);
                }
                self.closing = true;
                self.cancel.store(true, Ordering::Relaxed);
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                self.finish_worker(Duration::from_millis(800));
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
                if let Ok(seconds) = widget.text.parse::<u32>() {
                    if seconds == 0 || (10..=86400).contains(&seconds) {
                        if let Some(playlist) = self.selected_playlist_mut() {
                            playlist.seconds = seconds;
                        }
                        self.save_playlists();
                    } else {
                        self.selection_error =
                            "Rotation: 0 for manual, or 10..86400 seconds".into();
                    }
                }
            }
            PAUSE_APPS_EDIT => self.commit_pause_apps(),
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
        if id == SLD_TB_OPACITY || id == SLD_TB_RADIUS {
            self.taskbar.tint_rgb = 0;
            self.taskbar.use_accent_color = false;
            self.taskbar.start_menu_style = "same".into();
            if let Some(widget) = self.control(SLD_TB_OPACITY) {
                self.taskbar.opacity = widget.value.clamp(0, 100) as u8;
            }
            if let Some(widget) = self.control(SLD_TB_RADIUS) {
                self.taskbar.corner_radius = widget.value.clamp(0, 24) as u16;
            }
            self.set_controls();
            self.tb_pending = true;
            unsafe {
                let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 60, None);
            }
            return;
        }
        if id == SLD_SM_OPACITY || id == SLD_SM_RADIUS {
            if let Some(widget) = self.control(SLD_SM_OPACITY) {
                self.start_menu.opacity = widget.value.clamp(0, 100) as u8;
            }
            if let Some(widget) = self.control(SLD_SM_RADIUS) {
                self.start_menu.corner_radius = widget.value.clamp(0, 28) as u16;
            }
            self.set_controls();
            self.sm_pending = true;
            unsafe {
                let _ = SetTimer(Some(self.window), TIMER_DESKTOP_DEBOUNCE, 60, None);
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
            if id == BTN_DESKTOP_TAB_TB || id == BTN_DESKTOP_TAB_STATS || id == BTN_DESKTOP_TAB_SM {
                self.desktop_tab = if id == BTN_DESKTOP_TAB_SM {
                    DESKTOP_TAB_START_MENU
                } else if id == BTN_DESKTOP_TAB_STATS {
                    DESKTOP_TAB_STATS
                } else {
                    DESKTOP_TAB_TASKBAR
                };
                self.place();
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
                let hover = if hit == 1 { 1 } else { 0 };
                if self.welcome_modal_hover != hover {
                    self.welcome_modal_hover = hover;
                    self.repaint();
                }
            } else if message == WM_LBUTTONDOWN || message == WM_LBUTTONDBLCLK {
                if hit == 1 {
                    self.welcome_modal_pressed = 1;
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
                } else {
                    self.repaint();
                }
            }
            return;
        }
        if self.update_modal_open {
            let hit = render::update_modal_hit(x, y, self.scene.width, self.scene.height);
            if message == WM_MOUSEMOVE {
                let hover = hit.max(0);
                if self.update_modal_hover != hover {
                    self.update_modal_hover = hover;
                    self.repaint();
                }
            } else if message == WM_LBUTTONDOWN {
                if hit == -1 {
                    self.update_modal_open = false;
                    self.update_modal_hover = 0;
                    self.update_modal_pressed = 0;
                } else {
                    self.update_modal_pressed = hit;
                }
                self.repaint();
            } else if message == WM_LBUTTONUP {
                let pressed = std::mem::take(&mut self.update_modal_pressed);
                if pressed != 0 && pressed == hit {
                    if pressed == 1 {
                        if let Some(info) = self.available_update.clone() {
                            self.open_external(&litewall_core::updates::release_page_url(
                                &info.url,
                                &info.version,
                            ));
                        }
                    }
                    self.update_modal_open = false;
                    self.update_modal_hover = 0;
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
        if self.update_modal_open {
            if key == VK_ESCAPE.0 as u32 {
                self.update_modal_open = false;
                self.update_modal_hover = 0;
                self.update_modal_pressed = 0;
                self.repaint();
            } else if key == VK_RETURN.0 as u32 {
                if let Some(info) = self.available_update.clone() {
                    self.open_external(&litewall_core::updates::release_page_url(
                                &info.url,
                                &info.version,
                            ));
                }
                self.update_modal_open = false;
                self.update_modal_hover = 0;
                self.update_modal_pressed = 0;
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
        if self.welcome_modal_open || self.update_modal_open {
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
        if id == WHEEL_BUTTON || id == BTN_RADIAL_OPEN {
            self.save_radial();
            self.job("radial-toggle", false);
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
        if (BTN_TB_STYLE_BASE..BTN_TB_STYLE_BASE + UI_TASKBAR_STYLES.len() as i32).contains(&id) {
            let idx = (id - BTN_TB_STYLE_BASE) as usize;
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
        if matches!(id, CHK_TB_FLOATING | CHK_TB_HIDE_BORDER | CHK_TB_MAXIMIZED) {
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
                _ => {}
            }
            self.save_taskbar();
            self.set_controls();
            self.enabled();
            self.job("taskbar-config", false);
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
        if (BTN_SM_STYLE_BASE..BTN_SM_STYLE_BASE + START_MENU_THEMES.len() as i32).contains(&id) {
            let idx = (id - BTN_SM_STYLE_BASE) as usize;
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
            CHK_SM_HIDE_REC | CHK_SM_HIDE_ALL | CHK_SM_HIDE_SEARCH | CHK_SM_HIDE_FOOTER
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
                _ => {}
            }
            self.save_start_menu();
            self.set_controls();
            self.enabled();
            self.job("start-menu-config", false);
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
        if matches!(
            id,
            CHK_HUD_CPU
                | CHK_HUD_RAM
                | CHK_HUD_GPU
                | CHK_HUD_NET
                | CHK_HUD_SSD
                | CHK_HUD_COMPACT
                | CHK_HUD_AVOID_WIDGETS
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
            self.job(
                if self.widgets.any_active() {
                    "widgets-config"
                } else {
                    "widgets-restore"
                },
                false,
            );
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
        if (BTN_WGT_CAT_BASE..BTN_WGT_CAT_BASE + WGT_CATEGORIES.len() as i32).contains(&id) {
            let idx = id - BTN_WGT_CAT_BASE;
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
                self.job(
                    if self.widgets.any_active() {
                        "widgets-config"
                    } else {
                        "widgets-restore"
                    },
                    false,
                );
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
                self.job(
                    if self.widgets.any_active() {
                        "widgets-config"
                    } else {
                        "widgets-restore"
                    },
                    false,
                );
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
            self.job("widgets-restore", false);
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
                            if playlist.items.len() >= 64 {
                                self.selection_error = "Playlist has 64 items".into();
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

    fn choose_radial_folder(&self) -> Option<String> {
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let opts = dialog.GetOptions().ok()?;
            dialog
                .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
                .ok()?;
            let title = to_wide("Choose a folder for Radial Wheel");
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

    fn save_playlists(&mut self) {
        self.edit_commit(PLAYLIST_NAME);
        let mut array = Json::array();
        for playlist in &self.playlists {
            array.push(playlist.json());
        }
        let _ = fileio::write_json(&self.directory.join("playlists.json"), &array);
    }

    fn choose(&mut self) {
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
            Flags: OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER,
            ..Default::default()
        };
        let accepted = unsafe { GetOpenFileNameW(&mut dialog) }.as_bool();
        if !accepted {
            self.relinking.clear();
            self.relink_selection.clear();
            return;
        }
        let first_end = buffer.iter().position(|unit| *unit == 0).unwrap_or(0);
        let first = String::from_utf16_lossy(&buffer[..first_end]);
        let mut paths = Vec::new();
        let rest = &buffer[first_end + 1..];
        if rest.first().copied().unwrap_or(0) != 0 {
            let mut start = 0;
            for (index, unit) in rest.iter().enumerate() {
                if *unit == 0 {
                    if index == start {
                        break;
                    }
                    let name = String::from_utf16_lossy(&rest[start..index]);
                    paths.push(Path::new(&first).join(name).to_string_lossy().to_string());
                    start = index + 1;
                }
            }
        } else {
            paths.push(first);
        }
        if paths.is_empty() {
            return;
        }
        let additions = paths
            .iter()
            .filter(|path| self.library.find(path).is_none())
            .count();
        if self.relinking.is_empty() && self.library.entries.len() + additions > LIMIT {
            self.selection_error =
                "Library limit is 64 items; remove items before adding more".into();
            return;
        }
        self.import_queue = paths;
        let first = self.import_queue.remove(0);
        self.path = first.clone();
        let cached = self.library.find(&first);
        if let Some(index) = cached {
            if self.library.fresh(&self.library.entries[index])
                && number(&self.library.entries[index], "compatibility_version") == 7.0
                && self.relinking.is_empty()
            {
                self.select_library(index, false);
                return;
            }
        }
        self.preview = Json::Null;
        if self.relinking.is_empty() {
            self.save();
        }
        self.job("preview", false);
    }

    fn handle_drop_files(&mut self, hdrop: HDROP) {
        if self.welcome_modal_open {
            unsafe {
                DragFinish(hdrop);
            }
            return;
        }
        let supported = |candidate: &Path| {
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
        };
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
                if let Ok(entries) = std::fs::read_dir(candidate) {
                    for entry in entries.flatten().take(LIMIT) {
                        let child = entry.path();
                        if child.is_file() && supported(&child) {
                            paths.push(child.to_string_lossy().to_string());
                            if paths.len() >= LIMIT {
                                break;
                            }
                        }
                    }
                }
                continue;
            }
            if candidate.is_file() && supported(candidate) {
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
        let additions = paths
            .iter()
            .filter(|path| self.library.find(path).is_none())
            .count();
        if self.library.entries.len() + additions > LIMIT {
            self.selection_error =
                "Library limit is 64 items; remove items before adding more".into();
            self.repaint();
            return;
        }
        self.import_queue = paths;
        let first = self.import_queue.remove(0);
        self.path = first.clone();
        if let Some(index) = self.library.find(&first) {
            if self.library.fresh(&self.library.entries[index])
                && number(&self.library.entries[index], "compatibility_version") == 7.0
            {
                self.select_library(index, false);
                return;
            }
        }
        self.preview = Json::Null;
        self.save();
        self.job("preview", false);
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
        if std::mem::take(&mut self.sm_pending) {
            self.save_start_menu();
            self.job("start-menu-config", false);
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
                    if matches!(action, "apply" | "apply-playlist")
                        || action == "settings"
                        || (self.pending_action != "settings"
                            && !matches!(self.pending_action.as_str(), "apply" | "apply-playlist")
                            && (action == "live"
                                || matches!(
                                    self.active_job.as_str(),
                                    "status"
                                        | "startup-query"
                                        | "repair-preview"
                                        | "preview-still"
                                        | "live"
                                        | "taskbar-config"
                                        | "taskbar-restore"
                                        | "taskbar-hud-config"
                                        | "taskbar-hud-restore"
                                        | "start-menu-config"
                                        | "start-menu-restore"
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
        let is_already_prepared = !text(&self.preview, "original_path", "").is_empty();
        let auto_optimize = matches!(action, "apply" | "apply-playlist")
            && auto_optimizes_on_apply(
                &self.library.entries,
                &self.path,
                &self.settings.behavior.adaptive_mode,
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
                    | "taskbar-hud-config"
                    | "taskbar-hud-restore"
                    | "start-menu-config"
                    | "start-menu-restore"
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
            start_menu: self.start_menu.clone(),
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
                self.library_bitmaps.insert(path.clone(), still.clone());
                if *path == main {
                    self.preview_bitmap = Some(still.clone());
                    self.thumbnail = Some(still.clone());
                    self.preview_path = path.clone();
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
                self.path = self.import_queue.remove(0);
                self.preview = Json::Null;
                self.save();
                self.job("preview", false);
            } else if let Some(target) = self.queued_startup_target.take() {
                self.pending_startup_target = Some(target);
                self.job("startup-toggle", false);
            }
            return;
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
        if let Some(next_tb) = self.queued_taskbar_action.take() {
            self.job(next_tb, false);
            return;
        }
        if let Some(next_hud) = self.queued_hud_action.take() {
            self.job(next_hud, false);
            return;
        }
        if let Some(next_sm) = self.queued_start_menu_action.take() {
            self.job(next_sm, false);
            return;
        }
        if let Some(next_rad) = self.queued_radial_action.take() {
            self.job(next_rad, false);
            return;
        }
        if let Some(next_wgt) = self.queued_widgets_action.take() {
            self.job(next_wgt, false);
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
            self.path = self.import_queue.remove(0);
            self.preview = Json::Null;
            self.save();
            self.job("preview", false);
            return;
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
                } else {
                    "Static fallback / display unavailable".into()
                };
                if details.is_empty() {
                    details = "Waiting for an available display and desktop.".into();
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
                            if cur.x != dw.x || cur.y != dw.y || cur.monitor != dw.monitor {
                                cur.x = dw.x;
                                cur.y = dw.y;
                                cur.monitor = dw.monitor.clone();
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
        let hud_status = self.taskbar_hud_status_text.clone();
        let sm_status = self.start_menu_status_text.clone();
        let rw_status = self.radial_status_text.clone();
        let wgt_status = self.widgets_status_text.clone();
        self.set(LBL_TB_STATUS, &tb_status);
        self.set(LBL_HUD_STATUS, &hud_status);
        self.set(LBL_SM_STATUS, &sm_status);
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
}

fn load_playlists() -> Result<Vec<Playlist>> {
    let file = paths::data_directory()?.join("playlists.json");
    if !file.is_file() {
        return Ok(Vec::new());
    }
    let value = fileio::read_json(&file, 512 * 1024)?;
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
        status(identity).unwrap_or_else(|_| {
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
                    if let Ok(still) = imaging::read_still(
                        Path::new(path),
                        if *main { 1280 } else { 160 },
                        if *main { 720 } else { 90 },
                    ) {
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
                if !context.repair_path.is_empty() && Path::new(&context.repair_path).is_file() {
                    let cache = directory.join("Library");
                    std::fs::create_dir_all(&cache)
                        .map_err(|error| Error::new(format!("preview cache: {error}")))?;
                    let image = cache.join(format!("{}.png", guid_string()));
                    let preview =
                        media_jobs::make_preview(Path::new(&context.repair_path), &image)?;
                    let still_path = text(&preview, "poster", "");
                    if let Ok(still) = imaging::read_still(Path::new(&still_path), 160, 90) {
                        result.stills.push((still_path.clone(), Arc::new(still)));
                    }
                    result.repair_preview = preview;
                }
            }
            "apply" | "apply-playlist" => {
                let metadata = &context.metadata;
                if metadata.is_object() {
                    let facts = fileio::file_facts(Path::new(&context.path))?;
                    if number(metadata, "bytes") != facts.size as f64
                        || text(metadata, "revision", "") != facts.modified.to_string()
                    {
                        return Err(Error::new("Video changed; choose it again before applying"));
                    }
                }
                let kind = media_jobs::media_kind_for_path(Path::new(&context.path));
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
                    if kind != "image" && !target_poster.is_empty() {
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
                    for _ in 0..400 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    let current = status_value(identity);
                    if text(&current, "product", "") != "Lite Wallpaper" {
                        return Err(Error::new("Packaged runtime did not become ready"));
                    }
                    for _ in 0..200 {
                        let polled = status_value(identity);
                        if text(&polled, "state", "not-running") != "video-starting" {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    result.reply = status_value(identity);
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
                    for _ in 0..200 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    result.reply = status_value(identity);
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
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    litewall_win::taskbar::TaskbarController::new().restore();
                    result.reply = status_value(identity);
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
                    for _ in 0..200 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    result.reply = status_value(identity);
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
                    for _ in 0..200 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    result.reply = status_value(identity);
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
                if let Ok(reply) = send_command(identity, &command) {
                    result.reply = reply;
                } else {
                    litewall_win::start_menu::StartMenuController::new().restore();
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
                    for _ in 0..200 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    result.reply = status_value(identity);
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
                    for _ in 0..200 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    result.reply = status_value(identity);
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
                    for _ in 0..200 {
                        std::thread::sleep(Duration::from_millis(10));
                        let current = status_value(identity);
                        if text(&current, "state", "not-running") != "not-running" {
                            break;
                        }
                    }
                    result.reply = status_value(identity);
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
            self.desktop_tab = tab.clamp(0, 2);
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
            CONVERT_BUTTON,
            CANCEL_CONVERSION,
            PLAY_ORIGINAL,
            PLAY_PREPARED,
            REMOVE_PREPARED,
            RELINK_SOURCE,
            UPDATE_BUTTON,
            SUPPORT_BUTTON,
            WHEEL_BUTTON,
            CHK_TB_ENABLED,
            BTN_TB_RESTORE,
            BTN_TB_STYLE_BASE,
            BTN_TB_STYLE_BASE + 1,
            BTN_TB_STYLE_BASE + 2,
            BTN_TB_STYLE_BASE + 3,
            BTN_TB_STYLE_BASE + 4,
            CHK_TB_FLOATING,
            CHK_TB_HIDE_BORDER,
            CHK_TB_MAXIMIZED,
            BTN_DESKTOP_TAB_TB,
            BTN_DESKTOP_TAB_STATS,
            BTN_DESKTOP_TAB_SM,
            CHK_HUD_ENABLED,
            BTN_HUD_RESET,
            CHK_HUD_CPU,
            CHK_HUD_RAM,
            CHK_HUD_GPU,
            CHK_HUD_NET,
            CHK_HUD_SSD,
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
            BTN_SM_SIZE_BASE,
            BTN_SM_SIZE_BASE + 1,
            BTN_SM_SIZE_BASE + 2,
            CHK_SM_HIDE_REC,
            CHK_SM_HIDE_ALL,
            CHK_SM_HIDE_SEARCH,
            CHK_SM_HIDE_FOOTER,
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
            BTN_WGT_ADD,
            BTN_WGT_STARTER,
            BTN_WGT_TOGGLE_VIS,
            BTN_WGT_REMOVE,
            BTN_WGT_CLEAR_ALL,
            CHK_WGT_LOCK_ONE,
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
            CMB_WGT_TEXT_MODE,
            CMB_WGT_SNAP,
        ]
        .into_iter()
        .collect();

        let handled_edits: HashSet<i32> = [
            SEARCH_BOX,
            SPEED_VALUE,
            PLAYLIST_NAME,
            PLAYLIST_INTERVAL,
            PAUSE_APPS_EDIT,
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
            SLD_TB_RADIUS,
            SLD_SM_OPACITY,
            SLD_SM_RADIUS,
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
        ]
        .into_iter()
        .collect();

        for page in 0..=4 {
            let tabs = if page == layout::PAGE_WALLPAPER {
                &[layout::INSPECTOR_TAB_PLAYBACK, layout::INSPECTOR_TAB_ADJUST][..]
            } else if page == layout::PAGE_DESKTOP {
                &[
                    layout::DESKTOP_TAB_TASKBAR,
                    layout::DESKTOP_TAB_STATS,
                    layout::DESKTOP_TAB_START_MENU,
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
}
