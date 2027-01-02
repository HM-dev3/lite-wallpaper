//! In-process Windows 11 Start Menu & Search Host XAML Diagnostics TAP styler.
//! Loaded inside `StartMenuExperienceHost.exe` (`"start|<map>|<event>"`) or
//! `SearchHost.exe` (`"search|<map>|<event>"`) via `InitializeXamlDiagnosticsEx`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{AgileReference, Interface, GUID, HRESULT, HSTRING, PCSTR, PCWSTR};
use windows::Foundation::Uri;
use windows::System::{DispatcherQueue, DispatcherQueueHandler, DispatcherQueuePriority};
use windows::Win32::Foundation::{
    HANDLE, HWND, POINT, S_OK, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{MapViewOfFile, OpenFileMappingW, FILE_MAP_ALL_ACCESS};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, GetCurrentThreadId, OpenEventW, OpenProcess, SetEvent,
    WaitForMultipleObjects, EVENT_MODIFY_STATE, INFINITE, PROCESS_SYNCHRONIZE,
    SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
use windows::UI::Color;
use windows::UI::Core::{CoreDispatcher, CoreDispatcherPriority, DispatchedHandler};

use crate::{
    borrowed_bstr_string, boxed_double, canonical_iunknown_key, com_add_ref, com_qi, com_release,
    do_get_value, do_set_value, fe_get_actual_size, fe_get_name, glass_fallback_argb,
    insp_get_class_name, is_ui_element, liquid_glass_brush, liquid_rim_brush, parse_init_data,
    prismatic_rim_brush, resolve_handle_for_inspectable, ro_get_static, set_boxed_thickness_dp,
    set_brush_dp, set_corner_radius_dp, set_solid_brush_dp, set_type_matched_brush_dp, solid_brush,
    static_get_dp, ui_is_visible, ui_origin_in_visual, vth_get_child, vth_get_children_count, vth_get_parent, wide_z,
    xaml_reader_load, BstrGuard, HandleGuard, IDependencyObject2Vtbl, IDependencyObjectVtbl,
    IDependencyPropertyChangedCallbackVtbl, IUnknownVtbl, IVisualTreeServiceCallback2Vtbl,
    IVisualTreeServiceVtbl, IXamlDiagnosticsVtbl, MappingViewGuard, ParentChildRelation,
    PropSnapshot, VisualElement, GLOBAL_SHUTDOWN, IID_IBORDER_STATICS, IID_ICONTROL_STATICS,
    IID_IDEPENDENCY_OBJECT, IID_IDEPENDENCY_OBJECT2, IID_IDEPENDENCY_PROPERTY_CHANGED_CALLBACK,
    IID_IDEPENDENCY_PROPERTY_STATICS, IID_IFRAMEWORK_ELEMENT_STATICS, IID_IGRID_STATICS2,
    IID_IINSPECTABLE, IID_IPANEL_STATICS, IID_IUI_ELEMENT_STATICS, IID_IUNKNOWN,
    IID_IVISUAL_TREE_HELPER_STATICS, IID_IVISUAL_TREE_SERVICE_CALLBACK,
    IID_IVISUAL_TREE_SERVICE_CALLBACK2, OBJECT_COUNT,
};

const E_POINTER: HRESULT = HRESULT(-2147467261); // 0x80004003
const E_NOINTERFACE: HRESULT = HRESULT(-2147467262); // 0x80004002

pub(crate) const START_TAP_SHARED_MAGIC: u32 = 0x4C57_534D; // 'LWSM'
pub(crate) const START_TAP_SHARED_VERSION: u32 = 35;

const STYLE_CLEAR: u32 = 0;
const STYLE_GLASS: u32 = 1;
const STYLE_DOCKED: u32 = 2;
const STYLE_BENTO: u32 = 3;
const STYLE_FRAME: u32 = 4;
const STYLE_OBSIDIAN: u32 = 5;

const IID_WEBVIEW2_STANDALONE_IWEBVIEW2: GUID =
    GUID::from_u128(0x59C47E46_CC96_525F_A17C_2C213F988447);
const IID_ICORE_WEBVIEW2_CONTROLLER2: GUID =
    GUID::from_u128(0x0069C40B_2E8A_513F_9D9D_E0C2B64F7200);
const IID_TYPED_EVENT_HANDLER_WV2_NAV_COMPLETED: GUID =
    GUID::from_u128(0x1C439287_E177_5C29_AF4C_80EF85537A18);

const SIZE_STANDARD: u32 = 1;
const SIZE_WIDE: u32 = 2;

const PROP_VISIBILITY: u8 = 1;
const PROP_OPACITY: u8 = 2;
const PROP_PANEL_BG: u8 = 3;
const PROP_BORDER_BG: u8 = 4;
const PROP_CTRL_BG: u8 = 5;

#[repr(C)]
pub(crate) struct StartTapSharedState {
    pub(crate) magic: u32,
    pub(crate) version: AtomicU32,
    pub(crate) seq: AtomicU32,
    pub(crate) enabled: AtomicU32,
    pub(crate) style: AtomicU32,
    pub(crate) opacity: AtomicU32,
    pub(crate) corner_radius: AtomicU32,
    pub(crate) size: AtomicU32,
    pub(crate) hide_recommended: AtomicU32,
    pub(crate) hide_all_apps: AtomicU32,
    pub(crate) hide_search: AtomicU32,
    pub(crate) hide_footer: AtomicU32,
    pub(crate) shutdown: AtomicU32,
    pub(crate) tap_attached: AtomicU32,
    pub(crate) styled_surfaces: AtomicU32,
    pub(crate) applied_seq: AtomicU32,
    pub(crate) last_hr: AtomicI32,
    pub(crate) runtime_pid: AtomicU32,
    pub(crate) vtc_calls: AtomicU32,
    pub(crate) vtc_apply_ok: AtomicU32,
    pub(crate) diag_advise_hr: AtomicI32,
    pub(crate) float_gap: AtomicU32,
    pub(crate) adaptive_tint_rgb: AtomicU32,
    pub(crate) wallpaper_is_light: AtomicU32,
    pub(crate) _reserved_slot: AtomicU32,
    pub(crate) power_buttons: AtomicU32,
    pub(crate) card_left_dip_x10: AtomicI32,
    pub(crate) card_top_dip_x10: AtomicI32,
    pub(crate) card_right_dip_x10: AtomicI32,
    pub(crate) card_bottom_dip_x10: AtomicI32,
    pub(crate) card_rect_valid: AtomicU32,
    pub(crate) _reserved: [u32; 1],
}
const _: () = assert!(std::mem::size_of::<StartTapSharedState>() == 128);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SafeStartDims {
    pub(crate) menu_w: f64,
    pub(crate) frame_root_w: f64,
    pub(crate) flex_frame_w: f64,
    pub(crate) menu_h: f64,
    pub(crate) frame_root_h: f64,
    pub(crate) flex_frame_h: f64,
    pub(crate) clamp_compact_height: bool,
}

pub(crate) fn compute_safe_start_dims(
    style: u32,
    size: u32,
    hide_search: bool,
    hide_footer: bool,
    host_avail: Option<(f64, f64)>,
    companion_w: Option<f64>,
) -> SafeStartDims {
    let is_floating = style == STYLE_BENTO;
    let is_obsidian = style == STYLE_OBSIDIAN;
    let target_w: f64 = if is_floating {
        match size {
            SIZE_WIDE => 840.0,
            SIZE_STANDARD => 740.0,
            _ => 680.0,
        }
    } else if is_obsidian {
        match size {
            SIZE_WIDE => 700.0,
            SIZE_STANDARD => 600.0,
            _ => 540.0,
        }
    } else {
        match size {
            SIZE_WIDE => 760.0,
            SIZE_STANDARD => 640.0,
            _ => 580.0,
        }
    };
    let base_h: f64 = if is_floating {
        match size {
            SIZE_WIDE => 600.0,
            SIZE_STANDARD => 540.0,
            _ => match (hide_search, hide_footer) {
                (true, true) => 415.0,
                (false, true) => 455.0,
                (true, false) => 475.0,
                (false, false) => 520.0,
            },
        }
    } else {
        match size {
            SIZE_WIDE => 600.0,
            SIZE_STANDARD => 540.0,
            _ => match (hide_search, hide_footer) {
                (true, true) => 410.0,
                (false, true) => 440.0,
                (true, false) => 460.0,
                (false, false) => 505.0,
            },
        }
    };
    let extra_h: f64 = if is_floating { 24.0 } else { 0.0 };
    if let Some(cw) = companion_w.filter(|&w| w.is_finite() && w > 0.0) {
        let reserve = cw.max(240.0) + 28.0;
        let (menu_w, frame_root_w, flex_frame_w) =
            if let Some((avail_w, _avail_h)) = host_avail.filter(|&(aw, ah)| aw >= 320.0 && ah >= 240.0)
            {
                let room = (avail_w - reserve).max(320.0);
                let mw = target_w.min(room);
                let needed = (mw + reserve).min(avail_w);
                (mw, needed, needed)
            } else {
                (target_w, target_w + reserve, target_w + reserve)
            };
        return SafeStartDims {
            menu_w,
            frame_root_w,
            flex_frame_w,
            menu_h: base_h,
            frame_root_h: base_h + 32.0 + extra_h,
            flex_frame_h: base_h + 48.0 + extra_h,
            clamp_compact_height: false,
        };
    }
    if let Some((avail_w, avail_h)) = host_avail {
        if avail_w >= 320.0 && avail_h >= 240.0 {
            let menu_w = target_w.min((avail_w - 32.0).max(320.0));
            let frame_root_w = (menu_w + 32.0).min(avail_w);
            let flex_frame_w = (menu_w + 64.0).min(avail_w);
            let menu_h = base_h.min((avail_h - 24.0).max(240.0));
            let frame_root_h = (menu_h + 32.0 + extra_h).min(avail_h);
            let flex_frame_h = (menu_h + 48.0 + extra_h).min(avail_h);
            return SafeStartDims {
                menu_w,
                frame_root_w,
                flex_frame_w,
                menu_h,
                frame_root_h,
                flex_frame_h,
                clamp_compact_height: true,
            };
        }
    }
    SafeStartDims {
        menu_w: target_w,
        frame_root_w: target_w + 32.0,
        flex_frame_w: target_w + 64.0,
        menu_h: base_h,
        frame_root_h: base_h + 32.0 + extra_h,
        flex_frame_h: base_h + 48.0 + extra_h,
        clamp_compact_height: true,
    }
}

unsafe fn find_own_start_core_window() -> Option<HWND> {
    let cls = wide_z("Windows.UI.Core.CoreWindow");
    let title = wide_z("Start");
    let hwnd = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR(title.as_ptr())).ok()?;
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == GetCurrentProcessId() {
        Some(hwnd)
    } else {
        None
    }
}

unsafe fn monitor_work_area_dips() -> Option<(f64, f64)> {
    let start_hwnd = find_own_start_core_window();
    let mon = match start_hwnd {
        Some(hwnd) => MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
        None => MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
    };
    if mon.0.is_null() {
        return None;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(mon, &mut info).as_bool() {
        return None;
    }
    let px_w = (info.rcWork.right - info.rcWork.left).max(0) as f64;
    let px_h = (info.rcWork.bottom - info.rcWork.top).max(0) as f64;
    if px_w <= 0.0 || px_h <= 0.0 {
        return None;
    }
    type GetDpiForWindowFn = unsafe extern "system" fn(HWND) -> u32;
    type GetDpiForSystemFn = unsafe extern "system" fn() -> u32;
    let u32_mod = GetModuleHandleW(windows::core::w!("user32.dll")).ok();
    let dpi_from_win = start_hwnd.and_then(|hwnd| {
        u32_mod.as_ref().and_then(|m| {
            GetProcAddress(*m, PCSTR(c"GetDpiForWindow".as_ptr().cast()))
                .map(|p| std::mem::transmute::<usize, GetDpiForWindowFn>(p as usize)(hwnd))
                .filter(|&d| d >= 96)
        })
    });
    let dpi = dpi_from_win
        .or_else(|| {
            u32_mod.as_ref().and_then(|m| {
                GetProcAddress(*m, PCSTR(c"GetDpiForSystem".as_ptr().cast()))
                    .map(|p| std::mem::transmute::<usize, GetDpiForSystemFn>(p as usize)())
                    .filter(|&d| d >= 96)
            })
        })
        .unwrap_or(96);
    let scale = f64::from(dpi) / 96.0;
    Some((px_w / scale, px_h / scale))
}

/// Widest plausible Phone Link companion pane (DIPs). Anything wider is the Start
/// frame itself, never a docked companion.
const MAX_COMPANION_W: f64 = 520.0;
const MIN_UNNAMED_COMPANION_W: f64 = 160.0;

/// Elements that make up (or contain) the main Start menu and must never be
/// mistaken for the Phone Link companion pane.
fn is_start_main_chrome(name: &str, class: &str) -> bool {
    matches!(
        name,
        "MainMenu"
            | "StartDropShadow"
            | "DropShadowDismissTarget"
            | "MainMenuHighContrastBorder"
            | "MaxHeightEnforcer"
            | "CloseStartAccessibleButton"
            | "AnimationRoot"
            | "FrameRoot"
            | "RootGrid"
            | "StartInnerFrame"
            | "AcrylicBorder"
            | "AcrylicOverlay"
            | "NavPanePlaceholder"
            | "TopLevelHeader"
    ) || class.ends_with("StartBlendedFlexFrame")
        || class.ends_with("StartSizingFrame")
}

unsafe fn is_effectively_visible(vth_statics: *mut c_void, insp: *mut c_void) -> bool {
    if insp.is_null() || !ui_is_visible(insp) {
        return false;
    }
    if vth_statics.is_null() {
        return true;
    }
    let mut owned_cur: *mut c_void = std::ptr::null_mut();
    let mut cur = insp;
    let mut visible = true;
    for _ in 0..8 {
        let cls = insp_get_class_name(cur);
        if cls.ends_with("StartBlendedFlexFrame") || cls.ends_with("StartSizingFrame") {
            break;
        }
        let parent = vth_get_parent(vth_statics, cur);
        if !owned_cur.is_null() {
            com_release(owned_cur);
            owned_cur = std::ptr::null_mut();
        }
        if parent.is_null() {
            break;
        }
        if !ui_is_visible(parent) {
            visible = false;
            com_release(parent);
            break;
        }
        owned_cur = parent;
        cur = parent;
    }
    if !owned_cur.is_null() {
        com_release(owned_cur);
    }
    visible
}

unsafe fn detect_visible_companion_width(
    vth_statics: *mut c_void,
    target_do: *mut c_void,
) -> Option<f64> {
    let mut max_w = 0.0f64;
    START_UI_STATE.with(|cell| {
        if let Ok(state) = cell.try_borrow() {
            for t in state.targets.values() {
                if matches!(
                    t.kind,
                    StartTargetKind::CompanionSurface | StartTargetKind::CompanionHost
                ) && !t.insp.is_null()
                    && is_effectively_visible(vth_statics, t.insp)
                {
                    let (aw, ah) = fe_get_actual_size(t.insp);
                    if aw >= 80.0 && ah >= 100.0 {
                        let w = aw.min(MAX_COMPANION_W);
                        if w > max_w {
                            max_w = w;
                        }
                    }
                }
            }
        }
    });

    if !vth_statics.is_null() && !target_do.is_null() {
        let mut owned_cur: *mut c_void = std::ptr::null_mut();
        let mut cur_do = target_do;
        let mut prev_child_key = canonical_iunknown_key(target_do);
        for _ in 0..8 {
            let cls = insp_get_class_name(cur_do);
            let name = fe_get_name(cur_do);
            if name == "AnimationRoot"
                || name == "FrameRoot"
                || cls.ends_with("StartBlendedFlexFrame")
            {
                let count = vth_get_children_count(vth_statics, cur_do).min(16);
                for i in 0..count {
                    let child = vth_get_child(vth_statics, cur_do, i);
                    if child.is_null() {
                        continue;
                    }
                    let child_key = canonical_iunknown_key(child);
                    if child_key != 0 && child_key != prev_child_key && ui_is_visible(child) {
                        let cn = fe_get_name(child);
                        let ct = insp_get_class_name(child);
                        // `FrameRoot` / `AnimationRoot` / the sizing frames CONTAIN the main
                        // menu. Counting their width as a "companion" feeds our own previous
                        // layout back into the next sizing pass and shrinks the menu after
                        // Phone Link is opened and closed (issue #28).
                        let is_known_chrome = is_start_main_chrome(cn.as_str(), ct.as_str());
                        if !is_known_chrome {
                            let cn_low = cn.to_ascii_lowercase();
                            let ct_low = ct.to_ascii_lowercase();
                            let is_companion_named = !cn_low.contains("showhide")
                                && (cn_low.contains("companion") || ct_low.contains("companion"));
                            let (aw, ah) = fe_get_actual_size(child);
                            if is_companion_named {
                                if aw >= 80.0 && ah >= 100.0 {
                                    let w = aw.min(MAX_COMPANION_W);
                                    if w > max_w {
                                        max_w = w;
                                    }
                                }
                            } else if (MIN_UNNAMED_COMPANION_W..=MAX_COMPANION_W).contains(&aw)
                                && ah >= 200.0
                                && aw > max_w
                            {
                                max_w = aw;
                            }
                        }
                    }
                    com_release(child);
                }
            }
            if cls.ends_with("StartBlendedFlexFrame") {
                break;
            }
            let cur_key = canonical_iunknown_key(cur_do);
            let next = vth_get_parent(vth_statics, cur_do);
            if !owned_cur.is_null() {
                com_release(owned_cur);
                owned_cur = std::ptr::null_mut();
            }
            if next.is_null() {
                break;
            }
            prev_child_key = cur_key;
            owned_cur = next;
            cur_do = next;
        }
        if !owned_cur.is_null() {
            com_release(owned_cur);
        }
    }

    (max_w > 0.0).then_some(max_w)
}

unsafe fn inspect_host_frame_context(
    vth_statics: *mut c_void,
    target_insp: *mut c_void,
    target_do: *mut c_void,
) -> (bool, Option<(f64, f64)>) {
    let self_cls = insp_get_class_name(target_insp);
    let mut saw_classic = self_cls.ends_with("StartSizingFrame");
    let mut saw_blended = self_cls.ends_with("StartBlendedFlexFrame");
    let mut root_avail: Option<(f64, f64)> = None;

    if !vth_statics.is_null() && !target_do.is_null() {
        let mut owned_cur: *mut c_void = std::ptr::null_mut();
        let mut cur_do = target_do;
        for _ in 0..16 {
            let next = vth_get_parent(vth_statics, cur_do);
            if !owned_cur.is_null() {
                com_release(owned_cur);
                owned_cur = std::ptr::null_mut();
            }
            if next.is_null() {
                break;
            }
            let cls = insp_get_class_name(next);
            if cls.ends_with("StartSizingFrame") {
                saw_classic = true;
            }
            if cls.ends_with("StartBlendedFlexFrame") {
                saw_blended = true;
            }
            if cls.ends_with("RootScrollViewer")
                || cls.ends_with("ScrollContentPresenter")
                || cls.ends_with("Window")
            {
                let (aw, ah) = fe_get_actual_size(next);
                if aw >= 320.0 && ah >= 240.0 {
                    root_avail = Some((aw, ah));
                }
            }
            owned_cur = next;
            cur_do = next;
        }
        if !owned_cur.is_null() {
            com_release(owned_cur);
        }
    }

    let is_classic = saw_classic && !saw_blended;
    let host_avail = resolve_host_avail(root_avail, monitor_work_area_dips());
    (is_classic, host_avail)
}

/// Space available to the Start frame. The monitor work area is the stable source of
/// truth: Start's XAML root is resized by Windows while Phone Link docks/undocks, so a
/// root measurement taken mid-transition (a few hundred DIPs wide) used to shrink the
/// menu permanently (issue #28). The root size is only a fallback when the monitor
/// cannot be queried.
pub(crate) fn resolve_host_avail(
    root_avail: Option<(f64, f64)>,
    monitor_avail: Option<(f64, f64)>,
) -> Option<(f64, f64)> {
    match (root_avail, monitor_avail) {
        (_, Some((mw, mh))) => Some(((mw - 16.0).max(320.0), (mh - 16.0).max(240.0))),
        (Some(r), None) => Some(r),
        (None, None) => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct StartApplySig {
    active: bool,
    style: u32,
    opacity: u32,
    corner_radius: u32,
    size: u32,
    hide_recommended: bool,
    hide_all_apps: bool,
    hide_search: bool,
    hide_footer: bool,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
    work_w: i32,
    work_h: i32,
}

impl StartApplySig {
    fn from_cfg(active: bool, cfg: &StartConfigSnapshot, work_dips: Option<(f64, f64)>) -> Self {
        let (work_w, work_h) = work_dips
            .map(|(w, h)| (w.round() as i32, h.round() as i32))
            .unwrap_or((0, 0));
        Self {
            active,
            style: cfg.style,
            opacity: cfg.opacity,
            corner_radius: cfg.corner_radius,
            size: cfg.size,
            hide_recommended: cfg.hide_recommended,
            hide_all_apps: cfg.hide_all_apps,
            hide_search: cfg.hide_search,
            hide_footer: cfg.hide_footer,
            adaptive_tint_rgb: cfg.adaptive_tint_rgb,
            wallpaper_is_light: cfg.wallpaper_is_light,
            work_w,
            work_h,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct StartConfigSnapshot {
    seq: u32,
    enabled: bool,
    style: u32,
    opacity: u32,
    corner_radius: u32,
    size: u32,
    hide_recommended: bool,
    hide_all_apps: bool,
    hide_search: bool,
    hide_footer: bool,
    float_gap: u32,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
    #[allow(dead_code)]
    power_buttons: bool,
    shutdown: bool,
}

impl StartConfigSnapshot {
    fn from_shared(s: &StartTapSharedState) -> Self {
        Self {
            seq: s.seq.load(Ordering::Acquire),
            enabled: s.enabled.load(Ordering::Acquire) != 0,
            style: s.style.load(Ordering::Acquire),
            opacity: s.opacity.load(Ordering::Acquire).min(100),
            corner_radius: s.corner_radius.load(Ordering::Acquire).min(28),
            size: s.size.load(Ordering::Acquire),
            hide_recommended: s.hide_recommended.load(Ordering::Acquire) != 0,
            hide_all_apps: s.hide_all_apps.load(Ordering::Acquire) != 0,
            hide_search: s.hide_search.load(Ordering::Acquire) != 0,
            hide_footer: s.hide_footer.load(Ordering::Acquire) != 0,
            float_gap: s.float_gap.load(Ordering::Acquire).min(24),
            adaptive_tint_rgb: s.adaptive_tint_rgb.load(Ordering::Acquire) & 0x00FF_FFFF,
            wallpaper_is_light: s.wallpaper_is_light.load(Ordering::Acquire) != 0,
            power_buttons: s.power_buttons.load(Ordering::Acquire) != 0,
            shutdown: s.shutdown.load(Ordering::Acquire) != 0,
        }
    }
}

static START_WAKE_EVENT: AtomicIsize = AtomicIsize::new(0);
static START_WORKER_ACTIVE: AtomicBool = AtomicBool::new(false);
static START_GENERATION: AtomicU32 = AtomicU32::new(0);
static ACTIVE_START_CTX: OnceLock<Mutex<Option<Arc<StartTapContext>>>> = OnceLock::new();
static START_DIAG_LOG_PATH: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
static START_DIAG_LINES: AtomicU32 = AtomicU32::new(0);
static IS_SEARCH_HOST_PROC: AtomicBool = AtomicBool::new(false);

pub(crate) fn next_start_generation() -> u32 {
    loop {
        let g = START_GENERATION.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        if g != 0 {
            return g;
        }
    }
}

pub(crate) fn is_start_worker_active() -> bool {
    START_WORKER_ACTIVE.load(Ordering::Acquire)
}

fn active_start_context() -> &'static Mutex<Option<Arc<StartTapContext>>> {
    ACTIVE_START_CTX.get_or_init(|| Mutex::new(None))
}

pub(crate) fn wake_start_worker() {
    let raw = START_WAKE_EVENT.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = SetEvent(HANDLE(raw as *mut c_void));
        }
    }
}

fn start_diag_slot() -> &'static Mutex<Option<PathBuf>> {
    START_DIAG_LOG_PATH.get_or_init(|| Mutex::new(None))
}

fn start_diag_path_for(is_search_host: bool) -> Option<PathBuf> {
    let fname = if is_search_host {
        "search-tap-diag.log"
    } else {
        "start-tap-diag.log"
    };
    std::env::var_os("LOCALAPPDATA")
        .map(|base| PathBuf::from(base).join("LiteWallpaper").join(fname))
}

pub(crate) fn is_any_worker_active() -> bool {
    START_WORKER_ACTIVE.load(Ordering::Acquire)
}

pub(crate) fn diag_start_log_reset_for(is_search_host: bool) {
    IS_SEARCH_HOST_PROC.store(is_search_host, Ordering::Release);
    START_DIAG_LINES.store(0, Ordering::Release);
    if !crate::diag_logging_enabled() {
        return;
    }
    let path_opt = start_diag_path_for(is_search_host);
    *start_diag_slot().lock().unwrap() = path_opt.clone();
    if let Some(p) = path_opt {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let pid = std::process::id();
        let label = if is_search_host {
            "SearchHost"
        } else {
            "StartMenu"
        };
        let line = format!("[pid={pid}] === LiteWallpaper {label} TAP v{START_TAP_SHARED_VERSION} log ===\n");
        let _ = std::fs::write(p, line);
    }
}

pub(crate) fn diag_start_log(msg: &str) {
    if !crate::diag_logging_enabled() {
        return;
    }
    let n = START_DIAG_LINES.fetch_add(1, Ordering::Relaxed);
    if n >= 520 {
        return;
    }
    let path_opt = {
        let mut guard = start_diag_slot().lock().unwrap();
        if guard.is_none() {
            *guard = start_diag_path_for(IS_SEARCH_HOST_PROC.load(Ordering::Acquire));
        }
        guard.clone()
    };
    if let Some(p) = path_opt {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p) {
            let tid = unsafe { GetCurrentThreadId() };
            let _ = writeln!(f, "[tid={tid}] {msg}");
        }
    }
}

struct StartTapContext {
    config: Mutex<StartConfigSnapshot>,
    shutdown: AtomicBool,
    is_search_host: bool,
    diag_ptr: usize,
    shared_addr: AtomicIsize,
    styled_surfaces: AtomicU32,
    last_hr: AtomicI32,
    surface_keys: Mutex<HashSet<usize>>,
    dispatcher_queues: Mutex<HashMap<u32, AgileReference<DispatcherQueue>>>,
    core_dispatchers: Mutex<HashMap<u32, AgileReference<CoreDispatcher>>>,
    registry: Arc<Mutex<StartTreeRegistry>>,
    tree_dump_budget: AtomicU32,
    header_dump_budget: AtomicU32,
    burst_counts: Mutex<HashMap<usize, (std::time::Instant, u32)>>,
    dirty_burst_keys: Mutex<HashSet<usize>>,
    burst_wake_event: AtomicIsize,
}

impl StartTapContext {
    fn schedule_burst_reapply(&self, key: usize) {
        let now = std::time::Instant::now();
        let allowed = {
            let mut counts = self.burst_counts.lock().unwrap();
            let entry = counts.entry(key).or_insert((now, 0));
            if now.saturating_duration_since(entry.0) >= std::time::Duration::from_secs(10) {
                *entry = (now, 1);
                true
            } else if entry.1 < 2 {
                entry.1 += 1;
                true
            } else {
                false
            }
        };
        if !allowed {
            return;
        }
        self.dirty_burst_keys.lock().unwrap().insert(key);
        let ev = self.burst_wake_event.load(Ordering::Acquire);
        if ev != 0 {
            unsafe {
                let _ = SetEvent(HANDLE(ev as *mut c_void));
            }
        }
    }

    fn take_dirty_burst_keys(&self) -> Vec<usize> {
        let mut guard = self.dirty_burst_keys.lock().unwrap();
        if guard.is_empty() {
            return Vec::new();
        }
        guard.drain().collect()
    }

    fn reset_burst_state(&self) {
        self.dirty_burst_keys.lock().unwrap().clear();
        self.burst_counts.lock().unwrap().clear();
    }
    fn snapshot(&self) -> StartConfigSnapshot {
        *self.config.lock().unwrap()
    }

    fn set_config(&self, cfg: StartConfigSnapshot) {
        *self.config.lock().unwrap() = cfg;
    }

    fn shared(&self) -> Option<&StartTapSharedState> {
        let addr = self.shared_addr.load(Ordering::Acquire);
        if addr == 0 {
            None
        } else {
            unsafe { Some(&*(addr as *const StartTapSharedState)) }
        }
    }

    fn inc_vtc_calls(&self) {
        if let Some(s) = self.shared() {
            s.vtc_calls.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn inc_vtc_apply_ok(&self) {
        if let Some(s) = self.shared() {
            s.vtc_apply_ok.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn set_surface_present(&self, key: usize, present: bool) -> u32 {
        let mut keys = self.surface_keys.lock().unwrap();
        if present {
            keys.insert(key);
        } else {
            keys.remove(&key);
        }
        let count = keys.len() as u32;
        self.styled_surfaces.store(count, Ordering::Release);
        if let Some(s) = self.shared() {
            s.styled_surfaces.store(count, Ordering::Release);
        }
        count
    }

    fn register_current_ui_dispatcher(&self, do_iface: *mut c_void) {
        let tid = unsafe { GetCurrentThreadId() };
        if let std::collections::hash_map::Entry::Vacant(entry) =
            self.dispatcher_queues.lock().unwrap().entry(tid)
        {
            if let Ok(dq) = DispatcherQueue::GetForCurrentThread() {
                if let Ok(agile) = AgileReference::new(&dq) {
                    entry.insert(agile);
                }
            }
        }
        if !do_iface.is_null() && !self.core_dispatchers.lock().unwrap().contains_key(&tid) {
            unsafe {
                let do_vtbl = &**(do_iface as *const *const IDependencyObjectVtbl);
                let mut disp_raw = std::ptr::null_mut();
                if (do_vtbl.get_dispatcher)(do_iface, &mut disp_raw).is_ok()
                    && !disp_raw.is_null()
                {
                    let cd = CoreDispatcher::from_raw(disp_raw);
                    if let Ok(agile) = AgileReference::new(&cd) {
                        self.core_dispatchers.lock().unwrap().insert(tid, agile);
                    }
                }
            }
        }
    }

    fn ui_thread_ids(&self) -> Vec<u32> {
        let mut ids: HashSet<u32> = self
            .dispatcher_queues
            .lock()
            .unwrap()
            .keys()
            .copied()
            .collect();
        ids.extend(self.core_dispatchers.lock().unwrap().keys().copied());
        ids.into_iter().collect()
    }

    fn enqueue_on_tid<F>(&self, tid: u32, high_priority: bool, f: F) -> bool
    where
        F: FnMut() + Send + 'static,
    {
        let dq_opt = self.dispatcher_queues.lock().unwrap().get(&tid).cloned();
        let cd_opt = self.core_dispatchers.lock().unwrap().get(&tid).cloned();
        let cell = Arc::new(Mutex::new(Some(f)));

        if let Some(dq_ref) = dq_opt {
            if let Ok(dq) = dq_ref.resolve() {
                let cell_c = Arc::clone(&cell);
                let handler = DispatcherQueueHandler::new(move || {
                    let cb_opt = cell_c.lock().unwrap().take();
                    if let Some(mut cb) = cb_opt {
                        cb();
                    }
                    Ok(())
                });
                let res = if high_priority {
                    dq.TryEnqueueWithPriority(DispatcherQueuePriority::High, &handler)
                } else {
                    dq.TryEnqueue(&handler)
                };
                if matches!(res, Ok(true)) {
                    return true;
                }
            }
        }
        if let Some(cd_ref) = cd_opt {
            if let Ok(cd) = cd_ref.resolve() {
                let cell_c = Arc::clone(&cell);
                let prio = if high_priority {
                    CoreDispatcherPriority::High
                } else {
                    CoreDispatcherPriority::Normal
                };
                if cd
                    .RunAsync(
                        prio,
                        &DispatchedHandler::new(move || {
                            let cb_opt = cell_c.lock().unwrap().take();
                            if let Some(mut cb) = cb_opt {
                                cb();
                            }
                            Ok(())
                        }),
                    )
                    .is_ok()
                {
                    return true;
                }
            }
        }
        false
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum StartTargetKind {
    MainSurface,
    CompanionSurface,
    CompanionHost,
    AcrylicOverlay,
    DropShadow,
    SizingFrame,
    SearchBox,
    SearchBoxBg,
    PinnedCard,
    PinnedHeader,
    RecentPill,
    ShowMorePill,
    AllAppsHeader,
    LetterBadge,
    RecommendedSection,
    AllAppsSection,
    FooterSection,
    FooterFrame,
    SearchPageRoot,
    SearchHostBoxBg,
    SearchWebView,
    Tooltip,
}

fn is_pinned_container_name(name: &str) -> bool {
    matches!(
        name,
        "StartMenuPinnedList"
            | "PinnedList"
            | "PinnedListHeaderGrid"
            | "PinnedItemsControl"
            | "PinnedSection"
    )
}

fn is_recommended_name(name: &str, elem_type: &str) -> bool {
    matches!(
        name,
        "TopLevelSuggestionsListHeader"
            | "RecommendedList"
            | "ShowMoreSuggestionsButton"
            | "ShowMoreSuggestions"
            | "TopLevelSuggestionsContainer"
            | "TopLevelSuggestionsContainerParent"
            | "TopLevelSuggestionsRoot"
            | "NoTopLevelSuggestionsText"
            | "MoreSuggestionsRoot"
            | "MoreSuggestionsContainer"
            | "RecentList"
            | "RecentAppsList"
            | "RecentSection"
            | "RecentItemsGrid"
            | "RecentHeader"
            | "RecentHeading"
    ) || elem_type.ends_with("SuggestionsParentView")
}

pub(crate) fn classify_search_node(
    elem_type: &str,
    elem_name: &str,
    parent_chain: &[(&str, &str)],
) -> Option<StartTargetKind> {
    if elem_type.ends_with("Border")
        && matches!(elem_name, "AppBorder" | "AccentAppBorder")
    {
        return Some(StartTargetKind::MainSurface);
    }
    if elem_type.ends_with("Border")
        && matches!(elem_name, "LayerBorder" | "AccentLayerBorder")
    {
        return Some(StartTargetKind::AcrylicOverlay);
    }
    if elem_type.ends_with("Border")
        && matches!(elem_name, "dropshadow" | "RootGridDropShadow")
    {
        return Some(StartTargetKind::DropShadow);
    }
    if elem_type.eq_ignore_ascii_case("Cortana.UI.Views.TaskbarSearchPage") {
        return Some(StartTargetKind::SearchPageRoot);
    }
    if elem_type.ends_with("Border") && elem_name == "TaskbarSearchBackground" {
        return Some(StartTargetKind::SearchHostBoxBg);
    }
    let direct_parent = parent_chain.first().copied().unwrap_or(("", ""));
    if (elem_name == "RootGrid"
        && elem_type.ends_with("Grid")
        && (direct_parent.0.eq_ignore_ascii_case("Cortana.UI.Views.RichSearchBoxControl")
            || direct_parent.1 == "SearchBoxControl"))
        || (elem_name == "BorderElement"
            && elem_type.ends_with("Border")
            && parent_chain.iter().any(|&(pt, pn)| {
                pt.eq_ignore_ascii_case("Cortana.UI.Views.CortanaRichSearchBox")
                    || pn == "SearchTextBox"
            }))
    {
        return Some(StartTargetKind::SearchBoxBg);
    }
    if elem_type.eq_ignore_ascii_case("WebView2Standalone.Controls.WebView2") {
        return Some(StartTargetKind::SearchWebView);
    }
    None
}

pub(crate) fn classify_start_node_for(
    elem_type: &str,
    elem_name: &str,
    parent_chain: &[(&str, &str)],
    is_search_host: bool,
) -> Option<StartTargetKind> {
    // Hide Start/Search hover tooltips (issue #55). They are separate XAML
    // popups and render as unstyled white-bordered boxes on hover.
    if elem_type.ends_with(".ToolTip") || elem_type == "ToolTip" {
        return Some(StartTargetKind::Tooltip);
    }
    if is_search_host {
        return classify_search_node(elem_type, elem_name, parent_chain);
    }
    let under_pinned = parent_chain
        .iter()
        .any(|&(_, pn)| is_pinned_container_name(pn));
    let under_recommended = parent_chain
        .iter()
        .any(|&(pt, pn)| is_recommended_name(pn, pt));
    let under_apps_list = parent_chain.iter().any(|&(_, pn)| pn == "AppsList");
    let under_search = parent_chain.iter().any(|&(pt, pn)| {
        matches!(pn, "SearchBoxToggleButton" | "SearchBoxContentGrid")
            || pt.ends_with("SearchBoxToggleButton")
    });
    let under_footer = parent_chain.iter().any(|&(pt, pn)| {
        matches!(pn, "FooterGrid" | "Footer" | "NavigationPaneView")
            || pt.ends_with("NavigationPaneView")
    });
    let under_main_menu = parent_chain.iter().any(|&(_, pn)| pn == "MainMenu");
    let under_companion = parent_chain.iter().any(|&(pt, pn)| {
        let pl = pn.to_ascii_lowercase();
        let tl = pt.to_ascii_lowercase();
        !pl.contains("showhide") && (pl.contains("companion") || tl.contains("companion"))
    });
    let saw_blended_ancestor = parent_chain
        .iter()
        .any(|&(pt, _)| pt.ends_with("StartBlendedFlexFrame"));
    let saw_classic_ancestor = parent_chain
        .iter()
        .any(|&(pt, _)| pt.ends_with("StartSizingFrame"));
    let direct_parent = parent_chain.first().copied().unwrap_or(("", ""));
    let under_root_frame = direct_parent.0.ends_with("StartBlendedFlexFrame")
        || matches!(direct_parent.1, "FrameRoot" | "AnimationRoot");

    if elem_name == "AcrylicBorder" && elem_type.ends_with("Border") {
        if under_companion
            || (!under_main_menu
                && !under_root_frame
                && saw_blended_ancestor
                && !saw_classic_ancestor)
        {
            return Some(StartTargetKind::CompanionSurface);
        }
        return Some(StartTargetKind::MainSurface);
    }
    let elem_name_low = elem_name.to_ascii_lowercase();
    let elem_type_low = elem_type.to_ascii_lowercase();
    if under_root_frame
        && !elem_name_low.contains("showhide")
        && elem_name != "MainMenu"
        && (elem_name_low.contains("companion") || elem_type_low.contains("companion"))
        && (elem_type.ends_with("Grid")
            || elem_type.ends_with("Border")
            || elem_type.ends_with("ContentPresenter")
            || elem_type.ends_with("ContentControl")
            || elem_type.ends_with("Frame"))
    {
        return Some(StartTargetKind::CompanionHost);
    }
    if elem_name == "StartInnerFrame" && elem_type.ends_with("Border") {
        return Some(StartTargetKind::MainSurface);
    }
    if elem_name == "AcrylicOverlay" && elem_type.ends_with("Border") {
        return Some(StartTargetKind::AcrylicOverlay);
    }
    if elem_name == "StartDropShadow" && elem_type.ends_with("Border") {
        return Some(StartTargetKind::DropShadow);
    }
    if elem_type.ends_with("StartSizingFrame")
        || elem_type.ends_with("StartBlendedFlexFrame")
        || ((elem_name == "MainMenu" || elem_name == "FrameRoot" || elem_name == "AnimationRoot")
            && elem_type.ends_with("Grid"))
        || (elem_name == "RootGrid"
            && elem_type.ends_with("Grid")
            && (direct_parent.0.ends_with("StartSizingFrame")
                || direct_parent.0.ends_with("StartBlendedFlexFrame")
                || direct_parent.0.contains("StartDocked.")
                || direct_parent.0.contains("StartMenu.")))
    {
        return Some(StartTargetKind::SizingFrame);
    }
    if elem_name == "SearchBoxToggleButton"
        || elem_type.ends_with("SearchBoxToggleButton")
        || (elem_name == "SearchBoxContentGrid" && elem_type.ends_with("Grid"))
    {
        return Some(StartTargetKind::SearchBox);
    }
    if under_search
        && elem_type.ends_with("Border")
        && matches!(
            elem_name,
            "Border"
                | "BorderElement"
                | "Background"
                | "SearchBoxBorder"
                | "BackgroundBorder"
                | "PillBorder"
        )
    {
        return Some(StartTargetKind::SearchBoxBg);
    }
    if matches!(elem_name, "PinnedListHeaderGrid" | "ShowMorePinnedGrid")
        && elem_type.ends_with("Grid")
    {
        return Some(StartTargetKind::PinnedHeader);
    }
    if elem_name == "Root"
        && elem_type.ends_with("Grid")
        && (direct_parent.0.ends_with("PinnedList")
            || direct_parent.1 == "StartMenuPinnedList")
    {
        return Some(StartTargetKind::PinnedCard);
    }
    if elem_name == "TopLevelSuggestionsListHeader" && elem_type.ends_with("Grid") {
        return Some(StartTargetKind::RecentPill);
    }
    if elem_name == "ShowMoreSuggestions" && elem_type.ends_with("Grid") {
        return Some(StartTargetKind::ShowMorePill);
    }
    if elem_name == "AllListHeading" && elem_type.ends_with("Grid") {
        return Some(StartTargetKind::AllAppsHeader);
    }
    if is_recommended_name(elem_name, elem_type) && !under_footer {
        return Some(StartTargetKind::RecommendedSection);
    }
    if !under_footer
        && !under_pinned
        && matches!(
            elem_name,
            "ViewSelectionButton"
                | "ShowAllAppsButton"
                | "CloseAllAppsButton"
                | "AllAppsRoot"
                | "AllAppsPane"
                | "AllAppsList"
                | "AllAppsCategoryGrid"
                | "ZoomOutButton"
                | "ZoomedOutHeading"
        )
    {
        return Some(StartTargetKind::AllAppsSection);
    }
    let under_all_apps_grid = parent_chain.iter().any(|&(_, pn)| pn == "AllAppsGrid");
    let under_top_level_header = parent_chain
        .iter()
        .any(|&(_, pn)| pn == "TopLevelHeader" || pn == "ZoomedOutListView");
    if (elem_type.ends_with("ItemsWrapGrid") || elem_type.ends_with("ItemsStackPanel"))
        && under_all_apps_grid
        && !under_top_level_header
        && !under_pinned
        && !under_recommended
        && !under_footer
    {
        return Some(StartTargetKind::AllAppsSection);
    }
    if (under_apps_list || under_all_apps_grid)
        && !under_pinned
        && !under_recommended
        && !under_footer
        && !is_pinned_container_name(elem_name)
        && (elem_type.ends_with("GridViewHeaderItem") || elem_type.ends_with("ListViewHeaderItem"))
    {
        return Some(StartTargetKind::LetterBadge);
    }
    if under_apps_list
        && !under_pinned
        && !under_recommended
        && !under_footer
        && !is_pinned_container_name(elem_name)
        && (elem_type.ends_with("GridViewItem")
            || elem_type.ends_with("ListViewItem")
            || elem_type.ends_with("CategoryView"))
    {
        return Some(StartTargetKind::AllAppsSection);
    }
    if (elem_type.ends_with("NavigationPaneView")
        || matches!(elem_name, "FooterGrid" | "Footer" | "NavigationPaneView"))
        && !under_footer
    {
        return Some(StartTargetKind::FooterSection);
    }
    if elem_name == "NavPanePlaceholder" && elem_type.ends_with("Grid") {
        return Some(StartTargetKind::FooterFrame);
    }
    let _ = under_footer;
    None
}

#[derive(Default)]
struct StartTreeRegistry {
    is_search_host: bool,
    parents: HashMap<u64, u64>,
    descriptors: HashMap<u64, (String, String)>,
    targets: HashMap<u64, StartTargetKind>,
}

impl StartTreeRegistry {
    fn new(is_search_host: bool) -> Self {
        Self {
            is_search_host,
            parents: HashMap::new(),
            descriptors: HashMap::new(),
            targets: HashMap::new(),
        }
    }

    fn parent_chain(&self, handle: u64) -> Vec<(String, String)> {
        let mut chain = Vec::new();
        let mut cur = handle;
        for _ in 0..24 {
            let Some(&parent) = self.parents.get(&cur) else {
                break;
            };
            if parent == 0 || parent == cur {
                break;
            }
            if let Some((pt, pn)) = self.descriptors.get(&parent) {
                chain.push((pt.clone(), pn.clone()));
            }
            cur = parent;
        }
        chain
    }

    fn record_add(
        &mut self,
        parent: u64,
        handle: u64,
        elem_type: &str,
        elem_name: &str,
    ) -> Option<StartTargetKind> {
        if parent != 0 && parent != handle {
            self.parents.insert(handle, parent);
        }
        self.descriptors
            .insert(handle, (elem_type.to_string(), elem_name.to_string()));
        let owned_chain = self.parent_chain(handle);
        let refs: Vec<(&str, &str)> = owned_chain
            .iter()
            .map(|(t, n)| (t.as_str(), n.as_str()))
            .collect();
        let kind = classify_start_node_for(elem_type, elem_name, &refs, self.is_search_host)?;
        self.targets.insert(handle, kind);
        Some(kind)
    }

    fn record_remove(&mut self, handle: u64) -> Option<StartTargetKind> {
        self.parents.remove(&handle);
        self.descriptors.remove(&handle);
        self.targets.remove(&handle)
    }
}

// ---------- Property Changed Callback ----------

#[repr(C)]
struct StartPropChangedCb {
    vtbl: *const IDependencyPropertyChangedCallbackVtbl,
    refs: AtomicU32,
    key: usize,
    prop_tag: u8,
}

static START_PROP_CB_VTBL: IDependencyPropertyChangedCallbackVtbl =
    IDependencyPropertyChangedCallbackVtbl {
        base: IUnknownVtbl {
            query_interface: spcb_qi,
            add_ref: spcb_add_ref,
            release: spcb_release,
        },
        invoke: spcb_invoke,
    };

impl StartPropChangedCb {
    fn create(key: usize, prop_tag: u8) -> *mut c_void {
        OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
        Box::into_raw(Box::new(Self {
            vtbl: &START_PROP_CB_VTBL,
            refs: AtomicU32::new(1),
            key,
            prop_tag,
        })) as *mut c_void
    }
}

unsafe extern "system" fn spcb_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IDEPENDENCY_PROPERTY_CHANGED_CALLBACK {
        spcb_add_ref(this);
        *ppv = this;
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn spcb_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const StartPropChangedCb))
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn spcb_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const StartPropChangedCb);
    let prev = obj.refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut StartPropChangedCb));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    prev - 1
}

unsafe extern "system" fn spcb_invoke(
    this: *mut c_void,
    _sender: *mut c_void,
    _dp: *mut c_void,
) -> HRESULT {
    if crate::is_modifying() || GLOBAL_SHUTDOWN.load(Ordering::Acquire) {
        return S_OK;
    }
    let cb = &*(this as *const StartPropChangedCb);
    let Some(ctx) = active_start_context().lock().unwrap().as_ref().map(Arc::clone) else {
        return S_OK;
    };
    if ctx.shutdown.load(Ordering::Acquire) {
        return S_OK;
    }
    let key = cb.key;
    let prop_tag = cb.prop_tag;
    let tid = GetCurrentThreadId();
    let info: Option<(*mut c_void, *mut c_void, usize)> = START_UI_STATE.with(|cell| {
        let Ok(state) = cell.try_borrow() else {
            return None;
        };
        let props = state.props.as_ref()?;
        let dp = match prop_tag {
            PROP_VISIBILITY => props.ui_visibility,
            PROP_OPACITY => props.ui_opacity,
            PROP_PANEL_BG => props.panel_bg,
            PROP_BORDER_BG => props.border_bg,
            PROP_CTRL_BG => props.ctrl_bg,
            _ => std::ptr::null_mut(),
        };
        let target = state.targets.get(&key)?;
        if dp.is_null() || target.do_iface.is_null() {
            return None;
        }
        com_add_ref(target.do_iface);
        Some((target.do_iface, dp, props.unset_key))
    });
    let mut snap_opt = if let Some((do_iface, dp, unset_key)) = info {
        let s = PropSnapshot::capture(do_iface, dp, unset_key);
        com_release(do_iface);
        Some(s)
    } else {
        None
    };
    let mut old_snap: Option<PropSnapshot> = None;
    let mut should_enqueue = false;
    let mut companion_changed = false;
    let cfg = ctx.snapshot();
    START_UI_STATE.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return;
        };
        if let Some(target) = state.targets.get_mut(&key) {
            if let Some(snap) = snap_opt.take() {
                let keep_existing_unset = cfg.enabled
                    && !cfg.shutdown
                    && match prop_tag {
                        PROP_VISIBILITY => {
                            target.orig_visibility.captured && target.orig_visibility.local_unset
                        }
                        PROP_OPACITY => {
                            target.orig_opacity.captured && target.orig_opacity.local_unset
                        }
                        PROP_PANEL_BG | PROP_BORDER_BG | PROP_CTRL_BG => {
                            target.orig_bg.captured && target.orig_bg.local_unset
                        }
                        _ => false,
                    }
                    && !snap.local_unset;
                if !keep_existing_unset {
                    old_snap = match prop_tag {
                        PROP_VISIBILITY => Some(target.orig_visibility.replace(snap)),
                        PROP_OPACITY => Some(target.orig_opacity.replace(snap)),
                        PROP_PANEL_BG | PROP_BORDER_BG | PROP_CTRL_BG => {
                            Some(target.orig_bg.replace(snap))
                        }
                        _ => Some(snap),
                    };
                } else {
                    old_snap = Some(snap);
                }
            }
            target.applied_sig = None;
            if matches!(
                target.kind,
                StartTargetKind::CompanionSurface | StartTargetKind::CompanionHost
            ) && prop_tag == PROP_VISIBILITY
            {
                companion_changed = true;
            }
            if cfg.enabled && !cfg.shutdown && !target.reapply_pending {
                target.reapply_pending = true;
                should_enqueue = true;
            }
        }
    });
    drop(old_snap);
    drop(snap_opt);
    if companion_changed && cfg.enabled && !cfg.shutdown {
        invalidate_sizing_targets_on_ui_thread(&ctx, tid);
    }
    if should_enqueue {
        let now = std::time::Instant::now();
        let allowed = START_UI_STATE.with(|cell| {
            let Ok(mut state) = cell.try_borrow_mut() else {
                return false;
            };
            let Some(target) = state.targets.get_mut(&key) else {
                return false;
            };
            if allow_prop_cb_reapply(&mut target.cb_burst_window, &mut target.cb_burst_count, now) {
                true
            } else {
                target.reapply_pending = false;
                ctx.schedule_burst_reapply(key);
                false
            }
        });
        if allowed {
            let ctx_c = Arc::clone(&ctx);
            if !ctx.enqueue_on_tid(tid, false, move || {
                START_UI_STATE.with(|cell| {
                    if let Ok(mut state) = cell.try_borrow_mut() {
                        if let Some(t) = state.targets.get_mut(&key) {
                            t.reapply_pending = false;
                        }
                    }
                });
                if !GLOBAL_SHUTDOWN.load(Ordering::Acquire) && !ctx_c.shutdown.load(Ordering::Acquire) {
                    let latest_cfg = ctx_c.snapshot();
                    if latest_cfg.enabled && !latest_cfg.shutdown {
                        apply_target_on_ui_thread(&ctx_c, key, &latest_cfg);
                    }
                }
            }) {
                START_UI_STATE.with(|cell| {
                    if let Ok(mut state) = cell.try_borrow_mut() {
                        if let Some(t) = state.targets.get_mut(&key) {
                            t.reapply_pending = false;
                        }
                    }
                });
            }
        }
    }
    S_OK
}

pub(crate) fn allow_prop_cb_reapply(
    window_start: &mut Option<std::time::Instant>,
    count: &mut u32,
    now: std::time::Instant,
) -> bool {
    let window = std::time::Duration::from_millis(500);
    if window_start.is_none_or(|t| now.saturating_duration_since(t) >= window) {
        *window_start = Some(now);
        *count = 1;
        return true;
    }
    if *count >= 8 {
        return false;
    }
    *count = count.saturating_add(1);
    true
}

// ---------- Per-UI-Thread Properties & Targets ----------

struct StartThreadProps {
    fe_width: *mut c_void,
    fe_height: *mut c_void,
    fe_min_width: *mut c_void,
    fe_max_width: *mut c_void,
    fe_min_height: *mut c_void,
    fe_max_height: *mut c_void,
    fe_horiz_align: *mut c_void,
    fe_vert_align: *mut c_void,
    fe_margin: *mut c_void,
    ui_opacity: *mut c_void,
    ui_visibility: *mut c_void,
    ui_hit_test: *mut c_void,
    panel_bg: *mut c_void,
    grid_border_brush: *mut c_void,
    grid_border_thickness: *mut c_void,
    grid_corner_radius: *mut c_void,
    grid_padding: *mut c_void,
    border_bg: *mut c_void,
    border_brush: *mut c_void,
    border_thickness: *mut c_void,
    border_corner_radius: *mut c_void,
    ctrl_bg: *mut c_void,
    ctrl_border_brush: *mut c_void,
    ctrl_border_thickness: *mut c_void,
    vth_statics: *mut c_void,
    collapsed_box: *mut c_void,
    horiz_center_box: *mut c_void,
    horiz_left_box: *mut c_void,
    vert_bottom_box: *mut c_void,
    false_box: *mut c_void,
    unset_key: usize,
}

#[derive(Clone, Copy)]
struct StartPropsCopy {
    fe_width: *mut c_void,
    fe_height: *mut c_void,
    fe_min_width: *mut c_void,
    fe_max_width: *mut c_void,
    fe_min_height: *mut c_void,
    fe_max_height: *mut c_void,
    fe_horiz_align: *mut c_void,
    fe_vert_align: *mut c_void,
    fe_margin: *mut c_void,
    ui_opacity: *mut c_void,
    ui_visibility: *mut c_void,
    ui_hit_test: *mut c_void,
    panel_bg: *mut c_void,
    grid_border_brush: *mut c_void,
    grid_border_thickness: *mut c_void,
    grid_corner_radius: *mut c_void,
    grid_padding: *mut c_void,
    border_bg: *mut c_void,
    border_brush: *mut c_void,
    border_thickness: *mut c_void,
    border_corner_radius: *mut c_void,
    ctrl_bg: *mut c_void,
    ctrl_border_brush: *mut c_void,
    ctrl_border_thickness: *mut c_void,
    vth_statics: *mut c_void,
    collapsed_box: *mut c_void,
    horiz_left_box: *mut c_void,
    vert_bottom_box: *mut c_void,
    false_box: *mut c_void,
    unset_key: usize,
}

impl StartThreadProps {
    fn copy_ptrs(&self) -> StartPropsCopy {
        StartPropsCopy {
            fe_width: self.fe_width,
            fe_height: self.fe_height,
            fe_min_width: self.fe_min_width,
            fe_max_width: self.fe_max_width,
            fe_min_height: self.fe_min_height,
            fe_max_height: self.fe_max_height,
            fe_horiz_align: self.fe_horiz_align,
            fe_vert_align: self.fe_vert_align,
            fe_margin: self.fe_margin,
            ui_opacity: self.ui_opacity,
            ui_visibility: self.ui_visibility,
            ui_hit_test: self.ui_hit_test,
            panel_bg: self.panel_bg,
            grid_border_brush: self.grid_border_brush,
            grid_border_thickness: self.grid_border_thickness,
            grid_corner_radius: self.grid_corner_radius,
            grid_padding: self.grid_padding,
            border_bg: self.border_bg,
            border_brush: self.border_brush,
            border_thickness: self.border_thickness,
            border_corner_radius: self.border_corner_radius,
            ctrl_bg: self.ctrl_bg,
            ctrl_border_brush: self.ctrl_border_brush,
            ctrl_border_thickness: self.ctrl_border_thickness,
            vth_statics: self.vth_statics,
            collapsed_box: self.collapsed_box,
            horiz_left_box: self.horiz_left_box,
            vert_bottom_box: self.vert_bottom_box,
            false_box: self.false_box,
            unset_key: self.unset_key,
        }
    }

    unsafe fn init() -> Option<Self> {
        let fe_st =
            ro_get_static("Windows.UI.Xaml.FrameworkElement", &IID_IFRAMEWORK_ELEMENT_STATICS);
        let ui_st = ro_get_static("Windows.UI.Xaml.UIElement", &IID_IUI_ELEMENT_STATICS);
        let panel_st = ro_get_static("Windows.UI.Xaml.Controls.Panel", &IID_IPANEL_STATICS);
        let grid_st2 = ro_get_static("Windows.UI.Xaml.Controls.Grid", &IID_IGRID_STATICS2);
        let border_st = ro_get_static("Windows.UI.Xaml.Controls.Border", &IID_IBORDER_STATICS);
        let ctrl_st = ro_get_static("Windows.UI.Xaml.Controls.Control", &IID_ICONTROL_STATICS);
        let dp_st = ro_get_static(
            "Windows.UI.Xaml.DependencyProperty",
            &IID_IDEPENDENCY_PROPERTY_STATICS,
        );
        let vth_statics = ro_get_static(
            "Windows.UI.Xaml.Media.VisualTreeHelper",
            &IID_IVISUAL_TREE_HELPER_STATICS,
        );

        let fe_width = static_get_dp(fe_st, 10);
        let fe_height = static_get_dp(fe_st, 11);
        let fe_min_width = static_get_dp(fe_st, 12);
        let fe_max_width = static_get_dp(fe_st, 13);
        let fe_min_height = static_get_dp(fe_st, 14);
        let fe_max_height = static_get_dp(fe_st, 15);
        let fe_horiz_align = static_get_dp(fe_st, 16);
        let fe_vert_align = static_get_dp(fe_st, 17);
        let fe_margin = static_get_dp(fe_st, 18);
        let ui_opacity = static_get_dp(ui_st, 30);
        let ui_hit_test = static_get_dp(ui_st, 35);
        let ui_visibility = static_get_dp(ui_st, 36);
        let panel_bg = static_get_dp(panel_st, 6);
        let grid_border_brush = static_get_dp(grid_st2, 6);
        let grid_border_thickness = static_get_dp(grid_st2, 7);
        let grid_corner_radius = static_get_dp(grid_st2, 8);
        let grid_padding = static_get_dp(grid_st2, 9);
        let border_brush = static_get_dp(border_st, 6);
        let border_thickness = static_get_dp(border_st, 7);
        let border_bg = static_get_dp(border_st, 8);
        let border_corner_radius = static_get_dp(border_st, 9);
        let ctrl_bg = static_get_dp(ctrl_st, 21);
        let ctrl_border_thickness = static_get_dp(ctrl_st, 22);
        let ctrl_border_brush = static_get_dp(ctrl_st, 23);

        let unset_obj = static_get_dp(dp_st, 6);
        let unset_key = if !unset_obj.is_null() {
            let k = canonical_iunknown_key(unset_obj);
            com_release(unset_obj);
            k
        } else {
            0
        };

        for ptr in [fe_st, ui_st, panel_st, grid_st2, border_st, ctrl_st, dp_st] {
            if !ptr.is_null() {
                com_release(ptr);
            }
        }

        let mut collapsed_box = std::ptr::null_mut();
        let mut horiz_center_box = std::ptr::null_mut();
        let mut horiz_left_box = std::ptr::null_mut();
        let mut vert_bottom_box = std::ptr::null_mut();
        let mut false_box = std::ptr::null_mut();
        if let Some(sample) = xaml_reader_load(
            "<Border xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" Visibility=\"Collapsed\" HorizontalAlignment=\"Center\" VerticalAlignment=\"Bottom\" IsHitTestVisible=\"False\"/>",
        ) {
            let do_s = com_qi(sample, &IID_IDEPENDENCY_OBJECT);
            if !do_s.is_null() {
                collapsed_box = do_get_value(do_s, ui_visibility);
                if !fe_horiz_align.is_null() {
                    horiz_center_box = do_get_value(do_s, fe_horiz_align);
                }
                if !fe_vert_align.is_null() {
                    vert_bottom_box = do_get_value(do_s, fe_vert_align);
                }
                if !ui_hit_test.is_null() {
                    false_box = do_get_value(do_s, ui_hit_test);
                }
                com_release(do_s);
            }
            com_release(sample);
        }
        if let Some(sample_left) = xaml_reader_load(
            "<Border xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" HorizontalAlignment=\"Left\"/>",
        ) {
            let do_l = com_qi(sample_left, &IID_IDEPENDENCY_OBJECT);
            if !do_l.is_null() && !fe_horiz_align.is_null() {
                horiz_left_box = do_get_value(do_l, fe_horiz_align);
            }
            if !do_l.is_null() {
                com_release(do_l);
            }
            com_release(sample_left);
        }

        if ui_visibility.is_null() || border_bg.is_null() {
            diag_start_log(&format!(
                "StartThreadProps::init failed: ui_visibility={:?} border_bg={:?}",
                ui_visibility, border_bg
            ));
            for ptr in [
                fe_width,
                fe_height,
                fe_min_width,
                fe_max_width,
                fe_min_height,
                fe_max_height,
                fe_horiz_align,
                fe_vert_align,
                fe_margin,
                ui_opacity,
                ui_hit_test,
                ui_visibility,
                panel_bg,
                grid_border_brush,
                grid_border_thickness,
                grid_corner_radius,
                grid_padding,
                border_bg,
                border_brush,
                border_thickness,
                border_corner_radius,
                ctrl_bg,
                ctrl_border_brush,
                ctrl_border_thickness,
                vth_statics,
                collapsed_box,
                horiz_center_box,
                horiz_left_box,
                vert_bottom_box,
                false_box,
            ] {
                if !ptr.is_null() {
                    com_release(ptr);
                }
            }
            return None;
        }

        diag_start_log("StartThreadProps::init OK");
        Some(Self {
            fe_width,
            fe_height,
            fe_min_width,
            fe_max_width,
            fe_min_height,
            fe_max_height,
            fe_horiz_align,
            fe_vert_align,
            fe_margin,
            ui_opacity,
            ui_hit_test,
            ui_visibility,
            panel_bg,
            grid_border_brush,
            grid_border_thickness,
            grid_corner_radius,
            grid_padding,
            border_bg,
            border_brush,
            border_thickness,
            border_corner_radius,
            ctrl_bg,
            ctrl_border_brush,
            ctrl_border_thickness,
            vth_statics,
            collapsed_box,
            horiz_center_box,
            horiz_left_box,
            vert_bottom_box,
            false_box,
            unset_key,
        })
    }
}

impl Drop for StartThreadProps {
    fn drop(&mut self) {
        unsafe {
            for ptr in [
                self.fe_width,
                self.fe_height,
                self.fe_min_width,
                self.fe_max_width,
                self.fe_min_height,
                self.fe_max_height,
                self.fe_horiz_align,
                self.fe_vert_align,
                self.fe_margin,
                self.ui_opacity,
                self.ui_hit_test,
                self.ui_visibility,
                self.panel_bg,
                self.grid_border_brush,
                self.grid_border_thickness,
                self.grid_corner_radius,
                self.grid_padding,
                self.border_bg,
                self.border_brush,
                self.border_thickness,
                self.border_corner_radius,
                self.ctrl_bg,
                self.ctrl_border_brush,
                self.ctrl_border_thickness,
                self.vth_statics,
                self.collapsed_box,
                self.horiz_center_box,
                self.horiz_left_box,
                self.vert_bottom_box,
                self.false_box,
            ] {
                if !ptr.is_null() {
                    com_release(ptr);
                }
            }
        }
    }
}

struct StartTrackedTarget {
    key: usize,
    kind: StartTargetKind,
    insp: *mut c_void,
    do_iface: *mut c_void,
    do2_iface: *mut c_void,
    cb_tokens: Vec<(*mut c_void, i64)>,
    orig_bg: PropSnapshot,
    orig_border_brush: PropSnapshot,
    orig_border_thickness: PropSnapshot,
    orig_corner_radius: PropSnapshot,
    orig_opacity: PropSnapshot,
    orig_hit_test: PropSnapshot,
    orig_visibility: PropSnapshot,
    orig_width: PropSnapshot,
    orig_height: PropSnapshot,
    orig_min_width: PropSnapshot,
    orig_max_width: PropSnapshot,
    orig_min_height: PropSnapshot,
    orig_max_height: PropSnapshot,
    orig_horiz_align: PropSnapshot,
    orig_vert_align: PropSnapshot,
    orig_margin: PropSnapshot,
    orig_padding: PropSnapshot,
    wv_iface: *mut c_void,
    wv_nav_token: i64,
    orig_wv_bg: Option<Color>,
    bg_modified: bool,
    vis_modified: bool,
    size_modified: bool,
    applied_sig: Option<StartApplySig>,
    reapply_pending: bool,
    cb_burst_window: Option<std::time::Instant>,
    cb_burst_count: u32,
}

impl Drop for StartTrackedTarget {
    fn drop(&mut self) {
        unsafe {
            if !self.wv_iface.is_null() {
                if let Some(orig) = self.orig_wv_bg.take() {
                    let _ = set_webview_default_bg(self.wv_iface, orig, None);
                }
                if self.wv_nav_token != 0 {
                    type RemoveNavFn = unsafe extern "system" fn(*mut c_void, i64) -> HRESULT;
                    let rem_fn: RemoveNavFn = crate::vtable_slot(self.wv_iface, 22);
                    let _ = rem_fn(self.wv_iface, self.wv_nav_token);
                    self.wv_nav_token = 0;
                }
                com_release(self.wv_iface);
                self.wv_iface = std::ptr::null_mut();
            }
            if !self.do2_iface.is_null() {
                let vtbl = &**(self.do2_iface as *const *const IDependencyObject2Vtbl);
                for (dp, token) in self.cb_tokens.drain(..) {
                    if token != 0 && !dp.is_null() {
                        let _ = (vtbl.unregister_property_changed_callback)(
                            self.do2_iface,
                            dp,
                            token,
                        );
                    }
                }
                com_release(self.do2_iface);
            }
            if !self.do_iface.is_null() {
                com_release(self.do_iface);
            }
            if !self.insp.is_null() {
                com_release(self.insp);
            }
        }
    }
}

#[derive(Default)]
struct StartThreadUiState {
    props: Option<StartThreadProps>,
    targets: HashMap<usize, StartTrackedTarget>,
    in_flight: HashSet<usize>,
    handle_to_key: HashMap<u64, usize>,
}

thread_local! {
    static START_UI_STATE: RefCell<StartThreadUiState> = RefCell::new(StartThreadUiState::default());
}

unsafe fn ensure_start_ui_props() -> bool {
    let already = START_UI_STATE.with(|cell| {
        cell.try_borrow()
            .map(|s| s.props.is_some())
            .unwrap_or(false)
    });
    if already {
        return true;
    }
    let Some(new_props) = StartThreadProps::init() else {
        return false;
    };
    let surplus = START_UI_STATE.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut() {
            if state.props.is_none() {
                state.props = Some(new_props);
                return None;
            }
        }
        Some(new_props)
    });
    drop(surplus);
    START_UI_STATE.with(|cell| {
        cell.try_borrow()
            .map(|s| s.props.is_some())
            .unwrap_or(false)
    })
}

unsafe fn register_start_target_on_ui_thread(
    ctx: &StartTapContext,
    handle: u64,
    insp: *mut c_void,
    kind: StartTargetKind,
    name: &str,
) -> Option<usize> {
    if insp.is_null() {
        return None;
    }
    let key = canonical_iunknown_key(insp);
    if key == 0 {
        com_release(insp);
        return None;
    }
    let already_tracked = START_UI_STATE.with(|cell| {
        cell.try_borrow()
            .map(|s| s.targets.contains_key(&key) || s.in_flight.contains(&key))
            .unwrap_or(false)
    });
    if already_tracked {
        if handle != 0 {
            START_UI_STATE.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    state.handle_to_key.insert(handle, key);
                }
            });
        }
        com_release(insp);
        return Some(key);
    }

    let do_iface = com_qi(insp, &IID_IDEPENDENCY_OBJECT);
    if do_iface.is_null() {
        com_release(insp);
        return None;
    }
    let do2_iface = com_qi(insp, &IID_IDEPENDENCY_OBJECT2);
    ctx.register_current_ui_dispatcher(do_iface);

    let new_target = StartTrackedTarget {
        key,
        kind,
        insp,
        do_iface,
        do2_iface,
        cb_tokens: Vec::new(),
        orig_bg: PropSnapshot::default(),
        orig_border_brush: PropSnapshot::default(),
        orig_border_thickness: PropSnapshot::default(),
        orig_corner_radius: PropSnapshot::default(),
        orig_opacity: PropSnapshot::default(),
        orig_hit_test: PropSnapshot::default(),
        orig_visibility: PropSnapshot::default(),
        orig_width: PropSnapshot::default(),
        orig_height: PropSnapshot::default(),
        orig_min_width: PropSnapshot::default(),
        orig_max_width: PropSnapshot::default(),
        orig_min_height: PropSnapshot::default(),
        orig_max_height: PropSnapshot::default(),
        orig_horiz_align: PropSnapshot::default(),
        orig_vert_align: PropSnapshot::default(),
        orig_margin: PropSnapshot::default(),
        orig_padding: PropSnapshot::default(),
        wv_iface: std::ptr::null_mut(),
        wv_nav_token: 0,
        orig_wv_bg: None,
        bg_modified: false,
        vis_modified: false,
        size_modified: false,
        applied_sig: None,
        reapply_pending: false,
        cb_burst_window: None,
        cb_burst_count: 0,
    };
    let rejected = START_UI_STATE.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return Some(new_target);
        };
        if state.targets.contains_key(&key) || state.in_flight.contains(&key) {
            if handle != 0 {
                state.handle_to_key.insert(handle, key);
            }
            return Some(new_target);
        }
        if handle != 0 {
            state.handle_to_key.insert(handle, key);
        }
        state.targets.insert(key, new_target);
        None
    });
    if let Some(unused) = rejected {
        drop(unused);
        return Some(key);
    }
    if matches!(
        kind,
        StartTargetKind::MainSurface | StartTargetKind::AcrylicOverlay
    ) {
        let count = ctx.set_surface_present(key, true);
        diag_start_log(&format!(
            "Registered {kind:?} name='{name}' key=0x{key:X} handle={handle} total_surfaces={count}"
        ));
    } else if matches!(
        kind,
        StartTargetKind::CompanionSurface | StartTargetKind::CompanionHost
    ) {
        diag_start_log(&format!(
            "Registered {kind:?} name='{name}' key=0x{key:X} handle={handle}"
        ));
    }
    Some(key)
}

unsafe fn invalidate_sizing_targets_on_ui_thread(ctx: &Arc<StartTapContext>, tid: u32) {
    let mut to_reapply: Vec<usize> = Vec::new();
    START_UI_STATE.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return;
        };
        for target in state.targets.values_mut() {
            if matches!(
                target.kind,
                StartTargetKind::SizingFrame | StartTargetKind::DropShadow
            ) {
                target.applied_sig = None;
                if !target.reapply_pending {
                    target.reapply_pending = true;
                    to_reapply.push(target.key);
                }
            }
        }
    });
    if !to_reapply.is_empty() {
        let ctx_c = Arc::clone(ctx);
        let keys_c = to_reapply.clone();
        if !ctx.enqueue_on_tid(tid, false, move || {
            START_UI_STATE.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    for &k in &keys_c {
                        if let Some(t) = state.targets.get_mut(&k) {
                            t.reapply_pending = false;
                        }
                    }
                }
            });
            if !GLOBAL_SHUTDOWN.load(Ordering::Acquire) && !ctx_c.shutdown.load(Ordering::Acquire) {
                let latest_cfg = ctx_c.snapshot();
                if latest_cfg.enabled && !latest_cfg.shutdown {
                    for &k in &keys_c {
                        apply_target_on_ui_thread(&ctx_c, k, &latest_cfg);
                    }
                }
            }
        }) {
            START_UI_STATE.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    for k in to_reapply {
                        if let Some(t) = state.targets.get_mut(&k) {
                            t.reapply_pending = false;
                        }
                    }
                }
            });
        }
    }
}

unsafe fn remove_start_handle_on_ui_thread(ctx: &Arc<StartTapContext>, handle: u64) {
    let removed = START_UI_STATE.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return None;
        };
        let key = state.handle_to_key.remove(&handle)?;
        state.in_flight.remove(&key);
        let target = state.targets.remove(&key);
        Some((key, target))
    });
    if let Some((key, target_opt)) = removed {
        let is_surface = target_opt.as_ref().is_some_and(|t| {
            matches!(
                t.kind,
                StartTargetKind::MainSurface | StartTargetKind::AcrylicOverlay
            )
        });
        let is_companion = target_opt.as_ref().is_some_and(|t| {
            matches!(
                t.kind,
                StartTargetKind::CompanionSurface | StartTargetKind::CompanionHost
            )
        });
        drop(target_opt);
        if is_surface {
            let _ = ctx.set_surface_present(key, false);
        }
        if is_companion && !ctx.shutdown.load(Ordering::Acquire) {
            let tid = GetCurrentThreadId();
            invalidate_sizing_targets_on_ui_thread(ctx, tid);
        }
    }
}

unsafe fn apply_surface_border_style(
    ctx: &StartTapContext,
    target: &mut StartTrackedTarget,
    props: &StartPropsCopy,
    cfg: &StartConfigSnapshot,
    t: f64,
    label: &str,
) {
    let (fill_brush, mode_used, rim_brush) = match cfg.style {
        STYLE_GLASS => {
            let base = if cfg.wallpaper_is_light { 0xEEF0F5 } else { 0x111216 };
            let col = crate::blend_adaptive_tint(base, cfg.adaptive_tint_rgb, 0.24);
            let (fill, mode_used) = liquid_glass_brush(
                target.insp,
                28.0,
                1.30,
                col,
                0.46 + 0.34 * (t as f32),
                glass_fallback_argb(col, t, 0xAE),
            );
            (
                fill,
                mode_used,
                liquid_rim_brush(0x18FF_FFFF, 0x10FF_FFFF, 0x10FF_FFFF, 0x14FF_FFFF),
            )
        }
        STYLE_DOCKED => {
            let base = if cfg.wallpaper_is_light { 0xDCE0E8 } else { 0x10131A };
            let col = crate::blend_adaptive_tint(base, cfg.adaptive_tint_rgb, 0.34);
            let (fill, mode_used) = liquid_glass_brush(
                target.insp,
                18.0,
                1.20,
                col,
                0.50 + 0.28 * (t as f32),
                glass_fallback_argb(col, t, 0xA4),
            );
            (
                fill,
                mode_used,
                liquid_rim_brush(0xE8FF_FFFF, 0x48FF_FFFF, 0x12FF_FFFF, 0x00FF_FFFF),
            )
        }
        STYLE_BENTO => {
            let base = if cfg.wallpaper_is_light { 0xECEFF6 } else { 0x0E0F14 };
            let col = crate::blend_adaptive_tint(base, cfg.adaptive_tint_rgb, 0.26);
            let (fill, mode_used) = liquid_glass_brush(
                target.insp,
                22.0,
                1.35,
                col,
                0.52 + 0.30 * (t as f32),
                glass_fallback_argb(col, t, 0xB4),
            );
            (
                fill,
                mode_used,
                liquid_rim_brush(0x38FF_FFFF, 0x16FF_FFFF, 0x16FF_FFFF, 0x24FF_FFFF),
            )
        }
        STYLE_FRAME => {
            let base = if cfg.wallpaper_is_light { 0xE8ECF4 } else { 0x0E1118 };
            let col = crate::blend_adaptive_tint(base, cfg.adaptive_tint_rgb, 0.28);
            let (fill, mode_used) = liquid_glass_brush(
                target.insp,
                14.0,
                1.18,
                col,
                0.36 + 0.30 * (t as f32),
                glass_fallback_argb(col, t, 0x86),
            );
            (
                fill,
                mode_used,
                liquid_rim_brush(0xDCFF_FFFF, 0x90FF_FFFF, 0x90FF_FFFF, 0xB8FF_FFFF),
            )
        }
        STYLE_OBSIDIAN => {
            let fill_argb = 0xFE06_0608u32;
            (
                solid_brush(fill_argb),
                3,
                liquid_rim_brush(0x2CFF_FFFF, 0x14FF_FFFF, 0x10FF_FFFF, 0x14FF_FFFF),
            )
        }
        _ => {
            let base = if cfg.wallpaper_is_light { 0xF4F7FC } else { 0x1A1E2A };
            let col = crate::blend_adaptive_tint(base, cfg.adaptive_tint_rgb, 0.48);
            let (fill, mode_used) = liquid_glass_brush(
                target.insp,
                8.0,
                1.25,
                col,
                0.14 + 0.30 * (t as f32),
                glass_fallback_argb(col, t, 0x3C),
            );
            (
                fill,
                mode_used,
                liquid_rim_brush(0x68FF_FFFF, 0x22FF_FFFF, 0x18FF_FFFF, 0x2CFF_FFFF),
            )
        }
    };
    let hr = set_brush_dp(target.do_iface, props.border_bg, fill_brush);
    ctx.last_hr.store(hr.0, Ordering::Release);
    if let Some(s) = ctx.shared() {
        s.last_hr.store(hr.0, Ordering::Release);
    }
    if hr.is_ok() {
        ctx.inc_vtc_apply_ok();
    }
    diag_start_log(&format!(
        "Apply {label} style={} opacity={} brush_mode={} hr=0x{:08X}",
        cfg.style, cfg.opacity, mode_used, hr.0 as u32
    ));
    let _ = set_brush_dp(target.do_iface, props.border_brush, rim_brush);
    match cfg.style {
        STYLE_DOCKED => {
            set_boxed_thickness_dp(
                target.do_iface,
                props.border_thickness,
                props.border_thickness,
                1,
                2,
                1,
                0,
            );
            crate::set_corner_radius_4_dp(
                target.do_iface,
                props.border_corner_radius,
                props.border_corner_radius,
                cfg.corner_radius,
                cfg.corner_radius,
                0,
                0,
            );
        }
        STYLE_BENTO => {
            set_boxed_thickness_dp(
                target.do_iface,
                props.border_thickness,
                props.border_thickness,
                1,
                1,
                1,
                1,
            );
            set_corner_radius_dp(
                target.do_iface,
                props.border_corner_radius,
                props.border_corner_radius,
                cfg.corner_radius.max(24),
            );
        }
        STYLE_FRAME => {
            set_boxed_thickness_dp(
                target.do_iface,
                props.border_thickness,
                props.border_thickness,
                2,
                2,
                2,
                2,
            );
            set_corner_radius_dp(
                target.do_iface,
                props.border_corner_radius,
                props.border_corner_radius,
                4,
            );
        }
        STYLE_GLASS | STYLE_OBSIDIAN => {
            set_boxed_thickness_dp(
                target.do_iface,
                props.border_thickness,
                props.border_thickness,
                1,
                1,
                1,
                1,
            );
            set_corner_radius_dp(
                target.do_iface,
                props.border_corner_radius,
                props.border_corner_radius,
                cfg.corner_radius.min(18),
            );
        }
        _ => {
            set_boxed_thickness_dp(
                target.do_iface,
                props.border_thickness,
                props.border_thickness,
                1,
                1,
                1,
                1,
            );
            set_corner_radius_dp(
                target.do_iface,
                props.border_corner_radius,
                props.border_corner_radius,
                cfg.corner_radius,
            );
        }
    }
    target.bg_modified = true;
}

fn search_webview_css(cfg: &StartConfigSnapshot) -> String {
    let (shell_bg, card_bg, hover_bg, border_col, radius_px, text_col, muted_col) = match cfg.style {
        STYLE_BENTO => (
            "transparent",
            "rgba(8, 10, 16, 0.44)",
            "rgba(255, 255, 255, 0.08)",
            "rgba(255, 255, 255, 0.14)",
            "18px",
            "rgba(246, 248, 252, 0.96)",
            "rgba(200, 206, 220, 0.72)",
        ),
        STYLE_GLASS => (
            "transparent",
            "transparent",
            "rgba(255, 255, 255, 0.09)",
            "transparent",
            "12px",
            "rgba(246, 248, 252, 0.96)",
            "rgba(200, 206, 220, 0.74)",
        ),
        STYLE_DOCKED => (
            "transparent",
            "rgba(10, 12, 18, 0.34)",
            "rgba(255, 255, 255, 0.08)",
            "rgba(255, 255, 255, 0.12)",
            "10px",
            "rgba(246, 248, 252, 0.96)",
            "rgba(200, 206, 220, 0.72)",
        ),
        STYLE_FRAME => (
            "transparent",
            "rgba(8, 10, 14, 0.30)",
            "rgba(255, 255, 255, 0.10)",
            "rgba(255, 255, 255, 0.72)",
            "4px",
            "rgba(250, 250, 252, 0.98)",
            "rgba(205, 210, 220, 0.76)",
        ),
        STYLE_OBSIDIAN => (
            "#060608",
            "rgba(18, 18, 22, 0.96)",
            "rgba(255, 255, 255, 0.08)",
            "rgba(255, 255, 255, 0.14)",
            "12px",
            "rgba(246, 246, 250, 0.96)",
            "rgba(188, 190, 198, 0.74)",
        ),
        _ => (
            "transparent",
            "rgba(255, 255, 255, 0.05)",
            "rgba(255, 255, 255, 0.09)",
            "rgba(255, 255, 255, 0.14)",
            "14px",
            "rgba(248, 250, 254, 0.96)",
            "rgba(210, 215, 225, 0.76)",
        ),
    };
    format!(
        "html, body, #root, #qfContainer, .qfContainer, .searchHome, .rootContainer, [data-theme], [class*='background'], [class*='container']:not([role='tooltip']):not([class*='tooltip']):not([class*='Tooltip']), [class*='Container']:not([role='tooltip']):not([class*='tooltip']):not([class*='Tooltip']), [class*='surface'], [class*='Surface'] {{ background: {shell_bg} !important; background-color: {shell_bg} !important; box-shadow: none !important; }} \
         body {{ color: {text_col} !important; }} \
         [class*='card']:not([role='tooltip']):not([class*='tooltip']):not([class*='Tooltip']), [class*='Card']:not([role='tooltip']):not([class*='tooltip']):not([class*='Tooltip']), [class*='preview'], [class*='Preview'], .previewPane, .suggGrp, .leftColumn, .rightColumn {{ background: {card_bg} !important; border: 1px solid {border_col} !important; border-radius: {radius_px} !important; box-shadow: none !important; }} \
         [class*='sugg']:hover, [class*='result']:hover, [role='option']:hover, [role='option'][aria-selected='true'] {{ background: {hover_bg} !important; border-radius: 10px !important; }} \
         [role='tooltip'], [class*='tooltip'], [class*='Tooltip'] {{ display: none !important; opacity: 0 !important; pointer-events: none !important; }} \
         [class*='secondary'], [class*='subtitle'], [class*='Subtitle'], .meta {{ color: {muted_col} !important; }} \
         ::-webkit-scrollbar {{ width: 6px; }} ::-webkit-scrollbar-thumb {{ background: rgba(255,255,255,0.18); border-radius: 3px; }} ::-webkit-scrollbar-track {{ background: transparent; }}"
    )
}

unsafe fn set_webview_default_bg(
    wv: *mut c_void,
    color: Color,
    capture: Option<&mut Option<Color>>,
) -> bool {
    if wv.is_null() {
        return false;
    }
    type GetCtrlFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
    let get_ctrl: GetCtrlFn = crate::vtable_slot(wv, 7);
    let mut ctrl_raw = std::ptr::null_mut();
    let ctrl_hr = get_ctrl(wv, &mut ctrl_raw);
    if ctrl_hr.is_err() || ctrl_raw.is_null() {
        return false;
    }
    let ctrl2 = com_qi(ctrl_raw, &IID_ICORE_WEBVIEW2_CONTROLLER2);
    com_release(ctrl_raw);
    if ctrl2.is_null() {
        return false;
    }
    if let Some(slot) = capture {
        if slot.is_none() {
            type GetBgFn = unsafe extern "system" fn(*mut c_void, *mut Color) -> HRESULT;
            let get_bg: GetBgFn = crate::vtable_slot(ctrl2, 6);
            let mut cur = Color { A: 255, R: 0, G: 0, B: 0 };
            if get_bg(ctrl2, &mut cur).is_ok() {
                *slot = Some(cur);
            }
        }
    }
    type PutBgFn = unsafe extern "system" fn(*mut c_void, Color) -> HRESULT;
    let put_bg: PutBgFn = crate::vtable_slot(ctrl2, 7);
    let hr = put_bg(ctrl2, color);
    com_release(ctrl2);
    diag_start_log(&format!(
        "SearchWebView DefaultBackgroundColor=({},{},{},{}) hr=0x{:08X}",
        color.A, color.R, color.G, color.B, hr.0 as u32
    ));
    hr.is_ok()
}

unsafe fn inject_search_webview_css(wv: *mut c_void, cfg: &StartConfigSnapshot, remove: bool) {
    if wv.is_null() {
        return;
    }
    type GetSourceFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
    type ExecScriptFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
    let get_src: GetSourceFn = crate::vtable_slot(wv, 10);
    let mut uri_raw = std::ptr::null_mut();
    let src_hr = get_src(wv, &mut uri_raw);
    if src_hr.is_err() || uri_raw.is_null() {
        return;
    }
    let raw_uri = {
        let uri = Uri::from_raw(uri_raw);
        uri.RawUri().map(|s| s.to_string()).unwrap_or_default()
    };
    let uri_low = raw_uri.to_ascii_lowercase();
    let is_search_doc = uri_low.contains("searchapp")
        || uri_low.contains("bing.com")
        || uri_low.contains("ms-appx-web")
        || uri_low.starts_with("about:");
    if !is_search_doc {
        diag_start_log(&format!("SearchWebView skip uri='{raw_uri}'"));
        return;
    }
    let js = if remove {
        "(() => { const el = document.getElementById('litewall-search-theme'); if (el) el.remove(); if (window.__lwTipSuppress) { document.removeEventListener('mouseover', window.__lwTipSuppress, true); delete window.__lwTipSuppress; } document.querySelectorAll('[data-lw-title]').forEach((n) => { n.setAttribute('title', n.getAttribute('data-lw-title') || ''); n.removeAttribute('data-lw-title'); }); })()"
            .to_string()
    } else {
        let css = search_webview_css(cfg);
        let escaped = css
            .replace('\\', "\\\\")
            .replace('`', "\\`")
            .replace("${", "\\${");
        format!(
            "(() => {{ const id='litewall-search-theme'; let el=document.getElementById(id); if(!el){{ el=document.createElement('style'); el.id=id; (document.head||document.documentElement).appendChild(el); }} el.textContent=`{escaped}`; if(!window.__lwTipSuppress){{ window.__lwTipSuppress=(ev)=>{{ const t=ev.target&&ev.target.closest?ev.target.closest(\"[role='option'][title],li[title],.sugg[title],[class*='sugg'][title],[class*='result'][title]\"):null; if(t){{ t.setAttribute('data-lw-title',t.getAttribute('title')||''); t.removeAttribute('title'); }} }}; document.addEventListener('mouseover',window.__lwTipSuppress,true); }} return 'ok'; }})()"
        )
    };
    let exec_fn: ExecScriptFn = crate::vtable_slot(wv, 9);
    let h = HSTRING::from(js);
    let raw_h: *mut c_void = std::mem::transmute_copy(&h);
    let mut op_raw = std::ptr::null_mut();
    let hr = exec_fn(wv, raw_h, &mut op_raw);
    if !op_raw.is_null() {
        com_release(op_raw);
    }
    diag_start_log(&format!(
        "SearchWebView CSS remove={remove} uri='{raw_uri}' hr=0x{:08X}",
        hr.0 as u32
    ));
}

#[repr(C)]
struct SearchNavCompletedHandler {
    vtbl: *const SearchNavCompletedVtbl,
    refs: AtomicU32,
    ctx: Arc<StartTapContext>,
}

#[repr(C)]
struct SearchNavCompletedVtbl {
    base: IUnknownVtbl,
    invoke: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
}

static SEARCH_NAV_VTBL: SearchNavCompletedVtbl = SearchNavCompletedVtbl {
    base: IUnknownVtbl {
        query_interface: snv_qi,
        add_ref: snv_add_ref,
        release: snv_release,
    },
    invoke: snv_invoke,
};

unsafe extern "system" fn snv_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_TYPED_EVENT_HANDLER_WV2_NAV_COMPLETED {
        snv_add_ref(this);
        *ppv = this;
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn snv_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const SearchNavCompletedHandler))
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn snv_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const SearchNavCompletedHandler);
    let prev = obj.refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut SearchNavCompletedHandler));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    prev - 1
}

unsafe extern "system" fn snv_invoke(
    this: *mut c_void,
    sender: *mut c_void,
    _args: *mut c_void,
) -> HRESULT {
    let h = &*(this as *const SearchNavCompletedHandler);
    if GLOBAL_SHUTDOWN.load(Ordering::Acquire) || h.ctx.shutdown.load(Ordering::Acquire) {
        return S_OK;
    }
    let cfg = h.ctx.snapshot();
    if cfg.enabled && !cfg.shutdown && !sender.is_null() {
        let wv = com_qi(sender, &IID_WEBVIEW2_STANDALONE_IWEBVIEW2);
        if !wv.is_null() {
            let bg = if cfg.style == STYLE_OBSIDIAN {
                Color { A: 255, R: 6, G: 6, B: 8 }
            } else {
                Color { A: 0, R: 0, G: 0, B: 0 }
            };
            let _ = set_webview_default_bg(wv, bg, None);
            inject_search_webview_css(wv, &cfg, false);
            com_release(wv);
        }
    }
    S_OK
}

unsafe fn apply_target_on_ui_thread(
    ctx: &Arc<StartTapContext>,
    key: usize,
    cfg: &StartConfigSnapshot,
) {
    if !ensure_start_ui_props() {
        return;
    }
    let active = cfg.enabled && !cfg.shutdown;
    let sig = StartApplySig::from_cfg(active, cfg, monitor_work_area_dips());
    let unchanged = START_UI_STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|s| s.targets.get(&key).map(|t| t.applied_sig == Some(sig)))
            .unwrap_or(false)
    });
    if unchanged {
        return;
    }
    let extracted: Option<(StartPropsCopy, StartTrackedTarget)> = START_UI_STATE.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return None;
        };
        let props = state.props.as_ref()?.copy_ptrs();
        let target = state.targets.remove(&key)?;
        state.in_flight.insert(key);
        Some((props, target))
    });
    let Some((props, mut target_owned)) = extracted else {
        return;
    };
    let target = &mut target_owned;

    {
        let unset = props.unset_key;
        match target.kind {
            StartTargetKind::MainSurface | StartTargetKind::AcrylicOverlay => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, props.border_bg, unset);
                target
                    .orig_border_brush
                    .ensure_captured(target.do_iface, props.border_brush, unset);
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    props.border_thickness,
                    unset,
                );
                target.orig_corner_radius.ensure_captured(
                    target.do_iface,
                    props.border_corner_radius,
                    unset,
                );
                target
                    .orig_opacity
                    .ensure_captured(target.do_iface, props.ui_opacity, unset);
                target
                    .orig_hit_test
                    .ensure_captured(target.do_iface, props.ui_hit_test, unset);
            }
            StartTargetKind::CompanionSurface => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, props.border_bg, unset);
                target
                    .orig_border_brush
                    .ensure_captured(target.do_iface, props.border_brush, unset);
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    props.border_thickness,
                    unset,
                );
                target.orig_corner_radius.ensure_captured(
                    target.do_iface,
                    props.border_corner_radius,
                    unset,
                );
                target
                    .orig_visibility
                    .ensure_captured(target.do_iface, props.ui_visibility, unset);
            }
            StartTargetKind::CompanionHost => {
                target
                    .orig_visibility
                    .ensure_captured(target.do_iface, props.ui_visibility, unset);
            }
            StartTargetKind::DropShadow => {
                target
                    .orig_corner_radius
                    .ensure_captured(target.do_iface, props.border_corner_radius, unset);
                target
                    .orig_opacity
                    .ensure_captured(target.do_iface, props.ui_opacity, unset);
                target
                    .orig_max_width
                    .ensure_captured(target.do_iface, props.fe_max_width, unset);
                target
                    .orig_horiz_align
                    .ensure_captured(target.do_iface, props.fe_horiz_align, unset);
                target
                    .orig_vert_align
                    .ensure_captured(target.do_iface, props.fe_vert_align, unset);
                target
                    .orig_margin
                    .ensure_captured(target.do_iface, props.fe_margin, unset);
            }
            StartTargetKind::SizingFrame => {
                target
                    .orig_width
                    .ensure_captured(target.do_iface, props.fe_width, unset);
                target
                    .orig_height
                    .ensure_captured(target.do_iface, props.fe_height, unset);
                target
                    .orig_min_width
                    .ensure_captured(target.do_iface, props.fe_min_width, unset);
                target
                    .orig_max_width
                    .ensure_captured(target.do_iface, props.fe_max_width, unset);
                target
                    .orig_min_height
                    .ensure_captured(target.do_iface, props.fe_min_height, unset);
                target
                    .orig_max_height
                    .ensure_captured(target.do_iface, props.fe_max_height, unset);
                target
                    .orig_horiz_align
                    .ensure_captured(target.do_iface, props.fe_horiz_align, unset);
                target
                    .orig_vert_align
                    .ensure_captured(target.do_iface, props.fe_vert_align, unset);
                target
                    .orig_margin
                    .ensure_captured(target.do_iface, props.fe_margin, unset);
                target
                    .orig_corner_radius
                    .ensure_captured(target.do_iface, props.grid_corner_radius, unset);
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, props.panel_bg, unset);
            }
            StartTargetKind::SearchBox => {
                target
                    .orig_visibility
                    .ensure_captured(target.do_iface, props.ui_visibility, unset);
                target
                    .orig_height
                    .ensure_captured(target.do_iface, props.fe_height, unset);
                target
                    .orig_margin
                    .ensure_captured(target.do_iface, props.fe_margin, unset);
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, props.ctrl_bg, unset);
                target.orig_border_brush.ensure_captured(
                    target.do_iface,
                    props.ctrl_border_brush,
                    unset,
                );
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    props.ctrl_border_thickness,
                    unset,
                );
            }
            StartTargetKind::SearchBoxBg => {
                let is_grid = insp_get_class_name(target.insp).ends_with("Grid");
                if is_grid {
                    target
                        .orig_bg
                        .ensure_captured(target.do_iface, props.panel_bg, unset);
                    target.orig_border_brush.ensure_captured(
                        target.do_iface,
                        props.grid_border_brush,
                        unset,
                    );
                    target.orig_border_thickness.ensure_captured(
                        target.do_iface,
                        props.grid_border_thickness,
                        unset,
                    );
                    target.orig_corner_radius.ensure_captured(
                        target.do_iface,
                        props.grid_corner_radius,
                        unset,
                    );
                } else {
                    target
                        .orig_bg
                        .ensure_captured(target.do_iface, props.border_bg, unset);
                    target.orig_border_brush.ensure_captured(
                        target.do_iface,
                        props.border_brush,
                        unset,
                    );
                    target.orig_border_thickness.ensure_captured(
                        target.do_iface,
                        props.border_thickness,
                        unset,
                    );
                    target.orig_corner_radius.ensure_captured(
                        target.do_iface,
                        props.border_corner_radius,
                        unset,
                    );
                }
            }
            StartTargetKind::PinnedCard
            | StartTargetKind::RecentPill
            | StartTargetKind::ShowMorePill
            | StartTargetKind::AllAppsHeader => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, props.panel_bg, unset);
                target.orig_border_brush.ensure_captured(
                    target.do_iface,
                    props.grid_border_brush,
                    unset,
                );
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    props.grid_border_thickness,
                    unset,
                );
                target.orig_corner_radius.ensure_captured(
                    target.do_iface,
                    props.grid_corner_radius,
                    unset,
                );
                target
                    .orig_padding
                    .ensure_captured(target.do_iface, props.grid_padding, unset);
                target
                    .orig_margin
                    .ensure_captured(target.do_iface, props.fe_margin, unset);
                target
                    .orig_horiz_align
                    .ensure_captured(target.do_iface, props.fe_horiz_align, unset);
                target
                    .orig_visibility
                    .ensure_captured(target.do_iface, props.ui_visibility, unset);
            }
            StartTargetKind::PinnedHeader => {
                target
                    .orig_visibility
                    .ensure_captured(target.do_iface, props.ui_visibility, unset);
            }
            StartTargetKind::LetterBadge => {
                target
                    .orig_visibility
                    .ensure_captured(target.do_iface, props.ui_visibility, unset);
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, props.ctrl_bg, unset);
                target.orig_border_brush.ensure_captured(
                    target.do_iface,
                    props.ctrl_border_brush,
                    unset,
                );
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    props.ctrl_border_thickness,
                    unset,
                );
            }
            StartTargetKind::SearchPageRoot => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, props.ctrl_bg, unset);
            }
            StartTargetKind::SearchHostBoxBg => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, props.border_bg, unset);
                target.orig_border_brush.ensure_captured(
                    target.do_iface,
                    props.border_brush,
                    unset,
                );
            }
            StartTargetKind::SearchWebView => {}
            StartTargetKind::RecommendedSection
            | StartTargetKind::AllAppsSection
            | StartTargetKind::Tooltip => {
                target
                    .orig_visibility
                    .ensure_captured(target.do_iface, props.ui_visibility, unset);
            }
            StartTargetKind::FooterSection => {
                target
                    .orig_visibility
                    .ensure_captured(target.do_iface, props.ui_visibility, unset);
                target
                    .orig_height
                    .ensure_captured(target.do_iface, props.fe_height, unset);
                target
                    .orig_margin
                    .ensure_captured(target.do_iface, props.fe_margin, unset);
            }
            StartTargetKind::FooterFrame => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, props.panel_bg, unset);
                target.orig_border_brush.ensure_captured(
                    target.do_iface,
                    props.grid_border_brush,
                    unset,
                );
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    props.grid_border_thickness,
                    unset,
                );
                target.orig_corner_radius.ensure_captured(
                    target.do_iface,
                    props.grid_corner_radius,
                    unset,
                );
                target
                    .orig_margin
                    .ensure_captured(target.do_iface, props.fe_margin, unset);
            }
        }

        if target.cb_tokens.is_empty() && !target.do2_iface.is_null() {
            let vtbl2 = &**(target.do2_iface as *const *const IDependencyObject2Vtbl);
            let mut watch = |dp: *mut c_void, prop_tag: u8| {
                if !dp.is_null() {
                    let cb = StartPropChangedCb::create(target.key, prop_tag);
                    let mut token = 0i64;
                    if (vtbl2.register_property_changed_callback)(
                        target.do2_iface,
                        dp,
                        cb,
                        &mut token,
                    )
                    .is_ok()
                        && token != 0
                    {
                        target.cb_tokens.push((dp, token));
                    }
                    com_release(cb);
                }
            };
            match target.kind {
                StartTargetKind::MainSurface => watch(props.border_bg, PROP_BORDER_BG),
                StartTargetKind::CompanionSurface => {
                    watch(props.border_bg, PROP_BORDER_BG);
                    watch(props.ui_visibility, PROP_VISIBILITY);
                }
                StartTargetKind::CompanionHost => {
                    watch(props.ui_visibility, PROP_VISIBILITY);
                }
                StartTargetKind::AcrylicOverlay => {
                    watch(props.border_bg, PROP_BORDER_BG);
                    watch(props.ui_opacity, PROP_OPACITY);
                }
                StartTargetKind::SearchBox => {
                    watch(props.ui_visibility, PROP_VISIBILITY);
                    watch(props.ctrl_bg, PROP_CTRL_BG);
                }
                StartTargetKind::SearchBoxBg => {
                    if insp_get_class_name(target.insp).ends_with("Grid") {
                        watch(props.panel_bg, PROP_PANEL_BG);
                    } else {
                        watch(props.border_bg, PROP_BORDER_BG);
                    }
                }
                StartTargetKind::RecommendedSection
                | StartTargetKind::AllAppsSection
                | StartTargetKind::FooterSection
                | StartTargetKind::PinnedHeader
                | StartTargetKind::Tooltip => watch(props.ui_visibility, PROP_VISIBILITY),
                StartTargetKind::FooterFrame
                | StartTargetKind::PinnedCard
                | StartTargetKind::RecentPill
                | StartTargetKind::ShowMorePill
                | StartTargetKind::AllAppsHeader => watch(props.panel_bg, PROP_PANEL_BG),
                StartTargetKind::LetterBadge
                | StartTargetKind::SearchPageRoot
                | StartTargetKind::SearchHostBoxBg
                | StartTargetKind::SearchWebView
                | StartTargetKind::DropShadow
                | StartTargetKind::SizingFrame => {}
            }
        }

        let _guard = crate::ModifyingGuard::enter();
        let t = f64::from(cfg.opacity.min(100)) / 100.0;

        match target.kind {
            StartTargetKind::MainSurface => {
                if active {
                    let obj_name = fe_get_name(target.insp);
                    if obj_name == "StartInnerFrame" {
                        let _ = set_solid_brush_dp(target.do_iface, props.border_bg, 0x0000_0000);
                        set_corner_radius_dp(
                            target.do_iface,
                            props.border_corner_radius,
                            props.border_corner_radius,
                            cfg.corner_radius,
                        );
                        target.bg_modified = true;
                    } else {
                        apply_surface_border_style(ctx, target, &props, cfg, t, "MainSurface");
                    }
                } else if target.bg_modified {
                    target.orig_bg.restore(target.do_iface, props.border_bg, false);
                    target
                        .orig_border_brush
                        .restore(target.do_iface, props.border_brush, false);
                    target.orig_border_thickness.restore(
                        target.do_iface,
                        props.border_thickness,
                        false,
                    );
                    target.orig_corner_radius.restore(
                        target.do_iface,
                        props.border_corner_radius,
                        false,
                    );
                    target.bg_modified = false;
                }
            }
            StartTargetKind::CompanionSurface => {
                if active {
                    apply_surface_border_style(ctx, target, &props, cfg, t, "CompanionSurface");
                } else if target.bg_modified {
                    target.orig_bg.restore(target.do_iface, props.border_bg, false);
                    target
                        .orig_border_brush
                        .restore(target.do_iface, props.border_brush, false);
                    target.orig_border_thickness.restore(
                        target.do_iface,
                        props.border_thickness,
                        false,
                    );
                    target.orig_corner_radius.restore(
                        target.do_iface,
                        props.border_corner_radius,
                        false,
                    );
                    target.bg_modified = false;
                }
            }
            StartTargetKind::CompanionHost => {
                // Observation-only target so visibility flips trigger SizingFrame re-evaluation.
            }
            StartTargetKind::AcrylicOverlay => {
                if active {
                    if cfg.style == STYLE_BENTO {
                        let sheen = prismatic_rim_brush(
                            false,
                            &[
                                (0x10FF_FFFF, 0.0),
                                (0x0000_0000, 0.45),
                                (0x08FF_FFFF, 1.0),
                            ],
                        );
                        let _ = set_brush_dp(target.do_iface, props.border_bg, sheen);
                        let one = boxed_double(1.0);
                        if !one.is_null() {
                            let _ = do_set_value(target.do_iface, props.ui_opacity, one);
                            com_release(one);
                        }
                        if !props.ui_hit_test.is_null() && !props.false_box.is_null() {
                            let _ =
                                do_set_value(target.do_iface, props.ui_hit_test, props.false_box);
                        }
                    } else {
                        target
                            .orig_hit_test
                            .restore(target.do_iface, props.ui_hit_test, false);
                        let _ = set_solid_brush_dp(target.do_iface, props.border_bg, 0x0000_0000);
                        let zero = boxed_double(0.0);
                        if !zero.is_null() {
                            let _ = do_set_value(target.do_iface, props.ui_opacity, zero);
                            com_release(zero);
                        }
                    }
                    set_corner_radius_dp(
                        target.do_iface,
                        props.border_corner_radius,
                        props.border_corner_radius,
                        cfg.corner_radius,
                    );
                    target.bg_modified = true;
                } else if target.bg_modified {
                    target.orig_bg.restore(target.do_iface, props.border_bg, false);
                    target
                        .orig_opacity
                        .restore(target.do_iface, props.ui_opacity, false);
                    target
                        .orig_hit_test
                        .restore(target.do_iface, props.ui_hit_test, false);
                    target.orig_corner_radius.restore(
                        target.do_iface,
                        props.border_corner_radius,
                        false,
                    );
                    target.bg_modified = false;
                }
            }
            StartTargetKind::DropShadow => {
                if active {
                    if ctx.is_search_host {
                        let r = match cfg.style {
                            STYLE_FRAME => 4,
                            STYLE_BENTO => cfg.corner_radius.max(24),
                            STYLE_GLASS | STYLE_OBSIDIAN => cfg.corner_radius.min(18),
                            _ => cfg.corner_radius,
                        };
                        set_corner_radius_dp(
                            target.do_iface,
                            props.border_corner_radius,
                            props.border_corner_radius,
                            r,
                        );
                        if cfg.style == STYLE_CLEAR && cfg.opacity <= 15 {
                            let zero = boxed_double(0.0);
                            if !zero.is_null() {
                                let _ = do_set_value(target.do_iface, props.ui_opacity, zero);
                                com_release(zero);
                            }
                        } else {
                            target
                                .orig_opacity
                                .restore(target.do_iface, props.ui_opacity, false);
                        }
                        target.bg_modified = true;
                        target_owned.applied_sig = Some(sig);
                        let orphan = START_UI_STATE.with(|cell| {
                            if let Ok(mut state) = cell.try_borrow_mut() {
                                let still_live = state.in_flight.remove(&key);
                                if still_live && !state.targets.contains_key(&key) {
                                    state.targets.insert(key, target_owned);
                                    return None;
                                }
                            }
                            Some(target_owned)
                        });
                        if let Some(dead) = orphan {
                            drop(dead);
                        }
                        return;
                    }
                    let is_floating = cfg.style == STYLE_BENTO;
                    let is_docked = cfg.style == STYLE_DOCKED;
                    let (is_classic, host_avail) = inspect_host_frame_context(
                        props.vth_statics,
                        target.insp,
                        target.do_iface,
                    );
                    let companion_w = if is_classic {
                        None
                    } else {
                        detect_visible_companion_width(props.vth_statics, target.do_iface)
                    };
                    let dims = compute_safe_start_dims(
                        cfg.style,
                        cfg.size,
                        cfg.hide_search,
                        cfg.hide_footer,
                        host_avail,
                        companion_w,
                    );
                    let compact_h = cfg.hide_recommended && cfg.hide_all_apps;
                    target
                        .orig_horiz_align
                        .restore(target.do_iface, props.fe_horiz_align, false);
                    if is_classic {
                        target
                            .orig_max_width
                            .restore(target.do_iface, props.fe_max_width, false);
                        target
                            .orig_vert_align
                            .restore(target.do_iface, props.fe_vert_align, false);
                    } else {
                        let mw_box = boxed_double(dims.menu_w);
                        if !mw_box.is_null() {
                            let _ = do_set_value(target.do_iface, props.fe_max_width, mw_box);
                            com_release(mw_box);
                        }
                        if compact_h && dims.clamp_compact_height {
                            if !props.fe_vert_align.is_null() && !props.vert_bottom_box.is_null() {
                                let _ = do_set_value(
                                    target.do_iface,
                                    props.fe_vert_align,
                                    props.vert_bottom_box,
                                );
                            }
                        } else {
                            target
                                .orig_vert_align
                                .restore(target.do_iface, props.fe_vert_align, false);
                        }
                    }
                    if is_docked {
                        target
                            .orig_margin
                            .restore(target.do_iface, props.fe_margin, false);
                        crate::set_corner_radius_4_dp(
                            target.do_iface,
                            props.border_corner_radius,
                            props.border_corner_radius,
                            cfg.corner_radius,
                            cfg.corner_radius,
                            0,
                            0,
                        );
                    } else if is_floating || cfg.float_gap > 0 {
                        let bottom_gap = if is_floating {
                            cfg.float_gap.max(24)
                        } else {
                            cfg.float_gap
                        };
                        set_boxed_thickness_dp(
                            target.do_iface,
                            props.fe_margin,
                            props.border_thickness,
                            0,
                            0,
                            0,
                            bottom_gap,
                        );
                        set_corner_radius_dp(
                            target.do_iface,
                            props.border_corner_radius,
                            props.border_corner_radius,
                            cfg.corner_radius,
                        );
                    } else {
                        target
                            .orig_margin
                            .restore(target.do_iface, props.fe_margin, false);
                        let r = if cfg.style == STYLE_FRAME {
                            4
                        } else if cfg.style == STYLE_OBSIDIAN {
                            cfg.corner_radius.min(18)
                        } else {
                            cfg.corner_radius
                        };
                        set_corner_radius_dp(
                            target.do_iface,
                            props.border_corner_radius,
                            props.border_corner_radius,
                            r,
                        );
                    }
                    if cfg.style == STYLE_CLEAR && cfg.opacity <= 15 {
                        let zero = boxed_double(0.0);
                        if !zero.is_null() {
                            let _ = do_set_value(target.do_iface, props.ui_opacity, zero);
                            com_release(zero);
                        }
                    } else {
                        target
                            .orig_opacity
                            .restore(target.do_iface, props.ui_opacity, false);
                    }
                    target.bg_modified = true;
                } else if target.bg_modified {
                    target
                        .orig_max_width
                        .restore(target.do_iface, props.fe_max_width, false);
                    target
                        .orig_horiz_align
                        .restore(target.do_iface, props.fe_horiz_align, false);
                    target
                        .orig_vert_align
                        .restore(target.do_iface, props.fe_vert_align, false);
                    target
                        .orig_margin
                        .restore(target.do_iface, props.fe_margin, false);
                    target.orig_corner_radius.restore(
                        target.do_iface,
                        props.border_corner_radius,
                        false,
                    );
                    target
                        .orig_opacity
                        .restore(target.do_iface, props.ui_opacity, false);
                    target.bg_modified = false;
                }
            }
            StartTargetKind::SizingFrame => {
                if active {
                    let is_floating = cfg.style == STYLE_BENTO;
                    let is_docked = cfg.style == STYLE_DOCKED;
                    let (is_classic, host_avail) = inspect_host_frame_context(
                        props.vth_statics,
                        target.insp,
                        target.do_iface,
                    );
                    let obj_type = insp_get_class_name(target.insp);
                    let obj_name = fe_get_name(target.insp);
                    let companion_w = if is_classic {
                        None
                    } else {
                        detect_visible_companion_width(props.vth_statics, target.do_iface)
                    };
                    let dims = compute_safe_start_dims(
                        cfg.style,
                        cfg.size,
                        cfg.hide_search,
                        cfg.hide_footer,
                        host_avail,
                        companion_w,
                    );
                    let compact_h = cfg.hide_recommended && cfg.hide_all_apps;
                    let allow_compact_h = compact_h && dims.clamp_compact_height;
                    if obj_name == "FrameRoot" || obj_type.ends_with("StartBlendedFlexFrame") {
                        target
                            .orig_width
                            .restore(target.do_iface, props.fe_width, false);
                        target
                            .orig_min_width
                            .restore(target.do_iface, props.fe_min_width, false);
                        target
                            .orig_max_width
                            .restore(target.do_iface, props.fe_max_width, false);
                        target
                            .orig_min_height
                            .restore(target.do_iface, props.fe_min_height, false);
                        target
                            .orig_max_height
                            .restore(target.do_iface, props.fe_max_height, false);
                        // Always restore native bottom taskbar alignment.
                        target
                            .orig_horiz_align
                            .restore(target.do_iface, props.fe_horiz_align, false);
                        target
                            .orig_vert_align
                            .restore(target.do_iface, props.fe_vert_align, false);
                    } else if is_classic {
                        target
                            .orig_width
                            .restore(target.do_iface, props.fe_width, false);
                        target
                            .orig_min_width
                            .restore(target.do_iface, props.fe_min_width, false);
                        target
                            .orig_max_width
                            .restore(target.do_iface, props.fe_max_width, false);
                        target
                            .orig_horiz_align
                            .restore(target.do_iface, props.fe_horiz_align, false);
                        target
                            .orig_vert_align
                            .restore(target.do_iface, props.fe_vert_align, false);
                        if obj_name == "MainMenu" || obj_type.ends_with("StartSizingFrame") {
                            if allow_compact_h {
                                let zh = boxed_double(0.0);
                                if !zh.is_null() {
                                    let _ = do_set_value(target.do_iface, props.fe_min_height, zh);
                                    com_release(zh);
                                }
                                let mhb = boxed_double(dims.menu_h);
                                if !mhb.is_null() {
                                    let _ = do_set_value(target.do_iface, props.fe_max_height, mhb);
                                    com_release(mhb);
                                }
                            } else {
                                target
                                    .orig_min_height
                                    .restore(target.do_iface, props.fe_min_height, false);
                                target
                                    .orig_max_height
                                    .restore(target.do_iface, props.fe_max_height, false);
                            }
                        }
                    } else if obj_name == "MainMenu" || obj_type.ends_with("StartSizingFrame") {
                        // Preserve native HorizontalAlignment for left-aligned taskbars and side-by-side companion docking.
                        target
                            .orig_horiz_align
                            .restore(target.do_iface, props.fe_horiz_align, false);
                        let z = boxed_double(0.0);
                        if !z.is_null() {
                            let _ = do_set_value(target.do_iface, props.fe_min_width, z);
                            com_release(z);
                        }
                        let wb = boxed_double(dims.menu_w);
                        if !wb.is_null() {
                            let _ = do_set_value(target.do_iface, props.fe_width, wb);
                            let _ = do_set_value(target.do_iface, props.fe_max_width, wb);
                            com_release(wb);
                        }
                        if allow_compact_h {
                            let zh = boxed_double(0.0);
                            if !zh.is_null() {
                                let _ = do_set_value(target.do_iface, props.fe_min_height, zh);
                                com_release(zh);
                            }
                            let mhb = boxed_double(dims.menu_h);
                            if !mhb.is_null() {
                                let _ = do_set_value(target.do_iface, props.fe_max_height, mhb);
                                com_release(mhb);
                            }
                            if !props.fe_vert_align.is_null() && !props.vert_bottom_box.is_null() {
                                let _ = do_set_value(
                                    target.do_iface,
                                    props.fe_vert_align,
                                    props.vert_bottom_box,
                                );
                            }
                        } else {
                            target
                                .orig_min_height
                                .restore(target.do_iface, props.fe_min_height, false);
                            target
                                .orig_max_height
                                .restore(target.do_iface, props.fe_max_height, false);
                            target
                                .orig_vert_align
                                .restore(target.do_iface, props.fe_vert_align, false);
                        }
                    } else if obj_name == "AnimationRoot" {
                        target
                            .orig_horiz_align
                            .restore(target.do_iface, props.fe_horiz_align, false);
                        target
                            .orig_vert_align
                            .restore(target.do_iface, props.fe_vert_align, false);
                        if allow_compact_h {
                            let zh = boxed_double(0.0);
                            if !zh.is_null() {
                                let _ = do_set_value(target.do_iface, props.fe_min_height, zh);
                                com_release(zh);
                            }
                        } else {
                            target
                                .orig_min_height
                                .restore(target.do_iface, props.fe_min_height, false);
                        }
                    }
                    if obj_name == "MainMenu" {
                        if is_floating {
                            let bottom_gap = cfg.float_gap.max(24);
                            set_boxed_thickness_dp(
                                target.do_iface,
                                props.fe_margin,
                                props.border_thickness,
                                0,
                                0,
                                0,
                                bottom_gap,
                            );
                        } else if is_docked {
                            target
                                .orig_margin
                                .restore(target.do_iface, props.fe_margin, false);
                        } else if cfg.float_gap > 0 {
                            set_boxed_thickness_dp(
                                target.do_iface,
                                props.fe_margin,
                                props.border_thickness,
                                0,
                                0,
                                0,
                                cfg.float_gap,
                            );
                        } else {
                            target
                                .orig_margin
                                .restore(target.do_iface, props.fe_margin, false);
                        }
                    }
                    // Publish actual rendered Start card bounds (DIP relative to XAML root) for StartPowerPill.
                    if matches!(obj_name.as_str(), "MainMenu" | "FrameRoot")
                        || obj_type.ends_with("StartSizingFrame")
                    {
                        if let Some(shared) = ctx.shared() {
                            let (aw, ah) = fe_get_actual_size(target.insp);
                            if aw >= 240.0 && ah >= 180.0 {
                                let mut root = target.do_iface;
                                com_add_ref(root);
                                for _ in 0..10 {
                                    let p = vth_get_parent(props.vth_statics, root);
                                    if p.is_null() {
                                        break;
                                    }
                                    com_release(root);
                                    root = p;
                                }
                                if let Some((ox, oy)) = ui_origin_in_visual(target.insp, root) {
                                    if ox.is_finite() && oy.is_finite() {
                                        shared.card_left_dip_x10.store((ox * 10.0).round() as i32, Ordering::Relaxed);
                                        shared.card_top_dip_x10.store((oy * 10.0).round() as i32, Ordering::Relaxed);
                                        shared.card_right_dip_x10.store(((ox + aw) * 10.0).round() as i32, Ordering::Relaxed);
                                        shared.card_bottom_dip_x10.store(((oy + ah) * 10.0).round() as i32, Ordering::Relaxed);
                                        shared.card_rect_valid.store(1, Ordering::Release);
                                    }
                                }
                                com_release(root);
                            }
                        }
                    }
                    if obj_name == "RootGrid" || obj_name == "MainMenu" {
                        if is_docked {
                            crate::set_corner_radius_4_dp(
                                target.do_iface,
                                props.grid_corner_radius,
                                props.border_corner_radius,
                                cfg.corner_radius,
                                cfg.corner_radius,
                                0,
                                0,
                            );
                        } else {
                            let r = if cfg.style == STYLE_FRAME {
                                4
                            } else if cfg.style == STYLE_OBSIDIAN {
                                cfg.corner_radius.min(18)
                            } else {
                                cfg.corner_radius
                            };
                            set_corner_radius_dp(
                                target.do_iface,
                                props.grid_corner_radius,
                                props.border_corner_radius,
                                r,
                            );
                        }
                    }
                    target.size_modified = true;
                } else if target.size_modified {
                    target
                        .orig_width
                        .restore(target.do_iface, props.fe_width, false);
                    target
                        .orig_min_width
                        .restore(target.do_iface, props.fe_min_width, false);
                    target
                        .orig_max_width
                        .restore(target.do_iface, props.fe_max_width, false);
                    target
                        .orig_min_height
                        .restore(target.do_iface, props.fe_min_height, false);
                    target
                        .orig_max_height
                        .restore(target.do_iface, props.fe_max_height, false);
                    target
                        .orig_horiz_align
                        .restore(target.do_iface, props.fe_horiz_align, false);
                    target
                        .orig_vert_align
                        .restore(target.do_iface, props.fe_vert_align, false);
                    target
                        .orig_margin
                        .restore(target.do_iface, props.fe_margin, false);
                    target.orig_corner_radius.restore(
                        target.do_iface,
                        props.grid_corner_radius,
                        false,
                    );
                    target.size_modified = false;
                }
            }
            StartTargetKind::SearchBox => {
                if active && cfg.hide_search {
                    if !props.collapsed_box.is_null() {
                        let _ =
                            do_set_value(target.do_iface, props.ui_visibility, props.collapsed_box);
                    }
                    let zh = boxed_double(0.0);
                    if !zh.is_null() {
                        let _ = do_set_value(target.do_iface, props.fe_height, zh);
                        com_release(zh);
                    }
                    set_boxed_thickness_dp(
                        target.do_iface,
                        props.fe_margin,
                        props.border_thickness,
                        0,
                        0,
                        0,
                        0,
                    );
                    target.vis_modified = true;
                } else {
                    if target.vis_modified {
                        target
                            .orig_visibility
                            .restore(target.do_iface, props.ui_visibility, false);
                        target
                            .orig_height
                            .restore(target.do_iface, props.fe_height, false);
                        target
                            .orig_margin
                            .restore(target.do_iface, props.fe_margin, false);
                        target.vis_modified = false;
                    }
                    if active {
                        let obj_name = fe_get_name(target.insp);
                        if obj_name != "SearchBoxContentGrid" && !props.ctrl_bg.is_null() {
                            // Preserve original WinRT brush class on interactive search box controls
                            // so hover/focus ColorAnimations never throw 0x800F1000.
                            let (bg_argb, rim_argb) = match cfg.style {
                                STYLE_BENTO => (
                                    ((0x4Eu32 + (t * 48.0).round() as u32).min(0x88) << 24)
                                        | 0x090A0E,
                                    0x2EFF_FFFFu32,
                                ),
                                STYLE_GLASS => (
                                    ((0x42u32 + (t * 44.0).round() as u32).min(0x78) << 24)
                                        | 0x08090C,
                                    0x0000_0000u32,
                                ),
                                STYLE_DOCKED => (
                                    ((0x3Eu32 + (t * 68.0).round() as u32).min(0x98) << 24)
                                        | 0x161820,
                                    0x5CFF_FFFFu32,
                                ),
                                STYLE_FRAME => (0x240C_0E14u32, 0xDCFF_FFFFu32),
                                STYLE_OBSIDIAN => (0xF211_1114u32, 0x2CFF_FFFFu32),
                                _ => (
                                    ((0x1Eu32 + (t * 56.0).round() as u32).min(0x68) << 24)
                                        | 0xEEF2FA,
                                    0x42FF_FFFFu32,
                                ),
                            };
                            let _ = set_type_matched_brush_dp(
                                target.do_iface,
                                props.ctrl_bg,
                                &target.orig_bg,
                                bg_argb,
                                true,
                            );
                            let _ = set_type_matched_brush_dp(
                                target.do_iface,
                                props.ctrl_border_brush,
                                &target.orig_border_brush,
                                rim_argb,
                                true,
                            );
                            set_boxed_thickness_dp(
                                target.do_iface,
                                props.ctrl_border_thickness,
                                props.border_thickness,
                                1,
                                1,
                                1,
                                1,
                            );
                            target.bg_modified = true;
                        }
                    } else if target.bg_modified {
                        target.orig_bg.restore(target.do_iface, props.ctrl_bg, false);
                        target.orig_border_brush.restore(
                            target.do_iface,
                            props.ctrl_border_brush,
                            false,
                        );
                        target.orig_border_thickness.restore(
                            target.do_iface,
                            props.ctrl_border_thickness,
                            false,
                        );
                        target.bg_modified = false;
                    }
                }
            }
            StartTargetKind::SearchBoxBg => {
                let is_grid = insp_get_class_name(target.insp).ends_with("Grid");
                let (bg_dp, rim_dp, thick_dp, cr_dp) = if is_grid {
                    (
                        props.panel_bg,
                        props.grid_border_brush,
                        props.grid_border_thickness,
                        props.grid_corner_radius,
                    )
                } else {
                    (
                        props.border_bg,
                        props.border_brush,
                        props.border_thickness,
                        props.border_corner_radius,
                    )
                };
                if active && !cfg.hide_search {
                    let (bg_argb, rim_argb, radius) = match cfg.style {
                        STYLE_BENTO => (
                            ((0x4Eu32 + (t * 48.0).round() as u32).min(0x88) << 24) | 0x090A0E,
                            0x2EFF_FFFFu32,
                            20u32,
                        ),
                        STYLE_GLASS => (
                            ((0x42u32 + (t * 44.0).round() as u32).min(0x78) << 24) | 0x08090C,
                            0x0000_0000u32,
                            10u32,
                        ),
                        STYLE_DOCKED => (
                            ((0x3Eu32 + (t * 68.0).round() as u32).min(0x98) << 24) | 0x161820,
                            0x5CFF_FFFFu32,
                            12u32,
                        ),
                        STYLE_FRAME => (0x240C_0E14u32, 0xDCFF_FFFFu32, 4u32),
                        STYLE_OBSIDIAN => (0xF211_1114u32, 0x2CFF_FFFFu32, 14u32),
                        _ => (
                            ((0x1Eu32 + (t * 56.0).round() as u32).min(0x68) << 24) | 0xEEF2FA,
                            0x42FF_FFFFu32,
                            16u32,
                        ),
                    };
                    let _ = set_type_matched_brush_dp(
                        target.do_iface,
                        bg_dp,
                        &target.orig_bg,
                        bg_argb,
                        true,
                    );
                    let _ = set_type_matched_brush_dp(
                        target.do_iface,
                        rim_dp,
                        &target.orig_border_brush,
                        rim_argb,
                        true,
                    );
                    set_boxed_thickness_dp(
                        target.do_iface,
                        thick_dp,
                        props.border_thickness,
                        1,
                        1,
                        1,
                        1,
                    );
                    set_corner_radius_dp(
                        target.do_iface,
                        cr_dp,
                        props.border_corner_radius,
                        radius,
                    );
                    target.bg_modified = true;
                } else if target.bg_modified {
                    target.orig_bg.restore(target.do_iface, bg_dp, false);
                    target
                        .orig_border_brush
                        .restore(target.do_iface, rim_dp, false);
                    target
                        .orig_border_thickness
                        .restore(target.do_iface, thick_dp, false);
                    target
                        .orig_corner_radius
                        .restore(target.do_iface, cr_dp, false);
                    target.bg_modified = false;
                }
            }
            StartTargetKind::PinnedHeader => {
                if active && cfg.style == STYLE_BENTO {
                    if !props.collapsed_box.is_null() {
                        let _ =
                            do_set_value(target.do_iface, props.ui_visibility, props.collapsed_box);
                        target.vis_modified = true;
                    }
                } else if target.vis_modified {
                    target
                        .orig_visibility
                        .restore(target.do_iface, props.ui_visibility, false);
                    target.vis_modified = false;
                }
            }
            StartTargetKind::PinnedCard => {
                if active && cfg.style == STYLE_BENTO {
                    let _ = set_solid_brush_dp(target.do_iface, props.panel_bg, 0x4408_0A10);
                    let _ =
                        set_solid_brush_dp(target.do_iface, props.grid_border_brush, 0x26FF_FFFF);
                    set_boxed_thickness_dp(
                        target.do_iface,
                        props.grid_border_thickness,
                        props.border_thickness,
                        1,
                        1,
                        1,
                        1,
                    );
                    set_corner_radius_dp(
                        target.do_iface,
                        props.grid_corner_radius,
                        props.border_corner_radius,
                        22,
                    );
                    set_boxed_thickness_dp(
                        target.do_iface,
                        props.grid_padding,
                        props.border_thickness,
                        12,
                        10,
                        12,
                        10,
                    );
                    set_boxed_thickness_dp(
                        target.do_iface,
                        props.fe_margin,
                        props.border_thickness,
                        18,
                        4,
                        18,
                        8,
                    );
                    target.bg_modified = true;
                } else if target.bg_modified {
                    target.orig_bg.restore(target.do_iface, props.panel_bg, false);
                    target
                        .orig_border_brush
                        .restore(target.do_iface, props.grid_border_brush, false);
                    target.orig_border_thickness.restore(
                        target.do_iface,
                        props.grid_border_thickness,
                        false,
                    );
                    target.orig_corner_radius.restore(
                        target.do_iface,
                        props.grid_corner_radius,
                        false,
                    );
                    target
                        .orig_padding
                        .restore(target.do_iface, props.grid_padding, false);
                    target
                        .orig_margin
                        .restore(target.do_iface, props.fe_margin, false);
                    target.bg_modified = false;
                }
            }
            StartTargetKind::RecentPill | StartTargetKind::ShowMorePill => {
                if active && cfg.hide_recommended {
                    if !props.collapsed_box.is_null() {
                        let _ =
                            do_set_value(target.do_iface, props.ui_visibility, props.collapsed_box);
                        target.vis_modified = true;
                    }
                } else {
                    if target.vis_modified {
                        target
                            .orig_visibility
                            .restore(target.do_iface, props.ui_visibility, false);
                        target.vis_modified = false;
                    }
                    if active && cfg.style == STYLE_BENTO {
                        let _ = set_solid_brush_dp(target.do_iface, props.panel_bg, 0x3C08_0A10);
                        let _ = set_solid_brush_dp(
                            target.do_iface,
                            props.grid_border_brush,
                            0x22FF_FFFF,
                        );
                        set_boxed_thickness_dp(
                            target.do_iface,
                            props.grid_border_thickness,
                            props.border_thickness,
                            1,
                            1,
                            1,
                            1,
                        );
                        set_corner_radius_dp(
                            target.do_iface,
                            props.grid_corner_radius,
                            props.border_corner_radius,
                            14,
                        );
                        let px = if target.kind == StartTargetKind::RecentPill {
                            14
                        } else {
                            10
                        };
                        set_boxed_thickness_dp(
                            target.do_iface,
                            props.grid_padding,
                            props.border_thickness,
                            px,
                            4,
                            px,
                            4,
                        );
                        if target.kind == StartTargetKind::RecentPill
                            && !props.fe_horiz_align.is_null()
                            && !props.horiz_left_box.is_null()
                        {
                            let _ = do_set_value(
                                target.do_iface,
                                props.fe_horiz_align,
                                props.horiz_left_box,
                            );
                        }
                        target.bg_modified = true;
                    } else if target.bg_modified {
                        target.orig_bg.restore(target.do_iface, props.panel_bg, false);
                        target
                            .orig_border_brush
                            .restore(target.do_iface, props.grid_border_brush, false);
                        target.orig_border_thickness.restore(
                            target.do_iface,
                            props.grid_border_thickness,
                            false,
                        );
                        target.orig_corner_radius.restore(
                            target.do_iface,
                            props.grid_corner_radius,
                            false,
                        );
                        target
                            .orig_padding
                            .restore(target.do_iface, props.grid_padding, false);
                        target
                            .orig_horiz_align
                            .restore(target.do_iface, props.fe_horiz_align, false);
                        target.bg_modified = false;
                    }
                }
            }
            StartTargetKind::AllAppsHeader => {
                if active && cfg.hide_all_apps {
                    if !props.collapsed_box.is_null() {
                        let _ =
                            do_set_value(target.do_iface, props.ui_visibility, props.collapsed_box);
                        target.vis_modified = true;
                    }
                } else {
                    if target.vis_modified {
                        target
                            .orig_visibility
                            .restore(target.do_iface, props.ui_visibility, false);
                        target.vis_modified = false;
                    }
                    if active && cfg.style == STYLE_BENTO {
                        let _ = set_solid_brush_dp(target.do_iface, props.panel_bg, 0x4208_0A10);
                        let _ = set_solid_brush_dp(
                            target.do_iface,
                            props.grid_border_brush,
                            0x24FF_FFFF,
                        );
                        set_boxed_thickness_dp(
                            target.do_iface,
                            props.grid_border_thickness,
                            props.border_thickness,
                            1,
                            1,
                            1,
                            1,
                        );
                        set_corner_radius_dp(
                            target.do_iface,
                            props.grid_corner_radius,
                            props.border_corner_radius,
                            18,
                        );
                        set_boxed_thickness_dp(
                            target.do_iface,
                            props.grid_padding,
                            props.border_thickness,
                            14,
                            5,
                            10,
                            5,
                        );
                        set_boxed_thickness_dp(
                            target.do_iface,
                            props.fe_margin,
                            props.border_thickness,
                            18,
                            6,
                            18,
                            6,
                        );
                        target.bg_modified = true;
                    } else if target.bg_modified {
                        target.orig_bg.restore(target.do_iface, props.panel_bg, false);
                        target
                            .orig_border_brush
                            .restore(target.do_iface, props.grid_border_brush, false);
                        target.orig_border_thickness.restore(
                            target.do_iface,
                            props.grid_border_thickness,
                            false,
                        );
                        target.orig_corner_radius.restore(
                            target.do_iface,
                            props.grid_corner_radius,
                            false,
                        );
                        target
                            .orig_padding
                            .restore(target.do_iface, props.grid_padding, false);
                        target
                            .orig_margin
                            .restore(target.do_iface, props.fe_margin, false);
                        target.bg_modified = false;
                    }
                }
            }
            StartTargetKind::LetterBadge => {
                if active && cfg.hide_all_apps {
                    if !props.collapsed_box.is_null() {
                        let _ =
                            do_set_value(target.do_iface, props.ui_visibility, props.collapsed_box);
                        target.vis_modified = true;
                    }
                } else if target.vis_modified {
                    target
                        .orig_visibility
                        .restore(target.do_iface, props.ui_visibility, false);
                    target.vis_modified = false;
                }
            }
            StartTargetKind::SearchPageRoot => {
                if active && !props.ctrl_bg.is_null() {
                    let _ = set_solid_brush_dp(target.do_iface, props.ctrl_bg, 0x0000_0000);
                    target.bg_modified = true;
                } else if target.bg_modified {
                    target.orig_bg.restore(target.do_iface, props.ctrl_bg, false);
                    target.bg_modified = false;
                }
            }
            StartTargetKind::SearchHostBoxBg => {
                if active {
                    let _ = set_solid_brush_dp(target.do_iface, props.border_bg, 0x0000_0000);
                    let _ = set_solid_brush_dp(target.do_iface, props.border_brush, 0x0000_0000);
                    target.bg_modified = true;
                } else if target.bg_modified {
                    target.orig_bg.restore(target.do_iface, props.border_bg, false);
                    target
                        .orig_border_brush
                        .restore(target.do_iface, props.border_brush, false);
                    target.bg_modified = false;
                }
            }
            StartTargetKind::SearchWebView => {
                if target.wv_iface.is_null() {
                    let wv = com_qi(target.insp, &IID_WEBVIEW2_STANDALONE_IWEBVIEW2);
                    if !wv.is_null() {
                        target.wv_iface = wv;
                        OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
                        let handler = Box::into_raw(Box::new(SearchNavCompletedHandler {
                            vtbl: &SEARCH_NAV_VTBL,
                            refs: AtomicU32::new(1),
                            ctx: Arc::clone(ctx),
                        }));
                        type AddNavFn = unsafe extern "system" fn(
                            *mut c_void,
                            *mut c_void,
                            *mut i64,
                        ) -> HRESULT;
                        let add_fn: AddNavFn = crate::vtable_slot(wv, 21);
                        let mut token = 0i64;
                        let hr = add_fn(wv, handler as *mut c_void, &mut token);
                        if hr.is_ok() && token != 0 {
                            target.wv_nav_token = token;
                        }
                        snv_release(handler as *mut c_void);
                        diag_start_log(&format!(
                            "SearchWebView hook add_NavigationCompleted hr=0x{:08X} token={token}",
                            hr.0 as u32
                        ));
                    } else {
                        diag_start_log("SearchWebView QI IWebView2 failed");
                    }
                }
                if !target.wv_iface.is_null() {
                    if active {
                        let bg = if cfg.style == STYLE_OBSIDIAN {
                            Color { A: 255, R: 6, G: 6, B: 8 }
                        } else {
                            Color { A: 0, R: 0, G: 0, B: 0 }
                        };
                        let _ = set_webview_default_bg(
                            target.wv_iface,
                            bg,
                            Some(&mut target.orig_wv_bg),
                        );
                    } else if let Some(orig) = target.orig_wv_bg.take() {
                        let _ = set_webview_default_bg(target.wv_iface, orig, None);
                    }
                    inject_search_webview_css(target.wv_iface, cfg, !active);
                }
            }
            StartTargetKind::Tooltip => {
                if active {
                    if !props.collapsed_box.is_null() {
                        let _ =
                            do_set_value(target.do_iface, props.ui_visibility, props.collapsed_box);
                        target.vis_modified = true;
                    }
                } else if target.vis_modified {
                    target
                        .orig_visibility
                        .restore(target.do_iface, props.ui_visibility, false);
                    target.vis_modified = false;
                }
            }
            StartTargetKind::RecommendedSection => {
                if active && cfg.hide_recommended {
                    if !props.collapsed_box.is_null() {
                        let _ =
                            do_set_value(target.do_iface, props.ui_visibility, props.collapsed_box);
                        target.vis_modified = true;
                    }
                } else if target.vis_modified {
                    target
                        .orig_visibility
                        .restore(target.do_iface, props.ui_visibility, false);
                    target.vis_modified = false;
                }
            }
            StartTargetKind::AllAppsSection => {
                if active && cfg.hide_all_apps {
                    if !props.collapsed_box.is_null() {
                        let _ =
                            do_set_value(target.do_iface, props.ui_visibility, props.collapsed_box);
                        target.vis_modified = true;
                    }
                } else if target.vis_modified {
                    target
                        .orig_visibility
                        .restore(target.do_iface, props.ui_visibility, false);
                    target.vis_modified = false;
                }
            }
            StartTargetKind::FooterSection => {
                if active && cfg.hide_footer {
                    if !props.collapsed_box.is_null() {
                        let _ =
                            do_set_value(target.do_iface, props.ui_visibility, props.collapsed_box);
                    }
                    let zh = boxed_double(0.0);
                    if !zh.is_null() {
                        let _ = do_set_value(target.do_iface, props.fe_height, zh);
                        com_release(zh);
                    }
                    set_boxed_thickness_dp(
                        target.do_iface,
                        props.fe_margin,
                        props.border_thickness,
                        0,
                        0,
                        0,
                        0,
                    );
                    target.vis_modified = true;
                } else if target.vis_modified {
                    target
                        .orig_visibility
                        .restore(target.do_iface, props.ui_visibility, false);
                    target
                        .orig_height
                        .restore(target.do_iface, props.fe_height, false);
                    target
                        .orig_margin
                        .restore(target.do_iface, props.fe_margin, false);
                    target.vis_modified = false;
                }
            }
            StartTargetKind::FooterFrame => {
                if active
                    && !cfg.hide_footer
                    && matches!(
                        cfg.style,
                        STYLE_BENTO | STYLE_DOCKED | STYLE_FRAME | STYLE_OBSIDIAN
                    )
                {
                    match cfg.style {
                        STYLE_BENTO => {
                            let _ = set_solid_brush_dp(target.do_iface, props.panel_bg, 0x760C_0D12);
                            let _ = set_solid_brush_dp(
                                target.do_iface,
                                props.grid_border_brush,
                                0x2EFF_FFFF,
                            );
                            set_boxed_thickness_dp(
                                target.do_iface,
                                props.grid_border_thickness,
                                props.border_thickness,
                                1,
                                1,
                                1,
                                1,
                            );
                            set_corner_radius_dp(
                                target.do_iface,
                                props.grid_corner_radius,
                                props.border_corner_radius,
                                18,
                            );
                            set_boxed_thickness_dp(
                                target.do_iface,
                                props.fe_margin,
                                props.border_thickness,
                                18,
                                4,
                                18,
                                12,
                            );
                        }
                        STYLE_DOCKED => {
                            let _ = set_solid_brush_dp(target.do_iface, props.panel_bg, 0x5C0C_0C0C);
                            let _ = set_solid_brush_dp(
                                target.do_iface,
                                props.grid_border_brush,
                                0x26FF_FFFF,
                            );
                            set_boxed_thickness_dp(
                                target.do_iface,
                                props.grid_border_thickness,
                                props.border_thickness,
                                0,
                                1,
                                0,
                                0,
                            );
                            crate::set_corner_radius_4_dp(
                                target.do_iface,
                                props.grid_corner_radius,
                                props.border_corner_radius,
                                0,
                                0,
                                0,
                                0,
                            );
                            set_boxed_thickness_dp(
                                target.do_iface,
                                props.fe_margin,
                                props.border_thickness,
                                0,
                                0,
                                0,
                                0,
                            );
                        }
                        STYLE_FRAME => {
                            let _ = set_solid_brush_dp(target.do_iface, props.panel_bg, 0x1008_0808);
                            let _ = set_solid_brush_dp(
                                target.do_iface,
                                props.grid_border_brush,
                                0xDCFF_FFFF,
                            );
                            set_boxed_thickness_dp(
                                target.do_iface,
                                props.grid_border_thickness,
                                props.border_thickness,
                                1,
                                1,
                                1,
                                1,
                            );
                            set_corner_radius_dp(
                                target.do_iface,
                                props.grid_corner_radius,
                                props.border_corner_radius,
                                6,
                            );
                            set_boxed_thickness_dp(
                                target.do_iface,
                                props.fe_margin,
                                props.border_thickness,
                                12,
                                2,
                                12,
                                10,
                            );
                        }
                        _ => {
                            let _ = set_solid_brush_dp(target.do_iface, props.panel_bg, 0xE80C_0C0C);
                            let _ = set_solid_brush_dp(
                                target.do_iface,
                                props.grid_border_brush,
                                0x22FF_FFFF,
                            );
                            set_boxed_thickness_dp(
                                target.do_iface,
                                props.grid_border_thickness,
                                props.border_thickness,
                                0,
                                1,
                                0,
                                0,
                            );
                            set_corner_radius_dp(
                                target.do_iface,
                                props.grid_corner_radius,
                                props.border_corner_radius,
                                0,
                            );
                            set_boxed_thickness_dp(
                                target.do_iface,
                                props.fe_margin,
                                props.border_thickness,
                                0,
                                0,
                                0,
                                0,
                            );
                        }
                    }
                    target.bg_modified = true;
                } else if target.bg_modified {
                    target.orig_bg.restore(target.do_iface, props.panel_bg, false);
                    target.orig_border_brush.restore(
                        target.do_iface,
                        props.grid_border_brush,
                        false,
                    );
                    target.orig_border_thickness.restore(
                        target.do_iface,
                        props.grid_border_thickness,
                        false,
                    );
                    target.orig_corner_radius.restore(
                        target.do_iface,
                        props.grid_corner_radius,
                        false,
                    );
                    target
                        .orig_margin
                        .restore(target.do_iface, props.fe_margin, false);
                    target.bg_modified = false;
                }
            }
        }
    }

    target_owned.applied_sig = Some(sig);
    let orphan = START_UI_STATE.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut() {
            let still_live = state.in_flight.remove(&key);
            if still_live && !state.targets.contains_key(&key) {
                state.targets.insert(key, target_owned);
                return None;
            }
        }
        Some(target_owned)
    });
    if let Some(dead) = orphan {
        let is_surface = matches!(
            dead.kind,
            StartTargetKind::MainSurface | StartTargetKind::AcrylicOverlay
        );
        drop(dead);
        if is_surface {
            let _ = ctx.set_surface_present(key, false);
        }
    }
}

unsafe fn apply_all_on_ui_thread(ctx: &Arc<StartTapContext>, cfg: &StartConfigSnapshot, force: bool) {
    let keys: Vec<usize> = START_UI_STATE.with(|cell| {
        if let Ok(mut s) = cell.try_borrow_mut() {
            if force {
                for target in s.targets.values_mut() {
                    target.applied_sig = None;
                }
            }
            s.targets.keys().copied().collect()
        } else {
            Vec::new()
        }
    });
    for key in keys {
        apply_target_on_ui_thread(ctx, key, cfg);
    }
}

unsafe fn restore_all_on_ui_thread(ctx: &Arc<StartTapContext>) {
    let off = StartConfigSnapshot {
        enabled: false,
        shutdown: false,
        ..StartConfigSnapshot::default()
    };
    apply_all_on_ui_thread(ctx, &off, true);
}

unsafe fn cleanup_all_on_ui_thread(ctx: &Arc<StartTapContext>) {
    let keys: Vec<usize> = START_UI_STATE.with(|cell| {
        cell.try_borrow()
            .map(|s| s.targets.keys().copied().collect())
            .unwrap_or_default()
    });
    let off = StartConfigSnapshot {
        enabled: false,
        shutdown: false,
        ..StartConfigSnapshot::default()
    };
    for key in &keys {
        apply_target_on_ui_thread(ctx, *key, &off);
        ctx.set_surface_present(*key, false);
    }
    let (old_targets, old_props, old_in_flight) = START_UI_STATE.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut() {
            state.handle_to_key.clear();
            let t = std::mem::take(&mut state.targets);
            let p = state.props.take();
            let f = std::mem::take(&mut state.in_flight);
            (t, p, f)
        } else {
            (HashMap::new(), None, HashSet::new())
        }
    });
    drop(old_targets);
    drop(old_props);
    drop(old_in_flight);
    crate::clear_thread_effect_factories();
}

unsafe fn read_live_parent_chain(
    vth_statics: *mut c_void,
    insp: *mut c_void,
    handle: u64,
    registry: &Arc<Mutex<StartTreeRegistry>>,
) -> Vec<(String, String)> {
    let mut chain = Vec::new();
    if !vth_statics.is_null() && !insp.is_null() && is_ui_element(insp) {
        let mut cur = com_qi(insp, &IID_IDEPENDENCY_OBJECT);
        for _ in 0..24 {
            if cur.is_null() {
                break;
            }
            if !is_ui_element(cur) {
                com_release(cur);
                break;
            }
            let parent = vth_get_parent(vth_statics, cur);
            com_release(cur);
            if parent.is_null() {
                break;
            }
            if !is_ui_element(parent) {
                com_release(parent);
                break;
            }
            let pt = insp_get_class_name(parent);
            let pn = fe_get_name(parent);
            chain.push((pt, pn));
            cur = parent;
        }
    }
    if chain.is_empty() && handle != 0 {
        if let Ok(reg) = registry.lock() {
            return reg.parent_chain(handle);
        }
    }
    chain
}

unsafe fn walk_subtree_for_start_targets(
    ctx: &Arc<StartTapContext>,
    root_insp: *mut c_void,
    max_nodes: u32,
    max_depth: u32,
) {
    if root_insp.is_null() || !is_ui_element(root_insp) || !ensure_start_ui_props() {
        return;
    }
    let vth_statics = START_UI_STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|s| s.props.as_ref().map(|p| p.vth_statics))
            .unwrap_or(std::ptr::null_mut())
    });
    if vth_statics.is_null() {
        return;
    }
    let root_do = com_qi(root_insp, &IID_IDEPENDENCY_OBJECT);
    if root_do.is_null() {
        return;
    }

    let diag = ctx.diag_ptr as *mut c_void;
    let mut queue: VecDeque<(*mut c_void, u32)> = VecDeque::new();
    let mut visited: HashSet<usize> = HashSet::new();
    queue.push_back((root_do, 0));

    let mut inspected = 0u32;
    let mut newly_registered = Vec::new();

    while let Some((node_do, depth)) = queue.pop_front() {
        let node_key = canonical_iunknown_key(node_do);
        if node_key == 0 || !visited.insert(node_key) {
            com_release(node_do);
            continue;
        }
        inspected += 1;
        if inspected > max_nodes || depth > max_depth {
            com_release(node_do);
            continue;
        }

        let node_type = insp_get_class_name(node_do);
        let node_name = fe_get_name(node_do);
        let insp = com_qi(node_do, &IID_IINSPECTABLE);
        if !insp.is_null() {
            let handle = resolve_handle_for_inspectable(diag, insp);
            let chain = read_live_parent_chain(vth_statics, insp, handle, &ctx.registry);
            let under_header = node_name == "TopLevelHeader"
                || chain.iter().any(|(_, pn)| pn == "TopLevelHeader");
            if under_header && ctx.header_dump_budget.load(Ordering::Relaxed) > 0 {
                let prev = ctx.header_dump_budget.fetch_sub(1, Ordering::Relaxed);
                if prev > 0 {
                    let parent_desc = chain
                        .first()
                        .map(|(t, n)| format!("{t}#{n}"))
                        .unwrap_or_default();
                    diag_start_log(&format!(
                        "HeaderWalk d={depth} {node_type}#{node_name} parent={parent_desc}"
                    ));
                } else {
                    ctx.header_dump_budget.store(0, Ordering::Relaxed);
                }
            } else if ctx.tree_dump_budget.load(Ordering::Relaxed) > 0 {
                let prev = ctx.tree_dump_budget.fetch_sub(1, Ordering::Relaxed);
                if prev > 0 {
                    let parent_desc = chain
                        .first()
                        .map(|(t, n)| format!("{t}#{n}"))
                        .unwrap_or_default();
                    diag_start_log(&format!(
                        "TreeWalk d={depth} {node_type}#{node_name} parent={parent_desc}"
                    ));
                } else {
                    ctx.tree_dump_budget.store(0, Ordering::Relaxed);
                }
            }
            let refs: Vec<(&str, &str)> = chain
                .iter()
                .map(|(t, n)| (t.as_str(), n.as_str()))
                .collect();
            if let Some(kind) = classify_start_node_for(&node_type, &node_name, &refs, ctx.is_search_host) {
                if let Some(k) =
                    register_start_target_on_ui_thread(ctx, handle, insp, kind, &node_name)
                {
                    newly_registered.push(k);
                }
            } else {
                com_release(insp);
            }
        }

        if is_ui_element(node_do) {
            let count = vth_get_children_count(vth_statics, node_do);
            for i in 0..count {
                let child = vth_get_child(vth_statics, node_do, i);
                if !child.is_null() {
                    queue.push_back((child, depth + 1));
                }
            }
        }
        com_release(node_do);
    }

    if !newly_registered.is_empty() {
        let cfg = ctx.snapshot();
        for key in newly_registered {
            apply_target_on_ui_thread(ctx, key, &cfg);
        }
    }
}

// ---------- IVisualTreeServiceCallback2 ----------

#[repr(C)]
struct StartTreeCallback {
    vtbl: *const IVisualTreeServiceCallback2Vtbl,
    refs: AtomicU32,
    ctx: Arc<StartTapContext>,
}

static START_CALLBACK_VTBL: IVisualTreeServiceCallback2Vtbl = IVisualTreeServiceCallback2Vtbl {
    base: IUnknownVtbl {
        query_interface: stc_qi,
        add_ref: stc_add_ref,
        release: stc_release,
    },
    on_visual_tree_change: stc_on_visual_tree_change,
    on_element_state_changed: stc_on_element_state_changed,
};

unsafe extern "system" fn stc_qi(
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
        stc_add_ref(this);
        *ppv = this;
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn stc_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const StartTreeCallback))
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn stc_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const StartTreeCallback);
    let prev = obj.refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut StartTreeCallback));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    prev - 1
}

unsafe extern "system" fn stc_on_visual_tree_change(
    this: *mut c_void,
    relation: *const ParentChildRelation,
    element: *const VisualElement,
    mutation_type: i32,
) -> HRESULT {
    if relation.is_null() || element.is_null() {
        return S_OK;
    }
    let relation = std::ptr::read(relation);
    let element = std::ptr::read(element);
    let _bstr_guard = BstrGuard {
        file_name: element.src_info.file_name,
        hash: element.src_info.hash,
        elem_type: element.element_type,
        name: element.name,
    };
    let cb = &*(this as *const StartTreeCallback);
    if GLOBAL_SHUTDOWN.load(Ordering::Acquire) || cb.ctx.shutdown.load(Ordering::Acquire) {
        return S_OK;
    }
    cb.ctx.inc_vtc_calls();

    if mutation_type == 0 {
        let elem_type = borrowed_bstr_string(element.element_type);
        let elem_name = borrowed_bstr_string(element.name);
        let diag = cb.ctx.diag_ptr as *mut c_void;
        if diag.is_null() {
            return S_OK;
        }
        cb.ctx.register_current_ui_dispatcher(std::ptr::null_mut());
        let mut reg = cb.ctx.registry.lock().unwrap();
        let matched = reg.record_add(relation.parent, element.handle, &elem_type, &elem_name);
        let is_window =
            elem_type == "Windows.UI.Xaml.Window" || elem_type.ends_with(".Window");
        let want_subtree = !is_window
            && (elem_type.ends_with("StartSizingFrame")
                || elem_type.ends_with("StartBlendedFlexFrame")
                || elem_name == "MainMenu"
                || elem_name == "TopLevelHeader"
                || elem_name == "AllAppsGrid"
                || elem_name == "AppsList"
                || elem_name == "AllAppsPane"
                || elem_type.eq_ignore_ascii_case("Cortana.UI.Views.TaskbarSearchPage")
                || elem_name == "SearchBoxControl"
                || (cb.ctx.is_search_host && elem_name == "RootGrid"));
        drop(reg);

        let noisy_item = elem_type.ends_with("GridViewItem")
            || elem_type.ends_with("ListViewItem")
            || elem_type.ends_with("GridViewHeaderItem")
            || (elem_type.ends_with("Border")
                && (elem_name.is_empty() || elem_name == "ContentBorder"));
        if !noisy_item && cb.ctx.tree_dump_budget.load(Ordering::Relaxed) > 0 {
            let prev = cb.ctx.tree_dump_budget.fetch_sub(1, Ordering::Relaxed);
            if prev > 0 {
                diag_start_log(&format!(
                    "VTC add handle={} parent={} type={elem_type} name={elem_name} matched={matched:?}",
                    element.handle, relation.parent
                ));
            } else {
                cb.ctx.tree_dump_budget.store(0, Ordering::Relaxed);
            }
        }

        if let Some(kind) = matched {
            let mut insp = std::ptr::null_mut();
            let diag_vtbl = &**(diag as *const *const IXamlDiagnosticsVtbl);
            let hr = (diag_vtbl.get_iinspectable_from_handle)(diag, element.handle, &mut insp);
            if hr.is_ok() && !insp.is_null() {
                let _ = ensure_start_ui_props();
                    if let Some(key) = register_start_target_on_ui_thread(
                        &cb.ctx,
                        element.handle,
                        insp,
                        kind,
                        &elem_name,
                    ) {
                        let is_companion = matches!(
                            kind,
                            StartTargetKind::CompanionSurface | StartTargetKind::CompanionHost
                        );
                        let ctx_c = Arc::clone(&cb.ctx);
                        let tid = GetCurrentThreadId();
                        // Never mutate XAML properties synchronously inside OnVisualTreeChange
                        // when CoreDispatcher isn't ready yet — leave applied_sig=None so the
                        // worker's next dispatch_apply_sync applies safely without deadlocking Start.
                        let _ = cb.ctx.enqueue_on_tid(tid, false, move || {
                            if !ctx_c.shutdown.load(Ordering::Acquire) {
                                let cfg = ctx_c.snapshot();
                                apply_target_on_ui_thread(&ctx_c, key, &cfg);
                                if is_companion && cfg.enabled {
                                    invalidate_sizing_targets_on_ui_thread(&ctx_c, tid);
                                }
                            }
                        });
                    }
            } else {
                diag_start_log(&format!(
                    "GetIInspectableFromHandle failed for {elem_type}#{elem_name}: hr=0x{:08X}",
                    hr.0 as u32
                ));
            }
        } else if want_subtree {
            let mut sub_insp = std::ptr::null_mut();
            let diag_vtbl = &**(diag as *const *const IXamlDiagnosticsVtbl);
            let hr =
                (diag_vtbl.get_iinspectable_from_handle)(diag, element.handle, &mut sub_insp);
            if hr.is_ok() && !sub_insp.is_null() {
                if is_ui_element(sub_insp) {
                    let sub_addr = sub_insp as usize;
                    let tid = GetCurrentThreadId();
                    let ctx_c = Arc::clone(&cb.ctx);
                    if !cb.ctx.enqueue_on_tid(tid, false, move || {
                        let p = sub_addr as *mut c_void;
                        if !ctx_c.shutdown.load(Ordering::Acquire) {
                            walk_subtree_for_start_targets(&ctx_c, p, 600, 16);
                        }
                        com_release(p);
                    }) {
                        com_release(sub_insp);
                    }
                } else {
                    com_release(sub_insp);
                }
            }
        }
    } else if mutation_type == 1 {
        let _ = cb.ctx.registry.lock().unwrap().record_remove(element.handle);
        remove_start_handle_on_ui_thread(&cb.ctx, element.handle);
    }

    S_OK
}

unsafe extern "system" fn stc_on_element_state_changed(
    _this: *mut c_void,
    _element: u64,
    _element_state: i32,
    _context: PCWSTR,
) -> HRESULT {
    S_OK
}

// ---------- Worker Main Loop ----------

unsafe fn dispatch_apply_sync(
    ctx: &Arc<StartTapContext>,
    wait_ms: u32,
    force: bool,
) -> (usize, usize) {
    let tids = ctx.ui_thread_ids();
    let tid_count = tids.len();
    let mut wait_events = Vec::new();
    for tid in tids {
        if let Some(done_ev) = crate::SyncEvent::new() {
            let done_cb = Arc::clone(&done_ev);
            let ctx_c = Arc::clone(ctx);
            if ctx.enqueue_on_tid(tid, false, move || {
                if !ctx_c.shutdown.load(Ordering::Acquire) {
                    let cfg = ctx_c.snapshot();
                    apply_all_on_ui_thread(&ctx_c, &cfg, force);
                }
                done_cb.signal();
            }) {
                wait_events.push(done_ev);
            }
        }
    }
    let enqueued = wait_events.len();
    for ev in wait_events {
        ev.wait(wait_ms);
    }
    (tid_count, enqueued)
}

unsafe fn dispatch_apply_keys_sync(
    ctx: &Arc<StartTapContext>,
    keys: &[usize],
    wait_ms: u32,
) -> (usize, usize) {
    let tids = ctx.ui_thread_ids();
    let tid_count = tids.len();
    let mut wait_events = Vec::new();
    for tid in tids {
        if let Some(done_ev) = crate::SyncEvent::new() {
            let done_cb = Arc::clone(&done_ev);
            let ctx_c = Arc::clone(ctx);
            let keys_c = keys.to_vec();
            if ctx.enqueue_on_tid(tid, false, move || {
                if !ctx_c.shutdown.load(Ordering::Acquire) {
                    let cfg = ctx_c.snapshot();
                    if cfg.enabled && !cfg.shutdown {
                        for &key in &keys_c {
                            apply_target_on_ui_thread(&ctx_c, key, &cfg);
                        }
                    }
                }
                done_cb.signal();
            }) {
                wait_events.push(done_ev);
            }
        }
    }
    let enqueued = wait_events.len();
    for ev in wait_events {
        ev.wait(wait_ms);
    }
    (tid_count, enqueued)
}

unsafe fn dispatch_restore_sync(ctx: &Arc<StartTapContext>, wait_ms: u32) {
    let tids = ctx.ui_thread_ids();
    let mut wait_events = Vec::new();
    for tid in tids {
        if let Some(done_ev) = crate::SyncEvent::new() {
            let done_cb = Arc::clone(&done_ev);
            let ctx_c = Arc::clone(ctx);
            if ctx.enqueue_on_tid(tid, true, move || {
                restore_all_on_ui_thread(&ctx_c);
                done_cb.signal();
            }) {
                wait_events.push(done_ev);
            }
        }
    }
    for ev in wait_events {
        ev.wait(wait_ms);
    }
}

unsafe fn dispatch_cleanup_sync(ctx: &Arc<StartTapContext>) {
    let tids = ctx.ui_thread_ids();
    let mut wait_events = Vec::new();
    for tid in tids {
        if let Some(done_ev) = crate::SyncEvent::new() {
            let done_cb = Arc::clone(&done_ev);
            let ctx_c = Arc::clone(ctx);
            if ctx.enqueue_on_tid(tid, true, move || {
                cleanup_all_on_ui_thread(&ctx_c);
                done_cb.signal();
            }) {
                wait_events.push(done_ev);
            }
        }
    }
    for ev in wait_events {
        ev.wait(350);
    }
}

pub(crate) fn run_start_tap_worker(
    vts_addr: usize,
    diag_addr: usize,
    init_data: String,
    my_gen: u32,
    is_search_host: bool,
) {
    struct StartWorkerActiveGuard(&'static AtomicBool);
    impl Drop for StartWorkerActiveGuard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let mut acquired = false;
    for _ in 0..60 {
        if START_GENERATION.load(Ordering::Acquire) != my_gen
            || GLOBAL_SHUTDOWN.load(Ordering::Acquire)
        {
            unsafe {
                com_release(diag_addr as *mut c_void);
                com_release(vts_addr as *mut c_void);
            }
            return;
        }
        if START_WORKER_ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            acquired = true;
            break;
        }
        wake_start_worker();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if !acquired {
        diag_start_log(&format!(
            "StartWorker: timed out waiting for prior worker (gen={my_gen}); ignoring '{init_data}'"
        ));
        unsafe {
            com_release(diag_addr as *mut c_void);
            com_release(vts_addr as *mut c_void);
        }
        return;
    }
    let _active_guard = StartWorkerActiveGuard(&START_WORKER_ACTIVE);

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

    let vts = vts_addr as *mut c_void;
    let diag = diag_addr as *mut c_void;

    unsafe {
        (|| {
            let Some((map_name, event_name)) = parse_init_data(&init_data) else {
                diag_start_log("StartWorker: invalid init_data");
                com_release(diag);
                com_release(vts);
                return;
            };
            let map_w = wide_z(&map_name);
            let Ok(map_handle) =
                OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(map_w.as_ptr()))
            else {
                diag_start_log(&format!(
                    "StartWorker: OpenFileMappingW('{map_name}') failed"
                ));
                com_release(diag);
                com_release(vts);
                return;
            };
            let _map_guard = HandleGuard(map_handle);
            let view = MapViewOfFile(map_handle, FILE_MAP_ALL_ACCESS, 0, 0, 128);
            if view.Value.is_null() {
                diag_start_log("StartWorker: MapViewOfFile failed");
                com_release(diag);
                com_release(vts);
                return;
            }
            let _view_guard = MappingViewGuard(view);
            let shared = &*(view.Value as *const StartTapSharedState);
            if shared.magic != START_TAP_SHARED_MAGIC
                || shared.version.load(Ordering::Acquire) != START_TAP_SHARED_VERSION
            {
                diag_start_log("StartWorker: shared magic/version mismatch");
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
                diag_start_log(&format!("StartWorker: OpenEventW('{event_name}') failed"));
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
            START_WAKE_EVENT.store(shutdown_wake.0 as isize, Ordering::Release);

            let initial_cfg = StartConfigSnapshot::from_shared(shared);
            let ctx = Arc::new(StartTapContext {
                config: Mutex::new(initial_cfg),
                shutdown: AtomicBool::new(false),
                is_search_host,
                diag_ptr: diag as usize,
                shared_addr: AtomicIsize::new(view.Value as isize),
                styled_surfaces: AtomicU32::new(0),
                last_hr: AtomicI32::new(0),
                surface_keys: Mutex::new(HashSet::new()),
                dispatcher_queues: Mutex::new(HashMap::new()),
                core_dispatchers: Mutex::new(HashMap::new()),
                registry: Arc::new(Mutex::new(StartTreeRegistry::new(is_search_host))),
                tree_dump_budget: AtomicU32::new(if is_search_host { 160 } else { 80 }),
                header_dump_budget: AtomicU32::new(32),
                burst_counts: Mutex::new(HashMap::new()),
                dirty_burst_keys: Mutex::new(HashSet::new()),
                burst_wake_event: AtomicIsize::new(config_event.0 as isize),
            });

            *active_start_context().lock().unwrap() = Some(Arc::clone(&ctx));
            OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
            let callback = Box::into_raw(Box::new(StartTreeCallback {
                vtbl: &START_CALLBACK_VTBL,
                refs: AtomicU32::new(1),
                ctx: Arc::clone(&ctx),
            }));

#[inline]
fn start_advise_delivered_tree(advise_hr: HRESULT, vtc_calls: u32, styled_surfaces: u32) -> bool {
    advise_hr.is_ok() || vtc_calls > 0 || styled_surfaces > 0
}

            let vtbl = &**(vts as *const *const IVisualTreeServiceVtbl);
            let advise_hr = (vtbl.advise_visual_tree_change)(vts, callback as *mut c_void);
            shared.diag_advise_hr.store(advise_hr.0, Ordering::Release);
            diag_start_log(&format!(
                "Start AdviseVisualTreeChange hr=0x{:08X}",
                advise_hr.0 as u32
            ));

            if advise_hr.is_err() {
                let vtc_calls = shared.vtc_calls.load(Ordering::Acquire);
                let styled_surfaces = shared.styled_surfaces.load(Ordering::Acquire);
                if start_advise_delivered_tree(advise_hr, vtc_calls, styled_surfaces) {
                    diag_start_log(&format!(
                        "Start AdviseVisualTreeChange returned 0x{:08X} after delivering tree (vtc_calls={vtc_calls} styled_surfaces={styled_surfaces}); continuing attached",
                        advise_hr.0 as u32
                    ));
                    shared.last_hr.store(0, Ordering::Release);
                } else {
                    shared.last_hr.store(advise_hr.0, Ordering::Release);
                    shared.tap_attached.store(0, Ordering::Release);
                    ctx.shutdown.store(true, Ordering::Release);
                    let _ = (vtbl.unadvise_visual_tree_change)(vts, callback as *mut c_void);
                    dispatch_cleanup_sync(&ctx);
                    ctx.shared_addr.store(0, Ordering::Release);
                    *active_start_context().lock().unwrap() = None;
                    START_WAKE_EVENT.store(0, Ordering::Release);
                    stc_release(callback as *mut c_void);
                    com_release(diag);
                    com_release(vts);
                    return;
                }
            }
            shared.tap_attached.store(1, Ordering::Release);

            let mut current_rt_pid: u32 = 0;
            let mut runtime_proc: Option<HandleGuard> = None;
            let mut last_seq = 0u32;
            let mut burst_due: Option<std::time::Instant> = None;

            loop {
                if GLOBAL_SHUTDOWN.load(Ordering::Acquire)
                    || START_GENERATION.load(Ordering::Acquire) != my_gen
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
                    diag_start_log(&format!(
                        "Start watching runtime_pid={rt_pid} handle_ok={}",
                        runtime_proc.is_some()
                    ));
                }

                let mut snap = StartConfigSnapshot::from_shared(shared);
                if snap.shutdown {
                    break;
                }
                if !ctx.dirty_burst_keys.lock().unwrap().is_empty() && burst_due.is_none() {
                    burst_due = Some(std::time::Instant::now() + std::time::Duration::from_millis(750));
                }
                let mut dead_dispatchers = false;
                if snap.seq != last_seq {
                    // Coalesce any burst that landed before wake.
                    snap = StartConfigSnapshot::from_shared(shared);
                    if snap.shutdown {
                        break;
                    }
                    last_seq = snap.seq;
                    burst_due = None;
                    ctx.reset_burst_state();
                    ctx.set_config(snap);
                    let (tids, enq) = dispatch_apply_sync(&ctx, 250, true);
                    if tids > 0 && enq == 0 {
                        dead_dispatchers = true;
                    }
                    shared.applied_seq.store(snap.seq, Ordering::Release);
                } else if let Some(due) = burst_due {
                    if std::time::Instant::now() >= due {
                        burst_due = None;
                        let dirty_keys = ctx.take_dirty_burst_keys();
                        if snap.enabled && !dirty_keys.is_empty() {
                            let (tids, enq) = dispatch_apply_keys_sync(&ctx, &dirty_keys, 250);
                            if tids > 0 && enq == 0 {
                                dead_dispatchers = true;
                            }
                        }
                    }
                }
                if dead_dispatchers {
                    diag_start_log("StartWorker: all UI dispatchers dead -> detaching for fresh attach");
                    break;
                }
                shared.styled_surfaces.store(
                    ctx.styled_surfaces.load(Ordering::Acquire),
                    Ordering::Release,
                );
                shared
                    .last_hr
                    .store(ctx.last_hr.load(Ordering::Acquire), Ordering::Release);

                let poll_dead_rt = runtime_proc.is_none()
                    && current_rt_pid != 0
                    && shared.enabled.load(Ordering::Acquire) != 0;
                let mut timeout_ms = if poll_dead_rt { 1000 } else { INFINITE };
                if let Some(due) = burst_due {
                    let rem = due
                        .saturating_duration_since(std::time::Instant::now())
                        .as_millis()
                        .clamp(10, u32::MAX as u128) as u32;
                    timeout_ms = if timeout_ms == INFINITE {
                        rem
                    } else {
                        timeout_ms.min(rem)
                    };
                }
                let mut handles = Vec::with_capacity(3);
                handles.push(config_event);
                handles.push(shutdown_wake);
                if let Some(ref proc_h) = runtime_proc {
                    handles.push(proc_h.0);
                }
                let wait = WaitForMultipleObjects(&handles, false, timeout_ms);
                let rt_exited_via_poll = wait == WAIT_TIMEOUT
                    && poll_dead_rt
                    && !crate::is_runtime_pid_alive(current_rt_pid);
                if !rt_exited_via_poll && (wait == WAIT_OBJECT_0 || wait == WAIT_TIMEOUT) {
                    continue;
                }
                if rt_exited_via_poll
                    || (runtime_proc.is_some() && wait.0 == WAIT_OBJECT_0.0 + 2)
                {
                    diag_start_log(&format!(
                        "Runtime {current_rt_pid} exited -> auto-restoring Start Menu (resident)"
                    ));
                    runtime_proc = None;
                    current_rt_pid = 0;
                    shared.runtime_pid.store(0, Ordering::Release);
                    shared.enabled.store(0, Ordering::Release);
                    burst_due = None;
                    let off = StartConfigSnapshot {
                        enabled: false,
                        shutdown: false,
                        ..StartConfigSnapshot::default()
                    };
                    ctx.set_config(off);
                    dispatch_restore_sync(&ctx, 500);
                    continue;
                }
                break;
            }

            ctx.burst_wake_event.store(0, Ordering::Release);
            ctx.shutdown.store(true, Ordering::Release);
            let _ = (vtbl.unadvise_visual_tree_change)(vts, callback as *mut c_void);
            dispatch_cleanup_sync(&ctx);
            ctx.shared_addr.store(0, Ordering::Release);
            *active_start_context().lock().unwrap() = None;
            START_WAKE_EVENT.store(0, Ordering::Release);
            stc_release(callback as *mut c_void);
            com_release(diag);
            com_release(vts);
            shared.styled_surfaces.store(0, Ordering::Release);
            shared.tap_attached.store(0, Ordering::Release);
            diag_start_log("StartWorker exited cleanly");
        })();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_shared_state_matches_tap_dll_contract() {
        assert_eq!(std::mem::size_of::<StartTapSharedState>(), 128);
        assert_eq!(START_TAP_SHARED_MAGIC, 0x4C57_534D);
        assert_eq!(START_TAP_SHARED_VERSION, 35);
    }

    #[test]
    fn safe_start_dims_clamps_to_small_or_scaled_host_bounds_without_clipping() {
        let large_compact =
            compute_safe_start_dims(STYLE_GLASS, 0, false, false, Some((1707.0, 912.0)), None);
        assert_eq!(large_compact.menu_w, 580.0);
        assert_eq!(large_compact.frame_root_w, 612.0);
        assert_eq!(large_compact.flex_frame_w, 644.0);
        assert!(large_compact.clamp_compact_height);

        let large_prism_wide = compute_safe_start_dims(
            STYLE_BENTO,
            SIZE_WIDE,
            false,
            false,
            Some((1707.0, 912.0)),
            None,
        );
        assert_eq!(large_prism_wide.menu_w, 840.0);
        assert_eq!(large_prism_wide.frame_root_w, 872.0);
        assert_eq!(large_prism_wide.flex_frame_w, 904.0);

        let large_obsidian = compute_safe_start_dims(
            STYLE_OBSIDIAN,
            SIZE_STANDARD,
            false,
            false,
            Some((1707.0, 912.0)),
            None,
        );
        assert_eq!(large_obsidian.menu_w, 600.0);
        assert!(large_obsidian.menu_w < large_prism_wide.menu_w);

        let small_host = compute_safe_start_dims(
            STYLE_BENTO,
            SIZE_WIDE,
            false,
            false,
            Some((664.0, 520.0)),
            None,
        );
        assert!(small_host.flex_frame_w <= 664.0);
        assert!(small_host.frame_root_w <= 664.0);
        assert!(small_host.menu_w <= 664.0);
        assert!(small_host.flex_frame_h <= 520.0);
        assert!(small_host.frame_root_h <= 520.0);
        assert!(small_host.menu_h <= 520.0);

        let scaled_150 = compute_safe_start_dims(
            STYLE_BENTO,
            SIZE_WIDE,
            false,
            false,
            Some((910.0, 512.0)),
            None,
        );
        assert!(scaled_150.flex_frame_w <= 910.0);
        assert!(scaled_150.frame_root_w <= 910.0);
        assert!(scaled_150.menu_w <= 910.0);
        assert!(scaled_150.flex_frame_h <= 512.0);
        assert!(scaled_150.frame_root_h <= 512.0);
        assert!(scaled_150.menu_h <= 512.0);
    }

    #[test]
    fn safe_start_dims_reserves_phone_link_companion_without_clipping() {
        let companion = 300.0;
        for (label, avail) in [
            ("1920@125%", (1536.0, 820.0)),
            ("1366@125%", (1093.0, 614.0)),
            ("1280@150%", (853.0, 480.0)),
            ("portrait", (864.0, 1536.0)),
        ] {
            for size in [0u32, SIZE_STANDARD, SIZE_WIDE] {
                let d = compute_safe_start_dims(
                    STYLE_GLASS,
                    size,
                    false,
                    false,
                    Some(avail),
                    Some(companion),
                );
                assert!(
                    !d.clamp_compact_height,
                    "{label} size={size} must not clamp compact height with companion open"
                );
                assert!(
                    d.menu_w + companion <= avail.0 + 0.01,
                    "{label} size={size}: menu_w={} + companion={companion} > avail_w={}",
                    d.menu_w,
                    avail.0
                );
                assert!(
                    d.frame_root_w >= d.menu_w + companion && d.flex_frame_w >= d.menu_w + companion,
                    "{label} size={size}: outer dims smaller than menu + companion"
                );
            }
        }
    }

    #[test]
    fn frame_containers_are_never_mistaken_for_the_phone_link_companion() {
        // Issue #28: FrameRoot (which contains MainMenu) was counted as a "companion",
        // so its previous width was fed back into the next sizing pass.
        for name in [
            "MainMenu",
            "FrameRoot",
            "AnimationRoot",
            "RootGrid",
            "StartDropShadow",
            "MaxHeightEnforcer",
            "StartInnerFrame",
            "AcrylicBorder",
            "AcrylicOverlay",
            "NavPanePlaceholder",
            "TopLevelHeader",
        ] {
            assert!(
                is_start_main_chrome(name, "Windows.UI.Xaml.Controls.Grid"),
                "{name} must be treated as Start chrome"
            );
        }
        assert!(is_start_main_chrome("", "StartMenu.StartBlendedFlexFrame"));
        assert!(is_start_main_chrome("", "StartMenu.StartSizingFrame"));
        assert!(!is_start_main_chrome(
            "CompanionRoot",
            "Windows.UI.Xaml.Controls.Grid"
        ));
        assert!(!is_start_main_chrome("", "Windows.UI.Xaml.Controls.Border"));
    }

    #[test]
    fn menu_keeps_its_configured_width_after_companion_closes() {
        // Closing Phone Link must restore the exact same width as before it was opened.
        for (label, monitor) in [
            ("1920@150%", (1280.0, 680.0)),
            ("1920@125%", (1536.0, 820.0)),
            ("1366@100%", (1366.0, 728.0)),
        ] {
            let host = resolve_host_avail(Some((440.0, 300.0)), Some(monitor));
            for size in [0u32, SIZE_STANDARD, SIZE_WIDE] {
                let before =
                    compute_safe_start_dims(STYLE_BENTO, size, false, false, host, None);
                let with_companion = compute_safe_start_dims(
                    STYLE_BENTO,
                    size,
                    false,
                    false,
                    host,
                    Some(MAX_COMPANION_W),
                );
                let after =
                    compute_safe_start_dims(STYLE_BENTO, size, false, false, host, None);
                assert_eq!(before, after, "{label} size={size}");
                assert!(with_companion.menu_w + 240.0 <= monitor.0, "{label}");
            }
        }
    }

    #[test]
    fn transitional_start_root_size_never_shrinks_host_space() {
        let monitor = Some((1280.0, 680.0));
        // A root measured mid-transition (e.g. 440 DIPs wide) must be ignored.
        assert_eq!(
            resolve_host_avail(Some((440.0, 300.0)), monitor),
            Some((1264.0, 664.0))
        );
        assert_eq!(
            resolve_host_avail(None, monitor),
            Some((1264.0, 664.0))
        );
        assert_eq!(
            resolve_host_avail(Some((900.0, 500.0)), None),
            Some((900.0, 500.0))
        );
        assert_eq!(resolve_host_avail(None, None), None);
        // Tiny monitors still get the minimum usable area.
        assert_eq!(
            resolve_host_avail(None, Some((300.0, 200.0))),
            Some((320.0, 240.0))
        );
    }

    #[test]
    fn companion_surface_and_host_classify_distinctly_from_main_menu() {
        let mut reg = StartTreeRegistry::default();
        assert_eq!(
            reg.record_add(0, 1, "StartMenu.StartBlendedFlexFrame", ""),
            Some(StartTargetKind::SizingFrame)
        );
        assert_eq!(
            reg.record_add(1, 2, "Windows.UI.Xaml.Controls.Grid", "FrameRoot"),
            Some(StartTargetKind::SizingFrame)
        );
        assert_eq!(
            reg.record_add(2, 3, "Windows.UI.Xaml.Controls.Grid", "AnimationRoot"),
            Some(StartTargetKind::SizingFrame)
        );
        assert_eq!(
            reg.record_add(3, 4, "Windows.UI.Xaml.Controls.Grid", "MainMenu"),
            Some(StartTargetKind::SizingFrame)
        );
        assert_eq!(
            reg.record_add(4, 5, "Windows.UI.Xaml.Controls.Border", "AcrylicBorder"),
            Some(StartTargetKind::MainSurface)
        );
        assert_eq!(
            reg.record_add(4, 6, "Windows.UI.Xaml.Controls.Primitives.ToggleButton", "ShowHideCompanion"),
            None
        );
        assert_eq!(
            reg.record_add(3, 7, "Windows.UI.Xaml.Controls.Grid", "CompanionRoot"),
            Some(StartTargetKind::CompanionHost)
        );
        assert_eq!(
            reg.record_add(7, 8, "Windows.UI.Xaml.Controls.Border", "AcrylicBorder"),
            Some(StartTargetKind::CompanionSurface)
        );
        // Unnamed sibling panel under StartBlendedFlexFrame outside MainMenu also classifies as CompanionSurface
        assert_eq!(
            reg.record_add(3, 9, "Windows.UI.Xaml.Controls.Grid", "PhonePane"),
            None
        );
        assert_eq!(
            reg.record_add(9, 10, "Windows.UI.Xaml.Controls.Border", "AcrylicBorder"),
            Some(StartTargetKind::CompanionSurface)
        );
    }

    #[test]
    fn classic_start_sizing_frame_classifies_distinctly_from_blended_flex_frame() {
        let mut reg = StartTreeRegistry::default();
        assert_eq!(
            reg.record_add(0, 1, "StartDocked.StartSizingFrame", ""),
            Some(StartTargetKind::SizingFrame)
        );
        assert_eq!(
            reg.record_add(1, 2, "Windows.UI.Xaml.Controls.Border", "StartDropShadow"),
            Some(StartTargetKind::DropShadow)
        );
        assert_eq!(
            reg.record_add(1, 3, "Windows.UI.Xaml.Controls.Border", "AcrylicBorder"),
            Some(StartTargetKind::MainSurface)
        );
    }

    #[test]
    fn frame_root_and_animation_root_classify_as_sizing_frame() {
        let mut reg = StartTreeRegistry::default();
        assert_eq!(
            reg.record_add(0, 1, "StartMenu.StartBlendedFlexFrame", ""),
            Some(StartTargetKind::SizingFrame)
        );
        assert_eq!(
            reg.record_add(1, 2, "Windows.UI.Xaml.Controls.Grid", "FrameRoot"),
            Some(StartTargetKind::SizingFrame)
        );
        assert_eq!(
            reg.record_add(2, 3, "Windows.UI.Xaml.Controls.Grid", "AnimationRoot"),
            Some(StartTargetKind::SizingFrame)
        );
    }

    #[test]
    fn build_26300_unified_all_apps_grid_keeps_pinned_visible() {
        let mut reg = StartTreeRegistry::default();
        assert_eq!(
            reg.record_add(0, 1, "Windows.UI.Xaml.Controls.GridView", "AllAppsGrid"),
            None
        );
        assert_eq!(
            reg.record_add(1, 2, "Windows.UI.Xaml.Controls.Border", ""),
            None
        );
        assert_eq!(
            reg.record_add(2, 3, "Windows.UI.Xaml.Controls.Grid", "TopLevelHeader"),
            None
        );
        assert_eq!(
            reg.record_add(3, 4, "Windows.UI.Xaml.Controls.Grid", "MoreSuggestionsRoot"),
            Some(StartTargetKind::RecommendedSection)
        );
        assert_eq!(
            reg.record_add(2, 5, "Windows.UI.Xaml.Controls.ItemsWrapGrid", ""),
            Some(StartTargetKind::AllAppsSection)
        );
    }

    #[test]
    fn start_tree_registry_classifies_26300_and_classic_nodes() {
        let mut reg = StartTreeRegistry::default();
        assert_eq!(
            reg.record_add(0, 1, "StartMenu.StartBlendedFlexFrame", "StartFrame"),
            Some(StartTargetKind::SizingFrame)
        );
        assert_eq!(
            reg.record_add(1, 2, "Windows.UI.Xaml.Controls.Border", "StartDropShadow"),
            Some(StartTargetKind::DropShadow)
        );
        assert_eq!(
            reg.record_add(1, 3, "Windows.UI.Xaml.Controls.Border", "AcrylicBorder"),
            Some(StartTargetKind::MainSurface)
        );
        assert_eq!(
            reg.record_add(3, 4, "Windows.UI.Xaml.Controls.Border", "AcrylicOverlay"),
            Some(StartTargetKind::AcrylicOverlay)
        );
        assert_eq!(
            reg.record_add(3, 5, "Windows.UI.Xaml.Controls.Grid", "MainMenu"),
            Some(StartTargetKind::SizingFrame)
        );
        assert_eq!(
            reg.record_add(5, 6, "Windows.UI.Xaml.Controls.Primitives.ToggleButton", "SearchBoxToggleButton"),
            Some(StartTargetKind::SearchBox)
        );
        assert_eq!(
            reg.record_add(6, 7, "Windows.UI.Xaml.Controls.Border", "BackgroundBorder"),
            Some(StartTargetKind::SearchBoxBg)
        );
        assert!(reg
            .record_add(5, 8, "Windows.UI.Xaml.Controls.GridView", "AppsList")
            .is_none());
        assert_eq!(
            reg.record_add(8, 9, "Windows.UI.Xaml.Controls.Grid", "PinnedListHeaderGrid"),
            Some(StartTargetKind::PinnedHeader)
        );
        assert!(reg
            .record_add(8, 10, "Windows.UI.Xaml.Controls.GridView", "PinnedList")
            .is_none());
        assert!(reg
            .record_add(10, 11, "Windows.UI.Xaml.Controls.GridViewItem", "EdgeTile")
            .is_none());
        assert_eq!(
            reg.record_add(8, 12, "Windows.UI.Xaml.Controls.Grid", "TopLevelSuggestionsListHeader"),
            Some(StartTargetKind::RecentPill)
        );
        assert_eq!(
            reg.record_add(8, 13, "Windows.UI.Xaml.Controls.GridView", "RecommendedList"),
            Some(StartTargetKind::RecommendedSection)
        );
        assert_eq!(
            reg.record_add(8, 14, "Windows.UI.Xaml.Controls.Grid", "AllListHeading"),
            Some(StartTargetKind::AllAppsHeader)
        );
        assert_eq!(
            reg.record_add(8, 15, "Windows.UI.Xaml.Controls.GridViewHeaderItem", "HeaderA"),
            Some(StartTargetKind::LetterBadge)
        );
        assert_eq!(
            reg.record_add(8, 16, "Windows.UI.Xaml.Controls.GridViewItem", "Calculator"),
            Some(StartTargetKind::AllAppsSection)
        );
        assert_eq!(
            reg.record_add(5, 17, "StartDocked.NavigationPaneView", "Footer"),
            Some(StartTargetKind::FooterSection)
        );
        assert_eq!(
            reg.record_add(5, 21, "Windows.UI.Xaml.Controls.Grid", "NavPanePlaceholder"),
            Some(StartTargetKind::FooterFrame)
        );
        assert_eq!(
            reg.record_add(5, 18, "Windows.UI.Xaml.Controls.Grid", "TopLevelSuggestionsRoot"),
            Some(StartTargetKind::RecommendedSection)
        );
        assert_eq!(
            reg.record_add(5, 19, "Windows.UI.Xaml.Controls.Grid", "AllAppsList"),
            Some(StartTargetKind::AllAppsSection)
        );
        assert!(reg
            .record_add(5, 20, "Windows.UI.Xaml.Controls.ItemsControl", "PinnedItemsControl")
            .is_none());
        assert!(reg
            .record_add(5, 24, "StartMenu.PinnedList", "StartMenuPinnedList")
            .is_none());
        assert_eq!(
            reg.record_add(24, 22, "Windows.UI.Xaml.Controls.Grid", "Root"),
            Some(StartTargetKind::PinnedCard)
        );
        assert_eq!(
            reg.record_add(18, 23, "Windows.UI.Xaml.Controls.Grid", "ShowMoreSuggestions"),
            Some(StartTargetKind::ShowMorePill)
        );
    }

    #[test]
    fn search_host_tree_classifies_surface_search_box_and_webview() {
        let mut reg = StartTreeRegistry::new(true);
        assert_eq!(
            reg.record_add(0, 1, "Cortana.UI.Views.TaskbarSearchPage", ""),
            Some(StartTargetKind::SearchPageRoot)
        );
        assert_eq!(
            reg.record_add(1, 2, "Windows.UI.Xaml.Controls.Border", "AppBorder"),
            Some(StartTargetKind::MainSurface)
        );
        assert_eq!(
            reg.record_add(1, 3, "Windows.UI.Xaml.Controls.Border", "LayerBorder"),
            Some(StartTargetKind::AcrylicOverlay)
        );
        assert_eq!(
            reg.record_add(1, 4, "Windows.UI.Xaml.Controls.Border", "RootGridDropShadow"),
            Some(StartTargetKind::DropShadow)
        );
        assert_eq!(
            reg.record_add(1, 5, "Windows.UI.Xaml.Controls.Border", "TaskbarSearchBackground"),
            Some(StartTargetKind::SearchHostBoxBg)
        );
        assert_eq!(
            reg.record_add(1, 6, "Cortana.UI.Views.RichSearchBoxControl", "SearchBoxControl"),
            None
        );
        assert_eq!(
            reg.record_add(6, 7, "Windows.UI.Xaml.Controls.Grid", "RootGrid"),
            Some(StartTargetKind::SearchBoxBg)
        );
        assert_eq!(
            reg.record_add(1, 8, "WebView2Standalone.Controls.WebView2", "WebView"),
            Some(StartTargetKind::SearchWebView)
        );
        let css = search_webview_css(&StartConfigSnapshot {
            style: STYLE_BENTO,
            ..StartConfigSnapshot::default()
        });
        assert!(css.contains("transparent"));
    }

    #[test]
    fn compact_dims_preserve_room_for_footer_and_power_button() {
        let with_both =
            compute_safe_start_dims(STYLE_CLEAR, 0, false, false, Some((1707.0, 912.0)), None);
        let no_footer =
            compute_safe_start_dims(STYLE_CLEAR, 0, false, true, Some((1707.0, 912.0)), None);
        let no_search =
            compute_safe_start_dims(STYLE_CLEAR, 0, true, false, Some((1707.0, 912.0)), None);
        let neither =
            compute_safe_start_dims(STYLE_CLEAR, 0, true, true, Some((1707.0, 912.0)), None);
        assert_eq!(with_both.menu_h, 505.0);
        assert_eq!(no_search.menu_h, 460.0);
        assert_eq!(no_footer.menu_h, 440.0);
        assert_eq!(neither.menu_h, 410.0);

        let bento_both =
            compute_safe_start_dims(STYLE_BENTO, 0, false, false, Some((1707.0, 912.0)), None);
        assert_eq!(bento_both.menu_h, 520.0);
        assert!(bento_both.menu_h > with_both.menu_h);

        // Build 26300 footer children inside NavigationPaneView are never collapsed as AllApps/Recommended
        let mut reg = StartTreeRegistry::default();
        assert_eq!(
            reg.record_add(0, 1, "StartDocked.NavigationPaneView", "UserControl"),
            Some(StartTargetKind::FooterSection)
        );
        assert_eq!(
            reg.record_add(1, 2, "StartDocked.PowerOptionsView", "PowerButton"),
            None
        );
        assert_eq!(
            reg.record_add(1, 3, "StartDocked.UserTileView", "UserTile"),
            None
        );
        assert_eq!(
            reg.record_add(1, 4, "StartDocked.AppListView", "NavigationPanePlacesListView"),
            None
        );
    }

    #[test]
    fn start_and_search_tooltips_are_classified_for_hiding() {
        assert_eq!(
            classify_start_node_for("Windows.UI.Xaml.Controls.ToolTip", "", &[], false),
            Some(StartTargetKind::Tooltip)
        );
        assert_eq!(
            classify_start_node_for("Microsoft.UI.Xaml.Controls.ToolTip", "", &[], true),
            Some(StartTargetKind::Tooltip)
        );
        assert_eq!(
            classify_start_node_for("Windows.UI.Xaml.Controls.Border", "ToolTip", &[], true),
            None
        );
        let css = search_webview_css(&StartConfigSnapshot::default());
        assert!(css.contains("[role='tooltip']"));
    }

    #[test]
    fn start_prop_cb_burst_limiter_prevents_dispatcher_saturation() {
        let mut window = None;
        let mut count = 0u32;
        let t0 = std::time::Instant::now();
        for i in 0..8 {
            assert!(
                allow_prop_cb_reapply(&mut window, &mut count, t0 + std::time::Duration::from_millis(i * 10)),
                "callback {i} should be allowed"
            );
        }
        assert!(
            !allow_prop_cb_reapply(&mut window, &mut count, t0 + std::time::Duration::from_millis(120)),
            "9th callback within 500ms must be suppressed"
        );
        assert!(
            allow_prop_cb_reapply(&mut window, &mut count, t0 + std::time::Duration::from_millis(520)),
            "callback after 500ms cooldown must be allowed again"
        );
    }

    #[test]
    fn burst_reapply_pending_sets_deferred_convergence_flag() {
        let ctx = StartTapContext {
            config: Mutex::new(StartConfigSnapshot::default()),
            shutdown: AtomicBool::new(false),
            is_search_host: false,
            diag_ptr: 0,
            shared_addr: AtomicIsize::new(0),
            styled_surfaces: AtomicU32::new(0),
            last_hr: AtomicI32::new(0),
            surface_keys: Mutex::new(HashSet::new()),
            dispatcher_queues: Mutex::new(HashMap::new()),
            core_dispatchers: Mutex::new(HashMap::new()),
            registry: Arc::new(Mutex::new(StartTreeRegistry::new(false))),
            tree_dump_budget: AtomicU32::new(0),
            header_dump_budget: AtomicU32::new(0),
            burst_counts: Mutex::new(HashMap::new()),
            dirty_burst_keys: Mutex::new(HashSet::new()),
            burst_wake_event: AtomicIsize::new(0),
        };
        assert!(ctx.take_dirty_burst_keys().is_empty());
        ctx.schedule_burst_reapply(42);
        ctx.schedule_burst_reapply(42);
        // 3rd burst within 10s for the same target key must be suppressed to avoid reapply storms.
        ctx.schedule_burst_reapply(42);
        let keys = ctx.take_dirty_burst_keys();
        assert_eq!(keys, vec![42]);
        assert!(ctx.take_dirty_burst_keys().is_empty());
        ctx.schedule_burst_reapply(42);
        assert!(ctx.take_dirty_burst_keys().is_empty());
        // Distinct target key is unaffected.
        ctx.schedule_burst_reapply(99);
        assert_eq!(ctx.take_dirty_burst_keys(), vec![99]);
        ctx.reset_burst_state();
        ctx.schedule_burst_reapply(42);
        assert_eq!(ctx.take_dirty_burst_keys(), vec![42]);
    }
}
