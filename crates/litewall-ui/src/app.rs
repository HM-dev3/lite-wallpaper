use crate::canvas::Canvas;
use crate::layout::{
    self, Pane, Rect, Scene, INSPECTOR_TAB_PLAYBACK, LIBRARY_ROW_HEIGHT, PLAYLIST_ROW_HEIGHT,
    SOCIAL_BUTTON_BASE, UPDATE_BUTTON, WALLPAPER_SOURCE_BASE,
};
use crate::library::{Library, LIMIT};
use crate::media_jobs;
use crate::render::{self, Component, View};
use crate::social_links::{SocialLinks, WallpaperSources};
use litewall_core::build;
use litewall_core::config::{Command, Config, OutputAssignment};
use litewall_core::json::Json;
use litewall_core::optimizer::{optimizer_actions as compute_optimizer_actions, OptimizerActions};
use litewall_core::output_selection::{resolve_target, PRIMARY_TARGET};
use litewall_core::output_topology::OutputMapping;
use litewall_core::playlist::Playlist;
use litewall_core::settings::{
    format_pause_apps_csv, parse_hotkey_binding, parse_pause_apps_csv, performance_preset,
    sync_global_behavior, PlaybackSettings,
};
use litewall_core::status::{format_control_error, output_status};
use litewall_core::updates::UpdateInfo;
use litewall_core::{Error, Result};
use litewall_win::fileio;
use litewall_win::imaging::Still;
use litewall_win::ipc::{local_identity, send_command, status};
use litewall_win::startup_task;
use litewall_win::strings::to_wide;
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
    GetMonitorInfoW, InvalidateRect, MonitorFromWindow, ScreenToClient, SelectObject, BITMAPINFO,
    BI_RGB, DIB_RGB_COLORS, HBRUSH, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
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
    GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, ShellExecuteW, HDROP};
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
    reply: Json,
    plan: Json,
    outputs: Vec<OutputMapping>,
    mapped: bool,
    startup_enabled: Option<bool>,
    stills: Vec<(String, Arc<Still>)>,
}

struct JobContext {
    path: String,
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
    display: Option<OutputMapping>,
    stills: Vec<(String, bool)>,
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
    conversion_serial: u32,
    cancel: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
    result: Arc<Mutex<Option<JobResult>>>,
    canvas: Canvas,
    scene: Scene,
    controls: BTreeMap<i32, Widget>,
    center_scroll: [i32; 3],
    right_scroll: [i32; 3],
    page: i32,
    inspector_tab: i32,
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
    pending_selection: String,
    pending_selection_apply: bool,
    fix_fit_pending: bool,
    pending_high_surrogate: Option<u16>,
    accessible: Option<IAccessible>,
    accessibility_state: Arc<accessibility::AccessibilityState>,
    available_update: Option<UpdateInfo>,
    update_pending: Arc<Mutex<Option<Option<UpdateInfo>>>>,
    update_anim_epoch: Instant,
    static_capture_glow: bool,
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

fn selected_output_row(row: &Json, selected: &str) -> bool {
    selected.is_empty()
        || (selected == PRIMARY_TARGET && flag(row, "primary"))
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
    fn create() -> Result<Box<Self>> {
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
            conversion_serial: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            worker: None,
            result: Arc::new(Mutex::new(None)),
            canvas: Canvas::new(),
            scene: Scene::default(),
            controls: BTreeMap::new(),
            center_scroll: [0; 3],
            right_scroll: [0; 3],
            page: 0,
            inspector_tab: INSPECTOR_TAB_PLAYBACK,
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
            pending_selection: String::new(),
            pending_selection_apply: false,
            fix_fit_pending: false,
            pending_high_surrogate: None,
            accessible: None,
            accessibility_state: accessibility_state.clone(),
            available_update: updates::load_state().available,
            update_pending: Arc::new(Mutex::new(None)),
            update_anim_epoch: Instant::now(),
            static_capture_glow: false,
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
        self.dpi = unsafe { GetDpiForWindow(self.window) };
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
        self.refresh_playlists("");
        if let Some(index) = self.library.find(&self.path) {
            self.select_library(index, false);
        }
        self.enabled();
        self.initialized = true;
        self.sync_update_badge();
        self.spawn_update_check();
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
                "Efficiency".into(),
                "Balanced".into(),
                "Always running".into(),
                "Custom".into(),
            ];
            widget.selected = 3;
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
            widget.selected = 7;
        }
        if let Some(widget) = self.control_mut(AUTO_SWITCH_NIGHT_HOUR) {
            widget.items = hour_labels;
            widget.selected = 19;
        }
        for (id, name) in [
            (OUTPUT_COMBO, "Display"),
            (MONITOR_MODE_COMBO, "Multi-monitor mode"),
            (FIT_CENTER, "Center"),
            (FPS_CAP_NATIVE, "Native FPS"),
            (FPS_CAP_30, "30 FPS cap"),
            (FPS_CAP_60, "60 FPS cap"),
            (FPS_CAP_120, "120 FPS cap"),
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
        let mut rect = RECT::default();
        unsafe {
            let _ = GetClientRect(self.window, &mut rect);
        }
        self.scene = layout::layout(
            rect.right as f32 * 96.0 / self.dpi as f32,
            rect.bottom as f32 * 96.0 / self.dpi as f32,
            self.page,
            self.inspector_tab,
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
        if let Some(widget) = self.controls.get(&LIBRARY_LIST) {
            if widget.selected >= 0 {
                let rows = ((widget.rect.h / LIBRARY_ROW_HEIGHT) as i32).max(1);
                let mut widget = widget.clone();
                if widget.selected < widget.top {
                    widget.top = widget.selected;
                } else if widget.selected >= widget.top + rows {
                    widget.top = widget.selected - rows + 1;
                }
                if let Some(entry) = self.controls.get_mut(&LIBRARY_LIST) {
                    entry.top = widget.top;
                }
            }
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
            (
                true,
                Rect::new(ux, 17.0, uw, 26.0),
                short.clone(),
                format!("Update {short} available"),
            )
        } else {
            (false, Rect::default(), String::new(), "Update".to_string())
        };

        for placement in &mut self.scene.controls {
            if placement.id == UPDATE_BUTTON {
                placement.visible = visible;
                if visible {
                    placement.rect = rect;
                }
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
        if !self.window.0.is_null() {
            unsafe {
                if visible && !self.static_capture_glow {
                    let _ = SetTimer(Some(self.window), TIMER_UPDATE_GLOW, 50, None);
                } else {
                    let _ = KillTimer(Some(self.window), TIMER_UPDATE_GLOW);
                }
            }
        }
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
        if fresh_store && !startup_task::task_startup_enabled() {
            if let Ok(runtime) = runtime_executable() {
                let _ = startup_task::configure_startup_task(true, &runtime);
                self.startup_enabled = true;
            }
            self.save();
        }
        if !matches!(self.fit.as_str(), "fill" | "fit" | "stretch" | "center") {
            self.fit = "fill".into();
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
        unsafe {
            let _ = AdjustWindowRectExForDpi(
                &mut bounds,
                WINDOW_STYLE(style),
                false,
                WINDOW_EX_STYLE(0),
                self.dpi,
            );
        }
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
        let available =
            !self.busy || matches!(self.active_job.as_str(), "status" | "settings" | "live");
        compute_optimizer_actions(
            &self.library.entries,
            &self.path,
            |item| self.library.evidence(item),
            available,
            self.running,
            self.busy && self.active_job == "convert",
            &self.optimization,
        )
    }

    fn enabled(&mut self) {
        let optimizer = self.optimizer_state();
        let available =
            !self.busy || matches!(self.active_job.as_str(), "status" | "settings" | "live");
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
        let startup_enabled = self.startup_enabled;
        if let Some(widget) = self.control_mut(STARTUP_BUTTON) {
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
            let rows = ((widget.rect.h / LIBRARY_ROW_HEIGHT) as i32).max(1);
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
            self.selection_error =
                "Source file changed on disk. Add it again to refresh metadata.".into();
            self.enabled();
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
        let mut selected = 3;
        let cur = &self.settings.behavior;
        for (index, name) in ["efficiency", "balanced", "always"].iter().enumerate() {
            if let Ok(preset) = performance_preset(name) {
                let p = &preset.behavior;
                if p.fullscreen == cur.fullscreen
                    && p.focus == cur.focus
                    && p.covered == cur.covered
                    && p.power == cur.power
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
        items.push("All supported displays (up to 2)".into());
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
            inspector_tab: self.inspector_tab,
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
                let row = if widget.id == LIBRARY_LIST {
                    LIBRARY_ROW_HEIGHT
                } else {
                    PLAYLIST_ROW_HEIGHT
                };
                let list_focused = component.focus;
                for index in widget.top..widget.items.len() as i32 {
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
                        self.canvas.label(
                            &(index + 1).to_string(),
                            Rect::new(item.x + 10.0, item.y, 24.0, item.h),
                            9.5,
                            render::MUTED,
                            false,
                            false,
                        );
                        self.canvas.label(
                            &component.label,
                            Rect::new(item.x + 34.0, item.y, item.w - 44.0, item.h),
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
                self.canvas.unclip();
            }
            Kind::Button => {
                component.toggle = widget.text.starts_with("[x]") || widget.text.starts_with("[ ]");
                component.selected = widget.text.starts_with("[x]");
                if component.toggle {
                    component.label = widget.text[4..].to_string();
                }
                component.selected |= ((180..=182).contains(&widget.id)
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
                    || (widget.id == FPS_CAP_120 && self.settings.fps_cap == 120);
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
                component.primary = widget.id == APPLY || widget.id == PLAYLIST_START;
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
        if began {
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
            self.canvas.end();
        } else {
            unsafe {
                let _ = FillRect(dc, &bounds, HBRUSH::default());
            }
        }
        if supplied.is_none() {
            unsafe {
                let _ = EndPaint(self.window, &paint);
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
        if LAYOUT_PENDING.load(Ordering::Acquire) {
            unsafe {
                let _ = PostMessageW(Some(hwnd), LAYOUT_MESSAGE, WPARAM(0), LPARAM(0));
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
            if let Ok(existing) = unsafe { FindWindowW(PCWSTR(class_name.as_ptr()), None) } {
                if !existing.0.is_null() {
                    unsafe {
                        if IsIconic(existing).as_bool() {
                            let _ = ShowWindow(existing, SW_RESTORE);
                        }
                        let _ = SetForegroundWindow(existing);
                    }
                }
            }
            return Ok(0);
        }
        Some(owned)
    } else {
        None
    };
    let mut message = MSG::default();
    let mut app = App::create()?;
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
            .clamp(0, 2);
        let tab = args
            .iter()
            .position(|value| value == "--tab")
            .and_then(|position| args.get(position + 1))
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(0)
            .clamp(0, 1);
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
                let ok = unsafe {
                    AdjustWindowRectExForDpi(
                        &mut bounds,
                        WINDOW_STYLE(style),
                        false,
                        WINDOW_EX_STYLE(0),
                        self.dpi.max(96),
                    )
                };
                if ok.is_ok() {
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
                    self.library_bitmaps.clear();
                    self.preview_bitmap = None;
                    self.thumbnail = None;
                    self.preview_path.clear();
                    self.still_dirty = true;
                    let brand_id = self.brand.as_ref().map(|still| still.id);
                    self.canvas.prune_images(|id| brand_id == Some(id));
                } else {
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
                self.dpi = unsafe { GetDpiForWindow(self.window) };
                self.place();
                self.repaint();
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
                self.repaint();
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                let x = lo_word(l) as f32 * 96.0 / self.dpi as f32;
                let y = hi_word(l) as f32 * 96.0 / self.dpi as f32;
                self.pointer(message, x, y);
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                self.pressed = 0;
                self.drag_pane = 0;
                self.repaint();
                LRESULT(0)
            }
            WM_KEYDOWN => {
                self.key(w.0 as u32);
                LRESULT(0)
            }
            WM_CHAR => {
                self.character(w.0 as u16);
                LRESULT(0)
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                self.repaint();
                LRESULT(0)
            }
            WM_ACTIVATE => {
                if (w.0 as u32) & 0xFFFF != WA_INACTIVE && self.initialized {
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
                } else if w.0 == TIMER_UPDATE_GLOW {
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
                self.job("status", false);
                LRESULT(0)
            }
            PROGRESS_MESSAGE => {
                if self.busy && self.active_job == "convert" && w.0 as u32 == self.conversion_serial
                {
                    self.set(
                        OPTIMIZATION_INFO,
                        &format!("Offline conversion / {}% · original untouched", l.0),
                    );
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                unsafe {
                    let _ = KillTimer(Some(hwnd), 2);
                    let _ = KillTimer(Some(hwnd), 3);
                    let _ = KillTimer(Some(hwnd), TIMER_UPDATE_GLOW);
                }
                if self.live_pending {
                    self.live_pending = false;
                    self.save();
                    self.job("live", false);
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
            .unwrap_or(3);
        if selected < 3 {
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
            let auto_mode = self.settings.behavior.auto_switch_mode.clone();
            let day_path = self.settings.behavior.day_path.clone();
            let day_poster = self.settings.behavior.day_poster.clone();
            let night_path = self.settings.behavior.night_path.clone();
            let night_poster = self.settings.behavior.night_poster.clone();
            let day_hour = self.settings.behavior.day_hour;
            let night_hour = self.settings.behavior.night_hour;
            let name = if selected == 0 {
                "efficiency"
            } else if selected == 1 {
                "balanced"
            } else {
                "always"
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
        if id == PLAYLIST_ITEMS {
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
                    if index < 3 {
                        self.sync_preset_values();
                        self.set_controls();
                        self.save();
                        if index == 0 {
                            let copy = text(&self.preview, "prepared_path", "");
                            if let Some(prepared) = self.library.find(&copy) {
                                if number(&self.library.entries[prepared], "fps") == 30.0
                                    && self.library.fresh(&self.library.entries[prepared])
                                {
                                    self.select_library(prepared, false);
                                }
                            }
                        }
                        self.job("settings", false);
                    }
                }
                FULLSCREEN_COMBO | FOCUS_COMBO | COVERED_COMBO | POWER_COMBO => {
                    self.read_controls(true);
                    if let Some(widget) = self.control_mut(PRESET_COMBO) {
                        widget.selected = 3;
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
                _ => {}
            }
            self.repaint();
            return;
        }
        if notification == BN_CLICKED || notification == 0 {
            if (TAB_WALLPAPER..=TAB_TOOLS).contains(&id) {
                self.page = id - TAB_WALLPAPER;
                self.place();
                return;
            }
            if id == INSPECTOR_PLAYBACK || id == INSPECTOR_ADJUST {
                self.inspector_tab = id - INSPECTOR_PLAYBACK;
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
            if id == LIBRARY_LIST || id == PLAYLIST_ITEMS {
                if let Some(widget) = self.control(id) {
                    let rect = self.screen_rect(widget);
                    let row_height = if id == LIBRARY_LIST {
                        LIBRARY_ROW_HEIGHT
                    } else {
                        PLAYLIST_ROW_HEIGHT
                    };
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
                let row_height = if id == LIBRARY_LIST {
                    LIBRARY_ROW_HEIGHT
                } else {
                    PLAYLIST_ROW_HEIGHT
                };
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
        if message == WM_LBUTTONDBLCLK && self.hit(x, y) == LIBRARY_LIST {
            self.activate(LIBRARY_LIST, LBN_DBLCLK);
        }
    }

    fn key(&mut self, key: u32) {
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
                let rows = ((list.rect.h
                    / if widget.id == LIBRARY_LIST {
                        LIBRARY_ROW_HEIGHT
                    } else {
                        PLAYLIST_ROW_HEIGHT
                    }) as i32)
                    .max(1);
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
                let rows = ((widget.rect.h
                    / if id == LIBRARY_LIST {
                        LIBRARY_ROW_HEIGHT
                    } else {
                        PLAYLIST_ROW_HEIGHT
                    }) as i32)
                    .max(1);
                let top = (widget.top - delta).clamp(0, (widget.items.len() as i32 - rows).max(0));
                if let Some(list) = self.control_mut(id) {
                    list.top = top;
                }
                if id == LIBRARY_LIST {
                    self.still_dirty = true;
                    self.job("status", false);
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
            if let Some(info) = self.available_update.clone() {
                self.open_external(&info.url);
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
                self.select_library(target as usize, true);
            }
            return true;
        }
        if id == REMOVE_PREPARED {
            if !optimizer.remove || optimizer.original < 0 {
                return true;
            }
            let index = optimizer.original as usize;
            let copy = text(&self.library.entries[index], "prepared_path", "");
            let prepared_root = std::fs::canonicalize(self.directory.join("Prepared")).ok();
            let target = std::fs::canonicalize(&copy).ok();
            if let (Some(prepared), Some(target)) = (prepared_root, target) {
                if target.parent() == Some(prepared.as_path()) {
                    let _ = std::fs::remove_file(&target);
                    if let Some(entry) = self.library.find(&copy) {
                        self.library.remove(entry);
                    }
                    if let Some(index) = self.library.find(&self.path) {
                        self.library.entries[index].set("prepared_path", "");
                        self.library.entries[index].set("prepared_revision", "");
                        let _ = self.library.save();
                    }
                    self.refresh_library();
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
            if action == "status" && self.pending_action.is_empty() {
                self.pending_action = "status".into();
            } else if matches!(action, "apply" | "apply-playlist")
                || action == "settings"
                || (self.pending_action != "settings"
                    && !matches!(self.pending_action.as_str(), "apply" | "apply-playlist")
                    && (action == "live"
                        || (action != "status"
                            && matches!(
                                self.active_job.as_str(),
                                "status" | "preview-still" | "live"
                            ))))
            {
                self.pending_action = action.to_string();
            }
            return;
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
        if action != "status" {
            self.selection_error.clear();
            if action != "live" {
                self.set(
                    STATUS_TITLE,
                    if action == "preview" {
                        "Reading video…"
                    } else {
                        "Updating wallpaper…"
                    },
                );
                self.set(STATUS_DETAIL, "This should only take a moment.");
            }
        }
        let identity = self.identity.clone();
        let context = JobContext {
            path: self.path.clone(),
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
            display: self.analysis_display(),
            stills: self.pending_stills(),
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
        self.still_dirty = false;
        if !result.stills.is_empty() {
            let main = text(&self.preview, "poster", "");
            for (path, still) in &result.stills {
                if *path == main {
                    self.preview_bitmap = Some(still.clone());
                    self.thumbnail = Some(still.clone());
                    self.preview_path = path.clone();
                } else {
                    self.library_bitmaps.insert(path.clone(), still.clone());
                }
            }
            self.canvas.prune_images(|id| {
                self.brand.as_ref().is_some_and(|still| still.id == id)
                    || self.thumbnail.as_ref().is_some_and(|still| still.id == id)
                    || self.library_bitmaps.values().any(|still| still.id == id)
            });
        }
        if !result.error.is_empty() {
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
            self.enabled();
            if !self.import_queue.is_empty() {
                self.path = self.import_queue.remove(0);
                self.preview = Json::Null;
                self.save();
                self.job("preview", false);
            }
            return;
        }
        if result.action == "analyze" && result.plan.is_object() {
            self.optimization = result.plan.clone();
            let plan = &self.optimization;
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
            self.set(OPTIMIZATION_INFO, &description);
        }
        if result.action == "convert" && result.preview.is_object() {
            if let Some(entry) = self.library.find(&self.path) {
                let copy = text(&result.preview, "path", "");
                let revision = text(&result.preview, "revision", "");
                self.library.entries[entry].set("prepared_path", copy);
                self.library.entries[entry].set("prepared_revision", revision);
                let _ = self.library.save();
            }
            self.path = text(&result.preview, "path", "");
            self.save();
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
            self.load_thumbnail();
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
            self.job("status", false);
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
                for row in outputs {
                    if selected_output_row(row, &self.selected_output) {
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
                for row in outputs {
                    let mask = number(row, "gates") as u32;
                    let value = output_status(row, mask, flag(status, "restoring"));
                    let selected = selected_output_row(row, &self.selected_output);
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
            result.outputs = litewall_win::mapping::inspect_output_mapping(&topology);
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
                result.startup_enabled = Some(media_jobs::query_startup_status());
                result.reply = status_value(identity);
            }
            "startup-toggle" => {
                let enable = !media_jobs::query_startup_status();
                let runtime = runtime_executable()?;
                startup_task::configure_startup_task(enable, &runtime)?;
                result.startup_enabled = Some(media_jobs::query_startup_status());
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
                let (cli_flag, ipc_verb) = match kind {
                    "gif" => ("--set-gif", "set-gif"),
                    "image" => ("--set-image", "set-image"),
                    _ => ("--set-video", "set-video"),
                };
                let current = status_value(identity);
                if text(&current, "state", "not-running") == "not-running" {
                    let engine = runtime_executable()?;
                    let settings_file = directory.join("launch-settings.json");
                    fileio::write_json(&settings_file, &context.settings.json())?;
                    let mut command = std::process::Command::new(&engine);
                    command
                        .arg(cli_flag)
                        .arg(&context.path)
                        .arg("--fit")
                        .arg(&context.fit)
                        .arg("--monitor-mode")
                        .arg(&context.monitor_mode);
                    if kind != "image" && !context.poster.is_empty() {
                        command.arg("--poster").arg(&context.poster);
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
                    command.path = context.path.clone();
                    if kind != "image" {
                        command.poster = context.poster.clone();
                    }
                    command.fit = context.fit.clone();
                    command.monitor_mode = context.monitor_mode.clone();
                    command.output = context.output.clone();
                    command.identity = context.identity.clone();
                    command.settings = context.settings.clone();
                    let reply = send_command(identity, &command)?;
                    if reply.bool_field("ok") == Some(false) {
                        return Err(Error::new(text(&reply, "error", "Runtime command failed")));
                    }
                    result.reply = status_value(identity);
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
                    .map(|mapping| {
                        f64::from(mapping.refresh_numerator)
                            / f64::from(mapping.refresh_denominator)
                    })
                    .unwrap_or(60.0);
                result.plan = media_jobs::optimization_plan(
                    Path::new(&context.path),
                    width,
                    height,
                    &context.preset,
                    display.map(|mapping| mapping.adapter).unwrap_or(0),
                    refresh,
                    &context.choice,
                    display
                        .map(|mapping| mapping.monitor.as_str())
                        .unwrap_or(""),
                    context.outputs_len(),
                )?;
                result.reply = status_value(identity);
            }
            "convert" => {
                let current = status_value(identity);
                if text(&current, "state", "not-running") != "not-running" {
                    return Err(Error::new(
                        "Stop wallpaper playback before offline conversion",
                    ));
                }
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
                    let info = media_jobs::optimize_copy(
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
                    )?;
                    let mut preview = media_jobs::make_preview(
                        &copy_path,
                        &prepared.join(format!("{}.png", guid_string())),
                    )?;
                    let _ = info;
                    preview.set("original_path", context.path.clone());
                    preview
                };
                result.plan = context.plan.clone();
                result.reply = status_value(identity);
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
        self.page = page.clamp(0, 2);
        self.inspector_tab = tab.clamp(0, 1);
        if std::env::var_os("LITEWALLPAPER_UPDATE_URL").is_some() {
            self.available_update = updates::check_for_update(true);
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
        ]
        .into_iter()
        .collect();

        let handled_edits: HashSet<i32> = [
            SEARCH_BOX,
            SPEED_VALUE,
            PLAYLIST_NAME,
            PLAYLIST_INTERVAL,
            PAUSE_APPS_EDIT,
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
        ]
        .into_iter()
        .collect();

        let handled_lists: HashSet<i32> = [LIBRARY_LIST, PLAYLIST_ITEMS].into_iter().collect();

        for page in 0..=2 {
            let tabs = if page == layout::PAGE_WALLPAPER {
                &[layout::INSPECTOR_TAB_PLAYBACK, layout::INSPECTOR_TAB_ADJUST][..]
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
}
