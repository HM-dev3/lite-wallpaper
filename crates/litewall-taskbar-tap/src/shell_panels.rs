//! In-process Windows 11 Notification Center, Calendar, Toast & Quick Settings
//! (Control Center) XAML Diagnostics TAP styler.
//! Loaded inside `ShellExperienceHost.exe` (`"notif|<map>|<event>"`) and
//! `ShellHost.exe` (`"control|<map>|<event>"`) via `InitializeXamlDiagnosticsEx`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{AgileReference, GUID, HRESULT, PCWSTR};
use windows::System::{DispatcherQueue, DispatcherQueueHandler, DispatcherQueuePriority};
use windows::Win32::Foundation::{S_OK, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Memory::{MapViewOfFile, OpenFileMappingW, FILE_MAP_ALL_ACCESS};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, GetCurrentThreadId, OpenEventW, OpenProcess, SetEvent,
    WaitForMultipleObjects, EVENT_MODIFY_STATE, INFINITE, PROCESS_SYNCHRONIZE,
    SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::UI::Core::{CoreDispatcher, CoreDispatcherPriority, DispatchedHandler};

use crate::{
    borrowed_bstr_string, canonical_iunknown_key, com_qi, com_release,
    do_get_value, do_set_value, fe_get_name, glass_fallback_argb, insp_get_class_name,
    is_modifying, is_ui_element, liquid_glass_brush, liquid_rim_brush, parse_init_data,
    resolve_handle_for_inspectable, ro_get_static, set_boxed_thickness_dp, set_brush_dp,
    set_corner_radius_dp, set_solid_brush_dp, static_get_dp,
    vth_get_parent, wide_z, HandleGuard, IDependencyObject2Vtbl, IDependencyObjectVtbl,
    IDependencyPropertyChangedCallbackVtbl, IUnknownVtbl, IVisualTreeServiceCallback2Vtbl,
    IVisualTreeServiceVtbl, IXamlDiagnosticsVtbl, MappingViewGuard, ModifyingGuard,
    ParentChildRelation, PropSnapshot, VisualElement, GLOBAL_SHUTDOWN, IID_IBORDER_STATICS,
    IID_ICONTROL_STATICS, IID_IDEPENDENCY_OBJECT, IID_IDEPENDENCY_OBJECT2,
    IID_IDEPENDENCY_PROPERTY_CHANGED_CALLBACK, IID_IDEPENDENCY_PROPERTY_STATICS,
    IID_IGRID_STATICS2, IID_IPANEL_STATICS, IID_IUI_ELEMENT_STATICS, IID_IUNKNOWN,
    IID_IVISUAL_TREE_HELPER_STATICS, IID_IVISUAL_TREE_SERVICE_CALLBACK,
    IID_IVISUAL_TREE_SERVICE_CALLBACK2, OBJECT_COUNT,
};

const E_POINTER: HRESULT = HRESULT(-2147467261);
const E_NOINTERFACE: HRESULT = HRESULT(-2147467262);

// Verified against Windows SDK 10.0.26100.0 Windows.Foundation.UniversalApiContract.winmd.
const IID_ICONTENT_PRESENTER: GUID = GUID::from_u128(0x79FDE5B4_CD37_491C_8845_DAF472DEFFF6);
const IID_ICONTENT_PRESENTER_STATICS4: GUID =
    GUID::from_u128(0xFF8BE292_AF28_47EB_A5C3_DC44CED40FD2);
const IID_ICONTROL: GUID = GUID::from_u128(0xA8912263_2951_4F58_A9C5_5A134EAA7F07);
const IID_ICONTROL_STATICS7: GUID = GUID::from_u128(0xAEE1CA45_C910_5DAB_A266_FDF50C0BEDD2);

pub(crate) const PANELS_TAP_SHARED_MAGIC: u32 = 0x4C57_504E; // 'LWPN'
pub(crate) const PANELS_TAP_SHARED_VERSION: u32 = 11;

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const PANEL_STYLE_CLEAR: u32 = 0;
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const PANEL_STYLE_GLASS: u32 = 1;
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const PANEL_STYLE_BENTO: u32 = 2;
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const PANEL_STYLE_OBSIDIAN: u32 = 3;
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const PANEL_STYLE_FRAME: u32 = 4;
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const PANEL_STYLE_ACRYLIC: u32 = 5;

#[allow(dead_code)]
const TILE_ROUNDED: u32 = 0;
const TILE_PILL: u32 = 1;
const TILE_SHARP: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelHostKind {
    NotificationCenter,
    ControlCenter,
}

impl PanelHostKind {
    fn log_file(self) -> &'static str {
        match self {
            Self::NotificationCenter => "tap-notif-diag.log",
            Self::ControlCenter => "tap-control-diag.log",
        }
    }
    fn banner(self) -> &'static str {
        match self {
            Self::NotificationCenter => "=== LiteWallpaper NotificationCenter TAP v8 attached ===",
            Self::ControlCenter => "=== LiteWallpaper ControlCenter TAP v8 attached ===",
        }
    }
}

#[repr(C)]
pub(crate) struct ShellPanelsTapSharedState {
    pub(crate) magic: u32,
    pub(crate) version: AtomicU32,
    pub(crate) seq: AtomicU32,
    pub(crate) enabled: AtomicU32,
    pub(crate) style: AtomicU32,
    pub(crate) opacity: AtomicU32,
    pub(crate) blur_amount: AtomicU32,
    pub(crate) corner_radius: AtomicU32,
    pub(crate) tile_shape: AtomicU32,
    pub(crate) style_notifications: AtomicU32,
    pub(crate) style_control_center: AtomicU32,
    pub(crate) style_toasts: AtomicU32,
    pub(crate) hide_focus_section: AtomicU32,
    pub(crate) hide_scrollbars: AtomicU32,
    pub(crate) hide_pipspager: AtomicU32,
    pub(crate) shutdown: AtomicU32,
    pub(crate) tap_attached: AtomicU32,
    pub(crate) styled_surfaces: AtomicU32,
    pub(crate) applied_seq: AtomicU32,
    pub(crate) last_hr: AtomicI32,
    pub(crate) runtime_pid: AtomicU32,
    pub(crate) vtc_calls: AtomicU32,
    pub(crate) vtc_apply_ok: AtomicU32,
    pub(crate) diag_advise_hr: AtomicI32,
    pub(crate) adaptive_tint_rgb: AtomicU32,
    pub(crate) wallpaper_is_light: AtomicU32,
    pub(crate) suppress_native_toasts: AtomicU32,
    pub(crate) _reserved_slot: AtomicU32,
    pub(crate) _reserved: [u32; 4],
}
const _: () = assert!(std::mem::size_of::<ShellPanelsTapSharedState>() == 128);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct PanelConfigSnapshot {
    seq: u32,
    enabled: bool,
    style: u32,
    opacity: u32,
    blur_amount: u32,
    corner_radius: u32,
    tile_shape: u32,
    style_notifications: bool,
    style_control_center: bool,
    style_toasts: bool,
    hide_focus_section: bool,
    hide_scrollbars: bool,
    hide_pipspager: bool,
    shutdown: bool,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
    suppress_native_toasts: bool,
}

impl PanelConfigSnapshot {
    fn from_shared(s: &ShellPanelsTapSharedState) -> Self {
        Self {
            seq: s.seq.load(Ordering::Acquire),
            enabled: s.enabled.load(Ordering::Acquire) != 0,
            style: s.style.load(Ordering::Acquire),
            opacity: s.opacity.load(Ordering::Acquire).min(100),
            blur_amount: s.blur_amount.load(Ordering::Acquire).min(40),
            corner_radius: s.corner_radius.load(Ordering::Acquire).min(28),
            tile_shape: s.tile_shape.load(Ordering::Acquire),
            style_notifications: s.style_notifications.load(Ordering::Acquire) != 0,
            style_control_center: s.style_control_center.load(Ordering::Acquire) != 0,
            style_toasts: s.style_toasts.load(Ordering::Acquire) != 0,
            hide_focus_section: s.hide_focus_section.load(Ordering::Acquire) != 0,
            hide_scrollbars: s.hide_scrollbars.load(Ordering::Acquire) != 0,
            hide_pipspager: s.hide_pipspager.load(Ordering::Acquire) != 0,
            shutdown: s.shutdown.load(Ordering::Acquire) != 0,
            adaptive_tint_rgb: s.adaptive_tint_rgb.load(Ordering::Acquire) & 0x00FF_FFFF,
            wallpaper_is_light: s.wallpaper_is_light.load(Ordering::Acquire) != 0,
            suppress_native_toasts: s.suppress_native_toasts.load(Ordering::Acquire) != 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PanelTargetKind {
    NotificationRoot,
    CalendarRoot,
    ControlCenterRoot,
    MediaRoot,
    JumpListSurface,
    ToastSurface,
    StandaloneToastBanner,
    TransparentInnerPlate,
    QuickSettingsTile,
    QuickSettingsSplitLeft,
    QuickSettingsSplitRight,
    FocusSection,
    ScrollBar,
    PipsPager,
    ToolTip,
}

fn is_potential_panel_node(elem_type: &str, elem_name: &str) -> bool {
    if elem_type.ends_with(".ToolTip") || elem_type == "ToolTip" {
        return true;
    }
    if matches!(
        elem_name,
        "NotificationCenterGrid"
            | "CalendarCenterGrid"
            | "ControlCenterRegion"
            | "MediaTransportControlsRegion"
            | "JumpListRestyledAcrylic"
            | "ToastBackgroundBorder"
            | "ToastBackgroundBorder2"
            | "ItemOpaquePlating"
            | "VerticalScrollBar"
            | "ContentPresenter"
            | "CalendarControlScrollViewer"
            | "CalendarHeaderMinimizedOverlay"
            | "FocusGrid"
            | "MediaTransportControlsRoot"
            | "PageContent"
            | "FullScreenPageRoot"
            | "PageHeader"
            | "ListContent"
            | "FlexibleNormalToastView"
            | "CalendarSection"
            | "NotificationCenterTopBanner"
            | "CalendarHeader"
            | "RootGridBorder"
            | "BackgroundBorder"
            | "Root"
            | "RootGrid"
            | "RootContent"
            | "L1Grid"
            | "FooterGrid"
            | "Footer"
            | "L2Grid"
            | "PageRoot"
            | "HeaderGrid"
            | "Background"
            | "CalendarBackground"
            | "NotificationBackground"
            | "HeaderBackground"
            | "CalendarHeaderGrid"
            | "NotificationHeaderGrid"
            | "MonthViewGrid"
            | "ContentGrid"
            | "MainGrid"
    ) || elem_name.contains("PipsPager")
        || elem_name.contains("InputSwitcher")
        || elem_type.contains("InputSwitcher")
        || elem_type.contains("LanguageSwitcher")
    {
        return true;
    }
    elem_type.ends_with("Border")
        || elem_type.ends_with("FlexibleItemView")
        || elem_type.ends_with("FlexibleToastView")
        || elem_type.ends_with("FocusSessionControl")
        || elem_type.ends_with("PipsPager")
        || matches!(
            elem_type,
            "ControlCenter.ControlCenterPage"
                | "ControlCenter.ControlCenterView"
                | "ActionCenter.NotificationCenterPage"
                | "ActionCenter.NotificationCenterView"
                | "ActionCenter.ClockCalendarView"
        )
}

#[cfg(test)]
pub(crate) fn classify_panel_node(
    elem_type: &str,
    elem_name: &str,
    parent_chain: &[(&str, &str)],
) -> Option<PanelTargetKind> {
    classify_panel_node_with_split_hint(elem_type, elem_name, parent_chain, false)
}

pub(crate) fn classify_panel_node_with_split_hint(
    elem_type: &str,
    elem_name: &str,
    parent_chain: &[(&str, &str)],
    has_split_l2_sibling: bool,
) -> Option<PanelTargetKind> {
    if elem_type.ends_with(".ToolTip") || elem_type == "ToolTip" {
        return Some(PanelTargetKind::ToolTip);
    }
    let direct_parent = parent_chain.first().copied().unwrap_or(("", ""));
    let in_control_center = parent_chain
        .iter()
        .any(|&(_, pn)| matches!(pn, "ControlCenterRegion" | "ControlCenterRoot" | "L1Grid"))
        || parent_chain
            .iter()
            .any(|&(pt, _)| pt.contains("ControlCenter") || pt.contains("QuickActions"));
    let in_quick_settings_control = parent_chain.iter().any(|&(pt, pn)| {
        pt.contains("ToggleButton")
            || pt.contains("SplitL2Button")
            || pt.contains("SplitButton")
            || pt.contains("QuickAction")
            || pt.contains("PaginatedToggleButton")
            || pt.ends_with(".Button")
            || pt == "Button"
            || pt.ends_with(".Slider")
            || pt == "Slider"
            || matches!(pn, "ToggleButton" | "SplitL2Button" | "L2Button")
    });
    let in_notif_or_cal = parent_chain.iter().any(|&(_, pn)| {
        matches!(
            pn,
            "NotificationCenterGrid" | "CalendarCenterGrid" | "ListContent"
        )
    });
    let in_toast_item = parent_chain.iter().any(|&(pt, pn)| {
        pt.contains("ToastView")
            || pt.contains("FlexibleItemView")
            || matches!(
                pn,
                "FlexibleNormalToastView"
                    | "FlexiblePriorityToastView"
                    | "FlexiblePriorityToastView2"
                    | "FlexiblePriorityToastView3"
                    | "ToastGrid"
            )
    });

    if elem_name == "NotificationCenterGrid" && elem_type.ends_with("Grid") {
        return Some(PanelTargetKind::NotificationRoot);
    }
    if elem_name == "CalendarCenterGrid" && elem_type.ends_with("Grid") {
        return Some(PanelTargetKind::CalendarRoot);
    }
    if elem_name == "ControlCenterRegion" && elem_type.ends_with("Grid") {
        return Some(PanelTargetKind::ControlCenterRoot);
    }
    if elem_name == "MediaTransportControlsRegion" && elem_type.ends_with("Grid") {
        return Some(PanelTargetKind::MediaRoot);
    }
    if (elem_name == "JumpListRestyledAcrylic" && elem_type.ends_with("Border"))
        || (elem_type.ends_with("Border") && direct_parent.0.ends_with("MenuFlyoutPresenter"))
        || (elem_type.ends_with("Border")
            && (elem_type.contains("InputSwitcher")
                || elem_name.contains("InputSwitcher")
                || direct_parent.0.contains("InputSwitcher")
                || direct_parent.0.contains("LanguageSwitcher")))
    {
        return Some(PanelTargetKind::JumpListSurface);
    }
    if (elem_type.ends_with("Border")
        && matches!(
            elem_name,
            "ToastBackgroundBorder" | "ToastBackgroundBorder2" | "ItemOpaquePlating"
        ))
        || elem_type.ends_with("FlexibleItemView")
    {
        if !in_notif_or_cal && elem_name != "ItemOpaquePlating" {
            return Some(PanelTargetKind::StandaloneToastBanner);
        }
        return Some(PanelTargetKind::ToastSurface);
    }
    if !in_notif_or_cal
        && (elem_name == "FlexibleNormalToastView" || elem_type.ends_with("FlexibleToastView"))
    {
        return Some(PanelTargetKind::StandaloneToastBanner);
    }
    if elem_type.ends_with("FocusSessionControl") {
        return Some(PanelTargetKind::FocusSection);
    }
    if elem_name == "VerticalScrollBar"
        && elem_type.ends_with("ScrollBar")
        && (in_notif_or_cal || in_control_center)
    {
        return Some(PanelTargetKind::ScrollBar);
    }
    if (elem_type.ends_with("PipsPager") || elem_name.contains("PipsPager")) && in_control_center {
        return Some(PanelTargetKind::PipsPager);
    }
    if elem_name == "ContentPresenter" && elem_type.ends_with("ContentPresenter") {
        let under_split = parent_chain
            .iter()
            .any(|&(pt, pn)| pt.contains("Split") || pn.contains("Split"));
        if matches!(direct_parent.1, "SplitL2Button" | "L2Button") {
            return Some(PanelTargetKind::QuickSettingsSplitRight);
        }
        if (direct_parent.1 == "ToggleButton" || direct_parent.0.contains("ToggleButton"))
            && (has_split_l2_sibling
                || under_split
                || !direct_parent.0.contains("PaginatedToggleButton"))
        {
            return Some(PanelTargetKind::QuickSettingsSplitLeft);
        }
        if direct_parent.0.contains("PaginatedToggleButton")
            || direct_parent.1 == "ToggleButton"
        {
            return Some(PanelTargetKind::QuickSettingsTile);
        }
    }
    if (elem_name == "CalendarControlScrollViewer" && elem_type.ends_with("ScrollViewer"))
        || (elem_name == "CalendarHeaderMinimizedOverlay" && elem_type.ends_with("Border"))
        || (elem_name == "FocusGrid" && elem_type.ends_with("Grid"))
        || (elem_name == "MediaTransportControlsRoot" && elem_type.ends_with("Grid"))
        || (elem_name == "PageContent" && elem_type.ends_with("ContentPresenter"))
        || (elem_name == "FullScreenPageRoot" && elem_type.ends_with("Grid"))
        || (elem_name == "PageHeader" && elem_type.ends_with("ContentPresenter"))
        || (elem_name == "ListContent" && elem_type.ends_with("ScrollViewer"))
        || (elem_name == "FlexibleNormalToastView"
            || elem_type.ends_with("FlexibleToastView"))
        || (elem_type.ends_with("Border") && direct_parent.1 == "L1Grid")
        || (elem_type.ends_with("Border")
            && direct_parent.0.ends_with("Grid")
            && parent_chain.get(1).is_some_and(|&(_, pn)| pn == "PageContent"))
        // Win11 Build 26300 intermediate views/pages/sections that can paint opaque #1C1C1C.
        || matches!(
            elem_type,
            "ControlCenter.ControlCenterPage"
                | "ControlCenter.ControlCenterView"
                | "ActionCenter.NotificationCenterPage"
                | "ActionCenter.NotificationCenterView"
                | "ActionCenter.ClockCalendarView"
        )
        || (elem_type.ends_with("Grid")
            && matches!(elem_name, "CalendarSection" | "NotificationCenterTopBanner")
            && (in_notif_or_cal
                || matches!(
                    direct_parent.1,
                    "NotificationCenterView"
                        | "ClockCalendarView"
                        | "NotificationCenterGrid"
                        | "CalendarCenterGrid"
                )
                || direct_parent.0.ends_with("NotificationCenterView")
                || direct_parent.0.ends_with("ClockCalendarView")))
        || (elem_type.ends_with("StackPanel") && elem_name == "CalendarHeader")
        // Win11 Build 26300 ControlCenter opaque inner plates covering ControlCenterRegion.
        || (in_control_center
            && !in_quick_settings_control
            && elem_type.ends_with("Border")
            && matches!(elem_name, "RootGridBorder" | "BackgroundBorder" | "Root"))
        || (in_control_center
            && !in_quick_settings_control
            && elem_type.ends_with("Grid")
            && matches!(
                elem_name,
                "RootGrid"
                    | "RootContent"
                    | "L1Grid"
                    | "FooterGrid"
                    | "Footer"
                    | "L2Grid"
                    | "PageRoot"
                    | "HeaderGrid"
            ))
        // Win11 Build 26300 NotificationCenter / Calendar opaque inner plates (never inside toast cards).
        || (in_notif_or_cal
            && !in_toast_item
            && elem_type.ends_with("Border")
            && matches!(
                elem_name,
                "RootGridBorder"
                    | "BackgroundBorder"
                    | "Root"
                    | "Background"
                    | "CalendarBackground"
                    | "NotificationBackground"
                    | "HeaderBackground"
            ))
        || (in_notif_or_cal
            && !in_toast_item
            && elem_type.ends_with("Grid")
            && matches!(
                elem_name,
                "RootGrid"
                    | "RootContent"
                    | "FooterGrid"
                    | "HeaderGrid"
                    | "CalendarHeader"
                    | "CalendarHeaderGrid"
                    | "NotificationHeaderGrid"
                    | "MonthViewGrid"
                    | "ContentGrid"
                    | "MainGrid"
            ))
    {
        return Some(PanelTargetKind::TransparentInnerPlate);
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PanelGlassParams {
    pub(crate) blur_sigma: f32,
    pub(crate) saturation: f32,
    pub(crate) tint_rgb: u32,
    pub(crate) tint_alpha: f32,
    pub(crate) fallback_argb: u32,
    pub(crate) corner_radius: u32,
    pub(crate) border_thickness: u32,
    pub(crate) rim_top: u32,
    pub(crate) rim_upper: u32,
    pub(crate) rim_lower: u32,
    pub(crate) rim_bot: u32,
    pub(crate) tile_bg_argb: u32,
    pub(crate) tile_border_argb: u32,
    pub(crate) tile_radius: u32,
}

pub(crate) fn compute_panel_glass_params(
    _style: u32,
    opacity: u32,
    blur_amount: u32,
    corner_radius: u32,
    tile_shape: u32,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
) -> PanelGlassParams {
    let op = (opacity.min(100) as f32) / 100.0;
    let blur_clamped = blur_amount.min(40);
    let u = (blur_clamped as f32) / 40.0;
    // Perceptually uniform blur: 0 => 0.0 (razor-sharp crystal), 8 => ~2.2, 16 => ~7.4,
    // 24 => ~15.4, 32 => ~26.2, 40 => 40.0 (deep milk frost).
    let blur_sigma = if blur_clamped == 0 {
        0.0
    } else {
        (u * u * 36.0 + u * 4.0).clamp(0.5, 40.0)
    };
    let saturation = 1.10 + 0.45 * u;
    let tile_radius = match tile_shape {
        TILE_PILL => 20,
        TILE_SHARP => 2,
        _ => 10,
    };
    let smooth_tint = crate::smooth_obsidian_tint(adaptive_tint_rgb, adaptive_tint_rgb != 0);
    let light_boost = if wallpaper_is_light { 0.06 } else { 0.0 };
    let tint_alpha = (0.06 + op * 0.68 + light_boost).clamp(0.06, 0.80);
    PanelGlassParams {
        blur_sigma,
        saturation,
        tint_rgb: smooth_tint,
        tint_alpha,
        fallback_argb: glass_fallback_argb(smooth_tint, f64::from(op) * 0.72 + 0.12, 0x24),
        corner_radius,
        border_thickness: 1,
        rim_top: 0x5CFFFFFF,
        rim_upper: 0x22FFFFFF,
        rim_lower: 0x12FFFFFF,
        rim_bot: 0x2EFFFFFF,
        tile_bg_argb: 0x16FFFFFF,
        tile_border_argb: 0x24FFFFFF,
        tile_radius,
    }
}

// ---------- Per-Host Worker Synchronization ----------

static NOTIF_WORKER_ACTIVE: AtomicBool = AtomicBool::new(false);
static NOTIF_GENERATION: AtomicU32 = AtomicU32::new(0);
static NOTIF_WAKE_EVENT: AtomicIsize = AtomicIsize::new(0);

static CONTROL_WORKER_ACTIVE: AtomicBool = AtomicBool::new(false);
static CONTROL_GENERATION: AtomicU32 = AtomicU32::new(0);
static CONTROL_WAKE_EVENT: AtomicIsize = AtomicIsize::new(0);

pub(crate) fn next_panels_generation(host: PanelHostKind) -> u32 {
    let gen = match host {
        PanelHostKind::NotificationCenter => &NOTIF_GENERATION,
        PanelHostKind::ControlCenter => &CONTROL_GENERATION,
    };
    loop {
        let g = gen.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        if g != 0 {
            return g;
        }
    }
}

pub(crate) fn is_panels_worker_active(host: PanelHostKind) -> bool {
    match host {
        PanelHostKind::NotificationCenter => NOTIF_WORKER_ACTIVE.load(Ordering::Acquire),
        PanelHostKind::ControlCenter => CONTROL_WORKER_ACTIVE.load(Ordering::Acquire),
    }
}

pub(crate) fn wake_notif_worker() {
    let raw = NOTIF_WAKE_EVENT.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = SetEvent(windows::Win32::Foundation::HANDLE(raw as *mut c_void));
        }
    }
}

pub(crate) fn wake_control_worker() {
    let raw = CONTROL_WAKE_EVENT.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = SetEvent(windows::Win32::Foundation::HANDLE(raw as *mut c_void));
        }
    }
}

#[derive(Default)]
struct PanelLogState {
    notif_bytes: usize,
    control_bytes: usize,
}

fn panel_log_state() -> &'static Mutex<PanelLogState> {
    static ST: OnceLock<Mutex<PanelLogState>> = OnceLock::new();
    ST.get_or_init(|| Mutex::new(PanelLogState::default()))
}

fn panel_log_path(host: PanelHostKind) -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let dir = PathBuf::from(local).join("LiteWallpaper");
        let _ = std::fs::create_dir_all(&dir);
        return dir.join(host.log_file());
    }
    std::env::temp_dir().join(format!("litewall-{}", host.log_file()))
}

pub(crate) fn is_any_worker_active() -> bool {
    NOTIF_WORKER_ACTIVE.load(Ordering::Acquire)
        || CONTROL_WORKER_ACTIVE.load(Ordering::Acquire)
}

static PANEL_DIAG_PERM_DENIED: AtomicBool = AtomicBool::new(false);

pub(crate) fn diag_panel_log_reset(host: PanelHostKind) {
    if !crate::diag_logging_enabled() || PANEL_DIAG_PERM_DENIED.load(Ordering::Acquire) {
        return;
    }
    let Ok(mut st) = panel_log_state().lock() else {
        return;
    };
    let path = panel_log_path(host);
    let mut written = 0usize;
    match OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&path)
    {
        Ok(mut f) => {
            let pid = unsafe { GetCurrentProcessId() };
            let tid = unsafe { GetCurrentThreadId() };
            let line = format!("[{pid}:{tid}] {}\n", host.banner());
            if f.write_all(line.as_bytes()).is_ok() {
                written = line.len();
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            PANEL_DIAG_PERM_DENIED.store(true, Ordering::Release);
            return;
        }
        Err(_) => {}
    }
    match host {
        PanelHostKind::NotificationCenter => st.notif_bytes = written,
        PanelHostKind::ControlCenter => st.control_bytes = written,
    }
}

pub(crate) fn diag_panel_log(host: PanelHostKind, msg: &str) {
    if !crate::diag_logging_enabled() || PANEL_DIAG_PERM_DENIED.load(Ordering::Acquire) {
        return;
    }
    let Ok(mut st) = panel_log_state().lock() else {
        return;
    };
    let cur = match host {
        PanelHostKind::NotificationCenter => st.notif_bytes,
        PanelHostKind::ControlCenter => st.control_bytes,
    };
    if cur >= 256 * 1024 {
        return;
    }
    let path = panel_log_path(host);
    let pid = unsafe { GetCurrentProcessId() };
    let tid = unsafe { GetCurrentThreadId() };
    let line = format!("[{pid}:{tid}] {msg}\n");
    if cur + line.len() > 256 * 1024 {
        return;
    }
    match OpenOptions::new().create(true).append(true).open(&path) {
        Ok(mut f) => {
            if f.write_all(line.as_bytes()).is_ok() {
                match host {
                    PanelHostKind::NotificationCenter => st.notif_bytes += line.len(),
                    PanelHostKind::ControlCenter => st.control_bytes += line.len(),
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            PANEL_DIAG_PERM_DENIED.store(true, Ordering::Release);
        }
        Err(_) => {}
    }
}

// ---------- UI Thread Cached DependencyProperties & Snapshot ----------

#[derive(Clone, Copy)]
struct PanelUiProps {
    panel_bg: *mut c_void,
    border_bg: *mut c_void,
    border_brush: *mut c_void,
    border_thickness: *mut c_void,
    border_corner: *mut c_void,
    grid_border_brush: *mut c_void,
    grid_border_thickness: *mut c_void,
    grid_corner: *mut c_void,
    ctrl_bg: *mut c_void,
    ctrl_border_thickness: *mut c_void,
    ctrl_border_brush: *mut c_void,
    ctrl_corner: *mut c_void,
    cp_bg: *mut c_void,
    cp_border_brush: *mut c_void,
    cp_border_thickness: *mut c_void,
    cp_corner: *mut c_void,
    visibility: *mut c_void,
    opacity: *mut c_void,
    vth_statics: *mut c_void,
    unset_key: usize,
}

impl Default for PanelUiProps {
    fn default() -> Self {
        Self {
            panel_bg: std::ptr::null_mut(),
            border_bg: std::ptr::null_mut(),
            border_brush: std::ptr::null_mut(),
            border_thickness: std::ptr::null_mut(),
            border_corner: std::ptr::null_mut(),
            grid_border_brush: std::ptr::null_mut(),
            grid_border_thickness: std::ptr::null_mut(),
            grid_corner: std::ptr::null_mut(),
            ctrl_bg: std::ptr::null_mut(),
            ctrl_border_thickness: std::ptr::null_mut(),
            ctrl_border_brush: std::ptr::null_mut(),
            ctrl_corner: std::ptr::null_mut(),
            cp_bg: std::ptr::null_mut(),
            cp_border_brush: std::ptr::null_mut(),
            cp_border_thickness: std::ptr::null_mut(),
            cp_corner: std::ptr::null_mut(),
            visibility: std::ptr::null_mut(),
            opacity: std::ptr::null_mut(),
            vth_statics: std::ptr::null_mut(),
            unset_key: 0,
        }
    }
}

struct SavedPanelTarget {
    kind: PanelTargetKind,
    insp: *mut c_void,
    do_iface: *mut c_void,
    do2_iface: *mut c_void,
    cb_tokens: Vec<(*mut c_void, i64)>,
    reapply_pending: bool,
    is_grid: bool,
    is_panel: bool,
    is_border: bool,
    is_cp: bool,
    is_control: bool,
    orig_bg: PropSnapshot,
    orig_border_brush: PropSnapshot,
    orig_border_thickness: PropSnapshot,
    orig_corner: PropSnapshot,
    orig_vis: PropSnapshot,
    orig_opacity: PropSnapshot,
    styled: bool,
    last_sig: u64,
}

struct PanelUiState {
    props: Option<PanelUiProps>,
    targets: HashMap<usize, SavedPanelTarget>,
    handle_to_key: HashMap<u64, usize>,
    collapsed_vis_box: *mut c_void,
}

impl Default for PanelUiState {
    fn default() -> Self {
        Self {
            props: None,
            targets: HashMap::new(),
            handle_to_key: HashMap::new(),
            collapsed_vis_box: std::ptr::null_mut(),
        }
    }
}

thread_local! {
    static PANEL_UI_STATE: RefCell<PanelUiState> = RefCell::new(PanelUiState::default());
}

unsafe fn release_panel_ui_props(p: PanelUiProps) {
    for ptr in [
        p.panel_bg,
        p.border_bg,
        p.border_brush,
        p.border_thickness,
        p.border_corner,
        p.grid_border_brush,
        p.grid_border_thickness,
        p.grid_corner,
        p.ctrl_bg,
        p.ctrl_border_thickness,
        p.ctrl_border_brush,
        p.ctrl_corner,
        p.cp_bg,
        p.cp_border_brush,
        p.cp_border_thickness,
        p.cp_corner,
        p.visibility,
        p.opacity,
        p.vth_statics,
    ] {
        com_release(ptr);
    }
}

unsafe fn ensure_panel_ui_props() -> bool {
    if PANEL_UI_STATE.with(|c| c.try_borrow().is_ok_and(|s| s.props.is_some())) {
        return true;
    }
    let mut p = PanelUiProps::default();
    let panel_s = ro_get_static("Windows.UI.Xaml.Controls.Panel", &IID_IPANEL_STATICS);
    if !panel_s.is_null() {
        p.panel_bg = static_get_dp(panel_s, 6);
        com_release(panel_s);
    }
    let border_s = ro_get_static("Windows.UI.Xaml.Controls.Border", &IID_IBORDER_STATICS);
    if !border_s.is_null() {
        p.border_border_brush_fill(border_s);
        com_release(border_s);
    }
    let grid_s = ro_get_static("Windows.UI.Xaml.Controls.Grid", &IID_IGRID_STATICS2);
    if !grid_s.is_null() {
        p.grid_border_brush = static_get_dp(grid_s, 6);
        p.grid_border_thickness = static_get_dp(grid_s, 7);
        p.grid_corner = static_get_dp(grid_s, 8);
        com_release(grid_s);
    }
    let ctrl_s = ro_get_static("Windows.UI.Xaml.Controls.Control", &IID_ICONTROL_STATICS);
    if !ctrl_s.is_null() {
        // Verified against start_menu.rs (Windows SDK 10.0.26100.0 IControlStatics).
        p.ctrl_bg = static_get_dp(ctrl_s, 21);
        p.ctrl_border_thickness = static_get_dp(ctrl_s, 22);
        p.ctrl_border_brush = static_get_dp(ctrl_s, 23);
        com_release(ctrl_s);
    }
    let ctrl7_s = ro_get_static("Windows.UI.Xaml.Controls.Control", &IID_ICONTROL_STATICS7);
    if !ctrl7_s.is_null() {
        p.ctrl_corner = static_get_dp(ctrl7_s, 7);
        com_release(ctrl7_s);
    }
    let cp_s = ro_get_static(
        "Windows.UI.Xaml.Controls.ContentPresenter",
        &IID_ICONTENT_PRESENTER_STATICS4,
    );
    if !cp_s.is_null() {
        p.cp_border_brush = static_get_dp(cp_s, 10);
        p.cp_border_thickness = static_get_dp(cp_s, 11);
        p.cp_corner = static_get_dp(cp_s, 12);
        p.cp_bg = static_get_dp(cp_s, 14);
        com_release(cp_s);
    }
    let uie_s = ro_get_static("Windows.UI.Xaml.UIElement", &IID_IUI_ELEMENT_STATICS);
    if !uie_s.is_null() {
        p.opacity = static_get_dp(uie_s, 30);
        p.visibility = static_get_dp(uie_s, 36);
        com_release(uie_s);
    }
    let dp_s = ro_get_static(
        "Windows.UI.Xaml.DependencyProperty",
        &IID_IDEPENDENCY_PROPERTY_STATICS,
    );
    if !dp_s.is_null() {
        let unset_obj = static_get_dp(dp_s, 6);
        if !unset_obj.is_null() {
            p.unset_key = canonical_iunknown_key(unset_obj);
            com_release(unset_obj);
        }
        com_release(dp_s);
    }
    p.vth_statics = ro_get_static(
        "Windows.UI.Xaml.Media.VisualTreeHelper",
        &IID_IVISUAL_TREE_HELPER_STATICS,
    );
    let ok = !p.panel_bg.is_null() || !p.border_bg.is_null();
    if !ok {
        release_panel_ui_props(p);
        return false;
    }
    let stored = PANEL_UI_STATE.with(|cell| {
        if let Ok(mut st) = cell.try_borrow_mut() {
            if st.props.is_none() {
                st.props = Some(p);
                return true;
            }
        }
        false
    });
    if !stored {
        release_panel_ui_props(p);
        return PANEL_UI_STATE.with(|c| c.try_borrow().is_ok_and(|s| s.props.is_some()));
    }
    true
}

impl PanelUiProps {
    unsafe fn border_border_brush_fill(&mut self, border_s: *mut c_void) {
        self.border_brush = static_get_dp(border_s, 6);
        self.border_thickness = static_get_dp(border_s, 7);
        self.border_bg = static_get_dp(border_s, 8);
        self.border_corner = static_get_dp(border_s, 9);
    }
}

unsafe fn ensure_collapsed_vis_box(vis_dp: *mut c_void) -> *mut c_void {
    let existing = PANEL_UI_STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .map_or(std::ptr::null_mut(), |st| st.collapsed_vis_box)
    });
    if !existing.is_null() {
        return existing;
    }
    // Boxed Windows.UI.Xaml.Visibility::Collapsed via XamlReader completely outside RefCell borrows.
    let mut created: *mut c_void = std::ptr::null_mut();
    if let Some(tb) = crate::xaml_reader_load(
        "<Border xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" Visibility=\"Collapsed\"/>",
    ) {
        let tb_do = com_qi(tb, &IID_IDEPENDENCY_OBJECT);
        if !tb_do.is_null() {
            let v = do_get_value(tb_do, vis_dp);
            if !v.is_null() {
                created = v;
            }
            com_release(tb_do);
        }
        com_release(tb);
    }
    if created.is_null() {
        return std::ptr::null_mut();
    }
    let chosen = PANEL_UI_STATE.with(|cell| {
        if let Ok(mut st) = cell.try_borrow_mut() {
            if st.collapsed_vis_box.is_null() {
                st.collapsed_vis_box = created;
                return (created, false);
            }
            return (st.collapsed_vis_box, true);
        }
        (std::ptr::null_mut(), true)
    });
    if chosen.1 {
        com_release(created);
    }
    chosen.0
}

unsafe fn set_collapsed_vis(
    do_iface: *mut c_void,
    vis_dp: *mut c_void,
    orig_vis: &PropSnapshot,
    collapse: bool,
) {
    if do_iface.is_null() || vis_dp.is_null() {
        return;
    }
    if !collapse {
        orig_vis.restore(do_iface, vis_dp, false);
        return;
    }
    let val = ensure_collapsed_vis_box(vis_dp);
    if !val.is_null() {
        let _ = do_set_value(do_iface, vis_dp, val);
    }
}

fn panel_cfg_sig(cfg: &PanelConfigSnapshot) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let bytes: [u8; 17] = [
        u8::from(cfg.enabled),
        cfg.style as u8,
        cfg.opacity as u8,
        cfg.blur_amount as u8,
        cfg.corner_radius as u8,
        cfg.tile_shape as u8,
        u8::from(cfg.style_notifications),
        u8::from(cfg.style_control_center),
        u8::from(cfg.style_toasts),
        u8::from(cfg.hide_focus_section),
        u8::from(cfg.hide_scrollbars),
        u8::from(cfg.hide_pipspager),
        (cfg.adaptive_tint_rgb >> 16) as u8,
        (cfg.adaptive_tint_rgb >> 8) as u8,
        cfg.adaptive_tint_rgb as u8,
        u8::from(cfg.wallpaper_is_light),
        u8::from(cfg.suppress_native_toasts),
    ];
    for b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn panel_target_dps(
    t: &SavedPanelTarget,
    p: &PanelUiProps,
) -> (*mut c_void, *mut c_void, *mut c_void, *mut c_void) {
    if t.is_border {
        (p.border_bg, p.border_brush, p.border_thickness, p.border_corner)
    } else if t.is_cp {
        (p.cp_bg, p.cp_border_brush, p.cp_border_thickness, p.cp_corner)
    } else if t.is_panel {
        (
            p.panel_bg,
            if t.is_grid { p.grid_border_brush } else { std::ptr::null_mut() },
            if t.is_grid { p.grid_border_thickness } else { std::ptr::null_mut() },
            if t.is_grid { p.grid_corner } else { std::ptr::null_mut() },
        )
    } else if t.is_control {
        (p.ctrl_bg, p.ctrl_border_brush, p.ctrl_border_thickness, p.ctrl_corner)
    } else {
        (
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    }
}

unsafe fn restore_saved_target(t: &mut SavedPanelTarget, p: &PanelUiProps) {
    if !t.styled || t.do_iface.is_null() {
        return;
    }
    let _mod_guard = ModifyingGuard::enter();
    let (bg_dp, bb_dp, bt_dp, cr_dp) = panel_target_dps(t, p);
    t.orig_bg.restore(t.do_iface, bg_dp, false);
    t.orig_border_brush.restore(t.do_iface, bb_dp, false);
    t.orig_border_thickness.restore(t.do_iface, bt_dp, false);
    t.orig_corner.restore(t.do_iface, cr_dp, false);
    t.orig_vis.restore(t.do_iface, p.visibility, false);
    t.orig_opacity.restore(t.do_iface, p.opacity, false);
    t.styled = false;
    t.last_sig = 0;
}

#[inline]
fn quick_settings_tile_corners(kind: PanelTargetKind, outer: u32) -> (u32, u32, u32, u32, u32) {
    // Inner seam radius is strictly 0 across all tile shapes so Wi-Fi/Bluetooth split halves
    // always join flush into one seamless capsule (issue #98).
    match kind {
        PanelTargetKind::QuickSettingsSplitLeft => (outer, 0, 0, outer, 0),
        PanelTargetKind::QuickSettingsSplitRight => (0, outer, outer, 0, 1),
        _ => (outer, outer, outer, outer, 1),
    }
}

unsafe fn apply_panel_target_on_ui(
    ctx: &PanelTapContext,
    key: usize,
    cfg: &PanelConfigSnapshot,
) {
    if !ensure_panel_ui_props() {
        return;
    }
    let sig = panel_cfg_sig(cfg);
    let active = cfg.enabled && !cfg.shutdown;
    let params = compute_panel_glass_params(
        cfg.style,
        cfg.opacity,
        cfg.blur_amount,
        cfg.corner_radius,
        cfg.tile_shape,
        cfg.adaptive_tint_rgb,
        cfg.wallpaper_is_light,
    );

    let extracted = PANEL_UI_STATE.with(|cell| {
        let Ok(mut st) = cell.try_borrow_mut() else {
            return None;
        };
        let p = st.props?;
        let t = st.targets.remove(&key)?;
        Some((p, t))
    });
    let Some((p, mut t)) = extracted else {
        return;
    };

    let mut surface_styled_update: Option<bool> = None;
    let mut skip_work = false;
    if !active {
        if t.styled {
            restore_saved_target(&mut t, &p);
            surface_styled_update = Some(false);
        }
        skip_work = true;
    } else if (t.styled && t.last_sig == sig) || t.do_iface.is_null() {
        skip_work = true;
    }

    if !skip_work {
        let do_iface = t.do_iface;
        let (bg_dp, bb_dp, bt_dp, cr_dp) = panel_target_dps(&t, &p);
        let is_standalone_toast = t.kind == PanelTargetKind::StandaloneToastBanner;
        let is_surface_target = !matches!(
            t.kind,
            PanelTargetKind::FocusSection
                | PanelTargetKind::ScrollBar
                | PanelTargetKind::PipsPager
                | PanelTargetKind::ToolTip
        );
        let capture_bg = is_surface_target
            && !matches!(
                t.kind,
                PanelTargetKind::QuickSettingsTile
                    | PanelTargetKind::QuickSettingsSplitLeft
                    | PanelTargetKind::QuickSettingsSplitRight
            );
        if !t.styled {
            if is_surface_target {
                if capture_bg {
                    t.orig_bg.ensure_captured(do_iface, bg_dp, p.unset_key);
                }
                t.orig_border_brush
                    .ensure_captured(do_iface, bb_dp, p.unset_key);
                t.orig_border_thickness
                    .ensure_captured(do_iface, bt_dp, p.unset_key);
                t.orig_corner.ensure_captured(do_iface, cr_dp, p.unset_key);
            }
            if !is_surface_target || is_standalone_toast {
                t.orig_vis
                    .ensure_captured(do_iface, p.visibility, p.unset_key);
                t.orig_opacity
                    .ensure_captured(do_iface, p.opacity, p.unset_key);
            }
        }

        let mut styled_now = false;
        let _mod_guard = ModifyingGuard::enter();
        match t.kind {
            PanelTargetKind::NotificationRoot | PanelTargetKind::CalendarRoot => {
                if cfg.style_notifications {
                    let (brush_opt, mode_used) = liquid_glass_brush(
                        t.insp,
                        params.blur_sigma,
                        params.saturation,
                        params.tint_rgb,
                        params.tint_alpha,
                        params.fallback_argb,
                    );
                    let hr = set_brush_dp(do_iface, bg_dp, brush_opt);
                    let log_hit = ctx
                        .logged_brush_mode
                        .compare_exchange(0, mode_used, Ordering::AcqRel, Ordering::Relaxed)
                        .is_ok()
                        || (t.last_sig != sig
                            && ctx.glass_log_budget.load(Ordering::Relaxed) > 0
                            && ctx
                                .glass_log_budget
                                .fetch_sub(1, Ordering::Relaxed)
                                > 0);
                    if log_hit {
                        let orig_cls = if t.orig_bg.val.is_null() {
                            String::from("null")
                        } else {
                            insp_get_class_name(t.orig_bg.val)
                        };
                        diag_panel_log(
                            ctx.host,
                            &format!(
                                "Panel glass mode={mode_used} kind={:?} orig_bg='{orig_cls}' hr=0x{:08X} sigma={:.1} sat={:.2} a={:.3} rgb=0x{:06X} r={}",
                                t.kind, hr.0 as u32, params.blur_sigma, params.saturation, params.tint_alpha, params.tint_rgb, params.corner_radius
                            ),
                        );
                    }
                    if hr.is_ok() {
                        styled_now = true;
                        ctx.inc_apply_ok();
                    }
                    if let Some(rim) = liquid_rim_brush(
                        params.rim_top,
                        params.rim_upper,
                        params.rim_lower,
                        params.rim_bot,
                    ) {
                        let _ = set_brush_dp(do_iface, bb_dp, Some(rim));
                    }
                    set_boxed_thickness_dp(
                        do_iface,
                        bt_dp,
                        p.border_thickness,
                        params.border_thickness,
                        params.border_thickness,
                        params.border_thickness,
                        params.border_thickness,
                    );
                    set_corner_radius_dp(do_iface, cr_dp, p.border_corner, params.corner_radius);
                } else {
                    restore_saved_target(&mut t, &p);
                }
            }
            PanelTargetKind::ControlCenterRoot | PanelTargetKind::MediaRoot => {
                if cfg.style_control_center {
                    let (brush_opt, mode_used) = liquid_glass_brush(
                        t.insp,
                        params.blur_sigma,
                        params.saturation,
                        params.tint_rgb,
                        params.tint_alpha,
                        params.fallback_argb,
                    );
                    let hr = set_brush_dp(do_iface, bg_dp, brush_opt);
                    let log_hit = ctx
                        .logged_brush_mode
                        .compare_exchange(0, mode_used, Ordering::AcqRel, Ordering::Relaxed)
                        .is_ok()
                        || (t.last_sig != sig
                            && ctx.glass_log_budget.load(Ordering::Relaxed) > 0
                            && ctx
                                .glass_log_budget
                                .fetch_sub(1, Ordering::Relaxed)
                                > 0);
                    if log_hit {
                        let orig_cls = if t.orig_bg.val.is_null() {
                            String::from("null")
                        } else {
                            insp_get_class_name(t.orig_bg.val)
                        };
                        diag_panel_log(
                            ctx.host,
                            &format!(
                                "Panel glass mode={mode_used} kind={:?} orig_bg='{orig_cls}' hr=0x{:08X} sigma={:.1} sat={:.2} a={:.3} rgb=0x{:06X} r={}",
                                t.kind, hr.0 as u32, params.blur_sigma, params.saturation, params.tint_alpha, params.tint_rgb, params.corner_radius
                            ),
                        );
                    }
                    if hr.is_ok() {
                        styled_now = true;
                        ctx.inc_apply_ok();
                    }
                    if let Some(rim) = liquid_rim_brush(
                        params.rim_top,
                        params.rim_upper,
                        params.rim_lower,
                        params.rim_bot,
                    ) {
                        let _ = set_brush_dp(do_iface, bb_dp, Some(rim));
                    }
                    set_boxed_thickness_dp(
                        do_iface,
                        bt_dp,
                        p.border_thickness,
                        params.border_thickness,
                        params.border_thickness,
                        params.border_thickness,
                        params.border_thickness,
                    );
                    set_corner_radius_dp(do_iface, cr_dp, p.border_corner, params.corner_radius);
                } else {
                    restore_saved_target(&mut t, &p);
                }
            }
            PanelTargetKind::JumpListSurface => {
                if cfg.style_notifications || cfg.style_control_center {
                    let (brush_opt, _) = liquid_glass_brush(
                        t.insp,
                        params.blur_sigma,
                        params.saturation,
                        params.tint_rgb,
                        params.tint_alpha,
                        params.fallback_argb,
                    );
                    let _ = set_brush_dp(do_iface, bg_dp, brush_opt);
                    if let Some(rim) = liquid_rim_brush(
                        params.rim_top,
                        params.rim_upper,
                        params.rim_lower,
                        params.rim_bot,
                    ) {
                        let _ = set_brush_dp(do_iface, bb_dp, Some(rim));
                    }
                    set_corner_radius_dp(do_iface, cr_dp, p.border_corner, params.corner_radius);
                    styled_now = true;
                } else {
                    restore_saved_target(&mut t, &p);
                }
            }
            PanelTargetKind::StandaloneToastBanner => {
                if cfg.suppress_native_toasts {
                    let d_op = crate::boxed_double(0.0);
                    if !d_op.is_null() {
                        if !p.opacity.is_null() {
                            let _ = do_set_value(do_iface, p.opacity, d_op);
                        }
                        com_release(d_op);
                    }
                    set_collapsed_vis(do_iface, p.visibility, &t.orig_vis, true);
                    styled_now = true;
                } else if cfg.style_toasts {
                    t.orig_vis.restore(do_iface, p.visibility, false);
                    t.orig_opacity.restore(do_iface, p.opacity, false);
                    let (brush_opt, _) = liquid_glass_brush(
                        t.insp,
                        params.blur_sigma,
                        params.saturation,
                        params.tint_rgb,
                        (params.tint_alpha + 0.06).min(0.85),
                        params.fallback_argb,
                    );
                    let hr = set_brush_dp(do_iface, bg_dp, brush_opt);
                    if hr.is_ok() {
                        styled_now = true;
                        ctx.inc_apply_ok();
                    }
                    if let Some(rim) = liquid_rim_brush(
                        params.rim_top,
                        params.rim_upper,
                        params.rim_lower,
                        params.rim_bot,
                    ) {
                        let _ = set_brush_dp(do_iface, bb_dp, Some(rim));
                    }
                    set_boxed_thickness_dp(do_iface, bt_dp, p.border_thickness, 1, 1, 1, 1);
                    set_corner_radius_dp(do_iface, cr_dp, p.border_corner, params.corner_radius);
                } else {
                    restore_saved_target(&mut t, &p);
                }
            }
            PanelTargetKind::ToastSurface => {
                if cfg.style_toasts {
                    let (brush_opt, _) = liquid_glass_brush(
                        t.insp,
                        params.blur_sigma,
                        params.saturation,
                        params.tint_rgb,
                        (params.tint_alpha + 0.06).min(0.85),
                        params.fallback_argb,
                    );
                    let hr = set_brush_dp(do_iface, bg_dp, brush_opt);
                    if hr.is_ok() {
                        styled_now = true;
                        ctx.inc_apply_ok();
                    }
                    if let Some(rim) = liquid_rim_brush(
                        params.rim_top,
                        params.rim_upper,
                        params.rim_lower,
                        params.rim_bot,
                    ) {
                        let _ = set_brush_dp(do_iface, bb_dp, Some(rim));
                    }
                    set_boxed_thickness_dp(do_iface, bt_dp, p.border_thickness, 1, 1, 1, 1);
                    set_corner_radius_dp(do_iface, cr_dp, p.border_corner, params.corner_radius);
                } else {
                    restore_saved_target(&mut t, &p);
                }
            }
            PanelTargetKind::TransparentInnerPlate => {
                if cfg.style_notifications || cfg.style_control_center || cfg.style_toasts {
                    let _ = set_solid_brush_dp(do_iface, bg_dp, 0x0000_0000);
                    let _ = set_solid_brush_dp(do_iface, bb_dp, 0x0000_0000);
                    if t.is_border || t.is_grid || t.is_cp {
                        set_boxed_thickness_dp(do_iface, bt_dp, p.border_thickness, 0, 0, 0, 0);
                    }
                    styled_now = true;
                } else {
                    restore_saved_target(&mut t, &p);
                }
            }
            PanelTargetKind::QuickSettingsTile
            | PanelTargetKind::QuickSettingsSplitLeft
            | PanelTargetKind::QuickSettingsSplitRight => {
                if cfg.style_control_center {
                    if t.kind == PanelTargetKind::QuickSettingsTile
                        && detect_split_l2_sibling(p.vth_statics, t.insp)
                    {
                        t.kind = PanelTargetKind::QuickSettingsSplitLeft;
                    }
                    // Never write a local Background DP on Quick Settings tiles: doing so
                    // overrides VisualStateManager Checked/Active accent brushes and makes
                    // active Wi-Fi/Bluetooth split tiles show a dark icon on a dark grey fill.
                    let _ = set_solid_brush_dp(do_iface, bb_dp, params.tile_border_argb);
                    let r = params.tile_radius;
                    let (tl, tr, br, bl, right_border) = quick_settings_tile_corners(t.kind, r);
                    if !bt_dp.is_null() {
                        set_boxed_thickness_dp(
                            do_iface,
                            bt_dp,
                            p.border_thickness,
                            1,
                            1,
                            right_border,
                            1,
                        );
                    }
                    if matches!(
                        t.kind,
                        PanelTargetKind::QuickSettingsSplitLeft
                            | PanelTargetKind::QuickSettingsSplitRight
                    ) {
                        crate::set_corner_radius_4_dp(
                            do_iface, cr_dp, p.border_corner, tl, tr, br, bl,
                        );
                    } else {
                        set_corner_radius_dp(do_iface, cr_dp, p.border_corner, r);
                    }
                    styled_now = !cr_dp.is_null() || !bb_dp.is_null();
                } else {
                    restore_saved_target(&mut t, &p);
                }
            }
            PanelTargetKind::FocusSection => {
                set_collapsed_vis(do_iface, p.visibility, &t.orig_vis, cfg.hide_focus_section);
                styled_now = cfg.hide_focus_section;
            }
            PanelTargetKind::ScrollBar => {
                set_collapsed_vis(do_iface, p.visibility, &t.orig_vis, cfg.hide_scrollbars);
                styled_now = cfg.hide_scrollbars;
            }
            PanelTargetKind::PipsPager => {
                set_collapsed_vis(do_iface, p.visibility, &t.orig_vis, cfg.hide_pipspager);
                styled_now = cfg.hide_pipspager;
            }
            PanelTargetKind::ToolTip => {
                let d_op = crate::boxed_double(0.0);
                if !d_op.is_null() {
                    if !p.opacity.is_null() {
                        let _ = do_set_value(do_iface, p.opacity, d_op);
                    }
                    com_release(d_op);
                    styled_now = true;
                }
            }
        }
        t.styled = styled_now;
        t.last_sig = sig;
        surface_styled_update = Some(styled_now);
    }

    let kept = PANEL_UI_STATE.with(|cell| {
        if let Ok(mut st) = cell.try_borrow_mut() {
            if !ctx.shutdown.load(Ordering::Acquire)
                && st.props.is_some()
                && !st.targets.contains_key(&key)
            {
                st.targets.insert(key, t);
                return None;
            }
        }
        Some(t)
    });
    if let Some(mut discarded) = kept {
        restore_saved_target(&mut discarded, &p);
        release_saved_target(&mut discarded);
        ctx.set_surface_styled(key, false);
    } else if let Some(present) = surface_styled_update {
        ctx.set_surface_styled(key, present);
    }
}

// ---------- TAP Context & VTC Callback ----------

struct PanelTapContext {
    host: PanelHostKind,
    config: Mutex<PanelConfigSnapshot>,
    shutdown: AtomicBool,
    diag_ptr: usize,
    shared_addr: AtomicIsize,
    styled_keys: Mutex<HashSet<usize>>,
    styled_surfaces: AtomicU32,
    last_hr: AtomicI32,
    dispatcher_queues: Mutex<HashMap<u32, AgileReference<DispatcherQueue>>>,
    core_dispatchers: Mutex<HashMap<u32, AgileReference<CoreDispatcher>>>,
    dump_budget: AtomicU32,
    notif_dump_budget: AtomicU32,
    prop_change_log_budget: AtomicU32,
    glass_log_budget: AtomicU32,
    logged_brush_mode: AtomicU32,
}

impl PanelTapContext {
    fn snapshot(&self) -> PanelConfigSnapshot {
        *self.config.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn set_config(&self, cfg: PanelConfigSnapshot) {
        *self.config.lock().unwrap_or_else(|e| e.into_inner()) = cfg;
    }
    fn shared(&self) -> Option<&ShellPanelsTapSharedState> {
        let a = self.shared_addr.load(Ordering::Acquire);
        (a != 0).then(|| unsafe { &*(a as *const ShellPanelsTapSharedState) })
    }
    fn inc_vtc_calls(&self) {
        if let Some(s) = self.shared() {
            s.vtc_calls.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn inc_apply_ok(&self) {
        if let Some(s) = self.shared() {
            s.vtc_apply_ok.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn set_surface_styled(&self, key: usize, present: bool) {
        let n = {
            let mut set = self.styled_keys.lock().unwrap_or_else(|e| e.into_inner());
            if present {
                set.insert(key);
            } else {
                set.remove(&key);
            }
            set.len() as u32
        };
        self.styled_surfaces.store(n, Ordering::Release);
        if let Some(s) = self.shared() {
            s.styled_surfaces.store(n, Ordering::Release);
        }
    }
    fn register_dispatcher(&self, do_iface: *mut c_void) {
        let tid = unsafe { GetCurrentThreadId() };
        if let std::collections::hash_map::Entry::Vacant(e) =
            self.dispatcher_queues.lock().unwrap_or_else(|e| e.into_inner()).entry(tid)
        {
            if let Ok(dq) = DispatcherQueue::GetForCurrentThread() {
                if let Ok(agile) = AgileReference::new(&dq) {
                    e.insert(agile);
                }
            }
        }
        if !do_iface.is_null() && !self.core_dispatchers.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&tid) {
            unsafe {
                let vtbl = &**(do_iface as *const *const IDependencyObjectVtbl);
                let mut raw = std::ptr::null_mut();
                if (vtbl.get_dispatcher)(do_iface, &mut raw).is_ok() && !raw.is_null() {
                    let cd = windows::core::Interface::from_raw(raw);
                    if let Ok(agile) = AgileReference::new(&cd) {
                        self.core_dispatchers.lock().unwrap_or_else(|e| e.into_inner()).insert(tid, agile);
                    }
                }
            }
        }
    }
    fn ui_tids(&self) -> Vec<u32> {
        let mut set: HashSet<u32> = self.dispatcher_queues.lock().unwrap_or_else(|e| e.into_inner()).keys().copied().collect();
        set.extend(self.core_dispatchers.lock().unwrap_or_else(|e| e.into_inner()).keys().copied());
        set.into_iter().collect()
    }
    fn enqueue_on_tid<F: FnMut() + Send + 'static>(&self, tid: u32, f: F) -> bool {
        let dq = self.dispatcher_queues.lock().unwrap_or_else(|e| e.into_inner()).get(&tid).cloned();
        let cd = self.core_dispatchers.lock().unwrap_or_else(|e| e.into_inner()).get(&tid).cloned();
        let cell = Arc::new(Mutex::new(Some(f)));
        if let Some(r) = dq {
            if let Ok(q) = r.resolve() {
                let c2 = Arc::clone(&cell);
                let h = DispatcherQueueHandler::new(move || {
                    if let Some(mut cb) = c2.lock().unwrap_or_else(|e| e.into_inner()).take() {
                        cb();
                    }
                    Ok(())
                });
                if matches!(q.TryEnqueueWithPriority(DispatcherQueuePriority::High, &h), Ok(true)) {
                    return true;
                }
            }
        }
        if let Some(r) = cd {
            if let Ok(d) = r.resolve() {
                let c2 = Arc::clone(&cell);
                if d.RunAsync(
                    CoreDispatcherPriority::High,
                    &DispatchedHandler::new(move || {
                        if let Some(mut cb) = c2.lock().unwrap_or_else(|e| e.into_inner()).take() {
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

fn active_panel_ctx(host: PanelHostKind) -> &'static Mutex<Option<Arc<PanelTapContext>>> {
    match host {
        PanelHostKind::NotificationCenter => {
            static C: OnceLock<Mutex<Option<Arc<PanelTapContext>>>> = OnceLock::new();
            C.get_or_init(|| Mutex::new(None))
        }
        PanelHostKind::ControlCenter => {
            static C: OnceLock<Mutex<Option<Arc<PanelTapContext>>>> = OnceLock::new();
            C.get_or_init(|| Mutex::new(None))
        }
    }
}

#[repr(C)]
struct PanelPropChangedCb {
    vtbl: *const IDependencyPropertyChangedCallbackVtbl,
    refs: AtomicU32,
    host: PanelHostKind,
    key: usize,
}

static PANEL_PROP_CB_VTBL: IDependencyPropertyChangedCallbackVtbl =
    IDependencyPropertyChangedCallbackVtbl {
        base: IUnknownVtbl {
            query_interface: ppcb_qi,
            add_ref: ppcb_add_ref,
            release: ppcb_release,
        },
        invoke: ppcb_invoke,
    };

impl PanelPropChangedCb {
    fn create(host: PanelHostKind, key: usize) -> *mut c_void {
        OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
        Box::into_raw(Box::new(Self {
            vtbl: &PANEL_PROP_CB_VTBL,
            refs: AtomicU32::new(1),
            host,
            key,
        })) as *mut c_void
    }
}

unsafe extern "system" fn ppcb_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IDEPENDENCY_PROPERTY_CHANGED_CALLBACK {
        ppcb_add_ref(this);
        *ppv = this;
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn ppcb_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const PanelPropChangedCb)).refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn ppcb_release(this: *mut c_void) -> u32 {
    let prev = (&*(this as *const PanelPropChangedCb)).refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut PanelPropChangedCb));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    prev - 1
}

unsafe extern "system" fn ppcb_invoke(
    this: *mut c_void,
    _sender: *mut c_void,
    _dp: *mut c_void,
) -> HRESULT {
    if is_modifying() || GLOBAL_SHUTDOWN.load(Ordering::Acquire) {
        return S_OK;
    }
    let cb = &*(this as *const PanelPropChangedCb);
    let host = cb.host;
    let key = cb.key;
    let Some(ctx) = active_panel_ctx(host)
        .lock()
        .ok()
        .and_then(|g| g.clone())
    else {
        return S_OK;
    };
    if ctx.shutdown.load(Ordering::Acquire) {
        return S_OK;
    }
    let (should_enqueue, cur_kind, cur_bg_cls) = PANEL_UI_STATE.with(|cell| {
        let Ok(mut st) = cell.try_borrow_mut() else {
            return (false, None, String::new());
        };
        let props = st.props;
        let Some(t) = st.targets.get_mut(&key) else {
            return (false, None, String::new());
        };
        let cls = if let Some(ref p) = props {
            let (bg_dp, _, _, _) = panel_target_dps(t, p);
            if !bg_dp.is_null() && !t.do_iface.is_null() {
                let v = do_get_value(t.do_iface, bg_dp);
                if v.is_null() {
                    String::from("null")
                } else {
                    let s = insp_get_class_name(v);
                    com_release(v);
                    s
                }
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        t.last_sig = 0;
        let enq = if !t.reapply_pending {
            t.reapply_pending = true;
            true
        } else {
            false
        };
        (enq, Some(t.kind), cls)
    });
    if let Some(kind) = cur_kind {
        let mut log_ok = false;
        let mut cur = ctx.prop_change_log_budget.load(Ordering::Relaxed);
        while cur > 0 {
            match ctx.prop_change_log_budget.compare_exchange_weak(
                cur,
                cur - 1,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    log_ok = true;
                    break;
                }
                Err(next) => cur = next,
            }
        }
        if log_ok {
            diag_panel_log(
                host,
                &format!("PropChanged key=0x{key:X} kind={kind:?} cur_bg='{cur_bg_cls}'"),
            );
        }
    }
    if should_enqueue {
        let tid = GetCurrentThreadId();
        let ctx_c = Arc::clone(&ctx);
        if !ctx.enqueue_on_tid(tid, move || {
            PANEL_UI_STATE.with(|cell| {
                if let Ok(mut st) = cell.try_borrow_mut() {
                    if let Some(t) = st.targets.get_mut(&key) {
                        t.reapply_pending = false;
                    }
                }
            });
            if !GLOBAL_SHUTDOWN.load(Ordering::Acquire) && !ctx_c.shutdown.load(Ordering::Acquire) {
                let latest = ctx_c.snapshot();
                apply_panel_target_on_ui(&ctx_c, key, &latest);
            }
        }) {
            PANEL_UI_STATE.with(|cell| {
                if let Ok(mut st) = cell.try_borrow_mut() {
                    if let Some(t) = st.targets.get_mut(&key) {
                        t.reapply_pending = false;
                    }
                }
            });
        }
    }
    S_OK
}

#[repr(C)]
struct PanelTreeCallback {
    vtbl: *const IVisualTreeServiceCallback2Vtbl,
    refs: AtomicU32,
    ctx: Arc<PanelTapContext>,
}

static PANEL_CALLBACK_VTBL: IVisualTreeServiceCallback2Vtbl = IVisualTreeServiceCallback2Vtbl {
    base: IUnknownVtbl {
        query_interface: ptc_qi,
        add_ref: ptc_add_ref,
        release: ptc_release,
    },
    on_visual_tree_change: ptc_on_vtc,
    on_element_state_changed: ptc_on_state_changed,
};

unsafe extern "system" fn ptc_qi(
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
        ptc_add_ref(this);
        *ppv = this;
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}
unsafe extern "system" fn ptc_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const PanelTreeCallback)).refs.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "system" fn ptc_release(this: *mut c_void) -> u32 {
    let prev = (&*(this as *const PanelTreeCallback)).refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut PanelTreeCallback));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    prev - 1
}
unsafe extern "system" fn ptc_on_state_changed(
    _this: *mut c_void,
    _elem: u64,
    _state: i32,
    _value: PCWSTR,
) -> HRESULT {
    S_OK
}

unsafe fn detect_split_l2_sibling(vth: *mut c_void, start_insp: *mut c_void) -> bool {
    if vth.is_null() || start_insp.is_null() || !is_ui_element(start_insp) {
        return false;
    }
    let mut toggle_do = std::ptr::null_mut();
    let mut cur = com_qi(start_insp, &IID_IDEPENDENCY_OBJECT);
    for _ in 0..3 {
        if cur.is_null() {
            break;
        }
        if !is_ui_element(cur) {
            com_release(cur);
            break;
        }
        let parent = vth_get_parent(vth, cur);
        com_release(cur);
        if parent.is_null() {
            break;
        }
        if !is_ui_element(parent) {
            com_release(parent);
            break;
        }
        let cls = insp_get_class_name(parent);
        let name = fe_get_name(parent);
        if name == "ToggleButton" || cls.contains("ToggleButton") {
            toggle_do = parent;
            break;
        }
        cur = parent;
    }
    if toggle_do.is_null() {
        return false;
    }
    let (tw, th) = crate::fe_get_actual_size(toggle_do);
    if (10.0..=68.0).contains(&tw) && th >= 32.0 {
        com_release(toggle_do);
        return true;
    }
    let toggle_key = canonical_iunknown_key(toggle_do);
    let mut found = false;
    let mut check_container = toggle_do;
    let mut owned_container: *mut c_void = std::ptr::null_mut();
    for _hop in 0..2 {
        let parent = vth_get_parent(vth, check_container);
        if !owned_container.is_null() {
            com_release(owned_container);
            owned_container = std::ptr::null_mut();
        }
        if parent.is_null() || !is_ui_element(parent) {
            if !parent.is_null() {
                com_release(parent);
            }
            break;
        }
        let count = crate::vth_get_children_count(vth, parent).min(12);
        for idx in 0..count {
            let child = crate::vth_get_child(vth, parent, idx);
            if child.is_null() {
                continue;
            }
            let ckey = canonical_iunknown_key(child);
            if ckey != 0 && ckey != toggle_key {
                let cn = fe_get_name(child);
                let ct = insp_get_class_name(child);
                if matches!(cn.as_str(), "SplitL2Button" | "L2Button")
                    || cn.contains("SplitL2")
                    || cn.contains("Split")
                    || ct.contains("SplitL2")
                {
                    found = true;
                    com_release(child);
                    break;
                }
            }
            com_release(child);
        }
        if found {
            com_release(parent);
            break;
        }
        owned_container = parent;
        check_container = parent;
    }
    if !owned_container.is_null() {
        com_release(owned_container);
    }
    com_release(toggle_do);
    found
}

unsafe fn gather_parent_chain(
    vth: *mut c_void,
    start_insp: *mut c_void,
) -> Vec<(String, String)> {
    let mut chain = Vec::with_capacity(8);
    if vth.is_null() || start_insp.is_null() || !is_ui_element(start_insp) {
        return chain;
    }
    let mut cur = com_qi(start_insp, &IID_IDEPENDENCY_OBJECT);
    for _ in 0..12 {
        if cur.is_null() {
            break;
        }
        if !is_ui_element(cur) {
            com_release(cur);
            cur = std::ptr::null_mut();
            break;
        }
        let parent = vth_get_parent(vth, cur);
        com_release(cur);
        cur = std::ptr::null_mut();
        if parent.is_null() {
            break;
        }
        if !is_ui_element(parent) {
            com_release(parent);
            break;
        }
        let p_cls = insp_get_class_name(parent);
        let p_name = fe_get_name(parent);
        chain.push((p_cls, p_name));
        cur = parent;
    }
    if !cur.is_null() {
        com_release(cur);
    }
    chain
}

unsafe extern "system" fn ptc_on_vtc(
    this: *mut c_void,
    _relation: *const ParentChildRelation,
    element: *const VisualElement,
    mutation_type: i32,
) -> HRESULT {
    let obj = &*(this as *const PanelTreeCallback);
    let ctx = &obj.ctx;
    if ctx.shutdown.load(Ordering::Acquire) || GLOBAL_SHUTDOWN.load(Ordering::Acquire) {
        return S_OK;
    }
    ctx.inc_vtc_calls();
    if element.is_null() {
        return S_OK;
    }
    let elem = &*element;
    let _bstr_guard = crate::BstrGuard {
        file_name: elem.src_info.file_name,
        hash: elem.src_info.hash,
        elem_type: elem.element_type,
        name: elem.name,
    };
    let elem_type = borrowed_bstr_string(elem.element_type);
    let elem_name = borrowed_bstr_string(elem.name);
    let mut handle = elem.handle;

    if mutation_type == 1 {
        // Remove: clean up cached target pointer via handle map without expensive COM lookup.
        let removed = PANEL_UI_STATE.with(|cell| {
            cell.try_borrow_mut().ok().and_then(|mut st| {
                let key = st.handle_to_key.remove(&handle)?;
                let old = st.targets.remove(&key);
                Some((key, old))
            })
        });
        if let Some((key, old_opt)) = removed {
            ctx.set_surface_styled(key, false);
            if let Some(mut old) = old_opt {
                release_saved_target(&mut old);
            }
        }
        return S_OK;
    }
    if mutation_type != 0 {
        return S_OK;
    }

    if crate::diag_logging_enabled() {
        let is_notif_cal_node = elem_name.contains("Notification")
            || elem_name.contains("Calendar")
            || elem_name.contains("Header")
            || elem_name.contains("Footer")
            || elem_name.contains("Root")
            || elem_name.contains("Background")
            || elem_type.contains("ActionCenter");
        let should_log = (!elem_name.is_empty()
            || elem_type.contains("ActionCenter")
            || elem_type.contains("ControlCenter")
            || elem_type.contains("Calendar")
            || elem_type.contains("Toast")
            || elem_type.contains("Notification"))
            && {
                let budget = if is_notif_cal_node {
                    &ctx.notif_dump_budget
                } else {
                    &ctx.dump_budget
                };
                let mut ok = false;
                let mut cur = budget.load(Ordering::Relaxed);
                while cur > 0 {
                    match budget.compare_exchange_weak(
                        cur,
                        cur - 1,
                        Ordering::Relaxed,
                        Ordering::Relaxed,
                    ) {
                        Ok(_) => {
                            ok = true;
                            break;
                        }
                        Err(next) => cur = next,
                    }
                }
                ok
            };
        if should_log {
            diag_panel_log(
                ctx.host,
                &format!("VTC type='{elem_type}' name='{elem_name}' h={handle}"),
            );
        }
    }

    if !is_potential_panel_node(&elem_type, &elem_name) {
        return S_OK;
    }

    if !ensure_panel_ui_props() {
        return S_OK;
    }
    let diag = ctx.diag_ptr as *mut c_void;
    if diag.is_null() {
        return S_OK;
    }
    let d_vtbl = &**(diag as *const *const IXamlDiagnosticsVtbl);
    let mut insp: *mut c_void = std::ptr::null_mut();
    if (d_vtbl.get_iinspectable_from_handle)(diag, handle, &mut insp).is_err() || insp.is_null() {
        return S_OK;
    }
    if handle == 0 {
        handle = resolve_handle_for_inspectable(diag, insp);
    }
    // Safety: MUST verify UIElement before querying VisualTreeHelper::GetParent
    // (calling GetParent on non-UIElement resources AVs inside Windows.UI.Xaml.dll).
    if !is_ui_element(insp) {
        com_release(insp);
        return S_OK;
    }
    let key = canonical_iunknown_key(insp);
    let already_tracked = PANEL_UI_STATE.with(|c| {
        c.try_borrow()
            .is_ok_and(|st| st.targets.contains_key(&key))
    });
    if already_tracked {
        if handle != 0 {
            PANEL_UI_STATE.with(|c| {
                if let Ok(mut st) = c.try_borrow_mut() {
                    st.handle_to_key.insert(handle, key);
                }
            });
        }
        com_release(insp);
        return S_OK;
    }
    let vth = PANEL_UI_STATE.with(|c| {
        c.try_borrow().ok().map_or(std::ptr::null_mut(), |st| {
            st.props.as_ref().map_or(std::ptr::null_mut(), |p| p.vth_statics)
        })
    });
    let raw_chain = gather_parent_chain(vth, insp);
    let chain_refs: Vec<(&str, &str)> = raw_chain
        .iter()
        .map(|(t, n)| (t.as_str(), n.as_str()))
        .collect();
    let direct_parent = chain_refs.first().copied().unwrap_or(("", ""));
    let has_split_l2_sibling = elem_name == "ContentPresenter"
        && (direct_parent.1 == "ToggleButton" || direct_parent.0.contains("ToggleButton"))
        && detect_split_l2_sibling(vth, insp);
    let Some(kind) =
        classify_panel_node_with_split_hint(&elem_type, &elem_name, &chain_refs, has_split_l2_sibling)
    else {
        com_release(insp);
        return S_OK;
    };
    let do_iface = com_qi(insp, &IID_IDEPENDENCY_OBJECT);
    if do_iface.is_null() {
        com_release(insp);
        return S_OK;
    }
    ctx.register_dispatcher(do_iface);
    let is_border = elem_type.ends_with("Border");
    let is_grid = elem_type.ends_with("Grid");
    let is_panel = is_grid
        || elem_type.ends_with("StackPanel")
        || elem_type.ends_with("Panel")
        || elem_type.ends_with("Canvas");
    let is_cp = if elem_type.ends_with("ContentPresenter") {
        true
    } else {
        let cp_p = com_qi(insp, &IID_ICONTENT_PRESENTER);
        if !cp_p.is_null() {
            com_release(cp_p);
            true
        } else {
            false
        }
    };
    let is_control = if is_border || is_panel || is_cp {
        false
    } else {
        let ctrl_p = com_qi(insp, &IID_ICONTROL);
        if !ctrl_p.is_null() {
            com_release(ctrl_p);
            true
        } else {
            false
        }
    };

    let mut cb_tokens = Vec::new();
    let do2_iface = com_qi(insp, &IID_IDEPENDENCY_OBJECT2);
    let mut target = SavedPanelTarget {
        kind,
        insp,
        do_iface,
        do2_iface,
        cb_tokens: Vec::new(),
        reapply_pending: false,
        is_grid,
        is_panel,
        is_border,
        is_cp,
        is_control,
        orig_bg: PropSnapshot::default(),
        orig_border_brush: PropSnapshot::default(),
        orig_border_thickness: PropSnapshot::default(),
        orig_corner: PropSnapshot::default(),
        orig_vis: PropSnapshot::default(),
        orig_opacity: PropSnapshot::default(),
        styled: false,
        last_sig: 0,
    };
    let watch_props = matches!(
        kind,
        PanelTargetKind::NotificationRoot
            | PanelTargetKind::CalendarRoot
            | PanelTargetKind::ControlCenterRoot
            | PanelTargetKind::MediaRoot
            | PanelTargetKind::ToastSurface
            | PanelTargetKind::StandaloneToastBanner
            | PanelTargetKind::TransparentInnerPlate
    );
    if watch_props && !do2_iface.is_null() {
        let is_root = matches!(
            kind,
            PanelTargetKind::NotificationRoot
                | PanelTargetKind::CalendarRoot
                | PanelTargetKind::ControlCenterRoot
                | PanelTargetKind::MediaRoot
        );
        let dps = PANEL_UI_STATE.with(|cell| {
            cell.try_borrow().ok().and_then(|st| {
                st.props.as_ref().map(|p| {
                    let (bg_dp, bb_dp, _, cr_dp) = panel_target_dps(&target, p);
                    (bg_dp, bb_dp, cr_dp)
                })
            })
        });
        if let Some((bg_dp, bb_dp, cr_dp)) = dps {
            let vtbl = &**(do2_iface as *const *const IDependencyObject2Vtbl);
            let watch_list: &[*mut c_void] = if is_root {
                &[bg_dp, bb_dp, cr_dp]
            } else {
                &[bg_dp]
            };
            for &dp in watch_list {
                if dp.is_null() {
                    continue;
                }
                let cb = PanelPropChangedCb::create(ctx.host, key);
                let mut token = 0i64;
                if (vtbl.register_property_changed_callback)(do2_iface, dp, cb, &mut token).is_ok()
                    && token != 0
                {
                    cb_tokens.push((dp, token));
                }
                ppcb_release(cb);
            }
        }
    }
    target.cb_tokens = cb_tokens;

    let inserted = PANEL_UI_STATE.with(|cell| {
        let Ok(mut st) = cell.try_borrow_mut() else {
            return Some(target);
        };
        if let std::collections::hash_map::Entry::Vacant(e) = st.targets.entry(key) {
            e.insert(target);
            if handle != 0 {
                st.handle_to_key.insert(handle, key);
            }
            None
        } else {
            Some(target)
        }
    });
    if let Some(mut dup) = inserted {
        release_saved_target(&mut dup);
        return S_OK;
    }
    diag_panel_log(
        ctx.host,
        &format!("TARGET {kind:?} type='{elem_type}' name='{elem_name}' key=0x{key:X}"),
    );
    let cfg = ctx.snapshot();
    apply_panel_target_on_ui(ctx, key, &cfg);
    if kind == PanelTargetKind::QuickSettingsSplitRight {
        let tile_keys: Vec<usize> = PANEL_UI_STATE.with(|cell| {
            let Ok(mut st) = cell.try_borrow_mut() else {
                return Vec::new();
            };
            let mut dirty = Vec::new();
            for (&tkey, t) in st.targets.iter_mut() {
                if t.kind == PanelTargetKind::QuickSettingsTile {
                    t.last_sig = 0;
                    dirty.push(tkey);
                }
            }
            dirty
        });
        if !tile_keys.is_empty() {
            let ctx_c = Arc::clone(ctx);
            let tid = unsafe { GetCurrentThreadId() };
            let keys_for_q = tile_keys.clone();
            if !ctx.enqueue_on_tid(tid, move || {
                let latest = ctx_c.snapshot();
                for &tkey in &keys_for_q {
                    unsafe {
                        apply_panel_target_on_ui(&ctx_c, tkey, &latest);
                    }
                }
            }) {
                let latest = ctx.snapshot();
                for tkey in tile_keys {
                    apply_panel_target_on_ui(ctx, tkey, &latest);
                }
            }
        }
    }
    S_OK
}

unsafe fn release_saved_target(t: &mut SavedPanelTarget) {
    if !t.do2_iface.is_null() {
        let vtbl = &**(t.do2_iface as *const *const IDependencyObject2Vtbl);
        for (dp, token) in t.cb_tokens.drain(..) {
            if token != 0 && !dp.is_null() {
                let _ = (vtbl.unregister_property_changed_callback)(t.do2_iface, dp, token);
            }
        }
        com_release(t.do2_iface);
        t.do2_iface = std::ptr::null_mut();
    } else {
        t.cb_tokens.clear();
    }
    t.orig_bg = PropSnapshot::default();
    t.orig_border_brush = PropSnapshot::default();
    t.orig_border_thickness = PropSnapshot::default();
    t.orig_corner = PropSnapshot::default();
    t.orig_vis = PropSnapshot::default();
    t.orig_opacity = PropSnapshot::default();
    if !t.do_iface.is_null() {
        com_release(t.do_iface);
        t.do_iface = std::ptr::null_mut();
    }
    if !t.insp.is_null() {
        com_release(t.insp);
        t.insp = std::ptr::null_mut();
    }
}

fn dispatch_apply_all(ctx: &Arc<PanelTapContext>, wait_ms: u64) {
    let tids = ctx.ui_tids();
    if tids.is_empty() {
        return;
    }
    let pending = Arc::new(AtomicU32::new(tids.len() as u32));
    let done = crate::SyncEvent::new();
    let cfg = ctx.snapshot();
    for tid in tids {
        let c = Arc::clone(ctx);
        let p = Arc::clone(&pending);
        let ev_cb = done.clone();
        if !ctx.enqueue_on_tid(tid, move || {
            let keys: Vec<usize> = PANEL_UI_STATE.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .map_or_else(Vec::new, |st| st.targets.keys().copied().collect())
            });
            for k in keys {
                unsafe { apply_panel_target_on_ui(&c, k, &cfg) };
            }
            if p.fetch_sub(1, Ordering::AcqRel) == 1 {
                if let Some(ref ev) = ev_cb {
                    ev.signal();
                }
            }
        }) && pending.fetch_sub(1, Ordering::AcqRel) == 1
        {
            if let Some(ref ev) = done {
                ev.signal();
            }
        }
    }
    if let Some(ev) = done {
        ev.wait(wait_ms as u32);
    }
}

fn dispatch_cleanup_all(ctx: &Arc<PanelTapContext>) {
    let tids = ctx.ui_tids();
    if tids.is_empty() {
        return;
    }
    let pending = Arc::new(AtomicU32::new(tids.len() as u32));
    let done = crate::SyncEvent::new();
    for tid in tids {
        let c = Arc::clone(ctx);
        let p = Arc::clone(&pending);
        let ev_cb = done.clone();
        if !ctx.enqueue_on_tid(tid, move || {
            unsafe {
                let (props, collapsed, drained) = PANEL_UI_STATE.with(|cell| {
                    let Ok(mut st) = cell.try_borrow_mut() else {
                        return (None, std::ptr::null_mut(), Vec::new());
                    };
                    let props = st.props.take();
                    let collapsed = st.collapsed_vis_box;
                    st.collapsed_vis_box = std::ptr::null_mut();
                    st.handle_to_key.clear();
                    let drained: Vec<_> = st.targets.drain().collect();
                    (props, collapsed, drained)
                });
                for (k, mut t) in drained {
                    if let Some(ref pr) = props {
                        restore_saved_target(&mut t, pr);
                    }
                    c.set_surface_styled(k, false);
                    release_saved_target(&mut t);
                }
                if !collapsed.is_null() {
                    com_release(collapsed);
                }
                if let Some(pr) = props {
                    release_panel_ui_props(pr);
                }
            }
            if p.fetch_sub(1, Ordering::AcqRel) == 1 {
                if let Some(ref ev) = ev_cb {
                    ev.signal();
                }
            }
        }) && pending.fetch_sub(1, Ordering::AcqRel) == 1
        {
            if let Some(ref ev) = done {
                ev.signal();
            }
        }
    }
    if let Some(ev) = done {
        ev.wait(500);
    }
}

#[inline]
fn panels_advise_delivered_tree(advise_hr: HRESULT, vtc_calls: u32, styled: u32) -> bool {
    advise_hr.is_ok() || vtc_calls > 0 || styled > 0
}

pub(crate) fn run_panels_tap_worker(
    vts_addr: usize,
    diag_addr: usize,
    init_data: String,
    my_gen: u32,
    host: PanelHostKind,
) {
    let (active_flag, gen_atom, wake_slot) = match host {
        PanelHostKind::NotificationCenter => (
            &NOTIF_WORKER_ACTIVE,
            &NOTIF_GENERATION,
            &NOTIF_WAKE_EVENT,
        ),
        PanelHostKind::ControlCenter => (
            &CONTROL_WORKER_ACTIVE,
            &CONTROL_GENERATION,
            &CONTROL_WAKE_EVENT,
        ),
    };
    struct ActiveGuard(&'static AtomicBool);
    impl Drop for ActiveGuard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let mut acquired = false;
    for _ in 0..60 {
        if gen_atom.load(Ordering::Acquire) != my_gen || GLOBAL_SHUTDOWN.load(Ordering::Acquire) {
            unsafe {
                com_release(diag_addr as *mut c_void);
                com_release(vts_addr as *mut c_void);
            }
            return;
        }
        if active_flag
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            acquired = true;
            break;
        }
        match host {
            PanelHostKind::NotificationCenter => wake_notif_worker(),
            PanelHostKind::ControlCenter => wake_control_worker(),
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if !acquired {
        unsafe {
            com_release(diag_addr as *mut c_void);
            com_release(vts_addr as *mut c_void);
        }
        return;
    }
    let _active_guard = ActiveGuard(active_flag);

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
                diag_panel_log(host, "PanelWorker: invalid init_data");
                com_release(diag);
                com_release(vts);
                return;
            };
            let map_w = wide_z(&map_name);
            let Ok(map_handle) =
                OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(map_w.as_ptr()))
            else {
                diag_panel_log(host, &format!("PanelWorker: OpenFileMappingW('{map_name}') failed"));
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
            let shared = &*(view.Value as *const ShellPanelsTapSharedState);
            if shared.magic != PANELS_TAP_SHARED_MAGIC
                || shared.version.load(Ordering::Acquire) != PANELS_TAP_SHARED_VERSION
            {
                diag_panel_log(host, "PanelWorker: magic/version mismatch");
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
                diag_panel_log(host, &format!("PanelWorker: OpenEventW('{event_name}') failed"));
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
            wake_slot.store(shutdown_wake.0 as isize, Ordering::Release);

            let initial_cfg = PanelConfigSnapshot::from_shared(shared);
            let ctx = Arc::new(PanelTapContext {
                host,
                config: Mutex::new(initial_cfg),
                shutdown: AtomicBool::new(false),
                diag_ptr: diag as usize,
                shared_addr: AtomicIsize::new(view.Value as isize),
                styled_keys: Mutex::new(HashSet::new()),
                styled_surfaces: AtomicU32::new(0),
                last_hr: AtomicI32::new(0),
                dispatcher_queues: Mutex::new(HashMap::new()),
                core_dispatchers: Mutex::new(HashMap::new()),
                dump_budget: AtomicU32::new(240),
                notif_dump_budget: AtomicU32::new(160),
                prop_change_log_budget: AtomicU32::new(24),
                glass_log_budget: AtomicU32::new(32),
                logged_brush_mode: AtomicU32::new(0),
            });
            *active_panel_ctx(host).lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&ctx));
            OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
            let callback = Box::into_raw(Box::new(PanelTreeCallback {
                vtbl: &PANEL_CALLBACK_VTBL,
                refs: AtomicU32::new(1),
                ctx: Arc::clone(&ctx),
            }));

            let vtbl = &**(vts as *const *const IVisualTreeServiceVtbl);
            let advise_hr = (vtbl.advise_visual_tree_change)(vts, callback as *mut c_void);
            shared.diag_advise_hr.store(advise_hr.0, Ordering::Release);
            diag_panel_log(
                host,
                &format!("AdviseVisualTreeChange hr=0x{:08X}", advise_hr.0 as u32),
            );
            if advise_hr.is_err() {
                let vtc_calls = shared.vtc_calls.load(Ordering::Acquire);
                let styled = shared.styled_surfaces.load(Ordering::Acquire);
                if panels_advise_delivered_tree(advise_hr, vtc_calls, styled) {
                    diag_panel_log(
                        host,
                        &format!(
                            "AdviseVisualTreeChange partial error 0x{:08X} after tree delivery (vtc={vtc_calls} styled={styled}); staying attached",
                            advise_hr.0 as u32
                        ),
                    );
                    shared.last_hr.store(0, Ordering::Release);
                } else {
                    shared.last_hr.store(advise_hr.0, Ordering::Release);
                    shared.tap_attached.store(0, Ordering::Release);
                    ctx.shutdown.store(true, Ordering::Release);
                    let _ = (vtbl.unadvise_visual_tree_change)(vts, callback as *mut c_void);
                    dispatch_cleanup_all(&ctx);
                    ctx.shared_addr.store(0, Ordering::Release);
                    *active_panel_ctx(host).lock().unwrap_or_else(|e| e.into_inner()) = None;
                    wake_slot.store(0, Ordering::Release);
                    ptc_release(callback as *mut c_void);
                    com_release(diag);
                    com_release(vts);
                    return;
                }
            }
            shared.tap_attached.store(1, Ordering::Release);

            let mut current_rt_pid = 0u32;
            let mut runtime_proc: Option<HandleGuard> = None;
            let mut last_seq = 0u32;

            loop {
                if GLOBAL_SHUTDOWN.load(Ordering::Acquire)
                    || gen_atom.load(Ordering::Acquire) != my_gen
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
                let mut snap = PanelConfigSnapshot::from_shared(shared);
                if snap.shutdown {
                    break;
                }
                if snap.seq != last_seq {
                    snap = PanelConfigSnapshot::from_shared(shared);
                    if snap.shutdown {
                        break;
                    }
                    last_seq = snap.seq;
                    ctx.set_config(snap);
                    dispatch_apply_all(&ctx, 250);
                    shared.applied_seq.store(snap.seq, Ordering::Release);
                }
                shared.styled_surfaces.store(
                    ctx.styled_surfaces.load(Ordering::Acquire),
                    Ordering::Release,
                );
                shared
                    .last_hr
                    .store(ctx.last_hr.load(Ordering::Acquire), Ordering::Release);

                let poll_dead = runtime_proc.is_none()
                    && current_rt_pid != 0
                    && shared.enabled.load(Ordering::Acquire) != 0;
                let timeout_ms = if poll_dead { 1000 } else { INFINITE };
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
                if !rt_exited_poll && (wait == WAIT_OBJECT_0 || wait == WAIT_TIMEOUT) {
                    continue;
                }
                if rt_exited_poll || (runtime_proc.is_some() && wait.0 == WAIT_OBJECT_0.0 + 2) {
                    diag_panel_log(host, "Runtime exited -> auto-restoring panel surfaces");
                    runtime_proc = None;
                    current_rt_pid = 0;
                    shared.runtime_pid.store(0, Ordering::Release);
                    shared.enabled.store(0, Ordering::Release);
                    ctx.set_config(PanelConfigSnapshot {
                        enabled: false,
                        shutdown: false,
                        ..PanelConfigSnapshot::default()
                    });
                    dispatch_apply_all(&ctx, 500);
                    continue;
                }
                break;
            }

            ctx.shutdown.store(true, Ordering::Release);
            let _ = (vtbl.unadvise_visual_tree_change)(vts, callback as *mut c_void);
            dispatch_cleanup_all(&ctx);
            ctx.shared_addr.store(0, Ordering::Release);
            *active_panel_ctx(host).lock().unwrap_or_else(|e| e.into_inner()) = None;
            wake_slot.store(0, Ordering::Release);
            ptc_release(callback as *mut c_void);
            com_release(diag);
            com_release(vts);
            shared.styled_surfaces.store(0, Ordering::Release);
            shared.tap_attached.store(0, Ordering::Release);
            diag_panel_log(host, "PanelWorker exited cleanly");
        })();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_panels_shared_state_layout() {
        assert_eq!(std::mem::size_of::<ShellPanelsTapSharedState>(), 128);
        assert_eq!(std::mem::offset_of!(ShellPanelsTapSharedState, shutdown), 60);
        assert_eq!(PANELS_TAP_SHARED_MAGIC, 0x4C57_504E);
        assert_eq!(PANELS_TAP_SHARED_VERSION, 11);
    }

    #[test]
    fn classifies_build_26300_inner_opaque_plates() {
        let cc_chain = [
            ("Windows.UI.Xaml.Controls.Grid", "RootGrid"),
            ("ControlCenter.ControlCenterView", "ControlCenterView"),
            ("Windows.UI.Xaml.Controls.Grid", "ControlCenterRegion"),
        ];
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Border", "RootGridBorder", &cc_chain),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Grid", "L1Grid", &cc_chain),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Grid", "FooterGrid", &cc_chain),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Grid", "RootGrid", &cc_chain),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        let nc_chain = [("Windows.UI.Xaml.Controls.Grid", "NotificationCenterGrid")];
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Border", "BackgroundBorder", &nc_chain),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Grid", "HeaderGrid", &nc_chain),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        // Never transparentize MainGrid inside individual toast cards.
        let toast_chain = [
            ("ActionCenter.FlexibleToastView", "FlexibleNormalToastView"),
            ("Windows.UI.Xaml.Controls.Grid", "NotificationCenterGrid"),
        ];
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Grid", "MainGrid", &toast_chain),
            None
        );
        // Intermediate views, pages, and sections are transparentized too.
        assert_eq!(
            classify_panel_node("ControlCenter.ControlCenterPage", "", &[]),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        assert_eq!(
            classify_panel_node("ControlCenter.ControlCenterView", "ControlCenterView", &[]),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        assert_eq!(
            classify_panel_node("ActionCenter.NotificationCenterPage", "", &[]),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        assert_eq!(
            classify_panel_node("ActionCenter.NotificationCenterView", "NotificationCenterView", &[]),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        assert_eq!(
            classify_panel_node("ActionCenter.ClockCalendarView", "ClockCalendarView", &[]),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Grid", "CalendarSection", &nc_chain),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Grid", "NotificationCenterTopBanner", &nc_chain),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.StackPanel", "CalendarHeader", &nc_chain),
            Some(PanelTargetKind::TransparentInnerPlate)
        );
    }

    #[test]
    fn classifies_notification_calendar_toast_and_control_center_nodes() {
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Grid", "NotificationCenterGrid", &[]),
            Some(PanelTargetKind::NotificationRoot)
        );
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Grid", "CalendarCenterGrid", &[]),
            Some(PanelTargetKind::CalendarRoot)
        );
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Grid", "ControlCenterRegion", &[]),
            Some(PanelTargetKind::ControlCenterRoot)
        );
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Border", "ItemOpaquePlating", &[]),
            Some(PanelTargetKind::ToastSurface)
        );
        assert_eq!(
            classify_panel_node("Windows.UI.Xaml.Controls.Border", "ToastBackgroundBorder", &[]),
            Some(PanelTargetKind::StandaloneToastBanner)
        );
        assert_eq!(
            classify_panel_node("ActionCenter.FlexibleToastView", "FlexibleNormalToastView", &[]),
            Some(PanelTargetKind::StandaloneToastBanner)
        );
        assert_eq!(
            classify_panel_node(
                "Windows.UI.Xaml.Controls.Border",
                "ToastBackgroundBorder",
                &[("Windows.UI.Xaml.Controls.Grid", "NotificationCenterGrid")]
            ),
            Some(PanelTargetKind::ToastSurface)
        );
        assert_eq!(
            classify_panel_node(
                "Windows.UI.Xaml.Controls.ContentPresenter",
                "ContentPresenter",
                &[("ControlCenter.PaginatedToggleButton", "ToggleButton")]
            ),
            Some(PanelTargetKind::QuickSettingsTile)
        );
        // Sibling SplitL2Button on Wi-Fi/Bluetooth classifies left half as QuickSettingsSplitLeft.
        assert_eq!(
            classify_panel_node_with_split_hint(
                "Windows.UI.Xaml.Controls.ContentPresenter",
                "ContentPresenter",
                &[("ControlCenter.PaginatedToggleButton", "ToggleButton")],
                true
            ),
            Some(PanelTargetKind::QuickSettingsSplitLeft)
        );
        assert_eq!(
            classify_panel_node(
                "Windows.UI.Xaml.Controls.ContentPresenter",
                "ContentPresenter",
                &[
                    ("Windows.UI.Xaml.Controls.Primitives.ToggleButton", "ToggleButton"),
                    ("ControlCenter.SplitToggleButton", "WifiSplit"),
                ]
            ),
            Some(PanelTargetKind::QuickSettingsSplitLeft)
        );
        assert_eq!(
            quick_settings_tile_corners(PanelTargetKind::QuickSettingsSplitLeft, 24),
            (24, 0, 0, 24, 0)
        );
        assert_eq!(
            quick_settings_tile_corners(PanelTargetKind::QuickSettingsSplitRight, 24),
            (0, 24, 24, 0, 1)
        );
        assert_eq!(
            quick_settings_tile_corners(PanelTargetKind::QuickSettingsTile, 24),
            (24, 24, 24, 24, 1)
        );
        assert_eq!(
            classify_panel_node(
                "Windows.UI.Xaml.Controls.ContentPresenter",
                "ContentPresenter",
                &[("Windows.UI.Xaml.Controls.Button", "SplitL2Button")]
            ),
            Some(PanelTargetKind::QuickSettingsSplitRight)
        );
        assert_eq!(
            classify_panel_node(
                "Windows.UI.Xaml.Controls.Border",
                "InputSwitcherRoot",
                &[("InputSwitcher.View", "Switcher")]
            ),
            Some(PanelTargetKind::JumpListSurface)
        );
        // Inner chrome inside Quick Settings buttons/toggles/sliders must never be
        // zeroed as TransparentInnerPlate (preserves active Wi-Fi/Bluetooth visuals).
        for ctl_parent in [
            ("ControlCenter.PaginatedToggleButton", "ToggleButton"),
            ("Windows.UI.Xaml.Controls.Primitives.ToggleButton", "ToggleButton"),
            ("Windows.UI.Xaml.Controls.Button", "SplitL2Button"),
            ("Windows.UI.Xaml.Controls.Button", "Button"),
            ("Windows.UI.Xaml.Controls.Slider", "Slider"),
        ] {
            let chain = [ctl_parent, ("Windows.UI.Xaml.Controls.Grid", "ControlCenterRegion")];
            assert_eq!(
                classify_panel_node("Windows.UI.Xaml.Controls.Border", "BackgroundBorder", &chain),
                None,
                "BackgroundBorder under {ctl_parent:?}"
            );
            assert_eq!(
                classify_panel_node("Windows.UI.Xaml.Controls.Grid", "RootGrid", &chain),
                None,
                "RootGrid under {ctl_parent:?}"
            );
        }
        assert_eq!(
            classify_panel_node(
                "ActionCenter.FocusSessionControl",
                "FocusSessionControl",
                &[]
            ),
            Some(PanelTargetKind::FocusSection)
        );
        assert_eq!(
            classify_panel_node(
                "Windows.UI.Xaml.Controls.Primitives.ScrollBar",
                "VerticalScrollBar",
                &[("Windows.UI.Xaml.Controls.Grid", "NotificationCenterGrid")]
            ),
            Some(PanelTargetKind::ScrollBar)
        );
        assert_eq!(
            classify_panel_node(
                "Microsoft.UI.Xaml.Controls.PipsPager",
                "PipsPager",
                &[("Windows.UI.Xaml.Controls.Grid", "ControlCenterRegion")]
            ),
            Some(PanelTargetKind::PipsPager)
        );
    }

    #[test]
    fn panel_glass_always_liquid_and_blur_curve_monotonic() {
        let b0 = compute_panel_glass_params(PANEL_STYLE_GLASS, 0, 0, 18, 0, 0x334455, false);
        let b8 = compute_panel_glass_params(PANEL_STYLE_CLEAR, 24, 8, 18, 0, 0x334455, false);
        let b16 = compute_panel_glass_params(PANEL_STYLE_OBSIDIAN, 50, 16, 18, 0, 0x334455, false);
        let b24 = compute_panel_glass_params(PANEL_STYLE_BENTO, 75, 24, 18, 1, 0x334455, false);
        let b32 = compute_panel_glass_params(PANEL_STYLE_FRAME, 90, 32, 18, 2, 0x334455, false);
        let b40 = compute_panel_glass_params(PANEL_STYLE_ACRYLIC, 100, 40, 18, 0, 0x334455, false);

        assert_eq!(b0.blur_sigma, 0.0);
        assert!(b0.blur_sigma < b8.blur_sigma);
        assert!(b8.blur_sigma < b16.blur_sigma);
        assert!(b16.blur_sigma < b24.blur_sigma);
        assert!(b24.blur_sigma < b32.blur_sigma);
        assert!(b32.blur_sigma < b40.blur_sigma);
        assert!((b40.blur_sigma - 40.0).abs() < 0.01);

        assert!(b0.tint_alpha < 0.15);
        assert!(b40.tint_alpha >= 0.72);
        // Every style code yields pure Liquid Glass (1px rim, identical blur curve).
        assert_eq!(b32.border_thickness, 1);
        assert_eq!(b24.tile_radius, 20);
        assert_eq!(b32.tile_radius, 2);
        let g16 = compute_panel_glass_params(PANEL_STYLE_GLASS, 50, 16, 18, 0, 0x334455, false);
        assert_eq!(g16, b16);
    }
}
