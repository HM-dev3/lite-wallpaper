//! Deep Windows 11 File Explorer Customizer (`"explorer|<map>|<event>"` inside `explorer.exe`).
//!
//! Combines two cleanly coordinated layers with 100% revertible state:
//! 1. **WinUI 3 XAML Visual Tree Styler** (`Microsoft.UI.Xaml` via `WinUIVisualDiagConnection`):
//!    styles Tab bar, Address bar, Search box, Command bar, Home/Gallery root grids,
//!    navigation view pills, command dividers, compact tabs, and XAML typography.
//! 2. **Safe Reversible PE IAT + Delay-Load IAT Engine** (`DUI70.dll`, `explorerframe.dll`,
//!    `SHELL32.dll`, `comctl32.dll`, `Windows.UI.FileExplorer.dll`):
//!    - Entire-window live DWM glass / Crystal / Mica / Bento / Obsidian / Wireframe backdrop
//!    - Transparent background clear in `FillRect` / `PatBlt` (preserving `Edit` rename boxes)
//!    - Alpha-preserving readable text in `ExtTextOutW` + custom typography with icon-font guard
//!    - Custom Drive Storage bar shapes (`pill`, `segmented`, `minimal`, `angled`, `native`)
//!    - Custom Item/Drive selection cards (`framed`, `pill`, `monochrome`, `sharp`)
//!    - Sleek floating scrollbars & transparent headers / pane separators
//!    - Custom icon badge framing & monochrome luminance icon treatment (`DrawIconEx`)
//!
//! Never modifies any system file and restores every patched IAT slot, DWM attribute,
//! and XAML property cleanly on disable, shutdown, or runtime exit.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{GUID, HRESULT, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{
    HANDLE, HWND, LPARAM, LRESULT, RECT, SIZE, S_OK, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetClipBox, GetCurrentObject,
    GetObjectW, GetSysColor, IsRectEmpty, RedrawWindow, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, BLENDFUNCTION, COLOR_GRADIENTINACTIVECAPTION, COLOR_INACTIVECAPTION, COLOR_WINDOW,
    DIB_RGB_COLORS, HBRUSH, HDC, HGDIOBJ, LOGBRUSH, OBJ_BRUSH, OBJ_FONT, RDW_ALLCHILDREN,
    RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RGBQUAD,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, MODULEENTRY32W, TH32CS_SNAPMODULE,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, VirtualProtect, VirtualQuery, FILE_MAP_ALL_ACCESS,
    MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_PROTECTION_FLAGS, PAGE_READWRITE,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, GetCurrentThreadId, OpenEventW, OpenProcess, SetEvent,
    WaitForMultipleObjects, EVENT_MODIFY_STATE, INFINITE, PROCESS_SYNCHRONIZE,
    SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowW, GetAncestor,
    GetClassNameW, GetWindowThreadProcessId, IsWindow, IsWindowVisible, PostMessageW,
    RegisterClassW, SendMessageTimeoutW, GA_ROOT, HICON, HWND_MESSAGE, SMTO_ABORTIFHUNG,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WNDCLASSW,
};
use windows::UI::Color;

use crate::{
    borrowed_bstr_string, canonical_iunknown_key, com_qi, com_release, parse_init_data, wide_z,
    HandleGuard, IUnknownVtbl, IVisualTreeServiceCallback2Vtbl, IVisualTreeServiceVtbl,
    IXamlDiagnosticsVtbl, MappingViewGuard, ParentChildRelation, VisualElement, GLOBAL_SHUTDOWN,
    IID_IUNKNOWN, IID_IVISUAL_TREE_SERVICE_CALLBACK, IID_IVISUAL_TREE_SERVICE_CALLBACK2,
    OBJECT_COUNT,
};

const E_POINTER: HRESULT = HRESULT(-2147467261);
const E_NOINTERFACE: HRESULT = HRESULT(-2147467262);

pub(crate) const EXPLORER_TAP_SHARED_MAGIC: u32 = 0x4C57_4558; // 'LWEX'
pub(crate) const EXPLORER_TAP_SHARED_VERSION: u32 = 9;

pub(crate) const DRIVE_NATIVE: u32 = 0;
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const DRIVE_PILL: u32 = 1;
pub(crate) const DRIVE_SEGMENTED: u32 = 2;
pub(crate) const DRIVE_MINIMAL: u32 = 3;
pub(crate) const DRIVE_ANGLED: u32 = 4;

#[allow(dead_code)]
pub(crate) const ICON_NATIVE: u32 = 0;
pub(crate) const ICON_PILL: u32 = 1;

#[repr(C)]
pub(crate) struct ExplorerTapSharedState {
    pub(crate) magic: u32,
    pub(crate) version: AtomicU32,
    pub(crate) seq: AtomicU32,
    pub(crate) enabled: AtomicU32,
    pub(crate) style: AtomicU32,
    pub(crate) opacity: AtomicU32,
    pub(crate) corner_radius: AtomicU32,
    pub(crate) drive_shape: AtomicU32,
    pub(crate) blur_amount: AtomicU32,
    pub(crate) icon_style: AtomicU32,
    pub(crate) clean_scrollbars: AtomicU32,
    pub(crate) hide_command_dividers: AtomicU32,
    pub(crate) compact_tabs: AtomicU32,
    pub(crate) shutdown: AtomicU32,
    pub(crate) tap_attached: AtomicU32,
    pub(crate) winui_attached: AtomicU32,
    pub(crate) styled_windows: AtomicU32,
    pub(crate) styled_surfaces: AtomicU32,
    pub(crate) applied_seq: AtomicU32,
    pub(crate) last_hr: AtomicI32,
    pub(crate) runtime_pid: AtomicU32,
    pub(crate) vtc_calls: AtomicU32,
    pub(crate) vtc_apply_ok: AtomicU32,
    pub(crate) diag_advise_hr: AtomicI32,
    pub(crate) adaptive_tint_rgb: AtomicU32,
    pub(crate) wallpaper_is_light: AtomicU32,
    pub(crate) reassert_seq: AtomicU32,
    pub(crate) _reserved: [u32; 5],
}
const _: () = assert!(std::mem::size_of::<ExplorerTapSharedState>() == 128);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct ExplorerCfg {
    seq: u32,
    enabled: bool,
    style: u32,
    opacity: u32,
    corner_radius: u32,
    drive_shape: u32,
    blur_amount: u32,
    icon_style: u32,
    clean_scrollbars: bool,
    hide_command_dividers: bool,
    compact_tabs: bool,
    shutdown: bool,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
}

impl ExplorerCfg {
    fn from_shared(s: &ExplorerTapSharedState) -> Self {
        Self {
            seq: s.seq.load(Ordering::Acquire),
            enabled: s.enabled.load(Ordering::Acquire) != 0,
            style: s.style.load(Ordering::Acquire),
            opacity: s.opacity.load(Ordering::Acquire).min(100),
            corner_radius: s.corner_radius.load(Ordering::Acquire).min(20),
            drive_shape: s.drive_shape.load(Ordering::Acquire),
            blur_amount: s.blur_amount.load(Ordering::Acquire).min(40),
            icon_style: s.icon_style.load(Ordering::Acquire),
            clean_scrollbars: s.clean_scrollbars.load(Ordering::Acquire) != 0,
            hide_command_dividers: s.hide_command_dividers.load(Ordering::Acquire) != 0,
            compact_tabs: s.compact_tabs.load(Ordering::Acquire) != 0,
            shutdown: s.shutdown.load(Ordering::Acquire) != 0,
            adaptive_tint_rgb: s.adaptive_tint_rgb.load(Ordering::Acquire) & 0x00FF_FFFF,
            wallpaper_is_light: s.wallpaper_is_light.load(Ordering::Acquire) != 0,
        }
    }

    fn sig(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in [
            u8::from(self.enabled),
            self.style as u8,
            self.opacity as u8,
            self.corner_radius as u8,
            self.drive_shape as u8,
            self.blur_amount as u8,
            self.icon_style as u8,
            u8::from(self.clean_scrollbars),
            u8::from(self.hide_command_dividers),
            u8::from(self.compact_tabs),
            (self.adaptive_tint_rgb >> 16) as u8,
            (self.adaptive_tint_rgb >> 8) as u8,
            self.adaptive_tint_rgb as u8,
            u8::from(self.wallpaper_is_light),
        ] {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }
}

// ---------- Global Hook State & Atomics ----------

static EXPLORER_HOOKS_ACTIVE: AtomicBool = AtomicBool::new(false);
static EXPLORER_WORKER_ACTIVE: AtomicBool = AtomicBool::new(false);
static EXPLORER_GENERATION: AtomicU32 = AtomicU32::new(0);
static EXPLORER_WAKE_EVENT: AtomicIsize = AtomicIsize::new(0);
static EXPLORER_SHARED_ADDR: AtomicIsize = AtomicIsize::new(0);
static EXPLORER_HOOK_INSTALLED: AtomicBool = AtomicBool::new(false);
static EXP_DIAG_PERM_DENIED: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_any_active() -> bool {
    EXPLORER_WORKER_ACTIVE.load(Ordering::Acquire)
        || EXPLORER_HOOK_INSTALLED.load(Ordering::Acquire)
}

fn patched_modules() -> &'static Mutex<HashSet<usize>> {
    static MODS: OnceLock<Mutex<HashSet<usize>>> = OnceLock::new();
    MODS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn styled_cabinets() -> &'static Mutex<HashSet<isize>> {
    static CABS: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();
    CABS.get_or_init(|| Mutex::new(HashSet::new()))
}

unsafe fn ensure_cabinet_styled(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    let root = GetAncestor(hwnd, GA_ROOT);
    let target = if root.0.is_null() { hwnd } else { root };
    if !hwnd_class_eq_ascii(target, b"CabinetWClass") {
        return;
    }
    let key = target.0 as isize;
    let need = styled_cabinets()
        .try_lock()
        .is_ok_and(|mut set| set.insert(key));
    if !need {
        return;
    }
    thread_local! {
        static IN_BACKDROP_APPLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let entered = IN_BACKDROP_APPLY.with(|c| {
        if c.get() {
            false
        } else {
            c.set(true);
            true
        }
    });
    if !entered {
        return;
    }
    let cfg = current_cfg();
    if cfg.enabled && !cfg.shutdown {
        apply_explorer_window_backdrop(target, &cfg);
    }
    IN_BACKDROP_APPLY.with(|c| c.set(false));
}

fn active_cfg_lock() -> &'static Mutex<ExplorerCfg> {
    static CFG: OnceLock<Mutex<ExplorerCfg>> = OnceLock::new();
    CFG.get_or_init(|| Mutex::new(ExplorerCfg::default()))
}

unsafe fn is_shell_explorer_process() -> bool {
    let Ok(tray) = FindWindowW(windows::core::w!("Shell_TrayWnd"), None) else {
        return false;
    };
    if tray.0.is_null() {
        return false;
    }
    let mut tray_pid = 0u32;
    GetWindowThreadProcessId(tray, Some(&mut tray_pid));
    tray_pid != 0 && tray_pid == GetCurrentProcessId()
}

unsafe fn own_process_has_cabinet_window() -> bool {
    struct ScanCtx {
        own_pid: u32,
        found: bool,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> windows::core::BOOL {
        let ctx = &mut *(lp.0 as *mut ScanCtx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == ctx.own_pid && hwnd_class_eq_ascii(hwnd, b"CabinetWClass") {
            ctx.found = true;
            return false.into();
        }
        true.into()
    }
    let mut ctx = ScanCtx {
        own_pid: GetCurrentProcessId(),
        found: false,
    };
    let _ = EnumWindows(Some(cb), LPARAM((&mut ctx as *mut ScanCtx) as isize));
    ctx.found
}

fn current_cfg() -> ExplorerCfg {
    active_cfg_lock().try_lock().map_or_else(|_| {
        let a = EXPLORER_SHARED_ADDR.load(Ordering::Acquire);
        if a != 0 {
            ExplorerCfg::from_shared(unsafe { &*(a as *const ExplorerTapSharedState) })
        } else {
            ExplorerCfg::default()
        }
    }, |g| *g)
}

fn patched_slots() -> &'static Mutex<Vec<(usize, usize)>> {
    static SLOTS: OnceLock<Mutex<Vec<(usize, usize)>>> = OnceLock::new();
    SLOTS.get_or_init(|| Mutex::new(Vec::new()))
}

pub(crate) fn next_explorer_generation() -> u32 {
    loop {
        let g = EXPLORER_GENERATION.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        if g != 0 {
            return g;
        }
    }
}

pub(crate) fn is_explorer_worker_active() -> bool {
    EXPLORER_WORKER_ACTIVE.load(Ordering::Acquire)
}

pub(crate) fn wake_explorer_worker() {
    let raw = EXPLORER_WAKE_EVENT.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = SetEvent(HANDLE(raw as *mut c_void));
        }
    }
}

fn log_state() -> &'static Mutex<usize> {
    static S: OnceLock<Mutex<usize>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(0))
}

fn explorer_log_path() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let dir = PathBuf::from(local).join("LiteWallpaper");
        let _ = std::fs::create_dir_all(&dir);
        return dir.join("tap-explorer-diag.log");
    }
    std::env::temp_dir().join("litewall-tap-explorer-diag.log")
}

fn logged_theme_hits() -> &'static Mutex<HashSet<(String, i32, i32)>> {
    static HITS: OnceLock<Mutex<HashSet<(String, i32, i32)>>> = OnceLock::new();
    HITS.get_or_init(|| Mutex::new(HashSet::new()))
}

static ICON_LOG_BUDGET: AtomicU32 = AtomicU32::new(12);
static BG_CLEAR_LOG_BUDGET: AtomicU32 = AtomicU32::new(16);

fn consume_cas_budget(budget: &AtomicU32) -> bool {
    let mut cur = budget.load(Ordering::Relaxed);
    while cur > 0 {
        match budget.compare_exchange_weak(cur, cur - 1, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return true,
            Err(next) => cur = next,
        }
    }
    false
}

pub(crate) fn diag_explorer_log_reset() {
    if let Ok(mut hits) = logged_theme_hits().lock() {
        hits.clear();
    }
    ICON_LOG_BUDGET.store(12, Ordering::Relaxed);
    BG_CLEAR_LOG_BUDGET.store(16, Ordering::Relaxed);
    EXP_DIAG_PERM_DENIED.store(false, Ordering::Release);
    if !crate::diag_logging_enabled() {
        return;
    }
    let Ok(mut bytes) = log_state().lock() else {
        return;
    };
    *bytes = 0;
    match OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(explorer_log_path())
    {
        Ok(mut f) => {
            let pid = unsafe { GetCurrentProcessId() };
            let tid = unsafe { GetCurrentThreadId() };
            let line = format!("[{pid}:{tid}] === LiteWallpaper File Explorer TAP v{EXPLORER_TAP_SHARED_VERSION} attached ===\n");
            if f.write_all(line.as_bytes()).is_ok() {
                *bytes = line.len();
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            EXP_DIAG_PERM_DENIED.store(true, Ordering::Release);
        }
        Err(_) => {}
    }
}

pub(crate) fn diag_explorer_log(msg: &str) {
    if !crate::diag_logging_enabled() || EXP_DIAG_PERM_DENIED.load(Ordering::Acquire) {
        return;
    }
    let Ok(mut bytes) = log_state().lock() else {
        return;
    };
    if *bytes >= 256 * 1024 {
        return;
    }
    let pid = unsafe { GetCurrentProcessId() };
    let tid = unsafe { GetCurrentThreadId() };
    let line = format!("[{pid}:{tid}] {msg}\n");
    if *bytes + line.len() > 256 * 1024 {
        return;
    }
    match OpenOptions::new()
        .create(true)
        .append(true)
        .open(explorer_log_path())
    {
        Ok(mut f) => {
            if f.write_all(line.as_bytes()).is_ok() {
                *bytes += line.len();
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            EXP_DIAG_PERM_DENIED.store(true, Ordering::Release);
        }
        Err(_) => {}
    }
}

// ---------- Dynamic Win32 Function Loaders (minimal static PE imports) ----------

#[repr(C)]
struct Margins {
    cx_left: i32,
    cx_right: i32,
    cy_top: i32,
    cy_bottom: i32,
}

#[repr(C)]
struct PaintStruct {
    hdc: HDC,
    f_erase: i32,
    rc_paint: RECT,
    f_restore: i32,
    f_inc_update: i32,
    rgb_reserved: [u8; 32],
}

#[repr(C)]
struct BpPaintParams {
    cb_size: u32,
    dw_flags: u32,
    prc_exclude: *const RECT,
    p_blend: *const BLENDFUNCTION,
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WcaData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

#[repr(C)]
struct DwmBlurBehind {
    dw_flags: u32,
    f_enable: i32,
    h_rgn_blur: isize,
    f_transition_on_maximized: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DttOpts {
    dw_size: u32,
    dw_flags: u32,
    cr_text: u32,
    cr_border: u32,
    cr_shadow: u32,
    i_text_shadow_type: i32,
    pt_shadow_offset_x: i32,
    pt_shadow_offset_y: i32,
    i_border_size: i32,
    i_font_prop_id: i32,
    i_color_prop_id: i32,
    i_state_id: i32,
    f_apply_overlay: i32,
    i_glow_size: i32,
    pfn_draw_text_callback: usize,
    l_param: isize,
}
const _: () = assert!(std::mem::size_of::<DttOpts>() == 72);

type DwmExtendFn = unsafe extern "system" fn(HWND, *const Margins) -> HRESULT;
type DwmSetAttrFn = unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> HRESULT;
type DwmEnableBlurBehindFn = unsafe extern "system" fn(HWND, *const DwmBlurBehind) -> HRESULT;
type SwcaFn = unsafe extern "system" fn(HWND, *mut WcaData) -> i32;
type OpenThemeDataFn = unsafe extern "system" fn(HWND, PCWSTR) -> isize;
type CloseThemeDataFn = unsafe extern "system" fn(isize) -> HRESULT;
type GetThemeColorFn = unsafe extern "system" fn(isize, i32, i32, i32, *mut u32) -> HRESULT;
type GetThemeClassFn = unsafe extern "system" fn(isize, *mut u16, i32) -> HRESULT;
type DrawThemeBgFn =
    unsafe extern "system" fn(isize, HDC, i32, i32, *const RECT, *const RECT) -> HRESULT;
type DrawThemeBgExFn =
    unsafe extern "system" fn(isize, HDC, i32, i32, *const RECT, *const c_void) -> HRESULT;
type DrawThemeTextExFn = unsafe extern "system" fn(
    isize,
    HDC,
    i32,
    i32,
    PCWSTR,
    i32,
    u32,
    *mut RECT,
    *const DttOpts,
) -> HRESULT;
type DrawThemeTextFn =
    unsafe extern "system" fn(isize, HDC, i32, i32, PCWSTR, i32, u32, u32, *const RECT) -> HRESULT;
type DrawTextWFn = unsafe extern "system" fn(HDC, *const u16, i32, *mut RECT, u32) -> i32;
type DrawTextExWFn =
    unsafe extern "system" fn(HDC, *mut u16, i32, *mut RECT, u32, *const c_void) -> i32;
type RegGetValueWFn =
    unsafe extern "system" fn(isize, PCWSTR, PCWSTR, u32, *mut u32, *mut c_void, *mut u32) -> i32;
type BeginBufPaintFn =
    unsafe extern "system" fn(HDC, *const RECT, i32, *const BpPaintParams, *mut HDC) -> isize;
type EndBufPaintFn = unsafe extern "system" fn(isize, i32) -> HRESULT;
type GetBufPaintBitsFn = unsafe extern "system" fn(isize, *mut *mut RGBQUAD, *mut i32) -> HRESULT;
type BeginPaintFn = unsafe extern "system" fn(HWND, *mut PaintStruct) -> HDC;
type EndPaintFn = unsafe extern "system" fn(HWND, *const PaintStruct) -> i32;
type CreateCompatDcFn = unsafe extern "system" fn(HDC) -> HDC;
type DeleteDcFn = unsafe extern "system" fn(HDC) -> i32;
type FillRectFn = unsafe extern "system" fn(HDC, *const RECT, HBRUSH) -> i32;
type PatBltFn = unsafe extern "system" fn(HDC, i32, i32, i32, i32, u32) -> i32;
type ExtTextOutWFn =
    unsafe extern "system" fn(HDC, i32, i32, u32, *const RECT, *const u16, u32, *const i32) -> i32;
type DrawIconExFn =
    unsafe extern "system" fn(HDC, i32, i32, HICON, i32, i32, u32, HBRUSH, u32) -> i32;
type WindowFromDcFn = unsafe extern "system" fn(HDC) -> HWND;
type GetTextAlignFn = unsafe extern "system" fn(HDC) -> u32;
type GetTextColorFn = unsafe extern "system" fn(HDC) -> u32;
type SetTextColorFn = unsafe extern "system" fn(HDC, u32) -> u32;
type GetBkColorFn = unsafe extern "system" fn(HDC) -> u32;
type SetBkColorFn = unsafe extern "system" fn(HDC, u32) -> u32;
type SetBkModeFn = unsafe extern "system" fn(HDC, i32) -> i32;
type SetTextAlignFn = unsafe extern "system" fn(HDC, u32) -> u32;
type GetTextExtentPoint32WFn =
    unsafe extern "system" fn(HDC, *const u16, i32, *mut SIZE) -> i32;
type GetDcBrushColorFn = unsafe extern "system" fn(HDC) -> u32;
type GdiAlphaBlendFn = unsafe extern "system" fn(
    HDC,
    i32,
    i32,
    i32,
    i32,
    HDC,
    i32,
    i32,
    i32,
    i32,
    BLENDFUNCTION,
) -> i32;
type FlushICacheFn = unsafe extern "system" fn(HANDLE, *const c_void, usize) -> i32;
type GetCurrentProcessFn = unsafe extern "system" fn() -> HANDLE;
type DpiForWindowFn = unsafe extern "system" fn(HWND) -> u32;

#[allow(dead_code)]
struct DynApis {
    dwm_extend: Option<DwmExtendFn>,
    dwm_set_attr: Option<DwmSetAttrFn>,
    dwm_enable_blur_behind: Option<DwmEnableBlurBehindFn>,
    swca: Option<SwcaFn>,
    open_theme: Option<OpenThemeDataFn>,
    close_theme: Option<CloseThemeDataFn>,
    get_theme_color: Option<GetThemeColorFn>,
    get_theme_class: Option<GetThemeClassFn>,
    draw_theme_bg: Option<DrawThemeBgFn>,
    draw_theme_bg_ex: Option<DrawThemeBgExFn>,
    draw_theme_text_ex: Option<DrawThemeTextExFn>,
    draw_theme_text: Option<DrawThemeTextFn>,
    draw_text_w: Option<DrawTextWFn>,
    draw_text_ex_w: Option<DrawTextExWFn>,
    reg_get_value_w: Option<RegGetValueWFn>,
    begin_buf_paint: Option<BeginBufPaintFn>,
    end_buf_paint: Option<EndBufPaintFn>,
    get_buf_bits: Option<GetBufPaintBitsFn>,
    begin_paint: Option<BeginPaintFn>,
    end_paint: Option<EndPaintFn>,
    create_compat_dc: Option<CreateCompatDcFn>,
    delete_dc: Option<DeleteDcFn>,
    fill_rect: Option<FillRectFn>,
    pat_blt: Option<PatBltFn>,
    ext_text_out: Option<ExtTextOutWFn>,
    draw_icon_ex: Option<DrawIconExFn>,
    window_from_dc: Option<WindowFromDcFn>,
    get_text_align: Option<GetTextAlignFn>,
    set_text_align: Option<SetTextAlignFn>,
    get_text_color: Option<GetTextColorFn>,
    set_text_color: Option<SetTextColorFn>,
    get_bk_color: Option<GetBkColorFn>,
    set_bk_color: Option<SetBkColorFn>,
    set_bk_mode: Option<SetBkModeFn>,
    get_text_extent: Option<GetTextExtentPoint32WFn>,
    get_dc_brush_color: Option<GetDcBrushColorFn>,
    alpha_blend: Option<GdiAlphaBlendFn>,
    flush_icache: Option<FlushICacheFn>,
    get_cur_proc: Option<GetCurrentProcessFn>,
    dpi_for_window: Option<DpiForWindowFn>,
}

static ORIG_DWM_EXTEND: AtomicUsize = AtomicUsize::new(0);
static ORIG_DWM_SET_ATTR: AtomicUsize = AtomicUsize::new(0);
static ORIG_BEGIN_PAINT: AtomicUsize = AtomicUsize::new(0);
static ORIG_END_PAINT: AtomicUsize = AtomicUsize::new(0);
static ORIG_CREATE_COMPAT_DC: AtomicUsize = AtomicUsize::new(0);
static ORIG_DELETE_DC: AtomicUsize = AtomicUsize::new(0);
static ORIG_FILL_RECT: AtomicUsize = AtomicUsize::new(0);
static ORIG_PAT_BLT: AtomicUsize = AtomicUsize::new(0);
static ORIG_EXT_TEXT_OUT: AtomicUsize = AtomicUsize::new(0);
static ORIG_DRAW_THEME_BG: AtomicUsize = AtomicUsize::new(0);
static ORIG_DRAW_THEME_BG_EX: AtomicUsize = AtomicUsize::new(0);
static ORIG_DRAW_THEME_TEXT_EX: AtomicUsize = AtomicUsize::new(0);
static ORIG_DRAW_THEME_TEXT: AtomicUsize = AtomicUsize::new(0);
static ORIG_DRAW_TEXT_W: AtomicUsize = AtomicUsize::new(0);
static ORIG_DRAW_TEXT_EX_W: AtomicUsize = AtomicUsize::new(0);
static ORIG_BEGIN_BUF_PAINT: AtomicUsize = AtomicUsize::new(0);
static ORIG_END_BUF_PAINT: AtomicUsize = AtomicUsize::new(0);
static ORIG_DRAW_ICON_EX: AtomicUsize = AtomicUsize::new(0);

unsafe fn load_proc(dll: PCWSTR, name: &std::ffi::CStr) -> usize {
    let Ok(m) = GetModuleHandleW(dll).or_else(|_| LoadLibraryW(dll)) else {
        return 0;
    };
    GetProcAddress(m, PCSTR(name.as_ptr().cast())).map_or(0, |p| p as usize)
}

unsafe fn load_ord(dll: PCWSTR, ordinal: usize) -> usize {
    let Ok(m) = GetModuleHandleW(dll).or_else(|_| LoadLibraryW(dll)) else {
        return 0;
    };
    GetProcAddress(m, PCSTR(ordinal as *const u8)).map_or(0, |p| p as usize)
}

fn apis() -> &'static DynApis {
    static APIS: OnceLock<DynApis> = OnceLock::new();
    APIS.get_or_init(|| unsafe {
        let dwm = windows::core::w!("dwmapi.dll");
        let u32d = windows::core::w!("user32.dll");
        let g32 = windows::core::w!("gdi32.dll");
        let uxt = windows::core::w!("uxtheme.dll");
        let k32 = windows::core::w!("kernel32.dll");
        let adv = windows::core::w!("advapi32.dll");
        let fp = |a: usize| if a != 0 { Some(a) } else { None };
        let dwm_extend = fp(load_proc(dwm, c"DwmExtendFrameIntoClientArea"))
            .map(|a| std::mem::transmute(a));
        let dwm_set_attr =
            fp(load_proc(dwm, c"DwmSetWindowAttribute")).map(|a| std::mem::transmute(a));
        let dwm_enable_blur_behind =
            fp(load_proc(dwm, c"DwmEnableBlurBehindWindow")).map(|a| std::mem::transmute(a));
        let swca =
            fp(load_proc(u32d, c"SetWindowCompositionAttribute")).map(|a| std::mem::transmute(a));
        let open_theme = fp(load_proc(uxt, c"OpenThemeData")).map(|a| std::mem::transmute(a));
        let close_theme = fp(load_proc(uxt, c"CloseThemeData")).map(|a| std::mem::transmute(a));
        let get_theme_color = fp(load_proc(uxt, c"GetThemeColor")).map(|a| std::mem::transmute(a));
        let get_theme_class = fp(load_ord(uxt, 74)).map(|a| std::mem::transmute(a));
        let draw_theme_bg =
            fp(load_proc(uxt, c"DrawThemeBackground")).map(|a| std::mem::transmute(a));
        let draw_theme_bg_ex =
            fp(load_proc(uxt, c"DrawThemeBackgroundEx")).map(|a| std::mem::transmute(a));
        let draw_theme_text_ex =
            fp(load_proc(uxt, c"DrawThemeTextEx")).map(|a| std::mem::transmute(a));
        let draw_theme_text =
            fp(load_proc(uxt, c"DrawThemeText")).map(|a| std::mem::transmute(a));
        let draw_text_w = fp(load_proc(u32d, c"DrawTextW")).map(|a| std::mem::transmute(a));
        let draw_text_ex_w = fp(load_proc(u32d, c"DrawTextExW")).map(|a| std::mem::transmute(a));
        let reg_get_value_w = fp(load_proc(adv, c"RegGetValueW")).map(|a| std::mem::transmute(a));
        let begin_buf_paint =
            fp(load_proc(uxt, c"BeginBufferedPaint")).map(|a| std::mem::transmute(a));
        let end_buf_paint = fp(load_proc(uxt, c"EndBufferedPaint")).map(|a| std::mem::transmute(a));
        let get_buf_bits =
            fp(load_proc(uxt, c"GetBufferedPaintBits")).map(|a| std::mem::transmute(a));
        let begin_paint = fp(load_proc(u32d, c"BeginPaint")).map(|a| std::mem::transmute(a));
        let end_paint = fp(load_proc(u32d, c"EndPaint")).map(|a| std::mem::transmute(a));
        let create_compat_dc =
            fp(load_proc(g32, c"CreateCompatibleDC")).map(|a| std::mem::transmute(a));
        let delete_dc = fp(load_proc(g32, c"DeleteDC")).map(|a| std::mem::transmute(a));
        let fill_rect = fp(load_proc(u32d, c"FillRect")).map(|a| std::mem::transmute(a));
        let pat_blt = fp(load_proc(g32, c"PatBlt")).map(|a| std::mem::transmute(a));
        let ext_text_out = fp(load_proc(g32, c"ExtTextOutW")).map(|a| std::mem::transmute(a));
        let draw_icon_ex = fp(load_proc(u32d, c"DrawIconEx")).map(|a| std::mem::transmute(a));
        let window_from_dc = fp(load_proc(u32d, c"WindowFromDC")).map(|a| std::mem::transmute(a));
        let get_text_align = fp(load_proc(g32, c"GetTextAlign")).map(|a| std::mem::transmute(a));
        let set_text_align = fp(load_proc(g32, c"SetTextAlign")).map(|a| std::mem::transmute(a));
        let get_text_color = fp(load_proc(g32, c"GetTextColor")).map(|a| std::mem::transmute(a));
        let set_text_color = fp(load_proc(g32, c"SetTextColor")).map(|a| std::mem::transmute(a));
        let get_bk_color = fp(load_proc(g32, c"GetBkColor")).map(|a| std::mem::transmute(a));
        let set_bk_color = fp(load_proc(g32, c"SetBkColor")).map(|a| std::mem::transmute(a));
        let set_bk_mode = fp(load_proc(g32, c"SetBkMode")).map(|a| std::mem::transmute(a));
        let get_text_extent =
            fp(load_proc(g32, c"GetTextExtentPoint32W")).map(|a| std::mem::transmute(a));
        let get_dc_brush_color =
            fp(load_proc(g32, c"GetDCBrushColor")).map(|a| std::mem::transmute(a));
        let alpha_blend = fp(load_proc(g32, c"GdiAlphaBlend")).map(|a| std::mem::transmute(a));
        let flush_icache =
            fp(load_proc(k32, c"FlushInstructionCache")).map(|a| std::mem::transmute(a));
        let get_cur_proc = fp(load_proc(k32, c"GetCurrentProcess")).map(|a| std::mem::transmute(a));
        let dpi_for_window =
            fp(load_proc(u32d, c"GetDpiForWindow")).map(|a| std::mem::transmute(a));

        if let Some(f) = dwm_extend {
            ORIG_DWM_EXTEND.store(f as usize, Ordering::Release);
        }
        if let Some(f) = dwm_set_attr {
            ORIG_DWM_SET_ATTR.store(f as usize, Ordering::Release);
        }
        if let Some(f) = begin_paint {
            ORIG_BEGIN_PAINT.store(f as usize, Ordering::Release);
        }
        if let Some(f) = end_paint {
            ORIG_END_PAINT.store(f as usize, Ordering::Release);
        }
        if let Some(f) = create_compat_dc {
            ORIG_CREATE_COMPAT_DC.store(f as usize, Ordering::Release);
        }
        if let Some(f) = delete_dc {
            ORIG_DELETE_DC.store(f as usize, Ordering::Release);
        }
        if let Some(f) = fill_rect {
            ORIG_FILL_RECT.store(f as usize, Ordering::Release);
        }
        if let Some(f) = pat_blt {
            ORIG_PAT_BLT.store(f as usize, Ordering::Release);
        }
        if let Some(f) = ext_text_out {
            ORIG_EXT_TEXT_OUT.store(f as usize, Ordering::Release);
        }
        if let Some(f) = draw_theme_bg {
            ORIG_DRAW_THEME_BG.store(f as usize, Ordering::Release);
        }
        if let Some(f) = draw_theme_bg_ex {
            ORIG_DRAW_THEME_BG_EX.store(f as usize, Ordering::Release);
        }
        if let Some(f) = draw_theme_text_ex {
            ORIG_DRAW_THEME_TEXT_EX.store(f as usize, Ordering::Release);
        }
        if let Some(f) = draw_theme_text {
            ORIG_DRAW_THEME_TEXT.store(f as usize, Ordering::Release);
        }
        if let Some(f) = draw_text_w {
            ORIG_DRAW_TEXT_W.store(f as usize, Ordering::Release);
        }
        if let Some(f) = draw_text_ex_w {
            ORIG_DRAW_TEXT_EX_W.store(f as usize, Ordering::Release);
        }
        if let Some(f) = begin_buf_paint {
            ORIG_BEGIN_BUF_PAINT.store(f as usize, Ordering::Release);
        }
        if let Some(f) = end_buf_paint {
            ORIG_END_BUF_PAINT.store(f as usize, Ordering::Release);
        }
        if let Some(f) = draw_icon_ex {
            ORIG_DRAW_ICON_EX.store(f as usize, Ordering::Release);
        }

        DynApis {
            dwm_extend,
            dwm_set_attr,
            dwm_enable_blur_behind,
            swca,
            open_theme,
            close_theme,
            get_theme_color,
            get_theme_class,
            draw_theme_bg,
            draw_theme_bg_ex,
            draw_theme_text_ex,
            draw_theme_text,
            draw_text_w,
            draw_text_ex_w,
            reg_get_value_w,
            begin_buf_paint,
            end_buf_paint,
            get_buf_bits,
            begin_paint,
            end_paint,
            create_compat_dc,
            delete_dc,
            fill_rect,
            pat_blt,
            ext_text_out,
            draw_icon_ex,
            window_from_dc,
            get_text_align,
            set_text_align,
            get_text_color,
            set_text_color,
            get_bk_color,
            set_bk_color,
            set_bk_mode,
            get_text_extent,
            get_dc_brush_color,
            alpha_blend,
            flush_icache,
            get_cur_proc,
            dpi_for_window,
        }
    })
}

// ---------- Thread-Local Paint Context & Dark-Mode Colors ----------

struct TlsPaintState {
    paint_stack: Vec<(isize, bool)>,
    mem_dcs: HashMap<isize, (isize, bool)>,
    buf_paints: HashMap<isize, isize>,
    dark_bg_colors: Vec<u32>,
    dark_colors_loaded: bool,
    in_text_hook: bool,
    veil_hdc: isize,
    veil_bmp: isize,
    veil_old: isize,
    veil_bits: usize,
    icon_pills: HashMap<(i32, i32, bool), (isize, isize, isize)>,
}

impl Drop for TlsPaintState {
    fn drop(&mut self) {
        unsafe {
            if self.veil_hdc != 0 {
                let dc = HDC(self.veil_hdc as *mut c_void);
                if self.veil_old != 0 {
                    SelectObject(dc, HGDIOBJ(self.veil_old as *mut c_void));
                }
                let _ = DeleteDC(dc);
            }
            if self.veil_bmp != 0 {
                let _ = DeleteObject(HGDIOBJ(self.veil_bmp as *mut c_void));
            }
            for (_, (hdc_r, bmp_r, old_r)) in self.icon_pills.drain() {
                if hdc_r != 0 {
                    let dc = HDC(hdc_r as *mut c_void);
                    if old_r != 0 {
                        SelectObject(dc, HGDIOBJ(old_r as *mut c_void));
                    }
                    let _ = DeleteDC(dc);
                }
                if bmp_r != 0 {
                    let _ = DeleteObject(HGDIOBJ(bmp_r as *mut c_void));
                }
            }
        }
    }
}

impl Default for TlsPaintState {
    fn default() -> Self {
        Self {
            paint_stack: Vec::with_capacity(8),
            mem_dcs: HashMap::with_capacity(16),
            buf_paints: HashMap::with_capacity(16),
            dark_bg_colors: Vec::with_capacity(8),
            dark_colors_loaded: false,
            in_text_hook: false,
            veil_hdc: 0,
            veil_bmp: 0,
            veil_old: 0,
            veil_bits: 0,
            icon_pills: HashMap::new(),
        }
    }
}

fn gamma_lut() -> &'static [u8; 256] {
    static LUT: OnceLock<[u8; 256]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut t = [0u8; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            *slot = ((i as f32 / 255.0).powf(0.72) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
        t
    })
}

thread_local! {
    static TLS_PAINT: RefCell<TlsPaintState> = RefCell::new(TlsPaintState::default());
}

#[inline]
pub(crate) fn normalize_theme_class(cls: &str) -> &str {
    cls.rsplit("::").next().unwrap_or(cls)
}

#[inline]
fn smooth_explorer_tint_rgb(adaptive_rgb: u32) -> u32 {
    crate::smooth_obsidian_tint(adaptive_rgb, adaptive_rgb != 0)
}

unsafe fn get_window_class(hwnd: HWND) -> String {
    if hwnd.0.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 96];
    let n = GetClassNameW(hwnd, &mut buf);
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

unsafe fn hwnd_class_eq_ascii(hwnd: HWND, expected: &[u8]) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut buf = [0u16; 96];
    let n = GetClassNameW(hwnd, &mut buf);
    if n <= 0 || n as usize != expected.len() {
        return false;
    }
    for i in 0..expected.len() {
        let u = buf[i];
        if u > 0x7F || !(u as u8).eq_ignore_ascii_case(&expected[i]) {
            return false;
        }
    }
    true
}

unsafe fn is_explorer_part_hwnd(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    if hwnd_class_eq_ascii(hwnd, b"SysDragImage")
        || hwnd_class_eq_ascii(hwnd, b"#32768")
        || hwnd_class_eq_ascii(hwnd, b"tooltips_class32")
    {
        return false;
    }
    let root = GetAncestor(hwnd, GA_ROOT);
    hwnd_class_eq_ascii(if root.0.is_null() { hwnd } else { root }, b"CabinetWClass")
}

unsafe fn get_explorer_dc_wnd(hdc: HDC) -> Option<HWND> {
    if hdc.0.is_null() {
        return None;
    }
    let a = apis();
    if let Some(wf) = a.window_from_dc {
        let hwnd = wf(hdc);
        if !hwnd.0.is_null() {
            return is_explorer_part_hwnd(hwnd).then_some(hwnd);
        }
    }
    TLS_PAINT.with(|cell| {
        let st = cell.try_borrow().ok()?;
        if let Some(&(h, is_exp)) = st.mem_dcs.get(&(hdc.0 as isize)) {
            return is_exp.then_some(HWND(h as *mut c_void));
        }
        st.paint_stack
            .last()
            .and_then(|&(h, is_exp)| is_exp.then_some(HWND(h as *mut c_void)))
    })
}

unsafe fn ensure_dark_colors(st: &mut TlsPaintState) {
    if st.dark_colors_loaded {
        return;
    }
    st.dark_colors_loaded = true;
    let a = apis();
    let (Some(open_t), Some(close_t), Some(get_c)) = (a.open_theme, a.close_theme, a.get_theme_color)
    else {
        return;
    };
    const PARTS: [(&str, i32); 5] = [
        ("DarkMode::ItemsView", 0),
        ("DarkMode::ExplorerNavPane", 0),
        ("DarkMode::ExplorerStatusBar", 0),
        ("DarkMode::ReadingPane", 1),
        ("DarkMode::ProperTree", 2),
    ];
    for (cls, part_id) in PARTS {
        let w = wide_z(cls);
        let ht = open_t(HWND::default(), PCWSTR(w.as_ptr()));
        if ht != 0 {
            let mut color = 0u32;
            // TMT_FILLCOLOR = 3802
            if get_c(ht, part_id, 0, 3802, &mut color).is_ok()
                && !st.dark_bg_colors.contains(&color)
            {
                st.dark_bg_colors.push(color);
            }
            let _ = close_t(ht);
        }
    }
}

unsafe fn is_window_bg_color(color: u32) -> bool {
    if color == GetSysColor(COLOR_WINDOW)
        || color == GetSysColor(COLOR_INACTIVECAPTION)
        || color == GetSysColor(COLOR_GRADIENTINACTIVECAPTION)
    {
        return true;
    }
    // Common Windows 11 dark-mode active & inactive Explorer fills (#121212..#363636, incl. ProperTree #131313)
    let r = color & 0xFF;
    let g = (color >> 8) & 0xFF;
    let b = (color >> 16) & 0xFF;
    if r == g && g == b && (0x12..=0x36).contains(&r) {
        return true;
    }
    if matches!(
        color,
        0x0018_1818
            | 0x0019_1919
            | 0x001A_1A1A
            | 0x001B_1B1B
            | 0x001C_1C1C
            | 0x001F_1F1F
            | 0x0020_2020
            | 0x0022_2222
            | 0x0024_2424
            | 0x002C_2C2C
    ) {
        return true;
    }
    TLS_PAINT.with(|cell| {
        let mut st = cell.borrow_mut();
        ensure_dark_colors(&mut st);
        st.dark_bg_colors.contains(&color)
    })
}

unsafe fn is_window_bg_brush(hdc: HDC, hbr: HBRUSH) -> bool {
    if hbr.0.is_null() {
        return false;
    }
    if hbr.0 as usize == (COLOR_WINDOW.0 + 1) as usize {
        return true;
    }
    let a = apis();
    // DC_BRUSH = 18
    let dc_brush = windows::Win32::Graphics::Gdi::GetStockObject(
        windows::Win32::Graphics::Gdi::DC_BRUSH,
    );
    if hbr.0 == dc_brush.0 {
        if let Some(g) = a.get_dc_brush_color {
            return is_window_bg_color(g(hdc));
        }
        return false;
    }
    let mut lb = LOGBRUSH::default();
    if GetObjectW(
        HGDIOBJ(hbr.0),
        std::mem::size_of::<LOGBRUSH>() as i32,
        Some((&mut lb as *mut LOGBRUSH).cast()),
    ) != 0
        && lb.lbStyle == windows::Win32::Graphics::Gdi::BS_SOLID
    {
        return is_window_bg_color(lb.lbColor.0);
    }
    false
}

unsafe fn is_edit_control(hwnd: HWND) -> bool {
    hwnd_class_eq_ascii(hwnd, b"Edit")
}

// ---------- Software Premultiplied AA RGBA Renderer (Drive Shapes, Cards, Scrollbars) ----------

unsafe fn blit_rgba_premul(hdc: HDC, rc: &RECT, w: i32, h: i32, pixels: &[u32]) -> bool {
    let Some(ab) = apis().alpha_blend else {
        return false;
    };
    if w <= 0 || h <= 0 || pixels.len() < (w * h) as usize {
        return false;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let Ok(hbmp) = CreateDIBSection(Some(hdc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
        return false;
    };
    if bits.is_null() {
        let _ = DeleteObject(hbmp.into());
        return false;
    }
    std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, (w * h) as usize);
    let mem = CreateCompatibleDC(Some(hdc));
    if mem.0.is_null() {
        let _ = DeleteObject(hbmp.into());
        return false;
    }
    let old = SelectObject(mem, hbmp.into());
    let blend = BLENDFUNCTION {
        BlendOp: 0, // AC_SRC_OVER
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: 1, // AC_SRC_ALPHA
    };
    let dst_w = (rc.right - rc.left).max(1);
    let dst_h = (rc.bottom - rc.top).max(1);
    let ok = ab(hdc, rc.left, rc.top, dst_w, dst_h, mem, 0, 0, w, h, blend) != 0;
    SelectObject(mem, old);
    let _ = DeleteDC(mem);
    let _ = DeleteObject(hbmp.into());
    ok
}

#[inline]
fn premul_bgra(r: u8, g: u8, b: u8, a: f32) -> u32 {
    let af = a.clamp(0.0, 1.0);
    let aa = (af * 255.0).round() as u32;
    let rr = (f32::from(r) * af).round() as u32;
    let gg = (f32::from(g) * af).round() as u32;
    let bb = (f32::from(b) * af).round() as u32;
    (aa << 24) | (rr << 16) | (gg << 8) | bb
}

#[inline]
fn blend_over_bgra(dst: u32, src: u32) -> u32 {
    let sa = ((src >> 24) & 0xFF) as f32 / 255.0;
    let inv = 1.0 - sa;
    let dr = ((dst >> 16) & 0xFF) as f32;
    let dg = ((dst >> 8) & 0xFF) as f32;
    let db = (dst & 0xFF) as f32;
    let da = ((dst >> 24) & 0xFF) as f32;
    let sr = ((src >> 16) & 0xFF) as f32;
    let sg = ((src >> 8) & 0xFF) as f32;
    let sb = (src & 0xFF) as f32;
    let oa = (sa * 255.0 + da * inv).clamp(0.0, 255.0) as u32;
    let or_ = (sr + dr * inv).clamp(0.0, 255.0) as u32;
    let og = (sg + dg * inv).clamp(0.0, 255.0) as u32;
    let ob = (sb + db * inv).clamp(0.0, 255.0) as u32;
    (oa << 24) | (or_ << 16) | (og << 8) | ob
}

fn sdf_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let rr = r.min(hw).min(hh).max(0.0);
    let qx = (px - cx).abs() - (hw - rr);
    let qy = (py - cy).abs() - (hh - rr);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rr
}

pub(crate) fn render_rounded_card_rgba(
    w: i32,
    h: i32,
    radius: f32,
    fill_rgb: u32,
    fill_alpha: f32,
    border_rgb: u32,
    border_alpha: f32,
) -> Vec<u32> {
    let mut out = vec![0u32; (w.max(1) * h.max(1)) as usize];
    let hw = w as f32 * 0.5 - 0.5;
    let hh = h as f32 * 0.5 - 0.5;
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let fr = ((fill_rgb >> 16) & 0xFF) as u8;
    let fg = ((fill_rgb >> 8) & 0xFF) as u8;
    let fb = (fill_rgb & 0xFF) as u8;
    let br = ((border_rgb >> 16) & 0xFF) as u8;
    let bg = ((border_rgb >> 8) & 0xFF) as u8;
    let bb = (border_rgb & 0xFF) as u8;
    for y in 0..h {
        let top_boost = 1.0 + 0.35 * (1.0 - y as f32 / h.max(1) as f32);
        for x in 0..w {
            let d = sdf_rounded_box(x as f32 + 0.5, y as f32 + 0.5, cx, cy, hw, hh, radius);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.001 {
                continue;
            }
            let mut px = premul_bgra(fr, fg, fb, fill_alpha * cov);
            if border_alpha > 0.01 {
                let ring = (1.0 - (d + 0.5).abs()).clamp(0.0, 1.0);
                if ring > 0.01 {
                    let bpx = premul_bgra(br, bg, bb, border_alpha * ring * top_boost);
                    px = blend_over_bgra(px, bpx);
                }
            }
            out[(y * w + x) as usize] = px;
        }
    }
    out
}

pub(crate) fn render_drive_bar_rgba(
    w: i32,
    h: i32,
    shape: u32,
    is_fill: bool,
    state_id: i32,
    _is_light: bool,
) -> Vec<u32> {
    let mut out = vec![0u32; (w.max(1) * h.max(1)) as usize];
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    let fill_color = |x: i32, y: i32| -> (u8, u8, u8, f32) {
        if !is_fill {
            return (0xFF, 0xFF, 0xFF, 0.11);
        }
        let tx = (x as f32 / wf).clamp(0.0, 1.0);
        let ty = 1.0 - (y as f32 / hf).clamp(0.0, 1.0);
        let lerp = |a: f32, b: f32, t: f32| (a + (b - a) * t).round().clamp(0.0, 255.0) as u8;
        match state_id {
            // Coral-red low-space bar (#FF5E6B -> #D93648)
            2 => (
                lerp(0xD9 as f32, 0xFF as f32, tx * 0.65 + ty * 0.35),
                lerp(0x36 as f32, 0x5E as f32, tx * 0.65 + ty * 0.35),
                lerp(0x48 as f32, 0x6B as f32, tx * 0.65 + ty * 0.35),
                0.94,
            ),
            // Warm amber paused/warning bar (#FFC057 -> #E08E22)
            3 => (
                lerp(0xE0 as f32, 0xFF as f32, tx * 0.65 + ty * 0.35),
                lerp(0x8E as f32, 0xC0 as f32, tx * 0.65 + ty * 0.35),
                lerp(0x22 as f32, 0x57 as f32, tx * 0.65 + ty * 0.35),
                0.92,
            ),
            // Smooth luminous ice-silver gradient (#B4C6E8 -> #EEF3FF)
            _ => (
                lerp(0xB4 as f32, 0xEE as f32, tx * 0.55 + ty * 0.45),
                lerp(0xC6 as f32, 0xF3 as f32, tx * 0.55 + ty * 0.45),
                lerp(0xE8 as f32, 0xFF as f32, tx * 0.55 + ty * 0.45),
                0.92,
            ),
        }
    };
    match shape {
        DRIVE_SEGMENTED => {
            let slot_w = (hf * 0.64).clamp(5.0, 10.0);
            let gap = 2.5f32;
            let step = slot_w + gap;
            let pad_y = (hf * 0.14).max(1.0);
            let sh = (hf - pad_y * 2.0).max(3.0);
            for y in 0..h {
                for x in 0..w {
                    let xf = x as f32 + 0.5;
                    let slot_idx = (xf / step).floor();
                    let local_x = xf - slot_idx * step;
                    if local_x > slot_w {
                        continue;
                    }
                    let d = sdf_rounded_box(
                        local_x,
                        y as f32 + 0.5,
                        slot_w * 0.5,
                        hf * 0.5,
                        slot_w * 0.5,
                        sh * 0.5,
                        2.0,
                    );
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.01 {
                        let (fr, fg, fb, alpha) = fill_color(x, y);
                        let sheen = if is_fill {
                            0.88 + 0.12 * (1.0 - (y as f32 / hf))
                        } else {
                            1.0
                        };
                        let mut px = premul_bgra(fr, fg, fb, alpha * cov * sheen);
                        if !is_fill {
                            let ring = (1.0 - (d + 0.4).abs()).clamp(0.0, 1.0);
                            if ring > 0.01 {
                                px = blend_over_bgra(px, premul_bgra(0xFF, 0xFF, 0xFF, 0.20 * ring * cov));
                            }
                        }
                        out[(y * w + x) as usize] = px;
                    }
                }
            }
        }
        DRIVE_MINIMAL => {
            let bar_h = (hf * 0.30).clamp(3.0, 5.0);
            for y in 0..h {
                for x in 0..w {
                    let d = sdf_rounded_box(
                        x as f32 + 0.5,
                        y as f32 + 0.5,
                        wf * 0.5,
                        hf * 0.5,
                        wf * 0.5 - 0.5,
                        bar_h * 0.5,
                        bar_h * 0.5,
                    );
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.01 {
                        let (fr, fg, fb, alpha) = fill_color(x, y);
                        out[(y * w + x) as usize] = premul_bgra(fr, fg, fb, alpha * cov);
                    }
                }
            }
        }
        DRIVE_ANGLED => {
            let skew = hf * 0.42;
            let pad_y = (hf * 0.12).max(1.0);
            let top = pad_y;
            let bot = hf - pad_y;
            for y in 0..h {
                let yf = y as f32 + 0.5;
                if yf < top - 0.5 || yf > bot + 0.5 {
                    continue;
                }
                let t = ((yf - top) / (bot - top).max(1.0)).clamp(0.0, 1.0);
                let shift = (1.0 - t) * skew;
                for x in 0..w {
                    let xf = x as f32 + 0.5;
                    let left = shift;
                    let right = wf - skew + shift;
                    let dx = (left - xf).max(xf - right);
                    let dy = (top - yf).max(yf - bot);
                    let d = dx.max(dy);
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.01 {
                        let (fr, fg, fb, alpha) = fill_color(x, y);
                        let mut px = premul_bgra(fr, fg, fb, alpha * cov);
                        if !is_fill && d > -1.2 {
                            px = blend_over_bgra(px, premul_bgra(0xFF, 0xFF, 0xFF, 0.24 * cov));
                        }
                        out[(y * w + x) as usize] = px;
                    }
                }
            }
        }
        _ => {
            // DRIVE_PILL (recessed glass track + luminous gradient pill with top specular rim)
            let pad_y = (hf * 0.12).max(1.0);
            let bh = (hf - pad_y * 2.0).max(4.0);
            let border_a = if is_fill { 0.34 } else { 0.22 };
            for y in 0..h {
                for x in 0..w {
                    let d = sdf_rounded_box(
                        x as f32 + 0.5,
                        y as f32 + 0.5,
                        wf * 0.5,
                        hf * 0.5,
                        wf * 0.5 - 0.5,
                        bh * 0.5,
                        bh * 0.5,
                    );
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov <= 0.01 {
                        continue;
                    }
                    let (fr, fg, fb, alpha) = fill_color(x, y);
                    let mut px = premul_bgra(fr, fg, fb, alpha * cov);
                    let ring = (1.0 - (d + 0.4).abs()).clamp(0.0, 1.0);
                    if ring > 0.01 {
                        let top_glow = 0.55 + 0.45 * (1.0 - y as f32 / hf);
                        px = blend_over_bgra(
                            px,
                            premul_bgra(0xFF, 0xFF, 0xFF, border_a * ring * top_glow),
                        );
                    }
                    out[(y * w + x) as usize] = px;
                }
            }
        }
    }
    out
}

pub(crate) fn explorer_wants_dark_text(wallpaper_is_light: bool, opacity: u32) -> bool {
    wallpaper_is_light && opacity < 70
}

pub(crate) fn adapt_explorer_text_rgb(tc_colorref: u32, want_dark_text: bool) -> (u32, u32, u32) {
    let r = tc_colorref & 0xFF;
    let g = (tc_colorref >> 8) & 0xFF;
    let b = (tc_colorref >> 16) & 0xFF;
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    // Preserve saturated/colorful accent text (e.g. hyperlinks, status warnings).
    if max_c - min_c > 32 {
        return (r, g, b);
    }
    let luma = (r + (g << 1) + b) >> 2;
    if want_dark_text && luma > 135 {
        let v = 255u32.saturating_sub(luma).clamp(16, 92);
        (v, v, v)
    } else if !want_dark_text && luma < 120 {
        let v = 255u32.saturating_sub(luma).clamp(168, 246);
        (v, v, v)
    } else {
        (r, g, b)
    }
}

pub(crate) fn adapt_explorer_colorref(tc_colorref: u32, want_dark_text: bool) -> u32 {
    let (r, g, b) = adapt_explorer_text_rgb(tc_colorref, want_dark_text);
    (r & 0xFF) | ((g & 0xFF) << 8) | ((b & 0xFF) << 16)
}

pub(crate) fn explorer_dwm_dark_mode_value(wallpaper_is_light: bool, opacity: u32) -> i32 {
    i32::from(!explorer_wants_dark_text(wallpaper_is_light, opacity))
}

unsafe fn read_apps_use_light_theme() -> bool {
    let Some(reg_get) = apis().reg_get_value_w else {
        return false;
    };
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
    let subkey = wide_z(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value = wide_z("AppsUseLightTheme");
    let mut data = 0u32;
    let mut cb = std::mem::size_of::<u32>() as u32;
    let status = reg_get(
        HKEY_CURRENT_USER,
        PCWSTR(subkey.as_ptr()),
        PCWSTR(value.as_ptr()),
        RRF_RT_REG_DWORD,
        std::ptr::null_mut(),
        (&mut data as *mut u32).cast(),
        &mut cb,
    );
    status == 0 && data != 0
}

fn explorer_veil_argb(cfg: &ExplorerCfg) -> u32 {
    if cfg.opacity == 0 {
        return 0x0000_0000;
    }
    if explorer_wants_dark_text(cfg.wallpaper_is_light, cfg.opacity) {
        let a = ((cfg.opacity + 18).min(100) * 196 / 100).clamp(44, 196);
        return (a << 24) | 0x00F0_F2F6;
    }
    let rgb = smooth_explorer_tint_rgb(cfg.adaptive_tint_rgb);
    let a = (cfg.opacity * 196 / 100).clamp(8, 196);
    (a << 24) | rgb
}

unsafe fn fill_premul_solid_rect(hdc: HDC, rc: &RECT, argb: u32) {
    let a = ((argb >> 24) & 0xFF) as f32 / 255.0;
    if a <= 0.002 {
        return;
    }
    let Some(ab) = apis().alpha_blend else {
        return;
    };
    let r = ((argb >> 16) & 0xFF) as u8;
    let g = ((argb >> 8) & 0xFF) as u8;
    let b = (argb & 0xFF) as u8;
    let px = premul_bgra(r, g, b, a);
    let dst_w = (rc.right - rc.left).max(1);
    let dst_h = (rc.bottom - rc.top).max(1);
    let blended = TLS_PAINT.with(|cell| {
        let Ok(mut st) = cell.try_borrow_mut() else {
            return false;
        };
        if st.veil_hdc == 0 || st.veil_bits == 0 {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 1,
                    biHeight: -1,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(hbmp) = CreateDIBSection(Some(hdc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                return false;
            };
            if bits.is_null() {
                let _ = DeleteObject(hbmp.into());
                return false;
            }
            let mem = CreateCompatibleDC(Some(hdc));
            if mem.0.is_null() {
                let _ = DeleteObject(hbmp.into());
                return false;
            }
            let old = SelectObject(mem, hbmp.into());
            st.veil_hdc = mem.0 as isize;
            st.veil_bmp = hbmp.0 as isize;
            st.veil_old = old.0 as isize;
            st.veil_bits = bits as usize;
        }
        *(st.veil_bits as *mut u32) = px;
        let blend = BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: 1,
        };
        ab(
            hdc,
            rc.left,
            rc.top,
            dst_w,
            dst_h,
            HDC(st.veil_hdc as *mut c_void),
            0,
            0,
            1,
            1,
            blend,
        ) != 0
    });
    if !blended {
        let _ = blit_rgba_premul(hdc, rc, 1, 1, &[px]);
    }
}

unsafe fn paint_explorer_bg_tint(hdc: HDC, rc: &RECT, cfg: &ExplorerCfg) {
    if let Some(pb) = apis().pat_blt {
        // BLACKNESS (0x00000042) sets RGB=0, A=0 for live glass composition.
        pb(hdc, rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top, 0x0000_0042);
    }
    let veil = explorer_veil_argb(cfg);
    if (veil >> 24) > 0 {
        fill_premul_solid_rect(hdc, rc, veil);
    }
}

unsafe fn set_dwm_blur_behind(hwnd: HWND, enable: bool) {
    if let Some(f) = apis().dwm_enable_blur_behind {
        let bb = DwmBlurBehind {
            dw_flags: 1, // DWM_BB_ENABLE
            f_enable: i32::from(enable),
            h_rgn_blur: 0,
            f_transition_on_maximized: 0,
        };
        let _ = f(hwnd, &bb);
    }
}

unsafe fn set_swca_disabled(hwnd: HWND) {
    if let Some(swca) = apis().swca {
        let mut pol = AccentPolicy {
            accent_state: 0,
            accent_flags: 0,
            gradient_color: 0,
            animation_id: 0,
        };
        let mut data = WcaData {
            attrib: 19,
            pv_data: (&mut pol as *mut AccentPolicy).cast(),
            cb_data: std::mem::size_of::<AccentPolicy>(),
        };
        let _ = swca(hwnd, &mut data);
    }
}

// ---------- DWM & Composition Backdrop Application ----------

unsafe fn apply_explorer_window_backdrop(hwnd: HWND, cfg: &ExplorerCfg) {
    let a = apis();
    let Some(dwm_ext) = a.dwm_extend else {
        return;
    };
    let Some(dwm_attr) = a.dwm_set_attr else {
        return;
    };
    if !cfg.enabled || cfg.shutdown {
        set_swca_disabled(hwnd);
        set_dwm_blur_behind(hwnd, false);
        let zero = Margins {
            cx_left: 0,
            cx_right: 0,
            cy_top: 0,
            cy_bottom: 0,
        };
        let _ = dwm_ext(hwnd, &zero);
        let auto_bt: i32 = 0; // DWMSBT_AUTO
        let _ = dwm_attr(hwnd, 38, (&auto_bt as *const i32).cast(), 4);
        let def_border: u32 = 0xFFFF_FFFF; // DWMWA_COLOR_DEFAULT
        let _ = dwm_attr(hwnd, 34, (&def_border as *const u32).cast(), 4);
        let def_corner: i32 = 0; // DWMWCP_DEFAULT
        let _ = dwm_attr(hwnd, 33, (&def_corner as *const i32).cast(), 4);
        let sys_dark: i32 = i32::from(!read_apps_use_light_theme());
        let _ = dwm_attr(hwnd, 20, (&sys_dark as *const i32).cast(), 4);
        return;
    }
    // Always clear legacy SWCA first: on Win11 Build 26300 SWCA ignores alpha on CabinetWClass
    // and blocks both DWMSBT_TRANSIENTWINDOW blur and DwmEnableBlurBehindWindow transparency.
    set_swca_disabled(hwnd);
    let full = Margins {
        cx_left: -1,
        cx_right: -1,
        cy_top: -1,
        cy_bottom: -1,
    };
    let _ = dwm_ext(hwnd, &full);
    let corner_pref: i32 = if cfg.corner_radius <= 3 { 1 } else { 2 }; // DONOTROUND / ROUND
    let _ = dwm_attr(hwnd, 33, (&corner_pref as *const i32).cast(), 4);

    let want_dark_text = explorer_wants_dark_text(cfg.wallpaper_is_light, cfg.opacity);
    let dark_mode: i32 = explorer_dwm_dark_mode_value(cfg.wallpaper_is_light, cfg.opacity);
    let _ = dwm_attr(hwnd, 20, (&dark_mode as *const i32).cast(), 4);

    let border_abgr: u32 = if want_dark_text {
        0x00C4_C0BC
    } else {
        0x004A_4642
    };
    let _ = dwm_attr(hwnd, 34, (&border_abgr as *const u32).cast(), 4);

    // Crystal mode: DWMSBT_NONE + DwmEnableBlurBehindWindow lets both live wallpaper and our
    // Z-order-synced GaussianBlur backdrop window shine cleanly through CabinetWClass.
    let bt: i32 = 1;
    let _ = dwm_attr(hwnd, 38, (&bt as *const i32).cast(), 4);
    set_dwm_blur_behind(hwnd, true);
}

unsafe fn enumerate_explorer_windows() -> Vec<HWND> {
    struct Ctx {
        own_pid: u32,
        out: Vec<HWND>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> windows::core::BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == ctx.own_pid && IsWindowVisible(hwnd).as_bool() && hwnd_class_eq_ascii(hwnd, b"CabinetWClass") {
            ctx.out.push(hwnd);
        }
        true.into()
    }
    let mut ctx = Ctx {
        own_pid: GetCurrentProcessId(),
        out: Vec::new(),
    };
    let _ = EnumWindows(Some(cb), LPARAM((&mut ctx as *mut Ctx) as isize));
    ctx.out
}

unsafe fn apply_all_open_explorer_windows(cfg: &ExplorerCfg, redraw_erase: bool) -> u32 {
    let wnds = enumerate_explorer_windows();
    let mut count = 0u32;
    for hwnd in wnds {
        if IsWindow(Some(hwnd)).as_bool() {
            apply_explorer_window_backdrop(hwnd, cfg);
            if redraw_erase {
                let _ = RedrawWindow(
                    Some(hwnd),
                    None,
                    None,
                    RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
                );
            }
            count += 1;
        }
    }
    count
}

// ---------- Hook Callback Implementations ----------

unsafe extern "system" fn hook_dwm_extend(hwnd: HWND, margins: *const Margins) -> HRESULT {
    let orig = ORIG_DWM_EXTEND.load(Ordering::Acquire);
    if orig == 0 {
        return S_OK;
    }
    let orig_fn: DwmExtendFn = std::mem::transmute(orig);
    if EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed)
        && !hwnd.0.is_null()
        && hwnd_class_eq_ascii(hwnd, b"CabinetWClass")
    {
        ensure_cabinet_styled(hwnd);
        let full = Margins {
            cx_left: -1,
            cx_right: -1,
            cy_top: -1,
            cy_bottom: -1,
        };
        return orig_fn(hwnd, &full);
    }
    orig_fn(hwnd, margins)
}

unsafe extern "system" fn hook_dwm_set_attr(
    hwnd: HWND,
    attr: u32,
    pv: *const c_void,
    cb: u32,
) -> HRESULT {
    let orig = ORIG_DWM_SET_ATTR.load(Ordering::Acquire);
    if orig == 0 {
        return S_OK;
    }
    let orig_fn: DwmSetAttrFn = std::mem::transmute(orig);
    if EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed)
        && !hwnd.0.is_null()
        && hwnd_class_eq_ascii(hwnd, b"CabinetWClass")
    {
        let cfg = current_cfg();
        if cfg.enabled && !cfg.shutdown {
            ensure_cabinet_styled(hwnd);
            if attr == 20 {
                // DWMWA_USE_IMMERSIVE_DARK_MODE -> keep caption glyphs matched to active glass polarity.
                let dark_mode: i32 =
                    explorer_dwm_dark_mode_value(cfg.wallpaper_is_light, cfg.opacity);
                return orig_fn(hwnd, attr, (&dark_mode as *const i32).cast(), 4);
            }
            if attr == 35 {
                // Suppress opaque inactive DWMWA_CAPTION_COLOR writes on CabinetWClass.
                return S_OK;
            }
            if attr == 38 {
                // DWMWA_SYSTEMBACKDROP_TYPE -> enforce Crystal DWMSBT_NONE + blur-behind.
                let bt: i32 = 1;
                let hr = orig_fn(hwnd, attr, (&bt as *const i32).cast(), 4);
                set_dwm_blur_behind(hwnd, true);
                return hr;
            }
        }
    }
    orig_fn(hwnd, attr, pv, cb)
}

unsafe extern "system" fn hook_begin_paint(hwnd: HWND, ps: *mut PaintStruct) -> HDC {
    let orig = ORIG_BEGIN_PAINT.load(Ordering::Acquire);
    if orig == 0 {
        return HDC(std::ptr::null_mut());
    }
    let orig_fn: BeginPaintFn = std::mem::transmute(orig);
    let is_exp = EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed) && is_explorer_part_hwnd(hwnd);
    if is_exp {
        ensure_cabinet_styled(hwnd);
        TLS_PAINT.with(|cell| {
            if let Ok(mut st) = cell.try_borrow_mut() {
                if st.paint_stack.len() < 32 {
                    st.paint_stack.push((hwnd.0 as isize, true));
                }
            }
        });
    }
    let hdc = orig_fn(hwnd, ps);
    if hdc.0.is_null() && is_exp {
        TLS_PAINT.with(|cell| {
            if let Ok(mut st) = cell.try_borrow_mut() {
                st.paint_stack.pop();
            }
        });
    }
    hdc
}

unsafe extern "system" fn hook_end_paint(hwnd: HWND, ps: *const PaintStruct) -> i32 {
    let orig = ORIG_END_PAINT.load(Ordering::Acquire);
    if orig == 0 {
        return 0;
    }
    let orig_fn: EndPaintFn = std::mem::transmute(orig);
    TLS_PAINT.with(|cell| {
        if let Ok(mut st) = cell.try_borrow_mut() {
            if let Some(pos) = st
                .paint_stack
                .iter()
                .rposition(|&(h, _)| h == hwnd.0 as isize)
            {
                st.paint_stack.remove(pos);
            }
        }
    });
    orig_fn(hwnd, ps)
}

unsafe extern "system" fn hook_create_compat_dc(hdc: HDC) -> HDC {
    let orig = ORIG_CREATE_COMPAT_DC.load(Ordering::Acquire);
    if orig == 0 {
        return HDC(std::ptr::null_mut());
    }
    let orig_fn: CreateCompatDcFn = std::mem::transmute(orig);
    let mem = orig_fn(hdc);
    if !mem.0.is_null() && EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed) {
        // Track compatible DCs ONLY while inside BeginPaint..EndPaint so offscreen drag
        // images (IDragSourceHelper / SHCreateDragImage) never have their alpha zeroed (issue #91.7).
        let top = TLS_PAINT.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|st| st.paint_stack.last().copied())
        });
        if let Some((hwnd_raw, is_exp)) = top {
            if is_exp {
                TLS_PAINT.with(|cell| {
                    if let Ok(mut st) = cell.try_borrow_mut() {
                        if st.mem_dcs.len() < 256 {
                            st.mem_dcs.insert(mem.0 as isize, (hwnd_raw, true));
                        }
                    }
                });
            }
        }
    }
    mem
}

unsafe extern "system" fn hook_delete_dc(hdc: HDC) -> i32 {
    let orig = ORIG_DELETE_DC.load(Ordering::Acquire);
    if orig == 0 {
        return 0;
    }
    let orig_fn: DeleteDcFn = std::mem::transmute(orig);
    if !hdc.0.is_null() {
        TLS_PAINT.with(|cell| {
            if let Ok(mut st) = cell.try_borrow_mut() {
                let _ = st.mem_dcs.remove(&(hdc.0 as isize));
            }
        });
    }
    orig_fn(hdc)
}

unsafe extern "system" fn hook_fill_rect(hdc: HDC, rc: *const RECT, hbr: HBRUSH) -> i32 {
    let orig = ORIG_FILL_RECT.load(Ordering::Acquire);
    if orig == 0 {
        return 0;
    }
    let orig_fn: FillRectFn = std::mem::transmute(orig);
    if EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed) && !rc.is_null() {
        if let Some(hwnd) = get_explorer_dc_wnd(hdc) {
            if !is_edit_control(hwnd) && is_window_bg_brush(hdc, hbr) {
                let cfg = current_cfg();
                if crate::diag_logging_enabled() && consume_cas_budget(&BG_CLEAR_LOG_BUDGET) {
                    let cls = get_window_class(hwnd);
                    diag_explorer_log(&format!(
                        "BgClear FillRect cls='{cls}' rect={}x{}",
                        (*rc).right - (*rc).left,
                        (*rc).bottom - (*rc).top
                    ));
                }
                paint_explorer_bg_tint(hdc, &*rc, &cfg);
                return 1;
            }
        }
    }
    orig_fn(hdc, rc, hbr)
}

unsafe extern "system" fn hook_pat_blt(
    hdc: HDC,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    rop: u32,
) -> i32 {
    let orig = ORIG_PAT_BLT.load(Ordering::Acquire);
    if orig == 0 {
        return 0;
    }
    let orig_fn: PatBltFn = std::mem::transmute(orig);
    // PATCOPY = 0x00F00021
    if rop == 0x00F0_0021 && EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed) {
        if let Some(hwnd) = get_explorer_dc_wnd(hdc) {
            if !is_edit_control(hwnd) {
                let cur_brush = GetCurrentObject(hdc, OBJ_BRUSH);
                if !cur_brush.0.is_null() && is_window_bg_brush(hdc, HBRUSH(cur_brush.0)) {
                    let rc = RECT {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    };
                    let cfg = current_cfg();
                    if crate::diag_logging_enabled() && consume_cas_budget(&BG_CLEAR_LOG_BUDGET) {
                        let cls = get_window_class(hwnd);
                        diag_explorer_log(&format!(
                            "BgClear PatBlt cls='{cls}' rect={w}x{h}"
                        ));
                    }
                    paint_explorer_bg_tint(hdc, &rc, &cfg);
                    return 1;
                }
            }
        }
    }
    orig_fn(hdc, x, y, w, h, rop)
}

unsafe extern "system" fn hook_ext_text_out(
    hdc: HDC,
    x: i32,
    y: i32,
    options: u32,
    lprect: *const RECT,
    lp_str: *const u16,
    c: u32,
    lp_dx: *const i32,
) -> i32 {
    let orig = ORIG_EXT_TEXT_OUT.load(Ordering::Acquire);
    if orig == 0 {
        return 0;
    }
    let orig_fn: ExtTextOutWFn = std::mem::transmute(orig);
    if EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed) && (lp_str.is_null() || c == 0) {
        if (options & 2) != 0 && !lprect.is_null() {
            if let Some(hwnd) = get_explorer_dc_wnd(hdc) {
                if !is_edit_control(hwnd) {
                    if let Some(gbk) = apis().get_bk_color {
                        if is_window_bg_color(gbk(hdc)) {
                            paint_explorer_bg_tint(hdc, &*lprect, &current_cfg());
                            return 1;
                        }
                    }
                }
            }
        }
        return orig_fn(hdc, x, y, options, lprect, lp_str, c, lp_dx);
    }
    if !EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed) {
        return orig_fn(hdc, x, y, options, lprect, lp_str, c, lp_dx);
    }
    let already_in = TLS_PAINT.with(|cell| {
        let Ok(mut st) = cell.try_borrow_mut() else {
            return true;
        };
        if st.in_text_hook {
            true
        } else {
            st.in_text_hook = true;
            false
        }
    });
    if already_in {
        return orig_fn(hdc, x, y, options, lprect, lp_str, c, lp_dx);
    }
    struct TextHookGuard;
    impl Drop for TextHookGuard {
        fn drop(&mut self) {
            TLS_PAINT.with(|cell| {
                if let Ok(mut st) = cell.try_borrow_mut() {
                    st.in_text_hook = false;
                }
            });
        }
    }
    let _reentry = TextHookGuard;

    let Some(hwnd) = get_explorer_dc_wnd(hdc) else {
        return orig_fn(hdc, x, y, options, lprect, lp_str, c, lp_dx);
    };
    if is_edit_control(hwnd) {
        return orig_fn(hdc, x, y, options, lprect, lp_str, c, lp_dx);
    }
    let cfg = current_cfg();
    let is_glyph_index = (options & 0x0010) != 0;
    let a = apis();

    // Render crisp alpha-preserving text via BeginBufferedPaint white-mask luminance pass!
    let mut rendered = false;
    let mut res = 1;
    if let (
        Some(begin_bp),
        Some(end_bp),
        Some(get_bits),
        Some(get_ext),
        Some(get_tc),
        Some(set_tc),
        Some(set_bm),
        Some(get_ta),
        Some(set_ta),
    ) = (
        a.begin_buf_paint,
        a.end_buf_paint,
        a.get_buf_bits,
        a.get_text_extent,
        a.get_text_color,
        a.set_text_color,
        a.set_bk_mode,
        a.get_text_align,
        a.set_text_align,
    ) {
        let ta = get_ta(hdc);
        // Skip TA_UPDATECP (1) and empty opaque rects.
        if (ta & 1) == 0 && (options & 2 == 0 || (!lprect.is_null() && !IsRectEmpty(lprect).as_bool()))
        {
            if (options & 2) != 0 && !lprect.is_null() {
                if let Some(gbk) = a.get_bk_color {
                    if is_window_bg_color(gbk(hdc)) {
                        paint_explorer_bg_tint(hdc, &*lprect, &cfg);
                    }
                }
            }
            let mut sz = SIZE::default();
            let tr = if !lprect.is_null() && (options & 4) != 0 {
                *lprect
            } else if !is_glyph_index && get_ext(hdc, lp_str, c.min(512) as i32, &mut sz) != 0 {
                let left = match ta & 6 {
                    2 => x - sz.cx - 4,        // TA_RIGHT
                    6 => x - sz.cx / 2 - 4,    // TA_CENTER
                    _ => x - 2,                // TA_LEFT
                };
                let right = match ta & 6 {
                    2 => x + 4,
                    6 => x + sz.cx / 2 + 4,
                    _ => x + sz.cx + 4,
                };
                let (top, bottom) = match ta & 24 {
                    8 => (y - sz.cy - 4, y + 4),     // TA_BOTTOM
                    24 => (y - sz.cy - 2, y + sz.cy / 2 + 4), // TA_BASELINE
                    _ => (y - 2, y + sz.cy + 4),     // TA_TOP
                };
                RECT {
                    left,
                    top,
                    right,
                    bottom,
                }
            } else {
                RECT::default()
            };
            let tr = clip_and_clamp_text_rect(hdc, tr, 2048, 256);
            if tr.right > tr.left && tr.bottom > tr.top {
                let blend = BLENDFUNCTION {
                    BlendOp: 0,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: 1,
                };
                let bp = BpPaintParams {
                    cb_size: std::mem::size_of::<BpPaintParams>() as u32,
                    dw_flags: 0x0001 | 0x0004, // BPPF_ERASE | BPPF_NOCLIP
                    prc_exclude: std::ptr::null(),
                    p_blend: &blend,
                };
                let mut mem_dc = HDC::default();
                let hpb = begin_bp(hdc, &tr, 2 /* BPBF_TOPDOWNDIB */, &bp, &mut mem_dc);
                if hpb != 0 && !mem_dc.0.is_null() {
                    let prev_f = SelectObject(mem_dc, GetCurrentObject(hdc, OBJ_FONT));
                    set_ta(mem_dc, ta);
                    set_bm(mem_dc, 1 /* TRANSPARENT */);
                    set_tc(mem_dc, 0x00FF_FFFF);
                    res = orig_fn(mem_dc, x, y, options & !2u32, lprect, lp_str, c, lp_dx);
                    SelectObject(mem_dc, prev_f);

                    let mut px_ptr: *mut RGBQUAD = std::ptr::null_mut();
                    let mut stride = 0i32;
                    if get_bits(hpb, &mut px_ptr, &mut stride).is_ok() && !px_ptr.is_null() {
                        let tc = get_tc(hdc);
                        let want_dark_text =
                            explorer_wants_dark_text(cfg.wallpaper_is_light, cfg.opacity);
                        let (tr_c, tg_c, tb_c) = adapt_explorer_text_rgb(tc, want_dark_text);
                        let h_px = (tr.bottom - tr.top).max(0);
                        let w_px = (tr.right - tr.left).max(0);
                        for row in 0..h_px {
                            let row_p = px_ptr.add((row * stride) as usize);
                            for col in 0..w_px {
                                let p = &mut *row_p.add(col as usize);
                                let luma = ((u32::from(p.rgbRed)
                                    + (u32::from(p.rgbGreen) << 1)
                                    + u32::from(p.rgbBlue))
                                    >> 2)
                                    .min(255);
                                if luma == 0 {
                                    continue;
                                }
                                let alpha = u32::from(gamma_lut()[luma as usize]);
                                p.rgbRed = ((tr_c * alpha + 127) / 255) as u8;
                                p.rgbGreen = ((tg_c * alpha + 127) / 255) as u8;
                                p.rgbBlue = ((tb_c * alpha + 127) / 255) as u8;
                                p.rgbReserved = alpha as u8;
                            }
                        }
                        let _ = end_bp(hpb, 1);
                        rendered = true;
                    } else {
                        let _ = end_bp(hpb, 0);
                    }
                }
            }
        }
    }
    if !rendered {
        res = orig_fn(hdc, x, y, options, lprect, lp_str, c, lp_dx);
    }
    res
}

const DTT_TEXTCOLOR: u32 = 0x0001;
const DTT_BORDERCOLOR: u32 = 0x0002;
const DTT_SHADOWCOLOR: u32 = 0x0004;
const DTT_SHADOWTYPE: u32 = 0x0008;
const DTT_COLORPROP: u32 = 0x0080;
const DTT_STATEID: u32 = 0x0100;
const DTT_CALCRECT: u32 = 0x0200;
const DTT_GLOWSIZE: u32 = 0x0800;
const DTT_COMPOSITED: u32 = 0x2000;

#[inline]
pub(crate) fn dtt_is_calcrect(dw_text_flags: u32, dtt_flags: u32) -> bool {
    (dw_text_flags & 0x0400) != 0 || (dtt_flags & DTT_CALCRECT) != 0
}

#[inline]
pub(crate) fn dtt_white_mask_flags(dtt_flags: u32) -> u32 {
    (dtt_flags
        & !(DTT_BORDERCOLOR
            | DTT_SHADOWCOLOR
            | DTT_SHADOWTYPE
            | DTT_COLORPROP
            | DTT_GLOWSIZE
            | DTT_COMPOSITED))
        | DTT_TEXTCOLOR
}

#[inline]
fn is_in_text_hook() -> bool {
    TLS_PAINT.with(|cell| cell.try_borrow().map_or(true, |st| st.in_text_hook))
}

unsafe extern "system" fn hook_draw_theme_text_ex(
    h_theme: isize,
    hdc: HDC,
    part_id: i32,
    state_id: i32,
    psz_text: PCWSTR,
    cch_text: i32,
    dw_text_flags: u32,
    p_rect: *mut RECT,
    p_options: *const DttOpts,
) -> HRESULT {
    let orig = ORIG_DRAW_THEME_TEXT_EX.load(Ordering::Acquire);
    if orig == 0 {
        return S_OK;
    }
    let orig_fn: DrawThemeTextExFn = std::mem::transmute(orig);
    let p_opts_flags = if !p_options.is_null() {
        (*p_options).dw_flags
    } else {
        0
    };
    if !EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed)
        || is_in_text_hook()
        || psz_text.0.is_null()
        || cch_text == 0
        || p_rect.is_null()
        || dtt_is_calcrect(dw_text_flags, p_opts_flags)
    {
        return orig_fn(
            h_theme,
            hdc,
            part_id,
            state_id,
            psz_text,
            cch_text,
            dw_text_flags,
            p_rect,
            p_options,
        );
    }
    let Some(hwnd) = get_explorer_dc_wnd(hdc) else {
        return orig_fn(
            h_theme,
            hdc,
            part_id,
            state_id,
            psz_text,
            cch_text,
            dw_text_flags,
            p_rect,
            p_options,
        );
    };
    if is_edit_control(hwnd) {
        return orig_fn(
            h_theme,
            hdc,
            part_id,
            state_id,
            psz_text,
            cch_text,
            dw_text_flags,
            p_rect,
            p_options,
        );
    }
    let mut opts = DttOpts {
        dw_size: std::mem::size_of::<DttOpts>() as u32,
        ..Default::default()
    };
    if !p_options.is_null() {
        let copy_len = ((*p_options).dw_size as usize).min(std::mem::size_of::<DttOpts>());
        if copy_len > 0 {
            std::ptr::copy_nonoverlapping(
                p_options.cast::<u8>(),
                (&mut opts as *mut DttOpts).cast::<u8>(),
                copy_len,
            );
        }
        opts.dw_size = std::mem::size_of::<DttOpts>() as u32;
    }
    let a = apis();
    let src_cr = if (opts.dw_flags & DTT_TEXTCOLOR) != 0 {
        opts.cr_text
    } else {
        let eff_state = if (opts.dw_flags & DTT_STATEID) != 0 {
            opts.i_state_id
        } else {
            state_id
        };
        let eff_prop = if (opts.dw_flags & DTT_COLORPROP) != 0 {
            opts.i_color_prop_id
        } else {
            3803 // TMT_TEXTCOLOR
        };
        let mut c = 0u32;
        if let Some(get_tc_theme) = a.get_theme_color {
            if get_tc_theme(h_theme, part_id, eff_state, eff_prop, &mut c).is_ok() {
                c
            } else {
                a.get_text_color.map_or(0x00FF_FFFF, |f| f(hdc))
            }
        } else {
            a.get_text_color.map_or(0x00FF_FFFF, |f| f(hdc))
        }
    };
    let cfg = current_cfg();
    let want_dark_text = explorer_wants_dark_text(cfg.wallpaper_is_light, cfg.opacity);
    let rgb = adapt_explorer_text_rgb(src_cr, want_dark_text);
    let mut white_opts = opts;
    white_opts.dw_flags = dtt_white_mask_flags(opts.dw_flags);
    white_opts.cr_text = 0x00FF_FFFF;
    if render_draw_text_composited_rgb(hdc, p_rect, dw_text_flags, rgb, |mem_dc, rc, fmt| {
        let mut wo = white_opts;
        if (fmt & 0x0400) != 0 {
            wo.dw_flags |= DTT_CALCRECT;
        }
        let _ = orig_fn(
            h_theme,
            mem_dc,
            part_id,
            state_id,
            psz_text,
            cch_text,
            fmt,
            rc,
            &wo,
        );
        1
    })
    .is_some()
    {
        return S_OK;
    }
    opts.dw_flags = (opts.dw_flags & !DTT_COLORPROP) | DTT_TEXTCOLOR | DTT_COMPOSITED;
    opts.cr_text = adapt_explorer_colorref(src_cr, want_dark_text);
    orig_fn(
        h_theme,
        hdc,
        part_id,
        state_id,
        psz_text,
        cch_text,
        dw_text_flags,
        p_rect,
        &opts,
    )
}

unsafe extern "system" fn hook_draw_theme_text(
    h_theme: isize,
    hdc: HDC,
    part_id: i32,
    state_id: i32,
    psz_text: PCWSTR,
    cch_text: i32,
    dw_text_flags: u32,
    dw_text_flags2: u32,
    p_rect: *const RECT,
) -> HRESULT {
    let orig = ORIG_DRAW_THEME_TEXT.load(Ordering::Acquire);
    if orig == 0 {
        return S_OK;
    }
    let orig_fn: DrawThemeTextFn = std::mem::transmute(orig);
    if !EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed)
        || is_in_text_hook()
        || psz_text.0.is_null()
        || cch_text == 0
        || p_rect.is_null()
        || (dw_text_flags & 0x0400) != 0
    {
        return orig_fn(
            h_theme,
            hdc,
            part_id,
            state_id,
            psz_text,
            cch_text,
            dw_text_flags,
            dw_text_flags2,
            p_rect,
        );
    }
    let Some(hwnd) = get_explorer_dc_wnd(hdc) else {
        return orig_fn(
            h_theme,
            hdc,
            part_id,
            state_id,
            psz_text,
            cch_text,
            dw_text_flags,
            dw_text_flags2,
            p_rect,
        );
    };
    if is_edit_control(hwnd) {
        return orig_fn(
            h_theme,
            hdc,
            part_id,
            state_id,
            psz_text,
            cch_text,
            dw_text_flags,
            dw_text_flags2,
            p_rect,
        );
    }
    let a = apis();
    let mut c = 0u32;
    let src_cr = if let Some(get_tc_theme) = a.get_theme_color {
        if get_tc_theme(h_theme, part_id, state_id, 3803, &mut c).is_ok() {
            c
        } else {
            a.get_text_color.map_or(0x00FF_FFFF, |f| f(hdc))
        }
    } else {
        a.get_text_color.map_or(0x00FF_FFFF, |f| f(hdc))
    };
    let cfg = current_cfg();
    let want_dark_text = explorer_wants_dark_text(cfg.wallpaper_is_light, cfg.opacity);
    let rgb = adapt_explorer_text_rgb(src_cr, want_dark_text);
    let orig_ex = ORIG_DRAW_THEME_TEXT_EX.load(Ordering::Acquire);
    if orig_ex != 0 {
        let orig_ex_fn: DrawThemeTextExFn = std::mem::transmute(orig_ex);
        let mut rc = *p_rect;
        let white_opts = DttOpts {
            dw_size: std::mem::size_of::<DttOpts>() as u32,
            dw_flags: DTT_TEXTCOLOR,
            cr_text: 0x00FF_FFFF,
            ..Default::default()
        };
        if render_draw_text_composited_rgb(hdc, &mut rc, dw_text_flags, rgb, |mem_dc, drc, fmt| {
            let mut wo = white_opts;
            if (fmt & 0x0400) != 0 {
                wo.dw_flags |= DTT_CALCRECT;
            }
            let _ = orig_ex_fn(
                h_theme,
                mem_dc,
                part_id,
                state_id,
                psz_text,
                cch_text,
                fmt,
                drc,
                &wo,
            );
            1
        })
        .is_some()
        {
            return S_OK;
        }
        let mut rc_fb = *p_rect;
        let opts = DttOpts {
            dw_size: std::mem::size_of::<DttOpts>() as u32,
            dw_flags: DTT_TEXTCOLOR | DTT_COMPOSITED,
            cr_text: adapt_explorer_colorref(src_cr, want_dark_text),
            ..Default::default()
        };
        let hr = orig_ex_fn(
            h_theme,
            hdc,
            part_id,
            state_id,
            psz_text,
            cch_text,
            dw_text_flags,
            &mut rc_fb,
            &opts,
        );
        if hr.is_ok() {
            return hr;
        }
    }
    orig_fn(
        h_theme,
        hdc,
        part_id,
        state_id,
        psz_text,
        cch_text,
        dw_text_flags,
        dw_text_flags2,
        p_rect,
    )
}

unsafe fn clip_and_clamp_text_rect(hdc: HDC, mut tr: RECT, max_w: i32, max_h: i32) -> RECT {
    let mut clip = RECT::default();
    let reg = GetClipBox(hdc, &mut clip);
    if reg.0 > 1 && clip.right > clip.left && clip.bottom > clip.top {
        tr.left = tr.left.max(clip.left);
        tr.top = tr.top.max(clip.top);
        tr.right = tr.right.min(clip.right);
        tr.bottom = tr.bottom.min(clip.bottom);
    }
    if tr.right - tr.left > max_w {
        tr.right = tr.left + max_w;
    }
    if tr.bottom - tr.top > max_h {
        tr.bottom = tr.top + max_h;
    }
    tr
}

unsafe fn render_draw_text_composited(
    hdc: HDC,
    lprc: *mut RECT,
    format: u32,
    want_dark_text: bool,
    draw_fn: impl Fn(HDC, *mut RECT, u32) -> i32,
) -> Option<i32> {
    let get_tc = apis().get_text_color?;
    let rgb = adapt_explorer_text_rgb(get_tc(hdc), want_dark_text);
    render_draw_text_composited_rgb(hdc, lprc, format, rgb, draw_fn)
}

unsafe fn render_draw_text_composited_rgb(
    hdc: HDC,
    lprc: *mut RECT,
    format: u32,
    rgb: (u32, u32, u32),
    draw_fn: impl Fn(HDC, *mut RECT, u32) -> i32,
) -> Option<i32> {
    if lprc.is_null() || (format & 0x0400) != 0 {
        return None;
    }
    let already_in = TLS_PAINT.with(|cell| {
        let Ok(mut st) = cell.try_borrow_mut() else {
            return true;
        };
        if st.in_text_hook {
            true
        } else {
            st.in_text_hook = true;
            false
        }
    });
    if already_in {
        return None;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            TLS_PAINT.with(|cell| {
                if let Ok(mut st) = cell.try_borrow_mut() {
                    st.in_text_hook = false;
                }
            });
        }
    }
    let _g = Guard;
    let a = apis();
    let (Some(begin_bp), Some(end_bp), Some(get_bits), Some(set_tc), Some(set_bm)) = (
        a.begin_buf_paint,
        a.end_buf_paint,
        a.get_buf_bits,
        a.set_text_color,
        a.set_bk_mode,
    ) else {
        return None;
    };
    let mut tr = *lprc;
    let empty_tr = tr.right <= tr.left || tr.bottom <= tr.top;
    let no_clip = (format & 0x0100) != 0; // DT_NOCLIP
    if empty_tr || no_clip {
        let mut calc = *lprc;
        let _ = draw_fn(hdc, &mut calc, format | 0x0400);
        if calc.right > calc.left && calc.bottom > calc.top {
            let inf = RECT {
                left: calc.left - 2,
                top: calc.top - 2,
                right: calc.right + 2,
                bottom: calc.bottom + 2,
            };
            if empty_tr {
                tr = inf;
            } else {
                tr = RECT {
                    left: tr.left.min(inf.left),
                    top: tr.top.min(inf.top),
                    right: tr.right.max(inf.right),
                    bottom: tr.bottom.max(inf.bottom),
                };
            }
        }
    }
    tr = clip_and_clamp_text_rect(hdc, tr, 2048, 512);
    let w_px = tr.right - tr.left;
    let h_px = tr.bottom - tr.top;
    if w_px <= 0 || h_px <= 0 {
        return None;
    }
    let blend = BLENDFUNCTION {
        BlendOp: 0,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: 1,
    };
    let bp = BpPaintParams {
        cb_size: std::mem::size_of::<BpPaintParams>() as u32,
        dw_flags: 0x0001 | 0x0004, // BPPF_ERASE | BPPF_NOCLIP
        prc_exclude: std::ptr::null(),
        p_blend: &blend,
    };
    let mut mem_dc = HDC::default();
    let hpb = begin_bp(hdc, &tr, 2 /* BPBF_TOPDOWNDIB */, &bp, &mut mem_dc);
    if hpb == 0 || mem_dc.0.is_null() {
        return None;
    }
    let prev_f = SelectObject(mem_dc, GetCurrentObject(hdc, OBJ_FONT));
    set_bm(mem_dc, 1 /* TRANSPARENT */);
    set_tc(mem_dc, 0x00FF_FFFF);
    let mut draw_rc = *lprc;
    let res = draw_fn(mem_dc, &mut draw_rc, format);
    SelectObject(mem_dc, prev_f);

    let mut px_ptr: *mut RGBQUAD = std::ptr::null_mut();
    let mut stride = 0i32;
    if get_bits(hpb, &mut px_ptr, &mut stride).is_ok() && !px_ptr.is_null() {
        let (tr_c, tg_c, tb_c) = rgb;
        for row in 0..h_px {
            let row_p = px_ptr.add((row * stride) as usize);
            for col in 0..w_px {
                let p = &mut *row_p.add(col as usize);
                let luma = ((u32::from(p.rgbRed)
                    + (u32::from(p.rgbGreen) << 1)
                    + u32::from(p.rgbBlue))
                    >> 2)
                    .min(255);
                if luma == 0 {
                    continue;
                }
                let alpha = u32::from(gamma_lut()[luma as usize]);
                p.rgbRed = ((tr_c * alpha + 127) / 255) as u8;
                p.rgbGreen = ((tg_c * alpha + 127) / 255) as u8;
                p.rgbBlue = ((tb_c * alpha + 127) / 255) as u8;
                p.rgbReserved = alpha as u8;
            }
        }
        let _ = end_bp(hpb, 1);
        Some(res)
    } else {
        let _ = end_bp(hpb, 0);
        None
    }
}

unsafe extern "system" fn hook_draw_text_w(
    hdc: HDC,
    lpch_text: *const u16,
    cch_text: i32,
    lprc: *mut RECT,
    format: u32,
) -> i32 {
    let orig = ORIG_DRAW_TEXT_W.load(Ordering::Acquire);
    if orig == 0 {
        return 0;
    }
    let orig_fn: DrawTextWFn = std::mem::transmute(orig);
    if !EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed)
        || is_in_text_hook()
        || lpch_text.is_null()
        || cch_text == 0
        || (format & 0x0400) != 0
    {
        return orig_fn(hdc, lpch_text, cch_text, lprc, format);
    }
    let Some(hwnd) = get_explorer_dc_wnd(hdc) else {
        return orig_fn(hdc, lpch_text, cch_text, lprc, format);
    };
    if is_edit_control(hwnd) {
        return orig_fn(hdc, lpch_text, cch_text, lprc, format);
    }
    let cfg = current_cfg();
    let want_dark_text = explorer_wants_dark_text(cfg.wallpaper_is_light, cfg.opacity);
    if let Some(res) = render_draw_text_composited(hdc, lprc, format, want_dark_text, |dc, rc, fmt| {
        orig_fn(dc, lpch_text, cch_text, rc, fmt)
    }) {
        return res;
    }
    let a = apis();
    if let (Some(get_tc), Some(set_tc)) = (a.get_text_color, a.set_text_color) {
        let prev = get_tc(hdc);
        let adapted = adapt_explorer_colorref(prev, want_dark_text);
        if adapted != prev {
            set_tc(hdc, adapted);
            let res = orig_fn(hdc, lpch_text, cch_text, lprc, format);
            set_tc(hdc, prev);
            return res;
        }
    }
    orig_fn(hdc, lpch_text, cch_text, lprc, format)
}

unsafe extern "system" fn hook_draw_text_ex_w(
    hdc: HDC,
    lpch_text: *mut u16,
    cch_text: i32,
    lprc: *mut RECT,
    format: u32,
    lpdtp: *const c_void,
) -> i32 {
    let orig = ORIG_DRAW_TEXT_EX_W.load(Ordering::Acquire);
    if orig == 0 {
        return 0;
    }
    let orig_fn: DrawTextExWFn = std::mem::transmute(orig);
    if !EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed)
        || is_in_text_hook()
        || lpch_text.is_null()
        || cch_text == 0
        || (format & 0x0400) != 0
    {
        return orig_fn(hdc, lpch_text, cch_text, lprc, format, lpdtp);
    }
    let Some(hwnd) = get_explorer_dc_wnd(hdc) else {
        return orig_fn(hdc, lpch_text, cch_text, lprc, format, lpdtp);
    };
    if is_edit_control(hwnd) {
        return orig_fn(hdc, lpch_text, cch_text, lprc, format, lpdtp);
    }
    let cfg = current_cfg();
    let want_dark_text = explorer_wants_dark_text(cfg.wallpaper_is_light, cfg.opacity);
    if let Some(res) = render_draw_text_composited(hdc, lprc, format, want_dark_text, |dc, rc, fmt| {
        orig_fn(dc, lpch_text, cch_text, rc, fmt, lpdtp)
    }) {
        return res;
    }
    let a = apis();
    if let (Some(get_tc), Some(set_tc)) = (a.get_text_color, a.set_text_color) {
        let prev = get_tc(hdc);
        let adapted = adapt_explorer_colorref(prev, want_dark_text);
        if adapted != prev {
            set_tc(hdc, adapted);
            let res = orig_fn(hdc, lpch_text, cch_text, lprc, format, lpdtp);
            set_tc(hdc, prev);
            return res;
        }
    }
    orig_fn(hdc, lpch_text, cch_text, lprc, format, lpdtp)
}

unsafe extern "system" fn hook_begin_buf_paint(
    hdc_target: HDC,
    prc_target: *const RECT,
    dw_format: i32,
    p_paint_params: *const BpPaintParams,
    phdc: *mut HDC,
) -> isize {
    let orig = ORIG_BEGIN_BUF_PAINT.load(Ordering::Acquire);
    if orig == 0 {
        return 0;
    }
    let orig_fn: BeginBufPaintFn = std::mem::transmute(orig);
    let hpb = orig_fn(hdc_target, prc_target, dw_format, p_paint_params, phdc);
    if hpb != 0
        && EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed)
        && !phdc.is_null()
        && !(*phdc).0.is_null()
    {
        if let Some(w) = get_explorer_dc_wnd(hdc_target) {
            let mem_raw = (*phdc).0 as isize;
            TLS_PAINT.with(|cell| {
                if let Ok(mut st) = cell.try_borrow_mut() {
                    if st.mem_dcs.len() < 512 {
                        st.mem_dcs.insert(mem_raw, (w.0 as isize, true));
                    }
                    if st.buf_paints.len() < 256 {
                        st.buf_paints.insert(hpb, mem_raw);
                    }
                }
            });
        }
    }
    hpb
}

unsafe extern "system" fn hook_end_buf_paint(hpb: isize, f_update_target: i32) -> HRESULT {
    let orig = ORIG_END_BUF_PAINT.load(Ordering::Acquire);
    if orig == 0 {
        return S_OK;
    }
    let orig_fn: EndBufPaintFn = std::mem::transmute(orig);
    if hpb != 0 {
        TLS_PAINT.with(|cell| {
            if let Ok(mut st) = cell.try_borrow_mut() {
                if let Some(mem_raw) = st.buf_paints.remove(&hpb) {
                    st.mem_dcs.remove(&mem_raw);
                }
            }
        });
    }
    orig_fn(hpb, f_update_target)
}

unsafe fn handle_draw_theme_bg(
    h_theme: isize,
    hdc: HDC,
    part_id: i32,
    state_id: i32,
    rc: *const RECT,
) -> bool {
    if !EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed) || rc.is_null() {
        return false;
    }
    let Some(_hwnd) = get_explorer_dc_wnd(hdc) else {
        return false;
    };
    let Some(get_cls) = apis().get_theme_class else {
        return false;
    };
    let mut cls_buf = [0u16; 96];
    if get_cls(h_theme, cls_buf.as_mut_ptr(), cls_buf.len() as i32).is_err() {
        return false;
    }
    let nul = cls_buf.iter().position(|&c| c == 0).unwrap_or(cls_buf.len());
    let cls = String::from_utf16_lossy(&cls_buf[..nul]);
    let base_cls = normalize_theme_class(&cls);
    let cfg = current_cfg();
    let want_dark_text = explorer_wants_dark_text(cfg.wallpaper_is_light, cfg.opacity);
    let card_rgb: u32 = if want_dark_text { 0x14_1820 } else { 0xFF_FFFF };
    let r = &*rc;
    let w = (r.right - r.left).max(0);
    let h = (r.bottom - r.top).max(0);
    if w <= 0 || h <= 0 || w > 2400 || h > 1600 {
        return false;
    }

    if crate::diag_logging_enabled() {
        if let Ok(mut hits) = logged_theme_hits().lock() {
            if hits.len() < 48 && hits.insert((cls.clone(), part_id, state_id)) {
                diag_explorer_log(&format!(
                    "ThemeBG cls='{cls}' base='{base_cls}' part={part_id} state={state_id} size={w}x{h}"
                ));
            }
        }
    }

    // 1. Custom Drive Storage Progress Bars (handles DarkMode_ItemsView::Progress, ItemsView::Progress, Progress).
    if (base_cls.eq_ignore_ascii_case("Progress")
        || base_cls.eq_ignore_ascii_case("IndeterminateProgress"))
        && cfg.drive_shape != DRIVE_NATIVE
    {
        if matches!(part_id, 1 | 11 | 2 | 12) {
            paint_explorer_bg_tint(hdc, r, &cfg);
            let px = render_drive_bar_rgba(w, h, cfg.drive_shape, false, state_id, cfg.wallpaper_is_light);
            blit_rgba_premul(hdc, r, w, h, &px);
            return true;
        }
        if matches!(part_id, 3 | 5 | 6) {
            let px = render_drive_bar_rgba(w, h, cfg.drive_shape, true, state_id, cfg.wallpaper_is_light);
            blit_rgba_premul(hdc, r, w, h, &px);
            return true;
        }
        if matches!(part_id, 7..=10) {
            return true; // suppress opaque gloss/pulse overlay
        }
    }

    // 2. ItemsView root background plate
    if base_cls.eq_ignore_ascii_case("ItemsView") && part_id == 0 {
        paint_explorer_bg_tint(hdc, r, &cfg);
        return true;
    }

    // 3. Custom Item / Drive / Nav Smooth Pill Glass Cards!
    if (base_cls.eq_ignore_ascii_case("ItemsView")
        || base_cls.eq_ignore_ascii_case("ListView")
        || base_cls.eq_ignore_ascii_case("TreeView")
        || base_cls.eq_ignore_ascii_case("ExplorerBrowser"))
        && matches!(part_id, 1 | 2)
        && (2..=6).contains(&state_id)
    {
        paint_explorer_bg_tint(hdc, r, &cfg);
        if cfg.icon_style == ICON_PILL {
            let radius = (h as f32 * 0.5).min(16.0);
            let is_selected = matches!(state_id, 3 | 5 | 6);
            let fill_a = if is_selected { 0.14 } else { 0.08 };
            let border_a = if is_selected { 0.24 } else { 0.14 };
            let px = render_rounded_card_rgba(w, h, radius, card_rgb, fill_a, card_rgb, border_a);
            blit_rgba_premul(hdc, r, w, h, &px);
        }
        return true;
    }

    // 4. Clean Floating Scrollbars!
    if base_cls.eq_ignore_ascii_case("ScrollBar") && cfg.clean_scrollbars {
        match part_id {
            4..=7 => {
                paint_explorer_bg_tint(hdc, r, &cfg);
                return true;
            }
            2 | 3 => {
                paint_explorer_bg_tint(hdc, r, &cfg);
                let is_hot = state_id != 1;
                let fill_a = if is_hot { 0.42 } else { 0.22 };
                let horiz = part_id == 2;
                let pad_x = if horiz { 1 } else { (w / 4).max(2) };
                let pad_y = if horiz { (h / 4).max(2) } else { 1 };
                let tr = RECT {
                    left: r.left + pad_x,
                    top: r.top + pad_y,
                    right: (r.right - pad_x).max(r.left + pad_x + 2),
                    bottom: (r.bottom - pad_y).max(r.top + pad_y + 2),
                };
                let tw = tr.right - tr.left;
                let th = tr.bottom - tr.top;
                let px = render_rounded_card_rgba(
                    tw,
                    th,
                    (tw.min(th) as f32) * 0.5,
                    card_rgb,
                    fill_a,
                    card_rgb,
                    if is_hot { 0.25 } else { 0.0 },
                );
                blit_rgba_premul(hdc, &tr, tw, th, &px);
                return true;
            }
            1 => {
                paint_explorer_bg_tint(hdc, r, &cfg);
                return true;
            }
            _ => {}
        }
    }

    // 5. Transparent Chrome (Header, PaneSeparator, NavPane, Status, Toolbar, Rebar)!
    if base_cls.eq_ignore_ascii_case("Header") {
        paint_explorer_bg_tint(hdc, r, &cfg);
        if part_id == 1 && (state_id % 3 == 2 || state_id % 3 == 0) {
            let px = render_rounded_card_rgba(w, h, 6.0, card_rgb, 0.12, card_rgb, 0.18);
            blit_rgba_premul(hdc, r, w, h, &px);
        }
        return true;
    }
    if (base_cls.eq_ignore_ascii_case("ExplorerNavPane")
        || base_cls.eq_ignore_ascii_case("ProperTree")
        || base_cls.eq_ignore_ascii_case("ExplorerStatusBar")
        || base_cls.eq_ignore_ascii_case("Rebar")
        || base_cls.eq_ignore_ascii_case("Toolbar"))
        && matches!(part_id, 0..=2)
    {
        paint_explorer_bg_tint(hdc, r, &cfg);
        return true;
    }
    if (base_cls.eq_ignore_ascii_case("ReadingPane") || base_cls.eq_ignore_ascii_case("PreviewPane"))
        && matches!(part_id, 0..=4)
    {
        paint_explorer_bg_tint(hdc, r, &cfg);
        return true;
    }
    if base_cls.eq_ignore_ascii_case("CommonItemsDialog") && matches!(part_id, 0..=2) {
        paint_explorer_bg_tint(hdc, r, &cfg);
        return true;
    }
    if base_cls.eq_ignore_ascii_case("Status") && part_id == 0 {
        paint_explorer_bg_tint(hdc, r, &cfg);
        return true;
    }
    if base_cls.eq_ignore_ascii_case("PaneSeparator")
        || base_cls.eq_ignore_ascii_case("ShellStatusBarSeparator")
    {
        paint_explorer_bg_tint(hdc, r, &cfg);
        return true;
    }

    false
}

unsafe extern "system" fn hook_draw_theme_bg(
    h_theme: isize,
    hdc: HDC,
    part_id: i32,
    state_id: i32,
    rc: *const RECT,
    clip_rc: *const RECT,
) -> HRESULT {
    let orig = ORIG_DRAW_THEME_BG.load(Ordering::Acquire);
    if orig == 0 {
        return S_OK;
    }
    let orig_fn: DrawThemeBgFn = std::mem::transmute(orig);
    if handle_draw_theme_bg(h_theme, hdc, part_id, state_id, rc) {
        return S_OK;
    }
    orig_fn(h_theme, hdc, part_id, state_id, rc, clip_rc)
}

unsafe extern "system" fn hook_draw_theme_bg_ex(
    h_theme: isize,
    hdc: HDC,
    part_id: i32,
    state_id: i32,
    rc: *const RECT,
    opts: *const c_void,
) -> HRESULT {
    let orig = ORIG_DRAW_THEME_BG_EX.load(Ordering::Acquire);
    if orig == 0 {
        return S_OK;
    }
    let orig_fn: DrawThemeBgExFn = std::mem::transmute(orig);
    if handle_draw_theme_bg(h_theme, hdc, part_id, state_id, rc) {
        return S_OK;
    }
    orig_fn(h_theme, hdc, part_id, state_id, rc, opts)
}

unsafe extern "system" fn hook_draw_icon_ex(
    hdc: HDC,
    x: i32,
    y: i32,
    hicon: HICON,
    cx: i32,
    cy: i32,
    step: u32,
    hbr: HBRUSH,
    flags: u32,
) -> i32 {
    let orig = ORIG_DRAW_ICON_EX.load(Ordering::Acquire);
    if orig == 0 {
        return 0;
    }
    let orig_fn: DrawIconExFn = std::mem::transmute(orig);
    if !EXPLORER_HOOKS_ACTIVE.load(Ordering::Relaxed) || !(16..=96).contains(&cx) || !(16..=96).contains(&cy) {
        return orig_fn(hdc, x, y, hicon, cx, cy, step, hbr, flags);
    }
    let Some(hwnd) = get_explorer_dc_wnd(hdc) else {
        return orig_fn(hdc, x, y, hicon, cx, cy, step, hbr, flags);
    };
    if !hwnd_class_eq_ascii(hwnd, b"DirectUIHWND")
        && !hwnd_class_eq_ascii(hwnd, b"SysTreeView32")
        && !hwnd_class_eq_ascii(hwnd, b"SHELLDLL_DefView")
        && !hwnd_class_eq_ascii(hwnd, b"CabinetWClass")
    {
        return orig_fn(hdc, x, y, hicon, cx, cy, step, hbr, flags);
    }
    if crate::diag_logging_enabled() && consume_cas_budget(&ICON_LOG_BUDGET) {
        let cls = get_window_class(hwnd);
        diag_explorer_log(&format!("DrawIconEx cls='{cls}' size={cx}x{cy}"));
    }
    let cfg = current_cfg();
    let want_dark_text = explorer_wants_dark_text(cfg.wallpaper_is_light, cfg.opacity);
    let card_rgb: u32 = if want_dark_text { 0x14_1820 } else { 0xFF_FFFF };
    if cfg.icon_style == ICON_PILL {
        let rad = (cx.min(cy) as f32) * 0.5;
        let pad = 2;
        let br = RECT {
            left: x - pad,
            top: y - pad,
            right: x + cx + pad,
            bottom: y + cy + pad,
        };
        let bw = br.right - br.left;
        let bh = br.bottom - br.top;
        let blitted = if let Some(ab) = apis().alpha_blend {
            TLS_PAINT.with(|cell| {
                let Ok(mut st) = cell.try_borrow_mut() else {
                    return false;
                };
                if st.icon_pills.len() > 48 && !st.icon_pills.contains_key(&(bw, bh, want_dark_text)) {
                    return false;
                }
                let entry = st.icon_pills.entry((bw, bh, want_dark_text)).or_insert_with(|| {
                    let px = render_rounded_card_rgba(bw, bh, rad, card_rgb, 0.08, card_rgb, 0.26);
                    let bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: bw,
                            biHeight: -bh,
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    let mut bits: *mut c_void = std::ptr::null_mut();
                    let Ok(hbmp) = CreateDIBSection(Some(hdc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                        return (0, 0, 0);
                    };
                    if bits.is_null() {
                        let _ = DeleteObject(hbmp.into());
                        return (0, 0, 0);
                    }
                    std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, (bw * bh) as usize);
                    let mem = CreateCompatibleDC(Some(hdc));
                    if mem.0.is_null() {
                        let _ = DeleteObject(hbmp.into());
                        return (0, 0, 0);
                    }
                    let old = SelectObject(mem, hbmp.into());
                    (mem.0 as isize, hbmp.0 as isize, old.0 as isize)
                });
                if entry.0 == 0 {
                    return false;
                }
                let blend = BLENDFUNCTION {
                    BlendOp: 0,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: 1,
                };
                ab(
                    hdc,
                    br.left,
                    br.top,
                    bw,
                    bh,
                    HDC(entry.0 as *mut c_void),
                    0,
                    0,
                    bw,
                    bh,
                    blend,
                ) != 0
            })
        } else {
            false
        };
        if !blitted {
            let px = render_rounded_card_rgba(bw, bh, rad, card_rgb, 0.08, card_rgb, 0.26);
            blit_rgba_premul(hdc, &br, bw, bh, &px);
        }
    }
    orig_fn(hdc, x, y, hicon, cx, cy, step, hbr, flags)
}

// ---------- Pure-Rust Safe PE IAT & Delay-Load IAT Patcher ----------

#[inline]
unsafe fn patch_slot(slot_ptr: *mut usize, orig_expected: usize, detour: usize) -> bool {
    let cur = *slot_ptr;
    if cur == detour {
        return false;
    }
    if orig_expected != 0 && cur != orig_expected {
        // Still patch delay-load stubs ONLY when orig_expected is not strictly matched.
        let _ = orig_expected;
    }
    let mut old_prot = PAGE_PROTECTION_FLAGS(0);
    if VirtualProtect(
        slot_ptr.cast(),
        std::mem::size_of::<usize>(),
        PAGE_READWRITE,
        &mut old_prot,
    )
    .is_err()
    {
        return false;
    }
    *slot_ptr = detour;
    let _ = VirtualProtect(
        slot_ptr.cast(),
        std::mem::size_of::<usize>(),
        old_prot,
        &mut old_prot,
    );
    if let (Some(flush), Some(proc_fn)) = (apis().flush_icache, apis().get_cur_proc) {
        let _ = flush(proc_fn(), slot_ptr.cast(), std::mem::size_of::<usize>());
    }
    patched_slots().lock().unwrap().push((slot_ptr as usize, cur));
    true
}

unsafe fn read_cstr_bounded(ptr: *const u8, max_len: usize) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let mut n = 0usize;
    while n < max_len && *ptr.add(n) != 0 {
        n += 1;
    }
    if n == 0 || n >= max_len {
        return None;
    }
    let slice = std::slice::from_raw_parts(ptr, n);
    std::str::from_utf8(slice).ok().map(ToString::to_string)
}

unsafe fn patch_module_base_iat(
    base: *const u8,
    targets: &[(&str, &str, usize)],
    ordinal_targets: &[(usize, usize)],
) -> usize {
    if base.is_null() {
        return 0;
    }
    let mz = *(base as *const u16);
    if mz != 0x5A4D {
        return 0;
    }
    let lfanew = *(base.add(0x3C) as *const i32) as usize;
    if lfanew == 0 || lfanew > 0x1000 {
        return 0;
    }
    let nt = base.add(lfanew);
    if *(nt as *const u32) != 0x0000_4550 {
        return 0;
    }
    let opt = nt.add(24);
    let magic = *(opt as *const u16);
    if magic != 0x020B {
        // x64 PE32+ only
        return 0;
    }
    let size_of_image = *(opt.add(56) as *const u32) as usize;
    let num_dirs = *(opt.add(108) as *const u32) as usize;
    let in_bounds = |rva: usize, need: usize| rva > 0 && rva.saturating_add(need) <= size_of_image;

    let mut count = 0usize;

    // 1. Standard Import Directory (index 1)
    let imp_rva = if num_dirs >= 2 {
        *(opt.add(112 + 8) as *const u32) as usize
    } else {
        0
    };
    if in_bounds(imp_rva, 20) {
        let mut desc = base.add(imp_rva);
        for _ in 0..512 {
            let oft = *(desc as *const u32) as usize;
            let name_rva = *(desc.add(12) as *const u32) as usize;
            let ft = *(desc.add(16) as *const u32) as usize;
            if oft == 0 && name_rva == 0 && ft == 0 {
                break;
            }
            if in_bounds(name_rva, 1) && in_bounds(ft, 8) {
                if let Some(dll) = read_cstr_bounded(base.add(name_rva), 128) {
                    let orig_rva = if oft != 0 { oft } else { ft };
                    if in_bounds(orig_rva, 8) {
                        for k in 0..2048usize {
                            if !in_bounds(orig_rva + k * 8, 8) || !in_bounds(ft + k * 8, 8) {
                                break;
                            }
                            let thunk = *(base.add(orig_rva + k * 8) as *const u64);
                            if thunk == 0 {
                                break;
                            }
                            if (thunk & (1u64 << 63)) != 0 {
                                if dll.eq_ignore_ascii_case("uxtheme.dll") {
                                    let ord = (thunk & 0xFFFF) as usize;
                                    if ord != 0 {
                                        let resolved = load_ord(windows::core::w!("uxtheme.dll"), ord);
                                        if resolved != 0 {
                                            for &(orig_addr, detour) in ordinal_targets {
                                                if orig_addr != 0 && resolved == orig_addr && detour != 0 {
                                                    let slot = base.add(ft + k * 8) as *mut usize;
                                                    if patch_slot(slot, 0, detour) {
                                                        count += 1;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                continue;
                            }
                            let ibn_rva = thunk as usize;
                            if !in_bounds(ibn_rva + 2, 1) {
                                continue;
                            }
                            if let Some(fn_name) = read_cstr_bounded(base.add(ibn_rva + 2), 128) {
                                for &(t_dll, t_fn, detour) in targets {
                                    if detour != 0
                                        && dll.eq_ignore_ascii_case(t_dll)
                                        && fn_name == t_fn
                                    {
                                        let slot = base.add(ft + k * 8) as *mut usize;
                                        if patch_slot(slot, 0, detour) {
                                            count += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            desc = desc.add(20);
        }
    }

    // 2. Delay-Load Import Directory (index 13)
    let dimp_rva = if num_dirs >= 14 {
        *(opt.add(112 + 13 * 8) as *const u32) as usize
    } else {
        0
    };
    if in_bounds(dimp_rva, 32) {
        let mut ddesc = base.add(dimp_rva);
        for _ in 0..512 {
            let attrs = *(ddesc as *const u32);
            let name_rva = *(ddesc.add(4) as *const u32) as usize;
            let iat_rva = *(ddesc.add(12) as *const u32) as usize;
            let int_rva = *(ddesc.add(16) as *const u32) as usize;
            if name_rva == 0 && iat_rva == 0 {
                break;
            }
            // Only RVA-based delay descriptors (attrs & 1 != 0)
            if (attrs & 1) != 0 && in_bounds(name_rva, 1) && in_bounds(iat_rva, 8) && in_bounds(int_rva, 8) {
                if let Some(dll) = read_cstr_bounded(base.add(name_rva), 128) {
                    for k in 0..2048usize {
                        if !in_bounds(int_rva + k * 8, 8) || !in_bounds(iat_rva + k * 8, 8) {
                            break;
                        }
                        let thunk = *(base.add(int_rva + k * 8) as *const u64);
                        if thunk == 0 {
                            break;
                        }
                        if (thunk & (1u64 << 63)) != 0 {
                            if dll.eq_ignore_ascii_case("uxtheme.dll") {
                                let ord = (thunk & 0xFFFF) as usize;
                                if ord != 0 {
                                    let resolved = load_ord(windows::core::w!("uxtheme.dll"), ord);
                                    if resolved != 0 {
                                        for &(orig_addr, detour) in ordinal_targets {
                                            if orig_addr != 0 && resolved == orig_addr && detour != 0 {
                                                let slot = base.add(iat_rva + k * 8) as *mut usize;
                                                if patch_slot(slot, 0, detour) {
                                                    count += 1;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            continue;
                        }
                        let ibn_rva = thunk as usize;
                        if !in_bounds(ibn_rva + 2, 1) {
                            continue;
                        }
                        if let Some(fn_name) = read_cstr_bounded(base.add(ibn_rva + 2), 128) {
                            for &(t_dll, t_fn, detour) in targets {
                                if detour != 0
                                    && dll.eq_ignore_ascii_case(t_dll)
                                    && fn_name == t_fn
                                {
                                    let slot = base.add(iat_rva + k * 8) as *mut usize;
                                    if patch_slot(slot, 0, detour) {
                                        count += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            ddesc = ddesc.add(32);
        }
    }
    count
}

fn install_explorer_hooks() -> usize {
    EXPLORER_HOOK_INSTALLED.store(true, Ordering::Release);
    let _ = apis();
    let targets: [(&str, &str, usize); 18] = [
        ("dwmapi.dll", "DwmExtendFrameIntoClientArea", hook_dwm_extend as *const () as usize),
        ("dwmapi.dll", "DwmSetWindowAttribute", hook_dwm_set_attr as *const () as usize),
        ("user32.dll", "BeginPaint", hook_begin_paint as *const () as usize),
        ("user32.dll", "EndPaint", hook_end_paint as *const () as usize),
        ("gdi32.dll", "CreateCompatibleDC", hook_create_compat_dc as *const () as usize),
        ("gdi32.dll", "DeleteDC", hook_delete_dc as *const () as usize),
        ("user32.dll", "FillRect", hook_fill_rect as *const () as usize),
        ("gdi32.dll", "PatBlt", hook_pat_blt as *const () as usize),
        ("gdi32.dll", "ExtTextOutW", hook_ext_text_out as *const () as usize),
        ("uxtheme.dll", "BeginBufferedPaint", hook_begin_buf_paint as *const () as usize),
        ("uxtheme.dll", "EndBufferedPaint", hook_end_buf_paint as *const () as usize),
        ("uxtheme.dll", "DrawThemeBackground", hook_draw_theme_bg as *const () as usize),
        ("uxtheme.dll", "DrawThemeBackgroundEx", hook_draw_theme_bg_ex as *const () as usize),
        ("uxtheme.dll", "DrawThemeTextEx", hook_draw_theme_text_ex as *const () as usize),
        ("uxtheme.dll", "DrawThemeText", hook_draw_theme_text as *const () as usize),
        ("user32.dll", "DrawTextW", hook_draw_text_w as *const () as usize),
        ("user32.dll", "DrawTextExW", hook_draw_text_ex_w as *const () as usize),
        ("user32.dll", "DrawIconEx", hook_draw_icon_ex as *const () as usize),
    ];
    let ordinal_targets: [(usize, usize); 4] = [
        (ORIG_DRAW_THEME_BG.load(Ordering::Acquire), hook_draw_theme_bg as *const () as usize),
        (ORIG_DRAW_THEME_BG_EX.load(Ordering::Acquire), hook_draw_theme_bg_ex as *const () as usize),
        (ORIG_DRAW_THEME_TEXT.load(Ordering::Acquire), hook_draw_theme_text as *const () as usize),
        (ORIG_DRAW_THEME_TEXT_EX.load(Ordering::Acquire), hook_draw_theme_text_ex as *const () as usize),
    ];
    let modules = [
        "DUI70.dll",
        "DUser.dll",
        "explorer.exe",
        "explorerframe.dll",
        "SHELL32.dll",
        "SHLWAPI.dll",
        "comctl32.dll",
        "Windows.UI.FileExplorer.dll",
        "Windows.FileExplorer.Common.dll",
        "Windows.Storage.dll",
    ];
    let mut total = 0usize;
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, GetCurrentProcessId()) {
            let _snap_guard = HandleGuard(snap);
            let mut me = MODULEENTRY32W {
                dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
                ..Default::default()
            };
            if Module32FirstW(snap, &mut me).is_ok() {
                loop {
                    let base_addr = me.modBaseAddr as usize;
                    let already = patched_modules()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .contains(&base_addr);
                    if !already {
                        let nul = me
                            .szModule
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(me.szModule.len());
                        let name = String::from_utf16_lossy(&me.szModule[..nul]);
                        if modules.iter().any(|m| name.eq_ignore_ascii_case(m)) {
                            let n = patch_module_base_iat(me.modBaseAddr, &targets, &ordinal_targets);
                            patched_modules()
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .insert(base_addr);
                            total += n;
                        }
                    }
                    if Module32NextW(snap, &mut me).is_err() {
                        break;
                    }
                }
            }
        }
    }
    if total > 0 {
        diag_explorer_log(&format!("Installed {total} IAT/Delay-IAT hooks across Explorer modules"));
    }
    total
}

fn remove_explorer_hooks() {
    if !EXPLORER_HOOK_INSTALLED.swap(false, Ordering::AcqRel) {
        return;
    }
    patched_modules()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    let slots: Vec<(usize, usize)> = patched_slots()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .drain(..)
        .collect();
    unsafe {
        for (addr, orig) in slots {
            let slot_ptr = addr as *mut usize;
            let mut mbi = MEMORY_BASIC_INFORMATION::default();
            if VirtualQuery(
                Some(slot_ptr.cast()),
                &mut mbi,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            ) == 0
                || mbi.State != MEM_COMMIT
            {
                continue;
            }
            let mut old_prot = PAGE_PROTECTION_FLAGS(0);
            if VirtualProtect(
                slot_ptr.cast(),
                std::mem::size_of::<usize>(),
                PAGE_READWRITE,
                &mut old_prot,
            )
            .is_ok()
            {
                *slot_ptr = orig;
                let _ = VirtualProtect(
                    slot_ptr.cast(),
                    std::mem::size_of::<usize>(),
                    old_prot,
                    &mut old_prot,
                );
            }
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(30));
    diag_explorer_log("Restored all Explorer IAT hooks cleanly");
}

// ---------- WinUI 3 XAML Visual Tree Customizer (Exact Build 26300 winmd IIDs) ----------

const IID_MUX_DEPENDENCY_OBJECT: GUID = GUID::from_u128(0xE7BEAEE7_160E_50F7_8789_D63463F979FA);
const IID_MUX_PANEL_STATICS: GUID = GUID::from_u128(0x76A9CAA7_A5D4_5061_A325_17C76F66DE51);
const IID_MUX_BORDER_STATICS: GUID = GUID::from_u128(0x9385CD66_C178_5176_B4A5_160E00E93935);
const IID_MUX_CONTROL_STATICS: GUID = GUID::from_u128(0xC3AE388D_AA36_5E10_ACAC_98415F47BCC7);
const IID_MUX_UIELEMENT_STATICS: GUID = GUID::from_u128(0xD2921D87_3584_5E22_8A3A_C2C78DAB4F6E);
const IID_MUX_XAML_READER_STATICS: GUID = GUID::from_u128(0x82A4CD9E_435E_5AEB_8C4F_300CECE45CAE);
const IID_MUX_SOLID_BRUSH_FACTORY: GUID = GUID::from_u128(0x7B559384_4DAA_54F4_91EF_33A23FD816CA);
// Verified against installed Microsoft.UI.Xaml.winmd: slot 57 = get_RequestedTheme, slot 58 = put_RequestedTheme.
const IID_MUX_FRAMEWORK_ELEMENT: GUID = GUID::from_u128(0xFE08F13D_DC6A_5495_AD44_C2D8D21863B0);

unsafe fn mux_fe_get_theme(do_ptr: *mut c_void) -> Option<i32> {
    if do_ptr.is_null() {
        return None;
    }
    let fe = com_qi(do_ptr, &IID_MUX_FRAMEWORK_ELEMENT);
    if fe.is_null() {
        return None;
    }
    type GetThemeFn = unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT;
    let f: GetThemeFn = crate::vtable_slot(fe, 57);
    let mut theme = 0i32;
    let hr = f(fe, &mut theme);
    com_release(fe);
    hr.is_ok().then_some(theme)
}

unsafe fn mux_fe_put_theme(do_ptr: *mut c_void, theme: i32) -> bool {
    if do_ptr.is_null() {
        return false;
    }
    let fe = com_qi(do_ptr, &IID_MUX_FRAMEWORK_ELEMENT);
    if fe.is_null() {
        return false;
    }
    type PutThemeFn = unsafe extern "system" fn(*mut c_void, i32) -> HRESULT;
    let f: PutThemeFn = crate::vtable_slot(fe, 58);
    let ok = f(fe, theme).is_ok();
    com_release(fe);
    ok
}

#[repr(C)]
struct MuxIDependencyObjectVtbl {
    base: crate::IInspectableVtbl,
    get_value: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    set_value: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
    clear_value: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

#[repr(C)]
struct MuxISolidColorBrushFactoryVtbl {
    base: crate::IInspectableVtbl,
    create_with_color: unsafe extern "system" fn(*mut c_void, Color, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct MuxIXamlReaderStaticsVtbl {
    base: crate::IInspectableVtbl,
    load: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}

unsafe fn mux_get_activation_factory(class_name: &str, iid: &GUID) -> *mut c_void {
    let hs = HSTRING::from(class_name);
    if let Ok(unk) = RoGetActivationFactory::<windows::core::IUnknown>(&hs) {
        let ptr = windows::core::Interface::into_raw(unk);
        let out = com_qi(ptr, iid);
        com_release(ptr);
        if !out.is_null() {
            return out;
        }
    }
    // Fallback: call DllGetActivationFactory on the WindowsAppRuntime Microsoft.UI.Xaml.dll
    // (NOT Microsoft.UI.Xaml.CBS WinUI 2!).
    type DllGetAfFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
    if let Some(af_fn) = find_winui3_activation_factory_fn() {
        let f: DllGetAfFn = std::mem::transmute(af_fn);
        let mut raw_af: *mut c_void = std::ptr::null_mut();
        let hs_abi = std::mem::transmute_copy::<HSTRING, *mut c_void>(&hs);
        if f(hs_abi, &mut raw_af).is_ok() && !raw_af.is_null() {
            let out = com_qi(raw_af, iid);
            com_release(raw_af);
            return out;
        }
    }
    std::ptr::null_mut()
}

unsafe fn find_winui3_activation_factory_fn() -> Option<usize> {
    static CACHED_FN: AtomicUsize = AtomicUsize::new(0);
    let cached = CACHED_FN.load(Ordering::Acquire);
    if cached != 0 {
        return Some(cached);
    }
    let candidates = [
        r"C:\Windows\SystemApps\Microsoft.WindowsAppRuntime.CBS.2_8wekyb3d8bbwe\Microsoft.UI.Xaml.dll",
        r"C:\Windows\SystemApps\Microsoft.WindowsAppRuntime.CBS_8wekyb3d8bbwe\Microsoft.UI.Xaml.dll",
    ];
    for path in candidates {
        let wp = wide_z(path);
        if let Ok(m) = GetModuleHandleW(PCWSTR(wp.as_ptr())) {
            if let Some(p) = GetProcAddress(m, PCSTR(c"DllGetActivationFactory".as_ptr().cast())) {
                let addr = p as usize;
                CACHED_FN.store(addr, Ordering::Release);
                return Some(addr);
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(r"C:\Windows\SystemApps") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with("microsoft.windowsappruntime") {
                let cand = entry.path().join("Microsoft.UI.Xaml.dll");
                let wp = wide_z(&cand.to_string_lossy());
                if let Ok(m) = GetModuleHandleW(PCWSTR(wp.as_ptr())) {
                    if let Some(p) =
                        GetProcAddress(m, PCSTR(c"DllGetActivationFactory".as_ptr().cast()))
                    {
                        let addr = p as usize;
                        CACHED_FN.store(addr, Ordering::Release);
                        return Some(addr);
                    }
                }
            }
        }
    }
    None
}

unsafe fn mux_static_dp(statics: *mut c_void, slot: usize) -> *mut c_void {
    if statics.is_null() {
        return std::ptr::null_mut();
    }
    let vtbl = *(statics as *const *const usize);
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT =
        std::mem::transmute(*vtbl.add(6 + slot));
    let mut out = std::ptr::null_mut();
    if f(statics, &mut out).is_ok() {
        out
    } else {
        std::ptr::null_mut()
    }
}

unsafe fn mux_solid_brush(argb: u32) -> *mut c_void {
    let cached_fac = MUX_TLS.with(|cell| {
        let Ok(mut st) = cell.try_borrow_mut() else {
            return std::ptr::null_mut();
        };
        if st.solid_brush_factory.is_null() {
            st.solid_brush_factory = mux_get_activation_factory(
                "Microsoft.UI.Xaml.Media.SolidColorBrush",
                &IID_MUX_SOLID_BRUSH_FACTORY,
            );
        }
        st.solid_brush_factory
    });
    if cached_fac.is_null() {
        return std::ptr::null_mut();
    }
    let vtbl = &**(cached_fac as *const *const MuxISolidColorBrushFactoryVtbl);
    let c = Color {
        A: ((argb >> 24) & 0xFF) as u8,
        R: ((argb >> 16) & 0xFF) as u8,
        G: ((argb >> 8) & 0xFF) as u8,
        B: (argb & 0xFF) as u8,
    };
    let mut out = std::ptr::null_mut();
    let _ = (vtbl.create_with_color)(cached_fac, c, &mut out);
    out
}

unsafe fn mux_xaml_load(xaml: &str) -> *mut c_void {
    let stat = mux_get_activation_factory(
        "Microsoft.UI.Xaml.Markup.XamlReader",
        &IID_MUX_XAML_READER_STATICS,
    );
    if stat.is_null() {
        return std::ptr::null_mut();
    }
    let vtbl = &**(stat as *const *const MuxIXamlReaderStaticsVtbl);
    let hs = HSTRING::from(xaml);
    let hs_abi = std::mem::transmute_copy::<HSTRING, *mut c_void>(&hs);
    let mut out = std::ptr::null_mut();
    let _ = (vtbl.load)(stat, hs_abi, &mut out);
    com_release(stat);
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExplorerXamlKind {
    RootTransparent,
    ChromePanelBand,
    ChromeBorderBand,
    ChromeCommandBand,
    TabItem,
    TabBottomLine,
    AddressSearchPill,
    CommandBar,
    CommandSeparator,
    NavPill,
}

pub(crate) fn classify_explorer_xaml_node(
    elem_type: &str,
    elem_name: &str,
) -> Option<ExplorerXamlKind> {
    if elem_type.ends_with("Grid") && matches!(elem_name, "TabContainerGrid" | "NavigationBarControlGrid") {
        return Some(ExplorerXamlKind::ChromePanelBand);
    }
    if elem_type.ends_with("Grid")
        && (matches!(
            elem_name,
            "PART_LayoutRoot"
                | "FileExplorerAddressBarGrid"
                | "HomeViewRootGrid"
                | "GalleryRootGrid"
                | "NavigationBarGrid"
                | "CommandBarGrid"
                | "CommandBarControlRootGrid"
                | "NormalModeGrid"
                | "FileExplorerCommandBarGrid"
                | "PrimaryItemsRoot"
                | "SecondaryItemsRoot"
                | "RootGrid"
                | "DragRegion"
                | "TabContainer"
                | "TopHeaderGrid"
                | "PART_TabView"
                | "FileExplorerAddressBar"
                | "AddressBar"
        ) || elem_name.contains("TabView")
            || elem_name.contains("NavigationBar")
            || elem_name.contains("CommandBar")
            || elem_name.contains("Header"))
    {
        return Some(ExplorerXamlKind::RootTransparent);
    }
    if elem_name == "LeftBottomBorderLine"
        || elem_name == "RightBottomBorderLine"
        || elem_name == "BottomBorderLine"
    {
        return Some(ExplorerXamlKind::TabBottomLine);
    }
    if elem_type.ends_with("TabViewItem") {
        return Some(ExplorerXamlKind::TabItem);
    }
    if elem_type.ends_with("CommandBar")
        || elem_type.ends_with("CommandBarControl")
        || elem_type.ends_with("TabView")
    {
        return Some(ExplorerXamlKind::CommandBar);
    }
    if elem_type.ends_with("AppBarSeparator") {
        return Some(ExplorerXamlKind::CommandSeparator);
    }
    if elem_name == "BorderElement" && elem_type.ends_with("Border") {
        return Some(ExplorerXamlKind::AddressSearchPill);
    }
    if elem_type.ends_with("NavigationViewItemPresenter") {
        return Some(ExplorerXamlKind::NavPill);
    }
    None
}

pub(crate) fn classify_explorer_xaml_node_with_parent(
    elem_type: &str,
    elem_name: &str,
    parent_type: &str,
    parent_name: &str,
) -> Option<ExplorerXamlKind> {
    if let Some(kind) = classify_explorer_xaml_node(elem_type, elem_name) {
        return Some(kind);
    }
    if elem_type.contains("DetailsPane")
        || elem_type.contains("PreviewPane")
        || elem_name.contains("DetailsPane")
        || elem_name.contains("PreviewPane")
    {
        if elem_type.ends_with("Border") {
            return Some(ExplorerXamlKind::ChromeBorderBand);
        }
        if elem_type.ends_with("Grid")
            || elem_type.ends_with("StackPanel")
            || elem_type.ends_with("RelativePanel")
            || elem_type.ends_with("ScrollViewer")
            || elem_type.ends_with("Page")
        {
            return Some(ExplorerXamlKind::ChromePanelBand);
        }
        if elem_type.ends_with("Control") || elem_type.contains("DetailsPaneControl") {
            return Some(ExplorerXamlKind::CommandBar);
        }
    }
    if (elem_type.ends_with("Grid") || elem_type.ends_with("Border"))
        && matches!(
            elem_name,
            "TitleBar"
                | "TitleBarGrid"
                | "TabViewContainer"
                | "BackgroundBorder"
                | "PaneContentGrid"
                | "NavigationViewContentGrid"
        )
    {
        return Some(if elem_type.ends_with("Border") {
            ExplorerXamlKind::ChromeBorderBand
        } else {
            ExplorerXamlKind::RootTransparent
        });
    }
    if elem_type.ends_with("Grid")
        && matches!(elem_name, "ContentRoot" | "LayoutRoot")
        && (parent_type.ends_with("CommandBar")
            || parent_type.ends_with("TabView")
            || parent_name.starts_with("NavigationBar")
            || parent_name.starts_with("CommandBar")
            || parent_name.starts_with("FileExplorer")
            || parent_name == "LayoutRoot")
    {
        return Some(ExplorerXamlKind::RootTransparent);
    }
    None
}

const WM_MUX_REAPPLY: u32 = WM_APP + 0x57;
const WM_MUX_CLEANUP: u32 = WM_APP + 0x58;

#[derive(Clone, Copy)]
struct MuxDpPtrs {
    panel_bg: *mut c_void,
    ctrl_bg: *mut c_void,
    ctrl_corner: *mut c_void,
    border_bg: *mut c_void,
    border_brush: *mut c_void,
    border_corner: *mut c_void,
    ui_opacity: *mut c_void,
    zero_opacity_box: *mut c_void,
}

impl Default for MuxDpPtrs {
    fn default() -> Self {
        Self {
            panel_bg: std::ptr::null_mut(),
            ctrl_bg: std::ptr::null_mut(),
            ctrl_corner: std::ptr::null_mut(),
            border_bg: std::ptr::null_mut(),
            border_brush: std::ptr::null_mut(),
            border_corner: std::ptr::null_mut(),
            ui_opacity: std::ptr::null_mut(),
            zero_opacity_box: std::ptr::null_mut(),
        }
    }
}

unsafe fn release_mux_dp_ptrs(p: MuxDpPtrs) {
    for ptr in [
        p.panel_bg,
        p.ctrl_bg,
        p.ctrl_corner,
        p.border_bg,
        p.border_brush,
        p.border_corner,
        p.ui_opacity,
        p.zero_opacity_box,
    ] {
        com_release(ptr);
    }
}

struct SavedMuxTarget {
    kind: ExplorerXamlKind,
    do_ptr: *mut c_void,
    orig_captured: bool,
    orig_bg: *mut c_void,
    orig_cbg: *mut c_void,
    orig_bb: *mut c_void,
    orig_cr: *mut c_void,
    orig_op: *mut c_void,
    orig_theme: Option<i32>,
    theme_modified: bool,
    styled: bool,
    last_sig: u64,
}

impl SavedMuxTarget {
    fn new(kind: ExplorerXamlKind, do_ptr: *mut c_void) -> Self {
        Self {
            kind,
            do_ptr,
            orig_captured: false,
            orig_bg: std::ptr::null_mut(),
            orig_cbg: std::ptr::null_mut(),
            orig_bb: std::ptr::null_mut(),
            orig_cr: std::ptr::null_mut(),
            orig_op: std::ptr::null_mut(),
            orig_theme: None,
            theme_modified: false,
            styled: false,
            last_sig: 0,
        }
    }
}

unsafe fn release_saved_mux_target(t: &mut SavedMuxTarget) {
    for ptr in [
        &mut t.orig_bg,
        &mut t.orig_cbg,
        &mut t.orig_bb,
        &mut t.orig_cr,
        &mut t.orig_op,
        &mut t.do_ptr,
    ] {
        if !(*ptr).is_null() {
            com_release(*ptr);
            *ptr = std::ptr::null_mut();
        }
    }
}

struct MuxTlsState {
    props: Option<MuxDpPtrs>,
    corner_boxes: HashMap<u32, *mut c_void>,
    targets: HashMap<usize, SavedMuxTarget>,
    handle_to_key: HashMap<u64, usize>,
    solid_brush_factory: *mut c_void,
    msg_hwnd: isize,
    reapply_posted: bool,
}

impl Default for MuxTlsState {
    fn default() -> Self {
        Self {
            props: None,
            corner_boxes: HashMap::new(),
            targets: HashMap::new(),
            handle_to_key: HashMap::new(),
            solid_brush_factory: std::ptr::null_mut(),
            msg_hwnd: 0,
            reapply_posted: false,
        }
    }
}

impl Drop for MuxTlsState {
    fn drop(&mut self) {
        unsafe {
            for (_, mut t) in self.targets.drain() {
                release_saved_mux_target(&mut t);
            }
            for (_, ptr) in self.corner_boxes.drain() {
                if !ptr.is_null() {
                    com_release(ptr);
                }
            }
            if !self.solid_brush_factory.is_null() {
                com_release(self.solid_brush_factory);
                self.solid_brush_factory = std::ptr::null_mut();
            }
            if let Some(p) = self.props.take() {
                release_mux_dp_ptrs(p);
            }
        }
    }
}

thread_local! {
    static MUX_TLS: RefCell<MuxTlsState> = RefCell::new(MuxTlsState::default());
}

unsafe fn ensure_mux_props() -> bool {
    if MUX_TLS.with(|c| c.try_borrow().is_ok_and(|s| s.props.is_some())) {
        return true;
    }
    let mut p = MuxDpPtrs::default();
    let p_stat = mux_get_activation_factory(
        "Microsoft.UI.Xaml.Controls.Panel",
        &IID_MUX_PANEL_STATICS,
    );
    if !p_stat.is_null() {
        p.panel_bg = mux_static_dp(p_stat, 0);
        com_release(p_stat);
    }
    let c_stat = mux_get_activation_factory(
        "Microsoft.UI.Xaml.Controls.Control",
        &IID_MUX_CONTROL_STATICS,
    );
    if !c_stat.is_null() {
        p.ctrl_bg = mux_static_dp(c_stat, 17);
        p.ctrl_corner = mux_static_dp(c_stat, 24);
        com_release(c_stat);
    }
    let b_stat = mux_get_activation_factory(
        "Microsoft.UI.Xaml.Controls.Border",
        &IID_MUX_BORDER_STATICS,
    );
    if !b_stat.is_null() {
        p.border_brush = mux_static_dp(b_stat, 0);
        p.border_bg = mux_static_dp(b_stat, 2);
        p.border_corner = mux_static_dp(b_stat, 4);
        com_release(b_stat);
    }
    let u_stat = mux_get_activation_factory(
        "Microsoft.UI.Xaml.UIElement",
        &IID_MUX_UIELEMENT_STATICS,
    );
    if !u_stat.is_null() {
        p.ui_opacity = mux_static_dp(u_stat, 32);
        com_release(u_stat);
    }
    if let Ok(pv) = windows::Foundation::PropertyValue::CreateDouble(0.0) {
        p.zero_opacity_box = windows::core::Interface::into_raw(pv);
    }
    let stored = MUX_TLS.with(|cell| {
        if let Ok(mut st) = cell.try_borrow_mut() {
            if st.props.is_none() {
                st.props = Some(p);
                return true;
            }
        }
        false
    });
    if !stored {
        release_mux_dp_ptrs(p);
        return MUX_TLS.with(|c| c.try_borrow().is_ok_and(|s| s.props.is_some()));
    }
    true
}

unsafe fn mux_ensure_corner_box(rad: u32, border_corner_dp: *mut c_void) -> *mut c_void {
    if border_corner_dp.is_null() {
        return std::ptr::null_mut();
    }
    let cached = MUX_TLS.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|st| st.corner_boxes.get(&rad).copied())
            .unwrap_or(std::ptr::null_mut())
    });
    if !cached.is_null() {
        return cached;
    }
    let xml = format!(
        "<Border xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" CornerRadius=\"{rad}\"/>"
    );
    let brd = mux_xaml_load(&xml);
    let mut created = std::ptr::null_mut();
    if !brd.is_null() {
        let b_do = com_qi(brd, &IID_MUX_DEPENDENCY_OBJECT);
        if !b_do.is_null() {
            let bv = &**(b_do as *const *const MuxIDependencyObjectVtbl);
            let _ = (bv.get_value)(b_do, border_corner_dp, &mut created);
            com_release(b_do);
        }
        com_release(brd);
    }
    if created.is_null() {
        return std::ptr::null_mut();
    }
    let (chosen, dup) = MUX_TLS.with(|c| {
        if let Ok(mut st) = c.try_borrow_mut() {
            if let Some(&existing) = st.corner_boxes.get(&rad) {
                return (existing, true);
            }
            st.corner_boxes.insert(rad, created);
            return (created, false);
        }
        (std::ptr::null_mut(), true)
    });
    if dup {
        com_release(created);
    }
    chosen
}

unsafe fn mux_capture_orig(t: &mut SavedMuxTarget, p: &MuxDpPtrs) {
    if t.orig_captured || t.do_ptr.is_null() {
        return;
    }
    let do_vtbl = &**(t.do_ptr as *const *const MuxIDependencyObjectVtbl);
    let snap = |dp: *mut c_void| -> *mut c_void {
        if dp.is_null() {
            return std::ptr::null_mut();
        }
        let mut out = std::ptr::null_mut();
        if (do_vtbl.get_value)(t.do_ptr, dp, &mut out).is_ok() {
            out
        } else {
            std::ptr::null_mut()
        }
    };
    match t.kind {
        ExplorerXamlKind::RootTransparent | ExplorerXamlKind::ChromePanelBand => {
            t.orig_bg = snap(p.panel_bg);
        }
        ExplorerXamlKind::ChromeBorderBand => {
            t.orig_bg = snap(p.border_bg);
            t.orig_bb = snap(p.border_brush);
        }
        ExplorerXamlKind::CommandBar | ExplorerXamlKind::ChromeCommandBand => {
            t.orig_cbg = snap(p.ctrl_bg);
        }
        ExplorerXamlKind::AddressSearchPill => {
            t.orig_bg = snap(p.border_bg);
            t.orig_bb = snap(p.border_brush);
            t.orig_cr = snap(p.border_corner);
        }
        ExplorerXamlKind::TabItem | ExplorerXamlKind::NavPill => {
            t.orig_cr = snap(p.ctrl_corner);
        }
        ExplorerXamlKind::TabBottomLine | ExplorerXamlKind::CommandSeparator => {
            t.orig_op = snap(p.ui_opacity);
        }
    }
    t.orig_captured = true;
}

unsafe fn mux_restore_target(t: &mut SavedMuxTarget, p: &MuxDpPtrs) {
    if !t.styled || t.do_ptr.is_null() {
        return;
    }
    let do_vtbl = &**(t.do_ptr as *const *const MuxIDependencyObjectVtbl);
    let restore = |dp: *mut c_void, val: *mut c_void| {
        if dp.is_null() {
            return;
        }
        if !val.is_null() {
            let _ = (do_vtbl.set_value)(t.do_ptr, dp, val);
        } else {
            let _ = (do_vtbl.clear_value)(t.do_ptr, dp);
        }
    };
    match t.kind {
        ExplorerXamlKind::RootTransparent | ExplorerXamlKind::ChromePanelBand => {
            restore(p.panel_bg, t.orig_bg);
        }
        ExplorerXamlKind::ChromeBorderBand => {
            restore(p.border_bg, t.orig_bg);
            restore(p.border_brush, t.orig_bb);
        }
        ExplorerXamlKind::CommandBar | ExplorerXamlKind::ChromeCommandBand => {
            restore(p.ctrl_bg, t.orig_cbg);
        }
        ExplorerXamlKind::TabBottomLine | ExplorerXamlKind::CommandSeparator => {
            restore(p.ui_opacity, t.orig_op);
        }
        ExplorerXamlKind::AddressSearchPill => {
            restore(p.border_bg, t.orig_bg);
            restore(p.border_brush, t.orig_bb);
            restore(p.border_corner, t.orig_cr);
        }
        ExplorerXamlKind::TabItem | ExplorerXamlKind::NavPill => {
            restore(p.ctrl_corner, t.orig_cr);
        }
    }
    if t.theme_modified {
        let _ = mux_fe_put_theme(t.do_ptr, t.orig_theme.unwrap_or(0));
        t.theme_modified = false;
    }
    t.styled = false;
    t.last_sig = 0;
}

unsafe fn mux_apply_target(t: &mut SavedMuxTarget, p: &MuxDpPtrs, cfg: &ExplorerCfg) -> bool {
    let active = cfg.enabled && !cfg.shutdown;
    if !active {
        mux_restore_target(t, p);
        return false;
    }
    let sig = cfg.sig();
    if t.styled && t.last_sig == sig {
        return true;
    }
    if t.do_ptr.is_null() {
        return false;
    }
    mux_capture_orig(t, p);
    let want_dark_text = explorer_wants_dark_text(cfg.wallpaper_is_light, cfg.opacity);
    let target_theme = if want_dark_text { 1 } else { 2 };
    if matches!(
        t.kind,
        ExplorerXamlKind::ChromePanelBand
            | ExplorerXamlKind::ChromeBorderBand
            | ExplorerXamlKind::CommandBar
            | ExplorerXamlKind::ChromeCommandBand
            | ExplorerXamlKind::RootTransparent
    ) {
        if t.orig_theme.is_none() {
            t.orig_theme = mux_fe_get_theme(t.do_ptr);
        }
        if mux_fe_put_theme(t.do_ptr, target_theme) {
            t.theme_modified = true;
        }
    }
    let do_vtbl = &**(t.do_ptr as *const *const MuxIDependencyObjectVtbl);
    let mut applied = false;
    match t.kind {
        ExplorerXamlKind::RootTransparent => {
            if !p.panel_bg.is_null() {
                let b = mux_solid_brush(0x0000_0000);
                if !b.is_null() {
                    applied |= (do_vtbl.set_value)(t.do_ptr, p.panel_bg, b).is_ok();
                    com_release(b);
                }
            }
        }
        ExplorerXamlKind::ChromePanelBand => {
            if !p.panel_bg.is_null() {
                let b = mux_solid_brush(explorer_veil_argb(cfg));
                if !b.is_null() {
                    applied |= (do_vtbl.set_value)(t.do_ptr, p.panel_bg, b).is_ok();
                    com_release(b);
                }
            }
        }
        ExplorerXamlKind::ChromeBorderBand => {
            if !p.border_bg.is_null() {
                let b = mux_solid_brush(explorer_veil_argb(cfg));
                if !b.is_null() {
                    applied |= (do_vtbl.set_value)(t.do_ptr, p.border_bg, b).is_ok();
                    com_release(b);
                }
            }
            if !p.border_brush.is_null() {
                let b = mux_solid_brush(0x0000_0000);
                if !b.is_null() {
                    let _ = (do_vtbl.set_value)(t.do_ptr, p.border_brush, b);
                    com_release(b);
                }
            }
        }
        ExplorerXamlKind::ChromeCommandBand => {
            if !p.ctrl_bg.is_null() {
                let b = mux_solid_brush(explorer_veil_argb(cfg));
                if !b.is_null() {
                    applied |= (do_vtbl.set_value)(t.do_ptr, p.ctrl_bg, b).is_ok();
                    com_release(b);
                }
            }
        }
        ExplorerXamlKind::CommandBar => {
            if !p.ctrl_bg.is_null() {
                let b = mux_solid_brush(0x0000_0000);
                if !b.is_null() {
                    applied |= (do_vtbl.set_value)(t.do_ptr, p.ctrl_bg, b).is_ok();
                    com_release(b);
                }
            }
        }
        ExplorerXamlKind::TabBottomLine | ExplorerXamlKind::CommandSeparator => {
            if t.kind == ExplorerXamlKind::TabBottomLine || cfg.hide_command_dividers {
                if !p.ui_opacity.is_null() && !p.zero_opacity_box.is_null() {
                    applied |= (do_vtbl.set_value)(t.do_ptr, p.ui_opacity, p.zero_opacity_box).is_ok();
                }
            } else {
                mux_restore_target(t, p);
                t.last_sig = sig;
                return false;
            }
        }
        ExplorerXamlKind::AddressSearchPill => {
            let (tint, rim) = if want_dark_text {
                (0x38FF_FFFFu32, 0x3800_0000u32)
            } else {
                (0x240C_0E15u32, 0x28FF_FFFFu32)
            };
            if !p.border_bg.is_null() {
                let b = mux_solid_brush(tint);
                if !b.is_null() {
                    applied |= (do_vtbl.set_value)(t.do_ptr, p.border_bg, b).is_ok();
                    com_release(b);
                }
            }
            if !p.border_brush.is_null() {
                let b = mux_solid_brush(rim);
                if !b.is_null() {
                    let _ = (do_vtbl.set_value)(t.do_ptr, p.border_brush, b);
                    com_release(b);
                }
            }
            if !p.border_corner.is_null() && cfg.corner_radius > 0 {
                let rad = cfg.corner_radius.min(18);
                let rv = mux_ensure_corner_box(rad, p.border_corner);
                if !rv.is_null() {
                    applied |= (do_vtbl.set_value)(t.do_ptr, p.border_corner, rv).is_ok();
                }
            }
        }
        ExplorerXamlKind::TabItem | ExplorerXamlKind::NavPill => {
            if !p.ctrl_corner.is_null() && !p.border_corner.is_null() && cfg.corner_radius > 0 {
                let rad = cfg.corner_radius.min(18);
                let rv = mux_ensure_corner_box(rad, p.border_corner);
                if !rv.is_null() {
                    applied |= (do_vtbl.set_value)(t.do_ptr, p.ctrl_corner, rv).is_ok();
                }
            }
        }
    }
    t.styled = applied;
    t.last_sig = sig;
    applied
}

unsafe extern "system" fn mux_msg_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_MUX_REAPPLY {
        let force_reapply = wparam.0 != 0;
        MUX_TLS.with(|cell| {
            if let Ok(mut st) = cell.try_borrow_mut() {
                st.reapply_posted = false;
            }
        });
        if !ensure_mux_props() {
            return LRESULT(0);
        }
        let cfg = current_cfg();
        let keys: Vec<usize> = MUX_TLS.with(|cell| {
            cell.try_borrow()
                .ok()
                .map_or_else(Vec::new, |st| st.targets.keys().copied().collect())
        });
        let mut newly_styled = 0u32;
        for key in keys {
            let extracted = MUX_TLS.with(|cell| {
                let Ok(mut st) = cell.try_borrow_mut() else {
                    return None;
                };
                let dp = st.props?;
                let t = st.targets.remove(&key)?;
                Some((dp, t))
            });
            let Some((dp, mut target)) = extracted else {
                continue;
            };
            let was_styled = target.styled;
            if force_reapply {
                target.last_sig = 0;
            }
            let now_styled = mux_apply_target(&mut target, &dp, &cfg);
            if now_styled && !was_styled {
                newly_styled += 1;
            }
            let discarded = MUX_TLS.with(|cell| {
                if let Ok(mut st) = cell.try_borrow_mut() {
                    if st.props.is_some() && !st.targets.contains_key(&key) {
                        st.targets.insert(key, target);
                        return None;
                    }
                }
                Some(target)
            });
            if let Some(mut old) = discarded {
                mux_restore_target(&mut old, &dp);
                release_saved_mux_target(&mut old);
            }
        }
        let styled_count = MUX_TLS.with(|cell| {
            cell.try_borrow()
                .ok()
                .map_or(0u32, |st| st.targets.values().filter(|t| t.styled).count() as u32)
        });
        let sh_addr = EXPLORER_SHARED_ADDR.load(Ordering::Acquire);
        if sh_addr != 0 {
            let s = &*(sh_addr as *const ExplorerTapSharedState);
            s.styled_surfaces.store(styled_count, Ordering::Release);
            if newly_styled > 0 {
                s.vtc_apply_ok.fetch_add(newly_styled, Ordering::Relaxed);
            }
        }
        return LRESULT(0);
    }
    if msg == WM_MUX_CLEANUP {
        let (props, corner_boxes, drained, solid_fac) = MUX_TLS.with(|cell| {
            let Ok(mut st) = cell.try_borrow_mut() else {
                return (None, HashMap::new(), Vec::new(), std::ptr::null_mut());
            };
            let props = st.props.take();
            let cb = std::mem::take(&mut st.corner_boxes);
            let drained: Vec<_> = st.targets.drain().collect();
            st.handle_to_key.clear();
            let sf = std::mem::replace(&mut st.solid_brush_factory, std::ptr::null_mut());
            st.msg_hwnd = 0;
            st.reapply_posted = false;
            (props, cb, drained, sf)
        });
        TLS_PAINT.with(|cell| {
            if let Ok(mut st) = cell.try_borrow_mut() {
                for (_, (hdc_r, bmp_r, old_r)) in st.icon_pills.drain() {
                    if hdc_r != 0 {
                        let dc = HDC(hdc_r as *mut c_void);
                        if old_r != 0 {
                            SelectObject(dc, HGDIOBJ(old_r as *mut c_void));
                        }
                        let _ = DeleteDC(dc);
                    }
                    if bmp_r != 0 {
                        let _ = DeleteObject(HGDIOBJ(bmp_r as *mut c_void));
                    }
                }
            }
        });
        for (_, mut t) in drained {
            if let Some(ref p) = props {
                mux_restore_target(&mut t, p);
            }
            release_saved_mux_target(&mut t);
        }
        for (_, ptr) in corner_boxes {
            com_release(ptr);
        }
        if !solid_fac.is_null() {
            com_release(solid_fac);
        }
        if let Some(p) = props {
            release_mux_dp_ptrs(p);
        }
        let _ = DestroyWindow(hwnd);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn ensure_mux_msg_hwnd(ctx: &ExplorerTapContext) {
    let existing = MUX_TLS.with(|c| c.try_borrow().ok().map_or(0, |s| s.msg_hwnd));
    if existing != 0 {
        return;
    }
    let cls_w = wide_z("LiteWallExpMuxMsg");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(mux_msg_wndproc),
        lpszClassName: PCWSTR(cls_w.as_ptr()),
        ..Default::default()
    };
    let _ = RegisterClassW(&wc);
    if let Ok(hwnd) = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cls_w.as_ptr()),
        PCWSTR::null(),
        WINDOW_STYLE(0),
        0,
        0,
        0,
        0,
        Some(HWND_MESSAGE),
        None,
        None,
        None,
    ) {
        if !hwnd.0.is_null() {
            let raw = hwnd.0 as isize;
            let stored = MUX_TLS.with(|c| {
                if let Ok(mut st) = c.try_borrow_mut() {
                    if st.msg_hwnd == 0 {
                        st.msg_hwnd = raw;
                        return true;
                    }
                }
                false
            });
            if stored {
                let mut hwnds = ctx.ui_hwnds.lock().unwrap_or_else(|e| e.into_inner());
                if !hwnds.contains(&raw) {
                    hwnds.push(raw);
                }
            } else {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

fn post_mux_reapply(ctx: &ExplorerTapContext, force: bool) {
    let hwnds: Vec<isize> = ctx.ui_hwnds.lock().unwrap().clone();
    let wp = WPARAM(usize::from(force));
    for raw in hwnds {
        unsafe {
            let h = HWND(raw as *mut c_void);
            if IsWindow(Some(h)).as_bool() {
                let _ = PostMessageW(Some(h), WM_MUX_REAPPLY, wp, LPARAM(0));
            }
        }
    }
}

fn send_mux_cleanup(ctx: &ExplorerTapContext) {
    let hwnds: Vec<isize> = ctx.ui_hwnds.lock().unwrap().drain(..).collect();
    for raw in hwnds {
        unsafe {
            let h = HWND(raw as *mut c_void);
            if IsWindow(Some(h)).as_bool() {
                let mut res = 0usize;
                let _ = SendMessageTimeoutW(
                    h,
                    WM_MUX_CLEANUP,
                    WPARAM(0),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    500,
                    Some(&mut res),
                );
            }
        }
    }
}

struct ExplorerTapContext {
    diag_ptr: usize,
    shared_addr: AtomicIsize,
    shutdown: AtomicBool,
    node_info: Mutex<HashMap<u64, (String, String)>>,
    commandbar_ancestors: Mutex<HashSet<u64>>,
    details_pane_handles: Mutex<HashSet<u64>>,
    ui_hwnds: Mutex<Vec<isize>>,
    dump_budget: AtomicU32,
}

impl ExplorerTapContext {
    fn shared(&self) -> Option<&ExplorerTapSharedState> {
        let a = self.shared_addr.load(Ordering::Acquire);
        (a != 0).then(|| unsafe { &*(a as *const ExplorerTapSharedState) })
    }
}

#[repr(C)]
struct ExplorerTreeCallback {
    vtbl: *const IVisualTreeServiceCallback2Vtbl,
    refs: AtomicU32,
    ctx: Arc<ExplorerTapContext>,
}

static EXP_CALLBACK_VTBL: IVisualTreeServiceCallback2Vtbl = IVisualTreeServiceCallback2Vtbl {
    base: IUnknownVtbl {
        query_interface: etc_qi,
        add_ref: etc_add_ref,
        release: etc_release,
    },
    on_visual_tree_change: etc_on_vtc,
    on_element_state_changed: etc_on_state,
};

unsafe extern "system" fn etc_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN
        || id == IID_IVISUAL_TREE_SERVICE_CALLBACK
        || id == IID_IVISUAL_TREE_SERVICE_CALLBACK2
    {
        etc_add_ref(this);
        *ppv = this;
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}
unsafe extern "system" fn etc_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const ExplorerTreeCallback)).refs.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "system" fn etc_release(this: *mut c_void) -> u32 {
    let prev = (&*(this as *const ExplorerTreeCallback)).refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut ExplorerTreeCallback));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    prev - 1
}
unsafe extern "system" fn etc_on_state(
    _this: *mut c_void,
    _h: u64,
    _s: i32,
    _v: PCWSTR,
) -> HRESULT {
    S_OK
}

unsafe fn register_mux_inspectable(
    ctx: &ExplorerTapContext,
    insp: *mut c_void,
    handle: u64,
    kind: ExplorerXamlKind,
) {
    if insp.is_null() {
        return;
    }
    let key = canonical_iunknown_key(insp);
    let do_ptr = com_qi(insp, &IID_MUX_DEPENDENCY_OBJECT);
    if do_ptr.is_null() {
        return;
    }
    ensure_mux_msg_hwnd(ctx);
    let (inserted, post_hwnd) = MUX_TLS.with(|cell| {
        let Ok(mut st) = cell.try_borrow_mut() else {
            return (false, 0isize);
        };
        let ins = if let std::collections::hash_map::Entry::Vacant(e) = st.targets.entry(key) {
            e.insert(SavedMuxTarget::new(kind, do_ptr));
            if handle != 0 {
                st.handle_to_key.insert(handle, key);
            }
            true
        } else {
            if handle != 0 {
                st.handle_to_key.insert(handle, key);
            }
            false
        };
        let hwnd_to_post = if !st.reapply_posted && st.msg_hwnd != 0 {
            st.reapply_posted = true;
            st.msg_hwnd
        } else {
            0
        };
        (ins, hwnd_to_post)
    });
    if !inserted {
        com_release(do_ptr);
    }
    if post_hwnd != 0 {
        let _ = PostMessageW(
            Some(HWND(post_hwnd as *mut c_void)),
            WM_MUX_REAPPLY,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

fn classify_commandbar_band_kind(cls: &str, as_transparent_wrapper: bool) -> Option<ExplorerXamlKind> {
    if cls.ends_with("Grid") || cls.ends_with("StackPanel") || cls.ends_with("RelativePanel") {
        Some(if as_transparent_wrapper {
            ExplorerXamlKind::RootTransparent
        } else {
            ExplorerXamlKind::ChromePanelBand
        })
    } else if cls.ends_with("Border") {
        Some(ExplorerXamlKind::ChromeBorderBand)
    } else if cls.ends_with("CommandBarControl")
        || cls.ends_with("Control")
        || cls.contains("CommandBar")
    {
        Some(if as_transparent_wrapper {
            ExplorerXamlKind::CommandBar
        } else {
            ExplorerXamlKind::ChromeCommandBand
        })
    } else {
        None
    }
}

unsafe extern "system" fn etc_on_vtc(
    this: *mut c_void,
    relation: *const ParentChildRelation,
    element: *const VisualElement,
    mutation_type: i32,
) -> HRESULT {
    let obj = &*(this as *const ExplorerTreeCallback);
    let ctx = &obj.ctx;
    if ctx.shutdown.load(Ordering::Acquire) || GLOBAL_SHUTDOWN.load(Ordering::Acquire) {
        return S_OK;
    }
    if let Some(s) = ctx.shared() {
        s.vtc_calls.fetch_add(1, Ordering::Relaxed);
    }
    if element.is_null() {
        return S_OK;
    }
    let diag = ctx.diag_ptr as *mut c_void;
    let elem = &*element;
    let _bstr_guard = crate::BstrGuard {
        file_name: elem.src_info.file_name,
        hash: elem.src_info.hash,
        elem_type: elem.element_type,
        name: elem.name,
    };
    if mutation_type == 1 {
        ctx.node_info
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&elem.handle);
        ctx.commandbar_ancestors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&elem.handle);
        ctx.details_pane_handles
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&elem.handle);
        let removed = MUX_TLS.with(|cell| {
            cell.try_borrow_mut().ok().and_then(|mut st| {
                let key = st.handle_to_key.remove(&elem.handle)?;
                st.targets.remove(&key)
            })
        });
        if let Some(mut old) = removed {
            release_saved_mux_target(&mut old);
        }
        return S_OK;
    }
    if mutation_type != 0 {
        return S_OK;
    }
    let elem_type = borrowed_bstr_string(elem.element_type);
    let elem_name = borrowed_bstr_string(elem.name);
    let parent_handle = if !relation.is_null() {
        (*relation).parent
    } else {
        0
    };
    let (parent_type, parent_name) = if parent_handle != 0 {
        let mut nodes = ctx.node_info.lock().unwrap_or_else(|e| e.into_inner());
        let parent = nodes.get(&parent_handle).cloned().unwrap_or_default();
        if nodes.len() < 4096 {
            nodes.insert(elem.handle, (elem_type.clone(), elem_name.clone()));
        }
        parent
    } else {
        (String::new(), String::new())
    };
    let mut matched = classify_explorer_xaml_node_with_parent(
        &elem_type,
        &elem_name,
        &parent_type,
        &parent_name,
    );

    let is_details_node = elem_type.contains("DetailsPane")
        || elem_type.contains("PreviewPane")
        || elem_name.contains("DetailsPane")
        || elem_name.contains("PreviewPane");
    let under_details = if is_details_node {
        true
    } else if parent_handle != 0 {
        ctx.details_pane_handles
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&parent_handle)
    } else {
        false
    };
    if under_details {
        let mut dp_set = ctx
            .details_pane_handles
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if dp_set.len() < 1024 {
            dp_set.insert(elem.handle);
        }
        if matched.is_none() {
            matched = if elem_type.ends_with("Border") {
                Some(ExplorerXamlKind::ChromeBorderBand)
            } else if elem_type.ends_with("Grid")
                || elem_type.ends_with("StackPanel")
                || elem_type.ends_with("ScrollViewer")
                || elem_type.ends_with("RelativePanel")
                || elem_type.ends_with("NavigationView")
                || elem_type.ends_with("Page")
            {
                Some(ExplorerXamlKind::RootTransparent)
            } else if elem_type.ends_with("Control") {
                Some(ExplorerXamlKind::CommandBar)
            } else {
                None
            };
        }
    }

    if (elem_name == "FileExplorerCommandBar" || elem_name == "FileExplorerSecondaryCommandBar")
        && parent_handle != 0
        && !diag.is_null()
    {
        ctx.commandbar_ancestors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(parent_handle);
        let d_vtbl = &**(diag as *const *const IXamlDiagnosticsVtbl);
        let mut p_insp: *mut c_void = std::ptr::null_mut();
        if (d_vtbl.get_iinspectable_from_handle)(diag, parent_handle, &mut p_insp).is_ok()
            && !p_insp.is_null()
        {
            let p_cls = crate::insp_get_class_name(p_insp);
            if crate::diag_logging_enabled() {
                diag_explorer_log(&format!(
                    "CommandBarParent handle=0x{parent_handle:X} cls='{p_cls}' for='{elem_name}'"
                ));
            }
            if let Some(p_kind) = classify_commandbar_band_kind(&p_cls, false) {
                register_mux_inspectable(ctx, p_insp, parent_handle, p_kind);
            }
            com_release(p_insp);
        }
    }

    let is_cb_ancestor = ctx
        .commandbar_ancestors
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&elem.handle);
    if is_cb_ancestor {
        if crate::diag_logging_enabled() {
            diag_explorer_log(&format!(
                "VTC CommandBarAncestor type='{elem_type}' name='{elem_name}' parent_h=0x{parent_handle:X}"
            ));
        }
        if parent_handle != 0 && !diag.is_null() {
            let d_vtbl = &**(diag as *const *const IXamlDiagnosticsVtbl);
            let mut gp_insp: *mut c_void = std::ptr::null_mut();
            if (d_vtbl.get_iinspectable_from_handle)(diag, parent_handle, &mut gp_insp).is_ok()
                && !gp_insp.is_null()
            {
                let gp_cls = crate::insp_get_class_name(gp_insp);
                if crate::diag_logging_enabled() {
                    diag_explorer_log(&format!(
                        "CommandBarGrandParent handle=0x{parent_handle:X} cls='{gp_cls}'"
                    ));
                }
                if let Some(gp_kind) = classify_commandbar_band_kind(&gp_cls, true) {
                    let final_gp_kind = if gp_kind == ExplorerXamlKind::ChromeBorderBand {
                        ExplorerXamlKind::AddressSearchPill
                    } else {
                        gp_kind
                    };
                    if final_gp_kind != ExplorerXamlKind::AddressSearchPill {
                        register_mux_inspectable(ctx, gp_insp, parent_handle, final_gp_kind);
                    }
                }
                com_release(gp_insp);
            }
        }
        if matched.is_none() {
            matched = classify_commandbar_band_kind(&elem_type, false);
            if matched == Some(ExplorerXamlKind::ChromeCommandBand) {
                matched = Some(ExplorerXamlKind::CommandBar);
            }
        }
    }

    if crate::diag_logging_enabled()
        && (!elem_name.is_empty() || matched.is_some())
        && consume_cas_budget(&ctx.dump_budget)
    {
        diag_explorer_log(&format!(
            "VTC type='{elem_type}' name='{elem_name}' parent='{parent_type}:{parent_name}' match={matched:?}"
        ));
    }
    let Some(kind) = matched else {
        return S_OK;
    };
    if diag.is_null() {
        return S_OK;
    }
    let d_vtbl = &**(diag as *const *const IXamlDiagnosticsVtbl);
    let mut insp: *mut c_void = std::ptr::null_mut();
    if (d_vtbl.get_iinspectable_from_handle)(diag, elem.handle, &mut insp).is_err() || insp.is_null()
    {
        return S_OK;
    }
    register_mux_inspectable(ctx, insp, elem.handle, kind);
    com_release(insp);
    S_OK
}

// ---------- Worker Entry Point ----------

fn take_site_ptr(site: &Mutex<usize>) -> usize {
    let mut g = site.lock().unwrap_or_else(|e| e.into_inner());
    std::mem::replace(&mut *g, 0)
}

struct SiteReleaseGuard(Arc<Mutex<usize>>);

impl Drop for SiteReleaseGuard {
    fn drop(&mut self) {
        let ptr = take_site_ptr(&self.0);
        if ptr != 0 {
            unsafe {
                com_release(ptr as *mut c_void);
            }
        }
    }
}

pub(crate) fn run_explorer_tap_worker(
    vts_addr: usize,
    diag_addr: usize,
    init_data: String,
    my_gen: u32,
    site: Arc<Mutex<usize>>,
) {
    struct ComDrop(bool);
    impl Drop for ComDrop {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }
    let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let _com = ComDrop(com_hr.is_ok());
    let _site_guard = SiteReleaseGuard(site);

    struct ActiveGuard;
    impl Drop for ActiveGuard {
        fn drop(&mut self) {
            EXPLORER_WORKER_ACTIVE.store(false, Ordering::Release);
        }
    }
    let mut acquired = false;
    for _ in 0..60 {
        if EXPLORER_GENERATION.load(Ordering::Acquire) != my_gen
            || GLOBAL_SHUTDOWN.load(Ordering::Acquire)
        {
            unsafe {
                com_release(diag_addr as *mut c_void);
                com_release(vts_addr as *mut c_void);
            }
            return;
        }
        if EXPLORER_WORKER_ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            acquired = true;
            break;
        }
        wake_explorer_worker();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if !acquired {
        unsafe {
            com_release(diag_addr as *mut c_void);
            com_release(vts_addr as *mut c_void);
        }
        return;
    }
    let _active_guard = ActiveGuard;

    let vts = vts_addr as *mut c_void;
    let diag = diag_addr as *mut c_void;

    unsafe {
        (|| {
            let Some((map_name, event_name)) = parse_init_data(&init_data) else {
                diag_explorer_log("ExplorerWorker: invalid init_data");
                com_release(diag);
                com_release(vts);
                return;
            };
            let map_w = wide_z(&map_name);
            let Ok(map_handle) =
                OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(map_w.as_ptr()))
            else {
                diag_explorer_log(&format!("ExplorerWorker: OpenFileMappingW('{map_name}') failed"));
                com_release(diag);
                com_release(vts);
                return;
            };
            let _map_guard = HandleGuard(map_handle);
            let view = MapViewOfFile(map_handle, FILE_MAP_ALL_ACCESS, 0, 0, 128);
            if view.Value.is_null() {
                com_release(diag);
                com_release(vts);
                return;
            }
            let _view_guard = MappingViewGuard(view);
            let shared = &*(view.Value as *const ExplorerTapSharedState);
            if shared.magic != EXPLORER_TAP_SHARED_MAGIC
                || shared.version.load(Ordering::Acquire) != EXPLORER_TAP_SHARED_VERSION
            {
                diag_explorer_log("ExplorerWorker: magic/version mismatch");
                com_release(diag);
                com_release(vts);
                return;
            }
            let ev_w = wide_z(&event_name);
            let Ok(config_event) = OpenEventW(
                EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                false,
                PCWSTR(ev_w.as_ptr()),
            ) else {
                diag_explorer_log("ExplorerWorker: OpenEventW failed");
                com_release(diag);
                com_release(vts);
                return;
            };
            let _ev_guard = HandleGuard(config_event);

            let Ok(shutdown_wake) = CreateEventW(None, true, false, None) else {
                com_release(diag);
                com_release(vts);
                return;
            };
            let _wake_guard = HandleGuard(shutdown_wake);
            EXPLORER_WAKE_EVENT.store(shutdown_wake.0 as isize, Ordering::Release);
            EXPLORER_SHARED_ADDR.store(view.Value as isize, Ordering::Release);

            // Load initial config BEFORE AdviseVisualTreeChange so the initial tree dump
            // is styled immediately rather than seeing default enabled=false!
            let init_snap = ExplorerCfg::from_shared(shared);
            *active_cfg_lock().lock().unwrap() = init_snap;
            EXPLORER_HOOKS_ACTIVE.store(init_snap.enabled && !init_snap.shutdown, Ordering::Release);

            // Install pure-Rust safe IAT/Delay-IAT hooks for DirectUI/UxTheme/GDI/DWM!
            let _ = install_explorer_hooks();

            let ctx = Arc::new(ExplorerTapContext {
                diag_ptr: diag as usize,
                shared_addr: AtomicIsize::new(view.Value as isize),
                shutdown: AtomicBool::new(false),
                node_info: Mutex::new(HashMap::new()),
                commandbar_ancestors: Mutex::new(HashSet::new()),
                details_pane_handles: Mutex::new(HashSet::new()),
                ui_hwnds: Mutex::new(Vec::new()),
                dump_budget: AtomicU32::new(260),
            });
            OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
            let callback = Box::into_raw(Box::new(ExplorerTreeCallback {
                vtbl: &EXP_CALLBACK_VTBL,
                refs: AtomicU32::new(1),
                ctx: Arc::clone(&ctx),
            }));
            let vtbl = &**(vts as *const *const IVisualTreeServiceVtbl);
            let advise_hr = (vtbl.advise_visual_tree_change)(vts, callback as *mut c_void);
            shared.diag_advise_hr.store(advise_hr.0, Ordering::Release);
            let winui_ok = advise_hr.is_ok()
                || shared.vtc_calls.load(Ordering::Acquire) > 0
                || shared.styled_surfaces.load(Ordering::Acquire) > 0;
            shared.winui_attached.store(u32::from(winui_ok), Ordering::Release);
            shared.tap_attached.store(1, Ordering::Release);
            diag_explorer_log(&format!(
                "WinUI3 AdviseVisualTreeChange hr=0x{:08X} winui_ok={winui_ok} init_en={} init_style={}",
                advise_hr.0 as u32, init_snap.enabled, init_snap.style
            ));

            let mut current_rt_pid = 0u32;
            let mut runtime_proc: Option<HandleGuard> = None;
            let mut last_seq = init_snap.seq;
            let mut last_sig = init_snap.sig();
            let mut last_reassert = shared.reassert_seq.load(Ordering::Acquire);
            let is_shell_proc = is_shell_explorer_process();
            let mut empty_cab_ticks = 0u32;
            if init_snap.enabled && !init_snap.shutdown {
                if let Ok(mut cabs) = styled_cabinets().lock() {
                    cabs.clear();
                }
                let styled_n = apply_all_open_explorer_windows(&init_snap, true);
                shared.styled_windows.store(styled_n, Ordering::Release);
                post_mux_reapply(&ctx, true);
            }
            shared.applied_seq.store(init_snap.seq, Ordering::Release);

            loop {
                if GLOBAL_SHUTDOWN.load(Ordering::Acquire)
                    || EXPLORER_GENERATION.load(Ordering::Acquire) != my_gen
                    || shared.shutdown.load(Ordering::Acquire) != 0
                {
                    break;
                }
                let rt_pid = shared.runtime_pid.load(Ordering::Acquire);
                if rt_pid != 0 && rt_pid != current_rt_pid {
                    runtime_proc = OpenProcess(PROCESS_SYNCHRONIZE, false, rt_pid)
                        .ok()
                        .map(HandleGuard);
                    current_rt_pid = rt_pid;
                }
                let mut snap = ExplorerCfg::from_shared(shared);
                if snap.shutdown {
                    break;
                }
                if snap.seq != last_seq {
                    snap = ExplorerCfg::from_shared(shared);
                    last_seq = snap.seq;
                    *active_cfg_lock().lock().unwrap_or_else(|e| e.into_inner()) = snap;
                    EXPLORER_HOOKS_ACTIVE.store(snap.enabled && !snap.shutdown, Ordering::Release);
                    if snap.enabled && !snap.shutdown {
                        let _ = install_explorer_hooks();
                    }
                    if let Ok(mut cabs) = styled_cabinets().lock() {
                        cabs.clear();
                    }
                    ctx.ui_hwnds
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .retain(|&raw| IsWindow(Some(HWND(raw as *mut c_void))).as_bool());
                    let sig = snap.sig();
                    let sig_changed = sig != last_sig;
                    if sig_changed {
                        last_sig = sig;
                    }
                    if snap.enabled && !snap.shutdown {
                        post_mux_reapply(&ctx, true);
                    }
                    let styled_n = apply_all_open_explorer_windows(&snap, snap.enabled && !snap.shutdown || sig_changed);
                    shared.styled_windows.store(styled_n, Ordering::Release);
                    shared.applied_seq.store(snap.seq, Ordering::Release);
                }
                let reassert = shared.reassert_seq.load(Ordering::Acquire);
                if reassert != last_reassert {
                    last_reassert = reassert;
                    if snap.enabled && !snap.shutdown {
                        let _ = install_explorer_hooks();
                        if let Ok(mut cabs) = styled_cabinets().lock() {
                            cabs.retain(|&raw| IsWindow(Some(HWND(raw as *mut c_void))).as_bool());
                        }
                        ctx.ui_hwnds
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .retain(|&raw| IsWindow(Some(HWND(raw as *mut c_void))).as_bool());
                        // Re-assert WinUI 3 brushes overwritten by WindowNotFocused without RDW_ERASE flash.
                        post_mux_reapply(&ctx, true);
                        let styled_n = apply_all_open_explorer_windows(&snap, false);
                        shared.styled_windows.store(styled_n, Ordering::Release);
                    }
                }

                let poll_dead = runtime_proc.is_none()
                    && current_rt_pid != 0
                    && shared.enabled.load(Ordering::Acquire) != 0;
                let timeout_ms = if poll_dead || !is_shell_proc {
                    1000
                } else {
                    INFINITE
                };
                let mut handles = Vec::with_capacity(3);
                handles.push(config_event);
                handles.push(shutdown_wake);
                if let Some(ref ph) = runtime_proc {
                    handles.push(ph.0);
                }
                let wait = WaitForMultipleObjects(&handles, false, timeout_ms);
                let rt_exited_poll = wait == WAIT_TIMEOUT
                    && poll_dead
                    && !crate::is_runtime_pid_alive(current_rt_pid);
                if !rt_exited_poll && wait == WAIT_OBJECT_0 {
                    continue;
                }
                if !rt_exited_poll && wait == WAIT_TIMEOUT {
                    if !is_shell_proc {
                        if own_process_has_cabinet_window() {
                            empty_cab_ticks = 0;
                        } else {
                            empty_cab_ticks = empty_cab_ticks.saturating_add(1);
                            if empty_cab_ticks >= 2 {
                                diag_explorer_log("Factory Explorer has no CabinetWClass -> exiting worker cleanly");
                                break;
                            }
                        }
                    }
                    continue;
                }
                if rt_exited_poll || (runtime_proc.is_some() && wait.0 == WAIT_OBJECT_0.0 + 2) {
                    diag_explorer_log("Runtime exited -> auto-restoring File Explorer and exiting worker");
                    shared.runtime_pid.store(0, Ordering::Release);
                    shared.enabled.store(0, Ordering::Release);
                    break;
                }
                break;
            }

            let is_handoff = EXPLORER_GENERATION.load(Ordering::Acquire) != my_gen
                && !GLOBAL_SHUTDOWN.load(Ordering::Acquire)
                && shared.shutdown.load(Ordering::Acquire) == 0;
            if !is_handoff {
                EXPLORER_HOOKS_ACTIVE.store(false, Ordering::Release);
                if let Ok(mut cabs) = styled_cabinets().lock() {
                    cabs.clear();
                }
                let off = ExplorerCfg::default();
                *active_cfg_lock().lock().unwrap() = off;
                let _ = apply_all_open_explorer_windows(&off, true);
            }
            ctx.shutdown.store(true, Ordering::Release);
            if winui_ok {
                let _ = (vtbl.unadvise_visual_tree_change)(vts, callback as *mut c_void);
            }
            send_mux_cleanup(&ctx);
            if !is_handoff {
                remove_explorer_hooks();
            }
            ctx.shared_addr.store(0, Ordering::Release);
            if !is_handoff {
                EXPLORER_SHARED_ADDR.store(0, Ordering::Release);
                EXPLORER_WAKE_EVENT.store(0, Ordering::Release);
            }
            etc_release(callback as *mut c_void);
            com_release(diag);
            com_release(vts);
            if !is_handoff {
                shared.styled_windows.store(0, Ordering::Release);
                shared.styled_surfaces.store(0, Ordering::Release);
                shared.winui_attached.store(0, Ordering::Release);
                shared.tap_attached.store(0, Ordering::Release);
                diag_explorer_log("ExplorerWorker exited cleanly");
            } else {
                diag_explorer_log("ExplorerWorker handing off cleanly to newer endpoint");
            }
        })();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_shared_state_layout() {
        assert_eq!(std::mem::size_of::<ExplorerTapSharedState>(), 128);
        assert_eq!(
            std::mem::offset_of!(ExplorerTapSharedState, shutdown),
            52
        );
        assert_eq!(
            std::mem::offset_of!(ExplorerTapSharedState, reassert_seq),
            104
        );
        assert_eq!(EXPLORER_TAP_SHARED_MAGIC, 0x4C57_4558);
        assert_eq!(EXPLORER_TAP_SHARED_VERSION, 9);
    }

    #[test]
    fn explorer_veil_argb_is_pure_crystal_at_zero_and_tints_above() {
        let mut cfg = ExplorerCfg {
            enabled: true,
            style: 0,
            opacity: 0,
            adaptive_tint_rgb: 0xFFFFFF,
            ..ExplorerCfg::default()
        };
        assert_eq!(explorer_veil_argb(&cfg), 0x0000_0000);
        cfg.opacity = 14;
        let low = explorer_veil_argb(&cfg);
        assert!((low >> 24) > 0 && (low >> 24) <= 40);
        assert!(((low >> 16) & 0xFF) <= 34);
        cfg.wallpaper_is_light = true;
        let low_light = explorer_veil_argb(&cfg);
        assert!((low_light >> 24) >= 44 && (low_light >> 24) > (low >> 24));
        cfg.wallpaper_is_light = false;
        cfg.opacity = 100;
        let hi = explorer_veil_argb(&cfg);
        assert_eq!((hi >> 24) & 0xFF, 196);
    }

    #[test]
    fn explorer_text_contrast_adapts_for_light_and_dark_surfaces() {
        assert!(explorer_wants_dark_text(true, 14));
        assert!(explorer_wants_dark_text(true, 69));
        assert!(!explorer_wants_dark_text(true, 70));
        assert!(!explorer_wants_dark_text(false, 14));

        // White neutral text on light surface becomes crisp dark ink.
        let (r, g, b) = adapt_explorer_text_rgb(0x00FF_FFFF, true);
        assert_eq!((r, g, b), (16, 16, 16));
        // Dark neutral text on dark surface becomes crisp white ink.
        let (r2, g2, b2) = adapt_explorer_text_rgb(0x0018_1818, false);
        assert_eq!((r2, g2, b2), (231, 231, 231));
        // Already-contrasting text stays untouched.
        assert_eq!(adapt_explorer_text_rgb(0x0010_1010, true), (16, 16, 16));
        assert_eq!(adapt_explorer_text_rgb(0x00F0_F0F0, false), (240, 240, 240));
        // Saturated accent color (COLORREF BGR: blue hyperlink) stays preserved.
        assert_eq!(adapt_explorer_text_rgb(0x00FF_6600, true), (0, 102, 255));
        assert_eq!(adapt_explorer_text_rgb(0x00FF_6600, false), (0, 102, 255));

        assert_eq!(std::mem::size_of::<DttOpts>(), 72);
        assert_eq!(adapt_explorer_colorref(0x00DE_DEDE, true), 0x0021_2121);
        assert_eq!(adapt_explorer_colorref(0x00FF_FFFF, true), 0x0010_1010);
        assert_eq!(adapt_explorer_colorref(0x00FF_6600, true), 0x00FF_6600);
        assert_eq!(explorer_dwm_dark_mode_value(true, 14), 0);
        assert_eq!(explorer_dwm_dark_mode_value(true, 70), 1);
        assert_eq!(explorer_dwm_dark_mode_value(false, 14), 1);
    }

    #[test]
    fn dtt_flag_helpers_fix_calcrect_and_build_white_mask_flags() {
        assert!(dtt_is_calcrect(0x0400, 0));
        assert!(dtt_is_calcrect(0, DTT_CALCRECT));
        assert!(!dtt_is_calcrect(0x0800, 0x0400));
        let in_flags = DTT_BORDERCOLOR
            | DTT_SHADOWCOLOR
            | DTT_SHADOWTYPE
            | DTT_COLORPROP
            | DTT_STATEID
            | DTT_GLOWSIZE
            | DTT_COMPOSITED;
        let out_flags = dtt_white_mask_flags(in_flags);
        assert_eq!(out_flags, DTT_STATEID | DTT_TEXTCOLOR);
    }

    #[test]
    fn classifies_winui3_explorer_nodes() {
        assert_eq!(
            classify_explorer_xaml_node("Microsoft.UI.Xaml.Controls.Grid", "PART_LayoutRoot"),
            Some(ExplorerXamlKind::RootTransparent)
        );
        assert_eq!(
            classify_explorer_xaml_node(
                "Microsoft.UI.Xaml.Controls.Grid",
                "NavigationBarControlGrid"
            ),
            Some(ExplorerXamlKind::ChromePanelBand)
        );
        assert_eq!(
            classify_explorer_xaml_node(
                "Microsoft.UI.Xaml.Controls.Grid",
                "TabContainerGrid"
            ),
            Some(ExplorerXamlKind::ChromePanelBand)
        );
        assert_eq!(
            classify_explorer_xaml_node(
                "Microsoft.UI.Xaml.Controls.CommandBar",
                "FileExplorerCommandBar"
            ),
            Some(ExplorerXamlKind::CommandBar)
        );
        assert_eq!(
            classify_explorer_xaml_node(
                "Microsoft.UI.Xaml.Controls.CommandBar",
                "FileExplorerSecondaryCommandBar"
            ),
            Some(ExplorerXamlKind::CommandBar)
        );
        assert_eq!(
            classify_explorer_xaml_node(
                "FileExplorerExtensions.CommandBarControl",
                "CommandBarControl"
            ),
            Some(ExplorerXamlKind::CommandBar)
        );
        assert_eq!(
            classify_explorer_xaml_node(
                "Microsoft.UI.Xaml.Controls.CommandBar",
                "NavigationCommands"
            ),
            Some(ExplorerXamlKind::CommandBar)
        );
        assert_eq!(
            classify_explorer_xaml_node(
                "Microsoft.UI.Xaml.Controls.Grid",
                "FileExplorerCommandBar"
            ),
            Some(ExplorerXamlKind::RootTransparent)
        );
        assert_eq!(
            classify_explorer_xaml_node(
                "Microsoft.UI.Xaml.Controls.Border",
                "FileExplorerCommandBar"
            ),
            None
        );
        assert_eq!(
            classify_explorer_xaml_node(
                "Microsoft.UI.Xaml.Controls.Grid",
                "FileExplorerAddressBarGrid"
            ),
            Some(ExplorerXamlKind::RootTransparent)
        );
        assert_eq!(
            classify_explorer_xaml_node(
                "Microsoft.UI.Xaml.Controls.AppBarSeparator",
                "Separator"
            ),
            Some(ExplorerXamlKind::CommandSeparator)
        );
        assert_eq!(
            classify_explorer_xaml_node("Microsoft.UI.Xaml.Controls.Border", "BorderElement"),
            Some(ExplorerXamlKind::AddressSearchPill)
        );
        assert_eq!(
            classify_explorer_xaml_node("Microsoft.UI.Xaml.Controls.TabViewItem", "Item"),
            Some(ExplorerXamlKind::TabItem)
        );
        assert_eq!(
            classify_explorer_xaml_node("Microsoft.UI.Xaml.Controls.TextBlock", "Title"),
            None
        );
        assert_eq!(
            classify_explorer_xaml_node("Microsoft.UI.Xaml.Controls.TextBlock", "ChevronIcon"),
            None
        );
        assert_eq!(
            classify_explorer_xaml_node("Microsoft.UI.Xaml.Controls.TextBlock", "StatusGlyph"),
            None
        );
        assert_eq!(
            classify_explorer_xaml_node("Microsoft.UI.Xaml.Controls.Grid", "CommandBarControlRootGrid"),
            Some(ExplorerXamlKind::RootTransparent)
        );
        assert_eq!(
            classify_explorer_xaml_node("Microsoft.UI.Xaml.Controls.Grid", "NormalModeGrid"),
            Some(ExplorerXamlKind::RootTransparent)
        );
        assert_eq!(
            classify_explorer_xaml_node("Microsoft.UI.Xaml.Controls.TabView", "TabView"),
            Some(ExplorerXamlKind::CommandBar)
        );
        assert_eq!(
            classify_explorer_xaml_node_with_parent(
                "Microsoft.UI.Xaml.Controls.Grid",
                "ContentRoot",
                "Microsoft.UI.Xaml.Controls.CommandBar",
                "FileExplorerCommandBar",
            ),
            Some(ExplorerXamlKind::RootTransparent)
        );
        assert_eq!(
            classify_explorer_xaml_node_with_parent(
                "Microsoft.UI.Xaml.Controls.Grid",
                "ContentRoot",
                "Microsoft.UI.Xaml.Controls.Button",
                "MoreButton",
            ),
            None
        );
        assert_eq!(
            classify_explorer_xaml_node_with_parent(
                "Microsoft.UI.Xaml.Controls.Grid",
                "TitleBarGrid",
                "Microsoft.UI.Xaml.Controls.Grid",
                "Root",
            ),
            Some(ExplorerXamlKind::RootTransparent)
        );
        assert_eq!(
            classify_explorer_xaml_node_with_parent(
                "Microsoft.UI.Xaml.Controls.Border",
                "BackgroundBorder",
                "Microsoft.UI.Xaml.Controls.Grid",
                "Root",
            ),
            Some(ExplorerXamlKind::ChromeBorderBand)
        );
        assert_eq!(
            classify_explorer_xaml_node_with_parent(
                "Microsoft.UI.Xaml.Controls.Grid",
                "ContentRoot",
                "Microsoft.UI.Xaml.Controls.Grid",
                "LayoutRoot",
            ),
            Some(ExplorerXamlKind::RootTransparent)
        );
    }

    #[test]
    fn normalize_theme_class_strips_darkmode_prefixes() {
        assert_eq!(normalize_theme_class("Progress"), "Progress");
        assert_eq!(normalize_theme_class("ItemsView::Progress"), "Progress");
        assert_eq!(normalize_theme_class("DarkMode_ItemsView::Progress"), "Progress");
        assert_eq!(normalize_theme_class("DarkMode_Explorer::ScrollBar"), "ScrollBar");
    }

    #[test]
    fn drive_bar_shapes_produce_visible_distinct_pixels() {
        let pill = render_drive_bar_rgba(120, 14, DRIVE_PILL, true, 1, false);
        let seg = render_drive_bar_rgba(120, 14, DRIVE_SEGMENTED, true, 1, false);
        let min = render_drive_bar_rgba(120, 14, DRIVE_MINIMAL, true, 1, false);
        let ang = render_drive_bar_rgba(120, 14, DRIVE_ANGLED, true, 1, false);
        let count_opaque = |px: &[u32]| px.iter().filter(|&&c| (c >> 24) > 32).count();
        assert!(count_opaque(&pill) > count_opaque(&min));
        assert!(count_opaque(&pill) != count_opaque(&seg));
        assert!(count_opaque(&ang) > 100);
        // Low-space error state paints red tint.
        let err = render_drive_bar_rgba(60, 14, DRIVE_PILL, true, 2, false);
        let mid = err[7 * 60 + 30];
        assert!(((mid >> 16) & 0xFF) > (mid & 0xFF));
    }

    #[test]
    fn take_site_ptr_clears_once_and_is_idempotent() {
        let slot = Mutex::new(0x1234_5678usize);
        assert_eq!(take_site_ptr(&slot), 0x1234_5678usize);
        assert_eq!(take_site_ptr(&slot), 0);
        assert_eq!(*slot.lock().unwrap(), 0);
    }

    #[test]
    fn details_and_preview_panes_classify_for_crystal_glass() {
        assert_eq!(
            classify_explorer_xaml_node_with_parent(
                "FileExplorerExtensions.DetailsPaneControl",
                "DetailsPane",
                "Microsoft.UI.Xaml.Controls.Grid",
                "PART_LayoutRoot",
            ),
            Some(ExplorerXamlKind::CommandBar)
        );
        assert_eq!(
            classify_explorer_xaml_node_with_parent(
                "Microsoft.UI.Xaml.Controls.Grid",
                "DetailsPaneGrid",
                "Microsoft.UI.Xaml.Controls.ContentPresenter",
                "",
            ),
            Some(ExplorerXamlKind::ChromePanelBand)
        );
        assert_eq!(
            classify_explorer_xaml_node_with_parent(
                "Microsoft.UI.Xaml.Controls.Border",
                "PreviewPaneRoot",
                "Microsoft.UI.Xaml.Controls.Grid",
                "LayoutRoot",
            ),
            Some(ExplorerXamlKind::ChromeBorderBand)
        );
    }
}
