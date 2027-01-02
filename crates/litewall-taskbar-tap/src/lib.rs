//! In-process Windows 11 XAML Diagnostics TAP COM helper DLL.
//!
//! Styles the native `Taskbar.TaskbarFrame` visual tree directly on `explorer.exe`'s XAML UI
//! thread with zero polling timers and near-zero idle CPU/RAM:
//! - Clear (0): transparent or user-tinted full-width/floating bar
//! - Unified (6, legacy Pill/Rail/Prism): apps + system tray merged into one centered frosted dock
//! - Tiles (5, legacy Frame/Nothing): bare Start logo + separate frosted glass tiles for Search, apps & tray
//! - Islands (2): GPU-animated split floating center taskbar capsule + right system tray island
//! - Solid (3): native dark/light solid fill when a window is maximized (optional)
//! - Shelf (4): bottom-anchored curved frosted glass stage + arched corner tray stage
//! - Notch (9): smoked OLED bottom-anchored hardware notch
//! - Hooks `IFrameworkElement::LayoutUpdated` + `Windows.UI.Composition` `Vector2KeyFrameAnimation`
//!   so dynamic capsule resize/recentering runs smoothly at display refresh rate with zero layout churn.
//! - Subclasses `Shell_TrayWnd` / `Shell_SecondaryTrayWnd` via `comctl32` to keep `SetWindowCompositionAttribute`
//!   transparent on Start Menu, app launch, minimize/maximize, and fullscreen transitions.
//! - Coalesced `IDependencyObject2::RegisterPropertyChangedCallback` guards for non-reentrant re-apply.

#![allow(non_snake_case, clippy::too_many_arguments)]

mod explorer;
mod shell_panels;
mod start_menu;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{AgileReference, Interface, GUID, HRESULT, HSTRING, PCSTR, PCWSTR};
use windows::Foundation::{EventHandler, IPropertyValue, Point, PropertyValue, TimeSpan};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource};
use windows::Graphics::IGeometrySource2D;
use windows::System::{DispatcherQueue, DispatcherQueueHandler, DispatcherQueuePriority};
use windows::UI::Color;
use windows::UI::Composition::{
    CompositionBrush, CompositionClip, CompositionEffectFactory,
    CompositionEffectFactoryLoadStatus, CompositionEffectSourceParameter, CompositionGeometricClip,
    CompositionLinearGradientBrush, CompositionMappingMode, CompositionPath,
    CompositionRoundedRectangleGeometry, CompositionSpriteShape, CompositionVisualSurface,
    Compositor, ContainerVisual, DropShadow, ICompositionBrush, ShapeVisual, SpriteVisual, Visual,
};
use windows::UI::Core::{CoreDispatcher, CoreDispatcherPriority, DispatchedHandler};
use windows_numerics::{Vector2, Vector3};
use windows::Win32::Foundation::{
    CloseHandle, E_FAIL, E_NOINTERFACE, E_POINTER, HANDLE, HMODULE, HWND, LPARAM, LRESULT, RECT,
    S_FALSE, S_OK, TRUE, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Factory, ID2D1Geometry, ID2D1PathGeometry, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL,
    D2D1_SWEEP_DIRECTION_CLOCKWISE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, PatBlt, RedrawWindow, SetWindowRgn, BLACKNESS, HDC,
    PAINTSTRUCT, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{
    DisableThreadLibraryCalls, GetModuleHandleW, GetProcAddress, LoadLibraryW,
};
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
    MEMORY_MAPPED_VIEW_ADDRESS,
};
use windows::Win32::System::SystemServices::{DLL_PROCESS_ATTACH, DLL_PROCESS_DETACH};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, GetCurrentThreadId, GetExitCodeProcess, OpenEventW,
    OpenProcess, SetEvent, WaitForMultipleObjects, WaitForSingleObject, EVENT_MODIFY_STATE,
    INFINITE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetAncestor, GetClientRect,
    GetWindowThreadProcessId, IsWindowVisible, SetWindowPos, GA_ROOT,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
};

#[link(name = "oleaut32")]
extern "system" {
    fn SysFreeString(bstr: *mut u16);
    fn SysStringLen(bstr: *const u16) -> u32;
}

pub const TAP_SHARED_MAGIC: u32 = 0x4C57_5450;
pub const TAP_SHARED_VERSION: u32 = 53;
pub const TAP_SHARED_SIZE: usize = 544;
pub const TAP_BAR_SLOTS: usize = 8;
pub const CLSID_LITEWALL_TASKBAR_TAP: GUID =
    GUID::from_u128(0x8D4599C6_018A_460B_A125_747AE3AE65CB);
const IID_IDESKTOP_WINDOW_XAML_SOURCE_NATIVE: GUID =
    GUID::from_u128(0x3CBCF1BF_2F76_4E9C_96AB_E84B37972554);

const CLASS_E_CLASSNOTAVAILABLE: HRESULT = HRESULT(0x8004_0111u32 as i32);

pub(crate) const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_C000_000000000046);
pub(crate) const IID_IINSPECTABLE: GUID = GUID::from_u128(0xAF86E2E0_B12D_4C6A_9C5A_D7AA65101E90);
const IID_ICLASS_FACTORY: GUID = GUID::from_u128(0x00000001_0000_0000_C000_000000000046);
const IID_IOBJECT_WITH_SITE: GUID = GUID::from_u128(0xFC4801A3_2BA9_11CF_A229_00AA003D7352);
pub(crate) const IID_IXAML_DIAGNOSTICS: GUID =
    GUID::from_u128(0x18C9E2B6_3F43_4116_9F2B_FF935D7770D2);
pub(crate) const IID_IVISUAL_TREE_SERVICE: GUID =
    GUID::from_u128(0xA593B11A_D17F_48BB_8F66_83910731C8A5);
pub(crate) const IID_IVISUAL_TREE_SERVICE3: GUID =
    GUID::from_u128(0x0E79C6E0_85A0_4BE8_B41A_655CF1FD19BD);
pub(crate) const IID_IVISUAL_TREE_SERVICE_CALLBACK: GUID =
    GUID::from_u128(0xAA7A8931_80E4_4FEC_8F3B_553F87B4966E);
pub(crate) const IID_IVISUAL_TREE_SERVICE_CALLBACK2: GUID =
    GUID::from_u128(0xBAD9EB88_AE77_4397_B948_5FA2DB0A19EA);

pub(crate) const IID_IDEPENDENCY_OBJECT: GUID =
    GUID::from_u128(0x5C526665_F60E_4912_AF59_5FE0680F089D);
pub(crate) const IID_IDEPENDENCY_OBJECT2: GUID =
    GUID::from_u128(0x29FED85D_3D22_43A1_ADD0_17027C08B212);
pub(crate) const IID_IDEPENDENCY_PROPERTY_CHANGED_CALLBACK: GUID =
    GUID::from_u128(0x45883D16_27BF_4BC1_AC26_94C1601F3A49);
pub(crate) const IID_IDEPENDENCY_PROPERTY_STATICS: GUID =
    GUID::from_u128(0x49E5F28F_8259_4D5C_AAE0_83D56DBB68D9);
pub(crate) const IID_IUI_ELEMENT_STATICS: GUID =
    GUID::from_u128(0x58D3573B_F52C_45BE_988B_A5869564873C);
pub(crate) const IID_IFRAMEWORK_ELEMENT: GUID =
    GUID::from_u128(0xA391D09B_4A99_4B7C_9D8D_6FA5D01F6FBF);
// Verified against Windows SDK 10.0.26100.0 windows.ui.xaml.h:13061 (slot 6 = get, slot 7 = put).
pub(crate) const IID_IFRAMEWORK_ELEMENT2: GUID =
    GUID::from_u128(0xF19104BE_422A_4904_A52F_EE72010429E5);
pub(crate) const IID_IFRAMEWORK_ELEMENT_STATICS: GUID =
    GUID::from_u128(0x48383032_FBEB_4F8A_AED2_EE21FB27A57B);
const IID_ISHAPE_STATICS: GUID = GUID::from_u128(0x1D7B4C55_9DF3_48DC_9194_9D306FAA6089);
const IID_IRECTANGLE_STATICS: GUID = GUID::from_u128(0x9F25AA53_BB3A_4C3C_89DB_6FBC0D1FA0CC);
const IID_IXAML_READER_STATICS: GUID = GUID::from_u128(0x9891C6BD_534F_4955_B85A_8A8DC0DCA602);
pub(crate) const IID_IVISUAL_TREE_HELPER_STATICS: GUID =
    GUID::from_u128(0xE75758C4_D25D_4B1D_971F_596F17F12BAA);
pub(crate) const IID_IPANEL_STATICS: GUID =
    GUID::from_u128(0xF23D6B5D_8330_47A6_A046_25F509B25232);
pub(crate) const IID_IGRID_STATICS2: GUID =
    GUID::from_u128(0x2D666658_58B6_4A1B_841B_875BA93B5D6A);
pub(crate) const IID_ISTACK_PANEL_STATICS2: GUID =
    GUID::from_u128(0xD97E6257_080D_412E_A91A_CE6E5D02AAD3);
pub(crate) const IID_IBORDER_STATICS: GUID =
    GUID::from_u128(0xB81D1639_E911_4FD7_A4C4_B9C7F008B7FC);
pub(crate) const IID_ICONTROL_STATICS: GUID =
    GUID::from_u128(0x473B305B_877D_4C35_8FCA_46A05F96607A);
const IID_IUI_ELEMENT: GUID = GUID::from_u128(0x676D0BE9_B65C_41C6_BA40_58CF87F201C1);
const IID_IUI_ELEMENT10: GUID = GUID::from_u128(0xD531C629_AD2C_5F6B_ADCF_FB87287D18D7);
const IID_IGENERAL_TRANSFORM: GUID =
    GUID::from_u128(0xA06798B7_A2EC_415F_ADE2_EADE9333F2C7);
const IID_IELEMENT_COMPOSITION_PREVIEW_STATICS: GUID =
    GUID::from_u128(0x08C92B38_EC99_4C55_BC85_A1C180B27646);
const IID_IELEMENT_COMPOSITION_PREVIEW_STATICS2: GUID =
    GUID::from_u128(0x24148FBB_23D6_4F37_BA0C_0733E799722D);
const IID_ILAYOUT_INFORMATION_STATICS: GUID =
    GUID::from_u128(0xCF06CF99_58E9_4682_8326_50CAAB65ED7C);
const IID_IXAML_COMPOSITION_BRUSH_BASE_FACTORY: GUID =
    GUID::from_u128(0x394F0823_2451_4ED8_BD24_488149B3428D);
const IID_IXAML_COMPOSITION_BRUSH_BASE_PROTECTED: GUID =
    GUID::from_u128(0x1513F3D8_0457_4E1C_AD77_11C1D9879743);
const IID_IXAML_COMPOSITION_BRUSH_BASE_OVERRIDES: GUID =
    GUID::from_u128(0xD19127F1_38B4_4EA1_8F33_849629A4C9C1);
const IID_IGRAPHICS_EFFECT_D2D1_INTEROP: GUID =
    GUID::from_u128(0x2FC57384_A068_44D7_A331_30982FCF7177);

const CLSID_D2D1_GAUSSIAN_BLUR: GUID = GUID::from_u128(0x1FEB6D69_2FE6_4AC9_8C58_1D7F93E7A6A5);
const CLSID_D2D1_COLOR_MATRIX: GUID = GUID::from_u128(0x921F03D6_641C_47DF_852D_B4BB6153AE11);
const CLSID_D2D1_SATURATION: GUID = GUID::from_u128(0x5CB2D9CF_327D_459F_A0CE_40C0B2086BF7);
const CLSID_D2D1_FLOOD: GUID = GUID::from_u128(0x61C23C20_AE69_4D8E_94CF_50078DF638F2);
const CLSID_D2D1_COMPOSITE: GUID = GUID::from_u128(0x48FC9F51_F6AC_48F1_8B58_3B28AC46F76D);
const E_INVALIDARG: HRESULT = HRESULT(0x8007_0057u32 as i32);

pub const TAP_MODE_CLEAR: u32 = 0;
pub const TAP_MODE_PILL: u32 = 1;
pub const TAP_MODE_ISLANDS: u32 = 2;
pub const TAP_MODE_SOLID: u32 = 3;
pub const TAP_MODE_SHELF: u32 = 4;
pub const TAP_MODE_TILES: u32 = 5;
pub const TAP_MODE_PRISM: u32 = 5;
pub const TAP_MODE_DOCK: u32 = 6;
pub const TAP_MODE_RAIL: u32 = 7;
pub const TAP_MODE_FRAME: u32 = 8;
pub const TAP_MODE_NOTCH: u32 = 9;

#[inline]
fn resolve_effective_mode(mode: u32) -> u32 {
    match mode {
        TAP_MODE_PRISM | TAP_MODE_FRAME => TAP_MODE_TILES,
        TAP_MODE_PILL | TAP_MODE_RAIL => TAP_MODE_DOCK,
        other => other,
    }
}

#[repr(C)]
pub struct TapBarMetricsSlot {
    pub valid: AtomicU32,
    pub bar_w_dip_x10: AtomicU32,
    pub content_left_dip_x10: AtomicU32,
    pub content_right_dip_x10: AtomicU32,
    pub left_widget_right_dip_x10: AtomicU32,
    pub tray_left_dip_x10: AtomicU32,
    pub hwnd_lo: AtomicU32,
    pub hwnd_hi: AtomicU32,
    pub bg_key_lo: AtomicU32,
    pub bg_key_hi: AtomicU32,
    pub tray_right_dip_x10: AtomicU32,
    pub _pad: [u32; 1],
}
const _: () = assert!(std::mem::size_of::<TapBarMetricsSlot>() == 48);

#[repr(C)]
pub struct TapSharedState {
    pub magic: u32,
    pub version: AtomicU32,
    pub seq: AtomicU32,
    pub enabled: AtomicU32,
    pub mode: AtomicU32,
    pub tint_argb: AtomicU32,
    pub blur_amount_x10: AtomicU32,
    pub floating: AtomicU32,
    pub corner_radius: AtomicU32,
    pub hide_border: AtomicU32,
    pub shutdown: AtomicU32,
    pub tap_attached: AtomicU32,
    pub styled_bars: AtomicU32,
    pub brush_mode_used: AtomicU32,
    pub last_hr: AtomicI32,
    pub runtime_pid: AtomicU32,
    pub margin_x: AtomicU32,
    pub margin_y: AtomicU32,
    pub applied_seq: AtomicU32,
    pub vtc_calls: AtomicU32,
    pub vtc_frames: AtomicU32,
    pub vtc_bg_names: AtomicU32,
    pub vtc_apply_ok: AtomicU32,
    pub diag_advise_hr: AtomicI32,
    pub paused_for_fullscreen: AtomicU32,
    pub metrics_seq: AtomicU32,
    pub bar_count: AtomicU32,
    pub rim_intensity: AtomicU32,
    pub adaptive_frost: AtomicU32,
    pub compact_height: AtomicU32,
    pub adaptive_tint_rgb: AtomicU32,
    pub wallpaper_is_light: AtomicU32,
    pub bars: [TapBarMetricsSlot; TAP_BAR_SLOTS],
    pub smooth_hud_left_w_x10: AtomicU32,
    pub smooth_hud_right_w_x10: AtomicU32,
    pub flyout_glass_packed: AtomicU32,
    pub tweaks_packed: AtomicU32,
    pub tweaks_extra: AtomicU32,
    pub _tweaks_pad: [u32; 3],
}

const _: () = assert!(std::mem::size_of::<TapSharedState>() == TAP_SHARED_SIZE);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TapTweaks {
    pub dock_animation: bool,
    pub dock_max_scale_pct: u32,
    pub height_px: u32,
    pub icon_scale_pct: u32,
    pub tray_hide_flags: u32,
    pub tray_icon_spacing: u32,
    pub overflow_grid_cols: u32,
}

pub(crate) fn unpack_tap_tweaks(packed: u32, extra: u32) -> TapTweaks {
    let raw_ms = (packed >> 3) & 0xFF;
    let raw_is = (packed >> 19) & 0xFF;
    let raw_h = (packed >> 11) & 0xFF;
    let raw_cols = (extra >> 8) & 0xFF;
    TapTweaks {
        dock_animation: ((packed >> 2) & 1) != 0,
        dock_max_scale_pct: if raw_ms == 0 { 130 } else { raw_ms.clamp(110, 155) },
        height_px: if raw_h == 0 { 0 } else { raw_h.clamp(36, 68) },
        icon_scale_pct: if raw_is == 0 { 100 } else { raw_is.clamp(75, 140) },
        tray_hide_flags: (packed >> 27) & 0x1F,
        tray_icon_spacing: (extra & 0xFF).min(16),
        overflow_grid_cols: if raw_cols == 0 { 0 } else { raw_cols.clamp(3, 8) },
    }
}

#[cfg(test)]
pub(crate) fn pack_tap_tweaks(t: TapTweaks) -> (u32, u32) {
    let packed = (u32::from(t.dock_animation) << 2)
        | ((t.dock_max_scale_pct.clamp(110, 155) & 0xFF) << 3)
        | ((if t.height_px == 0 { 0 } else { t.height_px.clamp(36, 68) } & 0xFF) << 11)
        | ((t.icon_scale_pct.clamp(75, 140) & 0xFF) << 19)
        | ((t.tray_hide_flags & 0x1F) << 27);
    let extra = (t.tray_icon_spacing.min(16) & 0xFF)
        | ((if t.overflow_grid_cols == 0 { 0 } else { t.overflow_grid_cols.clamp(3, 8) } & 0xFF) << 8);
    (packed, extra)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FlyoutGlassConfig {
    pub enabled: bool,
    pub opacity: u32,
    pub blur_amount: u32,
    pub corner_radius: u32,
    pub style: u32,
}

#[cfg(test)]
pub(crate) fn pack_flyout_glass(cfg: FlyoutGlassConfig) -> u32 {
    u32::from(cfg.enabled)
        | ((cfg.opacity.min(100) & 0x7F) << 1)
        | ((cfg.blur_amount.min(40) & 0x3F) << 8)
        | ((cfg.corner_radius.min(28) & 0x1F) << 14)
        | ((cfg.style & 0x07) << 19)
}

pub(crate) fn unpack_flyout_glass(packed: u32) -> FlyoutGlassConfig {
    FlyoutGlassConfig {
        enabled: (packed & 1) != 0,
        opacity: ((packed >> 1) & 0x7F).min(100),
        blur_amount: ((packed >> 8) & 0x3F).min(40),
        corner_radius: ((packed >> 14) & 0x1F).min(28),
        style: (packed >> 19) & 0x07,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct FlyoutGlassParams {
    blur_sigma: f32,
    saturation: f32,
    tint_rgb: u32,
    tint_alpha: f32,
    acrylic_tint_op: f64,
    acrylic_lum_op: f64,
    fallback_argb: u32,
    corner_radius: u32,
    rim_top: u32,
    rim_upper: u32,
    rim_lower: u32,
    rim_bot: u32,
}

fn compute_flyout_glass_params(cfg: &TapConfigSnapshot) -> FlyoutGlassParams {
    let fg = unpack_flyout_glass(cfg.flyout_glass_packed);
    let op = (fg.opacity.min(100) as f32) / 100.0;
    let u = (fg.blur_amount.min(40) as f32) / 40.0;
    let blur_sigma = if fg.blur_amount == 0 {
        0.0
    } else {
        (u * u * 24.0 + u * 4.0).clamp(0.5, 28.0)
    };
    let saturation = 1.15 + 0.38 * u;
    let tint_rgb = smooth_obsidian_tint(cfg.adaptive_tint_rgb, cfg.adaptive_frost);
    let light_boost = if cfg.wallpaper_is_light { 0.06 } else { 0.0 };
    let tint_alpha = (0.10 + op * 0.28 + light_boost).clamp(0.10, 0.44);
    let fallback_argb = glass_fallback_argb(tint_rgb, f64::from(op) * 0.42 + 0.14, 0x22);
    let corner_radius = fg.corner_radius.clamp(8, 12);
    FlyoutGlassParams {
        blur_sigma,
        saturation,
        tint_rgb,
        tint_alpha,
        acrylic_tint_op: (0.16 + f64::from(op) * 0.24).clamp(0.16, 0.42),
        acrylic_lum_op: (0.22 + f64::from(op) * 0.28 + f64::from(u) * 0.10).clamp(0.22, 0.60),
        fallback_argb,
        corner_radius,
        rim_top: 0x52FF_FFFF,
        rim_upper: 0x1EFF_FFFF,
        rim_lower: 0x10FF_FFFF,
        rim_bot: 0x2AFF_FFFF,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct TapConfigSnapshot {
    seq: u32,
    enabled: bool,
    mode: u32,
    tint_argb: u32,
    blur_amount_x10: u32,
    floating: bool,
    corner_radius: u32,
    hide_border: bool,
    margin_x: u32,
    margin_y: u32,
    rim_intensity: u32,
    adaptive_frost: bool,
    compact_height: bool,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
    paused_for_fullscreen: bool,
    shutdown: bool,
    smooth_hud_left_w_x10: u32,
    smooth_hud_right_w_x10: u32,
    flyout_glass_packed: u32,
    tweaks_packed: u32,
    tweaks_extra: u32,
}

impl TapConfigSnapshot {
    fn flyout_enabled(&self) -> bool {
        (self.flyout_glass_packed & 1) != 0
    }

    fn tweaks(&self) -> TapTweaks {
        unpack_tap_tweaks(self.tweaks_packed, self.tweaks_extra)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct TargetApplySig {
    active: bool,
    mode: u32,
    tint_argb: u32,
    blur_amount_x10: u32,
    floating: bool,
    corner_radius: u32,
    hide_border: bool,
    margin_x: u32,
    margin_y: u32,
    rim_intensity: u32,
    adaptive_frost: bool,
    compact_height: bool,
    adaptive_tint_rgb: u32,
    wallpaper_is_light: bool,
    smooth_hud_left_w_x10: u32,
    smooth_hud_right_w_x10: u32,
    flyout_glass_packed: u32,
    tweaks_packed: u32,
    tweaks_extra: u32,
}

impl TargetApplySig {
    fn from_cfg(active: bool, cfg: &TapConfigSnapshot) -> Self {
        Self {
            active,
            mode: cfg.mode,
            tint_argb: cfg.tint_argb,
            blur_amount_x10: cfg.blur_amount_x10,
            floating: cfg.floating,
            corner_radius: cfg.corner_radius,
            hide_border: cfg.hide_border,
            margin_x: cfg.margin_x,
            margin_y: cfg.margin_y,
            rim_intensity: cfg.rim_intensity,
            adaptive_frost: cfg.adaptive_frost,
            compact_height: cfg.compact_height,
            adaptive_tint_rgb: cfg.adaptive_tint_rgb,
            wallpaper_is_light: cfg.wallpaper_is_light,
            smooth_hud_left_w_x10: cfg.smooth_hud_left_w_x10,
            smooth_hud_right_w_x10: cfg.smooth_hud_right_w_x10,
            flyout_glass_packed: cfg.flyout_glass_packed,
            tweaks_packed: cfg.tweaks_packed,
            tweaks_extra: cfg.tweaks_extra,
        }
    }
}

impl TapConfigSnapshot {
    fn from_shared(s: &TapSharedState) -> Self {
        Self {
            seq: s.seq.load(Ordering::Acquire),
            enabled: s.enabled.load(Ordering::Acquire) != 0,
            mode: s.mode.load(Ordering::Acquire),
            tint_argb: s.tint_argb.load(Ordering::Acquire),
            blur_amount_x10: s.blur_amount_x10.load(Ordering::Acquire),
            floating: s.floating.load(Ordering::Acquire) != 0,
            corner_radius: s.corner_radius.load(Ordering::Acquire).min(24),
            hide_border: s.hide_border.load(Ordering::Acquire) != 0,
            margin_x: s.margin_x.load(Ordering::Acquire).min(120),
            margin_y: s.margin_y.load(Ordering::Acquire).min(12),
            rim_intensity: s.rim_intensity.load(Ordering::Acquire).min(100),
            adaptive_frost: s.adaptive_frost.load(Ordering::Acquire) != 0,
            compact_height: s.compact_height.load(Ordering::Acquire) != 0,
            adaptive_tint_rgb: s.adaptive_tint_rgb.load(Ordering::Acquire) & 0x00FF_FFFF,
            wallpaper_is_light: s.wallpaper_is_light.load(Ordering::Acquire) != 0,
            paused_for_fullscreen: s.paused_for_fullscreen.load(Ordering::Acquire) != 0,
            shutdown: s.shutdown.load(Ordering::Acquire) != 0,
            smooth_hud_left_w_x10: s.smooth_hud_left_w_x10.load(Ordering::Acquire),
            smooth_hud_right_w_x10: s.smooth_hud_right_w_x10.load(Ordering::Acquire),
            flyout_glass_packed: s.flyout_glass_packed.load(Ordering::Acquire),
            tweaks_packed: s.tweaks_packed.load(Ordering::Acquire),
            tweaks_extra: s.tweaks_extra.load(Ordering::Acquire),
        }
    }
}

#[repr(C)]
pub(crate) struct ParentChildRelation {
    pub(crate) parent: u64,
    pub(crate) child: u64,
    pub(crate) child_index: u32,
}
const _: () = assert!(std::mem::size_of::<ParentChildRelation>() == 24);

#[repr(C)]
pub(crate) struct SourceInfo {
    pub(crate) file_name: *mut u16,
    pub(crate) line_number: u32,
    pub(crate) column_number: u32,
    pub(crate) char_position: u32,
    pub(crate) hash: *mut u16,
}
const _: () = assert!(std::mem::size_of::<SourceInfo>() == 32);

#[repr(C)]
pub(crate) struct VisualElement {
    pub(crate) handle: u64,
    pub(crate) src_info: SourceInfo,
    pub(crate) element_type: *mut u16,
    pub(crate) name: *mut u16,
    pub(crate) num_children: u32,
}
const _: () = assert!(std::mem::size_of::<VisualElement>() == 64);

// ---------- Bounded Diagnostic Logger ----------

const DIAG_MAX_BYTES: usize = 256 * 1024;

#[derive(Default)]
struct DiagLogState {
    path: Option<PathBuf>,
    file_name: Option<String>,
    bytes_written: usize,
    generic_logged: u32,
}

fn diag_log_state() -> &'static Mutex<DiagLogState> {
    static STATE: OnceLock<Mutex<DiagLogState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(DiagLogState::default()))
}

fn diag_log_path_for(file_name: &str) -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let dir = PathBuf::from(local).join("LiteWallpaper");
        let _ = std::fs::create_dir_all(&dir);
        return dir.join(file_name);
    }
    std::env::temp_dir().join(format!("litewall-{file_name}"))
}

fn diag_log_path() -> PathBuf {
    diag_log_path_for("tap-diag.log")
}

pub(crate) fn diag_logging_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var_os("LITEWALLPAPER_TAP_DIAG")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
    })
}

pub(crate) fn diag_log_reset_file(file_name: &str, banner: &str) {
    if !diag_logging_enabled() {
        return;
    }
    let Ok(mut st) = diag_log_state().lock() else {
        return;
    };
    let path = diag_log_path_for(file_name);
    st.file_name = Some(file_name.to_string());
    st.bytes_written = 0;
    st.generic_logged = 0;
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&path)
    {
        let pid = unsafe { GetCurrentProcessId() };
        let tid = unsafe { GetCurrentThreadId() };
        let line = format!("[{pid}:{tid}] {banner}\n");
        if f.write_all(line.as_bytes()).is_ok() {
            st.bytes_written = line.len();
        }
    }
    st.path = Some(path);
}

fn diag_log_reset() {
    diag_log_reset_file(
        "tap-diag.log",
        &format!("=== LiteWallpaper.TaskbarTap v{TAP_SHARED_VERSION} attached ==="),
    );
}

pub(crate) fn diag_log(msg: &str) {
    if !diag_logging_enabled() {
        return;
    }
    let Ok(mut st) = diag_log_state().lock() else {
        return;
    };
    if st.bytes_written >= DIAG_MAX_BYTES {
        return;
    }
    let path = st.path.get_or_insert_with(diag_log_path).clone();
    let pid = unsafe { GetCurrentProcessId() };
    let tid = unsafe { GetCurrentThreadId() };
    let line = format!("[{pid}:{tid}] {msg}\n");
    if st.bytes_written + line.len() > DIAG_MAX_BYTES {
        return;
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        if f.write_all(line.as_bytes()).is_ok() {
            st.bytes_written += line.len();
        }
    }
}

pub(crate) fn diag_generic_budget() -> bool {
    let Ok(mut st) = diag_log_state().lock() else {
        return false;
    };
    if st.generic_logged < 80 {
        st.generic_logged += 1;
        true
    } else {
        false
    }
}

fn diag_should_log_vtc(elem_type: &str, elem_name: &str) -> bool {
    let t_low = elem_type.to_ascii_lowercase();
    let n_low = elem_name.to_ascii_lowercase();
    if t_low.contains("taskbar")
        || t_low.contains("desktopwindowxamlsource")
        || t_low.contains("scroll")
        || t_low.contains("overflow")
        || t_low.contains("inputswitch")
        || t_low.contains("languageswitch")
        || n_low.contains("taskbar")
        || n_low.contains("background")
        || n_low.contains("flyout")
        || n_low.contains("overflow")
        || matches!(
            n_low.as_str(),
            "flatcontent"
                | "overlaypanel"
                | "headerpanel"
                | "footer"
                | "contentrootgrid"
                | "tailocclusiongrid"
                | "overlaygrid"
        )
    {
        return true;
    }
    diag_generic_budget()
}

// ---------- COM Vtable Layouts ----------

#[repr(C)]
pub(crate) struct IUnknownVtbl {
    pub(crate) query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    pub(crate) add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    pub(crate) release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
pub(crate) struct IInspectableVtbl {
    pub(crate) base: IUnknownVtbl,
    pub(crate) get_iids: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut GUID) -> HRESULT,
    pub(crate) get_runtime_class_name:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub(crate) get_trust_level: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

#[repr(C)]
struct IXamlCompositionBrushBaseOverridesVtbl {
    base: IInspectableVtbl,
    on_connected: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    on_disconnected: unsafe extern "system" fn(*mut c_void) -> HRESULT,
}

#[repr(C)]
pub(crate) struct IXamlDiagnosticsVtbl {
    pub(crate) base: IUnknownVtbl,
    pub(crate) get_dispatcher: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub(crate) get_ui_layer: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub(crate) get_application: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub(crate) get_iinspectable_from_handle:
        unsafe extern "system" fn(*mut c_void, u64, *mut *mut c_void) -> HRESULT,
    pub(crate) get_handle_from_iinspectable:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut u64) -> HRESULT,
    pub(crate) hit_test: unsafe extern "system" fn(
        *mut c_void,
        windows::Win32::Foundation::RECT,
        *mut u32,
        *mut *mut u64,
    ) -> HRESULT,
    pub(crate) register_instance:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut u64) -> HRESULT,
    pub(crate) get_initialization_data:
        unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
}

#[repr(C)]
pub(crate) struct IVisualTreeServiceVtbl {
    pub(crate) base: IUnknownVtbl,
    pub(crate) advise_visual_tree_change:
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub(crate) unadvise_visual_tree_change:
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IClassFactoryVtbl {
    base: IUnknownVtbl,
    create_instance:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    lock_server: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
}

#[repr(C)]
struct IObjectWithSiteVtbl {
    base: IUnknownVtbl,
    set_site: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    get_site: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
pub(crate) struct IVisualTreeServiceCallback2Vtbl {
    pub(crate) base: IUnknownVtbl,
    pub(crate) on_visual_tree_change: unsafe extern "system" fn(
        *mut c_void,
        *const ParentChildRelation,
        *const VisualElement,
        i32,
    ) -> HRESULT,
    pub(crate) on_element_state_changed:
        unsafe extern "system" fn(*mut c_void, u64, i32, PCWSTR) -> HRESULT,
}

#[repr(C)]
pub(crate) struct IDependencyObjectVtbl {
    pub(crate) base: IInspectableVtbl,
    pub(crate) get_value:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    pub(crate) set_value: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
    pub(crate) clear_value: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub(crate) read_local_value:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    pub(crate) get_animation_base_value:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    pub(crate) get_dispatcher: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
pub(crate) struct IDependencyObject2Vtbl {
    pub(crate) base: IInspectableVtbl,
    pub(crate) register_property_changed_callback:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, *mut i64) -> HRESULT,
    pub(crate) unregister_property_changed_callback:
        unsafe extern "system" fn(*mut c_void, *mut c_void, i64) -> HRESULT,
}

#[repr(C)]
pub(crate) struct IDependencyPropertyChangedCallbackVtbl {
    pub(crate) base: IUnknownVtbl,
    pub(crate) invoke: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
}

// ---------- Global Synchronization & Context ----------

pub(crate) static OBJECT_COUNT: AtomicU32 = AtomicU32::new(0);
pub(crate) static GLOBAL_SHUTDOWN: AtomicBool = AtomicBool::new(false);
static SWCA_REPIN_PENDING: AtomicBool = AtomicBool::new(false);
static TASKBAR_WORKER_ACTIVE: AtomicBool = AtomicBool::new(false);
static TASKBAR_GENERATION: AtomicU32 = AtomicU32::new(0);
static ACTIVE_WAKE_EVENT: AtomicIsize = AtomicIsize::new(0);

fn next_taskbar_generation() -> u32 {
    loop {
        let g = TASKBAR_GENERATION.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        if g != 0 {
            return g;
        }
    }
}

fn wake_active_worker() {
    let raw = ACTIVE_WAKE_EVENT.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = SetEvent(HANDLE(raw as *mut c_void));
        }
    }
}

struct TapContext {
    diag_ptr: usize,
    shared_addr: AtomicUsize,
    geom_wake_ptr: AtomicIsize,
    island_geom_dirty: AtomicBool,
    island_settle_dirty: AtomicBool,
    config: Mutex<TapConfigSnapshot>,
    registry: Arc<Mutex<TreeRegistry>>,
    dispatcher_queues: Mutex<HashMap<u32, AgileReference<DispatcherQueue>>>,
    core_dispatchers: Mutex<HashMap<u32, AgileReference<CoreDispatcher>>>,
    active_bg_fills: Mutex<HashSet<usize>>,
    styled_bars: AtomicU32,
    brush_mode_used: AtomicU32,
    last_hr: AtomicI32,
    shutdown: AtomicBool,
    smooth_tray_caps: Mutex<HashSet<isize>>,
}

impl TapContext {
    fn snapshot(&self) -> TapConfigSnapshot {
        *self.config.lock().unwrap()
    }

    fn set_config(&self, cfg: TapConfigSnapshot) {
        *self.config.lock().unwrap() = cfg;
    }

    fn request_island_geom_refresh(&self) {
        if !self.shutdown.load(Ordering::Acquire)
            && !self.island_geom_dirty.swap(true, Ordering::AcqRel)
        {
            let ev = self.geom_wake_ptr.load(Ordering::Acquire);
            if ev != 0 {
                unsafe {
                    let _ = SetEvent(HANDLE(ev as *mut c_void));
                }
            }
        }
    }

    fn request_island_settle(&self) {
        if !self.shutdown.load(Ordering::Acquire)
            && !self.island_settle_dirty.swap(true, Ordering::AcqRel)
        {
            let ev = self.geom_wake_ptr.load(Ordering::Acquire);
            if ev != 0 {
                unsafe {
                    let _ = SetEvent(HANDLE(ev as *mut c_void));
                }
            }
        }
    }

    fn shared(&self) -> Option<&TapSharedState> {
        let addr = self.shared_addr.load(Ordering::Acquire);
        if addr == 0 {
            None
        } else {
            Some(unsafe { &*(addr as *const TapSharedState) })
        }
    }

    fn inc_vtc_calls(&self) {
        if let Some(s) = self.shared() {
            s.vtc_calls.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn inc_vtc_frames(&self) {
        if let Some(s) = self.shared() {
            s.vtc_frames.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn inc_vtc_bg_names(&self) {
        if let Some(s) = self.shared() {
            s.vtc_bg_names.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn inc_vtc_apply_ok(&self) {
        if let Some(s) = self.shared() {
            s.vtc_apply_ok.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn set_bg_fill_present(&self, key: usize, present: bool) -> u32 {
        let count = {
            let mut set = self.active_bg_fills.lock().unwrap();
            if present {
                set.insert(key);
            } else {
                set.remove(&key);
            }
            set.len() as u32
        };
        self.styled_bars.store(count, Ordering::Release);
        if let Some(s) = self.shared() {
            s.styled_bars.store(count, Ordering::Release);
        }
        count
    }

    fn register_current_ui_dispatcher(&self, do_iface: *mut c_void) {
        let tid = unsafe { GetCurrentThreadId() };
        let has_dq = self
            .dispatcher_queues
            .lock()
            .unwrap()
            .contains_key(&tid);
        if !has_dq {
            if let Ok(dq) = DispatcherQueue::GetForCurrentThread() {
                if let Ok(agile) = AgileReference::new(&dq) {
                    self.dispatcher_queues.lock().unwrap().insert(tid, agile);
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

fn active_context() -> &'static Mutex<Option<Arc<TapContext>>> {
    static CTX: OnceLock<Mutex<Option<Arc<TapContext>>>> = OnceLock::new();
    CTX.get_or_init(|| Mutex::new(None))
}

// ---------- Tree Filtering ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TargetKind {
    BgFill,
    BgStroke,
    TaskbarFrame,
    RootGrid,
    SystemTrayGrid,
    TrayTile,
    TrayInnerBg,
    TaskButtonBg,
    SearchPillBg,
    SearchInnerBg,
    RunningIndicator,
    OverflowFlyoutBorder,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum InputSwitcherNodeKind {
    OuterCard,
    InnerPlate,
}

fn is_input_switcher_tag(elem_type: &str, elem_name: &str) -> bool {
    let t = elem_type.to_ascii_lowercase();
    let n = elem_name.to_ascii_lowercase();
    t.contains("inputswitcher")
        || t.contains("languageswitcher")
        || t.contains("inputswitch.")
        || n.contains("inputswitcher")
        || n.contains("languageswitcher")
        || n.contains("inputswitch")
}

fn is_in_input_switcher_tree(
    elem_type: &str,
    elem_name: &str,
    ancestors: &[(String, String)],
) -> bool {
    is_input_switcher_tag(elem_type, elem_name)
        || ancestors
            .iter()
            .any(|(at, an)| is_input_switcher_tag(at, an))
}

fn classify_input_switcher_node(
    elem_type: &str,
    elem_name: &str,
    ancestors: &[(&str, &str)],
) -> Option<InputSwitcherNodeKind> {
    let in_switcher = is_input_switcher_tag(elem_type, elem_name)
        || ancestors
            .iter()
            .any(|&(at, an)| is_input_switcher_tag(at, an));
    if !in_switcher {
        return None;
    }
    let is_border_or_grid = elem_type.ends_with("Border") || elem_type.ends_with("Grid");
    let is_panel_like = is_border_or_grid
        || elem_type.ends_with("StackPanel")
        || elem_type.ends_with("Panel");
    if elem_type.ends_with("Grid")
        && ancestors.len() >= 3
        && ancestors[0].0.ends_with("ContentPresenter")
        && ancestors[1].0.ends_with("ContentControl")
        && is_input_switcher_tag(ancestors[2].0, ancestors[2].1)
    {
        return Some(InputSwitcherNodeKind::OuterCard);
    }
    if is_border_or_grid
        && ancestors.len() >= 4
        && ancestors[0].0.ends_with("Grid")
        && ancestors[1].0.ends_with("ContentPresenter")
        && ancestors[2].0.ends_with("ContentControl")
        && is_input_switcher_tag(ancestors[3].0, ancestors[3].1)
    {
        return Some(InputSwitcherNodeKind::InnerPlate);
    }
    match elem_name {
        "FlatContent" if is_border_or_grid => Some(InputSwitcherNodeKind::OuterCard),
        "ContentRootGrid"
            if is_border_or_grid
                && ancestors.iter().any(|&(at, an)| {
                    at.contains("FloatingContentControl") || an.contains("FloatingContentControl")
                }) =>
        {
            Some(InputSwitcherNodeKind::OuterCard)
        }
        "InputSwitcherPopupBorder" if elem_type.ends_with("Border") => {
            Some(InputSwitcherNodeKind::OuterCard)
        }
        "OverlayPanel" | "HeaderPanel" | "Footer" | "TailOcclusionGrid" if is_panel_like => {
            Some(InputSwitcherNodeKind::InnerPlate)
        }
        _ => None,
    }
}

fn is_non_search_rejected(elem_type: &str, elem_name: &str) -> bool {
    let t_low = elem_type.to_ascii_lowercase();
    let n_low = elem_name.to_ascii_lowercase();
    n_low == "hoverflyoutbackgroundcontrol"
        || n_low == "hoverflyoutgrid"
        || n_low == "overflowrootgrid"
        || t_low.contains("flyoutframe")
        || t_low.contains("notificationareaoverflow")
        || t_low.contains("startmenu")
        || t_low.contains("quicksettings")
        || t_low.contains("controlcenter")
        || t_low.contains("taskitemthumbnailview")
        || t_low.contains("inputswitcher")
        || t_low.contains("switcher.")
}

fn is_global_rejected(elem_type: &str, elem_name: &str) -> bool {
    if is_non_search_rejected(elem_type, elem_name) {
        return true;
    }
    let t_low = elem_type.to_ascii_lowercase();
    t_low.contains("searchbox")
        || t_low.contains("searchux")
        || t_low.contains("taskbarextensionelement")
}

fn is_chrome_rejected_ancestor(elem_type: &str, elem_name: &str) -> bool {
    if is_global_rejected(elem_type, elem_name) {
        return true;
    }
    let t_low = elem_type.to_ascii_lowercase();
    let n_low = elem_name.to_ascii_lowercase();
    n_low == "taskbarframerepeater"
        || t_low.contains("itemsrepeater")
        || t_low.contains("tasklistbutton")
        || t_low.contains("experiencetogglebutton")
        || t_low.contains("systemtray.")
}

fn is_taskbar_frame_node(elem_type: &str, elem_name: &str) -> bool {
    elem_type.eq_ignore_ascii_case("Taskbar.TaskbarFrame")
        || elem_name.eq_ignore_ascii_case("TaskbarFrame")
}

fn is_system_tray_frame_node(elem_type: &str, _elem_name: &str) -> bool {
    elem_type.eq_ignore_ascii_case("SystemTray.SystemTrayFrame")
}

fn is_tray_tile_owner(p_type: &str, p_name: &str) -> bool {
    (p_type.eq_ignore_ascii_case("SystemTray.Stack")
        && matches!(p_name, "NotifyIconStack" | "NonActivatableStack" | "MainStack"))
        || (p_type.eq_ignore_ascii_case("SystemTray.OmniButton")
            && matches!(p_name, "ControlCenterButton" | "NotificationCenterButton"))
}

fn is_start_button_owner(elem_type: &str, elem_name: &str) -> bool {
    elem_type.eq_ignore_ascii_case("Taskbar.ExperienceToggleButton")
        || elem_name.eq_ignore_ascii_case("LaunchListButton")
        || elem_name.eq_ignore_ascii_case("StartButton")
        || elem_type.eq_ignore_ascii_case("Taskbar.StartButton")
}

fn is_search_root_panel(elem_type: &str, elem_name: &str) -> bool {
    let t_low = elem_type.to_ascii_lowercase();
    elem_name.eq_ignore_ascii_case("SearchBoxButtonRootPanel")
        || t_low.contains("searchbuttonrootgrid")
        || t_low.contains("searchpillbutton")
}

fn is_task_button_owner(elem_type: &str, elem_name: &str) -> bool {
    elem_type.eq_ignore_ascii_case("Taskbar.TaskListButton")
        || elem_type.eq_ignore_ascii_case("Taskbar.ExperienceToggleButton")
        || elem_type.eq_ignore_ascii_case("Taskbar.StartButton")
        || elem_type.eq_ignore_ascii_case("Taskbar.ToggleButton")
        || elem_name.eq_ignore_ascii_case("TaskListButton")
        || elem_name.eq_ignore_ascii_case("LaunchListButton")
        || elem_name.eq_ignore_ascii_case("StartButton")
        || elem_name.eq_ignore_ascii_case("TaskViewButton")
}

fn classify_target(elem_type: &str, elem_name: &str) -> Option<TargetKind> {
    if is_taskbar_frame_node(elem_type, elem_name) {
        return Some(TargetKind::TaskbarFrame);
    }
    match elem_name {
        "BackgroundFill"
            if elem_type.ends_with("Rectangle")
                || elem_type.ends_with("Border")
                || elem_type.ends_with("Grid") =>
        {
            Some(TargetKind::BgFill)
        }
        "BackgroundStroke" | "ScreenEdgeStroke" if elem_type.ends_with("Rectangle") => {
            Some(TargetKind::BgStroke)
        }
        "RootGrid" if elem_type.ends_with("Grid") => Some(TargetKind::RootGrid),
        "SystemTrayFrameGrid" if elem_type.ends_with("StackPanel") => {
            Some(TargetKind::SystemTrayGrid)
        }
        "Content" | "" if elem_type.ends_with("Grid") => Some(TargetKind::TrayTile),
        "BackgroundBorder" if elem_type.ends_with("Border") => Some(TargetKind::TrayInnerBg),
        "BackgroundElement" if elem_type.ends_with("Border") => Some(TargetKind::TaskButtonBg),
        "SearchPillBackgroundElement" if elem_type.ends_with("Border") => {
            Some(TargetKind::SearchPillBg)
        }
        "RunningIndicator" if elem_type.ends_with("Rectangle") => {
            Some(TargetKind::RunningIndicator)
        }
        "OverflowFlyoutBackgroundBorder" if elem_type.ends_with("Border") => {
            Some(TargetKind::OverflowFlyoutBorder)
        }
        _ => None,
    }
}

#[derive(Default)]
struct AncestorVerdict {
    rejected: bool,
    saw_taskbar_frame: bool,
    saw_tray_frame: bool,
    saw_tray_tile_owner: bool,
    saw_task_button: bool,
    saw_search_panel: bool,
    direct_is_taskbar_frame: bool,
    saw_overflow_root: bool,
}

impl AncestorVerdict {
    fn feed(&mut self, depth: usize, kind: TargetKind, p_type: &str, p_name: &str) -> bool {
        match kind {
            TargetKind::BgFill | TargetKind::BgStroke | TargetKind::TaskbarFrame | TargetKind::RootGrid => {
                if is_chrome_rejected_ancestor(p_type, p_name) {
                    self.rejected = true;
                    return false;
                }
                if is_taskbar_frame_node(p_type, p_name) {
                    self.saw_taskbar_frame = true;
                    if depth == 0 {
                        self.direct_is_taskbar_frame = true;
                    }
                    return false;
                }
            }
            TargetKind::SystemTrayGrid | TargetKind::TrayInnerBg => {
                if is_global_rejected(p_type, p_name) {
                    self.rejected = true;
                    return false;
                }
                if is_system_tray_frame_node(p_type, p_name) {
                    self.saw_tray_frame = true;
                    return false;
                }
            }
            TargetKind::TrayTile => {
                if is_global_rejected(p_type, p_name) {
                    self.rejected = true;
                    return false;
                }
                if depth == 0 {
                    if !is_tray_tile_owner(p_type, p_name) {
                        self.rejected = true;
                        return false;
                    }
                    self.saw_tray_tile_owner = true;
                }
                if is_system_tray_frame_node(p_type, p_name) {
                    self.saw_tray_frame = true;
                    return false;
                }
            }
            TargetKind::SearchPillBg => {
                if is_non_search_rejected(p_type, p_name)
                    || p_type.to_ascii_lowercase().contains("systemtray.")
                {
                    self.rejected = true;
                    return false;
                }
                if is_taskbar_frame_node(p_type, p_name) {
                    self.saw_taskbar_frame = true;
                    return false;
                }
            }
            TargetKind::SearchInnerBg => {
                if is_non_search_rejected(p_type, p_name)
                    || p_type.to_ascii_lowercase().contains("systemtray.")
                {
                    self.rejected = true;
                    return false;
                }
                if depth <= 1 && is_search_root_panel(p_type, p_name) {
                    self.saw_search_panel = true;
                }
                if is_taskbar_frame_node(p_type, p_name) {
                    self.saw_taskbar_frame = true;
                    return false;
                }
            }
            TargetKind::TaskButtonBg | TargetKind::RunningIndicator => {
                if is_global_rejected(p_type, p_name)
                    || p_type.to_ascii_lowercase().contains("systemtray.")
                {
                    self.rejected = true;
                    return false;
                }
                if is_task_button_owner(p_type, p_name) {
                    self.saw_task_button = true;
                }
                if is_taskbar_frame_node(p_type, p_name) {
                    self.saw_taskbar_frame = true;
                    return false;
                }
            }
            TargetKind::OverflowFlyoutBorder => {
                if p_name.eq_ignore_ascii_case("OverflowRootGrid")
                    || p_type
                        .to_ascii_lowercase()
                        .contains("notificationareaoverflow")
                {
                    self.saw_overflow_root = true;
                    return false;
                }
            }
        }
        true
    }

    fn accepted(&self, kind: TargetKind) -> bool {
        if self.rejected {
            return false;
        }
        match kind {
            TargetKind::BgFill | TargetKind::BgStroke | TargetKind::SearchPillBg => {
                self.saw_taskbar_frame
            }
            TargetKind::TaskbarFrame => true,
            TargetKind::RootGrid => self.direct_is_taskbar_frame,
            TargetKind::SystemTrayGrid | TargetKind::TrayInnerBg => self.saw_tray_frame,
            TargetKind::TrayTile => self.saw_tray_tile_owner && self.saw_tray_frame,
            TargetKind::TaskButtonBg | TargetKind::RunningIndicator => {
                self.saw_task_button && self.saw_taskbar_frame
            }
            TargetKind::SearchInnerBg => self.saw_search_panel && self.saw_taskbar_frame,
            TargetKind::OverflowFlyoutBorder => self.saw_overflow_root,
        }
    }
}

#[derive(Default)]
struct TreeRegistry {
    parents: HashMap<u64, u64>,
    descriptors: HashMap<u64, (String, String)>,
    targets: HashMap<u64, TargetKind>,
}

impl TreeRegistry {
    fn has_valid_ancestor(&self, handle: u64, kind: TargetKind) -> bool {
        let mut cursor = handle;
        let mut verdict = AncestorVerdict::default();
        for depth in 0..32 {
            let Some(&parent) = self.parents.get(&cursor) else {
                break;
            };
            if parent == 0 || parent == cursor {
                break;
            }
            if let Some((elem_type, elem_name)) = self.descriptors.get(&parent) {
                if !verdict.feed(depth, kind, elem_type, elem_name) {
                    break;
                }
            }
            cursor = parent;
        }
        verdict.accepted(kind)
    }

    fn is_descendant_of_repeater(&self, handle: u64) -> bool {
        let mut cursor = handle;
        for _ in 0..6 {
            if cursor == 0 {
                break;
            }
            if let Some((_, elem_name)) = self.descriptors.get(&cursor) {
                if elem_name.eq_ignore_ascii_case("TaskbarFrameRepeater") {
                    return true;
                }
            }
            let Some(&parent) = self.parents.get(&cursor) else {
                break;
            };
            if parent == cursor {
                break;
            }
            cursor = parent;
        }
        false
    }

    fn ancestor_chain_strings(&self, handle: u64, limit: usize) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut cursor = handle;
        for _ in 0..limit {
            let Some(&parent) = self.parents.get(&cursor) else {
                break;
            };
            if parent == 0 || parent == cursor {
                break;
            }
            if let Some((t, n)) = self.descriptors.get(&parent) {
                out.push((t.clone(), n.clone()));
            }
            cursor = parent;
        }
        out
    }

    fn find_desktop_xaml_source_handle(&self, handle: u64) -> Option<u64> {
        let mut cursor = handle;
        for _ in 0..24 {
            if cursor == 0 {
                break;
            }
            if let Some((elem_type, _)) = self.descriptors.get(&cursor) {
                if elem_type.ends_with("DesktopWindowXamlSource") {
                    return Some(cursor);
                }
            }
            let Some(&parent) = self.parents.get(&cursor) else {
                break;
            };
            if parent == cursor {
                break;
            }
            cursor = parent;
        }
        None
    }

    fn record_add(
        &mut self,
        parent: u64,
        child: u64,
        elem_type: &str,
        name: &str,
    ) -> Option<TargetKind> {
        if child == 0 {
            return None;
        }
        if parent != 0 {
            self.parents.insert(child, parent);
        }
        if !elem_type.is_empty() || !name.is_empty() {
            self.descriptors
                .insert(child, (elem_type.to_string(), name.to_string()));
        }
        let kind = classify_target(elem_type, name)?;
        if self.has_valid_ancestor(child, kind) {
            self.targets.insert(child, kind);
            Some(kind)
        } else if kind == TargetKind::TaskButtonBg
            && self.has_valid_ancestor(child, TargetKind::SearchInnerBg)
        {
            self.targets.insert(child, TargetKind::SearchInnerBg);
            Some(TargetKind::SearchInnerBg)
        } else {
            None
        }
    }

    fn record_remove(&mut self, handle: u64) -> Option<TargetKind> {
        self.parents.remove(&handle);
        self.descriptors.remove(&handle);
        self.targets.remove(&handle)
    }
}

// ---------- COM / WinRT Helpers ----------

pub(crate) struct BstrGuard {
    pub(crate) file_name: *mut u16,
    pub(crate) hash: *mut u16,
    pub(crate) elem_type: *mut u16,
    pub(crate) name: *mut u16,
}

impl Drop for BstrGuard {
    fn drop(&mut self) {
        unsafe {
            free_owned_bstr(self.file_name);
            free_owned_bstr(self.hash);
            free_owned_bstr(self.elem_type);
            free_owned_bstr(self.name);
        }
    }
}

pub(crate) unsafe fn borrowed_bstr_string(bstr: *const u16) -> String {
    if bstr.is_null() {
        return String::new();
    }
    let units = (SysStringLen(bstr) as usize).min(4096);
    if units == 0 {
        return String::new();
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(bstr, units))
}

pub(crate) unsafe fn free_owned_bstr(bstr: *mut u16) {
    if !bstr.is_null() {
        SysFreeString(bstr);
    }
}

type WinDeleteStrFn = unsafe extern "system" fn(*mut c_void) -> HRESULT;
type WinGetStrRawBufFn = unsafe extern "system" fn(*mut c_void, *mut u32) -> *const u16;

struct WinRtStringFns {
    delete: WinDeleteStrFn,
    raw_buf: WinGetStrRawBufFn,
}

fn winrt_string_fns() -> Option<&'static WinRtStringFns> {
    static FNS: OnceLock<Option<WinRtStringFns>> = OnceLock::new();
    FNS.get_or_init(|| unsafe {
        let combase = GetModuleHandleW(windows::core::w!("combase.dll"))
            .or_else(|_| LoadLibraryW(windows::core::w!("combase.dll")))
            .ok()?;
        let delete_p = GetProcAddress(
            combase,
            windows::core::PCSTR(c"WindowsDeleteString".as_ptr().cast()),
        )?;
        let raw_p = GetProcAddress(
            combase,
            windows::core::PCSTR(c"WindowsGetStringRawBuffer".as_ptr().cast()),
        )?;
        Some(WinRtStringFns {
            delete: std::mem::transmute::<usize, WinDeleteStrFn>(delete_p as usize),
            raw_buf: std::mem::transmute::<usize, WinGetStrRawBufFn>(raw_p as usize),
        })
    })
    .as_ref()
}

unsafe fn os_hstring_to_string_and_free(raw: *mut c_void) -> String {
    if raw.is_null() {
        return String::new();
    }
    let Some(fns) = winrt_string_fns() else {
        return String::new();
    };
    let mut len = 0u32;
    let ptr = (fns.raw_buf)(raw, &mut len);
    let out = if !ptr.is_null() && len > 0 {
        let units = (len as usize).min(4096);
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, units))
    } else {
        String::new()
    };
    let _ = (fns.delete)(raw);
    out
}

pub(crate) unsafe fn com_add_ref(ptr: *mut c_void) {
    if !ptr.is_null() {
        let vtbl = &**(ptr as *const *const IUnknownVtbl);
        (vtbl.add_ref)(ptr);
    }
}

pub(crate) unsafe fn com_release(ptr: *mut c_void) {
    if !ptr.is_null() {
        let vtbl = &**(ptr as *const *const IUnknownVtbl);
        (vtbl.release)(ptr);
    }
}

pub(crate) unsafe fn com_qi(ptr: *mut c_void, iid: &GUID) -> *mut c_void {
    if ptr.is_null() {
        return std::ptr::null_mut();
    }
    let mut out = std::ptr::null_mut();
    let vtbl = &**(ptr as *const *const IUnknownVtbl);
    if (vtbl.query_interface)(ptr, iid, &mut out).is_ok() {
        out
    } else {
        std::ptr::null_mut()
    }
}

pub(crate) unsafe fn canonical_iunknown_key(ptr: *mut c_void) -> usize {
    let unk = com_qi(ptr, &IID_IUNKNOWN);
    let key = unk as usize;
    if !unk.is_null() {
        com_release(unk);
    }
    key
}

pub(crate) unsafe fn insp_get_class_name(insp: *mut c_void) -> String {
    if insp.is_null() {
        return String::new();
    }
    let vtbl = &**(insp as *const *const IInspectableVtbl);
    let mut raw = std::ptr::null_mut();
    if (vtbl.get_runtime_class_name)(insp, &mut raw).is_ok() && !raw.is_null() {
        os_hstring_to_string_and_free(raw)
    } else {
        String::new()
    }
}

pub(crate) unsafe fn fe_get_name(insp: *mut c_void) -> String {
    let fe = com_qi(insp, &IID_IFRAMEWORK_ELEMENT);
    if fe.is_null() {
        return String::new();
    }
    type GetNameFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
    let get_name: GetNameFn = vtable_slot(fe, 33);
    let mut raw = std::ptr::null_mut();
    let out = if get_name(fe, &mut raw).is_ok() && !raw.is_null() {
        os_hstring_to_string_and_free(raw)
    } else {
        String::new()
    };
    com_release(fe);
    out
}

pub(crate) unsafe fn fe2_get_requested_theme(insp: *mut c_void) -> Option<i32> {
    if insp.is_null() {
        return None;
    }
    let fe2 = com_qi(insp, &IID_IFRAMEWORK_ELEMENT2);
    if fe2.is_null() {
        return None;
    }
    type GetThemeFn = unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT;
    let get_theme: GetThemeFn = vtable_slot(fe2, 6);
    let mut theme = 0i32;
    let hr = get_theme(fe2, &mut theme);
    com_release(fe2);
    hr.is_ok().then_some(theme)
}

pub(crate) unsafe fn fe2_put_requested_theme(insp: *mut c_void, theme: i32) -> bool {
    if insp.is_null() {
        return false;
    }
    let fe2 = com_qi(insp, &IID_IFRAMEWORK_ELEMENT2);
    if fe2.is_null() {
        return false;
    }
    type PutThemeFn = unsafe extern "system" fn(*mut c_void, i32) -> HRESULT;
    let put_theme: PutThemeFn = vtable_slot(fe2, 7);
    let ok = put_theme(fe2, theme).is_ok();
    com_release(fe2);
    ok
}

pub(crate) fn desired_taskbar_element_theme(
    active: bool,
    mode: u32,
    wallpaper_is_light: bool,
    adaptive_frost: bool,
    tint_argb: u32,
) -> Option<i32> {
    if !active {
        return None;
    }
    match resolve_effective_mode(mode) {
        TAP_MODE_SOLID => None,
        TAP_MODE_NOTCH | TAP_MODE_ISLANDS | TAP_MODE_SHELF | TAP_MODE_DOCK => Some(2),
        TAP_MODE_TILES => Some(if adaptive_frost && wallpaper_is_light { 1 } else { 2 }),
        TAP_MODE_CLEAR => {
            if tint_strength_t(tint_argb) < 0.55 {
                Some(if wallpaper_is_light { 1 } else { 2 })
            } else {
                let r = (tint_argb >> 16) & 0xFF;
                let g = (tint_argb >> 8) & 0xFF;
                let b = tint_argb & 0xFF;
                let luma = (r + (g << 1) + b) >> 2;
                Some(if luma >= 140 { 1 } else { 2 })
            }
        }
        _ => None,
    }
}

pub(crate) unsafe fn is_ui_element(ptr: *mut c_void) -> bool {
    if ptr.is_null() {
        return false;
    }
    let ui = com_qi(ptr, &IID_IUI_ELEMENT);
    if ui.is_null() {
        false
    } else {
        com_release(ui);
        true
    }
}

pub(crate) unsafe fn vth_get_parent(vth_statics: *mut c_void, do_ptr: *mut c_void) -> *mut c_void {
    if vth_statics.is_null() || do_ptr.is_null() || !is_ui_element(do_ptr) {
        return std::ptr::null_mut();
    }
    type GetParentFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
    let f: GetParentFn = vtable_slot(vth_statics, 12);
    let mut parent = std::ptr::null_mut();
    if f(vth_statics, do_ptr, &mut parent).is_ok() {
        parent
    } else {
        std::ptr::null_mut()
    }
}

pub(crate) unsafe fn vth_get_children_count(vth_statics: *mut c_void, do_ptr: *mut c_void) -> i32 {
    if vth_statics.is_null() || do_ptr.is_null() || !is_ui_element(do_ptr) {
        return 0;
    }
    type GetCountFn = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i32) -> HRESULT;
    let f: GetCountFn = vtable_slot(vth_statics, 11);
    let mut cnt = 0i32;
    if f(vth_statics, do_ptr, &mut cnt).is_ok() {
        cnt.max(0)
    } else {
        0
    }
}

pub(crate) unsafe fn vth_get_child(
    vth_statics: *mut c_void,
    do_ptr: *mut c_void,
    index: i32,
) -> *mut c_void {
    if vth_statics.is_null() || do_ptr.is_null() || !is_ui_element(do_ptr) {
        return std::ptr::null_mut();
    }
    type GetChildFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, i32, *mut *mut c_void) -> HRESULT;
    let f: GetChildFn = vtable_slot(vth_statics, 10);
    let mut child = std::ptr::null_mut();
    if f(vth_statics, do_ptr, index, &mut child).is_ok() {
        child
    } else {
        std::ptr::null_mut()
    }
}

pub(crate) unsafe fn fe_get_actual_size(obj: *mut c_void) -> (f64, f64) {
    let fe = com_qi(obj, &IID_IFRAMEWORK_ELEMENT);
    if fe.is_null() {
        return (0.0, 0.0);
    }
    type GetDimFn = unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT;
    let get_w: GetDimFn = vtable_slot(fe, 13);
    let get_h: GetDimFn = vtable_slot(fe, 14);
    let mut w = 0.0f64;
    let mut h = 0.0f64;
    if get_w(fe, &mut w).is_err() || !w.is_finite() {
        w = 0.0;
    }
    if get_h(fe, &mut h).is_err() || !h.is_finite() {
        h = 0.0;
    }
    com_release(fe);
    (w, h)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WinRtSize {
    width: f32,
    height: f32,
}

pub(crate) unsafe fn ui_is_visible(obj: *mut c_void) -> bool {
    let ui = com_qi(obj, &IID_IUI_ELEMENT);
    if ui.is_null() {
        return false;
    }
    type GetVisFn = unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT;
    let get_vis: GetVisFn = vtable_slot(ui, 21);
    let mut vis = 1i32;
    let ok = get_vis(ui, &mut vis).is_ok() && vis == 0;
    com_release(ui);
    ok
}

unsafe fn ui_get_opacity(obj: *mut c_void) -> f64 {
    let ui = com_qi(obj, &IID_IUI_ELEMENT);
    if ui.is_null() {
        return 1.0;
    }
    type GetOpacityFn = unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT;
    let get_op: GetOpacityFn = vtable_slot(ui, 9);
    let mut val = 1.0f64;
    let hr = get_op(ui, &mut val);
    com_release(ui);
    if hr.is_ok() && val.is_finite() {
        val
    } else {
        1.0
    }
}

unsafe fn ui_get_render_size(obj: *mut c_void) -> Option<(f64, f64)> {
    let ui = com_qi(obj, &IID_IUI_ELEMENT);
    if ui.is_null() {
        return None;
    }
    type GetRenderSizeFn = unsafe extern "system" fn(*mut c_void, *mut WinRtSize) -> HRESULT;
    let get_sz: GetRenderSizeFn = vtable_slot(ui, 23);
    let mut sz = WinRtSize {
        width: 0.0,
        height: 0.0,
    };
    let hr = get_sz(ui, &mut sz);
    com_release(ui);
    if hr.is_ok() && sz.width.is_finite() && sz.height.is_finite() {
        Some((f64::from(sz.width), f64::from(sz.height)))
    } else {
        None
    }
}

pub(crate) unsafe fn ui_origin_in_visual(
    child_obj: *mut c_void,
    ancestor_obj: *mut c_void,
) -> Option<(f64, f64)> {
    let child_ui = com_qi(child_obj, &IID_IUI_ELEMENT);
    if child_ui.is_null() {
        return None;
    }
    let anc_ui = com_qi(ancestor_obj, &IID_IUI_ELEMENT);
    if anc_ui.is_null() {
        com_release(child_ui);
        return None;
    }
    type TransformToVisualFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
    let ttv: TransformToVisualFn = vtable_slot(child_ui, 98);
    let mut xform = std::ptr::null_mut();
    let hr = ttv(child_ui, anc_ui, &mut xform);
    com_release(anc_ui);
    com_release(child_ui);
    if hr.is_err() || xform.is_null() {
        return None;
    }
    let gt = com_qi(xform, &IID_IGENERAL_TRANSFORM);
    com_release(xform);
    if gt.is_null() {
        return None;
    }
    type TransformPointFn =
        unsafe extern "system" fn(*mut c_void, Point, *mut Point) -> HRESULT;
    let tp: TransformPointFn = vtable_slot(gt, 7);
    let mut out_pt = Point { X: 0.0, Y: 0.0 };
    let tp_hr = tp(gt, Point { X: 0.0, Y: 0.0 }, &mut out_pt);
    com_release(gt);
    if tp_hr.is_ok() && out_pt.X.is_finite() && out_pt.Y.is_finite() {
        Some((f64::from(out_pt.X), f64::from(out_pt.Y)))
    } else {
        None
    }
}

#[derive(Clone, Debug)]
pub(crate) struct IslandChildSpan {
    pub key: usize,
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub opacity: f64,
    pub is_start: bool,
    pub is_task_btn: bool,
    pub is_system_tray: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TaskbarClusterAnalysis {
    pub primary: (f64, f64),
    pub left_widget_right: f64,
    pub tray_left: f64,
}

pub(crate) fn analyze_taskbar_clusters(
    spans: &[IslandChildSpan],
    parent_w: f64,
    parent_h: f64,
) -> Option<TaskbarClusterAnalysis> {
    if !parent_w.is_finite() || parent_w < 32.0 {
        return None;
    }
    let y_limit = if parent_h.is_finite() && parent_h >= 4.0 {
        parent_h
    } else {
        64.0
    };
    let mut valid: Vec<&IslandChildSpan> = spans
        .iter()
        .filter(|s| {
            if s.is_system_tray
                || !s.x0.is_finite()
                || !s.x1.is_finite()
                || !s.y0.is_finite()
                || !s.y1.is_finite()
                || !s.opacity.is_finite()
                || s.opacity <= 0.05
            {
                return false;
            }
            let w = s.x1 - s.x0;
            let h = s.y1 - s.y0;
            // Accept buttons sliding vertically into/out of the taskbar (y0 up to parent_h + 16),
            // while still rejecting off-screen recycled containers (e.g. -10032 or +10000).
            w >= 4.0
                && w <= parent_w * 0.85
                && h >= 4.0
                && s.x0 >= -4.0
                && s.x1 <= parent_w + 4.0
                && s.y0 >= -16.0
                && s.y0 <= y_limit + 16.0
                && s.y1 >= 4.0
                && s.y1 <= y_limit * 2.0 + 16.0
        })
        .collect();
    if valid.is_empty() {
        return None;
    }
    valid.sort_by(|a, b| a.x0.total_cmp(&b.x0));

    struct Cluster {
        x0: f64,
        x1: f64,
        sum_w: f64,
        count: usize,
        has_start: bool,
        task_btn_count: usize,
    }
    let mut clusters: Vec<Cluster> = Vec::new();
    for s in valid {
        let w = (s.x1 - s.x0).max(0.0);
        if let Some(last) = clusters.last_mut() {
            if s.x0 <= last.x1 + 64.0 {
                last.x1 = last.x1.max(s.x1);
                last.sum_w += w;
                last.count += 1;
                last.has_start |= s.is_start;
                if s.is_task_btn {
                    last.task_btn_count += 1;
                }
                continue;
            }
        }
        clusters.push(Cluster {
            x0: s.x0,
            x1: s.x1,
            sum_w: w,
            count: 1,
            has_start: s.is_start,
            task_btn_count: usize::from(s.is_task_btn),
        });
    }

    let (best_idx, _) = clusters.iter().enumerate().max_by_key(|(_, c)| {
        (
            c.has_start,
            c.task_btn_count,
            c.count,
            ((c.x1 - c.x0) * 10.0) as i64,
        )
    })?;
    let best = &clusters[best_idx];
    let span_w = best.x1 - best.x0;
    let primary = if best.sum_w > span_w + 1.0 && best.sum_w <= parent_w * 0.85 {
        let mid = (best.x0 + best.x1) * 0.5;
        let half = best.sum_w * 0.5;
        let x0 = (mid - half).max(0.0);
        let x1 = (x0 + best.sum_w).min(parent_w);
        (x0, x1)
    } else {
        (best.x0, best.x1)
    };
    let mut left_widget_right = 0.0f64;
    for (idx, c) in clusters.iter().enumerate() {
        if idx != best_idx && c.x0 < 32.0 && c.x1 <= primary.0 - 24.0 {
            left_widget_right = left_widget_right.max(c.x1);
        }
    }
    let mut tray_left = 0.0f64;
    for s in spans {
        if s.is_system_tray
            && s.x0.is_finite()
            && s.x1.is_finite()
            && s.opacity.is_finite()
            && s.opacity > 0.05
            && (s.x1 - s.x0) >= 16.0
            && s.x0 > primary.1
            && s.x0 < parent_w
        {
            tray_left = if tray_left > 0.0 {
                tray_left.min(s.x0)
            } else {
                s.x0
            };
        }
    }
    Some(TaskbarClusterAnalysis {
        primary,
        left_widget_right,
        tray_left,
    })
}

#[cfg(test)]
pub(crate) fn select_primary_island_cluster(
    spans: &[IslandChildSpan],
    parent_w: f64,
    parent_h: f64,
) -> Option<(f64, f64)> {
    analyze_taskbar_clusters(spans, parent_w, parent_h).map(|a| a.primary)
}

pub(crate) fn compute_clamped_island_rect(
    min_x: f64,
    max_x: f64,
    pad_x: f64,
    parent_w: f64,
) -> Option<(u32, u32)> {
    if !min_x.is_finite()
        || !max_x.is_finite()
        || !pad_x.is_finite()
        || !parent_w.is_finite()
        || parent_w < 32.0
        || max_x <= min_x
        || (max_x - min_x) < 16.0
    {
        return None;
    }
    let raw_left = (min_x - pad_x).max(0.0);
    let raw_right = (max_x + pad_x).min(parent_w);
    let left_u = raw_left.floor().max(0.0) as u32;
    let max_width = (parent_w.floor() - f64::from(left_u)).max(0.0) as u32;
    let width_u = (raw_right - f64::from(left_u)).ceil().max(0.0) as u32;
    let width_clamped = width_u.min(max_width);
    if width_clamped < 24 {
        return None;
    }
    Some((left_u, width_clamped))
}

unsafe fn find_taskbar_repeater(vth_statics: *mut c_void, root_grid: *mut c_void) -> *mut c_void {
    if vth_statics.is_null() || root_grid.is_null() {
        return std::ptr::null_mut();
    }
    com_add_ref(root_grid);
    let mut queue: VecDeque<(*mut c_void, u32)> = VecDeque::new();
    let mut visited: HashSet<usize> = HashSet::new();
    queue.push_back((root_grid, 0));
    let mut visited_count = 0u32;
    let mut found = std::ptr::null_mut();

    while let Some((node, depth)) = queue.pop_front() {
        let key = canonical_iunknown_key(node);
        if key == 0 || !visited.insert(key) {
            com_release(node);
            continue;
        }
        visited_count += 1;
        if visited_count > 48 || depth > 3 {
            com_release(node);
            continue;
        }
        if depth > 0 {
            let t = insp_get_class_name(node);
            let n = fe_get_name(node);
            if n.eq_ignore_ascii_case("TaskbarFrameRepeater")
                || (t.ends_with("ItemsRepeater") && !t.to_ascii_lowercase().contains("systemtray"))
            {
                found = node;
                break;
            }
        }
        let count = vth_get_children_count(vth_statics, node).min(32);
        for i in 0..count {
            let child = vth_get_child(vth_statics, node, i);
            if !child.is_null() {
                queue.push_back((child, depth + 1));
            }
        }
        com_release(node);
    }
    while let Some((rem, _)) = queue.pop_front() {
        com_release(rem);
    }
    found
}

/// Returns `true` when a `TaskbarFrameRepeater` child is `SystemTray.SystemTrayFrame`
/// directly or a `Taskbar.TaskbarExtensionElement` wrapping one (e.g. via
/// `ContentPresenter -> SystemTray.SystemTrayFrame` on Windows 11).
unsafe fn is_repeater_system_tray_child(
    vth_statics: *mut c_void,
    child: *mut c_void,
    elem_type: &str,
    elem_name: &str,
) -> bool {
    if is_system_tray_frame_node(elem_type, elem_name) {
        return true;
    }
    if !elem_type.eq_ignore_ascii_case("Taskbar.TaskbarExtensionElement")
        || vth_statics.is_null()
        || child.is_null()
    {
        return false;
    }
    com_add_ref(child);
    let mut stack = vec![(child, 0u32)];
    let mut visited = 0u32;
    let mut found = false;
    while let Some((node, depth)) = stack.pop() {
        visited += 1;
        if visited > 24 || depth > 4 {
            com_release(node);
            continue;
        }
        if depth > 0 {
            let t = insp_get_class_name(node);
            let n = fe_get_name(node);
            if is_system_tray_frame_node(&t, &n) || n.eq_ignore_ascii_case("SystemTrayFrameGrid") {
                com_release(node);
                found = true;
                break;
            }
        }
        let count = vth_get_children_count(vth_statics, node).min(8);
        for i in 0..count {
            let sub = vth_get_child(vth_statics, node, i);
            if !sub.is_null() {
                stack.push((sub, depth + 1));
            }
        }
        com_release(node);
    }
    while let Some((rem, _)) = stack.pop() {
        com_release(rem);
    }
    found
}

struct IslandBoundsResult {
    geom: Option<(u32, u32, f64, f64, f64, f64)>,
    has_fading_onscreen_btn: bool,
    bar_w: f64,
    #[allow(dead_code)]
    bar_h: f64,
    content_left: f64,
    content_right: f64,
    left_widget_right: f64,
    tray_left: f64,
    tray_right: f64,
    tile_items: Vec<(usize, f64, f64, f64)>,
    summary: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TileSettleState {
    active: bool,
    ticks_done: u8,
    stable_ticks: u8,
    last_sig: u64,
}

impl TileSettleState {
    const MAX_TICKS: u8 = 55; // 55 * 16ms = 880ms bounded settle window.
    const STABLE_GOAL: u8 = 4;

    const fn idle() -> Self {
        Self {
            active: false,
            ticks_done: 0,
            stable_ticks: 0,
            last_sig: 0,
        }
    }

    fn arm(&mut self) {
        self.active = true;
        self.ticks_done = 0;
        self.stable_ticks = 0;
    }

    /// Advances one settle tick. Returns `true` if another 16 ms tick should run.
    fn record_tick(&mut self, sig: u64, has_fading: bool) -> bool {
        if !self.active {
            return false;
        }
        self.ticks_done = self.ticks_done.saturating_add(1);
        if sig == self.last_sig && !has_fading {
            self.stable_ticks = self.stable_ticks.saturating_add(1);
        } else {
            self.stable_ticks = 0;
            self.last_sig = sig;
        }
        if self.ticks_done >= Self::MAX_TICKS || (self.stable_ticks >= Self::STABLE_GOAL && !has_fading) {
            self.active = false;
            return false;
        }
        true
    }
}

fn extract_tiles_item_rects(
    spans: &[IslandChildSpan],
    primary: (f64, f64),
    parent_w: f64,
    parent_h: f64,
) -> Vec<(usize, f64, f64, f64)> {
    let mut raw: Vec<(usize, f64, f64, f64)> = spans
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            !s.is_system_tray
                && s.opacity.is_finite()
                && s.opacity >= 0.08
                && s.x0.is_finite()
                && s.x1.is_finite()
                && s.y0.is_finite()
                && s.y1.is_finite()
                && s.x0 >= -2.0
                && s.x1 <= parent_w + 2.0
                && s.y0 >= -16.0
                && s.y1 <= parent_h + 16.0
                && (s.x1 - s.x0) >= 28.0
                && s.x1 > primary.0 - 2.0
                && s.x0 < primary.1 + 2.0
        })
        .map(|(idx, s)| {
            let k = if s.key != 0 { s.key } else { 0x1_0000_0000usize + idx };
            (k, s.x0.max(0.0), s.x1.min(parent_w), s.opacity.clamp(0.0, 1.0))
        })
        .collect();
    raw.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.3.total_cmp(&a.3)));
    let mut out: Vec<(usize, f64, f64, f64)> = Vec::with_capacity(raw.len());
    for (key, x0, x1, op) in raw {
        let cur_w = (x1 - x0).max(1.0);
        let dup_idx = out.iter().position(|&(_, px0, px1, _)| {
            let overlap = x1.min(px1) - x0.max(px0);
            if overlap <= 0.0 {
                return false;
            }
            let min_w = cur_w.min((px1 - px0).max(1.0));
            overlap > min_w * 0.60
        });
        if let Some(i) = dup_idx {
            if op > out[i].3 {
                out[i] = (key, x0, x1, op);
            }
            continue;
        }
        out.push((key, x0, x1, op));
    }
    out
}

unsafe fn compute_island_bounds_for_bg_fill(
    vth_statics: *mut c_void,
    bg_fill_do: *mut c_void,
    pad_x: f64,
) -> IslandBoundsResult {
    if vth_statics.is_null() || bg_fill_do.is_null() {
        return IslandBoundsResult {
            geom: None,
            has_fading_onscreen_btn: false,
            bar_w: 0.0,
            bar_h: 0.0,
            content_left: 0.0,
            content_right: 0.0,
            left_widget_right: 0.0,
            tray_left: 0.0,
            tray_right: 0.0,
            tile_items: Vec::new(),
            summary: String::new(),
        };
    }
    let bg_parent = vth_get_parent(vth_statics, bg_fill_do);
    if bg_parent.is_null() {
        return IslandBoundsResult {
            geom: None,
            has_fading_onscreen_btn: false,
            bar_w: 0.0,
            bar_h: 0.0,
            content_left: 0.0,
            content_right: 0.0,
            left_widget_right: 0.0,
            tray_left: 0.0,
            tray_right: 0.0,
            tile_items: Vec::new(),
            summary: String::new(),
        };
    }
    let (parent_w, parent_h) = fe_get_actual_size(bg_parent);
    if parent_w < 32.0 {
        com_release(bg_parent);
        return IslandBoundsResult {
            geom: None,
            has_fading_onscreen_btn: false,
            bar_w: 0.0,
            bar_h: 0.0,
            content_left: 0.0,
            content_right: 0.0,
            left_widget_right: 0.0,
            tray_left: 0.0,
            tray_right: 0.0,
            tile_items: Vec::new(),
            summary: String::new(),
        };
    }

    let mut root_grid = std::ptr::null_mut();
    com_add_ref(bg_parent);
    let mut cur = bg_parent;
    for _ in 0..6 {
        let next = vth_get_parent(vth_statics, cur);
        com_release(cur);
        if next.is_null() {
            break;
        }
        let n = fe_get_name(next);
        let t = insp_get_class_name(next);
        if n.eq_ignore_ascii_case("RootGrid") && t.ends_with("Grid") {
            root_grid = next;
            break;
        }
        cur = next;
    }

    if root_grid.is_null() {
        com_release(bg_parent);
        return IslandBoundsResult {
            geom: None,
            has_fading_onscreen_btn: false,
            bar_w: parent_w,
            bar_h: parent_h,
            content_left: 0.0,
            content_right: 0.0,
            left_widget_right: 0.0,
            tray_left: 0.0,
            tray_right: 0.0,
            tile_items: Vec::new(),
            summary: String::new(),
        };
    }
    let repeater = find_taskbar_repeater(vth_statics, root_grid);
    if repeater.is_null() {
        com_release(root_grid);
        com_release(bg_parent);
        return IslandBoundsResult {
            geom: None,
            has_fading_onscreen_btn: false,
            bar_w: parent_w,
            bar_h: parent_h,
            content_left: 0.0,
            content_right: 0.0,
            left_widget_right: 0.0,
            tray_left: 0.0,
            tray_right: 0.0,
            tile_items: Vec::new(),
            summary: String::new(),
        };
    }

    let mut spans = Vec::new();
    let mut summary = String::new();
    let mut summary_count = 0usize;
    let mut has_fading_onscreen_btn = false;
    let count = vth_get_children_count(vth_statics, repeater).min(128);
    for i in 0..count {
        let child = vth_get_child(vth_statics, repeater, i);
        if child.is_null() {
            continue;
        }
        if ui_is_visible(child) {
            let (aw, ah) = fe_get_actual_size(child);
            let render_sz = ui_get_render_size(child);
            let (cw, ch) = if let Some((rw, rh)) = render_sz {
                (aw.min(rw), ah.min(rh))
            } else {
                (aw, ah)
            };
            let opacity = ui_get_opacity(child);
            if let Some((ox, oy)) = ui_origin_in_visual(child, bg_parent) {
                let t = insp_get_class_name(child);
                let n = fe_get_name(child);
                let is_start = n.eq_ignore_ascii_case("LaunchListButton")
                    || n.eq_ignore_ascii_case("StartButton")
                    || t.eq_ignore_ascii_case("Taskbar.StartButton");
                let is_task_btn = t.eq_ignore_ascii_case("Taskbar.TaskListButton");
                let is_system_tray = is_repeater_system_tray_child(vth_statics, child, &t, &n);
                let onscreen = ox >= -4.0
                    && ox + cw <= parent_w + 4.0
                    && oy >= -16.0
                    && oy <= parent_h + 16.0
                    && cw >= 4.0;
                if onscreen
                    && !is_system_tray
                    && ((opacity > 0.01 && opacity < 0.99) || (is_task_btn && opacity <= 0.05))
                {
                    has_fading_onscreen_btn = true;
                }
                if summary_count < 16 {
                    if !summary.is_empty() {
                        summary.push_str(", ");
                    }
                    let short_t = t.rsplit('.').next().unwrap_or(&t);
                    let disp_n = if is_system_tray && n.is_empty() {
                        "tray"
                    } else {
                        &n
                    };
                    summary.push_str(&format!(
                        "{i}:{short_t}#{disp_n}@({ox:.0},{oy:.0},{cw:.0}x{ch:.0},op={opacity:.2})"
                    ));
                    summary_count += 1;
                }
                let child_key = canonical_iunknown_key(child);
                spans.push(IslandChildSpan {
                    key: child_key,
                    x0: ox,
                    x1: ox + cw,
                    y0: oy,
                    y1: oy + ch,
                    opacity,
                    is_start,
                    is_task_btn,
                    is_system_tray,
                });
            }
        }
        com_release(child);
    }

    let analysis = analyze_taskbar_clusters(&spans, parent_w, parent_h);
    let mut chosen = analysis.map(|a| a.primary);
    let mut left_widget_right = analysis.map(|a| a.left_widget_right).unwrap_or(0.0);
    if chosen.is_none() && ui_is_visible(repeater) {
        let (rw, rh) = fe_get_actual_size(repeater);
        if rw >= 16.0 && rw <= parent_w * 0.85 && rh >= 4.0 {
            if let Some((rx, ry)) = ui_origin_in_visual(repeater, bg_parent) {
                if rx >= -4.0 && ry >= -4.0 {
                    chosen = Some((rx, rx + rw));
                }
            }
        }
    }

    let mut content_left = 0.0f64;
    let mut content_right = 0.0f64;
    let mut rect_f = None;
    let mut parent_wh = None;
    if let Some((min_x, max_x)) = chosen {
        content_left = (min_x - pad_x).max(0.0);
        content_right = (max_x + pad_x).min(parent_w);
        if let Some((left_u, width_u)) = compute_clamped_island_rect(min_x, max_x, pad_x, parent_w)
        {
            let raw_left = content_left;
            let raw_right = content_right;
            let raw_w = (raw_right - raw_left).max(24.0);
            rect_f = Some((left_u, width_u, raw_left, raw_w));
            parent_wh = Some((parent_w, parent_h));
        }
    }

    // Probe direct children of RootGrid for SystemTrayFrame and any left-edge Widgets button outside repeater.
    let mut tray_left = analysis
        .map(|a| a.tray_left)
        .filter(|&x| x > content_right && x < parent_w)
        .unwrap_or(0.0);
    let rg_children = vth_get_children_count(vth_statics, root_grid).min(24);
    for i in 0..rg_children {
        let child = vth_get_child(vth_statics, root_grid, i);
        if child.is_null() {
            continue;
        }
        if ui_is_visible(child) {
            let ct = insp_get_class_name(child);
            let cn = fe_get_name(child);
            let (aw, _ah) = fe_get_actual_size(child);
            if aw >= 16.0 {
                if let Some((ox, _oy)) = ui_origin_in_visual(child, bg_parent) {
                    if is_system_tray_frame_node(&ct, &cn) {
                        if ox > content_right && ox < parent_w {
                            tray_left = if tray_left > 0.0 {
                                tray_left.min(ox)
                            } else {
                                ox
                            };
                        }
                    } else if content_left > 24.0
                        && (-4.0..24.0).contains(&ox)
                        && (24.0..=260.0).contains(&aw)
                        && ox + aw <= content_left - 8.0
                        && !cn.eq_ignore_ascii_case("BackgroundFill")
                        && !cn.eq_ignore_ascii_case("BackgroundStroke")
                        && !cn.eq_ignore_ascii_case("TaskbarFrameRepeater")
                    {
                        left_widget_right = left_widget_right.max(ox + aw);
                    }
                }
            }
        }
        com_release(child);
    }

    // Also inspect siblings of TaskbarFrame up to 2 levels up for SystemTray.SystemTrayFrame.
    if tray_left <= 0.0 {
        com_add_ref(root_grid);
        let mut anc = root_grid;
        for _ in 0..3 {
            let parent = vth_get_parent(vth_statics, anc);
            com_release(anc);
            if parent.is_null() {
                break;
            }
            let scount = vth_get_children_count(vth_statics, parent).min(16);
            for i in 0..scount {
                let sib = vth_get_child(vth_statics, parent, i);
                if sib.is_null() {
                    continue;
                }
                if ui_is_visible(sib) {
                    let st = insp_get_class_name(sib);
                    let sn = fe_get_name(sib);
                    if is_system_tray_frame_node(&st, &sn) {
                        if let Some((ox, _oy)) = ui_origin_in_visual(sib, bg_parent) {
                            if ox > content_right && ox < parent_w {
                                tray_left = if tray_left > 0.0 {
                                    tray_left.min(ox)
                                } else {
                                    ox
                                };
                            }
                        }
                    }
                }
                com_release(sib);
            }
            if tray_left > 0.0 {
                com_release(parent);
                break;
            }
            anc = parent;
        }
    }

    let tile_items = chosen
        .map(|primary| extract_tiles_item_rects(&spans, primary, parent_w, parent_h))
        .unwrap_or_default();

    com_release(root_grid);
    com_release(repeater);
    com_release(bg_parent);
    IslandBoundsResult {
        geom: rect_f.map(|(l, w, lf, wf)| (l, w, lf, wf, parent_wh.unwrap().0, parent_wh.unwrap().1)),
        has_fading_onscreen_btn,
        bar_w: parent_w,
        bar_h: parent_h,
        content_left,
        content_right,
        left_widget_right,
        tray_left,
        tray_right: 0.0,
        tile_items,
        summary,
    }
}

pub(crate) fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) unsafe fn vtable_slot<F: Copy>(obj: *mut c_void, slot: usize) -> F {
    let vtbl = *(obj as *const *const usize);
    let ptr = *vtbl.add(slot);
    std::mem::transmute_copy(&ptr)
}

pub(crate) unsafe fn xaml_reader_load(xaml: &str) -> Option<*mut c_void> {
    let factory: windows::core::IUnknown =
        RoGetActivationFactory(&HSTRING::from("Windows.UI.Xaml.Markup.XamlReader")).ok()?;
    let statics = com_qi(factory.as_raw(), &IID_IXAML_READER_STATICS);
    if statics.is_null() {
        return None;
    }
    type LoadFn = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
    let load_fn: LoadFn = vtable_slot(statics, 6);
    let h = HSTRING::from(xaml);
    let raw_h: *mut c_void = std::mem::transmute_copy(&h);
    let mut result = std::ptr::null_mut();
    let hr = load_fn(statics, raw_h, &mut result);
    com_release(statics);
    if hr.is_ok() && !result.is_null() {
        Some(result)
    } else {
        diag_log(&format!("XamlReader::Load failed hr=0x{:08X} xaml={xaml}", hr.0 as u32));
        None
    }
}

pub(crate) unsafe fn ro_get_static(class_name: &str, iid: &GUID) -> *mut c_void {
    let Ok(factory) = RoGetActivationFactory::<windows::core::IUnknown>(&HSTRING::from(class_name))
    else {
        return std::ptr::null_mut();
    };
    com_qi(factory.as_raw(), iid)
}

pub(crate) unsafe fn static_get_dp(statics: *mut c_void, slot: usize) -> *mut c_void {
    if statics.is_null() {
        return std::ptr::null_mut();
    }
    type GetDpFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
    let f: GetDpFn = vtable_slot(statics, slot);
    let mut dp = std::ptr::null_mut();
    if f(statics, &mut dp).is_ok() {
        dp
    } else {
        std::ptr::null_mut()
    }
}

pub(crate) unsafe fn do_set_value(do_ptr: *mut c_void, dp: *mut c_void, val: *mut c_void) -> HRESULT {
    if do_ptr.is_null() || dp.is_null() {
        return E_POINTER;
    }
    let vtbl = &**(do_ptr as *const *const IDependencyObjectVtbl);
    (vtbl.set_value)(do_ptr, dp, val)
}

pub(crate) unsafe fn do_clear_value(do_ptr: *mut c_void, dp: *mut c_void) -> HRESULT {
    if do_ptr.is_null() || dp.is_null() {
        return E_POINTER;
    }
    let vtbl = &**(do_ptr as *const *const IDependencyObjectVtbl);
    (vtbl.clear_value)(do_ptr, dp)
}

pub(crate) unsafe fn do_get_value(do_ptr: *mut c_void, dp: *mut c_void) -> *mut c_void {
    if do_ptr.is_null() || dp.is_null() {
        return std::ptr::null_mut();
    }
    let vtbl = &**(do_ptr as *const *const IDependencyObjectVtbl);
    let mut out = std::ptr::null_mut();
    if (vtbl.get_value)(do_ptr, dp, &mut out).is_ok() {
        out
    } else {
        std::ptr::null_mut()
    }
}

pub(crate) unsafe fn do_read_local_value(do_ptr: *mut c_void, dp: *mut c_void) -> *mut c_void {
    if do_ptr.is_null() || dp.is_null() {
        return std::ptr::null_mut();
    }
    let vtbl = &**(do_ptr as *const *const IDependencyObjectVtbl);
    let mut out = std::ptr::null_mut();
    if (vtbl.read_local_value)(do_ptr, dp, &mut out).is_ok() {
        out
    } else {
        std::ptr::null_mut()
    }
}

// ---------- Property Changed Callback (Overwrite Guard) ----------

const PROP_FILL: u8 = 1;
const PROP_OPACITY: u8 = 2;
const PROP_VISIBILITY: u8 = 3;
const PROP_PANEL_BG: u8 = 4;
const PROP_BORDER_BG: u8 = 5;
const PROP_BORDER_BRUSH: u8 = 6;

#[repr(C)]
struct PropChangedCb {
    vtbl: *const IDependencyPropertyChangedCallbackVtbl,
    refs: AtomicU32,
    key: usize,
    kind: TargetKind,
    prop_tag: u8,
}

static PROP_CB_VTBL: IDependencyPropertyChangedCallbackVtbl =
    IDependencyPropertyChangedCallbackVtbl {
        base: IUnknownVtbl {
            query_interface: pcb_qi,
            add_ref: pcb_add_ref,
            release: pcb_release,
        },
        invoke: pcb_invoke,
    };

impl PropChangedCb {
    fn create(key: usize, kind: TargetKind, prop_tag: u8) -> *mut c_void {
        OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
        Box::into_raw(Box::new(Self {
            vtbl: &PROP_CB_VTBL,
            refs: AtomicU32::new(1),
            key,
            kind,
            prop_tag,
        })) as *mut c_void
    }
}

unsafe extern "system" fn pcb_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IDEPENDENCY_PROPERTY_CHANGED_CALLBACK {
        pcb_add_ref(this);
        *ppv = this;
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn pcb_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const PropChangedCb))
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn pcb_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const PropChangedCb);
    let prev = obj.refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut PropChangedCb));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    prev - 1
}

unsafe extern "system" fn pcb_invoke(
    this: *mut c_void,
    _sender: *mut c_void,
    _dp: *mut c_void,
) -> HRESULT {
    if is_modifying() || GLOBAL_SHUTDOWN.load(Ordering::Acquire) {
        return S_OK;
    }
    let cb = &*(this as *const PropChangedCb);
    let cb_kind = cb.kind;
    let Some(ctx) = active_context()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(Arc::clone)
    else {
        return S_OK;
    };
    if ctx.shutdown.load(Ordering::Acquire) {
        return S_OK;
    }
    let key = cb.key;
    let prop_tag = cb.prop_tag;
    let tid = GetCurrentThreadId();
    // Windows changed Fill, Opacity, or Visibility (e.g., VisualState or theme transition).
    // Capture the new Windows default, coalesce bursts, and re-apply asynchronously on the UI thread.
    let mut should_enqueue = false;
    let info: Option<(*mut c_void, *mut c_void, usize)> = UI_STATE.with(|cell| {
        let Ok(state) = cell.try_borrow() else {
            return None;
        };
        let props = state.props.as_ref()?;
        let dp = match prop_tag {
            PROP_FILL => props.shape_fill,
            PROP_OPACITY => props.ui_opacity,
            PROP_VISIBILITY => props.ui_visibility,
            PROP_PANEL_BG => props.panel_bg,
            PROP_BORDER_BG => props.border_bg,
            PROP_BORDER_BRUSH => props.border_brush,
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
    let cfg = ctx.snapshot();
    UI_STATE.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return;
        };
        if let Some(target) = state.targets.get_mut(&key) {
            if let Some(snap) = snap_opt.take() {
                let keep_existing_unset = cfg.enabled
                    && !cfg.shutdown
                    && !cfg.paused_for_fullscreen
                    && match prop_tag {
                        PROP_FILL => target.orig_fill.captured && target.orig_fill.local_unset,
                        PROP_OPACITY => {
                            target.orig_opacity.captured && target.orig_opacity.local_unset
                        }
                        PROP_VISIBILITY => {
                            target.orig_visibility.captured && target.orig_visibility.local_unset
                        }
                        PROP_PANEL_BG | PROP_BORDER_BG => {
                            target.orig_bg.captured && target.orig_bg.local_unset
                        }
                        PROP_BORDER_BRUSH => {
                            target.orig_border_brush.captured && target.orig_border_brush.local_unset
                        }
                        _ => false,
                    }
                    && !snap.local_unset;
                if !keep_existing_unset {
                    old_snap = match prop_tag {
                        PROP_FILL => Some(target.orig_fill.replace(snap)),
                        PROP_OPACITY => Some(target.orig_opacity.replace(snap)),
                        PROP_VISIBILITY => Some(target.orig_visibility.replace(snap)),
                        PROP_PANEL_BG | PROP_BORDER_BG => Some(target.orig_bg.replace(snap)),
                        PROP_BORDER_BRUSH => Some(target.orig_border_brush.replace(snap)),
                        _ => Some(snap),
                    };
                } else {
                    old_snap = Some(snap);
                }
            }
            target.applied_sig = None;
            let want_active = if cb_kind == TargetKind::OverflowFlyoutBorder {
                cfg.flyout_enabled() && !cfg.shutdown
            } else {
                cfg.enabled && !cfg.shutdown && !cfg.paused_for_fullscreen
            };
            let needs_reapply = target_kind_is_styled(cb_kind, &cfg)
                || target.tile_modified
                || target.capsule_inset_modified
                || target.panel_modified
                || target.fill_modified;
            if want_active && needs_reapply && !target.reapply_pending {
                target.reapply_pending = true;
                should_enqueue = true;
            }
        }
    });
    drop(old_snap);
    drop(snap_opt);
    if matches!(
        cb_kind,
        TargetKind::TaskButtonBg | TargetKind::SearchPillBg | TargetKind::SearchInnerBg
    )
        && cfg.enabled
        && !cfg.shutdown
        && !cfg.paused_for_fullscreen
        && matches!(
            resolve_effective_mode(cfg.mode),
            TAP_MODE_ISLANDS
                | TAP_MODE_SHELF
                | TAP_MODE_DOCK
                | TAP_MODE_NOTCH
                | TAP_MODE_TILES
        )
    {
        ctx.request_island_geom_refresh();
    }
    if should_enqueue {
        let ctx_c = Arc::clone(&ctx);
        if !ctx.enqueue_on_tid(tid, true, move || {
            UI_STATE.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    if let Some(t) = state.targets.get_mut(&key) {
                        t.reapply_pending = false;
                    }
                }
            });
            if !GLOBAL_SHUTDOWN.load(Ordering::Acquire) && !ctx_c.shutdown.load(Ordering::Acquire) {
                let latest_cfg = ctx_c.snapshot();
                let should_apply = if cb_kind == TargetKind::OverflowFlyoutBorder {
                    latest_cfg.flyout_enabled() && !latest_cfg.shutdown
                } else {
                    latest_cfg.enabled
                        && !latest_cfg.shutdown
                        && !latest_cfg.paused_for_fullscreen
                };
                if should_apply {
                    apply_target_on_ui_thread(&ctx_c, key, &latest_cfg);
                    if cb_kind == TargetKind::BgFill {
                        set_all_taskbars_swca(true);
                    }
                }
            }
        }) {
            UI_STATE.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    if let Some(t) = state.targets.get_mut(&key) {
                        t.reapply_pending = false;
                    }
                }
            });
        }
    }
    S_OK
}

// ---------- Per-UI-Thread Styling State ----------

struct ThreadProps {
    shape_fill: *mut c_void,
    shape_stroke: *mut c_void,
    shape_stroke_thickness: *mut c_void,
    rect_radius_x: *mut c_void,
    rect_radius_y: *mut c_void,
    fe_margin: *mut c_void,
    fe_width: *mut c_void,
    fe_height: *mut c_void,
    fe_max_width: *mut c_void,
    #[allow(dead_code)]
    fe_min_height: *mut c_void,
    fe_horiz_align: *mut c_void,
    ui_opacity: *mut c_void,
    ui_render_transform: *mut c_void,
    ui_visibility: *mut c_void,
    panel_bg: *mut c_void,
    grid_border_brush: *mut c_void,
    grid_border_thickness: *mut c_void,
    grid_corner_radius: *mut c_void,
    grid_padding: *mut c_void,
    sp_border_brush: *mut c_void,
    sp_border_thickness: *mut c_void,
    sp_corner_radius: *mut c_void,
    sp_padding: *mut c_void,
    border_bg: *mut c_void,
    border_brush: *mut c_void,
    border_thickness: *mut c_void,
    border_corner_radius: *mut c_void,
    #[allow(dead_code)]
    border_padding: *mut c_void,
    collapsed_box: *mut c_void,
    #[allow(dead_code)]
    horiz_center_box: *mut c_void,
    horiz_left_box: *mut c_void,
    #[allow(dead_code)]
    auto_width_box: *mut c_void,
    unset_key: usize,
    vth_statics: *mut c_void,
    layout_info_statics: *mut c_void,
}

#[derive(Clone, Copy)]
struct PropsCopy {
    shape_fill: *mut c_void,
    shape_stroke: *mut c_void,
    shape_stroke_thickness: *mut c_void,
    rect_radius_x: *mut c_void,
    rect_radius_y: *mut c_void,
    fe_margin: *mut c_void,
    fe_width: *mut c_void,
    fe_height: *mut c_void,
    fe_max_width: *mut c_void,
    #[allow(dead_code)]
    fe_min_height: *mut c_void,
    fe_horiz_align: *mut c_void,
    ui_opacity: *mut c_void,
    ui_render_transform: *mut c_void,
    ui_visibility: *mut c_void,
    panel_bg: *mut c_void,
    grid_border_brush: *mut c_void,
    grid_border_thickness: *mut c_void,
    grid_corner_radius: *mut c_void,
    grid_padding: *mut c_void,
    sp_border_brush: *mut c_void,
    sp_border_thickness: *mut c_void,
    sp_corner_radius: *mut c_void,
    sp_padding: *mut c_void,
    border_bg: *mut c_void,
    border_brush: *mut c_void,
    border_thickness: *mut c_void,
    border_corner_radius: *mut c_void,
    collapsed_box: *mut c_void,
    #[allow(dead_code)]
    horiz_center_box: *mut c_void,
    horiz_left_box: *mut c_void,
    #[allow(dead_code)]
    auto_width_box: *mut c_void,
    unset_key: usize,
    layout_info_statics: *mut c_void,
}

impl ThreadProps {
    fn copy_ptrs(&self) -> PropsCopy {
        PropsCopy {
            shape_fill: self.shape_fill,
            shape_stroke: self.shape_stroke,
            shape_stroke_thickness: self.shape_stroke_thickness,
            rect_radius_x: self.rect_radius_x,
            rect_radius_y: self.rect_radius_y,
            fe_margin: self.fe_margin,
            fe_width: self.fe_width,
            fe_height: self.fe_height,
            fe_max_width: self.fe_max_width,
            fe_min_height: self.fe_min_height,
            fe_horiz_align: self.fe_horiz_align,
            ui_opacity: self.ui_opacity,
            ui_render_transform: self.ui_render_transform,
            ui_visibility: self.ui_visibility,
            panel_bg: self.panel_bg,
            grid_border_brush: self.grid_border_brush,
            grid_border_thickness: self.grid_border_thickness,
            grid_corner_radius: self.grid_corner_radius,
            grid_padding: self.grid_padding,
            sp_border_brush: self.sp_border_brush,
            sp_border_thickness: self.sp_border_thickness,
            sp_corner_radius: self.sp_corner_radius,
            sp_padding: self.sp_padding,
            border_bg: self.border_bg,
            border_brush: self.border_brush,
            border_thickness: self.border_thickness,
            border_corner_radius: self.border_corner_radius,
            collapsed_box: self.collapsed_box,
            horiz_center_box: self.horiz_center_box,
            horiz_left_box: self.horiz_left_box,
            auto_width_box: self.auto_width_box,
            unset_key: self.unset_key,
            layout_info_statics: self.layout_info_statics,
        }
    }

    unsafe fn init() -> Option<Self> {
        let shape_st = ro_get_static("Windows.UI.Xaml.Shapes.Shape", &IID_ISHAPE_STATICS);
        let rect_st = ro_get_static("Windows.UI.Xaml.Shapes.Rectangle", &IID_IRECTANGLE_STATICS);
        let fe_st =
            ro_get_static("Windows.UI.Xaml.FrameworkElement", &IID_IFRAMEWORK_ELEMENT_STATICS);
        let ui_st = ro_get_static("Windows.UI.Xaml.UIElement", &IID_IUI_ELEMENT_STATICS);
        let panel_st = ro_get_static("Windows.UI.Xaml.Controls.Panel", &IID_IPANEL_STATICS);
        let grid_st2 = ro_get_static("Windows.UI.Xaml.Controls.Grid", &IID_IGRID_STATICS2);
        let sp_st2 = ro_get_static(
            "Windows.UI.Xaml.Controls.StackPanel",
            &IID_ISTACK_PANEL_STATICS2,
        );
        let border_st = ro_get_static("Windows.UI.Xaml.Controls.Border", &IID_IBORDER_STATICS);
        let dp_st = ro_get_static(
            "Windows.UI.Xaml.DependencyProperty",
            &IID_IDEPENDENCY_PROPERTY_STATICS,
        );
        let vth_statics = ro_get_static(
            "Windows.UI.Xaml.Media.VisualTreeHelper",
            &IID_IVISUAL_TREE_HELPER_STATICS,
        );
        let layout_info_statics = ro_get_static(
            "Windows.UI.Xaml.Controls.Primitives.LayoutInformation",
            &IID_ILAYOUT_INFORMATION_STATICS,
        );

        let shape_fill = static_get_dp(shape_st, 6);
        let shape_stroke = static_get_dp(shape_st, 7);
        let shape_stroke_thickness = static_get_dp(shape_st, 9);
        let rect_radius_x = static_get_dp(rect_st, 6);
        let rect_radius_y = static_get_dp(rect_st, 7);
        let fe_width = static_get_dp(fe_st, 10);
        let fe_height = static_get_dp(fe_st, 11);
        let fe_max_width = static_get_dp(fe_st, 13);
        let fe_min_height = static_get_dp(fe_st, 14);
        let fe_horiz_align = static_get_dp(fe_st, 16);
        let fe_margin = static_get_dp(fe_st, 18);
        let ui_opacity = static_get_dp(ui_st, 30);
        // Verified against Windows SDK 10.0.26100.0 IUIElementStatics::get_RenderTransformProperty = slot 32.
        let ui_render_transform = static_get_dp(ui_st, 32);
        let ui_visibility = static_get_dp(ui_st, 36);
        let panel_bg = static_get_dp(panel_st, 6);
        let grid_border_brush = static_get_dp(grid_st2, 6);
        let grid_border_thickness = static_get_dp(grid_st2, 7);
        let grid_corner_radius = static_get_dp(grid_st2, 8);
        let grid_padding = static_get_dp(grid_st2, 9);
        let sp_border_brush = static_get_dp(sp_st2, 6);
        let sp_border_thickness = static_get_dp(sp_st2, 7);
        let sp_corner_radius = static_get_dp(sp_st2, 8);
        let sp_padding = static_get_dp(sp_st2, 9);
        let border_brush = static_get_dp(border_st, 6);
        let border_thickness = static_get_dp(border_st, 7);
        let border_bg = static_get_dp(border_st, 8);
        let border_corner_radius = static_get_dp(border_st, 9);
        let border_padding = static_get_dp(border_st, 10);
        let unset_obj = static_get_dp(dp_st, 6);
        let unset_key = if !unset_obj.is_null() {
            let k = canonical_iunknown_key(unset_obj);
            com_release(unset_obj);
            k
        } else {
            0
        };

        for ptr in [
            shape_st, rect_st, fe_st, ui_st, panel_st, grid_st2, sp_st2, border_st, dp_st,
        ] {
            if !ptr.is_null() {
                com_release(ptr);
            }
        }

        let mut collapsed_box = std::ptr::null_mut();
        let mut horiz_center_box = std::ptr::null_mut();
        if let Some(sample) = xaml_reader_load(
            "<Border xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" Visibility=\"Collapsed\" HorizontalAlignment=\"Center\"/>",
        ) {
            let do_s = com_qi(sample, &IID_IDEPENDENCY_OBJECT);
            if !do_s.is_null() {
                collapsed_box = do_get_value(do_s, ui_visibility);
                if !fe_horiz_align.is_null() {
                    horiz_center_box = do_get_value(do_s, fe_horiz_align);
                }
                com_release(do_s);
            }
            com_release(sample);
        }
        let mut horiz_left_box = std::ptr::null_mut();
        if let Some(sample_left) = xaml_reader_load(
            "<Border xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" HorizontalAlignment=\"Left\"/>",
        ) {
            let do_l = com_qi(sample_left, &IID_IDEPENDENCY_OBJECT);
            if !do_l.is_null() {
                if !fe_horiz_align.is_null() {
                    horiz_left_box = do_get_value(do_l, fe_horiz_align);
                }
                com_release(do_l);
            }
            com_release(sample_left);
        }
        let auto_width_box = boxed_double(f64::NAN);

        if shape_fill.is_null() || ui_visibility.is_null() {
            diag_log(&format!(
                "ThreadProps::init failed: shape_fill={:?} ui_visibility={:?}",
                shape_fill, ui_visibility
            ));
            for ptr in [
                fe_min_height,
                ui_render_transform,
                panel_bg,
                grid_border_brush,
                grid_border_thickness,
                grid_corner_radius,
                grid_padding,
                sp_border_brush,
                sp_border_thickness,
                sp_corner_radius,
                sp_padding,
                border_bg,
                border_brush,
                border_thickness,
                border_corner_radius,
                border_padding,
                collapsed_box,
                horiz_center_box,
                horiz_left_box,
                auto_width_box,
                vth_statics,
                layout_info_statics,
            ] {
                if !ptr.is_null() {
                    com_release(ptr);
                }
            }
            return None;
        }
        Some(Self {
            shape_fill,
            shape_stroke,
            shape_stroke_thickness,
            rect_radius_x,
            rect_radius_y,
            fe_margin,
            fe_width,
            fe_height,
            fe_max_width,
            fe_min_height,
            fe_horiz_align,
            ui_opacity,
            ui_render_transform,
            ui_visibility,
            panel_bg,
            grid_border_brush,
            grid_border_thickness,
            grid_corner_radius,
            grid_padding,
            sp_border_brush,
            sp_border_thickness,
            sp_corner_radius,
            sp_padding,
            border_bg,
            border_brush,
            border_thickness,
            border_corner_radius,
            border_padding,
            collapsed_box,
            horiz_center_box,
            horiz_left_box,
            auto_width_box,
            unset_key,
            vth_statics,
            layout_info_statics,
        })
    }
}

impl Drop for ThreadProps {
    fn drop(&mut self) {
        unsafe {
            for ptr in [
                self.shape_fill,
                self.shape_stroke,
                self.shape_stroke_thickness,
                self.rect_radius_x,
                self.rect_radius_y,
                self.fe_margin,
                self.fe_width,
                self.fe_height,
                self.fe_max_width,
                self.fe_min_height,
                self.fe_horiz_align,
                self.ui_opacity,
                self.ui_render_transform,
                self.ui_visibility,
                self.panel_bg,
                self.grid_border_brush,
                self.grid_border_thickness,
                self.grid_corner_radius,
                self.grid_padding,
                self.sp_border_brush,
                self.sp_border_thickness,
                self.sp_corner_radius,
                self.sp_padding,
                self.border_bg,
                self.border_brush,
                self.border_thickness,
                self.border_corner_radius,
                self.border_padding,
                self.collapsed_box,
                self.horiz_center_box,
                self.horiz_left_box,
                self.auto_width_box,
                self.vth_statics,
                self.layout_info_statics,
            ] {
                if !ptr.is_null() {
                    com_release(ptr);
                }
            }
        }
    }
}

pub(crate) struct PropSnapshot {
    pub(crate) captured: bool,
    pub(crate) local_unset: bool,
    pub(crate) val: *mut c_void,
}

impl Default for PropSnapshot {
    fn default() -> Self {
        Self {
            captured: false,
            local_unset: true,
            val: std::ptr::null_mut(),
        }
    }
}

impl PropSnapshot {
    pub(crate) unsafe fn capture(
        do_iface: *mut c_void,
        dp: *mut c_void,
        unset_key: usize,
    ) -> Self {
        if do_iface.is_null() || dp.is_null() {
            return Self::default();
        }
        let local = do_read_local_value(do_iface, dp);
        let local_unset = if local.is_null() {
            true
        } else {
            let k = canonical_iunknown_key(local);
            let is_unset = unset_key != 0 && k == unset_key;
            com_release(local);
            is_unset
        };
        let val = do_get_value(do_iface, dp);
        Self {
            captured: true,
            local_unset,
            val,
        }
    }

    pub(crate) unsafe fn ensure_captured(
        &mut self,
        do_iface: *mut c_void,
        dp: *mut c_void,
        unset_key: usize,
    ) {
        if !self.captured {
            *self = Self::capture(do_iface, dp, unset_key);
        }
    }

    pub(crate) unsafe fn replace(&mut self, next: Self) -> PropSnapshot {
        std::mem::replace(self, next)
    }

    pub(crate) unsafe fn restore(
        &self,
        do_iface: *mut c_void,
        dp: *mut c_void,
        prefer_val_fallback: bool,
    ) {
        if !self.captured || do_iface.is_null() || dp.is_null() {
            return;
        }
        if self.local_unset {
            let _ = do_clear_value(do_iface, dp);
            if prefer_val_fallback && !self.val.is_null() {
                let after = do_get_value(do_iface, dp);
                let is_null = after.is_null();
                if !after.is_null() {
                    com_release(after);
                }
                if is_null {
                    let _ = do_set_value(do_iface, dp, self.val);
                }
            }
        } else if !self.val.is_null() {
            let _ = do_set_value(do_iface, dp, self.val);
        } else {
            let _ = do_clear_value(do_iface, dp);
        }
    }
}

impl Drop for PropSnapshot {
    fn drop(&mut self) {
        unsafe {
            if !self.val.is_null() {
                com_release(self.val);
                self.val = std::ptr::null_mut();
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct SmoothSlotPaintSig {
    tint_top_argb: u32,
    tint_bot_argb: u32,
    rim_top_argb: u32,
    rim_mid_argb: u32,
    rim_bot_argb: u32,
    stroke_x10: u32,
    end_y_bits: u32,
    blur_x10: u32,
    sat_x100: u32,
    is_notch: bool,
    ear_x10: u32,
}

enum SlotShadow {
    None,
    Drop {
        sprite: SpriteVisual,
        _shadow: DropShadow,
        mask_geo: CompositionRoundedRectangleGeometry,
        mask_visual: ShapeVisual,
        vis_surf: CompositionVisualSurface,
    },
    Layered {
        visual: ShapeVisual,
        geos: [CompositionRoundedRectangleGeometry; 4],
    },
}

struct SmoothGlassSlot {
    root: ContainerVisual,
    shadow: SlotShadow,
    body: ContainerVisual,
    clip_geo: CompositionRoundedRectangleGeometry,
    clip: CompositionGeometricClip,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    tint_brush: CompositionLinearGradientBrush,
    sheen: SpriteVisual,
    rim_visual: ShapeVisual,
    rim_geo: CompositionRoundedRectangleGeometry,
    rim_shape: CompositionSpriteShape,
    rim_brush: CompositionLinearGradientBrush,
    notch_rim_visual: Option<ShapeVisual>,
    notch_rim_shape: Option<CompositionSpriteShape>,
    using_notch_clip: bool,
    visible: bool,
    last_left: f32,
    last_top: f32,
    last_width: f32,
    last_height: f32,
    last_radius: f32,
    last_paint_sig: Option<SmoothSlotPaintSig>,
}

struct IslandCompCapsule {
    elem_insp: *mut c_void,
    visual: Visual,
    root: ContainerVisual,
    primary: SmoothGlassSlot,
    tray: SmoothGlassSlot,
    tiles: HashMap<usize, SmoothGlassSlot>,
    attached: bool,
}

const IID_IGEOMETRY_SOURCE_2D: GUID = GUID::from_u128(0xCAFF7902_670C_4181_A624_DA977203B845);
const IID_IGEOMETRY_SOURCE_2D_INTEROP: GUID =
    GUID::from_u128(0x0657AF73_53FD_47CF_84FF_C8492D2A80A3);

#[repr(C)]
struct IGeometrySource2DInteropVtbl {
    base: IUnknownVtbl,
    get_geometry: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    try_get_geometry_using_factory:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct D2dGeometrySource {
    src_vtbl: *const IInspectableVtbl,
    interop_vtbl: *const IGeometrySource2DInteropVtbl,
    refs: AtomicU32,
    geometry: ID2D1Geometry,
}

static GEOM_SRC_VTBL: IInspectableVtbl = IInspectableVtbl {
    base: IUnknownVtbl {
        query_interface: geom_src_qi,
        add_ref: geom_src_add_ref,
        release: geom_src_release,
    },
    get_iids: d2d_effect_get_iids,
    get_runtime_class_name: d2d_effect_get_runtime_class_name,
    get_trust_level: d2d_effect_get_trust_level,
};

static GEOM_INTEROP_VTBL: IGeometrySource2DInteropVtbl = IGeometrySource2DInteropVtbl {
    base: IUnknownVtbl {
        query_interface: geom_interop_qi,
        add_ref: geom_interop_add_ref,
        release: geom_interop_release,
    },
    get_geometry: geom_interop_get_geometry,
    try_get_geometry_using_factory: geom_interop_try_get_geometry,
};

unsafe fn create_d2d_geometry_source(geometry: ID2D1Geometry) -> IGeometrySource2D {
    OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
    let raw = Box::into_raw(Box::new(D2dGeometrySource {
        src_vtbl: &GEOM_SRC_VTBL,
        interop_vtbl: &GEOM_INTEROP_VTBL,
        refs: AtomicU32::new(1),
        geometry,
    }));
    IGeometrySource2D::from_raw(raw.cast())
}

unsafe extern "system" fn geom_src_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IINSPECTABLE || id == IID_IGEOMETRY_SOURCE_2D {
        geom_src_add_ref(this);
        *ppv = this;
        S_OK
    } else if id == IID_IGEOMETRY_SOURCE_2D_INTEROP {
        geom_src_add_ref(this);
        let obj = this as *mut D2dGeometrySource;
        *ppv = std::ptr::addr_of_mut!((*obj).interop_vtbl).cast();
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn geom_src_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const D2dGeometrySource))
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn geom_src_release(this: *mut c_void) -> u32 {
    let prev = (&*(this as *const D2dGeometrySource))
        .refs
        .fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut D2dGeometrySource));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    prev - 1
}

unsafe extern "system" fn geom_interop_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dGeometrySource, interop_vtbl));
    geom_src_qi(base.cast(), riid, ppv)
}

unsafe extern "system" fn geom_interop_add_ref(this: *mut c_void) -> u32 {
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dGeometrySource, interop_vtbl));
    geom_src_add_ref(base.cast())
}

unsafe extern "system" fn geom_interop_release(this: *mut c_void) -> u32 {
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dGeometrySource, interop_vtbl));
    geom_src_release(base.cast())
}

unsafe extern "system" fn geom_interop_get_geometry(
    this: *mut c_void,
    out: *mut *mut c_void,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dGeometrySource, interop_vtbl));
    let obj = &*(base as *const D2dGeometrySource);
    *out = obj.geometry.clone().into_raw();
    S_OK
}

unsafe extern "system" fn geom_interop_try_get_geometry(
    this: *mut c_void,
    _factory: *mut c_void,
    out: *mut *mut c_void,
) -> HRESULT {
    geom_interop_get_geometry(this, out)
}

/// Lazily loads `d2d1.dll!D2D1CreateFactory` per thread so `LiteWallpaper.TaskbarTap.dll`
/// keeps zero static `d2d1.dll` PE imports and never hands out dangling stack pointers.
fn d2d_factory() -> Option<ID2D1Factory> {
    thread_local! {
        static FACTORY: RefCell<Option<Option<ID2D1Factory>>> = const { RefCell::new(None) };
    }
    FACTORY.with(|cell| {
        let mut slot = cell.try_borrow_mut().ok()?;
        if let Some(ref cached) = *slot {
            return cached.clone();
        }
        let created = unsafe {
            type CreateFactoryFn = unsafe extern "system" fn(
                u32,
                *const GUID,
                *const c_void,
                *mut *mut c_void,
            ) -> HRESULT;
            let hmod = LoadLibraryW(windows::core::w!("d2d1.dll")).ok()?;
            let p = GetProcAddress(hmod, PCSTR(c"D2D1CreateFactory".as_ptr().cast()))?;
            let create_fn: CreateFactoryFn = std::mem::transmute(p as usize);
            let mut raw = std::ptr::null_mut();
            // D2D1_FACTORY_TYPE_SINGLE_THREADED = 0 (thread-local factory)
            let hr = create_fn(0, &ID2D1Factory::IID, std::ptr::null(), &mut raw);
            if hr.is_ok() && !raw.is_null() {
                Some(ID2D1Factory::from_raw(raw))
            } else {
                None
            }
        };
        *slot = Some(created.clone());
        created
    })
}

unsafe fn build_bottom_notch_path(
    factory: &ID2D1Factory,
    left: f32,
    top: f32,
    width: f32,
    bottom: f32,
    top_r: f32,
    ear: f32,
    closed: bool,
) -> Option<ID2D1PathGeometry> {
    let x0 = left;
    let x1 = (left + width).max(x0 + 8.0);
    let y0 = top;
    let y1 = bottom.max(y0 + 16.0);
    let h = y1 - y0;
    let ear = ear.clamp(4.0, 22.0).min(h * 0.65);
    let r = top_r.clamp(4.0, (h - ear * 0.45).max(4.0)).min(width * 0.42);
    let geom = factory.CreatePathGeometry().ok()?;
    let sink = geom.Open().ok()?;
    sink.BeginFigure(
        Vector2::new(x0 - ear, y1),
        if closed {
            D2D1_FIGURE_BEGIN_FILLED
        } else {
            D2D1_FIGURE_BEGIN_HOLLOW
        },
    );
    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
        point1: Vector2::new(x0 - ear * 0.34, y1),
        point2: Vector2::new(x0, y1 - ear * 0.28),
        point3: Vector2::new(x0, y1 - ear),
    });
    sink.AddLine(Vector2::new(x0, (y0 + r).min(y1 - ear)));
    sink.AddArc(&D2D1_ARC_SEGMENT {
        point: Vector2::new(x0 + r, y0),
        size: D2D_SIZE_F {
            width: r,
            height: r,
        },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    });
    sink.AddLine(Vector2::new(x1 - r, y0));
    sink.AddArc(&D2D1_ARC_SEGMENT {
        point: Vector2::new(x1, (y0 + r).min(y1 - ear)),
        size: D2D_SIZE_F {
            width: r,
            height: r,
        },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    });
    sink.AddLine(Vector2::new(x1, y1 - ear));
    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
        point1: Vector2::new(x1, y1 - ear * 0.28),
        point2: Vector2::new(x1 + ear * 0.34, y1),
        point3: Vector2::new(x1 + ear, y1),
    });
    sink.EndFigure(if closed {
        D2D1_FIGURE_END_CLOSED
    } else {
        D2D1_FIGURE_END_OPEN
    });
    sink.Close().ok()?;
    Some(geom)
}

unsafe fn set_gradient_stops(
    compositor: &Compositor,
    brush: &CompositionLinearGradientBrush,
    stops: &[(f32, Color)],
) {
    let Ok(col) = brush.ColorStops() else {
        return;
    };
    let _ = col.Clear();
    for &(off, color) in stops {
        if let Ok(s) = compositor.CreateColorGradientStopWithOffsetAndColor(off, color) {
            let _ = col.Append(&s);
        }
    }
}

unsafe fn build_smooth_backdrop_brush(
    compositor: &Compositor,
    blur_sigma: f32,
    saturation: f32,
) -> Option<CompositionBrush> {
    let factory_key: EffectFactoryKey = (1, blur_sigma.to_bits(), saturation.to_bits(), 0, 0);
    let cached = UI_STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|s| s.effect_factories.get(&factory_key).cloned())
    });
    let factory = if let Some(f) = cached {
        f
    } else {
        let src_param = CompositionEffectSourceParameter::Create(&HSTRING::from("Backdrop")).ok()?;
        let src_iface: IGraphicsEffectSource = src_param.cast().ok()?;
        let src_ptr = src_iface.as_raw();

        let p_sigma = pv_f32(blur_sigma)?;
        let p_opt = pv_u32(1)?; // BALANCED
        let p_border = pv_u32(1)?; // HARD
        let blur_node = D2dEffectNode::create(
            CLSID_D2D1_GAUSSIAN_BLUR,
            vec![p_sigma, p_opt, p_border],
            &[src_ptr],
        );

        let p_sat = pv_f32(saturation.clamp(0.0, 2.0));
        let Some(p_sat) = p_sat else {
            com_release(blur_node);
            return None;
        };
        let sat_node = D2dEffectNode::create(
            CLSID_D2D1_SATURATION,
            vec![p_sat],
            &[blur_node],
        );
        com_release(blur_node);

        let effect = IGraphicsEffect::from_raw(sat_node);
        let built = compositor.CreateEffectFactory(&effect).ok()?;
        if let Ok(status) = built.LoadStatus() {
            if !matches!(
                status,
                CompositionEffectFactoryLoadStatus::Success
                    | CompositionEffectFactoryLoadStatus::Pending
            ) {
                return None;
            }
        }
        UI_STATE.with(|cell| {
            if let Ok(mut st) = cell.try_borrow_mut() {
                if st.effect_factories.len() >= 16 {
                    st.effect_factories.clear();
                }
                st.effect_factories.insert(factory_key, built.clone());
            }
        });
        built
    };
    let eb = factory.CreateBrush().ok()?;
    let bd = compositor.CreateBackdropBrush().ok()?;
    eb.SetSourceParameter(&HSTRING::from("Backdrop"), &bd).ok()?;
    eb.cast::<CompositionBrush>().ok()
}

unsafe fn create_slot_shadow(compositor: &Compositor) -> Option<SlotShadow> {
    // Primary: real GPU DropShadow masked by a filled white rounded-rect VisualSurface.
    let drop_res = (|| -> windows::core::Result<SlotShadow> {
        let mask_visual = compositor.CreateShapeVisual()?;
        let mask_geo = compositor.CreateRoundedRectangleGeometry()?;
        let mask_shape = compositor.CreateSpriteShapeWithGeometry(&mask_geo)?;
        let white = compositor.CreateColorBrushWithColor(Color {
            A: 255,
            R: 255,
            G: 255,
            B: 255,
        })?;
        mask_shape.SetFillBrush(&white)?;
        mask_visual.Shapes()?.Append(&mask_shape)?;

        let vis_surf = compositor.CreateVisualSurface()?;
        vis_surf.SetSourceVisual(&mask_visual)?;
        let mask_brush = compositor.CreateSurfaceBrushWithSurface(&vis_surf)?;

        let shadow = compositor.CreateDropShadow()?;
        shadow.SetColor(Color {
            A: 255,
            R: 0,
            G: 0,
            B: 0,
        })?;
        shadow.SetBlurRadius(11.0)?;
        shadow.SetOpacity(0.44)?;
        shadow.SetOffset(Vector3::new(0.0, 2.0, 0.0))?;
        shadow.SetMask(&mask_brush)?;

        let sprite = compositor.CreateSpriteVisual()?;
        sprite.SetShadow(&shadow)?;
        Ok(SlotShadow::Drop {
            sprite,
            _shadow: shadow,
            mask_geo,
            mask_visual,
            vis_surf,
        })
    })();
    if let Ok(s) = drop_res {
        return Some(s);
    }

    // Fallback: 4 concentric soft rounded-rect shadow layers when CreateVisualSurface is unavailable.
    let visual = compositor.CreateShapeVisual().ok()?;
    visual.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0)).ok()?;
    let shapes = visual.Shapes().ok()?;
    const ALPHAS: [u8; 4] = [20, 32, 46, 72];
    let mut geos = Vec::with_capacity(4);
    for a in ALPHAS {
        let geo = compositor.CreateRoundedRectangleGeometry().ok()?;
        let shape = compositor.CreateSpriteShapeWithGeometry(&geo).ok()?;
        let brush = compositor
            .CreateColorBrushWithColor(Color {
                A: a,
                R: 0,
                G: 0,
                B: 0,
            })
            .ok()?;
        shape.SetFillBrush(&brush).ok()?;
        shapes.Append(&shape).ok()?;
        geos.push(geo);
    }
    let arr: [CompositionRoundedRectangleGeometry; 4] = geos.try_into().ok()?;
    Some(SlotShadow::Layered { visual, geos: arr })
}

impl SmoothGlassSlot {
    unsafe fn create(compositor: &Compositor) -> Option<Self> {
        Self::create_with_shadow(compositor, true)
    }

    unsafe fn create_with_shadow(compositor: &Compositor, with_shadow: bool) -> Option<Self> {
        let root = compositor.CreateContainerVisual().ok()?;
        root.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0)).ok()?;
        root.SetIsVisible(false).ok()?;

        let shadow = if with_shadow {
            create_slot_shadow(compositor)?
        } else {
            SlotShadow::None
        };
        let body = compositor.CreateContainerVisual().ok()?;
        body.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0)).ok()?;
        let clip_geo = compositor.CreateRoundedRectangleGeometry().ok()?;
        let clip = compositor.CreateGeometricClipWithGeometry(&clip_geo).ok()?;
        body.SetClip(&clip).ok()?;

        let backdrop = compositor.CreateSpriteVisual().ok()?;
        let tint = compositor.CreateSpriteVisual().ok()?;
        let tint_brush = compositor.CreateLinearGradientBrush().ok()?;
        tint_brush
            .SetMappingMode(CompositionMappingMode::Relative)
            .ok()?;
        tint_brush.SetStartPoint(Vector2::new(0.0, 0.0)).ok()?;
        tint_brush.SetEndPoint(Vector2::new(0.0, 1.0)).ok()?;
        tint.SetBrush(&tint_brush).ok()?;

        let sheen = compositor.CreateSpriteVisual().ok()?;
        let sheen_brush = compositor.CreateLinearGradientBrush().ok()?;
        sheen_brush
            .SetMappingMode(CompositionMappingMode::Relative)
            .ok()?;
        sheen_brush.SetStartPoint(Vector2::new(0.0, 0.0)).ok()?;
        sheen_brush.SetEndPoint(Vector2::new(0.0, 1.0)).ok()?;
        set_gradient_stops(
            compositor,
            &sheen_brush,
            &[
                (0.0, Color { A: 18, R: 255, G: 255, B: 255 }),
                (0.36, Color { A: 0, R: 255, G: 255, B: 255 }),
            ],
        );
        sheen.SetBrush(&sheen_brush).ok()?;

        let body_kids = body.Children().ok()?;
        body_kids.InsertAtTop(&backdrop).ok()?;
        body_kids.InsertAtTop(&tint).ok()?;
        body_kids.InsertAtTop(&sheen).ok()?;

        let rim_visual = compositor.CreateShapeVisual().ok()?;
        rim_visual
            .SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))
            .ok()?;
        let rim_geo = compositor.CreateRoundedRectangleGeometry().ok()?;
        let rim_shape = compositor.CreateSpriteShapeWithGeometry(&rim_geo).ok()?;
        let rim_brush = compositor.CreateLinearGradientBrush().ok()?;
        rim_brush
            .SetMappingMode(CompositionMappingMode::Relative)
            .ok()?;
        rim_brush.SetStartPoint(Vector2::new(0.0, 0.0)).ok()?;
        rim_brush.SetEndPoint(Vector2::new(0.0, 1.0)).ok()?;
        rim_shape.SetStrokeBrush(&rim_brush).ok()?;
        rim_shape.SetStrokeThickness(1.0).ok()?;
        rim_visual.Shapes().ok()?.Append(&rim_shape).ok()?;

        let kids = root.Children().ok()?;
        match &shadow {
            SlotShadow::None => {}
            SlotShadow::Drop { sprite, .. } => {
                kids.InsertAtTop(sprite).ok()?;
            }
            SlotShadow::Layered { visual, .. } => {
                kids.InsertAtTop(visual).ok()?;
            }
        }
        kids.InsertAtTop(&body).ok()?;
        kids.InsertAtTop(&rim_visual).ok()?;

        Some(Self {
            root,
            shadow,
            body,
            clip_geo,
            clip,
            backdrop,
            tint,
            tint_brush,
            sheen,
            rim_visual,
            rim_geo,
            rim_shape,
            rim_brush,
            notch_rim_visual: None,
            notch_rim_shape: None,
            using_notch_clip: false,
            visible: false,
            last_left: 0.0,
            last_top: 0.0,
            last_width: 0.0,
            last_height: 0.0,
            last_radius: 0.0,
            last_paint_sig: None,
        })
    }

    unsafe fn set_shadow_visible(&self, vis: bool) {
        match &self.shadow {
            SlotShadow::None => {}
            SlotShadow::Drop { sprite, .. } => {
                let _ = sprite.SetIsVisible(vis);
            }
            SlotShadow::Layered { visual, .. } => {
                let _ = visual.SetIsVisible(vis);
            }
        }
    }

    unsafe fn hide(&mut self) {
        if self.visible {
            let _ = self.root.SetIsVisible(false);
            self.visible = false;
        }
        self.last_width = 0.0;
    }

    unsafe fn stop_anims(&self) {
        let off = HSTRING::from("Offset");
        let sz = HSTRING::from("Size");
        let _ = self.clip_geo.StopAnimation(&off);
        let _ = self.clip_geo.StopAnimation(&sz);
        let _ = self.rim_geo.StopAnimation(&off);
        let _ = self.rim_geo.StopAnimation(&sz);
        let _ = self.backdrop.StopAnimation(&off);
        let _ = self.backdrop.StopAnimation(&sz);
        let _ = self.tint.StopAnimation(&off);
        let _ = self.tint.StopAnimation(&sz);
        let _ = self.sheen.StopAnimation(&off);
        let _ = self.sheen.StopAnimation(&sz);
        if let SlotShadow::Drop { sprite, mask_geo, .. } = &self.shadow {
            let _ = sprite.StopAnimation(&off);
            let _ = sprite.StopAnimation(&sz);
            let _ = mask_geo.StopAnimation(&sz);
        }
    }

    unsafe fn update(
        &mut self,
        compositor: &Compositor,
        left: f32,
        top: f32,
        width: f32,
        height: f32,
        radius: f32,
        tint_top_argb: u32,
        tint_bot_argb: u32,
        rim_top_argb: u32,
        rim_mid_argb: u32,
        rim_bot_argb: u32,
        stroke_px: f32,
        end_y: f32,
        blur_sigma: f32,
        saturation: f32,
        animate: bool,
        notch_ear: Option<f32>,
    ) -> bool {
        let is_notch = notch_ear.is_some();
        let ear_val = notch_ear.unwrap_or(0.0);
        let paint_sig = SmoothSlotPaintSig {
            tint_top_argb,
            tint_bot_argb,
            rim_top_argb,
            rim_mid_argb,
            rim_bot_argb,
            stroke_x10: (stroke_px * 10.0).round().max(0.0) as u32,
            end_y_bits: end_y.to_bits(),
            blur_x10: (blur_sigma * 10.0).round().max(0.0) as u32,
            sat_x100: (saturation * 100.0).round().max(0.0) as u32,
            is_notch,
            ear_x10: (ear_val * 10.0).round().max(0.0) as u32,
        };
        let is_first = self.last_width < 1.0 || self.last_paint_sig.is_none();
        if self.last_paint_sig != Some(paint_sig) {
            if let Some(bd_brush) = build_smooth_backdrop_brush(compositor, blur_sigma, saturation) {
                let _ = self.backdrop.SetBrush(&bd_brush);
            } else if let Ok(fb) = compositor.CreateColorBrushWithColor(argb_to_winrt_color(tint_bot_argb)) {
                let _ = self.backdrop.SetBrush(&fb);
            }
            set_gradient_stops(
                compositor,
                &self.tint_brush,
                &[
                    (0.0, argb_to_winrt_color(tint_top_argb)),
                    (1.0, argb_to_winrt_color(tint_bot_argb)),
                ],
            );
            set_gradient_stops(
                compositor,
                &self.rim_brush,
                &[
                    (0.0, argb_to_winrt_color(rim_top_argb)),
                    (0.42, argb_to_winrt_color(rim_mid_argb)),
                    (1.0, argb_to_winrt_color(rim_bot_argb)),
                ],
            );
            let _ = self.rim_brush.SetEndPoint(Vector2::new(0.0, end_y));
            let _ = self.rim_shape.SetStrokeThickness(stroke_px.max(0.5));
            self.last_paint_sig = Some(paint_sig);
        }

        if let Some(ear) = notch_ear {
            let applied_notch = (|| -> Option<()> {
                let f = d2d_factory()?;
                let clip_d2d = build_bottom_notch_path(&f, left, top, width, top + height, radius, ear, true)?;
                let clip_src = create_d2d_geometry_source(clip_d2d.cast().ok()?);
                let clip_path = CompositionPath::Create(&clip_src).ok()?;
                let clip_comp_geo = compositor.CreatePathGeometryWithPath(&clip_path).ok()?;
                let notch_clip = compositor
                    .CreateGeometricClipWithGeometry(&clip_comp_geo)
                    .ok()?;

                let rim_d2d = build_bottom_notch_path(
                    &f,
                    left + 0.5,
                    top + 0.5,
                    (width - 1.0).max(8.0),
                    top + height,
                    (radius - 0.5).max(4.0),
                    ear,
                    false,
                )?;
                let rim_src = create_d2d_geometry_source(rim_d2d.cast().ok()?);
                let rim_path = CompositionPath::Create(&rim_src).ok()?;
                let rim_comp_geo = compositor.CreatePathGeometryWithPath(&rim_path).ok()?;

                if self.notch_rim_visual.is_none() || self.notch_rim_shape.is_none() {
                    let nv = compositor.CreateShapeVisual().ok()?;
                    nv.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0)).ok()?;
                    let ns = compositor.CreateSpriteShape().ok()?;
                    nv.Shapes().ok()?.Append(&ns).ok()?;
                    self.root.Children().ok()?.InsertAtTop(&nv).ok()?;
                    self.notch_rim_visual = Some(nv);
                    self.notch_rim_shape = Some(ns);
                }
                let ns = self.notch_rim_shape.as_ref()?;
                let nv = self.notch_rim_visual.as_ref()?;
                ns.SetGeometry(&rim_comp_geo).ok()?;
                ns.SetStrokeBrush(&self.rim_brush).ok()?;
                ns.SetStrokeThickness(stroke_px.max(0.5)).ok()?;
                nv.SetIsVisible(true).ok()?;

                self.stop_anims();
                self.body.SetClip(&notch_clip).ok()?;
                let _ = self.rim_visual.SetIsVisible(false);
                self.set_shadow_visible(false);
                self.using_notch_clip = true;

                let full_off = Vector3::new((left - ear).max(0.0), top, 0.0);
                let full_sz = Vector2::new(width + ear * 2.0, height);
                for sp in [&self.backdrop, &self.tint, &self.sheen] {
                    let _ = sp.SetOffset(full_off);
                    let _ = sp.SetSize(full_sz);
                }
                Some(())
            })();
            if applied_notch.is_some() {
                if !self.visible {
                    let _ = self.root.SetIsVisible(true);
                    self.visible = true;
                }
                self.last_left = left;
                self.last_top = top;
                self.last_width = width;
                self.last_height = height;
                self.last_radius = radius;
                return true;
            }
            diag_log("Notch CompositionPathGeometry unavailable -> falling back to rounded clip");
        }
        if self.using_notch_clip {
            let _ = self.body.SetClip(&self.clip);
            if let Some(ref nv) = self.notch_rim_visual {
                let _ = nv.SetIsVisible(false);
            }
            let _ = self.rim_visual.SetIsVisible(true);
            self.set_shadow_visible(true);
            self.using_notch_clip = false;
        }

        let off2 = Vector2::new(left, top);
        let sz2 = Vector2::new(width, height);
        let off3 = Vector3::new(left, top, 0.0);
        let rad2 = Vector2::new(radius, radius);
        let rim_off = Vector2::new(left + 0.5, top + 0.5);
        let rim_sz = Vector2::new((width - 1.0).max(0.0), (height - 1.0).max(0.0));
        let rim_r = (radius - 0.5).max(0.0);
        let rim_rad2 = Vector2::new(rim_r, rim_r);

        let delta = (self.last_left - left).abs()
            + (self.last_top - top).abs()
            + (self.last_width - width).abs()
            + (self.last_height - height).abs();

        if is_first || !animate || delta < 0.5 {
            self.stop_anims();
            if self.clip_geo.SetOffset(off2).is_err()
                || self.clip_geo.SetSize(sz2).is_err()
                || self.clip_geo.SetCornerRadius(rad2).is_err()
            {
                return false;
            }
            let _ = self.rim_geo.SetOffset(rim_off);
            let _ = self.rim_geo.SetSize(rim_sz);
            let _ = self.rim_geo.SetCornerRadius(rim_rad2);
            for sp in [&self.backdrop, &self.tint, &self.sheen] {
                let _ = sp.SetOffset(off3);
                let _ = sp.SetSize(sz2);
            }
            match &self.shadow {
                SlotShadow::None => {}
                SlotShadow::Drop {
                    sprite,
                    mask_geo,
                    mask_visual,
                    vis_surf,
                    ..
                } => {
                    let _ = sprite.SetOffset(off3);
                    let _ = sprite.SetSize(sz2);
                    let _ = mask_visual.SetSize(sz2);
                    let _ = vis_surf.SetSourceSize(sz2);
                    let _ = mask_geo.SetOffset(Vector2::new(0.0, 0.0));
                    let _ = mask_geo.SetSize(sz2);
                    let _ = mask_geo.SetCornerRadius(rad2);
                }
                SlotShadow::Layered { geos, .. } => {
                    const LAYERS: [(f32, f32); 4] = [
                        (7.0, 3.6),
                        (4.8, 2.8),
                        (2.8, 2.0),
                        (0.8, 1.4),
                    ];
                    for (geo, &(exp, dy)) in geos.iter().zip(LAYERS.iter()) {
                        let _ = geo.SetOffset(Vector2::new(left - exp, top - exp * 0.4 + dy));
                        let _ = geo.SetSize(Vector2::new(width + exp * 2.0, height + exp * 1.15));
                        let r_l = radius + exp;
                        let _ = geo.SetCornerRadius(Vector2::new(r_l, r_l));
                    }
                }
            }
        } else {
            let anim_res = (|| -> windows::core::Result<()> {
                let easing = compositor.CreateCubicBezierEasingFunction(
                    Vector2::new(0.20, 1.0),
                    Vector2::new(0.32, 1.0),
                )?;
                let dur = TimeSpan { Duration: 2_200_000 };
                let anim_v2 = |target: Vector2| -> windows::core::Result<_> {
                    let a = compositor.CreateVector2KeyFrameAnimation()?;
                    a.SetDuration(dur)?;
                    a.InsertKeyFrameWithEasingFunction(1.0, target, &easing)?;
                    Ok(a)
                };
                let anim_v3 = |target: Vector3| -> windows::core::Result<_> {
                    let a = compositor.CreateVector3KeyFrameAnimation()?;
                    a.SetDuration(dur)?;
                    a.InsertKeyFrameWithEasingFunction(1.0, target, &easing)?;
                    Ok(a)
                };
                let h_off = HSTRING::from("Offset");
                let h_sz = HSTRING::from("Size");
                let a_off2 = anim_v2(off2)?;
                let a_sz2 = anim_v2(sz2)?;
                let a_off3 = anim_v3(off3)?;
                let a_rim_off = anim_v2(rim_off)?;
                let a_rim_sz = anim_v2(rim_sz)?;
                self.clip_geo.StartAnimation(&h_off, &a_off2)?;
                self.clip_geo.StartAnimation(&h_sz, &a_sz2)?;
                self.rim_geo.StartAnimation(&h_off, &a_rim_off)?;
                self.rim_geo.StartAnimation(&h_sz, &a_rim_sz)?;
                for sp in [&self.backdrop, &self.tint, &self.sheen] {
                    sp.StartAnimation(&h_off, &a_off3)?;
                    sp.StartAnimation(&h_sz, &a_sz2)?;
                }
                match &self.shadow {
                    SlotShadow::None => {}
                    SlotShadow::Drop {
                        sprite,
                        mask_geo,
                        mask_visual,
                        vis_surf,
                        ..
                    } => {
                        let env_sz = Vector2::new(
                            width.max(self.last_width),
                            height.max(self.last_height),
                        );
                        mask_visual.SetSize(env_sz)?;
                        vis_surf.SetSourceSize(env_sz)?;
                        sprite.StartAnimation(&h_off, &a_off3)?;
                        sprite.StartAnimation(&h_sz, &a_sz2)?;
                        mask_geo.StartAnimation(&h_sz, &a_sz2)?;
                        mask_geo.SetCornerRadius(rad2)?;
                    }
                    SlotShadow::Layered { geos, .. } => {
                        const LAYERS: [(f32, f32); 4] = [
                            (7.0, 3.6),
                            (4.8, 2.8),
                            (2.8, 2.0),
                            (0.8, 1.4),
                        ];
                        for (geo, &(exp, dy)) in geos.iter().zip(LAYERS.iter()) {
                            let lo = anim_v2(Vector2::new(left - exp, top - exp * 0.4 + dy))?;
                            let ls = anim_v2(Vector2::new(width + exp * 2.0, height + exp * 1.15))?;
                            let _ = geo.StartAnimation(&h_off, &lo);
                            let _ = geo.StartAnimation(&h_sz, &ls);
                            let r_l = radius + exp;
                            let _ = geo.SetCornerRadius(Vector2::new(r_l, r_l));
                        }
                    }
                }
                Ok(())
            })();
            if anim_res.is_err() {
                let _ = self.clip_geo.SetOffset(off2);
                let _ = self.clip_geo.SetSize(sz2);
                let _ = self.rim_geo.SetOffset(rim_off);
                let _ = self.rim_geo.SetSize(rim_sz);
                for sp in [&self.backdrop, &self.tint, &self.sheen] {
                    let _ = sp.SetOffset(off3);
                    let _ = sp.SetSize(sz2);
                }
            }
            if (self.last_radius - radius).abs() >= 0.25 {
                let _ = self.clip_geo.SetCornerRadius(rad2);
                let _ = self.rim_geo.SetCornerRadius(rim_rad2);
            }
        }

        if !self.visible {
            let _ = self.root.SetIsVisible(true);
            self.visible = true;
        }
        self.last_left = left;
        self.last_top = top;
        self.last_width = width;
        self.last_height = height;
        self.last_radius = radius;
        true
    }
}

fn argb_to_winrt_color(argb: u32) -> Color {
    Color {
        A: ((argb >> 24) & 0xFF) as u8,
        R: ((argb >> 16) & 0xFF) as u8,
        G: ((argb >> 8) & 0xFF) as u8,
        B: (argb & 0xFF) as u8,
    }
}

unsafe fn element_get_visual(insp: *mut c_void) -> Option<Visual> {
    if insp.is_null() {
        return None;
    }
    let ui_elem = com_qi(insp, &IID_IUI_ELEMENT);
    if ui_elem.is_null() {
        return None;
    }
    let statics = ro_get_static(
        "Windows.UI.Xaml.Hosting.ElementCompositionPreview",
        &IID_IELEMENT_COMPOSITION_PREVIEW_STATICS,
    );
    if statics.is_null() {
        com_release(ui_elem);
        return None;
    }
    type GetVisFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
    let get_vis: GetVisFn = vtable_slot(statics, 6);
    let mut vis_raw = std::ptr::null_mut();
    let hr = get_vis(statics, ui_elem, &mut vis_raw);
    com_release(statics);
    com_release(ui_elem);
    if hr.is_err() || vis_raw.is_null() {
        return None;
    }
    Some(Visual::from_raw(vis_raw))
}

unsafe fn element_set_child_visual(insp: *mut c_void, child: Option<&Visual>) -> bool {
    if insp.is_null() {
        return false;
    }
    let ui_elem = com_qi(insp, &IID_IUI_ELEMENT);
    if ui_elem.is_null() {
        return false;
    }
    let statics = ro_get_static(
        "Windows.UI.Xaml.Hosting.ElementCompositionPreview",
        &IID_IELEMENT_COMPOSITION_PREVIEW_STATICS,
    );
    if statics.is_null() {
        com_release(ui_elem);
        return false;
    }
    type SetChildVisFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT;
    let set_vis: SetChildVisFn = vtable_slot(statics, 8);
    let child_raw = child
        .map(windows::core::Interface::as_raw)
        .unwrap_or(std::ptr::null_mut());
    let hr = set_vis(statics, ui_elem, child_raw);
    com_release(statics);
    com_release(ui_elem);
    hr.is_ok()
}

impl IslandCompCapsule {
    unsafe fn create(elem_insp: *mut c_void) -> Option<Self> {
        let visual = element_get_visual(elem_insp)?;
        let compositor = visual.Compositor().ok()?;
        let root = compositor.CreateContainerVisual().ok()?;
        root.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0)).ok()?;
        let primary = SmoothGlassSlot::create(&compositor)?;
        let tray = SmoothGlassSlot::create(&compositor)?;
        let kids = root.Children().ok()?;
        kids.InsertAtTop(&primary.root).ok()?;
        kids.InsertAtTop(&tray.root).ok()?;
        Some(Self {
            elem_insp,
            visual,
            root,
            primary,
            tray,
            tiles: HashMap::new(),
            attached: false,
        })
    }

    unsafe fn ensure_attached(&mut self) -> bool {
        if self.attached {
            return true;
        }
        // Keep outer visual unclipped so real 3D floating drop shadows spill cleanly outside pills.
        let _ = self.visual.SetClip(None::<&CompositionClip>);
        if let Ok(rv) = self.root.cast::<Visual>() {
            if element_set_child_visual(self.elem_insp, Some(&rv)) {
                self.attached = true;
                return true;
            }
        }
        false
    }

    unsafe fn hide_tiles(&mut self) {
        if let Ok(kids) = self.root.Children() {
            for (_, mut slot) in self.tiles.drain() {
                slot.stop_anims();
                slot.hide();
                let _ = kids.Remove(&slot.root);
            }
        } else {
            for slot in self.tiles.values_mut() {
                slot.stop_anims();
                slot.hide();
            }
            self.tiles.clear();
        }
    }

    unsafe fn clear(&mut self) {
        self.primary.stop_anims();
        self.tray.stop_anims();
        self.primary.hide();
        self.tray.hide();
        self.hide_tiles();
        let _ = self.visual.SetClip(None::<&CompositionClip>);
        if self.attached {
            let _ = element_set_child_visual(self.elem_insp, None);
            self.attached = false;
        }
    }
}

struct TrackedTarget {
    key: usize,
    kind: TargetKind,
    insp: *mut c_void,
    do_iface: *mut c_void,
    do2_iface: *mut c_void,
    layout_fe: *mut c_void,
    layout_token: i64,
    cb_tokens: Vec<(*mut c_void, i64)>,
    orig_fill: PropSnapshot,
    orig_opacity: PropSnapshot,
    orig_stroke: PropSnapshot,
    orig_stroke_thickness: PropSnapshot,
    orig_radius_x: PropSnapshot,
    orig_radius_y: PropSnapshot,
    orig_margin: PropSnapshot,
    orig_visibility: PropSnapshot,
    orig_bg: PropSnapshot,
    orig_border_brush: PropSnapshot,
    orig_border_thickness: PropSnapshot,
    orig_corner_radius: PropSnapshot,
    orig_padding: PropSnapshot,
    orig_width: PropSnapshot,
    orig_height: PropSnapshot,
    orig_horiz_align: PropSnapshot,
    fill_modified: bool,
    opacity_modified: bool,
    border_modified: bool,
    floating_modified: bool,
    vis_modified: bool,
    panel_modified: bool,
    frame_modified: bool,
    tile_modified: bool,
    capsule_inset_modified: bool,
    orig_theme: Option<i32>,
    theme_modified: bool,
    bar_hwnd: isize,
    last_handle: u64,
    island_rect: Option<(u32, u32)>,
    island_rect_f: Option<(f32, f32, f32, f32, f32)>,
    comp_capsule: Option<IslandCompCapsule>,
    comp_capsule_failed: bool,
    unified_repeater: *mut c_void,
    unified_tray_frame: *mut c_void,
    orig_repeater_xform: PropSnapshot,
    orig_tray_xform: PropSnapshot,
    unified_apps_dx: f64,
    unified_tray_dx: f64,
    unified_base_parent_w: f64,
    unified_base_apps_l: f64,
    unified_base_apps_w: f64,
    unified_base_tray_l: f64,
    unified_base_tray_w: f64,
    cached_rep_anchor: Option<(usize, f64)>,
    cached_tray_right_margin: Option<(usize, f64)>,
    #[allow(clippy::type_complexity)]
    last_tiles_sig: Option<(u64, u32, u32, Vec<(usize, i32, i32, u16)>)>,
    stable_tray_w: Option<f64>,
    pending_tray_w: Option<(f64, std::time::Instant)>,
    unified_active: bool,
    transient_empty_ticks: u8,
    transient_mid_since: Option<std::time::Instant>,
    transient_tray_since: Option<std::time::Instant>,
    last_log_sig: Option<(bool, u32, u32)>,
    applied_sig: Option<TargetApplySig>,
    reapply_pending: bool,
}

impl Drop for TrackedTarget {
    fn drop(&mut self) {
        unsafe {
            let rt_dp = UI_STATE.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|s| s.props.as_ref().map(|p| p.ui_render_transform))
                    .unwrap_or(std::ptr::null_mut())
            });
            clear_unified_dock_transforms(self, rt_dp);
            if let Some(mut cap) = self.comp_capsule.take() {
                cap.clear();
            }
            if !self.layout_fe.is_null() && self.layout_token != 0 {
                type RemoveLayoutFn = unsafe extern "system" fn(*mut c_void, i64) -> HRESULT;
                let rem_fn: RemoveLayoutFn = vtable_slot(self.layout_fe, 50);
                let _ = rem_fn(self.layout_fe, self.layout_token);
                self.layout_token = 0;
            }
            if !self.layout_fe.is_null() {
                com_release(self.layout_fe);
                self.layout_fe = std::ptr::null_mut();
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
            }
            if !self.do2_iface.is_null() {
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

type EffectFactoryKey = (usize, u32, u32, u32, u32);

#[derive(Default)]
struct ThreadUiState {
    props: Option<ThreadProps>,
    targets: HashMap<usize, TrackedTarget>,
    in_flight: HashSet<usize>,
    handle_to_key: HashMap<u64, usize>,
    root_nodes: Vec<*mut c_void>,
    subclassed_hwnds: HashSet<isize>,
    subclassed_legacy_hwnds: HashSet<isize>,
    subclassed_bridge_hwnds: HashSet<isize>,
    effect_factories: HashMap<EffectFactoryKey, CompositionEffectFactory>,
}

thread_local! {
    static MODIFYING: Cell<u32> = const { Cell::new(0) };
    static IN_SWCA_SUBCLASS: Cell<bool> = const { Cell::new(false) };
    static IN_LAYOUT_CB: Cell<bool> = const { Cell::new(false) };
    static UI_STATE: RefCell<ThreadUiState> = RefCell::new(ThreadUiState::default());
}

pub(crate) fn clear_thread_effect_factories() {
    UI_STATE.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut() {
            state.effect_factories.clear();
        }
    });
}

pub(crate) fn argb_hex(argb: u32) -> String {
    format!(
        "#{:02X}{:02X}{:02X}{:02X}",
        (argb >> 24) & 0xFF,
        (argb >> 16) & 0xFF,
        (argb >> 8) & 0xFF,
        argb & 0xFF
    )
}

pub(crate) unsafe fn solid_brush(argb: u32) -> Option<*mut c_void> {
    let xaml = format!(
        "<SolidColorBrush xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" Color=\"{}\"/>",
        argb_hex(argb)
    );
    xaml_reader_load(&xaml)
}

pub(crate) unsafe fn linear_glass_brush(top_argb: u32, bot_argb: u32) -> Option<*mut c_void> {
    let xaml = format!(
        "<LinearGradientBrush xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" StartPoint=\"0,0\" EndPoint=\"0,1\"><GradientStop Color=\"{}\" Offset=\"0.0\"/><GradientStop Color=\"{}\" Offset=\"1.0\"/></LinearGradientBrush>",
        argb_hex(top_argb),
        argb_hex(bot_argb)
    );
    xaml_reader_load(&xaml)
}

unsafe fn try_acrylic_glass_brush(
    backdrop_source: &str,
    tint_rgb: u32,
    tint_opacity: f64,
    luminosity_opacity: f64,
    fallback_argb: u32,
) -> Option<*mut c_void> {
    let rgb = tint_rgb & 0x00FF_FFFF;
    let tint_hex = format!("#FF{:06X}", rgb);
    let fb_hex = argb_hex(fallback_argb);
    let xaml_lum = format!(
        "<AcrylicBrush xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" BackgroundSource=\"{backdrop_source}\" AlwaysUseFallback=\"False\" TintColor=\"{tint_hex}\" TintOpacity=\"{tint_opacity:.3}\" TintLuminosityOpacity=\"{luminosity_opacity:.3}\" FallbackColor=\"{fb_hex}\"/>"
    );
    if let Some(b) = xaml_reader_load(&xaml_lum) {
        return Some(b);
    }
    let xaml_basic = format!(
        "<AcrylicBrush xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" BackgroundSource=\"{backdrop_source}\" AlwaysUseFallback=\"False\" TintColor=\"{tint_hex}\" TintOpacity=\"{tint_opacity:.3}\" FallbackColor=\"{fb_hex}\"/>"
    );
    xaml_reader_load(&xaml_basic)
}

pub(crate) unsafe fn liquid_rim_brush(
    top_argb: u32,
    upper_side_argb: u32,
    lower_side_argb: u32,
    bottom_argb: u32,
) -> Option<*mut c_void> {
    let xaml = format!(
        "<LinearGradientBrush xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" StartPoint=\"0,0\" EndPoint=\"0,1\"><GradientStop Color=\"{}\" Offset=\"0.0\"/><GradientStop Color=\"{}\" Offset=\"0.35\"/><GradientStop Color=\"{}\" Offset=\"0.72\"/><GradientStop Color=\"{}\" Offset=\"1.0\"/></LinearGradientBrush>",
        argb_hex(top_argb),
        argb_hex(upper_side_argb),
        argb_hex(lower_side_argb),
        argb_hex(bottom_argb)
    );
    xaml_reader_load(&xaml)
}

pub(crate) unsafe fn prismatic_rim_brush(
    horizontal: bool,
    stops: &[(u32, f32)],
) -> Option<*mut c_void> {
    let end_pt = if horizontal { "1,0" } else { "1,1" };
    let mut stop_xml = String::new();
    for &(argb, offset) in stops {
        stop_xml.push_str(&format!(
            "<GradientStop Color=\"{}\" Offset=\"{offset:.3}\"/>",
            argb_hex(argb)
        ));
    }
    let xaml = format!(
        "<LinearGradientBrush xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" StartPoint=\"0,0\" EndPoint=\"{end_pt}\">{stop_xml}</LinearGradientBrush>"
    );
    xaml_reader_load(&xaml)
}

// ---------- GPU-Composited D2D Liquid Glass Brush Engine ----------

#[repr(C)]
struct IGraphicsEffectVtbl {
    base: IInspectableVtbl,
    get_name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    put_name: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IGraphicsEffectD2D1InteropVtbl {
    base: IUnknownVtbl,
    get_effect_id: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    get_named_property_mapping:
        unsafe extern "system" fn(*mut c_void, PCWSTR, *mut u32, *mut u32) -> HRESULT,
    get_property_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    get_property: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
    get_source: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
    get_source_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
}

#[repr(C)]
struct D2dEffectNode {
    effect_vtbl: *const IGraphicsEffectVtbl,
    interop_vtbl: *const IGraphicsEffectD2D1InteropVtbl,
    refs: AtomicU32,
    clsid: GUID,
    props: Vec<*mut c_void>,
    sources: Vec<*mut c_void>,
}

impl Drop for D2dEffectNode {
    fn drop(&mut self) {
        unsafe {
            for &p in &self.props {
                if !p.is_null() {
                    com_release(p);
                }
            }
            for &s in &self.sources {
                if !s.is_null() {
                    com_release(s);
                }
            }
        }
    }
}

static D2D_EFFECT_VTBL: IGraphicsEffectVtbl = IGraphicsEffectVtbl {
    base: IInspectableVtbl {
        base: IUnknownVtbl {
            query_interface: d2d_effect_qi,
            add_ref: d2d_effect_add_ref,
            release: d2d_effect_release,
        },
        get_iids: d2d_effect_get_iids,
        get_runtime_class_name: d2d_effect_get_runtime_class_name,
        get_trust_level: d2d_effect_get_trust_level,
    },
    get_name: d2d_effect_get_name,
    put_name: d2d_effect_put_name,
};

static D2D_INTEROP_VTBL: IGraphicsEffectD2D1InteropVtbl = IGraphicsEffectD2D1InteropVtbl {
    base: IUnknownVtbl {
        query_interface: d2d_interop_qi,
        add_ref: d2d_interop_add_ref,
        release: d2d_interop_release,
    },
    get_effect_id: d2d_interop_get_effect_id,
    get_named_property_mapping: d2d_interop_get_named_property_mapping,
    get_property_count: d2d_interop_get_property_count,
    get_property: d2d_interop_get_property,
    get_source: d2d_interop_get_source,
    get_source_count: d2d_interop_get_source_count,
};

impl D2dEffectNode {
    unsafe fn create(clsid: GUID, props: Vec<*mut c_void>, borrowed_sources: &[*mut c_void]) -> *mut c_void {
        let mut sources = Vec::with_capacity(borrowed_sources.len());
        for &src in borrowed_sources {
            if !src.is_null() {
                com_add_ref(src);
                sources.push(src);
            }
        }
        OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
        Box::into_raw(Box::new(Self {
            effect_vtbl: &D2D_EFFECT_VTBL,
            interop_vtbl: &D2D_INTEROP_VTBL,
            refs: AtomicU32::new(1),
            clsid,
            props,
            sources,
        })) as *mut c_void
    }

    unsafe fn from_interop<'a>(this: *mut c_void) -> &'a D2dEffectNode {
        let base = (this as *mut u8).sub(std::mem::offset_of!(D2dEffectNode, interop_vtbl));
        &*(base as *const D2dEffectNode)
    }
}

unsafe extern "system" fn d2d_effect_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN
        || id == IID_IINSPECTABLE
        || id == IGraphicsEffect::IID
        || id == IGraphicsEffectSource::IID
    {
        d2d_effect_add_ref(this);
        *ppv = this;
        S_OK
    } else if id == IID_IGRAPHICS_EFFECT_D2D1_INTEROP {
        d2d_effect_add_ref(this);
        let node = this as *mut D2dEffectNode;
        *ppv = std::ptr::addr_of_mut!((*node).interop_vtbl).cast();
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn d2d_effect_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const D2dEffectNode))
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn d2d_effect_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const D2dEffectNode);
    let prev = obj.refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut D2dEffectNode));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    prev - 1
}

unsafe extern "system" fn d2d_effect_get_iids(
    _this: *mut c_void,
    count: *mut u32,
    iids: *mut *mut GUID,
) -> HRESULT {
    if !count.is_null() {
        *count = 0;
    }
    if !iids.is_null() {
        *iids = std::ptr::null_mut();
    }
    S_OK
}

unsafe extern "system" fn d2d_effect_get_runtime_class_name(
    _this: *mut c_void,
    name: *mut *mut c_void,
) -> HRESULT {
    if !name.is_null() {
        *name = std::ptr::null_mut();
    }
    S_OK
}

unsafe extern "system" fn d2d_effect_get_trust_level(
    _this: *mut c_void,
    trust: *mut i32,
) -> HRESULT {
    if !trust.is_null() {
        *trust = 0;
    }
    S_OK
}

unsafe extern "system" fn d2d_effect_get_name(
    _this: *mut c_void,
    name: *mut *mut c_void,
) -> HRESULT {
    if !name.is_null() {
        *name = std::ptr::null_mut();
    }
    S_OK
}

unsafe extern "system" fn d2d_effect_put_name(
    _this: *mut c_void,
    _name: *mut c_void,
) -> HRESULT {
    S_OK
}

unsafe extern "system" fn d2d_interop_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    let node_ptr = (this as *mut u8).sub(std::mem::offset_of!(D2dEffectNode, interop_vtbl));
    d2d_effect_qi(node_ptr.cast(), riid, ppv)
}

unsafe extern "system" fn d2d_interop_add_ref(this: *mut c_void) -> u32 {
    let node_ptr = (this as *mut u8).sub(std::mem::offset_of!(D2dEffectNode, interop_vtbl));
    d2d_effect_add_ref(node_ptr.cast())
}

unsafe extern "system" fn d2d_interop_release(this: *mut c_void) -> u32 {
    let node_ptr = (this as *mut u8).sub(std::mem::offset_of!(D2dEffectNode, interop_vtbl));
    d2d_effect_release(node_ptr.cast())
}

unsafe extern "system" fn d2d_interop_get_effect_id(
    this: *mut c_void,
    id: *mut GUID,
) -> HRESULT {
    if id.is_null() {
        return E_POINTER;
    }
    *id = D2dEffectNode::from_interop(this).clsid;
    S_OK
}

unsafe extern "system" fn d2d_interop_get_named_property_mapping(
    _this: *mut c_void,
    _name: PCWSTR,
    index: *mut u32,
    mapping: *mut u32,
) -> HRESULT {
    if !index.is_null() {
        *index = 0;
    }
    if !mapping.is_null() {
        *mapping = 0;
    }
    E_INVALIDARG
}

unsafe extern "system" fn d2d_interop_get_property_count(
    this: *mut c_void,
    count: *mut u32,
) -> HRESULT {
    if count.is_null() {
        return E_POINTER;
    }
    *count = D2dEffectNode::from_interop(this).props.len() as u32;
    S_OK
}

unsafe extern "system" fn d2d_interop_get_property(
    this: *mut c_void,
    index: u32,
    value: *mut *mut c_void,
) -> HRESULT {
    if value.is_null() {
        return E_POINTER;
    }
    let node = D2dEffectNode::from_interop(this);
    let Some(&prop) = node.props.get(index as usize) else {
        *value = std::ptr::null_mut();
        return E_INVALIDARG;
    };
    if !prop.is_null() {
        com_add_ref(prop);
    }
    *value = prop;
    S_OK
}

unsafe extern "system" fn d2d_interop_get_source(
    this: *mut c_void,
    index: u32,
    source: *mut *mut c_void,
) -> HRESULT {
    if source.is_null() {
        return E_POINTER;
    }
    let node = D2dEffectNode::from_interop(this);
    let Some(&src) = node.sources.get(index as usize) else {
        *source = std::ptr::null_mut();
        return E_INVALIDARG;
    };
    if !src.is_null() {
        com_add_ref(src);
    }
    *source = src;
    S_OK
}

unsafe extern "system" fn d2d_interop_get_source_count(
    this: *mut c_void,
    count: *mut u32,
) -> HRESULT {
    if count.is_null() {
        return E_POINTER;
    }
    *count = D2dEffectNode::from_interop(this).sources.len() as u32;
    S_OK
}

unsafe fn pv_f32(v: f32) -> Option<*mut c_void> {
    let insp = PropertyValue::CreateSingle(v).ok()?;
    let pv: IPropertyValue = insp.cast().ok()?;
    Some(pv.into_raw())
}

unsafe fn pv_u32(v: u32) -> Option<*mut c_void> {
    let insp = PropertyValue::CreateUInt32(v).ok()?;
    let pv: IPropertyValue = insp.cast().ok()?;
    Some(pv.into_raw())
}

unsafe fn pv_bool(v: bool) -> Option<*mut c_void> {
    let insp = PropertyValue::CreateBoolean(v).ok()?;
    let pv: IPropertyValue = insp.cast().ok()?;
    Some(pv.into_raw())
}

unsafe fn pv_f32_array(vals: &[f32]) -> Option<*mut c_void> {
    let insp = PropertyValue::CreateSingleArray(vals).ok()?;
    let pv: IPropertyValue = insp.cast().ok()?;
    Some(pv.into_raw())
}

pub(crate) unsafe fn compositor_for_element(insp: *mut c_void) -> Option<Compositor> {
    if insp.is_null() {
        return None;
    }
    let ui_elem = com_qi(insp, &IID_IUI_ELEMENT);
    if ui_elem.is_null() {
        return None;
    }
    let statics = ro_get_static(
        "Windows.UI.Xaml.Hosting.ElementCompositionPreview",
        &IID_IELEMENT_COMPOSITION_PREVIEW_STATICS,
    );
    if statics.is_null() {
        com_release(ui_elem);
        return None;
    }
    type GetVisFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
    let get_vis: GetVisFn = vtable_slot(statics, 6);
    let mut vis_raw = std::ptr::null_mut();
    let hr = get_vis(statics, ui_elem, &mut vis_raw);
    com_release(statics);
    com_release(ui_elem);
    if hr.is_err() || vis_raw.is_null() {
        return None;
    }
    let vis = Visual::from_raw(vis_raw);
    vis.Compositor().ok()
}

const DESTROYING_REFS: u32 = 0x4000_0000;

#[repr(C)]
struct LiquidGlassBrushOuter {
    vtbl_insp: *const IInspectableVtbl,
    vtbl_overrides: *const IXamlCompositionBrushBaseOverridesVtbl,
    refs: AtomicU32,
    inner: *mut c_void,
    comp_brush: *mut c_void,
}

static LGB_INSP_VTBL: IInspectableVtbl = IInspectableVtbl {
    base: IUnknownVtbl {
        query_interface: lgb_qi,
        add_ref: lgb_add_ref,
        release: lgb_release,
    },
    get_iids: lgb_get_iids,
    get_runtime_class_name: lgb_get_runtime_class_name,
    get_trust_level: lgb_get_trust_level,
};

static LGB_OVERRIDES_VTBL: IXamlCompositionBrushBaseOverridesVtbl =
    IXamlCompositionBrushBaseOverridesVtbl {
        base: IInspectableVtbl {
            base: IUnknownVtbl {
                query_interface: lgb_ovr_qi,
                add_ref: lgb_ovr_add_ref,
                release: lgb_ovr_release,
            },
            get_iids: lgb_ovr_get_iids,
            get_runtime_class_name: lgb_ovr_get_runtime_class_name,
            get_trust_level: lgb_ovr_get_trust_level,
        },
        on_connected: lgb_ovr_on_connected,
        on_disconnected: lgb_ovr_on_disconnected,
    };

impl LiquidGlassBrushOuter {
    fn create(comp_brush: *mut c_void) -> *mut Self {
        OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
        Box::into_raw(Box::new(Self {
            vtbl_insp: &LGB_INSP_VTBL,
            vtbl_overrides: &LGB_OVERRIDES_VTBL,
            refs: AtomicU32::new(1),
            inner: std::ptr::null_mut(),
            comp_brush,
        }))
    }

    unsafe fn from_overrides(this: *mut c_void) -> *mut Self {
        (this as *mut u8).sub(std::mem::offset_of!(Self, vtbl_overrides)) as *mut Self
    }
}

unsafe extern "system" fn lgb_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let outer = &*(this as *const LiquidGlassBrushOuter);
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IINSPECTABLE {
        lgb_add_ref(this);
        *ppv = this;
        return S_OK;
    }
    if id == IID_IXAML_COMPOSITION_BRUSH_BASE_OVERRIDES {
        lgb_add_ref(this);
        *ppv = (this as *mut u8)
            .add(std::mem::offset_of!(LiquidGlassBrushOuter, vtbl_overrides))
            as *mut c_void;
        return S_OK;
    }
    if outer.refs.load(Ordering::Acquire) >= DESTROYING_REFS || outer.inner.is_null() {
        *ppv = std::ptr::null_mut();
        return E_NOINTERFACE;
    }
    let inner_vtbl = &**(outer.inner as *const *const IUnknownVtbl);
    (inner_vtbl.query_interface)(outer.inner, riid, ppv)
}

unsafe extern "system" fn lgb_add_ref(this: *mut c_void) -> u32 {
    let outer = &*(this as *const LiquidGlassBrushOuter);
    let cur = outer.refs.load(Ordering::Relaxed);
    if cur >= DESTROYING_REFS {
        return cur;
    }
    outer.refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn lgb_release(this: *mut c_void) -> u32 {
    let outer = &*(this as *const LiquidGlassBrushOuter);
    let cur = outer.refs.load(Ordering::Acquire);
    if cur >= DESTROYING_REFS {
        return 0;
    }
    let prev = outer.refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        outer.refs.store(DESTROYING_REFS, Ordering::Release);
        let inner = outer.inner;
        let comp = outer.comp_brush;
        if !inner.is_null() {
            com_release(inner);
        }
        if !comp.is_null() {
            com_release(comp);
        }
        drop(Box::from_raw(this as *mut LiquidGlassBrushOuter));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
        return 0;
    }
    prev - 1
}

unsafe extern "system" fn lgb_get_iids(
    this: *mut c_void,
    iid_count: *mut u32,
    iids: *mut *mut GUID,
) -> HRESULT {
    let outer = &*(this as *const LiquidGlassBrushOuter);
    if !outer.inner.is_null() && outer.refs.load(Ordering::Acquire) < DESTROYING_REFS {
        let vtbl = &**(outer.inner as *const *const IInspectableVtbl);
        return (vtbl.get_iids)(outer.inner, iid_count, iids);
    }
    if iid_count.is_null() || iids.is_null() {
        return E_POINTER;
    }
    *iid_count = 0;
    *iids = std::ptr::null_mut();
    S_OK
}

unsafe extern "system" fn lgb_get_runtime_class_name(
    this: *mut c_void,
    class_name: *mut *mut c_void,
) -> HRESULT {
    let outer = &*(this as *const LiquidGlassBrushOuter);
    if !outer.inner.is_null() && outer.refs.load(Ordering::Acquire) < DESTROYING_REFS {
        let vtbl = &**(outer.inner as *const *const IInspectableVtbl);
        return (vtbl.get_runtime_class_name)(outer.inner, class_name);
    }
    if class_name.is_null() {
        return E_POINTER;
    }
    *class_name = std::ptr::null_mut();
    E_FAIL
}

unsafe extern "system" fn lgb_get_trust_level(
    this: *mut c_void,
    trust_level: *mut i32,
) -> HRESULT {
    let outer = &*(this as *const LiquidGlassBrushOuter);
    if !outer.inner.is_null() && outer.refs.load(Ordering::Acquire) < DESTROYING_REFS {
        let vtbl = &**(outer.inner as *const *const IInspectableVtbl);
        return (vtbl.get_trust_level)(outer.inner, trust_level);
    }
    if trust_level.is_null() {
        return E_POINTER;
    }
    *trust_level = 0;
    S_OK
}

unsafe extern "system" fn lgb_ovr_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    lgb_qi(LiquidGlassBrushOuter::from_overrides(this) as *mut c_void, riid, ppv)
}

unsafe extern "system" fn lgb_ovr_add_ref(this: *mut c_void) -> u32 {
    lgb_add_ref(LiquidGlassBrushOuter::from_overrides(this) as *mut c_void)
}

unsafe extern "system" fn lgb_ovr_release(this: *mut c_void) -> u32 {
    lgb_release(LiquidGlassBrushOuter::from_overrides(this) as *mut c_void)
}

unsafe extern "system" fn lgb_ovr_get_iids(
    this: *mut c_void,
    iid_count: *mut u32,
    iids: *mut *mut GUID,
) -> HRESULT {
    lgb_get_iids(
        LiquidGlassBrushOuter::from_overrides(this) as *mut c_void,
        iid_count,
        iids,
    )
}

unsafe extern "system" fn lgb_ovr_get_runtime_class_name(
    this: *mut c_void,
    class_name: *mut *mut c_void,
) -> HRESULT {
    lgb_get_runtime_class_name(
        LiquidGlassBrushOuter::from_overrides(this) as *mut c_void,
        class_name,
    )
}

unsafe extern "system" fn lgb_ovr_get_trust_level(
    this: *mut c_void,
    trust_level: *mut i32,
) -> HRESULT {
    lgb_get_trust_level(
        LiquidGlassBrushOuter::from_overrides(this) as *mut c_void,
        trust_level,
    )
}

unsafe extern "system" fn lgb_ovr_on_connected(this: *mut c_void) -> HRESULT {
    let outer = &*(LiquidGlassBrushOuter::from_overrides(this));
    if outer.refs.load(Ordering::Acquire) >= DESTROYING_REFS
        || outer.inner.is_null()
        || outer.comp_brush.is_null()
    {
        return S_OK;
    }
    let protected = com_qi(outer.inner, &IID_IXAML_COMPOSITION_BRUSH_BASE_PROTECTED);
    if !protected.is_null() {
        type PutCompBrushFn = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;
        let put_brush: PutCompBrushFn = vtable_slot(protected, 7);
        // Never propagate transient DeviceLost / GPU-switch HRESULTs into XAML visual tree callbacks.
        let _ = put_brush(protected, outer.comp_brush);
        com_release(protected);
    }
    S_OK
}

unsafe extern "system" fn lgb_ovr_on_disconnected(this: *mut c_void) -> HRESULT {
    let outer = &*(LiquidGlassBrushOuter::from_overrides(this));
    if outer.refs.load(Ordering::Acquire) >= DESTROYING_REFS || outer.inner.is_null() {
        return S_OK;
    }
    let protected = com_qi(outer.inner, &IID_IXAML_COMPOSITION_BRUSH_BASE_PROTECTED);
    if !protected.is_null() {
        type PutCompBrushFn = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;
        let put_brush: PutCompBrushFn = vtable_slot(protected, 7);
        let _ = put_brush(protected, std::ptr::null_mut());
        com_release(protected);
    }
    S_OK
}

unsafe fn try_composition_liquid_glass_brush(
    elem_insp: *mut c_void,
    blur_sigma: f32,
    saturation: f32,
    tint_rgb: u32,
    tint_alpha: f32,
    fallback_argb: u32,
    use_host_backdrop: bool,
    cache_factory: bool,
) -> std::result::Result<*mut c_void, (&'static str, HRESULT)> {
    let Some(compositor) = compositor_for_element(elem_insp) else {
        return Err(("compositor_for_element", E_FAIL));
    };
    let a = tint_alpha.clamp(0.0, 1.0);
    let alpha_q = (a * 100.0).round() as u32;
    let factory_key: EffectFactoryKey = (
        canonical_iunknown_key(compositor.as_raw()),
        blur_sigma.to_bits(),
        saturation.to_bits(),
        tint_rgb & 0x00FF_FFFF,
        alpha_q,
    );
    let cached_factory = if cache_factory {
        UI_STATE.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|s| s.effect_factories.get(&factory_key).cloned())
        })
    } else {
        None
    };
    let factory = if let Some(f) = cached_factory {
        f
    } else {
        let Ok(src_param) = CompositionEffectSourceParameter::Create(&HSTRING::from("Backdrop"))
        else {
            return Err(("CompositionEffectSourceParameter::Create", E_FAIL));
        };
        let Ok(src_iface) = src_param.cast::<IGraphicsEffectSource>() else {
            return Err(("cast<IGraphicsEffectSource>", E_NOINTERFACE));
        };
        let src_ptr = src_iface.as_raw();

        let mut current_node: *mut c_void = std::ptr::null_mut();
        let mut current_src: *mut c_void = src_ptr;

        if blur_sigma > 0.1 {
            // D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED (1), D2D1_BORDER_MODE_HARD (1).
            let p_sigma = pv_f32(blur_sigma);
            let p_opt = pv_u32(1);
            let p_border = pv_u32(1);
            let (Some(p_sigma), Some(p_opt), Some(p_border)) = (p_sigma, p_opt, p_border) else {
                if let Some(p) = p_sigma {
                    com_release(p);
                }
                if let Some(p) = p_opt {
                    com_release(p);
                }
                if let Some(p) = p_border {
                    com_release(p);
                }
                return Err(("blur PropertyValue", E_FAIL));
            };
            let blur_node = D2dEffectNode::create(
                CLSID_D2D1_GAUSSIAN_BLUR,
                vec![p_sigma, p_opt, p_border],
                &[current_src],
            );
            current_node = blur_node;
            current_src = blur_node;
        }

        if (saturation - 1.0).abs() >= 0.01 {
            let s = saturation.max(0.0);
            let inv_s = 1.0 - s;
            let matrix: [f32; 20] = [
                inv_s * 0.2126 + s, inv_s * 0.2126,     inv_s * 0.2126,     0.0,
                inv_s * 0.7152,     inv_s * 0.7152 + s, inv_s * 0.7152,     0.0,
                inv_s * 0.0722,     inv_s * 0.0722,     inv_s * 0.0722 + s, 0.0,
                0.0,                0.0,                0.0,                1.0,
                0.0,                0.0,                0.0,                0.0,
            ];
            let p_mat = pv_f32_array(&matrix);
            let p_alpha_mode = pv_u32(1); // D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED
            let p_clamp = pv_bool(false);
            let (Some(p_mat), Some(p_alpha_mode), Some(p_clamp)) = (p_mat, p_alpha_mode, p_clamp)
            else {
                if let Some(p) = p_mat {
                    com_release(p);
                }
                if let Some(p) = p_alpha_mode {
                    com_release(p);
                }
                if let Some(p) = p_clamp {
                    com_release(p);
                }
                if !current_node.is_null() {
                    com_release(current_node);
                }
                return Err(("color matrix PropertyValue", E_FAIL));
            };
            let sat_node = D2dEffectNode::create(
                CLSID_D2D1_COLOR_MATRIX,
                vec![p_mat, p_alpha_mode, p_clamp],
                &[current_src],
            );
            if !current_node.is_null() {
                com_release(current_node);
            }
            current_node = sat_node;
            current_src = sat_node;
        }

        if a > 0.001 {
            // D2D1_FLOOD_PROP_COLOR expects straight (non-premultiplied) RGBA.
            let r = ((tint_rgb >> 16) & 0xFF) as f32 / 255.0;
            let g = ((tint_rgb >> 8) & 0xFF) as f32 / 255.0;
            let b = (tint_rgb & 0xFF) as f32 / 255.0;
            let Some(p_flood) = pv_f32_array(&[r, g, b, a]) else {
                if !current_node.is_null() {
                    com_release(current_node);
                }
                return Err(("flood PropertyValue", E_FAIL));
            };
            let flood_node = D2dEffectNode::create(CLSID_D2D1_FLOOD, vec![p_flood], &[]);

            let Some(p_mode) = pv_u32(0) else {
                com_release(flood_node);
                if !current_node.is_null() {
                    com_release(current_node);
                }
                return Err(("composite PropertyValue", E_FAIL));
            };
            let comp_node = D2dEffectNode::create(
                CLSID_D2D1_COMPOSITE,
                vec![p_mode],
                &[current_src, flood_node],
            );
            com_release(flood_node);
            if !current_node.is_null() {
                com_release(current_node);
            }
            current_node = comp_node;
        }

        if current_node.is_null() {
            let identity: [f32; 20] = [
                1.0, 0.0, 0.0, 0.0,
                0.0, 1.0, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                0.0, 0.0, 0.0, 1.0,
                0.0, 0.0, 0.0, 0.0,
            ];
            let p_mat = pv_f32_array(&identity);
            let p_alpha_mode = pv_u32(1);
            let p_clamp = pv_bool(false);
            let (Some(p_mat), Some(p_alpha_mode), Some(p_clamp)) = (p_mat, p_alpha_mode, p_clamp)
            else {
                if let Some(p) = p_mat {
                    com_release(p);
                }
                if let Some(p) = p_alpha_mode {
                    com_release(p);
                }
                if let Some(p) = p_clamp {
                    com_release(p);
                }
                return Err(("identity color matrix PropertyValue", E_FAIL));
            };
            current_node = D2dEffectNode::create(
                CLSID_D2D1_COLOR_MATRIX,
                vec![p_mat, p_alpha_mode, p_clamp],
                &[src_ptr],
            );
        }

        let comp_effect = IGraphicsEffect::from_raw(current_node);
        let built = match compositor.CreateEffectFactory(&comp_effect) {
            Ok(f) => f,
            Err(e) => return Err(("CreateEffectFactory", e.code())),
        };
        if let Ok(status) = built.LoadStatus() {
            if !matches!(
                status,
                CompositionEffectFactoryLoadStatus::Success
                    | CompositionEffectFactoryLoadStatus::Pending
            ) {
                let err_hr = built.ExtendedError().unwrap_or(E_FAIL);
                diag_log(&format!(
                    "CreateEffectFactory LoadStatus={:?} extended_hr=0x{:08X}",
                    status, err_hr.0 as u32
                ));
                return Err(("CreateEffectFactory::LoadStatus", err_hr));
            }
        }
        if cache_factory {
            UI_STATE.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    if state.effect_factories.len() >= 16 {
                        state.effect_factories.clear();
                    }
                    state.effect_factories.insert(factory_key, built.clone());
                }
            });
        }
        built
    };
    let effect_brush = match factory.CreateBrush() {
        Ok(b) => b,
        Err(e) => return Err(("CreateEffectFactory::CreateBrush", e.code())),
    };
    // Inside explorer.exe / StartMenuExperienceHost.exe, CreateHostBackdropBrush() samples black
    // unless specially opted in; CreateBackdropBrush() samples the live DWM desktop behind the visual.
    // Inside UWP CoreWindow hosts (ShellExperienceHost / ShellHost), the opposite is true:
    // CreateBackdropBrush() only samples the CoreWindow's own black interior, so panels need
    // CreateHostBackdropBrush() to sample and blur the live desktop behind the popup.
    let backdrop_brush = if use_host_backdrop {
        match compositor.CreateHostBackdropBrush() {
            Ok(b) => b.cast::<windows::UI::Composition::CompositionBackdropBrush>(),
            Err(e) => return Err(("CreateHostBackdropBrush", e.code())),
        }
        .map_err(|e| ("cast<CompositionBackdropBrush>", e.code()))?
    } else {
        match compositor.CreateBackdropBrush() {
            Ok(b) => b,
            Err(e) => return Err(("CreateBackdropBrush", e.code())),
        }
    };
    static LOGGED_BACKDROP_KIND: AtomicBool = AtomicBool::new(false);
    static LOGGED_HOST_BACKDROP_KIND: AtomicBool = AtomicBool::new(false);
    let log_flag = if use_host_backdrop {
        &LOGGED_HOST_BACKDROP_KIND
    } else {
        &LOGGED_BACKDROP_KIND
    };
    if !log_flag.swap(true, Ordering::AcqRel) {
        diag_log(if use_host_backdrop {
            "CompositionLiquidGlass using HostBackdrop"
        } else {
            "CompositionLiquidGlass using Backdrop"
        });
    }
    if let Err(e) = effect_brush.SetSourceParameter(&HSTRING::from("Backdrop"), &backdrop_brush) {
        return Err(("SetSourceParameter", e.code()));
    }
    let comp_brush_raw = match effect_brush.cast::<ICompositionBrush>() {
        Ok(b) => b.into_raw(),
        Err(e) => return Err(("cast<ICompositionBrush>", e.code())),
    };

    let brush_factory = ro_get_static(
        "Windows.UI.Xaml.Media.XamlCompositionBrushBase",
        &IID_IXAML_COMPOSITION_BRUSH_BASE_FACTORY,
    );
    if brush_factory.is_null() {
        com_release(comp_brush_raw);
        return Err(("RoGetActivationFactory(XamlCompositionBrushBase)", E_NOINTERFACE));
    }
    let outer = LiquidGlassBrushOuter::create(comp_brush_raw);
    type CreateBrushFn = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT;
    let create_fn: CreateBrushFn = vtable_slot(brush_factory, 6);
    let mut inner = std::ptr::null_mut();
    let mut xaml_brush = std::ptr::null_mut();
    let hr = create_fn(
        brush_factory,
        outer as *mut c_void,
        &mut inner,
        &mut xaml_brush,
    );
    com_release(brush_factory);
    if hr.is_err() || inner.is_null() || xaml_brush.is_null() {
        if !xaml_brush.is_null() {
            com_release(xaml_brush);
        }
        if !inner.is_null() {
            com_release(inner);
        }
        com_release(outer as *mut c_void);
        return Err(("XamlCompositionBrushBase::CreateInstance", hr));
    }
    (*outer).inner = inner;

    let protected = com_qi(inner, &IID_IXAML_COMPOSITION_BRUSH_BASE_PROTECTED);
    if protected.is_null() {
        com_release(xaml_brush);
        com_release(outer as *mut c_void);
        return Err(("QI IXamlCompositionBrushBaseProtected", E_NOINTERFACE));
    }
    type PutCompBrushFn = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;
    let put_brush: PutCompBrushFn = vtable_slot(protected, 7);
    let put_hr = put_brush(protected, comp_brush_raw);
    com_release(protected);
    if put_hr.is_err() {
        com_release(xaml_brush);
        com_release(outer as *mut c_void);
        return Err(("put_CompositionBrush", put_hr));
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct WinUiColor {
        a: u8,
        r: u8,
        g: u8,
        b: u8,
    }
    type PutFallbackFn = unsafe extern "system" fn(*mut c_void, WinUiColor) -> HRESULT;
    let put_fallback: PutFallbackFn = vtable_slot(xaml_brush, 7);
    let c = WinUiColor {
        a: ((fallback_argb >> 24) & 0xFF) as u8,
        r: ((fallback_argb >> 16) & 0xFF) as u8,
        g: ((fallback_argb >> 8) & 0xFF) as u8,
        b: (fallback_argb & 0xFF) as u8,
    };
    let _ = put_fallback(xaml_brush, c);

    // xaml_brush is the caller's delegating reference on outer; release our creation ref if
    // CreateInstance added a ref onto outer (normal COM aggregation behavior).
    if (*outer).refs.load(Ordering::Acquire) > 1 {
        com_release(outer as *mut c_void);
    }
    Ok(xaml_brush)
}

static LOGGED_COMPOSITION_FALLBACK: AtomicBool = AtomicBool::new(false);
static LOGGED_LIQUID_BRUSH_MODE: AtomicBool = AtomicBool::new(false);

pub(crate) unsafe fn liquid_glass_brush(
    elem_insp: *mut c_void,
    blur_sigma: f32,
    saturation: f32,
    tint_rgb: u32,
    tint_alpha: f32,
    fallback_argb: u32,
) -> (Option<*mut c_void>, u32) {
    liquid_glass_brush_ex(
        elem_insp,
        blur_sigma,
        saturation,
        tint_rgb,
        tint_alpha,
        fallback_argb,
        false,
    )
}

pub(crate) unsafe fn liquid_glass_brush_ex(
    elem_insp: *mut c_void,
    blur_sigma: f32,
    saturation: f32,
    tint_rgb: u32,
    tint_alpha: f32,
    fallback_argb: u32,
    use_host_backdrop: bool,
) -> (Option<*mut c_void>, u32) {
    // Primary: real GPU Composition Backdrop/HostBackdrop + D2D GaussianBlur + premultiplied Flood
    // (mode 1) gives genuine frosted glass blur even when Explorer/Start/Panels are unfocused.
    match try_composition_liquid_glass_brush(
        elem_insp,
        blur_sigma,
        saturation,
        tint_rgb,
        tint_alpha,
        fallback_argb,
        use_host_backdrop,
        true,
    ) {
        Ok(brush) => {
            if !LOGGED_LIQUID_BRUSH_MODE.swap(true, Ordering::AcqRel) {
                diag_log(&format!(
                    "LiquidGlass primary=CompositionLiquidGlass ({}) sigma={blur_sigma:.1} sat={saturation:.2} a={tint_alpha:.3} rgb=0x{:06X}",
                    if use_host_backdrop { "HostBackdrop GaussianBlur" } else { "Backdrop GaussianBlur" },
                    tint_rgb & 0x00FF_FFFF
                ));
            }
            return (Some(brush), 1);
        }
        Err((stage, hr)) => {
            if !LOGGED_COMPOSITION_FALLBACK.swap(true, Ordering::AcqRel) {
                diag_log(&format!(
                    "CompositionLiquidGlass fallback at {stage} hr=0x{:08X}",
                    hr.0 as u32
                ));
            }
        }
    }
    let a = f64::from(tint_alpha.clamp(0.0, 1.0));
    let blur_factor = f64::from((blur_sigma / 38.0).clamp(0.0, 1.0));
    let fb_luma = {
        let r = f64::from((fallback_argb >> 16) & 0xFF);
        let g = f64::from((fallback_argb >> 8) & 0xFF);
        let b = f64::from(fallback_argb & 0xFF);
        (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0
    };
    let tint_op = (0.14 + a * 0.56).clamp(0.14, 0.52);
    let lum_base = if fb_luma > 0.55 { 0.34 } else { 0.22 };
    let lum_op = (lum_base + a * 0.44 + blur_factor * 0.14).clamp(0.22, 0.70);
    if let Some(acrylic) = try_acrylic_glass_brush("HostBackdrop", tint_rgb, tint_op, lum_op, fallback_argb) {
        if !LOGGED_LIQUID_BRUSH_MODE.swap(true, Ordering::AcqRel) {
            diag_log(&format!(
                "LiquidGlass secondary=AcrylicBrush(HostBackdrop) tint_op={tint_op:.3} lum_op={lum_op:.3} rgb=0x{:06X}",
                tint_rgb & 0x00FF_FFFF
            ));
        }
        return (Some(acrylic), 2);
    }
    let top = ((fallback_argb >> 1) & 0xFF00_0000).max(0x0A00_0000)
        | (tint_rgb & 0x00FF_FFFF);
    (linear_glass_brush(top, fallback_argb), 3)
}

pub(crate) unsafe fn set_brush_dp(
    do_iface: *mut c_void,
    dp: *mut c_void,
    brush_opt: Option<*mut c_void>,
) -> HRESULT {
    if do_iface.is_null() || dp.is_null() {
        if let Some(b) = brush_opt {
            com_release(b);
        }
        return E_POINTER;
    }
    let Some(brush) = brush_opt else {
        return E_FAIL;
    };
    let hr = do_set_value(do_iface, dp, brush);
    com_release(brush);
    hr
}

pub(crate) fn tint_strength_t(user_tint_argb: u32) -> f64 {
    f64::from((user_tint_argb >> 24) & 0xFF) / 255.0
}

pub(crate) fn glass_fallback_argb(base_rgb: u32, t: f64, min_alpha: u8) -> u32 {
    let a = (f64::from(min_alpha) + t * f64::from(225u8.saturating_sub(min_alpha)))
        .round()
        .clamp(0.0, 255.0) as u32;
    (a << 24) | (base_rgb & 0x00FF_FFFF)
}

fn scale_rim_alpha(argb: u32, rim_intensity: u32) -> u32 {
    let base_a = (argb >> 24) & 0xFF;
    let rgb = argb & 0x00FF_FFFF;
    let scaled = if rim_intensity <= 50 {
        (base_a * rim_intensity + 25) / 50
    } else {
        let boost = 100 + ((rim_intensity - 50) * 80) / 50;
        (base_a * boost + 50) / 100
    }
    .min(0xFF);
    (scaled << 24) | rgb
}

pub(crate) fn blend_adaptive_tint(base_rgb: u32, adaptive_rgb: u32, weight: f32) -> u32 {
    if adaptive_rgb == 0 || weight <= 0.001 {
        return base_rgb & 0x00FF_FFFF;
    }
    let w = weight.clamp(0.0, 0.78);
    let inv = 1.0 - w;
    let mix = |shift: u32| -> u32 {
        let a = ((base_rgb >> shift) & 0xFF) as f32;
        let b = ((adaptive_rgb >> shift) & 0xFF) as f32;
        (a * inv + b * w).round().clamp(0.0, 255.0) as u32
    };
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

/// Deep smoked obsidian tint carrying at most a subtle low-saturation whisper of the wallpaper hue.
/// Ensures white shell glyphs retain strong contrast even over pure white or beige wallpapers.
pub(crate) fn smooth_obsidian_tint(adaptive_rgb: u32, adaptive_frost: bool) -> u32 {
    if !adaptive_frost || adaptive_rgb == 0 {
        return 0x0C0D12;
    }
    let r = ((adaptive_rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((adaptive_rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (adaptive_rgb & 0xFF) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    if delta < 0.04 {
        return 0x0D0E12;
    }
    let h = if (max - r).abs() < 1e-6 {
        ((g - b) / delta).rem_euclid(6.0) * 60.0
    } else if (max - g).abs() < 1e-6 {
        (((b - r) / delta) + 2.0) * 60.0
    } else {
        (((r - g) / delta) + 4.0) * 60.0
    };
    let s = (delta / max).min(0.20);
    let l = 0.075f32;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c * 0.5;
    let (r1, g1, b1) = match h as u32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let to_u8 = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    (to_u8(r1) << 16) | (to_u8(g1) << 8) | to_u8(b1)
}

fn rgb_to_hsl_f(rgb: u32) -> (f32, f32, f32) {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let l = (mx + mn) * 0.5;
    let d = mx - mn;
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = (d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5)).min(1.0);
    let h = if (mx - r).abs() < 1e-6 {
        ((g - b) / d).rem_euclid(6.0)
    } else if (mx - g).abs() < 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn hsl_to_rgb_u32(h: f32, s: f32, l: f32) -> u32 {
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    let q = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u32;
    (q(r) << 16) | (q(g) << 8) | q(b)
}

fn srgb_luma_tap(rgb: u32) -> f32 {
    let ch = |sh: u32| -> f32 {
        let c = ((rgb >> sh) & 0xFF) as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
}

pub(crate) fn smooth_vivid_accent_rgb(adaptive_rgb: u32, adaptive_frost: bool) -> u32 {
    let rgb = adaptive_rgb & 0x00FF_FFFF;
    if !adaptive_frost || rgb == 0 {
        return 0xC8D4E8;
    }
    let (h, s, l) = rgb_to_hsl_f(rgb);
    if s < 0.06 {
        return 0xC8D4E8;
    }
    let mut out = hsl_to_rgb_u32(h, s.clamp(0.55, 0.85), l.clamp(0.60, 0.72));
    let bg_l = srgb_luma_tap(0x131318);
    for _ in 0..8 {
        let ol = srgb_luma_tap(out);
        if (ol.max(bg_l) + 0.05) / (ol.min(bg_l) + 0.05) >= 5.0 {
            break;
        }
        let mix_w = |sh: u32| -> u32 {
            let v = ((out >> sh) & 0xFF) as f32;
            (v + (255.0 - v) * 0.08).round().clamp(0.0, 255.0) as u32
        };
        out = (mix_w(16) << 16) | (mix_w(8) << 8) | mix_w(0);
    }
    out
}

pub(crate) fn smooth_obsidian_gradient_colors(
    adaptive_rgb: u32,
    adaptive_frost: bool,
    alpha_top: f32,
    alpha_bot: f32,
) -> (u32, u32) {
    let (top_rgb, bot_rgb) = if !adaptive_frost || (adaptive_rgb & 0x00FF_FFFF) == 0 {
        (0x13151B, 0x0A0B10)
    } else {
        let (h, s, _) = rgb_to_hsl_f(adaptive_rgb);
        if s < 0.06 {
            (0x13151B, 0x0A0B10)
        } else {
            (hsl_to_rgb_u32(h, 0.16, 0.085), hsl_to_rgb_u32(h, 0.20, 0.052))
        }
    };
    let at = (alpha_top.clamp(0.0, 1.0) * 255.0).round() as u32;
    let ab = (alpha_bot.clamp(0.0, 1.0) * 255.0).round() as u32;
    ((at << 24) | top_rgb, (ab << 24) | bot_rgb)
}

pub(crate) fn smooth_rim_gradient_colors(
    adaptive_rgb: u32,
    adaptive_frost: bool,
    rim_intensity: u32,
) -> (u32, u32, u32) {
    let rim_rgb = if !adaptive_frost || (adaptive_rgb & 0x00FF_FFFF) == 0 {
        0xE8EEF8
    } else {
        let acc = smooth_vivid_accent_rgb(adaptive_rgb, true);
        let mix = |sh: u32| -> u32 {
            let a = ((acc >> sh) & 0xFF) as f32;
            (255.0 * 0.78 + a * 0.22).round().clamp(0.0, 255.0) as u32
        };
        (mix(16) << 16) | (mix(8) << 8) | mix(0)
    };
    (
        scale_rim_alpha(0x4800_0000 | rim_rgb, rim_intensity),
        scale_rim_alpha(0x1A00_0000 | rim_rgb, rim_intensity),
        scale_rim_alpha(0x1400_0000 | rim_rgb, rim_intensity),
    )
}

#[inline]
pub(crate) fn smooth_glass_alpha(base_alpha: f32, t: f32, wallpaper_is_light: bool) -> f32 {
    base_alpha + 0.34 * t + if wallpaper_is_light { 0.10 } else { 0.0 }
}

unsafe fn create_fill_brush(
    elem_insp: *mut c_void,
    cfg: &TapConfigSnapshot,
) -> (Option<*mut c_void>, u32) {
    let t = tint_strength_t(cfg.tint_argb) as f32;
    let tint_rgb = if cfg.adaptive_frost { cfg.adaptive_tint_rgb } else { 0 };
    let mode = resolve_effective_mode(cfg.mode);
    let light_shift = cfg.adaptive_frost && cfg.wallpaper_is_light;
    match mode {
        TAP_MODE_CLEAR => {
            if t <= 0.004 {
                (solid_brush(0x0000_0000), 3)
            } else {
                let col = smooth_obsidian_tint(tint_rgb, cfg.adaptive_frost);
                let a = ((t * 0.36).clamp(0.0, 0.48) * 255.0).round() as u32;
                (solid_brush((a << 24) | (col & 0x00FF_FFFF)), 3)
            }
        }
        TAP_MODE_ISLANDS => {
            let col = smooth_obsidian_tint(tint_rgb, cfg.adaptive_frost);
            liquid_glass_brush(
                elem_insp,
                22.0,
                1.55,
                col,
                smooth_glass_alpha(0.46, t, light_shift).clamp(0.42, 0.84),
                glass_fallback_argb(col, f64::from(t), 0x86),
            )
        }
        TAP_MODE_SHELF => {
            let col = smooth_obsidian_tint(tint_rgb, cfg.adaptive_frost);
            liquid_glass_brush(
                elem_insp,
                22.0,
                1.48,
                col,
                smooth_glass_alpha(0.52, t, light_shift).clamp(0.48, 0.88),
                glass_fallback_argb(col, f64::from(t), 0x94),
            )
        }
        TAP_MODE_DOCK => {
            let col = smooth_obsidian_tint(tint_rgb, cfg.adaptive_frost);
            liquid_glass_brush(
                elem_insp,
                24.0,
                1.50,
                col,
                smooth_glass_alpha(0.56, t, light_shift).clamp(0.52, 0.90),
                glass_fallback_argb(col, f64::from(t), 0xA8),
            )
        }
        TAP_MODE_TILES => (solid_brush(0x0000_0000), 3),
        TAP_MODE_NOTCH => liquid_glass_brush(
            elem_insp,
            14.0,
            1.15,
            0x050507,
            0.76 + 0.16 * t,
            glass_fallback_argb(0x050507, f64::from(t), 0xEC),
        ),
        _ => (solid_brush(cfg.tint_argb), 3),
    }
}

pub(crate) unsafe fn boxed_thickness(
    l: u32,
    t: u32,
    r: u32,
    b: u32,
    thickness_dp: *mut c_void,
) -> *mut c_void {
    if thickness_dp.is_null() {
        return std::ptr::null_mut();
    }
    let xaml = format!(
        "<Border xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" BorderThickness=\"{l},{t},{r},{b}\"/>"
    );
    let Some(border) = xaml_reader_load(&xaml) else {
        return std::ptr::null_mut();
    };
    let do_b = com_qi(border, &IID_IDEPENDENCY_OBJECT);
    let out = if !do_b.is_null() {
        let v = do_get_value(do_b, thickness_dp);
        com_release(do_b);
        v
    } else {
        std::ptr::null_mut()
    };
    com_release(border);
    out
}

pub(crate) unsafe fn boxed_corner_radius(r: u32, corner_dp: *mut c_void) -> *mut c_void {
    boxed_corner_radius_4(r, r, r, r, corner_dp)
}

pub(crate) unsafe fn boxed_corner_radius_4(
    tl: u32,
    tr: u32,
    br: u32,
    bl: u32,
    corner_dp: *mut c_void,
) -> *mut c_void {
    if corner_dp.is_null() {
        return std::ptr::null_mut();
    }
    let xaml = format!(
        "<Border xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" CornerRadius=\"{tl},{tr},{br},{bl}\"/>"
    );
    let Some(border) = xaml_reader_load(&xaml) else {
        return std::ptr::null_mut();
    };
    let do_b = com_qi(border, &IID_IDEPENDENCY_OBJECT);
    let out = if !do_b.is_null() {
        let v = do_get_value(do_b, corner_dp);
        com_release(do_b);
        v
    } else {
        std::ptr::null_mut()
    };
    com_release(border);
    out
}

pub(crate) unsafe fn set_corner_radius_4_dp(
    do_iface: *mut c_void,
    dp: *mut c_void,
    box_dp: *mut c_void,
    tl: u32,
    tr: u32,
    br: u32,
    bl: u32,
) {
    if do_iface.is_null() || dp.is_null() || box_dp.is_null() {
        return;
    }
    let cr = boxed_corner_radius_4(tl, tr, br, bl, box_dp);
    if !cr.is_null() {
        let _ = do_set_value(do_iface, dp, cr);
        com_release(cr);
    }
}

pub(crate) unsafe fn boxed_double(v: f64) -> *mut c_void {
    PropertyValue::CreateDouble(v)
        .map(|p| p.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

pub(crate) struct ModifyingGuard;
impl ModifyingGuard {
    pub(crate) fn enter() -> Self {
        MODIFYING.with(|m| m.set(m.get().saturating_add(1)));
        Self
    }
}
impl Drop for ModifyingGuard {
    fn drop(&mut self) {
        MODIFYING.with(|m| m.set(m.get().saturating_sub(1)));
    }
}

pub(crate) fn is_modifying() -> bool {
    MODIFYING.with(|m| m.get() > 0)
}

unsafe fn ensure_ui_props() -> bool {
    let already = UI_STATE.with(|cell| {
        cell.try_borrow()
            .map(|s| s.props.is_some())
            .unwrap_or(false)
    });
    if already {
        return true;
    }
    let Some(new_props) = ThreadProps::init() else {
        return false;
    };
    let surplus = UI_STATE.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut() {
            if state.props.is_none() {
                state.props = Some(new_props);
                return None;
            }
        }
        Some(new_props)
    });
    drop(surplus);
    UI_STATE.with(|cell| {
        cell.try_borrow()
            .map(|s| s.props.is_some())
            .unwrap_or(false)
    })
}

unsafe fn register_target_on_ui_thread(
    ctx: &Arc<TapContext>,
    handle: u64,
    insp: *mut c_void,
    kind: TargetKind,
) -> Option<usize> {
    if insp.is_null() {
        return None;
    }
    let key = canonical_iunknown_key(insp);
    if key == 0 {
        com_release(insp);
        return None;
    }
    let already_tracked = UI_STATE.with(|cell| {
        cell.try_borrow()
            .map(|s| s.targets.contains_key(&key) || s.in_flight.contains(&key))
            .unwrap_or(false)
    });
    if already_tracked {
        if handle != 0 {
            UI_STATE.with(|cell| {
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

    let mut layout_fe = std::ptr::null_mut();
    let mut layout_token = 0i64;
    if kind == TargetKind::BgFill {
        let fe = com_qi(insp, &IID_IFRAMEWORK_ELEMENT);
        if !fe.is_null() {
            let ctx_cb = Arc::clone(ctx);
            let handler = EventHandler::<windows::core::IInspectable>::new(move |_sender, _args| {
                if GLOBAL_SHUTDOWN.load(Ordering::Acquire)
                    || ctx_cb.shutdown.load(Ordering::Acquire)
                    || is_modifying()
                    || IN_LAYOUT_CB.with(|c| c.get())
                {
                    return Ok(());
                }
                let cfg = ctx_cb.snapshot();
                if cfg.enabled && !cfg.shutdown && !cfg.paused_for_fullscreen {
                    struct LayoutGuard;
                    impl LayoutGuard {
                        fn enter() -> Self {
                            IN_LAYOUT_CB.with(|c| c.set(true));
                            Self
                        }
                    }
                    impl Drop for LayoutGuard {
                        fn drop(&mut self) {
                            IN_LAYOUT_CB.with(|c| c.set(false));
                        }
                    }
                    let _g = LayoutGuard::enter();
                    let (_sig, fading) = refresh_island_geometry_on_ui_thread(&ctx_cb, true);
                    if fading {
                        ctx_cb.request_island_settle();
                    }
                }
                Ok(())
            });
            type AddLayoutFn =
                unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT;
            let add_fn: AddLayoutFn = vtable_slot(fe, 49);
            if add_fn(fe, handler.as_raw(), &mut layout_token).is_ok() && layout_token != 0 {
                layout_fe = fe;
            } else {
                layout_token = 0;
                com_release(fe);
            }
        }
    }

    let bar_hwnd = if matches!(
        kind,
        TargetKind::BgFill | TargetKind::SystemTrayGrid | TargetKind::OverflowFlyoutBorder
    ) {
        resolve_bar_hwnd_for_handle(ctx.diag_ptr as *mut c_void, &ctx.registry, handle)
    } else {
        0
    };

    let new_target = TrackedTarget {
        key,
        kind,
        insp,
        do_iface,
        do2_iface,
        layout_fe,
        layout_token,
        cb_tokens: Vec::new(),
        orig_fill: PropSnapshot::default(),
        orig_opacity: PropSnapshot::default(),
        orig_stroke: PropSnapshot::default(),
        orig_stroke_thickness: PropSnapshot::default(),
        orig_radius_x: PropSnapshot::default(),
        orig_radius_y: PropSnapshot::default(),
        orig_margin: PropSnapshot::default(),
        orig_visibility: PropSnapshot::default(),
        orig_bg: PropSnapshot::default(),
        orig_border_brush: PropSnapshot::default(),
        orig_border_thickness: PropSnapshot::default(),
        orig_corner_radius: PropSnapshot::default(),
        orig_padding: PropSnapshot::default(),
        orig_width: PropSnapshot::default(),
        orig_height: PropSnapshot::default(),
        orig_horiz_align: PropSnapshot::default(),
        fill_modified: false,
        opacity_modified: false,
        border_modified: false,
        floating_modified: false,
        vis_modified: false,
        panel_modified: false,
        frame_modified: false,
        tile_modified: false,
        capsule_inset_modified: false,
        orig_theme: None,
        theme_modified: false,
        bar_hwnd,
        last_handle: handle,
        island_rect: None,
        island_rect_f: None,
        comp_capsule: None,
        comp_capsule_failed: false,
        unified_repeater: std::ptr::null_mut(),
        unified_tray_frame: std::ptr::null_mut(),
        orig_repeater_xform: PropSnapshot::default(),
        orig_tray_xform: PropSnapshot::default(),
        unified_apps_dx: 0.0,
        unified_tray_dx: 0.0,
        unified_base_parent_w: 0.0,
        unified_base_apps_l: 0.0,
        unified_base_apps_w: 0.0,
        unified_base_tray_l: 0.0,
        unified_base_tray_w: 0.0,
        cached_rep_anchor: None,
        cached_tray_right_margin: None,
        stable_tray_w: None,
        pending_tray_w: None,
        unified_active: false,
        transient_empty_ticks: 0,
        transient_mid_since: None,
        transient_tray_since: None,
        last_log_sig: None,
        last_tiles_sig: None,
        applied_sig: None,
        reapply_pending: false,
    };
    let rejected = UI_STATE.with(|cell| {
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
    if kind != TargetKind::OverflowFlyoutBorder {
        ensure_tray_subclasses_on_ui_thread();
    }
    match kind {
        TargetKind::BgFill => {
            let count = ctx.set_bg_fill_present(key, true);
            diag_log(&format!(
                "Registered BgFill target key=0x{key:X} handle={handle} total_bg_fills={count}"
            ));
        }
        _ => {
            diag_log(&format!(
                "Registered {kind:?} target key=0x{key:X} handle={handle} hwnd=0x{bar_hwnd:X}"
            ));
        }
    }
    Some(key)
}

unsafe fn remove_handle_on_ui_thread(ctx: &TapContext, handle: u64) {
    let removed = UI_STATE.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return None;
        };
        let key = state.handle_to_key.remove(&handle)?;
        state.in_flight.remove(&key);
        let target = state.targets.remove(&key);
        Some((key, target))
    });
    if let Some((key, target_opt)) = removed {
        let is_bg_fill = target_opt
            .as_ref()
            .is_some_and(|t| t.kind == TargetKind::BgFill);
        drop(target_opt);
        if is_bg_fill {
            clear_bar_metrics(ctx, key);
            let count = ctx.set_bg_fill_present(key, false);
            diag_log(&format!(
                "Removed BgFill target key=0x{key:X} handle={handle} total_bg_fills={count}"
            ));
        }
    }
}

pub(crate) unsafe fn set_boxed_thickness_dp(
    do_iface: *mut c_void,
    dp: *mut c_void,
    box_dp: *mut c_void,
    l: u32,
    t: u32,
    r: u32,
    b: u32,
) {
    if do_iface.is_null() || dp.is_null() || box_dp.is_null() {
        return;
    }
    let val = boxed_thickness(l, t, r, b, box_dp);
    if !val.is_null() {
        let _ = do_set_value(do_iface, dp, val);
        com_release(val);
    }
}

pub(crate) unsafe fn set_solid_brush_dp(do_iface: *mut c_void, dp: *mut c_void, argb: u32) -> HRESULT {
    if do_iface.is_null() || dp.is_null() {
        return E_POINTER;
    }
    let Some(brush) = solid_brush(argb) else {
        return E_FAIL;
    };
    let hr = do_set_value(do_iface, dp, brush);
    com_release(brush);
    hr
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum BrushClass {
    Null,
    Solid,
    LinearGradient,
    Other,
}

pub(crate) fn classify_brush_class_name(cls: &str) -> BrushClass {
    if cls == "Windows.UI.Xaml.Media.SolidColorBrush" {
        BrushClass::Solid
    } else if cls == "Windows.UI.Xaml.Media.LinearGradientBrush" {
        BrushClass::LinearGradient
    } else if cls.is_empty() {
        BrushClass::Null
    } else {
        BrushClass::Other
    }
}

pub(crate) unsafe fn detect_brush_class(val: *mut c_void) -> BrushClass {
    if val.is_null() {
        BrushClass::Null
    } else {
        classify_brush_class_name(&insp_get_class_name(val))
    }
}

/// Applies an ARGB brush matching the runtime WinRT brush type already expected by
/// VisualStateManager Storyboard `ColorAnimation`s so animations never throw `0x800F1000`.
pub(crate) unsafe fn set_type_matched_brush_dp(
    do_iface: *mut c_void,
    dp: *mut c_void,
    orig: &PropSnapshot,
    argb: u32,
    allow_when_null: bool,
) -> HRESULT {
    if do_iface.is_null() || dp.is_null() {
        return E_POINTER;
    }
    match detect_brush_class(orig.val) {
        BrushClass::LinearGradient => set_brush_dp(do_iface, dp, linear_glass_brush(argb, argb)),
        BrushClass::Solid => set_solid_brush_dp(do_iface, dp, argb),
        BrushClass::Null if allow_when_null => set_solid_brush_dp(do_iface, dp, argb),
        BrushClass::Null | BrushClass::Other => S_FALSE,
    }
}

fn target_kind_is_styled(kind: TargetKind, cfg: &TapConfigSnapshot) -> bool {
    let mode = resolve_effective_mode(cfg.mode);
    match kind {
        TargetKind::BgFill | TargetKind::BgStroke => true,
        TargetKind::SystemTrayGrid => matches!(mode, TAP_MODE_ISLANDS | TAP_MODE_SHELF),
        TargetKind::TrayTile => mode == TAP_MODE_TILES,
        TargetKind::TaskButtonBg | TargetKind::RunningIndicator => matches!(
            mode,
            TAP_MODE_CLEAR
                | TAP_MODE_TILES
                | TAP_MODE_ISLANDS
                | TAP_MODE_SHELF
                | TAP_MODE_DOCK
                | TAP_MODE_NOTCH
        ),
        TargetKind::TrayInnerBg => matches!(
            mode,
            TAP_MODE_CLEAR | TAP_MODE_ISLANDS | TAP_MODE_SHELF | TAP_MODE_TILES | TAP_MODE_DOCK | TAP_MODE_NOTCH
        ),
        TargetKind::SearchPillBg => matches!(
            mode,
            TAP_MODE_ISLANDS | TAP_MODE_SHELF | TAP_MODE_TILES | TAP_MODE_DOCK | TAP_MODE_NOTCH
        ),
        TargetKind::SearchInnerBg => mode == TAP_MODE_TILES,
        TargetKind::TaskbarFrame | TargetKind::RootGrid => false,
        TargetKind::OverflowFlyoutBorder => cfg.flyout_enabled(),
    }
}

unsafe fn find_root_grid_for_bg_fill(
    vth_statics: *mut c_void,
    bg_fill_do: *mut c_void,
) -> (*mut c_void, *mut c_void) {
    if vth_statics.is_null() || bg_fill_do.is_null() {
        return (std::ptr::null_mut(), std::ptr::null_mut());
    }
    let bg_parent = vth_get_parent(vth_statics, bg_fill_do);
    if bg_parent.is_null() {
        return (std::ptr::null_mut(), std::ptr::null_mut());
    }
    let mut root_grid = std::ptr::null_mut();
    com_add_ref(bg_parent);
    let mut cur = bg_parent;
    for _ in 0..6 {
        let next = vth_get_parent(vth_statics, cur);
        com_release(cur);
        if next.is_null() {
            break;
        }
        let n = fe_get_name(next);
        let t = insp_get_class_name(next);
        if n.eq_ignore_ascii_case("RootGrid") && t.ends_with("Grid") {
            root_grid = next;
            break;
        }
        cur = next;
    }
    (bg_parent, root_grid)
}

unsafe fn find_system_tray_frame_for_root(
    vth_statics: *mut c_void,
    root_grid: *mut c_void,
) -> *mut c_void {
    if vth_statics.is_null() || root_grid.is_null() {
        return std::ptr::null_mut();
    }
    com_add_ref(root_grid);
    let mut anc = root_grid;
    for _ in 0..4 {
        let parent = vth_get_parent(vth_statics, anc);
        com_release(anc);
        if parent.is_null() {
            break;
        }
        let scount = vth_get_children_count(vth_statics, parent).min(16);
        for i in 0..scount {
            let sib = vth_get_child(vth_statics, parent, i);
            if sib.is_null() {
                continue;
            }
            let st = insp_get_class_name(sib);
            let sn = fe_get_name(sib);
            if is_system_tray_frame_node(&st, &sn) {
                com_release(parent);
                return sib;
            }
            com_release(sib);
        }
        anc = parent;
    }
    std::ptr::null_mut()
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LayoutRect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

unsafe fn fe_get_layout_slot(
    statics: *mut c_void,
    insp: *mut c_void,
) -> Option<(f64, f64, f64, f64)> {
    if statics.is_null() || insp.is_null() {
        return None;
    }
    let fe = com_qi(insp, &IID_IFRAMEWORK_ELEMENT);
    if fe.is_null() {
        return None;
    }
    type GetLayoutSlotFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut LayoutRect) -> HRESULT;
    let get_slot: GetLayoutSlotFn = vtable_slot(statics, 7);
    let mut rc = LayoutRect {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };
    let hr = get_slot(statics, fe, &mut rc);
    com_release(fe);
    if hr.is_ok()
        && rc.x.is_finite()
        && rc.y.is_finite()
        && rc.width.is_finite()
        && rc.height.is_finite()
        && rc.width >= 0.0
        && rc.height >= 0.0
    {
        Some((
            f64::from(rc.x),
            f64::from(rc.y),
            f64::from(rc.width),
            f64::from(rc.height),
        ))
    } else {
        None
    }
}

unsafe fn element_set_is_translation_enabled(insp: *mut c_void, enabled: bool) -> bool {
    if insp.is_null() {
        return false;
    }
    let ui_elem = com_qi(insp, &IID_IUI_ELEMENT);
    if ui_elem.is_null() {
        return false;
    }
    let statics = ro_get_static(
        "Windows.UI.Xaml.Hosting.ElementCompositionPreview",
        &IID_IELEMENT_COMPOSITION_PREVIEW_STATICS2,
    );
    if statics.is_null() {
        com_release(ui_elem);
        return false;
    }
    type SetIsTransFn = unsafe extern "system" fn(*mut c_void, *mut c_void, u8) -> HRESULT;
    let set_fn: SetIsTransFn = vtable_slot(statics, 8);
    let hr = set_fn(statics, ui_elem, u8::from(enabled));
    com_release(statics);
    com_release(ui_elem);
    hr.is_ok()
}

unsafe fn stop_comp_translation(insp: *mut c_void) {
    if let Some(vis) = element_get_visual(insp) {
        if let Ok(props) = vis.Properties() {
            let h = HSTRING::from("Translation");
            let _ = props.StopAnimation(&h);
            let _ = props.InsertVector3(&h, Vector3::new(0.0, 0.0, 0.0));
        }
    }
}

unsafe fn animate_translate_x_hybrid(
    target_insp: *mut c_void,
    rt_dp: *mut c_void,
    prev_dx: f64,
    next_dx: f64,
    animate: bool,
) -> bool {
    if !set_translate_x_transform(target_insp, rt_dp, next_dx) {
        return false;
    }
    let delta = prev_dx - next_dx;
    if !animate || !delta.is_finite() || delta.abs() < 1.5 {
        return true;
    }
    if !element_set_is_translation_enabled(target_insp, true) {
        return true;
    }
    let Some(vis) = element_get_visual(target_insp) else {
        return true;
    };
    let (Ok(comp), Ok(props)) = (vis.Compositor(), vis.Properties()) else {
        return true;
    };
    let _ = (|| -> windows::core::Result<()> {
        let h = HSTRING::from("Translation");
        let _ = props.InsertVector3(&h, Vector3::new(delta as f32, 0.0, 0.0));
        let easing = comp.CreateCubicBezierEasingFunction(
            Vector2::new(0.20, 1.0),
            Vector2::new(0.32, 1.0),
        )?;
        let anim = comp.CreateVector3KeyFrameAnimation()?;
        anim.SetDuration(TimeSpan { Duration: 2_200_000 })?;
        anim.InsertKeyFrame(0.0, Vector3::new(delta as f32, 0.0, 0.0))?;
        anim.InsertKeyFrameWithEasingFunction(1.0, Vector3::new(0.0, 0.0, 0.0), &easing)?;
        props.StartAnimation(&h, &anim)?;
        Ok(())
    })();
    true
}

/// Stabilizes tray width changes in Smooth Islands mode so clock-digit changes and brief
/// 1-tick tray blinks never shift the centered App Dock left/right.
/// Returns `(centering_w, next_stable, next_pending, should_settle)`.
fn stabilize_smooth_islands_tray_width(
    raw_tray_w: f64,
    prev_stable: Option<f64>,
    pending: Option<(f64, std::time::Instant)>,
    now: std::time::Instant,
) -> (f64, Option<f64>, Option<(f64, std::time::Instant)>, bool) {
    const MICRO_DEADBAND_DIP: f64 = 10.0;
    const DEBOUNCE_MS: u64 = 180;
    let Some(prev) = prev_stable else {
        return (raw_tray_w, Some(raw_tray_w), None, false);
    };
    if (raw_tray_w - prev).abs() < MICRO_DEADBAND_DIP {
        return (prev, Some(prev), None, false);
    }
    if let Some((pw, since)) = pending {
        if (raw_tray_w - pw).abs() < 4.0 {
            if now.duration_since(since) >= std::time::Duration::from_millis(DEBOUNCE_MS) {
                return (raw_tray_w, Some(raw_tray_w), None, false);
            }
            return (prev, Some(prev), Some((pw, since)), true);
        }
    }
    (prev, Some(prev), Some((raw_tray_w, now)), true)
}

pub(crate) fn is_transient_tray_slack(tr_aw: f64, tray_rel_r: f64) -> bool {
    tr_aw.is_finite() && tray_rel_r.is_finite() && (tr_aw - tray_rel_r) > 22.0
}

pub(crate) fn is_transient_centered_midpoint_shift(
    parent_w: f64,
    prev_base_l: f64,
    prev_apps_w: f64,
    next_base_l: f64,
    next_apps_w: f64,
) -> bool {
    if !parent_w.is_finite()
        || !prev_base_l.is_finite()
        || !prev_apps_w.is_finite()
        || !next_base_l.is_finite()
        || !next_apps_w.is_finite()
    {
        return false;
    }
    let half = parent_w * 0.5;
    ((prev_base_l + prev_apps_w * 0.5) - half).abs() < 4.0
        && ((next_base_l + next_apps_w * 0.5) - half).abs() > 4.0
}

pub(crate) fn should_defer_transient_layout(
    since: &mut Option<std::time::Instant>,
    now: std::time::Instant,
    max_hold_ms: u64,
) -> bool {
    let start = *since.get_or_insert(now);
    now.duration_since(start) < std::time::Duration::from_millis(max_hold_ms)
}

unsafe fn set_translate_x_transform(
    target_do: *mut c_void,
    rt_dp: *mut c_void,
    dx: f64,
) -> bool {
    if target_do.is_null() || rt_dp.is_null() || !dx.is_finite() {
        return false;
    }
    let xaml = format!(
        "<TranslateTransform xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" X=\"{dx:.2}\" Y=\"0\"/>"
    );
    let Some(xf) = xaml_reader_load(&xaml) else {
        return false;
    };
    let ok = do_set_value(target_do, rt_dp, xf).is_ok();
    com_release(xf);
    ok
}

unsafe fn clear_unified_dock_transforms(target: &mut TrackedTarget, rt_dp: *mut c_void) {
    if target.unified_active {
        let _guard = ModifyingGuard::enter();
        if !target.unified_repeater.is_null() && !rt_dp.is_null() {
            stop_comp_translation(target.unified_repeater);
            target
                .orig_repeater_xform
                .restore(target.unified_repeater, rt_dp, false);
        }
        if !target.unified_tray_frame.is_null() && !rt_dp.is_null() {
            stop_comp_translation(target.unified_tray_frame);
            target
                .orig_tray_xform
                .restore(target.unified_tray_frame, rt_dp, false);
        }
    }
    if !target.unified_repeater.is_null() {
        com_release(target.unified_repeater);
        target.unified_repeater = std::ptr::null_mut();
    }
    if !target.unified_tray_frame.is_null() {
        com_release(target.unified_tray_frame);
        target.unified_tray_frame = std::ptr::null_mut();
    }
    target.orig_repeater_xform = PropSnapshot::default();
    target.orig_tray_xform = PropSnapshot::default();
    target.unified_apps_dx = 0.0;
    target.unified_tray_dx = 0.0;
    target.unified_base_parent_w = 0.0;
    target.unified_base_apps_l = 0.0;
    target.unified_base_apps_w = 0.0;
    target.unified_base_tray_l = 0.0;
    target.unified_base_tray_w = 0.0;
    target.stable_tray_w = None;
    target.pending_tray_w = None;
    target.transient_mid_since = None;
    target.transient_tray_since = None;
    target.unified_active = false;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UnifiedDockLayout {
    pub apps_base_l: f64,
    pub tray_base_l: f64,
    pub apps_dx: f64,
    pub tray_dx: f64,
    pub cap_l: f64,
    pub cap_w: f64,
    pub total_w: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SmoothIslandsLayout {
    pub apps_base_l: f64,
    pub tray_base_l: f64,
    pub apps_dx: f64,
    pub tray_dx: f64,
    pub dock_cap_l: f64,
    pub dock_cap_w: f64,
    pub tray_cap_l: f64,
    pub tray_cap_w: f64,
    pub has_tray: bool,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_smooth_islands_layout(
    parent_w: f64,
    rep_untransformed_ox: f64,
    apps_rel: (f64, f64),
    tray_opt: Option<(f64, (f64, f64))>,
    pad_x: f64,
    tray_pad_x: f64,
    gap: f64,
    hud_left_w: f64,
    hud_right_w: f64,
) -> Option<SmoothIslandsLayout> {
    if !parent_w.is_finite() || parent_w < 240.0 || !rep_untransformed_ox.is_finite() {
        return None;
    }
    let apps_w = (apps_rel.1 - apps_rel.0).max(0.0);
    if apps_w < 24.0 || !apps_rel.0.is_finite() || !apps_rel.1.is_finite() {
        return None;
    }
    let dock_cap_w = apps_w + pad_x * 2.0;
    let (has_tray, tray_untransformed_ox, tray_rel_l, tray_w, tray_cap_w) = match tray_opt {
        Some((tox, (trl, trr)))
            if tox.is_finite() && trl.is_finite() && trr.is_finite() && (trr - trl) >= 24.0 =>
        {
            let tw = trr - trl;
            (true, tox, trl, tw, tw + tray_pad_x * 2.0)
        }
        _ => (false, 0.0, 0.0, 0.0, 0.0),
    };
    let core_w = if has_tray {
        dock_cap_w + gap + tray_cap_w
    } else {
        dock_cap_w
    };
    let max_span = parent_w - 28.0;
    if core_w > max_span {
        return None;
    }

    let mut eff_l = if hud_left_w.is_finite() && hud_left_w > 4.0 {
        hud_left_w + gap
    } else {
        0.0
    };
    let mut eff_r = if has_tray && hud_right_w.is_finite() && hud_right_w > 4.0 {
        hud_right_w + gap
    } else {
        0.0
    };
    if core_w + eff_l + eff_r > max_span {
        eff_r = 0.0;
    }
    if core_w + eff_l + eff_r > max_span {
        eff_l = 0.0;
    }
    let full_w = core_w + eff_l + eff_r;
    let row_l = ((parent_w - full_w) * 0.5).max(14.0);
    let dock_cap_l = row_l + eff_l;
    let tray_cap_l = if has_tray {
        dock_cap_l + dock_cap_w + gap
    } else {
        0.0
    };

    let apps_base_l = rep_untransformed_ox + apps_rel.0;
    let apps_dx = (dock_cap_l + pad_x) - apps_base_l;
    let tray_base_l = tray_untransformed_ox + tray_rel_l;
    let tray_dx = if has_tray {
        (tray_cap_l + tray_pad_x) - tray_base_l
    } else {
        0.0
    };
    let _ = tray_w;
    Some(SmoothIslandsLayout {
        apps_base_l,
        tray_base_l,
        apps_dx,
        tray_dx,
        dock_cap_l,
        dock_cap_w,
        tray_cap_l,
        tray_cap_w,
        has_tray,
    })
}

pub(crate) fn compute_unified_dock_layout(
    parent_w: f64,
    rep_untransformed_ox: f64,
    apps_rel: (f64, f64),
    tray_untransformed_ox: f64,
    tray_rel: (f64, f64),
    pad_x: f64,
    gap: f64,
) -> Option<UnifiedDockLayout> {
    if !parent_w.is_finite()
        || !rep_untransformed_ox.is_finite()
        || !apps_rel.0.is_finite()
        || !apps_rel.1.is_finite()
        || !tray_untransformed_ox.is_finite()
        || !tray_rel.0.is_finite()
        || !tray_rel.1.is_finite()
        || !pad_x.is_finite()
        || !gap.is_finite()
        || parent_w < 240.0
    {
        return None;
    }
    let apps_w = (apps_rel.1 - apps_rel.0).max(0.0);
    let tray_w = (tray_rel.1 - tray_rel.0).max(0.0);
    let total_w = apps_w + gap + tray_w;
    if apps_w < 24.0 || tray_w < 24.0 || total_w + pad_x * 2.0 > parent_w - 8.0 {
        return None;
    }
    let apps_base_l = rep_untransformed_ox + apps_rel.0;
    let tray_base_l = tray_untransformed_ox + tray_rel.0;
    let group_l = ((parent_w - total_w) * 0.5).max(pad_x + 4.0);
    let apps_dx = group_l - apps_base_l;
    let tray_dx = (group_l + apps_w + gap) - tray_base_l;
    let cap_l = (group_l - pad_x).max(0.0);
    let cap_w = (total_w + pad_x * 2.0).min(parent_w - cap_l);
    Some(UnifiedDockLayout {
        apps_base_l,
        tray_base_l,
        apps_dx,
        tray_dx,
        cap_l,
        cap_w,
        total_w,
    })
}

unsafe fn measure_visible_tray_span(
    vth_statics: *mut c_void,
    tray_frame: *mut c_void,
    rel_ancestor: *mut c_void,
    parent_w: f64,
    log_tiles: bool,
) -> Option<(f64, f64)> {
    if vth_statics.is_null() || tray_frame.is_null() || rel_ancestor.is_null() {
        return None;
    }
    let mut min_x = f64::MAX;
    let mut max_x = f64::MIN;
    let mut sec_min_x = f64::MAX;
    let mut sec_max_x = f64::MIN;
    let mut detail = String::new();
    let mut stack: Vec<(*mut c_void, u32)> = Vec::new();
    com_add_ref(tray_frame);
    stack.push((tray_frame, 0));
    let mut visited = 0u32;
    while let Some((node, depth)) = stack.pop() {
        visited += 1;
        if visited > 96 || depth > 5 {
            com_release(node);
            continue;
        }
        let t = insp_get_class_name(node);
        let n = fe_get_name(node);
        if n.eq_ignore_ascii_case("ShowDesktopStack") {
            com_release(node);
            continue;
        }
        let is_sec_clock = n.eq_ignore_ascii_case("SecondaryClockStack");
        if depth > 0 && ui_is_visible(node) && (is_tray_tile_owner(&t, &n) || is_sec_clock) {
            let (aw, _ah) = fe_get_actual_size(node);
            if aw >= 8.0 {
                if let Some((ox, _oy)) = ui_origin_in_visual(node, rel_ancestor) {
                    let r = ox + aw;
                    if ox >= -8.0 && r <= parent_w + 8.0 {
                        if log_tiles {
                            if !detail.is_empty() {
                                detail.push_str(", ");
                            }
                            detail.push_str(&format!("{n}@({ox:.1}+{aw:.1}={r:.1})"));
                        }
                        if is_sec_clock {
                            sec_min_x = sec_min_x.min(ox);
                            sec_max_x = sec_max_x.max(r);
                        } else {
                            min_x = min_x.min(ox);
                            max_x = max_x.max(r);
                        }
                    }
                }
            }
            com_release(node);
            continue;
        }
        let count = vth_get_children_count(vth_statics, node).min(24);
        for i in 0..count {
            let child = vth_get_child(vth_statics, node, i);
            if !child.is_null() {
                stack.push((child, depth + 1));
            }
        }
        com_release(node);
    }
    if log_tiles && !detail.is_empty() {
        diag_log(&format!("UnifiedDock tray_tiles=[{detail}]"));
    }
    if min_x < max_x && (max_x - min_x) >= 24.0 {
        Some((min_x, max_x))
    } else if sec_min_x < sec_max_x && (sec_max_x - sec_min_x) >= 24.0 {
        Some((sec_min_x, sec_max_x))
    } else if let Some((tx, _ty)) = ui_origin_in_visual(tray_frame, rel_ancestor) {
        let (tw, _th) = fe_get_actual_size(tray_frame);
        let ur = (tx + tw - 12.0).max(tx);
        (ur - tx >= 24.0).then_some((tx, ur))
    } else {
        None
    }
}

unsafe fn measure_visible_repeater_rel_span(
    vth_statics: *mut c_void,
    layout_info_statics: *mut c_void,
    repeater: *mut c_void,
    parent_w: f64,
    parent_h: f64,
) -> Option<(f64, f64)> {
    if vth_statics.is_null() || repeater.is_null() {
        return None;
    }
    let mut spans = Vec::new();
    let count = vth_get_children_count(vth_statics, repeater).min(128);
    for i in 0..count {
        let child = vth_get_child(vth_statics, repeater, i);
        if child.is_null() {
            continue;
        }
        if ui_is_visible(child) {
            let opacity = ui_get_opacity(child);
            // Prefer LayoutInformation::GetLayoutSlot because it returns the settled layout
            // rect immediately on Frame 0 (immune to in-flight RepositionThemeTransition offsets
            // and RenderSize shrinkage that caused +-11 DIP dock bounce!). Require opacity >= 0.85
            // so fading-out closed TaskListButtons do not hold the old dock width.
            let measured = if opacity >= 0.85 {
                let slot_opt = fe_get_layout_slot(layout_info_statics, child)
                    .filter(|&(x, y, w, h)| w >= 4.0 && h >= 4.0 && x > -500.0 && y > -500.0);
                if let Some((x, y, w, h)) = slot_opt {
                    Some((x, y, w, h))
                } else {
                    let (aw, ah) = fe_get_actual_size(child);
                    ui_origin_in_visual(child, repeater).and_then(|(ox, oy)| {
                        (aw >= 4.0 && ah >= 4.0 && ox > -500.0 && oy > -500.0)
                            .then_some((ox, oy, aw, ah))
                    })
                }
            } else {
                None
            };
            if let Some((ox, oy, cw, ch)) = measured {
                let t = insp_get_class_name(child);
                let n = fe_get_name(child);
                let is_start = is_start_button_owner(&t, &n);
                let is_task_btn = t.eq_ignore_ascii_case("Taskbar.TaskListButton");
                let is_system_tray = is_repeater_system_tray_child(vth_statics, child, &t, &n);
                spans.push(IslandChildSpan {
                    key: canonical_iunknown_key(child),
                    x0: ox,
                    x1: ox + cw,
                    y0: oy,
                    y1: oy + ch,
                    opacity,
                    is_start,
                    is_task_btn,
                    is_system_tray,
                });
            }
        }
        com_release(child);
    }
    analyze_taskbar_clusters(&spans, parent_w, parent_h).map(|a| a.primary)
}

unsafe fn resolve_bar_hwnd_for_handle(
    diag: *mut c_void,
    registry: &Arc<Mutex<TreeRegistry>>,
    handle: u64,
) -> isize {
    if diag.is_null() || handle == 0 {
        return 0;
    }
    let src_handle = registry
        .lock()
        .ok()
        .and_then(|r| r.find_desktop_xaml_source_handle(handle))
        .unwrap_or(0);
    if src_handle == 0 {
        return 0;
    }
    let diag_vtbl = &**(diag as *const *const IXamlDiagnosticsVtbl);
    let mut src_insp = std::ptr::null_mut();
    let hr = (diag_vtbl.get_iinspectable_from_handle)(diag, src_handle, &mut src_insp);
    if hr.is_err() || src_insp.is_null() {
        return 0;
    }
    let native = com_qi(src_insp, &IID_IDESKTOP_WINDOW_XAML_SOURCE_NATIVE);
    com_release(src_insp);
    if native.is_null() {
        return 0;
    }
    type GetWindowHandleFn = unsafe extern "system" fn(*mut c_void, *mut HWND) -> HRESULT;
    // IDesktopWindowXamlSourceNative inherits IUnknown: AttachToWindow = slot 3, get_WindowHandle = slot 4.
    let get_hwnd: GetWindowHandleFn = vtable_slot(native, 4);
    let mut bridge = HWND::default();
    let hr = get_hwnd(native, &mut bridge);
    com_release(native);
    if hr.is_err() || bridge.0.is_null() {
        return 0;
    }
    let root = GetAncestor(bridge, GA_ROOT);
    if !root.0.is_null() {
        root.0 as isize
    } else {
        bridge.0 as isize
    }
}

fn dip_to_x10(val: f64) -> u32 {
    if !val.is_finite() || val <= 0.0 {
        0
    } else {
        (val * 10.0).round().clamp(0.0, f64::from(u32::MAX)) as u32
    }
}

fn publish_bar_metrics(
    ctx: &TapContext,
    target: &mut TrackedTarget,
    bounds: &IslandBoundsResult,
) -> bool {
    if target.bar_hwnd == 0 && target.last_handle != 0 {
        target.bar_hwnd = unsafe {
            resolve_bar_hwnd_for_handle(
                ctx.diag_ptr as *mut c_void,
                &ctx.registry,
                target.last_handle,
            )
        };
    }
    let Some(shared) = ctx.shared() else {
        return false;
    };
    let key_u64 = target.key as u64;
    let key_lo = key_u64 as u32;
    let key_hi = (key_u64 >> 32) as u32;
    let hwnd_u64 = target.bar_hwnd as u64;
    let hwnd_lo = hwnd_u64 as u32;
    let hwnd_hi = (hwnd_u64 >> 32) as u32;
    let bw = dip_to_x10(bounds.bar_w);
    let cl = dip_to_x10(bounds.content_left);
    let cr = dip_to_x10(bounds.content_right);
    let lwr = dip_to_x10(bounds.left_widget_right);
    let tl = dip_to_x10(bounds.tray_left);
    let tr = dip_to_x10(bounds.tray_right);

    let mut chosen_idx: Option<usize> = None;
    let mut first_free: Option<usize> = None;
    for (idx, slot) in shared.bars.iter().enumerate() {
        let valid = slot.valid.load(Ordering::Acquire) != 0;
        if valid
            && slot.bg_key_lo.load(Ordering::Relaxed) == key_lo
            && slot.bg_key_hi.load(Ordering::Relaxed) == key_hi
        {
            chosen_idx = Some(idx);
            break;
        }
        if !valid && first_free.is_none() {
            first_free = Some(idx);
        }
    }
    let Some(idx) = chosen_idx.or(first_free) else {
        return false;
    };
    let slot = &shared.bars[idx];
    let was_valid = slot.valid.load(Ordering::Acquire) != 0;
    let changed = !was_valid
        || slot.bar_w_dip_x10.load(Ordering::Relaxed) != bw
        || slot.content_left_dip_x10.load(Ordering::Relaxed) != cl
        || slot.content_right_dip_x10.load(Ordering::Relaxed) != cr
        || slot.left_widget_right_dip_x10.load(Ordering::Relaxed) != lwr
        || slot.tray_left_dip_x10.load(Ordering::Relaxed) != tl
        || slot.tray_right_dip_x10.load(Ordering::Relaxed) != tr
        || slot.hwnd_lo.load(Ordering::Relaxed) != hwnd_lo
        || slot.hwnd_hi.load(Ordering::Relaxed) != hwnd_hi;
    if !changed {
        return false;
    }
    slot.bar_w_dip_x10.store(bw, Ordering::Relaxed);
    slot.content_left_dip_x10.store(cl, Ordering::Relaxed);
    slot.content_right_dip_x10.store(cr, Ordering::Relaxed);
    slot.left_widget_right_dip_x10.store(lwr, Ordering::Relaxed);
    slot.tray_left_dip_x10.store(tl, Ordering::Relaxed);
    slot.tray_right_dip_x10.store(tr, Ordering::Relaxed);
    slot.hwnd_lo.store(hwnd_lo, Ordering::Relaxed);
    slot.hwnd_hi.store(hwnd_hi, Ordering::Relaxed);
    slot.bg_key_lo.store(key_lo, Ordering::Relaxed);
    slot.bg_key_hi.store(key_hi, Ordering::Relaxed);
    slot.valid.store(1, Ordering::Release);
    let count = shared
        .bars
        .iter()
        .filter(|s| s.valid.load(Ordering::Acquire) != 0)
        .count() as u32;
    shared.bar_count.store(count, Ordering::Release);
    shared.metrics_seq.fetch_add(1, Ordering::AcqRel);
    true
}

fn clear_bar_metrics(ctx: &TapContext, bg_key: usize) {
    let Some(shared) = ctx.shared() else {
        return;
    };
    let key_u64 = bg_key as u64;
    let key_lo = key_u64 as u32;
    let key_hi = (key_u64 >> 32) as u32;
    let mut cleared = false;
    for slot in &shared.bars {
        if slot.valid.load(Ordering::Acquire) != 0
            && slot.bg_key_lo.load(Ordering::Relaxed) == key_lo
            && slot.bg_key_hi.load(Ordering::Relaxed) == key_hi
        {
            slot.valid.store(0, Ordering::Release);
            slot.bg_key_lo.store(0, Ordering::Relaxed);
            slot.bg_key_hi.store(0, Ordering::Relaxed);
            slot.hwnd_lo.store(0, Ordering::Relaxed);
            slot.hwnd_hi.store(0, Ordering::Relaxed);
            cleared = true;
        }
    }
    if cleared {
        let count = shared
            .bars
            .iter()
            .filter(|s| s.valid.load(Ordering::Acquire) != 0)
            .count() as u32;
        shared.bar_count.store(count, Ordering::Release);
        shared.metrics_seq.fetch_add(1, Ordering::AcqRel);
    }
}

unsafe fn clear_island_capsule(target: &mut TrackedTarget, rt_dp: *mut c_void) {
    clear_unified_dock_transforms(target, rt_dp);
    if let Some(mut cap) = target.comp_capsule.take() {
        cap.clear();
    }
    target.island_rect = None;
    target.island_rect_f = None;
}

#[inline]
fn should_hide_for_empty_geom(ticks: &mut u8) -> bool {
    *ticks = ticks.saturating_add(1);
    *ticks >= 4
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TilesFrostPalette {
    base_rgb: u32,
    tray_alpha: f32,
    slot_tint_top_argb: u32,
    slot_tint_bot_argb: u32,
    rim_top_argb: u32,
    rim_mid_argb: u32,
    rim_bot_argb: u32,
    blur_sigma: f32,
    saturation: f32,
}

fn tiles_frost_palette(cfg: &TapConfigSnapshot) -> TilesFrostPalette {
    let t = tint_strength_t(cfg.tint_argb) as f32;
    let adaptive_rgb = if cfg.adaptive_frost { cfg.adaptive_tint_rgb } else { 0 };
    let pack = |rgb: u32, a: f32| {
        (((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24) | (rgb & 0x00FF_FFFF)
    };
    if cfg.adaptive_frost && cfg.wallpaper_is_light {
        let base_rgb = blend_adaptive_tint(0xDCE0E8, adaptive_rgb, 0.16);
        TilesFrostPalette {
            base_rgb,
            tray_alpha: (0.42 + 0.24 * t).clamp(0.42, 0.72),
            slot_tint_top_argb: pack(base_rgb, (0.38 + 0.22 * t).clamp(0.38, 0.68)),
            slot_tint_bot_argb: pack(base_rgb, (0.48 + 0.24 * t).clamp(0.48, 0.76)),
            rim_top_argb: scale_rim_alpha(0x58FF_FFFF, cfg.rim_intensity),
            rim_mid_argb: scale_rim_alpha(0x2EFF_FFFF, cfg.rim_intensity),
            rim_bot_argb: scale_rim_alpha(0x22FF_FFFF, cfg.rim_intensity),
            blur_sigma: 20.0,
            saturation: 1.35,
        }
    } else {
        let base_rgb = blend_adaptive_tint(0x161922, adaptive_rgb, 0.24);
        TilesFrostPalette {
            base_rgb,
            tray_alpha: (0.54 + 0.26 * t).clamp(0.54, 0.84),
            slot_tint_top_argb: pack(base_rgb, (0.50 + 0.24 * t).clamp(0.50, 0.80)),
            slot_tint_bot_argb: pack(base_rgb, (0.60 + 0.24 * t).clamp(0.60, 0.88)),
            rim_top_argb: scale_rim_alpha(0x44FF_FFFF, cfg.rim_intensity),
            rim_mid_argb: scale_rim_alpha(0x22FF_FFFF, cfg.rim_intensity),
            rim_bot_argb: scale_rim_alpha(0x18FF_FFFF, cfg.rim_intensity),
            blur_sigma: 20.0,
            saturation: 1.35,
        }
    }
}

#[inline]
fn should_style_system_tray_pill(active: bool, effective_mode: u32) -> bool {
    active && matches!(effective_mode, TAP_MODE_ISLANDS | TAP_MODE_SHELF)
}

fn island_bounds_sig(bounds: &IslandBoundsResult, sig_hash: &mut u64) {
    for &(_, a, b, op) in bounds.tile_items.iter().take(32) {
        *sig_hash = sig_hash.wrapping_mul(0x100_0000_01b3) ^ ((a * 10.0).round() as i64 as u64);
        *sig_hash = sig_hash.wrapping_mul(0x100_0000_01b3) ^ ((b * 10.0).round() as i64 as u64);
        *sig_hash = sig_hash.wrapping_mul(0x100_0000_01b3) ^ ((op * 100.0).round() as u64);
    }
    if let Some((l, w, _, _, _, _)) = bounds.geom {
        *sig_hash = sig_hash.wrapping_mul(0x100_0000_01b3) ^ u64::from(l);
        *sig_hash = sig_hash.wrapping_mul(0x100_0000_01b3) ^ u64::from(w);
    }
}

unsafe fn apply_island_or_shelf_geometry(
    ctx: &TapContext,
    target: &mut TrackedTarget,
    props: &PropsCopy,
    vth_statics: *mut c_void,
    cfg: &TapConfigSnapshot,
    animate: bool,
    reset_xaml_chrome: bool,
) -> (bool, u64, bool) {
    let eff_mode = resolve_effective_mode(cfg.mode);
    let is_tiles = eff_mode == TAP_MODE_TILES;
    let is_notch = eff_mode == TAP_MODE_NOTCH;
    let is_shelf = eff_mode == TAP_MODE_SHELF;
    let is_unified_dock = eff_mode == TAP_MODE_DOCK;
    let is_smooth_islands = eff_mode == TAP_MODE_ISLANDS;
    let compact_extra = if cfg.compact_height { 2u32 } else { 0u32 };
    let (pad_x, mt, mb, default_r, base_rim_top, base_rim_mid, base_rim_bot, stroke_px) =
        match eff_mode {
            TAP_MODE_SHELF => (
                18.0,
                2u32,
                0u32,
                20u32,
                0x84FF_FFFFu32,
                0x2CFF_FFFFu32,
                0x06FF_FFFFu32,
                1.2f32,
            ),
            TAP_MODE_NOTCH => (
                16.0,
                2u32,
                0u32,
                14u32,
                0x76FF_FFFFu32,
                0x24FF_FFFFu32,
                0x06FF_FFFFu32,
                1.1f32,
            ),
            TAP_MODE_DOCK => (
                18.0,
                3u32 + compact_extra,
                5u32 + compact_extra,
                22u32,
                0x64FF_FFFFu32,
                0x1EFF_FFFFu32,
                0x2CFF_FFFFu32,
                1.0f32,
            ),
            _ => (
                12.0,
                3u32 + compact_extra,
                5u32 + compact_extra,
                20u32,
                0x48FF_FFFFu32,
                0x1AFF_FFFFu32,
                0x14FF_FFFFu32,
                1.0f32,
            ),
        };
    let (rim_top, rim_mid, rim_bot) = if is_smooth_islands {
        smooth_rim_gradient_colors(cfg.adaptive_tint_rgb, cfg.adaptive_frost, cfg.rim_intensity)
    } else {
        (
            scale_rim_alpha(base_rim_top, cfg.rim_intensity),
            scale_rim_alpha(base_rim_mid, cfg.rim_intensity),
            scale_rim_alpha(base_rim_bot, cfg.rim_intensity),
        )
    };
    let t_f32 = tint_strength_t(cfg.tint_argb) as f32;
    let light_shift = cfg.adaptive_frost && cfg.wallpaper_is_light;
    let (tint_top_argb, tint_bot_argb) = if is_notch {
        (0xF005_0507, 0xFA03_0305)
    } else {
        let base_a = match eff_mode {
            TAP_MODE_SHELF => 0.44,
            TAP_MODE_DOCK => 0.74,
            _ => 0.42,
        };
        let a_top = smooth_glass_alpha(base_a, t_f32, light_shift).clamp(0.38, 0.86);
        let a_bot = (a_top + 0.08).clamp(0.46, 0.92);
        smooth_obsidian_gradient_colors(cfg.adaptive_tint_rgb, cfg.adaptive_frost, a_top, a_bot)
    };
    let (blur_sigma, sat_amt) = match eff_mode {
        TAP_MODE_NOTCH => (10.0f32, 1.10f32),
        TAP_MODE_SHELF => (24.0f32, 1.48f32),
        TAP_MODE_DOCK => (24.0f32, 1.50f32),
        _ => (22.0f32, 1.55f32),
    };

    let mut bounds = compute_island_bounds_for_bg_fill(vth_statics, target.do_iface, pad_x);
    let mut b_sig = 0xcbf2_9ce4_8422_2325u64;
    island_bounds_sig(&bounds, &mut b_sig);
    let b_fading = bounds.has_fading_onscreen_btn;
    if is_tiles {
        if target.unified_active {
            clear_unified_dock_transforms(target, props.ui_render_transform);
        }
        let metrics_changed = if bounds.geom.is_some() {
            publish_bar_metrics(ctx, target, &bounds)
        } else {
            false
        };
        if b_fading {
            ctx.request_island_geom_refresh();
        }
        if bounds.tile_items.is_empty() {
            if !should_hide_for_empty_geom(&mut target.transient_empty_ticks) {
                ctx.request_island_geom_refresh();
                return (metrics_changed, b_sig, b_fading);
            }
            if let Some(ref mut cap) = target.comp_capsule {
                cap.primary.hide();
                cap.tray.hide();
                cap.hide_tiles();
            }
            target.last_tiles_sig = None;
            return (metrics_changed, b_sig, false);
        }
        target.transient_empty_ticks = 0;
        let tile_pal_sig = (
            cfg.adaptive_tint_rgb,
            u32::from(cfg.wallpaper_is_light),
            cfg.rim_intensity,
        );
        let tile_rects_q: Vec<(usize, i32, i32, u16)> = bounds
            .tile_items
            .iter()
            .take(32)
            .map(|&(k, a, b, op)| {
                (
                    k,
                    (a * 10.0).round() as i32,
                    (b * 10.0).round() as i32,
                    (op.clamp(0.0, 1.0) * 1000.0).round() as u16,
                )
            })
            .collect();
        let bar_h_q = (bounds.bar_h * 10.0).round() as u64;
        let tiles_meta_key = (bar_h_q << 32) ^ u64::from(cfg.tint_argb);
        let tiles_key = (
            tiles_meta_key,
            tile_pal_sig.0,
            tile_pal_sig.1 | (tile_pal_sig.2 << 8),
            tile_rects_q,
        );
        if target.comp_capsule.is_some()
            && !target.comp_capsule_failed
            && target.last_tiles_sig.as_ref() == Some(&tiles_key)
        {
            return (metrics_changed, b_sig, b_fading);
        }
        if target.comp_capsule_failed {
            return (metrics_changed, b_sig, b_fading);
        }
        if target.comp_capsule.is_none() {
            match IslandCompCapsule::create(target.insp) {
                Some(cap) => {
                    target.comp_capsule = Some(cap);
                }
                None => {
                    target.comp_capsule_failed = true;
                    return (metrics_changed, b_sig, b_fading);
                }
            }
        }
        let Some(ref mut cap) = target.comp_capsule else {
            return (metrics_changed, b_sig, b_fading);
        };
        let _guard = ModifyingGuard::enter();
        if set_solid_brush_dp(target.do_iface, props.shape_fill, 0x0000_0000).is_ok() {
            target.fill_modified = true;
        }
        if !props.ui_opacity.is_null() {
            let op_val = boxed_double(1.0);
            if !op_val.is_null() {
                if do_set_value(target.do_iface, props.ui_opacity, op_val).is_ok() {
                    target.opacity_modified = true;
                }
                com_release(op_val);
            }
        }
        let comp = cap.visual.Compositor().ok();
        let attached_ok = cap.ensure_attached();
        if let (true, Some(comp)) = (attached_ok, comp) {
            cap.primary.hide();
            cap.tray.hide();
            let pal = tiles_frost_palette(cfg);
            let tile_tint_argb = (((pal.tray_alpha.clamp(0.0, 1.0) * 255.0).round() as u32) << 24)
                | (pal.base_rgb & 0x00FF_FFFF);
            let tile_h = (bounds.bar_h as f32 - 10.0).max(24.0);
            let mut active_keys: HashSet<usize> = HashSet::with_capacity(bounds.tile_items.len().min(32));
            let kids_opt = cap.root.Children().ok();
            for &(btn_key, ix0, ix1, op) in bounds.tile_items.iter().take(32) {
                active_keys.insert(btn_key);
                if let std::collections::hash_map::Entry::Vacant(e) = cap.tiles.entry(btn_key) {
                    if let Some(slot) = SmoothGlassSlot::create_with_shadow(&comp, false) {
                        let _ = slot.sheen.SetIsVisible(false);
                        if let Some(ref kids) = kids_opt {
                            let _ = kids.InsertAtTop(&slot.root);
                        }
                        e.insert(slot);
                    } else {
                        break;
                    }
                }
                if let Some(slot) = cap.tiles.get_mut(&btn_key) {
                    let tl = (ix0 + 2.0) as f32;
                    let tw = (ix1 - ix0 - 4.0).max(20.0) as f32;
                    let slot_anim = animate && slot.last_width >= 1.0;
                    let _ = slot.sheen.SetIsVisible(false);
                    let _ = slot.root.SetOpacity(op.clamp(0.0, 1.0) as f32);
                    let _ = slot.update(
                        &comp,
                        tl,
                        5.0,
                        tw,
                        tile_h,
                        9.0,
                        tile_tint_argb,
                        tile_tint_argb,
                        pal.rim_top_argb,
                        pal.rim_top_argb,
                        pal.rim_top_argb,
                        1.0,
                        1.0,
                        pal.blur_sigma,
                        pal.saturation,
                        slot_anim,
                        None,
                    );
                }
            }
            let stale_keys: Vec<usize> = cap
                .tiles
                .keys()
                .copied()
                .filter(|k| !active_keys.contains(k))
                .collect();
            for sk in stale_keys {
                if let Some(mut slot) = cap.tiles.remove(&sk) {
                    slot.stop_anims();
                    slot.hide();
                    if let Some(ref kids) = kids_opt {
                        let _ = kids.Remove(&slot.root);
                    }
                }
            }
            target.last_tiles_sig = Some(tiles_key);
            ctx.brush_mode_used.store(1, Ordering::Release);
            if let Some(s) = ctx.shared() {
                s.brush_mode_used.store(1, Ordering::Release);
            }
        }
        return (metrics_changed, b_sig, b_fading);
    }

    let mut unified_override: Option<(f64, f64, f64, f64)> = None;
    let mut smooth_tray_override: Option<(f64, f64)> = None;
    let mut unified_dx_updated = false;
    let mut unified_transient_miss = false;
    let mut unified_transient_defer_only = false;
    if (is_unified_dock || is_notch || is_smooth_islands) && !props.ui_render_transform.is_null() {
        let (bg_parent, root_grid) = find_root_grid_for_bg_fill(vth_statics, target.do_iface);
        if !bg_parent.is_null() && !root_grid.is_null() {
            let (parent_w, parent_h) = fe_get_actual_size(bg_parent);
            let repeater = find_taskbar_repeater(vth_statics, root_grid);
            let tray_frame = find_system_tray_frame_for_root(vth_statics, root_grid);
            if !repeater.is_null() && (!tray_frame.is_null() || is_smooth_islands) && parent_w >= 240.0 {
                // Measure child widths in each container's OWN local coordinate space so our
                // RenderTransform X on repeater/tray_frame never feeds back into itself.
                let apps_rel_opt = measure_visible_repeater_rel_span(
                    vth_statics,
                    props.layout_info_statics,
                    repeater,
                    parent_w,
                    parent_h,
                );
                let tray_rel_opt = if !tray_frame.is_null() {
                    measure_visible_tray_span(
                        vth_statics,
                        tray_frame,
                        tray_frame,
                        parent_w,
                        !target.unified_active,
                    )
                } else {
                    None
                };
                if let Some((apps_rel_l, apps_rel_r)) = apps_rel_opt {
                    let apps_w = (apps_rel_r - apps_rel_l).max(0.0);
                    let rep_key = canonical_iunknown_key(repeater);
                    let rep_changed = rep_key != canonical_iunknown_key(target.unified_repeater);
                    let (rep_aw, _) = fe_get_actual_size(repeater);

                    if !target.unified_active || rep_changed {
                        if target.unified_active && !target.unified_repeater.is_null() {
                            let _guard = ModifyingGuard::enter();
                            target.orig_repeater_xform.restore(
                                target.unified_repeater,
                                props.ui_render_transform,
                                false,
                            );
                        }
                        if !target.unified_repeater.is_null() {
                            com_release(target.unified_repeater);
                            target.unified_repeater = std::ptr::null_mut();
                            target.orig_repeater_xform = PropSnapshot::default();
                        }
                        if (rep_aw - parent_w).abs() < 2.0 {
                            target.cached_rep_anchor = Some((rep_key, 0.0));
                        } else if target.cached_rep_anchor.is_none_or(|(k, _)| k != rep_key) {
                            let rep_ox = ui_origin_in_visual(repeater, bg_parent)
                                .map(|(x, _)| x)
                                .unwrap_or(0.0);
                            target.cached_rep_anchor = Some((rep_key, rep_ox));
                        }
                    }

                    let mut tray_anchor_and_rel: Option<(f64, (f64, f64), f64, f64)> = None;
                    if !tray_frame.is_null() {
                        if let Some((tray_rel_l, tray_rel_r)) = tray_rel_opt {
                            let tray_key = canonical_iunknown_key(tray_frame);
                            let tray_changed =
                                tray_key != canonical_iunknown_key(target.unified_tray_frame);
                            let (tr_aw, _) = fe_get_actual_size(tray_frame);
                            let tray_slack = is_transient_tray_slack(tr_aw, tray_rel_r);
                            if !tray_slack {
                                target.transient_tray_since = None;
                            }
                            if tray_slack
                                && target.unified_active
                                && should_defer_transient_layout(
                                    &mut target.transient_tray_since,
                                    std::time::Instant::now(),
                                    320,
                                )
                            {
                                unified_transient_miss = true;
                                unified_transient_defer_only = true;
                            } else {
                                if !target.unified_active || tray_changed {
                                    if target.unified_active && !target.unified_tray_frame.is_null() {
                                        let _guard = ModifyingGuard::enter();
                                        target.orig_tray_xform.restore(
                                            target.unified_tray_frame,
                                            props.ui_render_transform,
                                            false,
                                        );
                                    }
                                    if !target.unified_tray_frame.is_null() {
                                        com_release(target.unified_tray_frame);
                                        target.unified_tray_frame = std::ptr::null_mut();
                                        target.orig_tray_xform = PropSnapshot::default();
                                    }
                                    if target
                                        .cached_tray_right_margin
                                        .is_none_or(|(k, _)| k != tray_key)
                                    {
                                        let tr_ox = ui_origin_in_visual(tray_frame, bg_parent)
                                            .map(|(x, _)| x)
                                            .unwrap_or(parent_w);
                                        target.cached_tray_right_margin =
                                            Some((tray_key, (parent_w - (tr_ox + tr_aw)).clamp(-16.0, 96.0)));
                                    }
                                }
                                let tray_right_margin = target
                                    .cached_tray_right_margin
                                    .map(|(_, m)| m)
                                    .unwrap_or(0.0);
                                let tray_untransformed_ox = (parent_w - tray_right_margin) - tr_aw;
                                let clamped_tray_r = tray_rel_r.min(tr_aw + 2.0);
                                let eff_tray_rel = if clamped_tray_r - tray_rel_l >= 24.0 {
                                    (tray_rel_l, clamped_tray_r)
                                } else {
                                    (tray_rel_l, tray_rel_r)
                                };
                                tray_anchor_and_rel = Some((
                                    tray_untransformed_ox,
                                    eff_tray_rel,
                                    tr_aw,
                                    tray_right_margin,
                                ));
                            }
                        }
                    }

                    let rep_untransformed_ox = if (rep_aw - parent_w).abs() < 2.0 {
                        0.0
                    } else {
                        target.cached_rep_anchor.map(|(_, x)| x).unwrap_or(0.0)
                    };

                    if unified_transient_miss {
                        // Skip dock/tray layout update while tray container has transient slack.
                    } else if is_smooth_islands {
                        let next_base_l = rep_untransformed_ox + apps_rel_l;
                        let mid_shift = target.unified_active
                            && target.unified_base_apps_w >= 24.0
                            && is_transient_centered_midpoint_shift(
                                parent_w,
                                target.unified_base_apps_l,
                                target.unified_base_apps_w,
                                next_base_l,
                                apps_w,
                            );
                        if !mid_shift {
                            target.transient_mid_since = None;
                        }
                        if mid_shift
                            && should_defer_transient_layout(
                                &mut target.transient_mid_since,
                                std::time::Instant::now(),
                                320,
                            )
                        {
                            unified_transient_miss = true;
                            unified_transient_defer_only = true;
                        } else {
                            let hud_l = cfg.smooth_hud_left_w_x10 as f64 / 10.0;
                        let hud_r = cfg.smooth_hud_right_w_x10 as f64 / 10.0;
                        let (tray_opt, raw_tray_w_opt) = match tray_anchor_and_rel {
                            Some((ox, (trl, trr), _, _)) => {
                                let raw_w = (trr - trl).max(0.0);
                                let now = std::time::Instant::now();
                                let (center_w, next_stable, next_pending, should_settle) =
                                    stabilize_smooth_islands_tray_width(
                                        raw_w,
                                        target.stable_tray_w,
                                        target.pending_tray_w,
                                        now,
                                    );
                                target.stable_tray_w = next_stable;
                                target.pending_tray_w = next_pending;
                                if should_settle {
                                    ctx.request_island_settle();
                                }
                                (Some((ox, (trl, trl + center_w))), Some(raw_w.max(center_w)))
                            }
                            None => (None, None),
                        };
                        if let Some(mut sl) = compute_smooth_islands_layout(
                            parent_w,
                            rep_untransformed_ox,
                            (apps_rel_l, apps_rel_r),
                            tray_opt,
                            pad_x,
                            12.0,
                            8.0,
                            hud_l,
                            hud_r,
                        ) {
                            if let (true, Some(rw)) = (sl.has_tray, raw_tray_w_opt) {
                                // Allow micro tray growth rightward without shifting the App Dock.
                                sl.tray_cap_w = sl.tray_cap_w.max(rw + 24.0);
                            }
                            let tray_changed = !tray_frame.is_null()
                                && canonical_iunknown_key(tray_frame)
                                    != canonical_iunknown_key(target.unified_tray_frame);
                            let need_capture = !target.unified_active || rep_changed || tray_changed;
                            let was_active = target.unified_active;
                            let dx_thresh = if was_active && (apps_w - target.unified_base_apps_w).abs() < 2.0 {
                                1.0
                            } else {
                                0.5
                            };
                            let dx_changed = need_capture
                                || (sl.apps_dx - target.unified_apps_dx).abs() >= dx_thresh
                                || (sl.has_tray && (sl.tray_dx - target.unified_tray_dx).abs() >= dx_thresh);
                            if need_capture {
                                if target.unified_repeater.is_null() {
                                    com_add_ref(repeater);
                                    target.unified_repeater = repeater;
                                    target.orig_repeater_xform = PropSnapshot::capture(
                                        repeater,
                                        props.ui_render_transform,
                                        props.unset_key,
                                    );
                                }
                                if sl.has_tray
                                    && !tray_frame.is_null()
                                    && target.unified_tray_frame.is_null()
                                {
                                    com_add_ref(tray_frame);
                                    target.unified_tray_frame = tray_frame;
                                    target.orig_tray_xform = PropSnapshot::capture(
                                        tray_frame,
                                        props.ui_render_transform,
                                        props.unset_key,
                                    );
                                }
                            }
                            if dx_changed {
                                let _guard = ModifyingGuard::enter();
                                let do_anim = animate && was_active && !need_capture;
                                let ok_a = animate_translate_x_hybrid(
                                    repeater,
                                    props.ui_render_transform,
                                    target.unified_apps_dx,
                                    sl.apps_dx,
                                    do_anim,
                                );
                                let ok_t = if sl.has_tray && !tray_frame.is_null() {
                                    animate_translate_x_hybrid(
                                        tray_frame,
                                        props.ui_render_transform,
                                        target.unified_tray_dx,
                                        sl.tray_dx,
                                        do_anim,
                                    )
                                } else {
                                    true
                                };
                                if ok_a && ok_t {
                                    target.unified_apps_dx = sl.apps_dx;
                                    target.unified_tray_dx = sl.tray_dx;
                                    target.unified_base_parent_w = parent_w;
                                    target.unified_base_apps_l = sl.apps_base_l;
                                    target.unified_base_apps_w = apps_w;
                                    target.unified_active = true;
                                    unified_dx_updated = true;
                                    diag_log(&format!(
                                        "SmoothIslands key=0x{:X} dock=({:.1}+{:.1}) tray=({:.1}+{:.1}, has={}) hud=({hud_l:.1},{hud_r:.1}) dx=({:.1},{:.1})",
                                        target.key, sl.dock_cap_l, sl.dock_cap_w, sl.tray_cap_l, sl.tray_cap_w, sl.has_tray, sl.apps_dx, sl.tray_dx
                                    ));
                                    if need_capture {
                                        ctx.request_island_geom_refresh();
                                    }
                                }
                            }
                            unified_override = Some((sl.dock_cap_l, sl.dock_cap_w, parent_w, parent_h));
                            bounds.content_left = sl.dock_cap_l;
                            bounds.content_right = sl.dock_cap_l + sl.dock_cap_w;
                            if sl.has_tray {
                                smooth_tray_override = Some((sl.tray_cap_l, sl.tray_cap_w));
                                bounds.tray_left = sl.tray_cap_l;
                                bounds.tray_right = sl.tray_cap_l + sl.tray_cap_w;
                            } else {
                                bounds.tray_left = 0.0;
                                bounds.tray_right = 0.0;
                            }
                        }
                        }
                    } else if let Some((tray_untransformed_ox, (tray_rel_l, tray_rel_r), tr_aw, tray_right_margin)) =
                        tray_anchor_and_rel
                    {
                        let tray_w = (tray_rel_r - tray_rel_l).max(0.0);
                        let tray_key = canonical_iunknown_key(tray_frame);
                        let tray_changed =
                            tray_key != canonical_iunknown_key(target.unified_tray_frame);
                        if let Some(layout) = compute_unified_dock_layout(
                            parent_w,
                            rep_untransformed_ox,
                            (apps_rel_l, apps_rel_r),
                            tray_untransformed_ox,
                            (tray_rel_l, tray_rel_r),
                            pad_x,
                            12.0,
                        ) {
                            let need_capture = !target.unified_active || rep_changed || tray_changed;
                            let was_active = target.unified_active;
                            let dx_changed = need_capture
                                || (layout.apps_dx - target.unified_apps_dx).abs() >= 0.5
                                || (layout.tray_dx - target.unified_tray_dx).abs() >= 0.5;
                            if need_capture {
                                if target.unified_repeater.is_null() {
                                    com_add_ref(repeater);
                                    target.unified_repeater = repeater;
                                    target.orig_repeater_xform = PropSnapshot::capture(
                                        repeater,
                                        props.ui_render_transform,
                                        props.unset_key,
                                    );
                                }
                                if target.unified_tray_frame.is_null() {
                                    com_add_ref(tray_frame);
                                    target.unified_tray_frame = tray_frame;
                                    target.orig_tray_xform = PropSnapshot::capture(
                                        tray_frame,
                                        props.ui_render_transform,
                                        props.unset_key,
                                    );
                                }
                            }
                            if dx_changed {
                                let _guard = ModifyingGuard::enter();
                                let do_anim = animate && was_active && !need_capture;
                                let ok_a = animate_translate_x_hybrid(
                                    repeater,
                                    props.ui_render_transform,
                                    target.unified_apps_dx,
                                    layout.apps_dx,
                                    do_anim,
                                );
                                let ok_t = animate_translate_x_hybrid(
                                    tray_frame,
                                    props.ui_render_transform,
                                    target.unified_tray_dx,
                                    layout.tray_dx,
                                    do_anim,
                                );
                                if ok_a && ok_t {
                                    target.unified_apps_dx = layout.apps_dx;
                                    target.unified_tray_dx = layout.tray_dx;
                                    target.unified_base_parent_w = parent_w;
                                    target.unified_base_apps_l = layout.apps_base_l;
                                    target.unified_base_apps_w = apps_w;
                                    target.unified_base_tray_l = layout.tray_base_l;
                                    target.unified_base_tray_w = tray_w;
                                    target.unified_active = true;
                                    unified_dx_updated = true;
                                    diag_log(&format!(
                                        "UnifiedDock key=0x{:X} apps=({:.1},w={apps_w:.1},dx={:.1}) tray=({:.1},w={tray_w:.1},dx={:.1}) tr_aw={tr_aw:.1} tray_rel_l={tray_rel_l:.1} margin={tray_right_margin:.1} total_w={:.1}",
                                        target.key,
                                        layout.apps_base_l,
                                        layout.apps_dx,
                                        layout.tray_base_l,
                                        layout.tray_dx,
                                        layout.total_w
                                    ));
                                    if need_capture {
                                        ctx.request_island_geom_refresh();
                                    }
                                }
                            }

                            unified_override = Some((layout.cap_l, layout.cap_w, parent_w, parent_h));
                            bounds.content_left = layout.cap_l;
                            bounds.content_right = layout.cap_l + layout.cap_w;
                            bounds.tray_left = 0.0;
                            bounds.tray_right = 0.0;
                        }
                    } else if target.unified_active {
                        unified_transient_miss = true;
                    }
                } else if target.unified_active {
                    unified_transient_miss = true;
                }
            } else if target.unified_active {
                unified_transient_miss = true;
            }
            if !repeater.is_null() {
                com_release(repeater);
            }
            if !tray_frame.is_null() {
                com_release(tray_frame);
            }
        } else if target.unified_active {
            unified_transient_miss = true;
        }
        if !root_grid.is_null() {
            com_release(root_grid);
        }
        if !bg_parent.is_null() {
            com_release(bg_parent);
        }
        if unified_transient_miss {
            if unified_transient_defer_only {
                ctx.request_island_settle();
            } else {
                ctx.request_island_geom_refresh();
            }
            return (false, b_sig, b_fading);
        }
        if unified_override.is_none() && target.unified_active {
            clear_unified_dock_transforms(target, props.ui_render_transform);
        }
    } else if target.unified_active {
        clear_unified_dock_transforms(target, props.ui_render_transform);
    }

    let eff_geom = if let Some((cap_l, cap_w, pw, ph)) = unified_override {
        let lu = cap_l.floor().max(0.0) as u32;
        let wu = cap_w.ceil().min(pw - f64::from(lu)).max(24.0) as u32;
        Some((lu, wu, cap_l, cap_w, pw, ph))
    } else {
        bounds.geom
    };

    let metrics_changed = if eff_geom.is_some() {
        publish_bar_metrics(ctx, target, &bounds)
    } else {
        false
    };
    let child_summary = bounds.summary;
    if bounds.has_fading_onscreen_btn {
        ctx.request_island_geom_refresh();
    }
    let Some((left_u, width_u, left_f, width_f, _parent_w, parent_h)) = eff_geom else {
        if !should_hide_for_empty_geom(&mut target.transient_empty_ticks) {
            ctx.request_island_geom_refresh();
            return (false, b_sig, b_fading);
        }
        target.island_rect = None;
        target.island_rect_f = None;
        if let Some(ref mut cap) = target.comp_capsule {
            cap.primary.hide();
            cap.tray.hide();
        }
        if !props.ui_opacity.is_null() {
            let _guard = ModifyingGuard::enter();
            let op_val = boxed_double(0.0);
            if !op_val.is_null() {
                if do_set_value(target.do_iface, props.ui_opacity, op_val).is_ok() {
                    target.opacity_modified = true;
                }
                com_release(op_val);
            }
        }
        ctx.request_island_geom_refresh();
        return (false, b_sig, b_fading);
    };
    target.transient_empty_ticks = 0;

    let (top_f, height_f, r_u, end_y) = if is_notch {
        let vis_h = ((parent_h as f32) - (mt as f32)).max(32.0);
        let r = if cfg.corner_radius > 0 { cfg.corner_radius } else { default_r };
        (mt as f32, vis_h, r, 1.0)
    } else if is_shelf {
        let vis_h = ((parent_h as f32) - (mt as f32)).max(28.0);
        let r = if cfg.corner_radius > 0 { cfg.corner_radius } else { default_r };
        let h_ext = vis_h + r as f32;
        let ey = (vis_h / h_ext).clamp(0.35, 1.0);
        (mt as f32, h_ext, r, ey)
    } else if is_smooth_islands {
        let vis_h = ((parent_h as f32) - 9.0 - (compact_extra as f32 * 2.0)).clamp(32.0, 40.0);
        let r = if cfg.corner_radius > 0 {
            cfg.corner_radius
        } else {
            (vis_h * 0.5).round() as u32
        };
        (3.5 + compact_extra as f32, vis_h, r, 1.0)
    } else if is_unified_dock {
        let vis_h = ((parent_h as f32) - ((mt + mb) as f32)).max(28.0);
        (mt as f32, vis_h, (vis_h * 0.5).round() as u32, 1.0)
    } else {
        let vis_h = ((parent_h as f32) - ((mt + mb) as f32)).max(28.0);
        let r = if cfg.corner_radius > 0 { cfg.corner_radius } else { default_r };
        (mt as f32, vis_h, r, 1.0)
    };
    let r_f = r_u as f32;

    if !target.comp_capsule_failed {
        if target.comp_capsule.is_none() {
            match IslandCompCapsule::create(target.insp) {
                Some(cap) => {
                    target.comp_capsule = Some(cap);
                    diag_log(&format!("Smooth comp-capsule attached key=0x{:X}", target.key));
                }
                None => {
                    target.comp_capsule_failed = true;
                    diag_log(&format!(
                        "Smooth comp-capsule unavailable key=0x{:X} -> falling back to XAML sizing",
                        target.key
                    ));
                }
            }
        }
        if let Some(ref mut cap) = target.comp_capsule {
            let new_rect_f = (left_f as f32, top_f, width_f as f32, height_f, r_f);
            let want_tray = is_smooth_islands && smooth_tray_override.is_some();
            let tray_unchanged = match (want_tray, smooth_tray_override) {
                (true, Some((tl, tw))) => {
                    cap.tray.visible
                        && (cap.tray.last_left - tl as f32).abs() < 0.5
                        && (cap.tray.last_width - tw as f32).abs() < 0.5
                }
                _ => !cap.tray.visible,
            };
            let ear_opt = if is_notch {
                Some(16.0f32.min((new_rect_f.0 - 2.0).max(0.0)).max(6.0))
            } else {
                None
            };
            let paint_sig = SmoothSlotPaintSig {
                tint_top_argb,
                tint_bot_argb,
                rim_top_argb: rim_top,
                rim_mid_argb: rim_mid,
                rim_bot_argb: rim_bot,
                stroke_x10: (stroke_px * 10.0).round().max(0.0) as u32,
                end_y_bits: end_y.to_bits(),
                blur_x10: (blur_sigma * 10.0).round().max(0.0) as u32,
                sat_x100: (sat_amt * 100.0).round().max(0.0) as u32,
                is_notch,
                ear_x10: (ear_opt.unwrap_or(0.0) * 10.0).round().max(0.0) as u32,
            };
            let geom_unchanged = cap.attached
                && cap.primary.visible
                && tray_unchanged
                && target.island_rect_f.is_some_and(|prev| {
                    (prev.0 - new_rect_f.0).abs() < 0.5
                        && (prev.1 - new_rect_f.1).abs() < 0.5
                        && (prev.2 - new_rect_f.2).abs() < 0.5
                        && (prev.3 - new_rect_f.3).abs() < 0.5
                        && (prev.4 - new_rect_f.4).abs() < 0.25
                        && cap.primary.last_paint_sig == Some(paint_sig)
                });
            if !reset_xaml_chrome && geom_unchanged {
                return (metrics_changed || unified_dx_updated, b_sig, b_fading);
            }
            let _guard = ModifyingGuard::enter();
            if target.frame_modified {
                target
                    .orig_horiz_align
                    .restore(target.do_iface, props.fe_horiz_align, false);
                target
                    .orig_width
                    .restore(target.do_iface, props.fe_width, false);
                target.frame_modified = false;
            }
            if reset_xaml_chrome || !target.floating_modified {
                let rad0 = boxed_double(0.0);
                if !rad0.is_null() {
                    if !props.rect_radius_x.is_null() {
                        let _ = do_set_value(target.do_iface, props.rect_radius_x, rad0);
                    }
                    if !props.rect_radius_y.is_null() {
                        let _ = do_set_value(target.do_iface, props.rect_radius_y, rad0);
                    }
                    com_release(rad0);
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
                target.floating_modified = true;
            }
            if (reset_xaml_chrome || !target.border_modified)
                && !props.shape_stroke.is_null()
                && !props.shape_stroke_thickness.is_null()
            {
                let _ = set_solid_brush_dp(target.do_iface, props.shape_stroke, 0x0000_0000);
                let thick0 = boxed_double(0.0);
                if !thick0.is_null() {
                    let _ = do_set_value(target.do_iface, props.shape_stroke_thickness, thick0);
                    com_release(thick0);
                }
                target.border_modified = true;
            }
            // Keep XAML BackgroundFill itself transparent so only SmoothGlassSlot paints glass + shadow.
            if set_solid_brush_dp(target.do_iface, props.shape_fill, 0x0000_0000).is_ok() {
                target.fill_modified = true;
            }
            if !props.ui_opacity.is_null() {
                let op_val = boxed_double(1.0);
                if !op_val.is_null() {
                    if do_set_value(target.do_iface, props.ui_opacity, op_val).is_ok() {
                        target.opacity_modified = true;
                    }
                    com_release(op_val);
                }
            }
            if geom_unchanged {
                return (metrics_changed || unified_dx_updated, b_sig, b_fading);
            }
            let should_animate = animate && cap.primary.last_width >= 1.0;
            let comp = cap.visual.Compositor().ok();
            let attached_ok = cap.ensure_attached();
            if let (true, Some(comp)) = (attached_ok, comp) {
                cap.hide_tiles();
                let ok_p = cap.primary.update(
                    &comp,
                    new_rect_f.0,
                    new_rect_f.1,
                    new_rect_f.2,
                    new_rect_f.3,
                    new_rect_f.4,
                    tint_top_argb,
                    tint_bot_argb,
                    rim_top,
                    rim_mid,
                    rim_bot,
                    stroke_px,
                    end_y,
                    blur_sigma,
                    sat_amt,
                    should_animate,
                    ear_opt,
                );
                let ok_t = if let Some((tl, tw)) = smooth_tray_override.filter(|_| is_smooth_islands) {
                    cap.tray.update(
                        &comp,
                        tl as f32,
                        new_rect_f.1,
                        tw as f32,
                        new_rect_f.3,
                        new_rect_f.4,
                        tint_top_argb,
                        tint_bot_argb,
                        rim_top,
                        rim_mid,
                        rim_bot,
                        stroke_px,
                        end_y,
                        blur_sigma,
                        sat_amt,
                        should_animate && cap.tray.last_width >= 1.0,
                        None,
                    )
                } else {
                    cap.tray.hide();
                    true
                };
                if ok_p && ok_t {
                    let want_tray_in_cap = is_smooth_islands && smooth_tray_override.is_some();
                    let prev_tray_in_cap = {
                        let mut caps = ctx
                            .smooth_tray_caps
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        if want_tray_in_cap {
                            !caps.insert(target.bar_hwnd)
                        } else {
                            caps.remove(&target.bar_hwnd)
                        }
                    };
                    if prev_tray_in_cap != want_tray_in_cap {
                        let my_bar = target.bar_hwnd;
                        let tray_keys: Vec<usize> = UI_STATE.with(|cell| {
                            cell.try_borrow()
                                .map(|s| {
                                    s.targets
                                        .iter()
                                        .filter(|(_, t)| {
                                            t.kind == TargetKind::SystemTrayGrid
                                                && (t.bar_hwnd == my_bar
                                                    || t.bar_hwnd == 0
                                                    || my_bar == 0)
                                        })
                                        .map(|(&k, _)| k)
                                        .collect()
                                })
                                .unwrap_or_default()
                        });
                        for tk in tray_keys {
                            apply_target_on_ui_thread(ctx, tk, cfg);
                        }
                        ctx.request_island_geom_refresh();
                    }
                    ctx.brush_mode_used.store(1, Ordering::Release);
                    if let Some(s) = ctx.shared() {
                        s.brush_mode_used.store(1, Ordering::Release);
                    }
                    target.island_rect_f = Some(new_rect_f);
                    target.island_rect = Some((left_u, width_u));
                    diag_log(&format!(
                        "SmoothGlass capsule BgFill key=0x{:X} mode={} left={:.1} top={:.1} width={:.1} height={:.1} r={:.0} tray={} anim={} children=[{}]",
                        target.key, cfg.mode, new_rect_f.0, new_rect_f.1, new_rect_f.2, new_rect_f.3, new_rect_f.4, smooth_tray_override.is_some(), should_animate, child_summary
                    ));
                    return (true, b_sig, b_fading);
                }
            }
            ctx.smooth_tray_caps
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&target.bar_hwnd);
            target.comp_capsule_failed = true;
            cap.clear();
            target.comp_capsule = None;
        }
    }

    // Fallback: direct XAML sizing if GPU Composition capsule failed.
    if target.island_rect == Some((left_u, width_u)) && target.frame_modified {
        return (metrics_changed, b_sig, b_fading);
    }
    let _guard = ModifyingGuard::enter();
    let rad = boxed_double(f64::from(r_u));
    if !rad.is_null() {
        if !props.rect_radius_x.is_null() {
            let _ = do_set_value(target.do_iface, props.rect_radius_x, rad);
        }
        if !props.rect_radius_y.is_null() {
            let _ = do_set_value(target.do_iface, props.rect_radius_y, rad);
        }
        com_release(rad);
    }
    if !props.shape_stroke.is_null() && !props.shape_stroke_thickness.is_null() {
        let _ = set_brush_dp(
            target.do_iface,
            props.shape_stroke,
            liquid_rim_brush(rim_top, rim_mid, rim_bot, rim_bot),
        );
        let thick = boxed_double(f64::from(stroke_px));
        if !thick.is_null() {
            let _ = do_set_value(target.do_iface, props.shape_stroke_thickness, thick);
            com_release(thick);
        }
        target.border_modified = true;
    }
    if !props.fe_horiz_align.is_null() && !props.horiz_left_box.is_null() {
        let _ = do_set_value(target.do_iface, props.fe_horiz_align, props.horiz_left_box);
    }
    if !props.fe_width.is_null() {
        let w_box = boxed_double(f64::from(width_u));
        if !w_box.is_null() {
            let _ = do_set_value(target.do_iface, props.fe_width, w_box);
            com_release(w_box);
        }
    }
    set_boxed_thickness_dp(
        target.do_iface,
        props.fe_margin,
        props.border_thickness,
        left_u,
        mt,
        0,
        mb,
    );
    if !props.ui_opacity.is_null() {
        let op_val = boxed_double(1.0);
        if !op_val.is_null() {
            if do_set_value(target.do_iface, props.ui_opacity, op_val).is_ok() {
                target.opacity_modified = true;
            }
            com_release(op_val);
        }
    }
    target.frame_modified = true;
    target.floating_modified = true;
    target.island_rect = Some((left_u, width_u));
    diag_log(&format!(
        "Island geom BgFill key=0x{:X} mode={} left={} width={} children=[{}]",
        target.key, cfg.mode, left_u, width_u, child_summary
    ));
    (true, b_sig, b_fading)
}

pub(crate) unsafe fn set_corner_radius_dp(
    do_iface: *mut c_void,
    dp: *mut c_void,
    box_dp: *mut c_void,
    radius: u32,
) {
    if do_iface.is_null() || dp.is_null() || box_dp.is_null() {
        return;
    }
    let cr = boxed_corner_radius(radius, box_dp);
    if !cr.is_null() {
        let _ = do_set_value(do_iface, dp, cr);
        com_release(cr);
    }
}

unsafe fn apply_target_on_ui_thread(ctx: &TapContext, key: usize, cfg: &TapConfigSnapshot) {
    if !ensure_ui_props() {
        return;
    }
    let active = cfg.enabled && !cfg.shutdown && !cfg.paused_for_fullscreen;
    let sig = TargetApplySig::from_cfg(active, cfg);
    let unchanged = UI_STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|s| s.targets.get(&key).map(|t| t.applied_sig == Some(sig)))
            .unwrap_or(false)
    });
    if unchanged {
        return;
    }
    let extracted: Option<(PropsCopy, *mut c_void, TrackedTarget)> = UI_STATE.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return None;
        };
        let props_ref = state.props.as_ref()?;
        let vth = props_ref.vth_statics;
        let props = props_ref.copy_ptrs();
        let target = state.targets.remove(&key)?;
        state.in_flight.insert(key);
        Some((props, vth, target))
    });
    let Some((props, vth_statics, mut target_owned)) = extracted else {
        return;
    };
    let target = &mut target_owned;
    let mut need_transparent_swca = false;
    let shape_fill = props.shape_fill;
    let shape_stroke = props.shape_stroke;
    let shape_stroke_thickness = props.shape_stroke_thickness;
    let rect_radius_x = props.rect_radius_x;
    let rect_radius_y = props.rect_radius_y;
    let fe_margin = props.fe_margin;
    let fe_width = props.fe_width;
    let fe_height = props.fe_height;
    let fe_horiz_align = props.fe_horiz_align;
    let ui_opacity = props.ui_opacity;
    let ui_render_transform = props.ui_render_transform;
    let ui_visibility = props.ui_visibility;
    let panel_bg = props.panel_bg;
    let grid_border_brush = props.grid_border_brush;
    let grid_border_thickness = props.grid_border_thickness;
    let grid_corner_radius = props.grid_corner_radius;
    let grid_padding = props.grid_padding;
    let sp_border_brush = props.sp_border_brush;
    let sp_border_thickness = props.sp_border_thickness;
    let sp_corner_radius = props.sp_corner_radius;
    let sp_padding = props.sp_padding;
    let border_bg = props.border_bg;
    let border_brush = props.border_brush;
    let border_thickness = props.border_thickness;
    let border_corner_radius = props.border_corner_radius;
    let collapsed_box = props.collapsed_box;
    let _horiz_center_box = props.horiz_center_box;
    let _horiz_left_box = props.horiz_left_box;
    let _auto_width_box = props.auto_width_box;
    let unset_key = props.unset_key;

    {

        // Capture original Windows property values BEFORE our first modification.
        match target.kind {
            TargetKind::BgFill => {
                target
                    .orig_fill
                    .ensure_captured(target.do_iface, shape_fill, unset_key);
                target
                    .orig_opacity
                    .ensure_captured(target.do_iface, ui_opacity, unset_key);
                target
                    .orig_visibility
                    .ensure_captured(target.do_iface, ui_visibility, unset_key);
                target
                    .orig_stroke
                    .ensure_captured(target.do_iface, shape_stroke, unset_key);
                target.orig_stroke_thickness.ensure_captured(
                    target.do_iface,
                    shape_stroke_thickness,
                    unset_key,
                );
                target
                    .orig_radius_x
                    .ensure_captured(target.do_iface, rect_radius_x, unset_key);
                target
                    .orig_radius_y
                    .ensure_captured(target.do_iface, rect_radius_y, unset_key);
                target
                    .orig_margin
                    .ensure_captured(target.do_iface, fe_margin, unset_key);
                target
                    .orig_width
                    .ensure_captured(target.do_iface, fe_width, unset_key);
                target
                    .orig_horiz_align
                    .ensure_captured(target.do_iface, fe_horiz_align, unset_key);
            }
            TargetKind::BgStroke => {
                target
                    .orig_fill
                    .ensure_captured(target.do_iface, shape_fill, unset_key);
                target
                    .orig_opacity
                    .ensure_captured(target.do_iface, ui_opacity, unset_key);
                target
                    .orig_visibility
                    .ensure_captured(target.do_iface, ui_visibility, unset_key);
                target
                    .orig_height
                    .ensure_captured(target.do_iface, fe_height, unset_key);
            }
            TargetKind::TaskbarFrame => {
                target
                    .orig_horiz_align
                    .ensure_captured(target.do_iface, fe_horiz_align, unset_key);
                target
                    .orig_width
                    .ensure_captured(target.do_iface, fe_width, unset_key);
            }
            TargetKind::RootGrid => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, panel_bg, unset_key);
                target
                    .orig_border_brush
                    .ensure_captured(target.do_iface, grid_border_brush, unset_key);
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    grid_border_thickness,
                    unset_key,
                );
                target
                    .orig_corner_radius
                    .ensure_captured(target.do_iface, grid_corner_radius, unset_key);
                target
                    .orig_padding
                    .ensure_captured(target.do_iface, grid_padding, unset_key);
                target
                    .orig_margin
                    .ensure_captured(target.do_iface, fe_margin, unset_key);
                target
                    .orig_width
                    .ensure_captured(target.do_iface, fe_width, unset_key);
                target
                    .orig_horiz_align
                    .ensure_captured(target.do_iface, fe_horiz_align, unset_key);
                target
                    .orig_horiz_align
                    .ensure_captured(target.do_iface, fe_horiz_align, unset_key);
                target
                    .orig_width
                    .ensure_captured(target.do_iface, fe_width, unset_key);
            }
            TargetKind::SystemTrayGrid => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, panel_bg, unset_key);
                target
                    .orig_border_brush
                    .ensure_captured(target.do_iface, sp_border_brush, unset_key);
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    sp_border_thickness,
                    unset_key,
                );
                target
                    .orig_corner_radius
                    .ensure_captured(target.do_iface, sp_corner_radius, unset_key);
                target
                    .orig_padding
                    .ensure_captured(target.do_iface, sp_padding, unset_key);
                target
                    .orig_margin
                    .ensure_captured(target.do_iface, fe_margin, unset_key);
                target
                    .orig_width
                    .ensure_captured(target.do_iface, fe_width, unset_key);
                target
                    .orig_horiz_align
                    .ensure_captured(target.do_iface, fe_horiz_align, unset_key);
            }
            TargetKind::TrayTile => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, panel_bg, unset_key);
                target
                    .orig_border_brush
                    .ensure_captured(target.do_iface, grid_border_brush, unset_key);
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    grid_border_thickness,
                    unset_key,
                );
                target
                    .orig_corner_radius
                    .ensure_captured(target.do_iface, grid_corner_radius, unset_key);
                target
                    .orig_padding
                    .ensure_captured(target.do_iface, grid_padding, unset_key);
                target
                    .orig_margin
                    .ensure_captured(target.do_iface, fe_margin, unset_key);
            }
            TargetKind::TaskButtonBg => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, border_bg, unset_key);
                target
                    .orig_border_brush
                    .ensure_captured(target.do_iface, border_brush, unset_key);
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    border_thickness,
                    unset_key,
                );
                target
                    .orig_corner_radius
                    .ensure_captured(target.do_iface, border_corner_radius, unset_key);
                target
                    .orig_margin
                    .ensure_captured(target.do_iface, fe_margin, unset_key);
                target
                    .orig_opacity
                    .ensure_captured(target.do_iface, ui_opacity, unset_key);
                target
                    .orig_width
                    .ensure_captured(target.do_iface, fe_width, unset_key);
                target
                    .orig_horiz_align
                    .ensure_captured(target.do_iface, fe_horiz_align, unset_key);
            }
            TargetKind::TrayInnerBg => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, border_bg, unset_key);
                target
                    .orig_border_brush
                    .ensure_captured(target.do_iface, border_brush, unset_key);
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    border_thickness,
                    unset_key,
                );
            }
            TargetKind::SearchPillBg => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, border_bg, unset_key);
                target
                    .orig_border_brush
                    .ensure_captured(target.do_iface, border_brush, unset_key);
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    border_thickness,
                    unset_key,
                );
                target
                    .orig_corner_radius
                    .ensure_captured(target.do_iface, border_corner_radius, unset_key);
                target
                    .orig_margin
                    .ensure_captured(target.do_iface, fe_margin, unset_key);
                target
                    .orig_opacity
                    .ensure_captured(target.do_iface, ui_opacity, unset_key);
            }
            TargetKind::SearchInnerBg => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, border_bg, unset_key);
                target
                    .orig_border_brush
                    .ensure_captured(target.do_iface, border_brush, unset_key);
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    border_thickness,
                    unset_key,
                );
                target
                    .orig_opacity
                    .ensure_captured(target.do_iface, ui_opacity, unset_key);
            }
            TargetKind::RunningIndicator => {
                target
                    .orig_fill
                    .ensure_captured(target.do_iface, shape_fill, unset_key);
                target
                    .orig_radius_x
                    .ensure_captured(target.do_iface, rect_radius_x, unset_key);
                target
                    .orig_radius_y
                    .ensure_captured(target.do_iface, rect_radius_y, unset_key);
            }
            TargetKind::OverflowFlyoutBorder => {
                target
                    .orig_bg
                    .ensure_captured(target.do_iface, border_bg, unset_key);
                target
                    .orig_border_brush
                    .ensure_captured(target.do_iface, border_brush, unset_key);
                target.orig_border_thickness.ensure_captured(
                    target.do_iface,
                    border_thickness,
                    unset_key,
                );
                target
                    .orig_corner_radius
                    .ensure_captured(target.do_iface, border_corner_radius, unset_key);
            }
        }

        // Ensure PropertyChangedCallbacks are installed once per target.
        if target.cb_tokens.is_empty() && !target.do2_iface.is_null() {
            let vtbl2 = &**(target.do2_iface as *const *const IDependencyObject2Vtbl);
            let mut watch = |dp: *mut c_void, prop_tag: u8| {
                if !dp.is_null() {
                    let cb = PropChangedCb::create(target.key, target.kind, prop_tag);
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
                TargetKind::BgFill => {
                    watch(shape_fill, PROP_FILL);
                    watch(ui_opacity, PROP_OPACITY);
                    watch(ui_visibility, PROP_VISIBILITY);
                }
                TargetKind::BgStroke => {
                    watch(ui_visibility, PROP_VISIBILITY);
                    watch(ui_opacity, PROP_OPACITY);
                    watch(shape_fill, PROP_FILL);
                }
                TargetKind::RootGrid | TargetKind::SystemTrayGrid | TargetKind::TrayTile => {
                    watch(panel_bg, PROP_PANEL_BG);
                }
                TargetKind::TaskButtonBg
                | TargetKind::SearchPillBg
                | TargetKind::SearchInnerBg => {
                    watch(border_bg, PROP_BORDER_BG);
                    watch(border_brush, PROP_BORDER_BRUSH);
                    watch(ui_opacity, PROP_OPACITY);
                }
                TargetKind::TrayInnerBg | TargetKind::OverflowFlyoutBorder => {
                    watch(border_bg, PROP_BORDER_BG);
                }
                TargetKind::RunningIndicator => {
                    watch(shape_fill, PROP_FILL);
                }
                TargetKind::TaskbarFrame => {}
            }
        }

        let _guard = ModifyingGuard::enter();

        match target.kind {
            TargetKind::BgFill => {
                if active {
                    let effective_mode = resolve_effective_mode(cfg.mode);
                    let is_tiles = effective_mode == TAP_MODE_TILES;
                    let is_capsule_mode = matches!(
                        effective_mode,
                        TAP_MODE_ISLANDS
                            | TAP_MODE_SHELF
                            | TAP_MODE_DOCK
                            | TAP_MODE_NOTCH
                    );
                    let has_rim =
                        cfg.floating && !cfg.hide_border && cfg.tint_argb != 0 && !is_tiles;

                    if (is_capsule_mode && !target.comp_capsule_failed) || is_tiles {
                        let hr = set_solid_brush_dp(target.do_iface, shape_fill, 0x0000_0000);
                        ctx.last_hr.store(hr.0, Ordering::Release);
                        if let Some(s) = ctx.shared() {
                            s.last_hr.store(hr.0, Ordering::Release);
                        }
                        if hr.is_ok() {
                            target.fill_modified = true;
                            ctx.inc_vtc_apply_ok();
                            need_transparent_swca = true;
                        }
                    } else {
                        let (brush_opt, mode_used) = create_fill_brush(target.insp, cfg);
                        if let Some(brush) = brush_opt {
                            let hr = do_set_value(target.do_iface, shape_fill, brush);
                            ctx.last_hr.store(hr.0, Ordering::Release);
                            ctx.brush_mode_used.store(mode_used, Ordering::Release);
                            if let Some(s) = ctx.shared() {
                                s.last_hr.store(hr.0, Ordering::Release);
                                s.brush_mode_used.store(mode_used, Ordering::Release);
                            }
                            target.fill_modified = hr.is_ok();
                            if hr.is_ok() {
                                ctx.inc_vtc_apply_ok();
                                need_transparent_swca = true;
                            }
                            let log_sig = Some((active, cfg.mode, cfg.tint_argb));
                            if hr.is_err() || target.last_log_sig != log_sig {
                                target.last_log_sig = log_sig;
                                diag_log(&format!(
                                    "Apply BgFill key=0x{:X} mode={} brush_mode={} argb=0x{:08X} hr=0x{:08X}",
                                    target.key, cfg.mode, mode_used, cfg.tint_argb, hr.0 as u32
                                ));
                            }
                            com_release(brush);
                        } else {
                            diag_log(&format!(
                                "Apply BgFill key=0x{:X} FAILED creating brush mode={}",
                                target.key, cfg.mode
                            ));
                        }
                    }

                    if target.vis_modified {
                        target.orig_visibility.restore(target.do_iface, ui_visibility, false);
                        target.vis_modified = false;
                    }

                    // Apply/restore #109 tray visibility, spacing, overflow cols, icon scale tweaks (cached by sig).
                    {
                        let eff_active = cfg.enabled && !cfg.shutdown && !cfg.paused_for_fullscreen;
                        let cur_sig = (cfg.tweaks_packed, cfg.tweaks_extra, eff_active);
                        let prev_sig = TWEAKS_APPLIED_SIG.with(|c| c.borrow().get(&target.key).copied());
                        if prev_sig != Some(cur_sig) {
                            let (bg_p, rg) = find_root_grid_for_bg_fill(vth_statics, target.do_iface);
                            if !rg.is_null() {
                                let mut was_tw = prev_sig.is_some();
                                let _guard = ModifyingGuard::enter();
                                apply_tray_tweaks_on_ui_thread(
                                    vth_statics,
                                    rg,
                                    &props,
                                    cfg,
                                    eff_active,
                                    &mut was_tw,
                                );
                                TWEAKS_APPLIED_SIG.with(|c| {
                                    let mut m = c.borrow_mut();
                                    if was_tw {
                                        m.insert(target.key, cur_sig);
                                    } else {
                                        m.remove(&target.key);
                                    }
                                });
                                com_release(rg);
                            }
                            if !bg_p.is_null() {
                                com_release(bg_p);
                            }
                        }
                    }

                    if is_capsule_mode {
                        let was_failed = target.comp_capsule_failed;
                        let animate = target.comp_capsule.is_some();
                        let _ = apply_island_or_shelf_geometry(
                            ctx,
                            target,
                            &props,
                            vth_statics,
                            cfg,
                            animate,
                            true,
                        );
                        if !was_failed && target.comp_capsule_failed {
                            let (brush_opt, mode_used) = create_fill_brush(target.insp, cfg);
                            if let Some(brush) = brush_opt {
                                let hr = do_set_value(target.do_iface, shape_fill, brush);
                                ctx.last_hr.store(hr.0, Ordering::Release);
                                ctx.brush_mode_used.store(mode_used, Ordering::Release);
                                if let Some(s) = ctx.shared() {
                                    s.last_hr.store(hr.0, Ordering::Release);
                                    s.brush_mode_used.store(mode_used, Ordering::Release);
                                }
                                target.fill_modified = hr.is_ok();
                                if hr.is_ok() {
                                    ctx.inc_vtc_apply_ok();
                                    need_transparent_swca = true;
                                }
                                com_release(brush);
                            }
                        }
                    } else {
                        let prev_tray_in_cap = ctx
                            .smooth_tray_caps
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove(&target.bar_hwnd);
                        clear_island_capsule(target, ui_render_transform);
                        if prev_tray_in_cap {
                            let my_bar = target.bar_hwnd;
                            let tray_keys: Vec<usize> = UI_STATE.with(|cell| {
                                cell.try_borrow()
                                    .map(|s| {
                                        s.targets
                                            .iter()
                                            .filter(|(_, t)| {
                                                t.kind == TargetKind::SystemTrayGrid
                                                    && (t.bar_hwnd == my_bar
                                                        || t.bar_hwnd == 0
                                                        || my_bar == 0)
                                            })
                                            .map(|(&k, _)| k)
                                            .collect()
                                    })
                                    .unwrap_or_default()
                            });
                            for tk in tray_keys {
                                apply_target_on_ui_thread(ctx, tk, cfg);
                            }
                        }
                        let metrics = compute_island_bounds_for_bg_fill(
                            vth_statics,
                            target.do_iface,
                            4.0,
                        );
                        if metrics.geom.is_some() {
                            let _ = publish_bar_metrics(ctx, target, &metrics);
                        }
                        if target.frame_modified {
                            target
                                .orig_horiz_align
                                .restore(target.do_iface, fe_horiz_align, false);
                            target.orig_width.restore(target.do_iface, fe_width, false);
                            target.frame_modified = false;
                        }

                        if !ui_opacity.is_null() {
                            let visible_fill = !is_tiles
                                && ((effective_mode == TAP_MODE_CLEAR
                                    && (cfg.tint_argb != 0 || has_rim || target.fill_modified))
                                    || effective_mode == TAP_MODE_SOLID);
                            let op_val = boxed_double(if visible_fill { 1.0 } else { 0.0 });
                            if !op_val.is_null() {
                                if do_set_value(target.do_iface, ui_opacity, op_val).is_ok() {
                                    target.opacity_modified = true;
                                }
                                com_release(op_val);
                            }
                        }

                        if effective_mode == TAP_MODE_CLEAR && cfg.floating {
                            let rad = boxed_double(f64::from(cfg.corner_radius));
                            if !rad.is_null() {
                                if !rect_radius_x.is_null() {
                                    let _ = do_set_value(target.do_iface, rect_radius_x, rad);
                                }
                                if !rect_radius_y.is_null() {
                                    let _ = do_set_value(target.do_iface, rect_radius_y, rad);
                                }
                                com_release(rad);
                            }
                            if !fe_margin.is_null() {
                                let mx = cfg.margin_x.clamp(2, 120);
                                let my = cfg.margin_y.clamp(2, 12);
                                set_boxed_thickness_dp(
                                    target.do_iface,
                                    fe_margin,
                                    border_thickness,
                                    mx,
                                    my,
                                    mx,
                                    my,
                                );
                            }
                            let rim_argb = if has_rim && !cfg.hide_border {
                                0x26FF_FFFF
                            } else {
                                0x0000_0000
                            };
                            if !shape_stroke.is_null() && !shape_stroke_thickness.is_null() {
                                let _ = set_solid_brush_dp(
                                    target.do_iface,
                                    shape_stroke,
                                    rim_argb,
                                );
                                let thick = boxed_double(if rim_argb != 0 { 1.0 } else { 0.0 });
                                if !thick.is_null() {
                                    let _ = do_set_value(
                                        target.do_iface,
                                        shape_stroke_thickness,
                                        thick,
                                    );
                                    com_release(thick);
                                }
                                target.border_modified = true;
                            }
                            target.floating_modified = true;
                        } else {
                            if target.floating_modified {
                                target.orig_radius_x.restore(target.do_iface, rect_radius_x, false);
                                target.orig_radius_y.restore(target.do_iface, rect_radius_y, false);
                                target.orig_margin.restore(target.do_iface, fe_margin, false);
                                target.floating_modified = false;
                            }
                            if target.border_modified {
                                target.orig_stroke.restore(target.do_iface, shape_stroke, false);
                                target.orig_stroke_thickness.restore(
                                    target.do_iface,
                                    shape_stroke_thickness,
                                    false,
                                );
                                target.border_modified = false;
                            }
                        }
                    }
                } else {
                    target.last_log_sig = None;
                    clear_bar_metrics(ctx, target.key);
                    clear_island_capsule(target, ui_render_transform);
                    if target.frame_modified {
                        target
                            .orig_horiz_align
                            .restore(target.do_iface, fe_horiz_align, false);
                        target.orig_width.restore(target.do_iface, fe_width, false);
                        target.frame_modified = false;
                    }
                    if target.vis_modified {
                        target.orig_visibility.restore(target.do_iface, ui_visibility, false);
                        target.vis_modified = false;
                    }

                    // Apply/restore #109 tray visibility, spacing, overflow cols, icon scale tweaks (cached by sig).
                    {
                        let eff_active = cfg.enabled && !cfg.shutdown && !cfg.paused_for_fullscreen;
                        let cur_sig = (cfg.tweaks_packed, cfg.tweaks_extra, eff_active);
                        let prev_sig = TWEAKS_APPLIED_SIG.with(|c| c.borrow().get(&target.key).copied());
                        if prev_sig != Some(cur_sig) {
                            let (bg_p, rg) = find_root_grid_for_bg_fill(vth_statics, target.do_iface);
                            if !rg.is_null() {
                                let mut was_tw = prev_sig.is_some();
                                let _guard = ModifyingGuard::enter();
                                apply_tray_tweaks_on_ui_thread(
                                    vth_statics,
                                    rg,
                                    &props,
                                    cfg,
                                    eff_active,
                                    &mut was_tw,
                                );
                                TWEAKS_APPLIED_SIG.with(|c| {
                                    let mut m = c.borrow_mut();
                                    if was_tw {
                                        m.insert(target.key, cur_sig);
                                    } else {
                                        m.remove(&target.key);
                                    }
                                });
                                com_release(rg);
                            }
                            if !bg_p.is_null() {
                                com_release(bg_p);
                            }
                        }
                    }
                    if target.fill_modified {
                        target.orig_fill.restore(target.do_iface, shape_fill, true);
                        target.fill_modified = false;
                    }
                    if target.opacity_modified {
                        // Always clear local Opacity override on BgFill restore so a poisoned 0.0 never hides the taskbar.
                        let _ = do_clear_value(target.do_iface, ui_opacity);
                        target.opacity_modified = false;
                    }
                    if target.floating_modified {
                        target.orig_radius_x.restore(target.do_iface, rect_radius_x, false);
                        target.orig_radius_y.restore(target.do_iface, rect_radius_y, false);
                        target.orig_margin.restore(target.do_iface, fe_margin, false);
                        target.floating_modified = false;
                    }
                    if target.border_modified {
                        target.orig_stroke.restore(target.do_iface, shape_stroke, false);
                        target.orig_stroke_thickness.restore(
                            target.do_iface,
                            shape_stroke_thickness,
                            false,
                        );
                        target.border_modified = false;
                    }
                }
            }
            TargetKind::BgStroke => {
                let effective_mode = resolve_effective_mode(cfg.mode);
                let want_collapsed = active
                    && (cfg.hide_border
                        || cfg.floating
                        || matches!(
                            effective_mode,
                            TAP_MODE_ISLANDS
                                | TAP_MODE_SHELF
                                | TAP_MODE_DOCK
                                | TAP_MODE_TILES
                                | TAP_MODE_NOTCH
                        ));
                if want_collapsed {
                    if target.border_modified {
                        target.orig_height.restore(target.do_iface, fe_height, false);
                        target.border_modified = false;
                    }
                    let mut changed = false;
                    if !collapsed_box.is_null() {
                        let hr = do_set_value(target.do_iface, ui_visibility, collapsed_box);
                        changed |= hr.is_ok();
                    }
                    if !ui_opacity.is_null() {
                        let zero_op = boxed_double(0.0);
                        if !zero_op.is_null() {
                            if do_set_value(target.do_iface, ui_opacity, zero_op).is_ok() {
                                changed = true;
                                target.opacity_modified = true;
                            }
                            com_release(zero_op);
                        }
                    }
                    if set_solid_brush_dp(target.do_iface, shape_fill, 0x0000_0000).is_ok() {
                        changed = true;
                        target.fill_modified = true;
                    }
                    target.vis_modified = changed;
                } else {
                    if target.vis_modified {
                        target.orig_visibility.restore(target.do_iface, ui_visibility, false);
                        target.vis_modified = false;
                    }

                    // Apply/restore #109 tray visibility, spacing, overflow cols, icon scale tweaks (cached by sig).
                    {
                        let eff_active = cfg.enabled && !cfg.shutdown && !cfg.paused_for_fullscreen;
                        let cur_sig = (cfg.tweaks_packed, cfg.tweaks_extra, eff_active);
                        let prev_sig = TWEAKS_APPLIED_SIG.with(|c| c.borrow().get(&target.key).copied());
                        if prev_sig != Some(cur_sig) {
                            let (bg_p, rg) = find_root_grid_for_bg_fill(vth_statics, target.do_iface);
                            if !rg.is_null() {
                                let mut was_tw = prev_sig.is_some();
                                let _guard = ModifyingGuard::enter();
                                apply_tray_tweaks_on_ui_thread(
                                    vth_statics,
                                    rg,
                                    &props,
                                    cfg,
                                    eff_active,
                                    &mut was_tw,
                                );
                                TWEAKS_APPLIED_SIG.with(|c| {
                                    let mut m = c.borrow_mut();
                                    if was_tw {
                                        m.insert(target.key, cur_sig);
                                    } else {
                                        m.remove(&target.key);
                                    }
                                });
                                com_release(rg);
                            }
                            if !bg_p.is_null() {
                                com_release(bg_p);
                            }
                        }
                    }
                    if target.opacity_modified {
                        // Always clear local Opacity override on BgFill restore so a poisoned 0.0 never hides the taskbar.
                        let _ = do_clear_value(target.do_iface, ui_opacity);
                        target.opacity_modified = false;
                    }
                    if target.border_modified {
                        target.orig_height.restore(target.do_iface, fe_height, false);
                        target.border_modified = false;
                    }
                    if target.fill_modified {
                        target.orig_fill.restore(target.do_iface, shape_fill, true);
                        target.fill_modified = false;
                    }
                }
            }
            TargetKind::TaskbarFrame => {
                // Keep TaskbarFrame full-width Stretch so Windows 11 Build 26300 layout/overflow
                // calculation never enters an E_LAYOUTCYCLE (0x800F1000) oscillation.
                if target.frame_modified {
                    target
                        .orig_horiz_align
                        .restore(target.do_iface, fe_horiz_align, false);
                    target.orig_width.restore(target.do_iface, fe_width, false);
                    target.frame_modified = false;
                }
                let want_theme = desired_taskbar_element_theme(
                    active,
                    cfg.mode,
                    cfg.wallpaper_is_light,
                    cfg.adaptive_frost,
                    cfg.tint_argb,
                );
                if let Some(theme) = want_theme {
                    if target.orig_theme.is_none() {
                        target.orig_theme = fe2_get_requested_theme(target.insp);
                    }
                    if fe2_put_requested_theme(target.insp, theme) {
                        target.theme_modified = true;
                    }
                } else if target.theme_modified {
                    let _ = fe2_put_requested_theme(target.insp, target.orig_theme.unwrap_or(0));
                    target.theme_modified = false;
                }
            }
            TargetKind::RootGrid => {
                // Keep RootGrid untouched so Taskbar.TaskbarFrame.SystemTrayExtent never enters E_LAYOUTCYCLE (0x800F1000).
                if target.panel_modified {
                    target.orig_bg.restore(target.do_iface, panel_bg, false);
                    target
                        .orig_border_brush
                        .restore(target.do_iface, grid_border_brush, false);
                    target.orig_border_thickness.restore(
                        target.do_iface,
                        grid_border_thickness,
                        false,
                    );
                    target
                        .orig_corner_radius
                        .restore(target.do_iface, grid_corner_radius, false);
                    target
                        .orig_padding
                        .restore(target.do_iface, grid_padding, false);
                    target
                        .orig_margin
                        .restore(target.do_iface, fe_margin, false);
                    target.panel_modified = false;
                }
                if target.frame_modified {
                    target
                        .orig_horiz_align
                        .restore(target.do_iface, fe_horiz_align, false);
                    target.orig_width.restore(target.do_iface, fe_width, false);
                    target.frame_modified = false;
                }
            }
            TargetKind::SystemTrayGrid => {
                let want_theme = desired_taskbar_element_theme(
                    active,
                    cfg.mode,
                    cfg.wallpaper_is_light,
                    cfg.adaptive_frost,
                    cfg.tint_argb,
                );
                if let Some(theme) = want_theme {
                    if target.orig_theme.is_none() {
                        target.orig_theme = fe2_get_requested_theme(target.insp);
                    }
                    if fe2_put_requested_theme(target.insp, theme) {
                        target.theme_modified = true;
                    }
                } else if target.theme_modified {
                    let _ = fe2_put_requested_theme(target.insp, target.orig_theme.unwrap_or(0));
                    target.theme_modified = false;
                }
                let effective_mode = resolve_effective_mode(cfg.mode);
                let in_smooth_comp = effective_mode == TAP_MODE_ISLANDS && {
                    let caps = ctx
                        .smooth_tray_caps
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    caps.contains(&target.bar_hwnd)
                        || (target.bar_hwnd == 0 && !caps.is_empty())
                        || caps.contains(&0)
                };
                let want_pill = should_style_system_tray_pill(active, effective_mode);
                if in_smooth_comp && active {
                    // Clear SystemTrayGrid chrome so Smooth's GPU tray capsule paints both glass & shadow.
                    let _ = set_solid_brush_dp(target.do_iface, panel_bg, 0x0000_0000);
                    let _ = set_solid_brush_dp(target.do_iface, sp_border_brush, 0x0000_0000);
                    set_boxed_thickness_dp(
                        target.do_iface,
                        sp_border_thickness,
                        border_thickness,
                        0,
                        0,
                        0,
                        0,
                    );
                    set_boxed_thickness_dp(
                        target.do_iface,
                        fe_margin,
                        border_thickness,
                        0,
                        0,
                        0,
                        0,
                    );
                    set_boxed_thickness_dp(
                        target.do_iface,
                        sp_padding,
                        border_thickness,
                        0,
                        0,
                        0,
                        0,
                    );
                    target.panel_modified = true;
                } else if want_pill {
                    let t = tint_strength_t(cfg.tint_argb);
                    let t_f32 = t as f32;
                    let is_bottom_anchored =
                        matches!(effective_mode, TAP_MODE_SHELF | TAP_MODE_NOTCH);
                    let tint_rgb = if cfg.adaptive_frost { cfg.adaptive_tint_rgb } else { 0 };
                    let light_shift = cfg.adaptive_frost && cfg.wallpaper_is_light;
                    let col = smooth_obsidian_tint(tint_rgb, cfg.adaptive_frost);
                    let (fill_brush, mode_used, rim, default_r, mr, mt, mb, px) = if is_bottom_anchored {
                        let (fill, mode_used) = liquid_glass_brush(
                            target.insp,
                            24.0,
                            1.48,
                            col,
                            smooth_glass_alpha(0.44, t_f32, light_shift).clamp(0.40, 0.84),
                            glass_fallback_argb(col, t, 0x86),
                        );
                        (
                            fill,
                            mode_used,
                            (
                                scale_rim_alpha(0x84FF_FFFF, cfg.rim_intensity),
                                scale_rim_alpha(0x2CFF_FFFF, cfg.rim_intensity),
                                scale_rim_alpha(0x10FF_FFFF, cfg.rim_intensity),
                                scale_rim_alpha(0x06FF_FFFF, cfg.rim_intensity),
                            ),
                            20u32,
                            12u32,
                            2u32,
                            0u32,
                            12u32,
                        )
                    } else {
                        let (fill, mode_used) = liquid_glass_brush(
                            target.insp,
                            22.0,
                            1.55,
                            col,
                            smooth_glass_alpha(0.46, t_f32, light_shift).clamp(0.42, 0.84),
                            glass_fallback_argb(col, t, 0x86),
                        );
                        (
                            fill,
                            mode_used,
                            (
                                scale_rim_alpha(0x68FF_FFFF, cfg.rim_intensity),
                                scale_rim_alpha(0x20FF_FFFF, cfg.rim_intensity),
                                scale_rim_alpha(0x12FF_FFFF, cfg.rim_intensity),
                                scale_rim_alpha(0x2CFF_FFFF, cfg.rim_intensity),
                            ),
                            20u32,
                            12u32,
                            3u32,
                            5u32,
                            12u32,
                        )
                    };
                    let rim_brush = liquid_rim_brush(rim.0, rim.1, rim.2, rim.3);
                    let radius = if cfg.corner_radius > 0 {
                        cfg.corner_radius
                    } else {
                        default_r
                    };
                    if set_brush_dp(target.do_iface, panel_bg, fill_brush).is_ok() {
                        need_transparent_swca = true;
                        ctx.brush_mode_used.store(mode_used, Ordering::Release);
                        if let Some(s) = ctx.shared() {
                            s.brush_mode_used.store(mode_used, Ordering::Release);
                        }
                    }
                    let _ = set_brush_dp(target.do_iface, sp_border_brush, rim_brush);
                    set_boxed_thickness_dp(
                        target.do_iface,
                        sp_border_thickness,
                        border_thickness,
                        1,
                        if is_bottom_anchored { 2 } else { 1 },
                        1,
                        if is_bottom_anchored { 0 } else { 1 },
                    );
                    if is_bottom_anchored {
                        set_corner_radius_4_dp(
                            target.do_iface,
                            sp_corner_radius,
                            border_corner_radius,
                            radius,
                            radius,
                            0,
                            0,
                        );
                    } else {
                        set_corner_radius_dp(
                            target.do_iface,
                            sp_corner_radius,
                            border_corner_radius,
                            radius,
                        );
                    }
                    set_boxed_thickness_dp(
                        target.do_iface,
                        fe_margin,
                        border_thickness,
                        0,
                        mt,
                        mr,
                        mb,
                    );
                    set_boxed_thickness_dp(
                        target.do_iface,
                        sp_padding,
                        border_thickness,
                        px,
                        0,
                        px,
                        0,
                    );
                    target.panel_modified = true;
                } else if target.panel_modified {
                    target.orig_bg.restore(target.do_iface, panel_bg, false);
                    target
                        .orig_border_brush
                        .restore(target.do_iface, sp_border_brush, false);
                    target.orig_border_thickness.restore(
                        target.do_iface,
                        sp_border_thickness,
                        false,
                    );
                    target
                        .orig_corner_radius
                        .restore(target.do_iface, sp_corner_radius, false);
                    target
                        .orig_padding
                        .restore(target.do_iface, sp_padding, false);
                    target
                        .orig_margin
                        .restore(target.do_iface, fe_margin, false);
                    target.panel_modified = false;
                }
            }
            TargetKind::TrayTile => {
                let want_tile = active && resolve_effective_mode(cfg.mode) == TAP_MODE_TILES;
                let (aw, ah) = fe_get_actual_size(target.insp);
                if want_tile && ui_is_visible(target.insp) && aw >= 14.0 && ah >= 14.0 {
                    let t = tint_strength_t(cfg.tint_argb);
                    let pal = tiles_frost_palette(cfg);
                    let (fill_brush, _mode_used) = liquid_glass_brush(
                        target.insp,
                        pal.blur_sigma,
                        pal.saturation,
                        pal.base_rgb,
                        pal.tray_alpha,
                        glass_fallback_argb(pal.base_rgb, t, 0x84),
                    );
                    if set_brush_dp(target.do_iface, panel_bg, fill_brush).is_ok() {
                        need_transparent_swca = true;
                    }
                    let _ = set_solid_brush_dp(
                        target.do_iface,
                        grid_border_brush,
                        pal.rim_top_argb,
                    );
                    set_boxed_thickness_dp(
                        target.do_iface,
                        grid_border_thickness,
                        border_thickness,
                        1,
                        1,
                        1,
                        1,
                    );
                    set_corner_radius_dp(
                        target.do_iface,
                        grid_corner_radius,
                        border_corner_radius,
                        9,
                    );
                    set_boxed_thickness_dp(
                        target.do_iface,
                        fe_margin,
                        border_thickness,
                        2,
                        5,
                        2,
                        5,
                    );
                    set_boxed_thickness_dp(
                        target.do_iface,
                        grid_padding,
                        border_thickness,
                        5,
                        0,
                        5,
                        0,
                    );
                    target.panel_modified = true;
                } else if target.panel_modified {
                    target.orig_bg.restore(target.do_iface, panel_bg, false);
                    target
                        .orig_border_brush
                        .restore(target.do_iface, grid_border_brush, false);
                    target.orig_border_thickness.restore(
                        target.do_iface,
                        grid_border_thickness,
                        false,
                    );
                    target
                        .orig_corner_radius
                        .restore(target.do_iface, grid_corner_radius, false);
                    target
                        .orig_padding
                        .restore(target.do_iface, grid_padding, false);
                    target
                        .orig_margin
                        .restore(target.do_iface, fe_margin, false);
                    target.panel_modified = false;
                }
            }
            TargetKind::TaskButtonBg => {
                let effective_mode = resolve_effective_mode(cfg.mode);
                let want_clear_bg = active
                    && matches!(
                        effective_mode,
                        TAP_MODE_CLEAR
                            | TAP_MODE_TILES
                            | TAP_MODE_ISLANDS
                            | TAP_MODE_SHELF
                            | TAP_MODE_DOCK
                            | TAP_MODE_NOTCH
                    );
                if want_clear_bg {
                    // Transparentize native BackgroundElement across all active custom modes so
                    // Windows 11's hover/active square never double-stacks or squashes inside our
                    // GPU glass capsules or per-button SmoothGlassSlot tiles.
                    let _ = set_type_matched_brush_dp(
                        target.do_iface,
                        border_bg,
                        &target.orig_bg,
                        0x0000_0000,
                        true,
                    );
                    let _ = set_type_matched_brush_dp(
                        target.do_iface,
                        border_brush,
                        &target.orig_border_brush,
                        0x0000_0000,
                        true,
                    );
                    set_boxed_thickness_dp(
                        target.do_iface,
                        border_thickness,
                        border_thickness,
                        0,
                        0,
                        0,
                        0,
                    );
                    if target.capsule_inset_modified {
                        target
                            .orig_corner_radius
                            .restore(target.do_iface, border_corner_radius, false);
                        target
                            .orig_margin
                            .restore(target.do_iface, fe_margin, false);
                        target.capsule_inset_modified = false;
                    }
                    if effective_mode == TAP_MODE_TILES {
                        if !ui_opacity.is_null() {
                            let op0 = boxed_double(0.0);
                            if !op0.is_null() {
                                if do_set_value(target.do_iface, ui_opacity, op0).is_ok() {
                                    target.opacity_modified = true;
                                }
                                com_release(op0);
                            }
                        }
                    } else if target.opacity_modified {
                        target.orig_opacity.restore(target.do_iface, ui_opacity, false);
                        target.opacity_modified = false;
                    }
                    target.tile_modified = true;
                } else if target.tile_modified || target.capsule_inset_modified || target.opacity_modified {
                    if target.tile_modified {
                        target.orig_bg.restore(target.do_iface, border_bg, false);
                        target
                            .orig_border_brush
                            .restore(target.do_iface, border_brush, false);
                        target.orig_border_thickness.restore(
                            target.do_iface,
                            border_thickness,
                            false,
                        );
                    }
                    if target.capsule_inset_modified {
                        target
                            .orig_corner_radius
                            .restore(target.do_iface, border_corner_radius, false);
                        target
                            .orig_margin
                            .restore(target.do_iface, fe_margin, false);
                        target.capsule_inset_modified = false;
                    }
                    if target.opacity_modified {
                        target.orig_opacity.restore(target.do_iface, ui_opacity, false);
                        target.opacity_modified = false;
                    }
                    target.tile_modified = false;
                }
            }
            TargetKind::TrayInnerBg => {
                let effective_mode = resolve_effective_mode(cfg.mode);
                let want_clear_inner = active
                    && matches!(
                        effective_mode,
                        TAP_MODE_CLEAR
                            | TAP_MODE_ISLANDS
                            | TAP_MODE_SHELF
                            | TAP_MODE_TILES
                            | TAP_MODE_DOCK
                            | TAP_MODE_NOTCH
                    );
                if want_clear_inner {
                    let _ = set_type_matched_brush_dp(
                        target.do_iface,
                        border_bg,
                        &target.orig_bg,
                        0x0000_0000,
                        true,
                    );
                    let _ = set_type_matched_brush_dp(
                        target.do_iface,
                        border_brush,
                        &target.orig_border_brush,
                        0x0000_0000,
                        true,
                    );
                    set_boxed_thickness_dp(
                        target.do_iface,
                        border_thickness,
                        border_thickness,
                        0,
                        0,
                        0,
                        0,
                    );
                    target.tile_modified = true;
                } else if target.tile_modified {
                    target.orig_bg.restore(target.do_iface, border_bg, false);
                    target
                        .orig_border_brush
                        .restore(target.do_iface, border_brush, false);
                    target.orig_border_thickness.restore(
                        target.do_iface,
                        border_thickness,
                        false,
                    );
                    target.tile_modified = false;
                }
            }
            TargetKind::SearchPillBg => {
                let effective_mode = resolve_effective_mode(cfg.mode);
                let want_search_glass = active
                    && matches!(
                        effective_mode,
                        TAP_MODE_ISLANDS
                            | TAP_MODE_SHELF
                            | TAP_MODE_TILES
                            | TAP_MODE_DOCK
                            | TAP_MODE_NOTCH
                    );
                if want_search_glass {
                    if effective_mode == TAP_MODE_TILES {
                        // Transparentize native Search pill chrome so the Search button inside
                        // TaskbarFrameRepeater renders our uniform 38 DIP, 9px-corner glass tile.
                        let _ = set_type_matched_brush_dp(
                            target.do_iface,
                            border_bg,
                            &target.orig_bg,
                            0x0000_0000,
                            true,
                        );
                        let _ = set_type_matched_brush_dp(
                            target.do_iface,
                            border_brush,
                            &target.orig_border_brush,
                            0x0000_0000,
                            true,
                        );
                        set_boxed_thickness_dp(
                            target.do_iface,
                            border_thickness,
                            border_thickness,
                            0,
                            0,
                            0,
                            0,
                        );
                        if target.capsule_inset_modified {
                            target
                                .orig_corner_radius
                                .restore(target.do_iface, border_corner_radius, false);
                            target
                                .orig_margin
                                .restore(target.do_iface, fe_margin, false);
                            target.capsule_inset_modified = false;
                        }
                        if !ui_opacity.is_null() {
                            let op0 = boxed_double(0.0);
                            if !op0.is_null() {
                                if do_set_value(target.do_iface, ui_opacity, op0).is_ok() {
                                    target.opacity_modified = true;
                                }
                                com_release(op0);
                            }
                        }
                        target.tile_modified = true;
                    } else {
                        static LOGGED_SEARCH_PILL_BRUSH: AtomicBool = AtomicBool::new(false);
                        if !LOGGED_SEARCH_PILL_BRUSH.swap(true, Ordering::AcqRel) {
                            let bg_cls = if target.orig_bg.val.is_null() {
                                "<null>".to_string()
                            } else {
                                insp_get_class_name(target.orig_bg.val)
                            };
                            let rim_cls = if target.orig_border_brush.val.is_null() {
                                "<null>".to_string()
                            } else {
                                insp_get_class_name(target.orig_border_brush.val)
                            };
                            diag_log(&format!(
                                "SearchPillBg orig brushes: bg={bg_cls} border={rim_cls}"
                            ));
                        }
                        let (bg_argb, rim_argb, radius) = match effective_mode {
                            TAP_MODE_NOTCH => (
                                0x18FF_FFFF,
                                scale_rim_alpha(0x20FF_FFFF, cfg.rim_intensity),
                                14,
                            ),
                            TAP_MODE_ISLANDS => (
                                0x10FF_FFFF,
                                scale_rim_alpha(0x1CFF_FFFF, cfg.rim_intensity),
                                15,
                            ),
                            TAP_MODE_SHELF | TAP_MODE_DOCK => (
                                0x16FF_FFFF,
                                scale_rim_alpha(0x28FF_FFFF, cfg.rim_intensity),
                                14,
                            ),
                            _ => (
                                0x16FF_FFFF,
                                scale_rim_alpha(0x28FF_FFFF, cfg.rim_intensity),
                                14,
                            ),
                        };
                        let _ = set_type_matched_brush_dp(
                            target.do_iface,
                            border_bg,
                            &target.orig_bg,
                            bg_argb,
                            false,
                        );
                        let _ = set_type_matched_brush_dp(
                            target.do_iface,
                            border_brush,
                            &target.orig_border_brush,
                            rim_argb,
                            false,
                        );
                        set_boxed_thickness_dp(
                            target.do_iface,
                            border_thickness,
                            border_thickness,
                            1,
                            1,
                            1,
                            1,
                        );
                        set_corner_radius_dp(
                            target.do_iface,
                            border_corner_radius,
                            border_corner_radius,
                            radius,
                        );
                        if target.capsule_inset_modified {
                            target
                                .orig_margin
                                .restore(target.do_iface, fe_margin, false);
                            target.capsule_inset_modified = false;
                        }
                        if target.opacity_modified {
                            target.orig_opacity.restore(target.do_iface, ui_opacity, false);
                            target.opacity_modified = false;
                        }
                        target.tile_modified = true;
                    }
                } else if target.tile_modified || target.capsule_inset_modified || target.opacity_modified {
                    if target.tile_modified {
                        target.orig_bg.restore(target.do_iface, border_bg, false);
                        target
                            .orig_border_brush
                            .restore(target.do_iface, border_brush, false);
                        target.orig_border_thickness.restore(
                            target.do_iface,
                            border_thickness,
                            false,
                        );
                        target
                            .orig_corner_radius
                            .restore(target.do_iface, border_corner_radius, false);
                    }
                    if target.capsule_inset_modified {
                        target
                            .orig_margin
                            .restore(target.do_iface, fe_margin, false);
                        target.capsule_inset_modified = false;
                    }
                    if target.opacity_modified {
                        target.orig_opacity.restore(target.do_iface, ui_opacity, false);
                        target.opacity_modified = false;
                    }
                    target.tile_modified = false;
                }
            }
            TargetKind::SearchInnerBg => {
                let effective_mode = resolve_effective_mode(cfg.mode);
                if active && effective_mode == TAP_MODE_TILES {
                    let _ = set_type_matched_brush_dp(
                        target.do_iface,
                        border_bg,
                        &target.orig_bg,
                        0x0000_0000,
                        true,
                    );
                    let _ = set_type_matched_brush_dp(
                        target.do_iface,
                        border_brush,
                        &target.orig_border_brush,
                        0x0000_0000,
                        true,
                    );
                    set_boxed_thickness_dp(
                        target.do_iface,
                        border_thickness,
                        border_thickness,
                        0,
                        0,
                        0,
                        0,
                    );
                    if !ui_opacity.is_null() {
                        let op0 = boxed_double(0.0);
                        if !op0.is_null() {
                            if do_set_value(target.do_iface, ui_opacity, op0).is_ok() {
                                target.opacity_modified = true;
                            }
                            com_release(op0);
                        }
                    }
                    target.tile_modified = true;
                } else if target.tile_modified || target.opacity_modified {
                    if target.tile_modified {
                        target.orig_bg.restore(target.do_iface, border_bg, false);
                        target
                            .orig_border_brush
                            .restore(target.do_iface, border_brush, false);
                        target.orig_border_thickness.restore(
                            target.do_iface,
                            border_thickness,
                            false,
                        );
                        target.tile_modified = false;
                    }
                    if target.opacity_modified {
                        target.orig_opacity.restore(target.do_iface, ui_opacity, false);
                        target.opacity_modified = false;
                    }
                }
            }
            TargetKind::RunningIndicator => {
                let effective_mode = resolve_effective_mode(cfg.mode);
                let want_accent = active && effective_mode == TAP_MODE_ISLANDS;
                if want_accent {
                    let acc = smooth_vivid_accent_rgb(cfg.adaptive_tint_rgb, cfg.adaptive_frost);
                    if set_solid_brush_dp(target.do_iface, shape_fill, 0xFF00_0000 | acc).is_ok() {
                        target.fill_modified = true;
                    }
                    let rad2 = boxed_double(2.0);
                    if !rad2.is_null() {
                        if !rect_radius_x.is_null() {
                            let _ = do_set_value(target.do_iface, rect_radius_x, rad2);
                        }
                        if !rect_radius_y.is_null() {
                            let _ = do_set_value(target.do_iface, rect_radius_y, rad2);
                        }
                        com_release(rad2);
                    }
                    target.floating_modified = true;
                } else {
                    if target.fill_modified {
                        target.orig_fill.restore(target.do_iface, shape_fill, false);
                        target.fill_modified = false;
                    }
                    if target.floating_modified {
                        target.orig_radius_x.restore(target.do_iface, rect_radius_x, false);
                        target.orig_radius_y.restore(target.do_iface, rect_radius_y, false);
                        target.floating_modified = false;
                    }
                }
            }
            TargetKind::OverflowFlyoutBorder => {
                let want_flyout = cfg.flyout_enabled() && !cfg.shutdown;
                if want_flyout {
                    if target.bar_hwnd != 0 {
                        let ov_hwnd = HWND(target.bar_hwnd as *mut c_void);
                        if let Some(swca) = swca_fn() {
                            let mut policy = TapAccentPolicy {
                                accent_state: 0,
                                accent_flags: 0,
                                gradient_color: 0,
                                animation_id: 0,
                            };
                            let mut data = TapWindowCompositionAttribData {
                                attrib: 19,
                                pv_data: (&mut policy as *mut TapAccentPolicy).cast(),
                                cb_data: std::mem::size_of::<TapAccentPolicy>(),
                            };
                            let _ = swca(ov_hwnd, &mut data);
                        }
                        if let Some(dwm_set) = dwm_set_window_attr_fn() {
                            let zero_u32 = 0u32;
                            let dark_i32 = 1i32;
                            let _ = dwm_set(ov_hwnd, 38, (&zero_u32 as *const u32).cast(), 4);
                            let _ = dwm_set(ov_hwnd, 33, (&zero_u32 as *const u32).cast(), 4);
                            let _ = dwm_set(ov_hwnd, 20, (&dark_i32 as *const i32).cast(), 4);
                        }
                    }
                    let p = compute_flyout_glass_params(cfg);
                    let (fill_brush, mode_used) = liquid_glass_brush(
                        target.insp,
                        p.blur_sigma,
                        p.saturation,
                        p.tint_rgb,
                        p.tint_alpha,
                        p.fallback_argb,
                    );
                    let hr = set_brush_dp(target.do_iface, border_bg, fill_brush);
                    if let Some(rim) =
                        liquid_rim_brush(p.rim_top, p.rim_upper, p.rim_lower, p.rim_bot)
                    {
                        let _ = set_brush_dp(target.do_iface, border_brush, Some(rim));
                    }
                    set_boxed_thickness_dp(
                        target.do_iface,
                        border_thickness,
                        border_thickness,
                        1,
                        1,
                        1,
                        1,
                    );
                    set_corner_radius_dp(
                        target.do_iface,
                        border_corner_radius,
                        border_corner_radius,
                        p.corner_radius,
                    );
                    target.panel_modified = hr.is_ok();
                    let log_sig = Some((true, p.corner_radius, cfg.flyout_glass_packed));
                    if hr.is_err() || target.last_log_sig != log_sig {
                        target.last_log_sig = log_sig;
                        diag_log(&format!(
                            "Apply OverflowFlyoutBorder key=0x{:X} hwnd=0x{:X} mode={mode_used} sigma={:.1} a={:.3} r={} hr=0x{:08X}",
                            target.key, target.bar_hwnd, p.blur_sigma, p.tint_alpha, p.corner_radius, hr.0 as u32
                        ));
                    }
                } else if target.panel_modified {
                    target.orig_bg.restore(target.do_iface, border_bg, false);
                    target
                        .orig_border_brush
                        .restore(target.do_iface, border_brush, false);
                    target.orig_border_thickness.restore(
                        target.do_iface,
                        border_thickness,
                        false,
                    );
                    target
                        .orig_corner_radius
                        .restore(target.do_iface, border_corner_radius, false);
                    target.panel_modified = false;
                }
            }
        }
    }
    target_owned.applied_sig = Some(sig);
    let kind = target_owned.kind;
    let orphan = UI_STATE.with(|cell| {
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
        if kind == TargetKind::BgFill {
            let _ = ctx.set_bg_fill_present(key, false);
        }
    }
    if active && need_transparent_swca {
        set_all_taskbars_swca(true);
        invalidate_legacy_taskbar_children_on_ui_thread();
    }
}

thread_local! {
    static LAST_FORCED_HEIGHT: Cell<u32> = const { Cell::new(0) };
}

unsafe fn apply_all_on_ui_thread(ctx: &TapContext, cfg: &TapConfigSnapshot) {
    if cfg.enabled && !cfg.shutdown && !cfg.paused_for_fullscreen {
        ensure_tray_subclasses_on_ui_thread();
        let tw = cfg.tweaks();
        let cur_h = tw.height_px;
        let prev_h = LAST_FORCED_HEIGHT.with(|c| c.get());
        if cur_h != 0 {
            LAST_FORCED_HEIGHT.with(|c| c.set(cur_h));
            let cur_tid = GetCurrentThreadId();
            for hwnd in collect_taskbar_hwnds() {
                if GetWindowThreadProcessId(hwnd, None) != cur_tid {
                    continue;
                }
                if let Some((rx, ry, rw, rh)) = compute_forced_taskbar_rect(hwnd, tw) {
                    let mut cur = RECT::default();
                    let matches = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut cur).is_ok()
                        && cur.left == rx
                        && cur.top == ry
                        && (cur.right - cur.left) == rw
                        && (cur.bottom - cur.top) == rh;
                    if !matches {
                        let _ = SetWindowPos(hwnd, None, rx, ry, rw, rh, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
                    }
                }
            }
        } else if prev_h != 0 {
            LAST_FORCED_HEIGHT.with(|c| c.set(0));
            let cur_tid = GetCurrentThreadId();
            for hwnd in collect_taskbar_hwnds() {
                if GetWindowThreadProcessId(hwnd, None) != cur_tid {
                    continue;
                }
                let mon = windows::Win32::Graphics::Gdi::MonitorFromWindow(
                    hwnd,
                    windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
                );
                let mut mi = windows::Win32::Graphics::Gdi::MONITORINFO {
                    cbSize: std::mem::size_of::<windows::Win32::Graphics::Gdi::MONITORINFO>() as u32,
                    ..Default::default()
                };
                if windows::Win32::Graphics::Gdi::GetMonitorInfoW(mon, &mut mi).as_bool() {
                    let m = mi.rcMonitor;
                    let mod_w = wide_z("user32.dll");
                    let dpi = GetModuleHandleW(PCWSTR(mod_w.as_ptr()))
                        .ok()
                        .and_then(|md| GetProcAddress(md, PCSTR(c"GetDpiForWindow".as_ptr().cast())))
                        .map(|p| {
                            let f: unsafe extern "system" fn(HWND) -> u32 = std::mem::transmute(p);
                            f(hwnd)
                        })
                        .unwrap_or(96)
                        .max(96);
                    let mw = m.right - m.left;
                    let bar_h = (48.0 * (dpi as f32 / 96.0)).round().max(32.0) as i32;
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        m.left,
                        m.bottom - bar_h,
                        mw,
                        bar_h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                    );
                    let bridge_cls = wide_z("Windows.UI.Composition.DesktopWindowContentBridge");
                    if let Ok(br) = FindWindowExW(Some(hwnd), None, PCWSTR(bridge_cls.as_ptr()), None) {
                        if !br.0.is_null() {
                            let _ = SetWindowPos(br, None, 0, 0, mw, bar_h, SWP_NOZORDER | SWP_NOACTIVATE);
                        }
                    }
                }
            }
        }
    }
    let keys: Vec<usize> = UI_STATE.with(|cell| {
        cell.try_borrow()
            .map(|s| s.targets.keys().copied().collect())
            .unwrap_or_default()
    });
    for key in keys {
        apply_target_on_ui_thread(ctx, key, cfg);
    }
    if !cfg.enabled || cfg.shutdown || cfg.paused_for_fullscreen {
        remove_tray_subclasses_on_ui_thread();
    }
}

unsafe fn refresh_island_geometry_on_ui_thread(ctx: &TapContext, animate: bool) -> (u64, bool) {
    if !ensure_ui_props() {
        return (0, false);
    }
    let cfg = ctx.snapshot();
    let active = cfg.enabled && !cfg.shutdown && !cfg.paused_for_fullscreen;
    if !active {
        return (0, false);
    }
    let use_capsule = matches!(
        resolve_effective_mode(cfg.mode),
        TAP_MODE_ISLANDS
            | TAP_MODE_SHELF
            | TAP_MODE_DOCK
            | TAP_MODE_NOTCH
            | TAP_MODE_TILES
    );
    let bg_keys: Vec<usize> = UI_STATE.with(|cell| {
        cell.try_borrow()
            .map(|s| {
                s.targets
                    .iter()
                    .filter(|(_, t)| t.kind == TargetKind::BgFill)
                    .map(|(&k, _)| k)
                    .collect()
            })
            .unwrap_or_default()
    });
    let mut sig_hash = 0xcbf2_9ce4_8422_2325u64;
    let mut any_fading = false;
    for key in bg_keys {
        let extracted = UI_STATE.with(|cell| {
            let Ok(mut state) = cell.try_borrow_mut() else {
                return None;
            };
            let props_ref = state.props.as_ref()?;
            let vth = props_ref.vth_statics;
            let props = props_ref.copy_ptrs();
            let target = state.targets.remove(&key)?;
            state.in_flight.insert(key);
            Some((props, vth, target))
        });
        let Some((props, vth_statics, mut target_owned)) = extracted else {
            continue;
        };
        if use_capsule {
            let (_, b_sig, b_fading) = apply_island_or_shelf_geometry(
                ctx,
                &mut target_owned,
                &props,
                vth_statics,
                &cfg,
                animate,
                false,
            );
            sig_hash = sig_hash.wrapping_mul(0x100_0000_01b3) ^ b_sig;
            if b_fading {
                any_fading = true;
            }
        } else {
            let bounds = compute_island_bounds_for_bg_fill(vth_statics, target_owned.do_iface, 4.0);
            if bounds.geom.is_some() {
                let _ = publish_bar_metrics(ctx, &mut target_owned, &bounds);
            }
        }
        let orphan = UI_STATE.with(|cell| {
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
            clear_bar_metrics(ctx, key);
            let _ = ctx.set_bg_fill_present(key, false);
        }
    }
    if resolve_effective_mode(cfg.mode) == TAP_MODE_TILES {
        let tray_keys: Vec<usize> = UI_STATE.with(|cell| {
            let Ok(state) = cell.try_borrow() else {
                return Vec::new();
            };
            let mut dirty = Vec::new();
            for target in state.targets.values() {
                if target.kind == TargetKind::TrayTile && !target.insp.is_null() {
                    let (aw, ah) = fe_get_actual_size(target.insp);
                    let should_style = ui_is_visible(target.insp) && aw >= 14.0 && ah >= 14.0;
                    if should_style != target.panel_modified {
                        dirty.push(target.key);
                    }
                }
            }
            dirty
        });
        for tkey in tray_keys {
            UI_STATE.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    if let Some(t) = state.targets.get_mut(&tkey) {
                        t.applied_sig = None;
                    }
                }
            });
            apply_target_on_ui_thread(ctx, tkey, &cfg);
        }
    }
    (sig_hash, any_fading)
}

unsafe fn restore_all_on_ui_thread(ctx: &TapContext) {
    UI_STATE.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut() {
            for target in state.targets.values_mut() {
                target.applied_sig = None;
            }
        }
    });
    let off = TapConfigSnapshot {
        enabled: false,
        shutdown: false,
        ..TapConfigSnapshot::default()
    };
    apply_all_on_ui_thread(ctx, &off);
    remove_tray_subclasses_on_ui_thread();
}

unsafe fn cleanup_all_on_ui_thread(ctx: &TapContext) {
    remove_tray_subclasses_on_ui_thread();
    let keys: Vec<usize> = UI_STATE.with(|cell| {
        cell.try_borrow()
            .map(|s| s.targets.keys().copied().collect())
            .unwrap_or_default()
    });
    let off = TapConfigSnapshot {
        shutdown: true,
        ..TapConfigSnapshot::default()
    };
    for key in &keys {
        apply_target_on_ui_thread(ctx, *key, &off);
        clear_bar_metrics(ctx, *key);
        ctx.set_bg_fill_present(*key, false);
    }
    let (old_targets, old_props, old_in_flight, old_factories, old_roots) = UI_STATE.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut() {
            state.handle_to_key.clear();
            let t = std::mem::take(&mut state.targets);
            let p = state.props.take();
            let f = std::mem::take(&mut state.in_flight);
            let ef = std::mem::take(&mut state.effect_factories);
            let rn = std::mem::take(&mut state.root_nodes);
            (t, p, f, ef, rn)
        } else {
            (
                HashMap::new(),
                None,
                HashSet::new(),
                HashMap::new(),
                Vec::new(),
            )
        }
    });
    for root in old_roots {
        if !root.is_null() {
            com_release(root);
        }
    }
    drop(old_targets);
    drop(old_props);
    drop(old_in_flight);
    drop(old_factories);
}

// ---------- Live Visual Tree Inspection (Build 26300 Resilient) ----------

unsafe fn is_taskbar_target_live(
    vth_statics: *mut c_void,
    insp: *mut c_void,
    handle: u64,
    kind: TargetKind,
    registry: &Arc<Mutex<TreeRegistry>>,
) -> bool {
    let mut chain_log = String::new();
    let mut verdict = AncestorVerdict::default();
    let mut walked_any = false;

    if !vth_statics.is_null() && !insp.is_null() {
        let mut cur = com_qi(insp, &IID_IDEPENDENCY_OBJECT);
        for depth in 0..32 {
            if cur.is_null() {
                break;
            }
            let parent = vth_get_parent(vth_statics, cur);
            com_release(cur);
            if parent.is_null() {
                break;
            }
            walked_any = true;
            let p_type = insp_get_class_name(parent);
            let p_name = fe_get_name(parent);
            if depth < 10 {
                if !chain_log.is_empty() {
                    chain_log.push_str(" <- ");
                }
                chain_log.push_str(&format!("{p_type}#{p_name}"));
            }
            if !verdict.feed(depth, kind, &p_type, &p_name) {
                com_release(parent);
                break;
            }
            cur = parent;
        }
    }

    if verdict.accepted(kind) {
        diag_log(&format!(
            "Accepted live {kind:?} handle={handle} chain=[{chain_log}]"
        ));
        return true;
    }

    if verdict.rejected {
        if kind != TargetKind::TrayTile {
            diag_log(&format!(
                "Rejected live {kind:?} handle={handle}: {chain_log}"
            ));
        }
        return false;
    }

    // Fallback to TreeRegistry if VisualTreeHelper::GetParent returned null mid-construction
    if !walked_any {
        let reg_ok = registry
            .lock()
            .ok()
            .is_some_and(|reg| reg.has_valid_ancestor(handle, kind));
        if reg_ok {
            diag_log(&format!(
                "Accepted {kind:?} via TreeRegistry fallback handle={handle}"
            ));
            return true;
        }
    }

    diag_log(&format!(
        "Skipped non-taskbar {kind:?} handle={handle} chain=[{chain_log}]"
    ));
    false
}

pub(crate) unsafe fn resolve_handle_for_inspectable(diag: *mut c_void, insp: *mut c_void) -> u64 {
    if diag.is_null() || insp.is_null() {
        return 0;
    }
    let diag_vtbl = &**(diag as *const *const IXamlDiagnosticsVtbl);
    let mut handle = 0u64;
    if (diag_vtbl.get_handle_from_iinspectable)(diag, insp, &mut handle).is_ok() {
        handle
    } else {
        0
    }
}

unsafe fn walk_subtree_for_targets(
    ctx: &Arc<TapContext>,
    root_insp: *mut c_void,
    max_nodes: u32,
    max_depth: u32,
    include_system_tray: bool,
) {
    if root_insp.is_null() || !ensure_ui_props() {
        return;
    }
    let vth_statics = UI_STATE.with(|cell| {
        cell.borrow()
            .props
            .as_ref()
            .map(|p| p.vth_statics)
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
        if depth > 0 && is_non_search_rejected(&node_type, &node_name) {
            com_release(node_do);
            continue;
        }
        if !include_system_tray && node_type.to_ascii_lowercase().contains("systemtray.") {
            com_release(node_do);
            continue;
        }

        if let Some(kind) = classify_target(&node_type, &node_name) {
            let insp = com_qi(node_do, &IID_IINSPECTABLE);
            if !insp.is_null() {
                let handle = resolve_handle_for_inspectable(diag, insp);
                let resolved_kind =
                    if is_taskbar_target_live(vth_statics, insp, handle, kind, &ctx.registry) {
                        Some(kind)
                    } else if kind == TargetKind::TaskButtonBg
                        && is_taskbar_target_live(
                            vth_statics,
                            insp,
                            handle,
                            TargetKind::SearchInnerBg,
                            &ctx.registry,
                        )
                    {
                        Some(TargetKind::SearchInnerBg)
                    } else {
                        None
                    };
                if let Some(rk) = resolved_kind {
                    if let Some(key) = register_target_on_ui_thread(ctx, handle, insp, rk) {
                        newly_registered.push(key);
                    }
                } else {
                    com_release(insp);
                }
            }
        }

        // Only expand children if inside taskbar/tray structural path or depth < 6
        let count = vth_get_children_count(vth_statics, node_do).min(96);
        for i in 0..count {
            let child = vth_get_child(vth_statics, node_do, i);
            if !child.is_null() {
                queue.push_back((child, depth + 1));
            }
        }
        com_release(node_do);
    }

    while let Some((rem, _)) = queue.pop_front() {
        com_release(rem);
    }

    if !newly_registered.is_empty() {
        let cfg = ctx.snapshot();
        for key in newly_registered {
            apply_target_on_ui_thread(ctx, key, &cfg);
        }
    }
}

unsafe fn walk_roots_for_taskbar_on_ui_thread(ctx: &Arc<TapContext>) {
    if ctx.styled_bars.load(Ordering::Acquire) > 0 {
        return;
    }
    let roots: Vec<*mut c_void> = UI_STATE.with(|cell| {
        cell.try_borrow()
            .map(|s| {
                s.root_nodes
                    .iter()
                    .filter(|p| !p.is_null())
                    .map(|&p| {
                        com_add_ref(p);
                        p
                    })
                    .collect()
            })
            .unwrap_or_default()
    });
    if roots.is_empty() {
        return;
    }
    diag_log(&format!(
        "Root retry walk scanning {} stored root nodes (styled_bars={})",
        roots.len(),
        ctx.styled_bars.load(Ordering::Acquire)
    ));
    for root in roots {
        if !ctx.shutdown.load(Ordering::Acquire) && ctx.styled_bars.load(Ordering::Acquire) == 0 {
            walk_subtree_for_targets(ctx, root, 600, 14, true);
        }
        com_release(root);
    }
}

unsafe fn walk_taskbar_frame_descendants(ctx: &Arc<TapContext>, frame_insp: *mut c_void) {
    walk_subtree_for_targets(ctx, frame_insp, 600, 12, false);
    // Also inspect sibling SystemTray.SystemTrayFrame under the parent Grid of TaskbarFrame.
    let vth_statics = UI_STATE.with(|cell| {
        cell.borrow()
            .props
            .as_ref()
            .map(|p| p.vth_statics)
            .unwrap_or(std::ptr::null_mut())
    });
    if !vth_statics.is_null() && !frame_insp.is_null() {
        let frame_do = com_qi(frame_insp, &IID_IDEPENDENCY_OBJECT);
        if !frame_do.is_null() {
            let parent_grid = vth_get_parent(vth_statics, frame_do);
            com_release(frame_do);
            if !parent_grid.is_null() {
                let count = vth_get_children_count(vth_statics, parent_grid).min(16);
                for i in 0..count {
                    let sib = vth_get_child(vth_statics, parent_grid, i);
                    if !sib.is_null() {
                        let s_type = insp_get_class_name(sib);
                        if s_type.eq_ignore_ascii_case("SystemTray.SystemTrayFrame") {
                            walk_subtree_for_targets(ctx, sib, 256, 10, true);
                        }
                        com_release(sib);
                    }
                }
                com_release(parent_grid);
            }
        }
    }
}

// ---------- COM Object: ClassFactory ----------

#[repr(C)]
struct TapClassFactory {
    vtbl: *const IClassFactoryVtbl,
    refs: AtomicU32,
}

static CLASS_FACTORY_VTBL: IClassFactoryVtbl = IClassFactoryVtbl {
    base: IUnknownVtbl {
        query_interface: cf_qi,
        add_ref: cf_add_ref,
        release: cf_release,
    },
    create_instance: cf_create_instance,
    lock_server: cf_lock_server,
};

unsafe extern "system" fn cf_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_ICLASS_FACTORY {
        cf_add_ref(this);
        *ppv = this;
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn cf_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const TapClassFactory))
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn cf_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const TapClassFactory);
    let prev = obj.refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut TapClassFactory));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    prev - 1
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TapInstanceKind {
    Unknown,
    Taskbar,
    Start,
    Search,
    Notif,
    Control,
    Explorer,
}

unsafe extern "system" fn cf_create_instance(
    _this: *mut c_void,
    p_unk_outer: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    *ppv = std::ptr::null_mut();
    if !p_unk_outer.is_null() {
        return HRESULT(0x8004_0110u32 as i32); // CLASS_E_NOAGGREGATION
    }
    let tap = Box::into_raw(Box::new(TaskbarTap {
        vtbl: &TAP_VTBL,
        refs: AtomicU32::new(1),
        site: Arc::new(Mutex::new(0)),
        kind: Mutex::new(TapInstanceKind::Unknown),
    }));
    OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
    let hr = tap_qi(tap as *mut c_void, riid, ppv);
    tap_release(tap as *mut c_void);
    hr
}

unsafe extern "system" fn cf_lock_server(_this: *mut c_void, _lock: i32) -> HRESULT {
    S_OK
}

// ---------- COM Object: TaskbarTap (IObjectWithSite) ----------

#[repr(C)]
struct TaskbarTap {
    vtbl: *const IObjectWithSiteVtbl,
    refs: AtomicU32,
    site: Arc<Mutex<usize>>,
    kind: Mutex<TapInstanceKind>,
}

static TAP_VTBL: IObjectWithSiteVtbl = IObjectWithSiteVtbl {
    base: IUnknownVtbl {
        query_interface: tap_qi,
        add_ref: tap_add_ref,
        release: tap_release,
    },
    set_site: tap_set_site,
    get_site: tap_get_site,
};

unsafe extern "system" fn tap_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IOBJECT_WITH_SITE {
        tap_add_ref(this);
        *ppv = this;
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn tap_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const TaskbarTap))
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn tap_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const TaskbarTap);
    let prev = obj.refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        let old_site = {
            let mut g = obj.site.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *g, 0)
        };
        if old_site != 0 {
            com_release(old_site as *mut c_void);
        }
        drop(Box::from_raw(this as *mut TaskbarTap));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    prev - 1
}

unsafe extern "system" fn tap_set_site(this: *mut c_void, p_unk_site: *mut c_void) -> HRESULT {
    let obj = &*(this as *const TaskbarTap);
    let prev_site = {
        let mut guard = obj.site.lock().unwrap_or_else(|e| e.into_inner());
        let next = if !p_unk_site.is_null() {
            com_add_ref(p_unk_site);
            p_unk_site as usize
        } else {
            0
        };
        std::mem::replace(&mut *guard, next)
    };
    if prev_site != 0 {
        com_release(prev_site as *mut c_void);
    }
    if p_unk_site.is_null() {
        // Never set GLOBAL_SHUTDOWN here: Taskbar and Explorer share explorer.exe!
        let k = *obj.kind.lock().unwrap();
        match k {
            TapInstanceKind::Taskbar => {
                diag_log("SetSite(NULL) -> waking Taskbar TAP worker");
                wake_active_worker();
            }
            TapInstanceKind::Start | TapInstanceKind::Search => {
                start_menu::wake_start_worker();
            }
            TapInstanceKind::Notif => {
                shell_panels::wake_notif_worker();
            }
            TapInstanceKind::Control => {
                shell_panels::wake_control_worker();
            }
            TapInstanceKind::Explorer => {
                explorer::wake_explorer_worker();
            }
            TapInstanceKind::Unknown => {}
        }
        return S_OK;
    }

    let diag = com_qi(p_unk_site, &IID_IXAML_DIAGNOSTICS);
    if diag.is_null() {
        diag_log("SetSite: QI IXamlDiagnostics failed");
        return E_NOINTERFACE;
    }
    let mut init_bstr: *mut u16 = std::ptr::null_mut();
    let diag_vtbl = &**(diag as *const *const IXamlDiagnosticsVtbl);
    let _ = (diag_vtbl.get_initialization_data)(diag, &mut init_bstr);
    let init_data = borrowed_bstr_string(init_bstr);
    free_owned_bstr(init_bstr);

    let inst_kind = if init_data.starts_with("start|") {
        TapInstanceKind::Start
    } else if init_data.starts_with("search|") {
        TapInstanceKind::Search
    } else if init_data.starts_with("notif|") {
        TapInstanceKind::Notif
    } else if init_data.starts_with("control|") {
        TapInstanceKind::Control
    } else if init_data.starts_with("explorer|") {
        TapInstanceKind::Explorer
    } else {
        TapInstanceKind::Taskbar
    };
    *obj.kind.lock().unwrap() = inst_kind;

    let mut start_gen = 0u32;
    let mut taskbar_gen = 0u32;
    let mut panel_gen = 0u32;
    let mut explorer_gen = 0u32;
    match inst_kind {
        TapInstanceKind::Start | TapInstanceKind::Search => {
            let is_search_host = inst_kind == TapInstanceKind::Search;
            start_gen = start_menu::next_start_generation();
            start_menu::wake_start_worker();
            if !start_menu::is_start_worker_active() {
                start_menu::diag_start_log_reset_for(is_search_host);
            }
            start_menu::diag_start_log(&format!(
                "SetSite: init_data='{init_data}' gen={start_gen} search_host={is_search_host}"
            ));
        }
        TapInstanceKind::Notif | TapInstanceKind::Control => {
            let host = if inst_kind == TapInstanceKind::Control {
                shell_panels::PanelHostKind::ControlCenter
            } else {
                shell_panels::PanelHostKind::NotificationCenter
            };
            panel_gen = shell_panels::next_panels_generation(host);
            match host {
                shell_panels::PanelHostKind::NotificationCenter => shell_panels::wake_notif_worker(),
                shell_panels::PanelHostKind::ControlCenter => shell_panels::wake_control_worker(),
            }
            if !shell_panels::is_panels_worker_active(host) {
                shell_panels::diag_panel_log_reset(host);
            }
            shell_panels::diag_panel_log(
                host,
                &format!("SetSite: init_data='{init_data}' gen={panel_gen}"),
            );
        }
        TapInstanceKind::Explorer => {
            explorer_gen = explorer::next_explorer_generation();
            explorer::wake_explorer_worker();
            if !explorer::is_explorer_worker_active() {
                explorer::diag_explorer_log_reset();
            }
            explorer::diag_explorer_log(&format!(
                "SetSite: init_data='{init_data}' gen={explorer_gen}"
            ));
        }
        TapInstanceKind::Taskbar | TapInstanceKind::Unknown => {
            taskbar_gen = next_taskbar_generation();
            wake_active_worker();
            if !TASKBAR_WORKER_ACTIVE.load(Ordering::Acquire) {
                diag_log_reset();
            }
            diag_log(&format!(
                "SetSite: init_data='{init_data}' gen={taskbar_gen}"
            ));
        }
    }

    let mut vts = com_qi(p_unk_site, &IID_IVISUAL_TREE_SERVICE3);
    if vts.is_null() {
        vts = com_qi(p_unk_site, &IID_IVISUAL_TREE_SERVICE);
    }
    if vts.is_null() {
        match inst_kind {
            TapInstanceKind::Start | TapInstanceKind::Search => {
                start_menu::diag_start_log("SetSite: QI IVisualTreeService3/IVisualTreeService failed");
            }
            TapInstanceKind::Notif => {
                shell_panels::diag_panel_log(
                    shell_panels::PanelHostKind::NotificationCenter,
                    "SetSite: QI IVisualTreeService failed",
                );
            }
            TapInstanceKind::Control => {
                shell_panels::diag_panel_log(
                    shell_panels::PanelHostKind::ControlCenter,
                    "SetSite: QI IVisualTreeService failed",
                );
            }
            TapInstanceKind::Explorer => {
                explorer::diag_explorer_log("SetSite: QI IVisualTreeService failed");
            }
            _ => {
                diag_log("SetSite: QI IVisualTreeService3/IVisualTreeService failed");
            }
        }
        com_release(diag);
        return E_NOINTERFACE;
    }

    let vts_addr = vts as usize;
    let diag_addr = diag as usize;
    let site_ref = Arc::clone(&obj.site);
    std::thread::Builder::new()
        .name("litewall-tap-worker".into())
        .spawn(move || {
            if let Some(rest) = init_data.strip_prefix("start|") {
                start_menu::run_start_tap_worker(vts_addr, diag_addr, rest.to_string(), start_gen, false);
            } else if let Some(rest) = init_data.strip_prefix("search|") {
                start_menu::run_start_tap_worker(vts_addr, diag_addr, rest.to_string(), start_gen, true);
            } else if let Some(rest) = init_data.strip_prefix("notif|") {
                shell_panels::run_panels_tap_worker(
                    vts_addr,
                    diag_addr,
                    rest.to_string(),
                    panel_gen,
                    shell_panels::PanelHostKind::NotificationCenter,
                );
            } else if let Some(rest) = init_data.strip_prefix("control|") {
                shell_panels::run_panels_tap_worker(
                    vts_addr,
                    diag_addr,
                    rest.to_string(),
                    panel_gen,
                    shell_panels::PanelHostKind::ControlCenter,
                );
            } else if let Some(rest) = init_data.strip_prefix("explorer|") {
                explorer::run_explorer_tap_worker(
                    vts_addr,
                    diag_addr,
                    rest.to_string(),
                    explorer_gen,
                    site_ref,
                );
            } else {
                run_tap_worker(vts_addr, diag_addr, init_data, taskbar_gen);
            }
        })
        .map_err(|_| E_FAIL)
        .map(|_| ())
        .map(|()| S_OK)
        .unwrap_or(E_FAIL)
}

unsafe extern "system" fn tap_get_site(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    *ppv = std::ptr::null_mut();
    let obj = &*(this as *const TaskbarTap);
    let site = *obj.site.lock().unwrap_or_else(|e| e.into_inner());
    if site == 0 {
        return E_FAIL;
    }
    let ptr = site as *mut c_void;
    let vtbl = &**(ptr as *const *const IUnknownVtbl);
    (vtbl.query_interface)(ptr, riid, ppv)
}

// ---------- COM Object: VisualTreeCallback (IVisualTreeServiceCallback2) ----------

#[repr(C)]
struct VisualTreeCallback {
    vtbl: *const IVisualTreeServiceCallback2Vtbl,
    refs: AtomicU32,
    registry: Arc<Mutex<TreeRegistry>>,
    ctx: Arc<TapContext>,
}

static CALLBACK_VTBL: IVisualTreeServiceCallback2Vtbl = IVisualTreeServiceCallback2Vtbl {
    base: IUnknownVtbl {
        query_interface: cb_qi,
        add_ref: cb_add_ref,
        release: cb_release,
    },
    on_visual_tree_change: cb_on_visual_tree_change,
    on_element_state_changed: cb_on_element_state_changed,
};

unsafe extern "system" fn cb_qi(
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
        cb_add_ref(this);
        *ppv = this;
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn cb_add_ref(this: *mut c_void) -> u32 {
    (&*(this as *const VisualTreeCallback))
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn cb_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const VisualTreeCallback);
    let prev = obj.refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut VisualTreeCallback));
        OBJECT_COUNT.fetch_sub(1, Ordering::Relaxed);
    }
    prev - 1
}

unsafe extern "system" fn cb_on_element_state_changed(
    _this: *mut c_void,
    _element: u64,
    _element_state: i32,
    _context: PCWSTR,
) -> HRESULT {
    S_OK
}

unsafe fn is_taskbar_item_geometry_trigger(elem_type: &str, _elem_name: &str) -> bool {
    elem_type.eq_ignore_ascii_case("Taskbar.TaskListButton")
        || elem_type.eq_ignore_ascii_case("Taskbar.TaskbarExtensionElement")
        || elem_type.eq_ignore_ascii_case("Taskbar.ExperienceToggleButton")
        || elem_type.eq_ignore_ascii_case("SearchUx.SearchUI.SearchButtonControl")
        || elem_type.eq_ignore_ascii_case("Taskbar.StartButton")
}

unsafe extern "system" fn cb_on_visual_tree_change(
    this: *mut c_void,
    relation: *const ParentChildRelation,
    element: *const VisualElement,
    mutation_type: i32,
) -> HRESULT {
    if this.is_null() || relation.is_null() || element.is_null() {
        return S_OK;
    }
    let rel = &*relation;
    let elem = &*element;
    // IVisualTreeServiceCallback transfers ownership of all VisualElement BSTRs to the callback.
    let _bstr_guard = BstrGuard {
        file_name: elem.src_info.file_name,
        hash: elem.src_info.hash,
        elem_type: elem.element_type,
        name: elem.name,
    };

    let cb = &*(this as *const VisualTreeCallback);
    if GLOBAL_SHUTDOWN.load(Ordering::Acquire) || cb.ctx.shutdown.load(Ordering::Acquire) {
        return S_OK;
    }

    cb.ctx.inc_vtc_calls();

    if mutation_type == 0 {
        let elem_type = borrowed_bstr_string(elem.element_type);
        let elem_name = borrowed_bstr_string(elem.name);
        if diag_should_log_vtc(&elem_type, &elem_name) {
            diag_log(&format!(
                "VTC Add handle={} parent={} idx={} children={} type='{}' name='{}'",
                elem.handle, rel.parent, rel.child_index, elem.num_children, elem_type, elem_name
            ));
        }

        let mut item_geom_trigger = is_taskbar_item_geometry_trigger(&elem_type, &elem_name);
        let mut ancestors: Vec<(String, String)> = Vec::new();
        if let Ok(mut reg) = cb.registry.lock() {
            if !item_geom_trigger && rel.parent != 0 {
                item_geom_trigger = reg
                    .descriptors
                    .get(&rel.parent)
                    .is_some_and(|(_, pname)| pname.eq_ignore_ascii_case("TaskbarFrameRepeater"))
                    || reg.is_descendant_of_repeater(rel.parent);
            }
            let _ = reg.record_add(rel.parent, elem.handle, &elem_type, &elem_name);
            ancestors = reg.ancestor_chain_strings(elem.handle, 16);
        }

        // Transient InputSwitcher (Language / Keyboard Layout flyout inside explorer.exe) runs on
        // a brand-new thread torn down on dismiss. NEVER register that thread in ctx.dispatcher_queues
        // or touch UI_STATE / LiquidGlassBrushOuter / effect_factories (prevents 0xc000027b on exit).
        if is_in_input_switcher_tree(&elem_type, &elem_name, &ancestors) {
            let snap_now = cb.ctx.snapshot();
            let anc_refs: Vec<(&str, &str)> = ancestors
                .iter()
                .map(|(t, n)| (t.as_str(), n.as_str()))
                .collect();
            if let Some(is_kind) = classify_input_switcher_node(&elem_type, &elem_name, &anc_refs) {
                if snap_now.flyout_enabled() && !snap_now.shutdown {
                    let diag = cb.ctx.diag_ptr as *mut c_void;
                    if !diag.is_null() {
                        let diag_vtbl = &**(diag as *const *const IXamlDiagnosticsVtbl);
                        let mut elem_insp = std::ptr::null_mut();
                        let hr = (diag_vtbl.get_iinspectable_from_handle)(
                            diag,
                            elem.handle,
                            &mut elem_insp,
                        );
                        if hr.is_ok() && !elem_insp.is_null() {
                            let root_hwnd = resolve_bar_hwnd_for_handle(
                                diag,
                                &cb.registry,
                                elem.handle,
                            );
                            let params = compute_flyout_glass_params(&snap_now);
                            let elem_addr = elem_insp as usize;
                            let name_copy = elem_name.clone();
                            let type_copy = elem_type.clone();
                            let dispatched = DispatcherQueue::GetForCurrentThread()
                                .ok()
                                .is_some_and(|dq| {
                                    let handler = DispatcherQueueHandler::new(move || {
                                        let insp = elem_addr as *mut c_void;
                                        apply_input_switcher_node_zero_tls(
                                            insp,
                                            root_hwnd,
                                            is_kind,
                                            params,
                                            &type_copy,
                                            &name_copy,
                                        );
                                        com_release(insp);
                                        Ok(())
                                    });
                                    matches!(
                                        dq.TryEnqueueWithPriority(
                                            DispatcherQueuePriority::Normal,
                                            &handler,
                                        ),
                                        Ok(true)
                                    )
                                });
                            if !dispatched {
                                com_release(elem_insp);
                            }
                        }
                    }
                }
            }
            return S_OK;
        }

        // Transient Explorer XAML threads (e.g. Shell_InputSwitchTopLevelWindow, Alt+Tab, Snap
        // Layouts) emit root nodes BEFORE their identifying child enters `ancestors`. Never
        // register their dispatchers or touch `UI_STATE` TLS from any non-taskbar thread.
        if !is_current_thread_taskbar_tray_thread() {
            return S_OK;
        }

        let snap_now = cb.ctx.snapshot();
        if item_geom_trigger && snap_now.enabled && !snap_now.shutdown && !snap_now.paused_for_fullscreen {
            cb.ctx.request_island_geom_refresh();
        }

        cb.ctx.register_current_ui_dispatcher(std::ptr::null_mut());

        let diag = cb.ctx.diag_ptr as *mut c_void;
        if diag.is_null() {
            return S_OK;
        }
        let diag_vtbl = &**(diag as *const *const IXamlDiagnosticsVtbl);

        if cb.ctx.styled_bars.load(Ordering::Acquire) == 0
            && (elem_type.ends_with("RootScrollViewer")
                || elem_type.ends_with("DesktopWindowXamlSource"))
        {
            let mut root_insp = std::ptr::null_mut();
            let hr = (diag_vtbl.get_iinspectable_from_handle)(diag, elem.handle, &mut root_insp);
            if hr.is_ok() && !root_insp.is_null() {
                let key = canonical_iunknown_key(root_insp);
                let mut stored = false;
                if key != 0 {
                    UI_STATE.with(|cell| {
                        if let Ok(mut state) = cell.try_borrow_mut() {
                            let dup = state
                                .root_nodes
                                .iter()
                                .any(|&p| canonical_iunknown_key(p) == key);
                            if !dup && state.root_nodes.len() < 4 {
                                state.root_nodes.push(root_insp);
                                stored = true;
                            }
                        }
                    });
                }
                if !stored {
                    com_release(root_insp);
                }
            }
        }

        // Path A: Direct target match (BgFill, BgStroke, TaskbarFrame, RootGrid, SystemTrayGrid, TrayTile, TaskButtonBg)
        if let Some(kind) = classify_target(&elem_type, &elem_name) {
            let skip_tray_tile = kind == TargetKind::TrayTile
                && cb
                    .registry
                    .lock()
                    .ok()
                    .is_some_and(|reg| !reg.targets.contains_key(&elem.handle));
            if !skip_tray_tile {
                if kind == TargetKind::BgFill {
                    cb.ctx.inc_vtc_bg_names();
                }
                let mut insp = std::ptr::null_mut();
                let hr = (diag_vtbl.get_iinspectable_from_handle)(diag, elem.handle, &mut insp);
                if hr.is_ok() && !insp.is_null() {
                    let _ = ensure_ui_props();
                    let vth_statics = UI_STATE.with(|cell| {
                        cell.borrow()
                            .props
                            .as_ref()
                            .map(|p| p.vth_statics)
                            .unwrap_or(std::ptr::null_mut())
                    });
                    let resolved_kind =
                        if is_taskbar_target_live(vth_statics, insp, elem.handle, kind, &cb.registry)
                        {
                            Some(kind)
                        } else if kind == TargetKind::TaskButtonBg
                            && is_taskbar_target_live(
                                vth_statics,
                                insp,
                                elem.handle,
                                TargetKind::SearchInnerBg,
                                &cb.registry,
                            )
                        {
                            Some(TargetKind::SearchInnerBg)
                        } else {
                            None
                        };
                    if let Some(rk) = resolved_kind {
                        if let Some(key) =
                            register_target_on_ui_thread(&cb.ctx, elem.handle, insp, rk)
                        {
                            let ctx = Arc::clone(&cb.ctx);
                            let tid = GetCurrentThreadId();
                            if !cb.ctx.enqueue_on_tid(tid, true, move || {
                                if !ctx.shutdown.load(Ordering::Acquire) {
                                    let cfg = ctx.snapshot();
                                    apply_target_on_ui_thread(&ctx, key, &cfg);
                                }
                            }) {
                                let cfg = cb.ctx.snapshot();
                                apply_target_on_ui_thread(&cb.ctx, key, &cfg);
                            }
                        }
                    } else {
                        com_release(insp);
                    }
                } else {
                    diag_log(&format!(
                        "GetIInspectableFromHandle failed for {}#{}: hr=0x{:08X}",
                        elem_type, elem_name, hr.0 as u32
                    ));
                }
            }
        }

        // Path B: Subtree walks for TaskbarFrame, SystemTrayFrame, and newly spawned TaskListButton/Start buttons.
        // Defer subtree mutation outside OnVisualTreeChange so XAML is never mutated mid-measure.
        if is_taskbar_frame_node(&elem_type, &elem_name) {
            cb.ctx.inc_vtc_frames();
            let mut frame_insp = std::ptr::null_mut();
            let hr = (diag_vtbl.get_iinspectable_from_handle)(diag, elem.handle, &mut frame_insp);
            if hr.is_ok() && !frame_insp.is_null() {
                let frame_addr = frame_insp as usize;
                let ctx = Arc::clone(&cb.ctx);
                let tid = GetCurrentThreadId();
                if !cb.ctx.enqueue_on_tid(tid, true, move || {
                    let f = frame_addr as *mut c_void;
                    if !ctx.shutdown.load(Ordering::Acquire) {
                        walk_taskbar_frame_descendants(&ctx, f);
                    }
                    com_release(f);
                }) {
                    walk_taskbar_frame_descendants(&cb.ctx, frame_insp);
                    com_release(frame_insp);
                }
            } else {
                diag_log(&format!(
                    "GetIInspectableFromHandle failed for TaskbarFrame handle={}: hr=0x{:08X}",
                    elem.handle, hr.0 as u32
                ));
            }
        } else if is_system_tray_frame_node(&elem_type, &elem_name)
            || is_task_button_owner(&elem_type, &elem_name)
        {
            let mut sub_insp = std::ptr::null_mut();
            let hr = (diag_vtbl.get_iinspectable_from_handle)(diag, elem.handle, &mut sub_insp);
            if hr.is_ok() && !sub_insp.is_null() {
                let inc_tray = is_system_tray_frame_node(&elem_type, &elem_name);
                let (max_n, max_d) = if inc_tray { (256, 10) } else { (48, 6) };
                let sub_addr = sub_insp as usize;
                let ctx = Arc::clone(&cb.ctx);
                let tid = GetCurrentThreadId();
                if !cb.ctx.enqueue_on_tid(tid, true, move || {
                    let s = sub_addr as *mut c_void;
                    if !ctx.shutdown.load(Ordering::Acquire) {
                        walk_subtree_for_targets(&ctx, s, max_n, max_d, inc_tray);
                    }
                    com_release(s);
                }) {
                    walk_subtree_for_targets(&cb.ctx, sub_insp, max_n, max_d, inc_tray);
                    com_release(sub_insp);
                }
            }
        }
    } else if mutation_type == 1 {
        let mut item_geom_trigger = false;
        if let Ok(mut reg) = cb.registry.lock() {
            item_geom_trigger = reg
                .descriptors
                .get(&elem.handle)
                .is_some_and(|(t, n)| is_taskbar_item_geometry_trigger(t, n))
                || (rel.parent != 0
                    && reg
                        .descriptors
                        .get(&rel.parent)
                        .is_some_and(|(_, pname)| pname.eq_ignore_ascii_case("TaskbarFrameRepeater")))
                || reg.is_descendant_of_repeater(elem.handle)
                || (rel.parent != 0 && reg.is_descendant_of_repeater(rel.parent));
            reg.record_remove(elem.handle);
        }
        if is_current_thread_taskbar_tray_thread() {
            remove_handle_on_ui_thread(&cb.ctx, elem.handle);
        }
        let snap_now = cb.ctx.snapshot();
        if item_geom_trigger
            && snap_now.enabled
            && !snap_now.shutdown
            && !snap_now.paused_for_fullscreen
        {
            cb.ctx.request_island_geom_refresh();
        }
    }

    S_OK
}

static PRIMARY_TRAY_TID: AtomicU32 = AtomicU32::new(0);

unsafe fn is_current_thread_taskbar_tray_thread() -> bool {
    let cur = GetCurrentThreadId();
    if cur == 0 {
        return false;
    }
    if cur == PRIMARY_TRAY_TID.load(Ordering::Acquire) {
        return true;
    }
    let primary_cls = wide_z("Shell_TrayWnd");
    if let Ok(primary) = FindWindowW(PCWSTR(primary_cls.as_ptr()), None) {
        if !primary.0.is_null() {
            let tid = GetWindowThreadProcessId(primary, None);
            if tid != 0 {
                PRIMARY_TRAY_TID.store(tid, Ordering::Release);
                if tid == cur {
                    return true;
                }
            }
        }
    }
    for hwnd in collect_taskbar_hwnds() {
        if GetWindowThreadProcessId(hwnd, None) == cur {
            return true;
        }
    }
    false
}

unsafe fn clear_ui_element_shadow(insp: *mut c_void) {
    if insp.is_null() {
        return;
    }
    let ui10 = com_qi(insp, &IID_IUI_ELEMENT10);
    if ui10.is_null() {
        return;
    }
    // IUIElement10 inherits IInspectable (0..5): get_ActualOffset(6), get_ActualSize(7),
    // get_XamlRoot(8), put_XamlRoot(9), get_UIContext(10), get_Shadow(11), put_Shadow(12).
    type PutShadowFn = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;
    let put_shadow: PutShadowFn = vtable_slot(ui10, 12);
    let _ = put_shadow(ui10, std::ptr::null_mut());
    com_release(ui10);
}

/// Strictly zero-TLS / zero-persistent-state styler for Explorer's transient `InputSwitcher`
/// (`Shell_InputSwitchTopLevelWindow`) XAML thread. Every COM pointer is acquired and released
/// before this function returns so thread teardown never triggers `0xc000027b`.
unsafe fn apply_input_switcher_node_zero_tls(
    elem_insp: *mut c_void,
    root_hwnd: isize,
    kind: InputSwitcherNodeKind,
    params: FlyoutGlassParams,
    elem_type: &str,
    elem_name: &str,
) {
    if elem_insp.is_null() {
        return;
    }
    if root_hwnd != 0 {
        let hwnd = HWND(root_hwnd as *mut c_void);
        if let Some(swca) = swca_fn() {
            let mut policy = TapAccentPolicy {
                accent_state: 0,
                accent_flags: 0,
                gradient_color: 0,
                animation_id: 0,
            };
            let mut data = TapWindowCompositionAttribData {
                attrib: 19,
                pv_data: (&mut policy as *mut TapAccentPolicy).cast(),
                cb_data: std::mem::size_of::<TapAccentPolicy>(),
            };
            let _ = swca(hwnd, &mut data);
        }
        if let Some(dwm_set) = dwm_set_window_attr_fn() {
            let zero_u32 = 0u32;
            let dark_i32 = 1i32;
            let _ = dwm_set(hwnd, 38, (&zero_u32 as *const u32).cast(), 4);
            let _ = dwm_set(hwnd, 33, (&zero_u32 as *const u32).cast(), 4);
            let _ = dwm_set(hwnd, 20, (&dark_i32 as *const i32).cast(), 4);
        }
    }

    let do_iface = com_qi(elem_insp, &IID_IDEPENDENCY_OBJECT);
    if do_iface.is_null() {
        return;
    }
    let runtime_cls = insp_get_class_name(elem_insp);
    let mut bg_dp: *mut c_void = std::ptr::null_mut();
    let mut bb_dp: *mut c_void = std::ptr::null_mut();
    let mut bt_dp: *mut c_void = std::ptr::null_mut();
    let mut cr_dp: *mut c_void = std::ptr::null_mut();
    let mut box_bt_dp: *mut c_void = std::ptr::null_mut();
    let mut box_cr_dp: *mut c_void = std::ptr::null_mut();

    let border_s = ro_get_static("Windows.UI.Xaml.Controls.Border", &IID_IBORDER_STATICS);
    if !border_s.is_null() {
        box_bt_dp = static_get_dp(border_s, 7);
        box_cr_dp = static_get_dp(border_s, 9);
        if runtime_cls.ends_with("Border") {
            bb_dp = static_get_dp(border_s, 6);
            bt_dp = static_get_dp(border_s, 7);
            bg_dp = static_get_dp(border_s, 8);
            cr_dp = static_get_dp(border_s, 9);
        }
        com_release(border_s);
    }
    if bg_dp.is_null() && runtime_cls.ends_with("Grid") {
        let panel_s = ro_get_static("Windows.UI.Xaml.Controls.Panel", &IID_IPANEL_STATICS);
        if !panel_s.is_null() {
            bg_dp = static_get_dp(panel_s, 6);
            com_release(panel_s);
        }
        let grid_s = ro_get_static("Windows.UI.Xaml.Controls.Grid", &IID_IGRID_STATICS2);
        if !grid_s.is_null() {
            bb_dp = static_get_dp(grid_s, 6);
            bt_dp = static_get_dp(grid_s, 7);
            cr_dp = static_get_dp(grid_s, 8);
            com_release(grid_s);
        }
    } else if bg_dp.is_null() && runtime_cls.ends_with("StackPanel") {
        let panel_s = ro_get_static("Windows.UI.Xaml.Controls.Panel", &IID_IPANEL_STATICS);
        if !panel_s.is_null() {
            bg_dp = static_get_dp(panel_s, 6);
            com_release(panel_s);
        }
        let sp_s = ro_get_static(
            "Windows.UI.Xaml.Controls.StackPanel",
            &IID_ISTACK_PANEL_STATICS2,
        );
        if !sp_s.is_null() {
            bb_dp = static_get_dp(sp_s, 6);
            bt_dp = static_get_dp(sp_s, 7);
            cr_dp = static_get_dp(sp_s, 8);
            com_release(sp_s);
        }
    } else if bg_dp.is_null() && runtime_cls.ends_with("Panel") {
        let panel_s = ro_get_static("Windows.UI.Xaml.Controls.Panel", &IID_IPANEL_STATICS);
        if !panel_s.is_null() {
            bg_dp = static_get_dp(panel_s, 6);
            com_release(panel_s);
        }
    }

    let mut hr = HRESULT(0);
    let mut brush_mode = 0u32;
    match kind {
        InputSwitcherNodeKind::OuterCard => {
            clear_ui_element_shadow(elem_insp);
            if !bg_dp.is_null() {
                let brush_opt = match try_composition_liquid_glass_brush(
                    elem_insp,
                    params.blur_sigma,
                    params.saturation,
                    params.tint_rgb,
                    params.tint_alpha,
                    params.fallback_argb,
                    false,
                    false,
                ) {
                    Ok(b) => {
                        brush_mode = 1;
                        Some(b)
                    }
                    Err((stage, err_hr)) => {
                        diag_log(&format!(
                            "InputSwitcher CompositionLiquidGlass fallback at {stage} hr=0x{:08X}",
                            err_hr.0 as u32
                        ));
                        brush_mode = 3;
                        let top = ((params.fallback_argb >> 1) & 0xFF00_0000).max(0x0A00_0000)
                            | (params.tint_rgb & 0x00FF_FFFF);
                        linear_glass_brush(top, params.fallback_argb)
                    }
                };
                hr = set_brush_dp(do_iface, bg_dp, brush_opt);
            }
            if !bb_dp.is_null() {
                if let Some(rim) = liquid_rim_brush(
                    params.rim_top,
                    params.rim_upper,
                    params.rim_lower,
                    params.rim_bot,
                ) {
                    let _ = set_brush_dp(do_iface, bb_dp, Some(rim));
                }
            }
            if !bt_dp.is_null() && !box_bt_dp.is_null() {
                set_boxed_thickness_dp(do_iface, bt_dp, box_bt_dp, 1, 1, 1, 1);
            }
            if !cr_dp.is_null() && !box_cr_dp.is_null() {
                set_corner_radius_dp(do_iface, cr_dp, box_cr_dp, params.corner_radius);
            }
        }
        InputSwitcherNodeKind::InnerPlate => {
            if !bg_dp.is_null() {
                hr = set_solid_brush_dp(do_iface, bg_dp, 0x0000_0000);
            }
            if !bb_dp.is_null() {
                let _ = set_solid_brush_dp(do_iface, bb_dp, 0x0000_0000);
            }
        }
    }
    diag_log(&format!(
        "InputSwitcher {kind:?} {elem_type}#{elem_name} cls={runtime_cls} hwnd=0x{root_hwnd:X} mode={brush_mode} hr=0x{:08X}",
        hr.0 as u32
    ));

    com_release(bg_dp);
    com_release(bb_dp);
    com_release(bt_dp);
    com_release(cr_dp);
    com_release(box_bt_dp);
    com_release(box_cr_dp);
    com_release(do_iface);
}

// ---------- Worker Thread ----------

#[repr(C)]
struct TapAccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct TapWindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut TapWindowCompositionAttribData) -> i32;

fn swca_fn() -> Option<SetWindowCompositionAttributeFn> {
    static SWCA: OnceLock<usize> = OnceLock::new();
    let addr = *SWCA.get_or_init(|| unsafe {
        let mod_w = wide_z("user32.dll");
        let Ok(user32) = GetModuleHandleW(PCWSTR(mod_w.as_ptr())) else {
            return 0;
        };
        let Some(proc) = GetProcAddress(
            user32,
            PCSTR(c"SetWindowCompositionAttribute".as_ptr().cast()),
        ) else {
            return 0;
        };
        proc as usize
    });
    if addr == 0 {
        None
    } else {
        Some(unsafe { std::mem::transmute::<usize, SetWindowCompositionAttributeFn>(addr) })
    }
}

type DwmSetWindowAttributeFn =
    unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> HRESULT;

fn dwm_set_window_attr_fn() -> Option<DwmSetWindowAttributeFn> {
    static DWM_FN: OnceLock<usize> = OnceLock::new();
    let addr = *DWM_FN.get_or_init(|| unsafe {
        let mod_w = wide_z("dwmapi.dll");
        let Ok(dwm) =
            GetModuleHandleW(PCWSTR(mod_w.as_ptr())).or_else(|_| LoadLibraryW(PCWSTR(mod_w.as_ptr())))
        else {
            return 0;
        };
        GetProcAddress(dwm, PCSTR(c"DwmSetWindowAttribute".as_ptr().cast()))
            .map(|p| p as usize)
            .unwrap_or(0)
    });
    if addr == 0 {
        None
    } else {
        Some(unsafe { std::mem::transmute::<usize, DwmSetWindowAttributeFn>(addr) })
    }
}

unsafe fn set_taskbar_hwnd_swca(
    hwnd: HWND,
    swca: SetWindowCompositionAttributeFn,
    transparent: bool,
) {
    let mut policy = TapAccentPolicy {
        accent_state: if transparent { 2 } else { 0 },
        accent_flags: if transparent { 2 } else { 0 },
        gradient_color: 0,
        animation_id: 0,
    };
    let mut data = TapWindowCompositionAttribData {
        attrib: 19,
        pv_data: (&mut policy as *mut TapAccentPolicy).cast(),
        cb_data: std::mem::size_of::<TapAccentPolicy>(),
    };
    let _ = swca(hwnd, &mut data);
    if !transparent {
        if let Some(dwm_set) = dwm_set_window_attr_fn() {
            let color_default = 0xFFFF_FFFFu32;
            let _ = dwm_set(hwnd, 34, (&color_default as *const u32).cast(), 4);
        }
        let _ = SetWindowRgn(hwnd, None, true);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        let _ = RedrawWindow(
            Some(hwnd),
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME,
        );
    }
}

const SUBCLASS_ID: usize = 0x4C57_5442;
const LEGACY_CHILD_SUBCLASS_ID: usize = 0x4C57_5443;
const BRIDGE_SUBCLASS_ID: usize = 0x4C57_5444;
const WM_SIZE: u32 = 0x0005;
const WM_ACTIVATE: u32 = 0x0006;
const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_SHOWWINDOW: u32 = 0x0018;
const WM_SETTINGCHANGE: u32 = 0x001A;
const WM_ACTIVATEAPP: u32 = 0x001C;
const WM_WINDOWPOSCHANGING: u32 = 0x0046;
const WM_WINDOWPOSCHANGED: u32 = 0x0047;

#[repr(C)]
struct TapWindowPos {
    hwnd: isize,
    hwnd_insert_after: isize,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    flags: u32,
}

unsafe fn compute_forced_taskbar_rect(hwnd: HWND, tweaks: TapTweaks) -> Option<(i32, i32, i32, i32)> {
    if tweaks.height_px == 0 {
        return None;
    }
    // Never fight Windows Auto-Hide (#68 / #109.3).
    {
        use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA};
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        if (SHAppBarMessage(ABM_GETSTATE, &mut abd) & (ABS_AUTOHIDE as usize)) != 0 {
            return None;
        }
    }
    let mon = windows::Win32::Graphics::Gdi::MonitorFromWindow(
        hwnd,
        windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
    );
    let mut mi = windows::Win32::Graphics::Gdi::MONITORINFO {
        cbSize: std::mem::size_of::<windows::Win32::Graphics::Gdi::MONITORINFO>() as u32,
        ..Default::default()
    };
    if !windows::Win32::Graphics::Gdi::GetMonitorInfoW(mon, &mut mi).as_bool() {
        return None;
    }
    let m = mi.rcMonitor;
    let dpi = {
        let mut get_dpi: Option<unsafe extern "system" fn(HWND) -> u32> = None;
        let mod_w = wide_z("user32.dll");
        if let Ok(u32_mod) = GetModuleHandleW(PCWSTR(mod_w.as_ptr())) {
            if let Some(p) = GetProcAddress(u32_mod, PCSTR(c"GetDpiForWindow".as_ptr().cast())) {
                get_dpi = Some(std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    unsafe extern "system" fn(HWND) -> u32,
                >(p));
            }
        }
        get_dpi.map_or(96u32, |f| f(hwnd)).max(96)
    };
    let scale = dpi as f32 / 96.0;
    let bar_h = (tweaks.height_px as f32 * scale).round().max(32.0) as i32;
    let mw = m.right - m.left;
    Some((m.left, m.bottom - bar_h, mw, bar_h))
}

thread_local! {
    static TWEAKS_APPLIED_SIG: RefCell<HashMap<usize, (u32, u32, bool)>> = RefCell::new(HashMap::new());
}

unsafe fn cursor_dip_on_taskbar_hwnd(hwnd: HWND) -> Option<(f64, f64)> {
    let mut pt = windows::Win32::Foundation::POINT::default();
    if windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_err() {
        return None;
    }
    let mut r = RECT::default();
    if windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut r).is_err() {
        return None;
    }
    if pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom {
        let mod_w = wide_z("user32.dll");
        let dpi = GetModuleHandleW(PCWSTR(mod_w.as_ptr()))
            .ok()
            .and_then(|m| GetProcAddress(m, PCSTR(c"GetDpiForWindow".as_ptr().cast())))
            .map(|p| {
                let f: unsafe extern "system" fn(HWND) -> u32 = std::mem::transmute(p);
                f(hwnd)
            })
            .unwrap_or(96)
            .max(96);
        let scale = f64::from(dpi) / 96.0;
        Some((f64::from(pt.x - r.left) / scale, f64::from(pt.y - r.top) / scale))
    } else {
        None
    }
}

unsafe fn dispatch_dock_hover_mag_tick(ctx: &Arc<TapContext>, reset: bool) {
    let cfg = ctx.snapshot();
    let hwnds = collect_taskbar_hwnds();
    let mut any_cursor = false;
    type DockHoverTarget = (u32, isize, Option<(f64, f64)>);
    let mut targets: Vec<DockHoverTarget> = Vec::new();
    for h in hwnds {
        let tid = GetWindowThreadProcessId(h, None);
        if tid == 0 {
            continue;
        }
        let c = if reset { None } else { cursor_dip_on_taskbar_hwnd(h) };
        if c.is_some() {
            any_cursor = true;
        }
        targets.push((tid, h.0 as isize, c));
    }
    if !any_cursor && !reset {
        return;
    }
    for (tid, _h, cur) in targets {
        let ctx_c = Arc::clone(ctx);
        let _ = ctx.enqueue_on_tid(tid, false, move || {
            if !ensure_ui_props() {
                return;
            }
            let bg_items: Vec<(PropsCopy, *mut c_void, *mut c_void)> = UI_STATE.with(|cell| {
                let Ok(state) = cell.try_borrow() else {
                    return Vec::new();
                };
                let Some(ref props_ref) = state.props else {
                    return Vec::new();
                };
                let props = props_ref.copy_ptrs();
                let vth = props_ref.vth_statics;
                state
                    .targets
                    .values()
                    .filter(|t| t.kind == TargetKind::BgFill && !t.do_iface.is_null())
                    .map(|t| {
                        com_add_ref(t.do_iface);
                        (props, vth, t.do_iface)
                    })
                    .collect()
            });
            for (props, vth, do_iface) in bg_items {
                let (bg_p, rg) = find_root_grid_for_bg_fill(vth, do_iface);
                if !rg.is_null() {
                    let _g = ModifyingGuard::enter();
                    apply_dock_hover_mag_on_ui_thread(vth, rg, &props, &cfg, cur);
                    com_release(rg);
                }
                if !bg_p.is_null() {
                    com_release(bg_p);
                }
                com_release(do_iface);
            }
            let _ = ctx_c;
        });
    }
}

fn tweaks_has_xaml_effect(t: TapTweaks) -> bool {
    t.tray_hide_flags != 0
        || t.tray_icon_spacing != 0
        || t.overflow_grid_cols != 0
        || t.icon_scale_pct != 100
}

unsafe fn apply_tray_tweaks_on_ui_thread(
    vth_statics: *mut c_void,
    root_grid: *mut c_void,
    props: &PropsCopy,
    cfg: &TapConfigSnapshot,
    active: bool,
    was_tweaked: &mut bool,
) {
    if vth_statics.is_null() || root_grid.is_null() {
        return;
    }
    let tweaks = cfg.tweaks();
    let has_effect = active && tweaks_has_xaml_effect(tweaks);
    if !has_effect && !*was_tweaked {
        // Default settings: touch ZERO XAML properties.
        return;
    }
    let restore_only = !has_effect;
    let hide_flags = if has_effect { tweaks.tray_hide_flags } else { 0 };
    let spacing = if has_effect { tweaks.tray_icon_spacing } else { 0 };
    let cols = if has_effect { tweaks.overflow_grid_cols } else { 0 };
    let icon_sc = if has_effect { tweaks.icon_scale_pct } else { 100 };

    let mut stack: Vec<(*mut c_void, u8)> = vec![(root_grid, 0)];
    let mut visited = 0u32;
    while let Some((elem, depth)) = stack.pop() {
        visited += 1;
        if visited > 260 || depth > 11 {
            if elem != root_grid {
                com_release(elem);
            }
            continue;
        }
        let name = fe_get_name(elem);
        let cls = insp_get_class_name(elem);

        // #109.5 Tray visibility toggles (restore via do_clear_value when unhidden/disabled).
        let mut hide_bit: Option<bool> = None;
        if name.eq_ignore_ascii_case("ShowDesktopStack") {
            hide_bit = Some((hide_flags & 1) != 0);
        } else if name.eq_ignore_ascii_case("NotificationCenterButton")
            || cls.ends_with("NotificationCenterButton")
        {
            hide_bit = Some((hide_flags & 2) != 0);
        } else if name.eq_ignore_ascii_case("DateTimeIconContent")
            || name.eq_ignore_ascii_case("ClockButton")
        {
            hide_bit = Some((hide_flags & 4) != 0);
        } else if (name.starts_with("Language") && name.contains("IconContent"))
            || name.eq_ignore_ascii_case("InputIndicatorButton")
        {
            hide_bit = Some((hide_flags & 8) != 0);
        } else if name.eq_ignore_ascii_case("ChevronIconView")
            || name.eq_ignore_ascii_case("OverflowButton")
        {
            hide_bit = Some((hide_flags & 16) != 0);
        }
        if let Some(collapse) = hide_bit {
            if !props.ui_visibility.is_null() {
                if collapse && !props.collapsed_box.is_null() {
                    let _ = do_set_value(elem, props.ui_visibility, props.collapsed_box);
                } else if *was_tweaked {
                    let _ = do_clear_value(elem, props.ui_visibility);
                }
            }
        }

        // #109.6 Tray icon spacing.
        if (cls.ends_with("NotifyIconView") || cls.ends_with("OmniButton"))
            && !props.fe_margin.is_null()
            && !props.border_thickness.is_null()
        {
            if spacing > 0 {
                let half = spacing / 2;
                set_boxed_thickness_dp(
                    elem,
                    props.fe_margin,
                    props.border_thickness,
                    half,
                    0,
                    half,
                    0,
                );
            } else if *was_tweaked {
                let _ = do_clear_value(elem, props.fe_margin);
            }
        }

        // #109.6 Overflow grid column width cap.
        if name.contains("Overflow")
            && cls.ends_with("ItemsRepeater")
            && !props.fe_max_width.is_null()
        {
            if cols > 0 {
                let b = boxed_double(f64::from(cols) * 40.0);
                if !b.is_null() {
                    let _ = do_set_value(elem, props.fe_max_width, b);
                    com_release(b);
                }
            } else if *was_tweaked {
                let _ = do_clear_value(elem, props.fe_max_width);
            }
        }

        // #109.3 Independent Icon Scale on the taskbar.
        if (cls.ends_with("TaskListButton") || cls.ends_with("LaunchListButton"))
            && !props.ui_render_transform.is_null()
        {
            if icon_sc != 100 {
                let s = (f64::from(icon_sc) / 100.0).clamp(0.75, 1.40);
                let xaml = format!(
                    "<ScaleTransform xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" ScaleX=\"{s:.2}\" ScaleY=\"{s:.2}\"/>"
                );
                if let Some(xf) = xaml_reader_load(&xaml) {
                    let _ = do_set_value(elem, props.ui_render_transform, xf);
                    com_release(xf);
                }
            } else if *was_tweaked {
                let _ = do_clear_value(elem, props.ui_render_transform);
            }
        }

        let n = vth_get_children_count(vth_statics, elem);
        for i in (0..n.min(48)).rev() {
            let child = vth_get_child(vth_statics, elem, i);
            if !child.is_null() {
                stack.push((child, depth + 1));
            }
        }
        if elem != root_grid {
            com_release(elem);
        }
    }
    *was_tweaked = !restore_only;
}

/// #109.2 Hover-only Gaussian/cosine dock magnification (runs strictly when pointer is over taskbar).
unsafe fn apply_dock_hover_mag_on_ui_thread(
    vth_statics: *mut c_void,
    root_grid: *mut c_void,
    props: &PropsCopy,
    cfg: &TapConfigSnapshot,
    cursor_bar_dip: Option<(f64, f64)>,
) {
    if vth_statics.is_null() || root_grid.is_null() || props.ui_render_transform.is_null() {
        return;
    }
    let tweaks = cfg.tweaks();
    let max_s = (f64::from(tweaks.dock_max_scale_pct.clamp(110, 155)) / 100.0).clamp(1.0, 1.55);
    let base_s = (f64::from(tweaks.icon_scale_pct) / 100.0).clamp(0.75, 1.40);
    let mut stack: Vec<(*mut c_void, u8)> = vec![(root_grid, 0)];
    let mut visited = 0u32;
    while let Some((elem, depth)) = stack.pop() {
        visited += 1;
        if visited > 220 || depth > 9 {
            if elem != root_grid {
                com_release(elem);
            }
            continue;
        }
        let cls = insp_get_class_name(elem);
        if cls.ends_with("TaskListButton") || cls.ends_with("LaunchListButton") {
            let scale = if let Some((cx, _cy)) = cursor_bar_dip {
                if let Some((ox, _oy)) = ui_origin_in_visual(elem, root_grid) {
                    let (w, _) = fe_get_actual_size(elem);
                    let dist = ((ox + w * 0.5) - cx).abs();
                    let radius = 110.0;
                    if dist < radius {
                        let t = (dist / radius) * std::f64::consts::FRAC_PI_2;
                        let boost = t.cos().powi(2);
                        base_s * (1.0 + (max_s - 1.0) * boost)
                    } else {
                        base_s
                    }
                } else {
                    base_s
                }
            } else {
                base_s
            };
            let xaml = format!(
                "<CompositeTransform xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" ScaleX=\"{scale:.3}\" ScaleY=\"{scale:.3}\"/>"
            );
            if let Some(xf) = xaml_reader_load(&xaml) {
                let _ = do_set_value(elem, props.ui_render_transform, xf);
                com_release(xf);
            }
        }
        let n = vth_get_children_count(vth_statics, elem);
        for i in 0..n.min(48) {
            let child = vth_get_child(vth_statics, elem, i);
            if !child.is_null() {
                stack.push((child, depth + 1));
            }
        }
        if elem != root_grid {
            com_release(elem);
        }
    }
}
const WM_DISPLAYCHANGE: u32 = 0x007E;
const WM_NCDESTROY: u32 = 0x0082;
const WM_NCACTIVATE: u32 = 0x0086;
const WM_POWERBROADCAST: u32 = 0x0218;
const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
const WM_DPICHANGED: u32 = 0x02E0;
const WM_THEMECHANGED: u32 = 0x031A;
const WM_DWMCOMPOSITIONCHANGED: u32 = 0x031E;
const WM_DWMCOLORIZATIONCOLORCHANGED: u32 = 0x0320;

const LEGACY_TASKBAR_CHILD_CLASSES: &[&str] = &[
    "ReBarWindow32",
    "MSTaskSwWClass",
    "TrayNotifyWnd",
    "TrayDummySearchControl",
    "WorkerW",
];

#[cfg(test)]
pub(crate) fn is_legacy_taskbar_child_class(class_name: &str) -> bool {
    LEGACY_TASKBAR_CHILD_CLASSES
        .iter()
        .any(|c| c.eq_ignore_ascii_case(class_name))
}

type SubclassProc =
    unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM, usize, usize) -> LRESULT;
type SetWindowSubclassFn = unsafe extern "system" fn(HWND, Option<SubclassProc>, usize, usize) -> i32;
type DefSubclassProcFn = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;
type RemoveWindowSubclassFn = unsafe extern "system" fn(HWND, Option<SubclassProc>, usize) -> i32;

struct ComctlSubclassFns {
    set_subclass: SetWindowSubclassFn,
    def_subclass: DefSubclassProcFn,
    remove_subclass: RemoveWindowSubclassFn,
}

fn comctl_subclass_fns() -> Option<&'static ComctlSubclassFns> {
    static FNS: OnceLock<Option<ComctlSubclassFns>> = OnceLock::new();
    FNS.get_or_init(|| unsafe {
        let mod_w = wide_z("comctl32.dll");
        let comctl = GetModuleHandleW(PCWSTR(mod_w.as_ptr()))
            .or_else(|_| LoadLibraryW(PCWSTR(mod_w.as_ptr())))
            .ok()?;
        let set_p = GetProcAddress(comctl, PCSTR(c"SetWindowSubclass".as_ptr().cast()))?;
        let def_p = GetProcAddress(comctl, PCSTR(c"DefSubclassProc".as_ptr().cast()))?;
        let rem_p = GetProcAddress(comctl, PCSTR(c"RemoveWindowSubclass".as_ptr().cast()))?;
        Some(ComctlSubclassFns {
            set_subclass: std::mem::transmute::<usize, SetWindowSubclassFn>(set_p as usize),
            def_subclass: std::mem::transmute::<usize, DefSubclassProcFn>(def_p as usize),
            remove_subclass: std::mem::transmute::<usize, RemoveWindowSubclassFn>(rem_p as usize),
        })
    })
    .as_ref()
}

unsafe extern "system" fn tray_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid_subclass: usize,
    _ref_data: usize,
) -> LRESULT {
    let res = if let Some(fns) = comctl_subclass_fns() {
        (fns.def_subclass)(hwnd, msg, wparam, lparam)
    } else {
        LRESULT(0)
    };
    if msg == WM_WINDOWPOSCHANGING && lparam.0 != 0 && !GLOBAL_SHUTDOWN.load(Ordering::Acquire) {
        let ctx_snap = active_context()
            .lock()
            .ok()
            .and_then(|g| g.as_ref().cloned());
        if let Some(ref c) = ctx_snap {
            let cfg = c.snapshot();
            if cfg.enabled && !cfg.shutdown && !cfg.paused_for_fullscreen {
                let wp = &mut *(lparam.0 as *mut TapWindowPos);
                let hiding = (wp.flags & 0x0080) != 0;
                let showing = (wp.flags & 0x0040) != 0;
                if !hiding && (IsWindowVisible(hwnd).as_bool() || showing) {
                    if let Some((rx, ry, rw, rh)) = compute_forced_taskbar_rect(hwnd, cfg.tweaks()) {
                        let mut cur = RECT::default();
                        let got_cur =
                            windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut cur)
                                .is_ok();
                        let need_pos = !got_cur
                            || cur.left != rx
                            || cur.top != ry
                            || ((wp.flags & SWP_NOMOVE.0) == 0 && (wp.x != rx || wp.y != ry));
                        let need_size = !got_cur
                            || (cur.right - cur.left) != rw
                            || (cur.bottom - cur.top) != rh
                            || ((wp.flags & SWP_NOSIZE.0) == 0 && (wp.cx != rw || wp.cy != rh));
                        if need_pos {
                            wp.x = rx;
                            wp.y = ry;
                            wp.flags &= !SWP_NOMOVE.0;
                        }
                        if need_size {
                            wp.cx = rw;
                            wp.cy = rh;
                            wp.flags &= !SWP_NOSIZE.0;
                        }
                    }
                }
            }
        }
    }
    if msg == WM_NCDESTROY {
        if let Some(fns) = comctl_subclass_fns() {
            let _ = (fns.remove_subclass)(hwnd, Some(tray_subclass_proc), uid_subclass);
        }
        UI_STATE.with(|cell| {
            if let Ok(mut state) = cell.try_borrow_mut() {
                state.subclassed_hwnds.remove(&(hwnd.0 as isize));
            }
        });
        return res;
    }
    if matches!(
        msg,
        windows::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE
            | windows::Win32::UI::WindowsAndMessaging::WM_NCHITTEST
    ) && !GLOBAL_SHUTDOWN.load(Ordering::Acquire) {
        static LAST_DOCK_WAKE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let now_ms = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        let prev = LAST_DOCK_WAKE_MS.load(Ordering::Relaxed);
        if now_ms.saturating_sub(prev) >= 45
            && LAST_DOCK_WAKE_MS
                .compare_exchange(prev, now_ms, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
        {
            if let Some(ctx) = active_context().lock().ok().and_then(|g| g.as_ref().cloned()) {
                let cfg = ctx.snapshot();
                if !ctx.shutdown.load(Ordering::Acquire)
                    && cfg.enabled
                    && !cfg.shutdown
                    && !cfg.paused_for_fullscreen
                    && cfg.tweaks().dock_animation
                {
                    let ev = ctx.geom_wake_ptr.load(Ordering::Acquire);
                    if ev != 0 {
                        let _ = SetEvent(HANDLE(ev as *mut c_void));
                    }
                }
            }
        }
    }
    if matches!(
        msg,
        WM_SIZE
            | WM_ACTIVATE
            | WM_SHOWWINDOW
            | WM_SETTINGCHANGE
            | WM_ACTIVATEAPP
            | WM_WINDOWPOSCHANGED
            | WM_DISPLAYCHANGE
            | WM_NCACTIVATE
            | WM_POWERBROADCAST
            | WM_WTSSESSION_CHANGE
            | WM_DPICHANGED
            | WM_THEMECHANGED
            | WM_DWMCOMPOSITIONCHANGED
            | WM_DWMCOLORIZATIONCOLORCHANGED
    ) && !IN_SWCA_SUBCLASS.with(|g| g.get())
        && !GLOBAL_SHUTDOWN.load(Ordering::Acquire)
    {
        let ctx_snap = active_context()
            .lock()
            .ok()
            .and_then(|g| g.as_ref().cloned());
        let should_enforce = ctx_snap.as_ref().is_some_and(|c| {
            let sd = c.shutdown.load(Ordering::Acquire);
            let cfg = c.snapshot();
            !sd && cfg.enabled && !cfg.shutdown && !cfg.paused_for_fullscreen
        });
        if should_enforce && IsWindowVisible(hwnd).as_bool() {
            if msg == WM_WINDOWPOSCHANGED {
                let tw_opt = ctx_snap.as_ref().map(|c| c.snapshot());
                if let Some(cfg_now) = tw_opt {
                    let tw = cfg_now.tweaks();
                    if tw.height_px != 0 {
                        let mut rc = RECT::default();
                        if GetClientRect(hwnd, &mut rc).is_ok() {
                            let cw = (rc.right - rc.left).max(1);
                            let ch = (rc.bottom - rc.top).max(1);
                            let bridge_cls = wide_z("Windows.UI.Composition.DesktopWindowContentBridge");
                            if let Ok(br) = FindWindowExW(Some(hwnd), None, PCWSTR(bridge_cls.as_ptr()), None) {
                                if !br.0.is_null() {
                                    let mut brc = RECT::default();
                                    let needs_resize = GetClientRect(br, &mut brc).is_err()
                                        || (brc.right - brc.left) != cw
                                        || (brc.bottom - brc.top) != ch;
                                    if needs_resize {
                                        let _ = SetWindowPos(br, None, 0, 0, cw, ch, SWP_NOZORDER | SWP_NOACTIVATE);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if matches!(msg, WM_SIZE | WM_DISPLAYCHANGE | WM_THEMECHANGED) {
                ensure_tray_subclasses_on_ui_thread();
            }
            if matches!(
                msg,
                WM_SIZE
                    | WM_DISPLAYCHANGE
                    | WM_DPICHANGED
                    | WM_THEMECHANGED
                    | WM_DWMCOMPOSITIONCHANGED
                    | WM_POWERBROADCAST
                    | WM_WTSSESSION_CHANGE
            ) {
                invalidate_legacy_taskbar_children_on_ui_thread();
            }
            if matches!(msg, WM_SIZE | WM_DPICHANGED | WM_DISPLAYCHANGE) {
                if let Some(ref ctx) = ctx_snap {
                    if matches!(
                        resolve_effective_mode(ctx.snapshot().mode),
                        TAP_MODE_ISLANDS
                            | TAP_MODE_SHELF
                            | TAP_MODE_DOCK
                            | TAP_MODE_NOTCH
                            | TAP_MODE_TILES
                    ) {
                        ctx.request_island_geom_refresh();
                    }
                }
            }
            if let Some(swca) = swca_fn() {
                struct SwcaGuard;
                impl SwcaGuard {
                    fn enter() -> Self {
                        IN_SWCA_SUBCLASS.with(|g| g.set(true));
                        Self
                    }
                }
                impl Drop for SwcaGuard {
                    fn drop(&mut self) {
                        IN_SWCA_SUBCLASS.with(|g| g.set(false));
                    }
                }
                let _guard = SwcaGuard::enter();
                set_taskbar_hwnd_swca(hwnd, swca, true);
            }
            if matches!(
                msg,
                WM_ACTIVATE | WM_ACTIVATEAPP | WM_SHOWWINDOW | WM_THEMECHANGED
            ) && SWCA_REPIN_PENDING
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                if let Some(ctx) = ctx_snap {
                    let hwnd_raw = hwnd.0 as isize;
                    let tid = GetCurrentThreadId();
                    let ctx_c = Arc::clone(&ctx);
                    if !ctx.enqueue_on_tid(tid, false, move || {
                        SWCA_REPIN_PENDING.store(false, Ordering::Release);
                        if GLOBAL_SHUTDOWN.load(Ordering::Acquire)
                            || ctx_c.shutdown.load(Ordering::Acquire)
                        {
                            return;
                        }
                        let cfg = ctx_c.snapshot();
                        let h = HWND(hwnd_raw as *mut c_void);
                        if cfg.enabled
                            && !cfg.shutdown
                            && !cfg.paused_for_fullscreen
                            && windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(h)).as_bool()
                            && IsWindowVisible(h).as_bool()
                        {
                            if let Some(swca) = swca_fn() {
                                set_taskbar_hwnd_swca(h, swca, true);
                            }
                        }
                    }) {
                        SWCA_REPIN_PENDING.store(false, Ordering::Release);
                    }
                } else {
                    SWCA_REPIN_PENDING.store(false, Ordering::Release);
                }
            }
        }
    }
    res
}

fn collect_taskbar_hwnds() -> Vec<HWND> {
    let mut hwnds = Vec::new();
    let primary_cls = wide_z("Shell_TrayWnd");
    if let Ok(primary) = unsafe { FindWindowW(PCWSTR(primary_cls.as_ptr()), None) } {
        if !primary.0.is_null() {
            hwnds.push(primary);
        }
    }
    let sec_cls = wide_z("Shell_SecondaryTrayWnd");
    let mut after = HWND::default();
    for _ in 0..32 {
        let sec = match unsafe { FindWindowExW(None, Some(after), PCWSTR(sec_cls.as_ptr()), None) } {
            Ok(h) => h,
            Err(_) => break,
        };
        if sec.0.is_null() {
            break;
        }
        hwnds.push(sec);
        after = sec;
    }
    hwnds
}

unsafe extern "system" fn legacy_child_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid_subclass: usize,
    _ref_data: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        if let Some(fns) = comctl_subclass_fns() {
            let _ = (fns.remove_subclass)(hwnd, Some(legacy_child_subclass_proc), uid_subclass);
        }
        UI_STATE.with(|cell| {
            if let Ok(mut state) = cell.try_borrow_mut() {
                state.subclassed_legacy_hwnds.remove(&(hwnd.0 as isize));
            }
        });
        return if let Some(fns) = comctl_subclass_fns() {
            (fns.def_subclass)(hwnd, msg, wparam, lparam)
        } else {
            LRESULT(0)
        };
    }
    if msg == WM_ERASEBKGND || msg == WM_PAINT {
        let should_enforce = !GLOBAL_SHUTDOWN.load(Ordering::Acquire)
            && active_context()
                .lock()
                .ok()
                .and_then(|g| g.as_ref().cloned())
                .is_some_and(|c| {
                    let sd = c.shutdown.load(Ordering::Acquire);
                    let cfg = c.snapshot();
                    !sd && cfg.enabled
                        && !cfg.shutdown
                        && !cfg.paused_for_fullscreen
                        && c.styled_bars.load(Ordering::Acquire) > 0
                });
        if should_enforce {
            if !IN_SWCA_SUBCLASS.with(|g| g.get()) {
                let root = GetAncestor(hwnd, GA_ROOT);
                if !root.0.is_null() && root != hwnd {
                    if let Some(swca) = swca_fn() {
                        struct SwcaGuard;
                        impl SwcaGuard {
                            fn enter() -> Self {
                                IN_SWCA_SUBCLASS.with(|g| g.set(true));
                                Self
                            }
                        }
                        impl Drop for SwcaGuard {
                            fn drop(&mut self) {
                                IN_SWCA_SUBCLASS.with(|g| g.set(false));
                            }
                        }
                        let _g = SwcaGuard::enter();
                        set_taskbar_hwnd_swca(root, swca, true);
                    }
                }
            }
            if msg == WM_ERASEBKGND {
                let hdc = HDC(wparam.0 as *mut c_void);
                let mut rc = RECT::default();
                if !hdc.0.is_null() && GetClientRect(hwnd, &mut rc).is_ok() {
                    let _ = PatBlt(
                        hdc,
                        rc.left,
                        rc.top,
                        rc.right - rc.left,
                        rc.bottom - rc.top,
                        BLACKNESS,
                    );
                }
                return LRESULT(1);
            }
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.0.is_null() {
                let _ = PatBlt(
                    hdc,
                    ps.rcPaint.left,
                    ps.rcPaint.top,
                    ps.rcPaint.right - ps.rcPaint.left,
                    ps.rcPaint.bottom - ps.rcPaint.top,
                    BLACKNESS,
                );
            }
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
    }
    if let Some(fns) = comctl_subclass_fns() {
        (fns.def_subclass)(hwnd, msg, wparam, lparam)
    } else {
        LRESULT(0)
    }
}

fn collect_legacy_taskbar_children(tray_hwnd: HWND) -> Vec<HWND> {
    let mut out = Vec::new();
    let mut rebars = Vec::new();
    for &cls in LEGACY_TASKBAR_CHILD_CLASSES {
        let cls_w = wide_z(cls);
        let mut after = HWND::default();
        for _ in 0..8 {
            let child =
                match unsafe { FindWindowExW(Some(tray_hwnd), Some(after), PCWSTR(cls_w.as_ptr()), None) }
                {
                    Ok(h) => h,
                    Err(_) => break,
                };
            if child.0.is_null() {
                break;
            }
            if cls.eq_ignore_ascii_case("ReBarWindow32") {
                rebars.push(child);
            }
            out.push(child);
            after = child;
        }
    }
    let mstask_w = wide_z("MSTaskSwWClass");
    for rebar in rebars {
        let mut after = HWND::default();
        for _ in 0..4 {
            let child =
                match unsafe { FindWindowExW(Some(rebar), Some(after), PCWSTR(mstask_w.as_ptr()), None) }
                {
                    Ok(h) => h,
                    Err(_) => break,
                };
            if child.0.is_null() {
                break;
            }
            out.push(child);
            after = child;
        }
    }
    out
}

unsafe fn invalidate_legacy_taskbar_children_on_ui_thread() {
    let hwnds: Vec<isize> = UI_STATE.with(|cell| {
        cell.try_borrow()
            .map(|s| s.subclassed_legacy_hwnds.iter().copied().collect())
            .unwrap_or_default()
    });
    for raw in hwnds {
        let hwnd = HWND(raw as *mut c_void);
        if windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(hwnd)).as_bool() {
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
    }
}

unsafe extern "system" fn bridge_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid_subclass: usize,
    _ref_data: usize,
) -> LRESULT {
    let res = if let Some(fns) = comctl_subclass_fns() {
        (fns.def_subclass)(hwnd, msg, wparam, lparam)
    } else {
        LRESULT(0)
    };
    if msg == WM_WINDOWPOSCHANGING && lparam.0 != 0 && !GLOBAL_SHUTDOWN.load(Ordering::Acquire) {
        let ctx_snap = active_context()
            .lock()
            .ok()
            .and_then(|g| g.as_ref().cloned());
        if let Some(ref c) = ctx_snap {
            let cfg = c.snapshot();
            if cfg.enabled && !cfg.shutdown && !cfg.paused_for_fullscreen {
                let wp = &mut *(lparam.0 as *mut TapWindowPos);
                let hiding = (wp.flags & 0x0080) != 0;
                if !hiding {
                    if let Ok(parent) = windows::Win32::UI::WindowsAndMessaging::GetParent(hwnd) {
                        if !parent.0.is_null() {
                            let mut prc = RECT::default();
                            if GetClientRect(parent, &mut prc).is_ok() {
                                let pw = (prc.right - prc.left).max(1);
                                let ph = (prc.bottom - prc.top).max(1);
                                let desired = if cfg.tweaks().height_px != 0 {
                                    Some((0, 0, pw, ph))
                                } else {
                                    None
                                };
                                if let Some((rx, ry, rw, rh)) = desired {
                                    let mut brc = RECT::default();
                                    let got_brc = GetClientRect(hwnd, &mut brc).is_ok();
                                    let need_pos = (wp.flags & SWP_NOMOVE.0) == 0
                                        && (wp.x != rx || wp.y != ry);
                                    let need_size = !got_brc
                                        || (brc.right - brc.left) != rw
                                        || (brc.bottom - brc.top) != rh
                                        || ((wp.flags & SWP_NOSIZE.0) == 0
                                            && (wp.cx != rw || wp.cy != rh));
                                    if need_pos {
                                        wp.x = rx;
                                        wp.y = ry;
                                        wp.flags &= !SWP_NOMOVE.0;
                                    }
                                    if need_size {
                                        wp.cx = rw;
                                        wp.cy = rh;
                                        wp.flags &= !SWP_NOSIZE.0;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if msg == WM_NCDESTROY {
        if let Some(fns) = comctl_subclass_fns() {
            let _ = (fns.remove_subclass)(hwnd, Some(bridge_subclass_proc), uid_subclass);
        }
        UI_STATE.with(|cell| {
            if let Ok(mut state) = cell.try_borrow_mut() {
                state.subclassed_bridge_hwnds.remove(&(hwnd.0 as isize));
            }
        });
    }
    res
}

unsafe fn ensure_tray_subclasses_on_ui_thread() {
    let Some(fns) = comctl_subclass_fns() else {
        return;
    };
    let cur_tid = GetCurrentThreadId();
    let bridge_cls = wide_z("Windows.UI.Composition.DesktopWindowContentBridge");
    for hwnd in collect_taskbar_hwnds() {
        let hwnd_tid = GetWindowThreadProcessId(hwnd, None);
        if hwnd_tid != cur_tid {
            continue;
        }
        let key = hwnd.0 as isize;
        let already = UI_STATE.with(|cell| {
            cell.try_borrow()
                .map(|s| s.subclassed_hwnds.contains(&key))
                .unwrap_or(false)
        });
        if !already && (fns.set_subclass)(hwnd, Some(tray_subclass_proc), SUBCLASS_ID, 0) != 0 {
            UI_STATE.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    state.subclassed_hwnds.insert(key);
                }
            });
            diag_log(&format!("Subclassed taskbar hwnd=0x{:X} tid={cur_tid}", key));
        }
        if let Ok(br) = FindWindowExW(Some(hwnd), None, PCWSTR(bridge_cls.as_ptr()), None) {
            if !br.0.is_null() && GetWindowThreadProcessId(br, None) == cur_tid {
                let bkey = br.0 as isize;
                let balready = UI_STATE.with(|cell| {
                    cell.try_borrow()
                        .map(|s| s.subclassed_bridge_hwnds.contains(&bkey))
                        .unwrap_or(false)
                });
                if !balready
                    && (fns.set_subclass)(br, Some(bridge_subclass_proc), BRIDGE_SUBCLASS_ID, 0) != 0
                {
                    UI_STATE.with(|cell| {
                        if let Ok(mut state) = cell.try_borrow_mut() {
                            state.subclassed_bridge_hwnds.insert(bkey);
                        }
                    });
                }
            }
        }
        for child in collect_legacy_taskbar_children(hwnd) {
            if GetWindowThreadProcessId(child, None) != cur_tid {
                continue;
            }
            let ckey = child.0 as isize;
            let calready = UI_STATE.with(|cell| {
                cell.try_borrow()
                    .map(|s| s.subclassed_legacy_hwnds.contains(&ckey))
                    .unwrap_or(false)
            });
            if !calready
                && (fns.set_subclass)(
                    child,
                    Some(legacy_child_subclass_proc),
                    LEGACY_CHILD_SUBCLASS_ID,
                    0,
                ) != 0
            {
                UI_STATE.with(|cell| {
                    if let Ok(mut state) = cell.try_borrow_mut() {
                        state.subclassed_legacy_hwnds.insert(ckey);
                    }
                });
                let _ = InvalidateRect(Some(child), None, true);
            }
        }
    }
}

unsafe fn remove_tray_subclasses_on_ui_thread() {
    let Some(fns) = comctl_subclass_fns() else {
        return;
    };
    let (hwnds, legacy_hwnds, bridge_hwnds): (Vec<isize>, Vec<isize>, Vec<isize>) = UI_STATE.with(|cell| {
        cell.try_borrow_mut()
            .map(|mut s| {
                (
                    s.subclassed_hwnds.drain().collect(),
                    s.subclassed_legacy_hwnds.drain().collect(),
                    s.subclassed_bridge_hwnds.drain().collect(),
                )
            })
            .unwrap_or_default()
    });
    for raw in bridge_hwnds {
        let hwnd = HWND(raw as *mut c_void);
        if windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(hwnd)).as_bool() {
            let _ = (fns.remove_subclass)(hwnd, Some(bridge_subclass_proc), BRIDGE_SUBCLASS_ID);
        }
    }
    for raw in legacy_hwnds {
        let hwnd = HWND(raw as *mut c_void);
        if windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(hwnd)).as_bool() {
            let _ =
                (fns.remove_subclass)(hwnd, Some(legacy_child_subclass_proc), LEGACY_CHILD_SUBCLASS_ID);
            let _ = RedrawWindow(
                Some(hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME,
            );
        }
    }
    for raw in hwnds {
        let hwnd = HWND(raw as *mut c_void);
        if windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(hwnd)).as_bool() {
            let _ = (fns.remove_subclass)(hwnd, Some(tray_subclass_proc), SUBCLASS_ID);
            let _ = RedrawWindow(
                Some(hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME,
            );
        }
    }
}

unsafe fn set_all_taskbars_swca(transparent: bool) {
    let Some(swca) = swca_fn() else {
        return;
    };
    for hwnd in collect_taskbar_hwnds() {
        set_taskbar_hwnd_swca(hwnd, swca, transparent);
    }
}

pub(crate) struct HandleGuard(pub(crate) HANDLE);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

pub(crate) struct MappingViewGuard(pub(crate) MEMORY_MAPPED_VIEW_ADDRESS);
impl Drop for MappingViewGuard {
    fn drop(&mut self) {
        if !self.0.Value.is_null() {
            unsafe {
                let _ = UnmapViewOfFile(self.0);
            }
        }
    }
}

pub(crate) unsafe fn is_runtime_pid_alive(rt_pid: u32) -> bool {
    if rt_pid == 0 {
        return false;
    }
    match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, rt_pid) {
        Ok(proc_h) => {
            let _g = HandleGuard(proc_h);
            let mut exit_code = 0u32;
            GetExitCodeProcess(proc_h, &mut exit_code).is_ok() && exit_code == 259
        }
        Err(err) => {
            let code = err.code().0 as u32;
            if code == 0x8007_0057 {
                // ERROR_INVALID_PARAMETER => process definitively gone.
                return false;
            }
            if code == 0x8007_0005 {
                // ERROR_ACCESS_DENIED (elevated runtime): check top-level controller window class.
                let cls_w = wide_z("QuietWallRuntimeController");
                let mut after = HWND::default();
                for _ in 0..16 {
                    let Ok(hwnd) =
                        FindWindowExW(None, Some(after), PCWSTR(cls_w.as_ptr()), None)
                    else {
                        break;
                    };
                    if hwnd.0.is_null() {
                        break;
                    }
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    if pid == rt_pid {
                        return true;
                    }
                    after = hwnd;
                }
                return false;
            }
            true
        }
    }
}

pub(crate) fn parse_init_data(raw: &str) -> Option<(String, String)> {
    let mut parts = raw.split('|');
    let map = parts.next()?.trim();
    let ev = parts.next()?.trim();
    if map.is_empty() || ev.is_empty() {
        return None;
    }
    Some((map.to_string(), ev.to_string()))
}

unsafe fn dispatch_apply_to_all_ui_threads_sync(ctx: &Arc<TapContext>, wait_ms: u32) {
    let tids = ctx.ui_thread_ids();
    let mut wait_events = Vec::new();
    for tid in tids {
        if let Some(done_ev) = SyncEvent::new() {
            let done_cb = Arc::clone(&done_ev);
            let ctx_c = Arc::clone(ctx);
            if ctx.enqueue_on_tid(tid, true, move || {
                if !ctx_c.shutdown.load(Ordering::Acquire) {
                    let cfg = ctx_c.snapshot();
                    apply_all_on_ui_thread(&ctx_c, &cfg);
                }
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

unsafe fn dispatch_refresh_island_geometry_sync(ctx: &Arc<TapContext>, wait_ms: u32) -> (u64, bool) {
    let tids = ctx.ui_thread_ids();
    let agg = Arc::new((std::sync::atomic::AtomicU64::new(0), AtomicBool::new(false)));
    let mut wait_events = Vec::new();
    for tid in tids {
        if let Some(done_ev) = SyncEvent::new() {
            let done_cb = Arc::clone(&done_ev);
            let ctx_c = Arc::clone(ctx);
            let agg_c = Arc::clone(&agg);
            if ctx.enqueue_on_tid(tid, true, move || {
                if !ctx_c.shutdown.load(Ordering::Acquire) {
                    let (sig, fading) = refresh_island_geometry_on_ui_thread(&ctx_c, true);
                    agg_c.0.fetch_xor(sig, Ordering::AcqRel);
                    if fading {
                        agg_c.1.store(true, Ordering::Release);
                    }
                }
                done_cb.signal();
            }) {
                wait_events.push(done_ev);
            }
        }
    }
    for ev in wait_events {
        ev.wait(wait_ms);
    }
    (agg.0.load(Ordering::Acquire), agg.1.load(Ordering::Acquire))
}

/// Reference-counted Win32 event handle so queued UI-thread closures never call
/// `SetEvent` on a handle closed after `WaitForSingleObject` times out.
pub(crate) struct SyncEvent(isize);

unsafe impl Send for SyncEvent {}
unsafe impl Sync for SyncEvent {}

impl SyncEvent {
    pub(crate) fn new() -> Option<Arc<Self>> {
        let ev = unsafe { CreateEventW(None, true, false, None) }.ok()?;
        if ev.0.is_null() {
            return None;
        }
        Some(Arc::new(Self(ev.0 as isize)))
    }

    pub(crate) fn signal(&self) {
        unsafe {
            let _ = SetEvent(HANDLE(self.0 as *mut c_void));
        }
    }

    pub(crate) fn wait(&self, wait_ms: u32) {
        unsafe {
            let _ = WaitForSingleObject(HANDLE(self.0 as *mut c_void), wait_ms);
        }
    }
}

impl Drop for SyncEvent {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(self.0 as *mut c_void));
            }
        }
    }
}

unsafe fn dispatch_restore_to_all_ui_threads_sync(ctx: &Arc<TapContext>, wait_ms: u32) {
    let tids = ctx.ui_thread_ids();
    let mut wait_events = Vec::new();
    for tid in tids {
        if let Some(done_ev) = SyncEvent::new() {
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

unsafe fn dispatch_cleanup_to_all_ui_threads(ctx: &Arc<TapContext>) {
    let tids = ctx.ui_thread_ids();
    let mut wait_events = Vec::new();
    for tid in tids {
        if let Some(done_ev) = SyncEvent::new() {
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
        ev.wait(1000);
    }
}

unsafe fn dispatch_walk_roots_sync(ctx: &Arc<TapContext>, wait_ms: u32) {
    let tids = ctx.ui_thread_ids();
    let mut wait_events = Vec::new();
    for tid in tids {
        if let Some(done_ev) = SyncEvent::new() {
            let done_cb = Arc::clone(&done_ev);
            let ctx_c = Arc::clone(ctx);
            if ctx.enqueue_on_tid(tid, true, move || {
                if !ctx_c.shutdown.load(Ordering::Acquire) {
                    walk_roots_for_taskbar_on_ui_thread(&ctx_c);
                }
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

fn run_tap_worker(vts_addr: usize, diag_addr: usize, init_data: String, my_gen: u32) {
    struct WorkerActiveGuard(&'static AtomicBool);
    impl Drop for WorkerActiveGuard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let mut acquired = false;
    for _ in 0..60 {
        if TASKBAR_GENERATION.load(Ordering::Acquire) != my_gen
            || GLOBAL_SHUTDOWN.load(Ordering::Acquire)
        {
            unsafe {
                com_release(diag_addr as *mut c_void);
                com_release(vts_addr as *mut c_void);
            }
            return;
        }
        if TASKBAR_WORKER_ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            acquired = true;
            break;
        }
        wake_active_worker();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if !acquired {
        diag_log(&format!(
            "Worker: timed out waiting for prior worker (gen={my_gen}); ignoring '{init_data}'"
        ));
        unsafe {
            com_release(diag_addr as *mut c_void);
            com_release(vts_addr as *mut c_void);
        }
        return;
    }
    let _active_guard = WorkerActiveGuard(&TASKBAR_WORKER_ACTIVE);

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
                diag_log("Worker: invalid init_data");
                com_release(diag);
                com_release(vts);
                return;
            };
            let map_w = wide_z(&map_name);
            let Ok(map_handle) =
                OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(map_w.as_ptr()))
            else {
                diag_log(&format!("Worker: OpenFileMappingW('{map_name}') failed"));
                com_release(diag);
                com_release(vts);
                return;
            };
            let _map_guard = HandleGuard(map_handle);
            let view = MapViewOfFile(map_handle, FILE_MAP_ALL_ACCESS, 0, 0, TAP_SHARED_SIZE);
            if view.Value.is_null() {
                diag_log("Worker: MapViewOfFile failed");
                com_release(diag);
                com_release(vts);
                return;
            }
            let _view_guard = MappingViewGuard(view);
            let shared = &*(view.Value as *const TapSharedState);
            if shared.magic != TAP_SHARED_MAGIC
                || shared.version.load(Ordering::Acquire) != TAP_SHARED_VERSION
            {
                diag_log("Worker: shared magic/version mismatch");
                com_release(diag);
                com_release(vts);
                return;
            }

            let ev_w = wide_z(&event_name);
            let Ok(config_event) = OpenEventW(
                SYNCHRONIZATION_SYNCHRONIZE | EVENT_MODIFY_STATE,
                false,
                PCWSTR(ev_w.as_ptr()),
            ) else {
                diag_log(&format!("Worker: OpenEventW('{event_name}') failed"));
                shared.last_hr.store(E_FAIL.0, Ordering::Release);
                com_release(diag);
                com_release(vts);
                return;
            };
            let _cfg_guard = HandleGuard(config_event);

            let Ok(shutdown_wake) = CreateEventW(None, false, false, None) else {
                shared.last_hr.store(E_FAIL.0, Ordering::Release);
                com_release(diag);
                com_release(vts);
                return;
            };
            let _wake_guard = HandleGuard(shutdown_wake);
            let Ok(geom_wake) = CreateEventW(None, false, false, None) else {
                shared.last_hr.store(E_FAIL.0, Ordering::Release);
                com_release(diag);
                com_release(vts);
                return;
            };
            let _geom_guard = HandleGuard(geom_wake);
            ACTIVE_WAKE_EVENT.store(shutdown_wake.0 as isize, Ordering::Release);

            let initial_cfg = TapConfigSnapshot::from_shared(shared);
            let registry = Arc::new(Mutex::new(TreeRegistry::default()));
            let ctx = Arc::new(TapContext {
                diag_ptr: diag as usize,
                shared_addr: AtomicUsize::new(view.Value as usize),
                geom_wake_ptr: AtomicIsize::new(geom_wake.0 as isize),
                island_geom_dirty: AtomicBool::new(false),
                island_settle_dirty: AtomicBool::new(false),
                config: Mutex::new(initial_cfg),
                registry: Arc::clone(&registry),
                dispatcher_queues: Mutex::new(HashMap::new()),
                core_dispatchers: Mutex::new(HashMap::new()),
                active_bg_fills: Mutex::new(HashSet::new()),
                styled_bars: AtomicU32::new(0),
                brush_mode_used: AtomicU32::new(0),
                last_hr: AtomicI32::new(0),
                shutdown: AtomicBool::new(false),
                smooth_tray_caps: Mutex::new(HashSet::new()),
            });
            *active_context().lock().unwrap() = Some(Arc::clone(&ctx));

            let callback = Box::into_raw(Box::new(VisualTreeCallback {
                vtbl: &CALLBACK_VTBL,
                refs: AtomicU32::new(1),
                registry,
                ctx: Arc::clone(&ctx),
            }));
            OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);

            let vtbl = &**(vts as *const *const IVisualTreeServiceVtbl);
            let advise_hr = (vtbl.advise_visual_tree_change)(vts, callback as *mut c_void);
            shared.diag_advise_hr.store(advise_hr.0, Ordering::Release);
            let vtc_calls = shared.vtc_calls.load(Ordering::Acquire);
            let frames = shared.vtc_frames.load(Ordering::Acquire);
            let bg_names = shared.vtc_bg_names.load(Ordering::Acquire);
            let styled_bars = shared.styled_bars.load(Ordering::Acquire);
            diag_log(&format!(
                "AdviseVisualTreeChange hr=0x{:08X} vtc_calls={vtc_calls} frames={frames} bg_names={bg_names} styled_bars={styled_bars}",
                advise_hr.0 as u32
            ));
            if advise_hr.is_err() {
                if advise_delivered_live_tree(advise_hr, vtc_calls, frames, bg_names, styled_bars) {
                    diag_log(&format!(
                        "AdviseVisualTreeChange returned 0x{:08X} after delivering live taskbar tree (vtc_calls={vtc_calls} frames={frames} bg_names={bg_names} styled_bars={styled_bars}); continuing attached",
                        advise_hr.0 as u32
                    ));
                    shared.last_hr.store(0, Ordering::Release);
                } else {
                    shared.last_hr.store(advise_hr.0, Ordering::Release);
                    ctx.shutdown.store(true, Ordering::Release);
                    let _ = (vtbl.unadvise_visual_tree_change)(vts, callback as *mut c_void);
                    dispatch_cleanup_to_all_ui_threads(&ctx);
                    ctx.shared_addr.store(0, Ordering::Release);
                    *active_context().lock().unwrap() = None;
                    ACTIVE_WAKE_EVENT.store(0, Ordering::Release);
                    cb_release(callback as *mut c_void);
                    com_release(diag);
                    com_release(vts);
                    return;
                }
            }
            shared.tap_attached.store(1, Ordering::Release);

            let mut current_rt_pid: u32 = 0;
            let mut runtime_proc: Option<HandleGuard> = None;
            let mut last_seq = 0u32;
            let mut follow_up_deadline: Option<std::time::Instant> = None;
            let mut settle_state = TileSettleState::idle();
            let mut dock_was_hovered = false;
            const ROOT_RETRY_DELAYS_MS: [u64; 3] = [400, 1000, 2000];
            let mut root_retry_idx: usize = 0;
            let mut next_root_retry_at: Option<std::time::Instant> =
                if ctx.styled_bars.load(Ordering::Acquire) == 0 {
                    Some(
                        std::time::Instant::now()
                            + std::time::Duration::from_millis(ROOT_RETRY_DELAYS_MS[0]),
                    )
                } else {
                    None
                };

            loop {
                if GLOBAL_SHUTDOWN.load(Ordering::Acquire)
                    || TASKBAR_GENERATION.load(Ordering::Acquire) != my_gen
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
                    diag_log(&format!(
                        "Watching runtime_pid={rt_pid} handle_ok={}",
                        runtime_proc.is_some()
                    ));
                }

                let mut snap = TapConfigSnapshot::from_shared(shared);
                if snap.shutdown {
                    break;
                }
                if snap.seq != last_seq {
                    // Coalesce any rapid burst into the newest config snapshot before applying.
                    snap = TapConfigSnapshot::from_shared(shared);
                    if snap.shutdown {
                        break;
                    }
                    last_seq = snap.seq;
                    ctx.set_config(snap);
                    dispatch_apply_to_all_ui_threads_sync(&ctx, 250);
                    if snap.enabled
                        && !snap.shutdown
                        && !snap.paused_for_fullscreen
                        && ctx.styled_bars.load(Ordering::Acquire) > 0
                    {
                        set_all_taskbars_swca(true);
                    } else if !snap.enabled || snap.paused_for_fullscreen {
                        set_all_taskbars_swca(false);
                    }
                    if snap.enabled && !snap.shutdown && !snap.paused_for_fullscreen {
                        follow_up_deadline =
                            Some(std::time::Instant::now() + std::time::Duration::from_millis(180));
                    } else {
                        follow_up_deadline = None;
                        ctx.island_geom_dirty.store(false, Ordering::Release);
                        ctx.island_settle_dirty.store(false, Ordering::Release);
                    }
                    shared.applied_seq.store(snap.seq, Ordering::Release);
                }

                if ctx.island_geom_dirty.swap(false, Ordering::AcqRel) {
                    ctx.island_settle_dirty.store(false, Ordering::Release);
                    let latest = ctx.snapshot();
                    if latest.enabled && !latest.shutdown && !latest.paused_for_fullscreen {
                        let (sig, fading) = dispatch_refresh_island_geometry_sync(&ctx, 180);
                        settle_state.arm();
                        if settle_state.record_tick(sig, fading) {
                            follow_up_deadline = Some(
                                std::time::Instant::now() + std::time::Duration::from_millis(16),
                            );
                        } else {
                            follow_up_deadline = None;
                        }
                    }
                } else if ctx.island_settle_dirty.swap(false, Ordering::AcqRel) {
                    let latest = ctx.snapshot();
                    if latest.enabled && !latest.shutdown && !latest.paused_for_fullscreen {
                        settle_state.arm();
                        follow_up_deadline = Some(
                            std::time::Instant::now() + std::time::Duration::from_millis(16),
                        );
                    }
                } else if let Some(due) = follow_up_deadline {
                    if std::time::Instant::now() >= due {
                        let latest = ctx.snapshot();
                        if latest.enabled && !latest.shutdown && !latest.paused_for_fullscreen {
                            let (sig, fading) = dispatch_refresh_island_geometry_sync(&ctx, 180);
                            if settle_state.record_tick(sig, fading) {
                                follow_up_deadline = Some(
                                    std::time::Instant::now()
                                        + std::time::Duration::from_millis(16),
                                );
                            } else {
                                follow_up_deadline = None;
                            }
                        } else {
                            settle_state = TileSettleState::idle();
                            follow_up_deadline = None;
                        }
                    }
                }

                if ctx.styled_bars.load(Ordering::Acquire) > 0 {
                    next_root_retry_at = None;
                } else if next_root_retry_at.is_some_and(|d| std::time::Instant::now() >= d) {
                    dispatch_walk_roots_sync(&ctx, 250);
                    if ctx.styled_bars.load(Ordering::Acquire) > 0 {
                        next_root_retry_at = None;
                        let latest = ctx.snapshot();
                        if latest.enabled && !latest.shutdown && !latest.paused_for_fullscreen {
                            set_all_taskbars_swca(true);
                        }
                    } else {
                        root_retry_idx += 1;
                        next_root_retry_at = ROOT_RETRY_DELAYS_MS.get(root_retry_idx).map(|&ms| {
                            std::time::Instant::now() + std::time::Duration::from_millis(ms)
                        });
                    }
                }

                shared
                    .styled_bars
                    .store(ctx.styled_bars.load(Ordering::Acquire), Ordering::Release);
                shared.brush_mode_used.store(
                    ctx.brush_mode_used.load(Ordering::Acquire),
                    Ordering::Release,
                );
                shared
                    .last_hr
                    .store(ctx.last_hr.load(Ordering::Acquire), Ordering::Release);

                let cur_snap = ctx.snapshot();
                let dock_on = cur_snap.enabled
                    && !cur_snap.shutdown
                    && !cur_snap.paused_for_fullscreen
                    && cur_snap.tweaks().dock_animation;
                let dock_hovered = dock_on
                    && collect_taskbar_hwnds()
                        .into_iter()
                        .any(|h| cursor_dip_on_taskbar_hwnd(h).is_some());
                if dock_hovered {
                    dispatch_dock_hover_mag_tick(&ctx, false);
                    dock_was_hovered = true;
                } else if dock_was_hovered {
                    dispatch_dock_hover_mag_tick(&ctx, true);
                    dock_was_hovered = false;
                }

                let next_wake = match (follow_up_deadline, next_root_retry_at) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
                let poll_dead_rt = runtime_proc.is_none()
                    && current_rt_pid != 0
                    && shared.enabled.load(Ordering::Acquire) != 0;
                let timeout_ms = match next_wake {
                    Some(due) => {
                        let rem = due.saturating_duration_since(std::time::Instant::now());
                        let ms = u32::try_from(rem.as_millis().max(1)).unwrap_or(INFINITE);
                        if dock_hovered {
                            ms.min(16)
                        } else if poll_dead_rt {
                            ms.min(1000)
                        } else {
                            ms
                        }
                    }
                    None => {
                        if dock_hovered {
                            16
                        } else if poll_dead_rt {
                            1000
                        } else {
                            INFINITE
                        }
                    }
                };
                let mut handles = Vec::with_capacity(4);
                handles.push(config_event);
                handles.push(shutdown_wake);
                handles.push(geom_wake);
                if let Some(ref proc_h) = runtime_proc {
                    handles.push(proc_h.0);
                }
                let wait = WaitForMultipleObjects(&handles, false, timeout_ms);
                let rt_exited_via_poll = wait == WAIT_TIMEOUT
                    && poll_dead_rt
                    && !is_runtime_pid_alive(current_rt_pid);
                if !rt_exited_via_poll
                    && (wait == WAIT_OBJECT_0
                        || wait.0 == WAIT_OBJECT_0.0 + 2
                        || wait == WAIT_TIMEOUT)
                {
                    continue;
                }
                if rt_exited_via_poll
                    || (runtime_proc.is_some() && wait.0 == WAIT_OBJECT_0.0 + 3)
                {
                    diag_log(&format!(
                        "Runtime process {current_rt_pid} exited -> auto-restoring taskbar (staying resident)"
                    ));
                    runtime_proc = None;
                    current_rt_pid = 0;
                    follow_up_deadline = None;
                    ctx.island_geom_dirty.store(false, Ordering::Release);
                    ctx.island_settle_dirty.store(false, Ordering::Release);
                    shared.runtime_pid.store(0, Ordering::Release);
                    shared.enabled.store(0, Ordering::Release);
                    let off = TapConfigSnapshot {
                        enabled: false,
                        shutdown: false,
                        ..TapConfigSnapshot::default()
                    };
                    ctx.set_config(off);
                    dispatch_restore_to_all_ui_threads_sync(&ctx, 500);
                    set_all_taskbars_swca(false);
                    continue;
                }
                break;
            }

            ctx.shutdown.store(true, Ordering::Release);
            ctx.geom_wake_ptr.store(0, Ordering::Release);
            let _ = (vtbl.unadvise_visual_tree_change)(vts, callback as *mut c_void);
            dispatch_cleanup_to_all_ui_threads(&ctx);
            set_all_taskbars_swca(false);

            ctx.shared_addr.store(0, Ordering::Release);
            *active_context().lock().unwrap() = None;
            ACTIVE_WAKE_EVENT.store(0, Ordering::Release);
            cb_release(callback as *mut c_void);
            com_release(diag);
            com_release(vts);

            shared.styled_bars.store(0, Ordering::Release);
            shared.brush_mode_used.store(0, Ordering::Release);
            shared.tap_attached.store(0, Ordering::Release);
        })();
    }
}

// ---------- DLL Exports ----------

/// DLL entry point invoked by the OS loader.
///
/// # Safety
/// Called exclusively by Windows with valid module handles and attach/detach reasons.
#[no_mangle]
pub unsafe extern "system" fn DllMain(
    hinst: HMODULE,
    reason: u32,
    _reserved: *mut c_void,
) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        let _ = DisableThreadLibraryCalls(hinst);
    } else if reason == DLL_PROCESS_DETACH {
        GLOBAL_SHUTDOWN.store(true, Ordering::Release);
        wake_active_worker();
        start_menu::wake_start_worker();
        shell_panels::wake_notif_worker();
        shell_panels::wake_control_worker();
        explorer::wake_explorer_worker();
    }
    TRUE.0
}

/// COM class-factory entrypoint invoked by XAML Diagnostics inside `explorer.exe`.
///
/// # Safety
/// Caller must provide valid COM pointers for `rclsid`, `riid`, and `ppv`.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || rclsid.is_null() || riid.is_null() {
        return E_POINTER;
    }
    *ppv = std::ptr::null_mut();
    if *rclsid != CLSID_LITEWALL_TASKBAR_TAP {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory = Box::into_raw(Box::new(TapClassFactory {
        vtbl: &CLASS_FACTORY_VTBL,
        refs: AtomicU32::new(1),
    }));
    OBJECT_COUNT.fetch_add(1, Ordering::Relaxed);
    let hr = cf_qi(factory as *mut c_void, riid, ppv);
    cf_release(factory as *mut c_void);
    hr
}

#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    let busy = OBJECT_COUNT.load(Ordering::Acquire) != 0
        || TASKBAR_WORKER_ACTIVE.load(Ordering::Acquire)
        || start_menu::is_any_worker_active()
        || shell_panels::is_any_worker_active()
        || explorer::is_any_active();
    if busy {
        S_FALSE
    } else {
        S_OK
    }
}

#[inline]
fn advise_delivered_live_tree(
    advise_hr: HRESULT,
    vtc_calls: u32,
    frames: u32,
    bg_names: u32,
    styled_bars: u32,
) -> bool {
    advise_hr.is_ok() || (vtc_calls > 0 && (frames > 0 || bg_names > 0 || styled_bars > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advise_delivered_live_tree_accepts_e_unexpected_when_tree_delivered() {
        let e_unexpected = HRESULT(-2147418113); // 0x8000FFFF
        assert!(advise_delivered_live_tree(S_OK, 0, 0, 0, 0));
        assert!(advise_delivered_live_tree(e_unexpected, 381, 1, 1, 0));
        assert!(advise_delivered_live_tree(e_unexpected, 381, 0, 0, 1));
        assert!(!advise_delivered_live_tree(e_unexpected, 0, 0, 0, 0));
        assert!(!advise_delivered_live_tree(e_unexpected, 12, 0, 0, 0));
    }

    #[test]
    fn shared_state_layout_matches_contract() {
        assert_eq!(std::mem::size_of::<TapSharedState>(), TAP_SHARED_SIZE);
        assert_eq!(TAP_SHARED_SIZE, 544);
        assert_eq!(std::mem::offset_of!(TapSharedState, tweaks_packed), 524);
        assert_eq!(std::mem::offset_of!(TapSharedState, tweaks_extra), 528);
        assert_eq!(std::mem::size_of::<TapBarMetricsSlot>(), 48);
        assert_eq!(std::mem::offset_of!(TapSharedState, shutdown), 40);
        assert_eq!(std::mem::offset_of!(TapSharedState, smooth_hud_left_w_x10), 512);
        assert_eq!(std::mem::offset_of!(TapSharedState, smooth_hud_right_w_x10), 516);
        assert_eq!(std::mem::offset_of!(TapSharedState, tap_attached), 44);
        assert_eq!(std::mem::offset_of!(TapSharedState, styled_bars), 48);
        assert_eq!(std::mem::offset_of!(TapSharedState, runtime_pid), 60);
        assert_eq!(std::mem::offset_of!(TapSharedState, margin_x), 64);
        assert_eq!(std::mem::offset_of!(TapSharedState, margin_y), 68);
        assert_eq!(std::mem::offset_of!(TapSharedState, applied_seq), 72);
        assert_eq!(std::mem::offset_of!(TapSharedState, vtc_calls), 76);
        assert_eq!(std::mem::offset_of!(TapSharedState, vtc_frames), 80);
        assert_eq!(std::mem::offset_of!(TapSharedState, vtc_bg_names), 84);
        assert_eq!(std::mem::offset_of!(TapSharedState, vtc_apply_ok), 88);
        assert_eq!(std::mem::offset_of!(TapSharedState, diag_advise_hr), 92);
        assert_eq!(std::mem::offset_of!(TapSharedState, paused_for_fullscreen), 96);
        assert_eq!(std::mem::offset_of!(TapSharedState, metrics_seq), 100);
        assert_eq!(std::mem::offset_of!(TapSharedState, bar_count), 104);
        assert_eq!(std::mem::offset_of!(TapSharedState, bars), 128);
        assert_eq!(std::mem::size_of::<ParentChildRelation>(), 24);
        assert_eq!(std::mem::size_of::<SourceInfo>(), 32);
        assert_eq!(std::mem::size_of::<VisualElement>(), 64);
    }

    #[test]
    fn liquid_glass_brush_outer_qi_and_refcount_balance() {
        unsafe {
            let outer = LiquidGlassBrushOuter::create(std::ptr::null_mut());
            assert_eq!((*outer).refs.load(Ordering::Acquire), 1);

            let mut unk = std::ptr::null_mut();
            assert_eq!(
                lgb_qi(outer as *mut c_void, &IID_IUNKNOWN, &mut unk),
                S_OK
            );
            assert_eq!(unk, outer as *mut c_void);
            assert_eq!((*outer).refs.load(Ordering::Acquire), 2);

            let mut ovr = std::ptr::null_mut();
            assert_eq!(
                lgb_qi(
                    outer as *mut c_void,
                    &IID_IXAML_COMPOSITION_BRUSH_BASE_OVERRIDES,
                    &mut ovr
                ),
                S_OK
            );
            assert_eq!(
                LiquidGlassBrushOuter::from_overrides(ovr),
                outer
            );
            assert_eq!((*outer).refs.load(Ordering::Acquire), 3);

            assert_eq!(lgb_ovr_release(ovr), 2);
            assert_eq!(lgb_release(unk), 1);
            assert_eq!(lgb_release(outer as *mut c_void), 0);
        }
    }

    #[test]
    fn tree_registry_matches_only_main_taskbar_and_tray_targets() {
        let mut reg = TreeRegistry::default();
        // Build 26300 container hierarchy:
        // DesktopWindowXamlSource -> ScrollViewer -> ScrollContentPresenter -> Border -> Grid -> {TaskbarFrame, SystemTrayFrame}
        assert!(reg
            .record_add(0, 1, "Windows.UI.Xaml.Hosting.DesktopWindowXamlSource", "")
            .is_none());
        assert!(reg
            .record_add(1, 2, "Windows.UI.Xaml.Controls.ScrollViewer", "")
            .is_none());
        assert!(reg
            .record_add(2, 3, "Windows.UI.Xaml.Controls.ScrollContentPresenter", "")
            .is_none());
        assert!(reg
            .record_add(3, 4, "Windows.UI.Xaml.Controls.Border", "")
            .is_none());
        assert!(reg
            .record_add(4, 5, "Windows.UI.Xaml.Controls.Grid", "")
            .is_none());
        assert_eq!(
            reg.record_add(5, 10, "Taskbar.TaskbarFrame", "TaskbarFrame"),
            Some(TargetKind::TaskbarFrame)
        );
        assert_eq!(
            reg.record_add(10, 11, "Windows.UI.Xaml.Controls.Grid", "RootGrid"),
            Some(TargetKind::RootGrid)
        );
        assert!(reg
            .record_add(11, 12, "Taskbar.TaskbarBackground", "BackgroundControl")
            .is_none());
        assert!(reg
            .record_add(12, 13, "Windows.UI.Xaml.Controls.Grid", "")
            .is_none());
        assert_eq!(
            reg.record_add(13, 14, "Windows.UI.Xaml.Shapes.Rectangle", "BackgroundFill"),
            Some(TargetKind::BgFill)
        );
        assert_eq!(
            reg.record_add(13, 15, "Windows.UI.Xaml.Shapes.Rectangle", "BackgroundStroke"),
            Some(TargetKind::BgStroke)
        );
        assert_eq!(
            reg.record_add(11, 16, "Windows.UI.Xaml.Shapes.Rectangle", "ScreenEdgeStroke"),
            Some(TargetKind::BgStroke)
        );

        // Taskbar app buttons + Start button should match TaskButtonBg; Search should NOT!
        assert!(reg
            .record_add(11, 40, "Microsoft.UI.Xaml.Controls.ItemsRepeater", "TaskbarFrameRepeater")
            .is_none());
        assert!(reg
            .record_add(40, 41, "Taskbar.TaskListButton", "TaskListButton")
            .is_none());
        assert!(reg
            .record_add(41, 42, "Windows.UI.Xaml.Controls.Grid", "IconPanel")
            .is_none());
        assert_eq!(
            reg.record_add(42, 43, "Windows.UI.Xaml.Controls.Border", "BackgroundElement"),
            Some(TargetKind::TaskButtonBg)
        );
        // Never match BackgroundFill inside a TaskListButton!
        assert!(reg
            .record_add(41, 44, "Windows.UI.Xaml.Shapes.Rectangle", "BackgroundFill")
            .is_none());

        assert!(reg
            .record_add(40, 45, "Taskbar.ExperienceToggleButton", "LaunchListButton")
            .is_none());
        assert!(reg
            .record_add(45, 46, "Taskbar.TaskListButtonPanel", "ExperienceToggleButtonRootPanel")
            .is_none());
        assert!(reg
            .record_add(46, 47, "Windows.UI.Xaml.Controls.Grid", "")
            .is_none());
        assert_eq!(
            reg.record_add(47, 48, "Windows.UI.Xaml.Controls.Border", "BackgroundElement"),
            Some(TargetKind::TaskButtonBg)
        );

        assert!(reg
            .record_add(40, 60, "Taskbar.TaskbarExtensionElement", "")
            .is_none());
        assert!(reg
            .record_add(60, 61, "SearchUx.SearchUI.SearchButtonControl", "")
            .is_none());
        assert!(reg
            .record_add(61, 62, "Windows.UI.Xaml.Controls.Border", "BackgroundElement")
            .is_none());
        assert_eq!(
            reg.record_add(61, 63, "Windows.UI.Xaml.Controls.Border", "SearchPillBackgroundElement"),
            Some(TargetKind::SearchPillBg)
        );

        // Hover flyouts, FlyoutFrame & Start Menu must NEVER match!
        assert!(reg
            .record_add(11, 20, "Taskbar.TaskbarBackground", "HoverFlyoutBackgroundControl")
            .is_none());
        assert!(reg
            .record_add(20, 21, "Windows.UI.Xaml.Controls.Grid", "")
            .is_none());
        assert!(reg
            .record_add(21, 22, "Windows.UI.Xaml.Shapes.Rectangle", "BackgroundFill")
            .is_none());

        assert!(reg
            .record_add(0, 25, "Taskbar.FlyoutFrame", "")
            .is_none());
        assert!(reg
            .record_add(25, 26, "Taskbar.TaskbarBackground", "")
            .is_none());
        assert!(reg
            .record_add(26, 27, "Windows.UI.Xaml.Shapes.Rectangle", "BackgroundFill")
            .is_none());

        // Hidden-icons overflow root & InputSwitcher flyout borders must stay excluded from taskbar
        // BgFill/RootGrid/TrayTile; OverflowFlyoutBackgroundBorder matches only OverflowFlyoutBorder!
        assert!(reg
            .record_add(0, 70, "Windows.UI.Xaml.Controls.Grid", "OverflowRootGrid")
            .is_none());
        assert_eq!(
            reg.record_add(
                70,
                72,
                "Windows.UI.Xaml.Controls.Border",
                "OverflowFlyoutBackgroundBorder"
            ),
            Some(TargetKind::OverflowFlyoutBorder)
        );
        assert!(reg
            .record_add(0, 73, "Windows.UI.Xaml.Controls.Border", "OverflowFlyoutBackgroundBorder")
            .is_none());
        assert!(reg
            .record_add(0, 71, "Windows.UI.Xaml.Controls.Border", "InputSwitcher.FlyoutBorder")
            .is_none());

        assert!(reg
            .record_add(0, 30, "StartMenu.StartMenuFrame", "StartMenu")
            .is_none());
        assert!(reg
            .record_add(30, 31, "Windows.UI.Xaml.Shapes.Rectangle", "BackgroundFill")
            .is_none());

        // SystemTrayFrameGrid matches SystemTrayGrid, while inner BackgroundBorder clears via TrayInnerBg!
        assert!(reg
            .record_add(5, 50, "SystemTray.SystemTrayFrame", "")
            .is_none());
        assert_eq!(
            reg.record_add(50, 51, "Windows.UI.Xaml.Controls.StackPanel", "SystemTrayFrameGrid"),
            Some(TargetKind::SystemTrayGrid)
        );
        assert_eq!(
            reg.record_add(51, 52, "Windows.UI.Xaml.Controls.Border", "BackgroundBorder"),
            Some(TargetKind::TrayInnerBg)
        );
        assert!(reg
            .record_add(51, 53, "SystemTray.Stack", "NotifyIconStack")
            .is_none());
        assert_eq!(
            reg.record_add(53, 54, "Windows.UI.Xaml.Controls.Grid", "Content"),
            Some(TargetKind::TrayTile)
        );
        assert!(reg
            .record_add(51, 55, "SystemTray.OmniButton", "ControlCenterButton")
            .is_none());
        assert_eq!(
            reg.record_add(55, 56, "Windows.UI.Xaml.Controls.Grid", ""),
            Some(TargetKind::TrayTile)
        );
        assert!(reg
            .record_add(51, 57, "SystemTray.Stack", "ShowDesktopStack")
            .is_none());
        assert!(reg
            .record_add(57, 58, "Windows.UI.Xaml.Controls.Grid", "Content")
            .is_none());

        assert_eq!(reg.targets.len(), 13);
    }

    #[test]
    fn flyout_glass_pack_and_input_switcher_classifier() {
        let orig = FlyoutGlassConfig {
            enabled: true,
            opacity: 73,
            blur_amount: 36,
            corner_radius: 18,
            style: 3,
        };
        assert_eq!(unpack_flyout_glass(pack_flyout_glass(orig)), orig);

        let sw_anc = [(
            "WindowsInternal.ComposableShell.Experiences.TextInput.Common.InputSwitcher",
            "",
        )];
        assert_eq!(
            classify_input_switcher_node("Windows.UI.Xaml.Controls.Border", "FlatContent", &sw_anc),
            Some(InputSwitcherNodeKind::OuterCard)
        );
        assert_eq!(
            classify_input_switcher_node("Windows.UI.Xaml.Controls.Grid", "OverlayPanel", &sw_anc),
            Some(InputSwitcherNodeKind::InnerPlate)
        );
        assert_eq!(
            classify_input_switcher_node("Windows.UI.Xaml.Controls.StackPanel", "Footer", &sw_anc),
            Some(InputSwitcherNodeKind::InnerPlate)
        );
        assert_eq!(
            classify_input_switcher_node(
                "Windows.UI.Xaml.Controls.HyperlinkButton",
                "Footer",
                &sw_anc
            ),
            None
        );
        assert_eq!(
            classify_input_switcher_node(
                "Windows.UI.Xaml.Controls.Border",
                "InputSwitcherPopupBorder",
                &sw_anc
            ),
            Some(InputSwitcherNodeKind::OuterCard)
        );
        // Real Windows 11 Build 26300 unnamed InputSwitcher hierarchy:
        // InputSwitcher > ContentControl > ContentPresenter > Grid (OuterCard) > Grid/Border (InnerPlate)
        let outer_anc = [
            ("Windows.UI.Xaml.Controls.ContentPresenter", ""),
            ("Windows.UI.Xaml.Controls.ContentControl", ""),
            (
                "WindowsInternal.ComposableShell.Experiences.TextInput.Common.InputSwitcher",
                "",
            ),
        ];
        assert_eq!(
            classify_input_switcher_node("Windows.UI.Xaml.Controls.Grid", "", &outer_anc),
            Some(InputSwitcherNodeKind::OuterCard)
        );
        let inner_anc = [
            ("Windows.UI.Xaml.Controls.Grid", ""),
            ("Windows.UI.Xaml.Controls.ContentPresenter", ""),
            ("Windows.UI.Xaml.Controls.ContentControl", ""),
            (
                "WindowsInternal.ComposableShell.Experiences.TextInput.Common.InputSwitcher",
                "",
            ),
        ];
        assert_eq!(
            classify_input_switcher_node("Windows.UI.Xaml.Controls.Grid", "", &inner_anc),
            Some(InputSwitcherNodeKind::InnerPlate)
        );
        assert_eq!(
            classify_input_switcher_node("Windows.UI.Xaml.Controls.Grid", "OverlayPanel", &inner_anc),
            Some(InputSwitcherNodeKind::InnerPlate)
        );
        assert_eq!(
            classify_input_switcher_node("Windows.UI.Xaml.Controls.Border", "", &inner_anc),
            Some(InputSwitcherNodeKind::InnerPlate)
        );
        // Deeper ListViewItem selection pill MUST NOT be stripped!
        let deep_item_anc = [
            ("Windows.UI.Xaml.Controls.ListViewItem", ""),
            ("Windows.UI.Xaml.Controls.ListView", ""),
            ("Windows.UI.Xaml.Controls.Grid", ""),
            ("Windows.UI.Xaml.Controls.Grid", ""),
            ("Windows.UI.Xaml.Controls.ContentPresenter", ""),
            ("Windows.UI.Xaml.Controls.ContentControl", ""),
            (
                "WindowsInternal.ComposableShell.Experiences.TextInput.Common.InputSwitcher",
                "",
            ),
        ];
        assert_eq!(
            classify_input_switcher_node("Windows.UI.Xaml.Controls.Grid", "", &deep_item_anc),
            None
        );
        let float_anc = [
            ("Windows.UI.Xaml.Controls.Grid", "FloatingContentControl"),
            (
                "WindowsInternal.ComposableShell.Experiences.TextInput.Common.DirectionalAwareInputSwitcher",
                "",
            ),
        ];
        assert_eq!(
            classify_input_switcher_node(
                "Windows.UI.Xaml.Controls.Grid",
                "ContentRootGrid",
                &float_anc
            ),
            Some(InputSwitcherNodeKind::OuterCard)
        );
        // Same element names outside InputSwitcher must NEVER match!
        let other_anc = [("Taskbar.TaskbarFrame", "TaskbarFrame")];
        assert_eq!(
            classify_input_switcher_node(
                "Windows.UI.Xaml.Controls.Border",
                "FlatContent",
                &other_anc
            ),
            None
        );
        assert_eq!(
            classify_input_switcher_node(
                "Windows.UI.Xaml.Controls.Grid",
                "OverlayPanel",
                &other_anc
            ),
            None
        );
        assert_eq!(
            classify_input_switcher_node("Windows.UI.Xaml.Controls.Grid", "Footer", &other_anc),
            None
        );
    }

    #[test]
    fn prop_snapshot_replace_and_drop_release_once() {
        #[repr(C)]
        struct MockComObj {
            vtbl: *const IUnknownVtbl,
            releases: *const AtomicU32,
        }
        unsafe extern "system" fn mock_qi(
            _: *mut c_void,
            _: *const GUID,
            ppv: *mut *mut c_void,
        ) -> HRESULT {
            *ppv = std::ptr::null_mut();
            E_NOINTERFACE
        }
        unsafe extern "system" fn mock_add(_: *mut c_void) -> u32 {
            2
        }
        unsafe extern "system" fn mock_rel(this: *mut c_void) -> u32 {
            let obj = &*(this as *const MockComObj);
            (*obj.releases).fetch_add(1, Ordering::SeqCst) + 1
        }
        static VTABLE: IUnknownVtbl = IUnknownVtbl {
            query_interface: mock_qi,
            add_ref: mock_add,
            release: mock_rel,
        };

        let rel1 = AtomicU32::new(0);
        let rel2 = AtomicU32::new(0);
        let mut obj1 = MockComObj {
            vtbl: &VTABLE,
            releases: &rel1,
        };
        let mut obj2 = MockComObj {
            vtbl: &VTABLE,
            releases: &rel2,
        };
        let mut snap = PropSnapshot {
            captured: true,
            local_unset: false,
            val: (&raw mut obj1).cast(),
        };
        let next = PropSnapshot {
            captured: true,
            local_unset: false,
            val: (&raw mut obj2).cast(),
        };
        unsafe {
            let old = snap.replace(next);
            assert_eq!(rel1.load(Ordering::SeqCst), 0);
            drop(old);
        }
        assert_eq!(rel1.load(Ordering::SeqCst), 1);
        assert_eq!(rel2.load(Ordering::SeqCst), 0);
        drop(snap);
        assert_eq!(rel2.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn compute_clamped_island_rect_bounds_and_safety() {
        assert_eq!(TAP_SHARED_VERSION, 53);
        assert_eq!(TAP_SHARED_SIZE, 544);
        assert_eq!(std::mem::size_of::<TapSharedState>(), TAP_SHARED_SIZE);
        assert_eq!(std::mem::offset_of!(TapSharedState, flyout_glass_packed), 520);
        assert_eq!(std::mem::offset_of!(TapSharedState, tweaks_packed), 524);
        assert_eq!(std::mem::offset_of!(TapSharedState, tweaks_extra), 528);
        assert_eq!(std::mem::offset_of!(TapSharedState, metrics_seq), 100);
        assert_eq!(std::mem::offset_of!(TapSharedState, bar_count), 104);
        assert_eq!(std::mem::offset_of!(TapSharedState, rim_intensity), 108);
        assert_eq!(std::mem::offset_of!(TapSharedState, adaptive_frost), 112);
        assert_eq!(std::mem::offset_of!(TapSharedState, compact_height), 116);
        assert_eq!(std::mem::offset_of!(TapSharedState, bars), 128);
        assert_eq!(start_menu::START_TAP_SHARED_VERSION, 35);
        let tw = TapTweaks {
            dock_animation: true,
            dock_max_scale_pct: 140,
            height_px: 52,
            icon_scale_pct: 110,
            tray_hide_flags: 0b10101,
            tray_icon_spacing: 6,
            overflow_grid_cols: 5,
        };
        let (p, e) = pack_tap_tweaks(tw);
        assert_eq!(p & 0x03, 0);
        assert_eq!(unpack_tap_tweaks(p, e), tw);
        assert_eq!(
            blend_adaptive_tint(0x000000, 0xFFFFFF, 0.78),
            0xC7C7C7
        );
        // Tray micro-jitter (< 10 DIP) holds stable centering width; large changes debounce 180ms.
        let t0 = std::time::Instant::now();
        let (w0, s0, p0, settle0) = stabilize_smooth_islands_tray_width(336.0, None, None, t0);
        assert_eq!((w0, s0, p0, settle0), (336.0, Some(336.0), None, false));
        let (w1, s1, p1, settle1) = stabilize_smooth_islands_tray_width(342.0, s0, p0, t0);
        assert_eq!((w1, s1, p1, settle1), (336.0, Some(336.0), None, false));
        let (w2, s2, p2, settle2) = stabilize_smooth_islands_tray_width(368.0, s1, p1, t0);
        assert_eq!(w2, 336.0);
        assert_eq!(s2, Some(336.0));
        assert!(p2.is_some() && settle2);
        let (w3, s3, p3, settle3) = stabilize_smooth_islands_tray_width(
            368.0,
            s2,
            p2,
            t0 + std::time::Duration::from_millis(200),
        );
        assert_eq!((w3, s3, p3, settle3), (368.0, Some(368.0), None, false));
        // Symmetric dock growth around center yields constant apps_dx (zero bounce).
        let sl_a = compute_smooth_islands_layout(
            1706.0,
            0.0,
            (667.0, 1018.0),
            Some((1358.0, (0.0, 336.0))),
            12.0,
            12.0,
            8.0,
            486.0,
            118.0,
        )
        .unwrap();
        let sl_b = compute_smooth_islands_layout(
            1706.0,
            0.0,
            (645.0, 1040.0),
            Some((1358.0, (0.0, 336.0))),
            12.0,
            12.0,
            8.0,
            486.0,
            118.0,
        )
        .unwrap();
        assert!((sl_a.apps_dx - sl_b.apps_dx).abs() < 0.01);
        assert!(!is_transient_tray_slack(400.0, 388.0));
        assert!(!is_transient_tray_slack(410.0, 388.0));
        assert!(is_transient_tray_slack(411.0, 388.0));
        assert!(is_transient_tray_slack(388.0, 304.7));
        assert!(!is_transient_centered_midpoint_shift(
            1706.7, 645.4, 415.3, 623.4, 459.3
        ));
        assert!(is_transient_centered_midpoint_shift(
            1706.7, 645.4, 415.3, 634.6, 459.3
        ));
        assert!(!is_transient_centered_midpoint_shift(
            1706.7, 40.0, 415.3, 60.0, 459.3
        ));
        let mut defer_since = None;
        assert!(should_defer_transient_layout(&mut defer_since, t0, 320));
        assert!(should_defer_transient_layout(
            &mut defer_since,
            t0 + std::time::Duration::from_millis(200),
            320
        ));
        assert!(!should_defer_transient_layout(
            &mut defer_since,
            t0 + std::time::Duration::from_millis(320),
            320
        ));
        assert!(is_legacy_taskbar_child_class("ReBarWindow32"));
        assert!(is_legacy_taskbar_child_class("mstaskswwclass"));
        assert!(is_legacy_taskbar_child_class("TrayNotifyWnd"));
        assert!(is_legacy_taskbar_child_class("TrayDummySearchControl"));
        assert!(is_legacy_taskbar_child_class("WorkerW"));
        assert!(!is_legacy_taskbar_child_class("Windows.UI.Composition.DesktopWindowContentBridge"));
        assert!(!is_legacy_taskbar_child_class("Windows.UI.Input.InputSite.WindowClass"));
        assert!(!is_legacy_taskbar_child_class("Start"));
        // Centered icons inside a 1706 DIP bar with 12 DIP horizontal padding
        assert_eq!(
            compute_clamped_island_rect(640.4, 1020.2, 12.0, 1706.0),
            Some((628, 405))
        );
        // Left-aligned clamp at 0
        assert_eq!(
            compute_clamped_island_rect(4.0, 140.0, 12.0, 1706.0),
            Some((0, 152))
        );
        // Right-edge clamp at parent_w
        assert_eq!(
            compute_clamped_island_rect(1620.0, 1700.0, 16.0, 1706.0),
            Some((1604, 102))
        );
        // Reject invalid / zero-width / NaN inputs safely
        assert_eq!(compute_clamped_island_rect(f64::NAN, 100.0, 12.0, 1706.0), None);
        assert_eq!(compute_clamped_island_rect(100.0, 110.0, 12.0, 1706.0), None);
        assert_eq!(compute_clamped_island_rect(10.0, 20.0, 12.0, 20.0), None);
    }

    #[test]
    fn select_primary_island_cluster_filters_recycled_and_outliers() {
        fn span(
            x0: f64,
            w: f64,
            y0: f64,
            h: f64,
            opacity: f64,
            is_start: bool,
            is_task_btn: bool,
        ) -> IslandChildSpan {
            IslandChildSpan {
                key: 0,
                x0,
                x1: x0 + w,
                y0,
                y1: y0 + h,
                opacity,
                is_start,
                is_task_btn,
                is_system_tray: false,
            }
        }

        // 1. Recycled ItemsRepeater item parked off-screen at (-10000, -10000)
        let recycled = vec![
            span(-10000.0, 44.0, -10000.0, 40.0, 1.0, false, true),
            span(700.0, 44.0, 0.0, 40.0, 1.0, true, false),
            span(748.0, 132.0, 0.0, 40.0, 1.0, false, false),
            span(884.0, 106.0, 0.0, 40.0, 1.0, false, true),
        ];
        assert_eq!(
            select_primary_island_cluster(&recycled, 1706.0, 48.0),
            Some((700.0, 990.0))
        );

        // 2. Zero-opacity item at (0, 0) filtered out
        let zero_opacity = vec![
            span(0.0, 44.0, 0.0, 40.0, 0.0, false, true),
            span(700.0, 44.0, 0.0, 40.0, 1.0, true, false),
            span(748.0, 132.0, 0.0, 40.0, 1.0, false, false),
            span(884.0, 44.0, 0.0, 40.0, 1.0, false, true),
        ];
        assert_eq!(
            select_primary_island_cluster(&zero_opacity, 1706.0, 48.0),
            Some((700.0, 928.0))
        );

        // 3. Far-left visible Widgets / ghost item at 0..120 alongside centered Start/Search/App cluster
        let centered_with_widgets = vec![
            span(0.0, 120.0, 0.0, 40.0, 1.0, false, false),
            span(700.0, 44.0, 0.0, 40.0, 1.0, true, false),
            span(748.0, 132.0, 0.0, 40.0, 1.0, false, false),
            span(884.0, 44.0, 0.0, 40.0, 1.0, false, true),
        ];
        assert_eq!(
            select_primary_island_cluster(&centered_with_widgets, 1706.0, 48.0),
            Some((700.0, 928.0))
        );
        let analysis = analyze_taskbar_clusters(&centered_with_widgets, 1706.0, 48.0).unwrap();
        assert_eq!(analysis.primary, (700.0, 928.0));
        assert_eq!(analysis.left_widget_right, 120.0);

        // 4. Left-aligned taskbar merges Start + Search + App into a single cluster
        let left_aligned = vec![
            span(8.0, 44.0, 0.0, 40.0, 1.0, true, false),
            span(56.0, 132.0, 0.0, 40.0, 1.0, false, false),
            span(192.0, 44.0, 0.0, 40.0, 1.0, false, true),
        ];
        assert_eq!(
            select_primary_island_cluster(&left_aligned, 1706.0, 48.0),
            Some((8.0, 236.0))
        );

        // 5. Expanded cluster after adding a new app icon (including mid-slide y0=12, y1=60) widens cleanly
        let mut expanded = centered_with_widgets;
        expanded.push(span(932.0, 44.0, 12.0, 48.0, 1.0, false, true));
        assert_eq!(
            select_primary_island_cluster(&expanded, 1706.0, 48.0),
            Some((700.0, 976.0))
        );

        // 6. Overlapping 1-frame transition spans never pinch below sum_w
        let overlapping = vec![
            span(733.0, 45.0, 0.0, 48.0, 1.0, true, false),
            span(779.0, 106.0, 0.0, 48.0, 1.0, false, false),
            span(863.0, 44.0, 0.0, 48.0, 1.0, false, true),
            span(907.0, 44.0, 0.0, 48.0, 1.0, false, true),
        ];
        // Direct span = 733..951 = 218, sum_w = 45+106+44+44 = 239 -> expanded around mid 842
        let pinched = select_primary_island_cluster(&overlapping, 1706.0, 48.0).unwrap();
        assert!((pinched.1 - pinched.0 - 239.0).abs() < 0.01);

        // 7. Repeater-hosted SystemTray extension within 64px of the last TaskListButton (issue #48)
        let mut tray_span = span(971.0, 309.0, 0.0, 48.0, 1.0, false, false);
        tray_span.is_system_tray = true;
        let with_repeater_tray = vec![
            span(0.0, 216.0, 0.0, 48.0, 1.0, false, false),
            span(291.0, 45.0, 0.0, 48.0, 1.0, true, false),
            span(337.0, 224.0, 0.0, 48.0, 1.0, false, false),
            span(561.0, 44.0, 0.0, 48.0, 1.0, false, false),
            span(605.0, 44.0, 0.0, 48.0, 1.0, false, true),
            span(649.0, 44.0, 0.0, 48.0, 1.0, false, true),
            span(693.0, 44.0, 0.0, 48.0, 1.0, false, true),
            span(737.0, 44.0, 0.0, 48.0, 1.0, false, true),
            span(781.0, 44.0, 0.0, 48.0, 1.0, false, true),
            span(825.0, 44.0, 0.0, 48.0, 1.0, false, true),
            span(869.0, 44.0, 0.0, 48.0, 1.0, false, true),
            tray_span,
        ];
        let tray_analysis = analyze_taskbar_clusters(&with_repeater_tray, 1280.0, 48.0).unwrap();
        assert_eq!(tray_analysis.primary, (291.0, 913.0));
        assert_eq!(tray_analysis.left_widget_right, 216.0);
        assert_eq!(tray_analysis.tray_left, 971.0);
    }

    #[test]
    fn brush_class_classification_preserves_visual_state_types() {
        assert_eq!(
            classify_brush_class_name("Windows.UI.Xaml.Media.LinearGradientBrush"),
            BrushClass::LinearGradient
        );
        assert_eq!(
            classify_brush_class_name("Windows.UI.Xaml.Media.SolidColorBrush"),
            BrushClass::Solid
        );
        assert_eq!(classify_brush_class_name(""), BrushClass::Null);
        assert_eq!(
            classify_brush_class_name("Windows.UI.Xaml.Media.RevealBackgroundBrush"),
            BrushClass::Other
        );
        assert_eq!(
            classify_brush_class_name("Windows.UI.Xaml.Media.AcrylicBrush"),
            BrushClass::Other
        );
    }

    #[test]
    fn target_kind_is_styled_filters_unstaffed_hover_targets() {
        let mut cfg = TapConfigSnapshot {
            enabled: true,
            mode: TAP_MODE_ISLANDS,
            ..TapConfigSnapshot::default()
        };
        assert!(target_kind_is_styled(TargetKind::BgFill, &cfg));
        assert!(target_kind_is_styled(TargetKind::SystemTrayGrid, &cfg));
        assert!(!target_kind_is_styled(TargetKind::TrayTile, &cfg));
        assert!(target_kind_is_styled(TargetKind::SearchPillBg, &cfg));
        assert!(target_kind_is_styled(TargetKind::TaskButtonBg, &cfg));
        assert!(!target_kind_is_styled(TargetKind::TaskbarFrame, &cfg));
        assert!(!target_kind_is_styled(TargetKind::RootGrid, &cfg));

        cfg.mode = TAP_MODE_CLEAR;
        assert!(target_kind_is_styled(TargetKind::BgFill, &cfg));
        assert!(!target_kind_is_styled(TargetKind::SystemTrayGrid, &cfg));
        assert!(target_kind_is_styled(TargetKind::TrayInnerBg, &cfg));
        assert!(!target_kind_is_styled(TargetKind::SearchPillBg, &cfg));
        assert!(target_kind_is_styled(TargetKind::TaskButtonBg, &cfg));

        cfg.mode = TAP_MODE_SHELF;
        assert!(target_kind_is_styled(TargetKind::BgFill, &cfg));
        assert!(target_kind_is_styled(TargetKind::SystemTrayGrid, &cfg));
        assert!(target_kind_is_styled(TargetKind::SearchPillBg, &cfg));
        assert!(target_kind_is_styled(TargetKind::TaskButtonBg, &cfg));

        cfg.mode = TAP_MODE_TILES;
        assert!(target_kind_is_styled(TargetKind::BgFill, &cfg));
        assert!(target_kind_is_styled(TargetKind::BgStroke, &cfg));
        assert!(!target_kind_is_styled(TargetKind::SystemTrayGrid, &cfg));
        assert!(target_kind_is_styled(TargetKind::TrayTile, &cfg));
        assert!(target_kind_is_styled(TargetKind::TrayInnerBg, &cfg));
        assert!(target_kind_is_styled(TargetKind::SearchPillBg, &cfg));
        assert!(target_kind_is_styled(TargetKind::TaskButtonBg, &cfg));

        for mode in [TAP_MODE_DOCK, TAP_MODE_PILL, TAP_MODE_RAIL, TAP_MODE_NOTCH] {
            cfg.mode = mode;
            assert!(target_kind_is_styled(TargetKind::BgFill, &cfg));
            assert!(target_kind_is_styled(TargetKind::BgStroke, &cfg));
            assert!(!target_kind_is_styled(TargetKind::SystemTrayGrid, &cfg));
            assert!(!target_kind_is_styled(TargetKind::TrayTile, &cfg));
            assert!(target_kind_is_styled(TargetKind::TrayInnerBg, &cfg));
            assert!(target_kind_is_styled(TargetKind::SearchPillBg, &cfg));
            assert!(target_kind_is_styled(TargetKind::TaskButtonBg, &cfg));
        }
    }

    #[test]
    fn smooth_obsidian_tint_stays_deep_on_bright_wallpapers_and_keeps_hue() {
        for bright in [0xFFFFFF, 0xF5E5D5, 0xECF0F8, 0x000000] {
            let out = smooth_obsidian_tint(bright, true);
            let r = (out >> 16) & 0xFF;
            let g = (out >> 8) & 0xFF;
            let b = out & 0xFF;
            assert!(r <= 34 && g <= 34 && b <= 34, "expected deep dark tint for 0x{bright:06X}, got 0x{out:06X}");
        }
        let blue = smooth_obsidian_tint(0x2266FF, true);
        let red = smooth_obsidian_tint(0xFF3322, true);
        assert!((blue & 0xFF) > ((blue >> 16) & 0xFF));
        assert!(((red >> 16) & 0xFF) > (red & 0xFF));
        assert_eq!(smooth_obsidian_tint(0xFF3322, false), 0x0C0D12);
    }

    #[test]
    fn unified_dock_layout_updates_in_place_without_oscillation() {
        let parent_w = 1706.7;
        let tray_right_margin = 0.0;
        let pad_x = 18.0;
        let gap = 12.0;

        // Initial centered taskbar (3 apps, 304.7 tray)
        let tray_w1 = 304.7;
        let tr_ox1 = (parent_w - tray_right_margin) - tray_w1;
        let l1 = compute_unified_dock_layout(
            parent_w,
            0.0,
            (711.3, 994.6),
            tr_ox1,
            (0.0, tray_w1),
            pad_x,
            gap,
        )
        .unwrap();
        let expected_total1 = 283.3 + gap + tray_w1;
        assert!((l1.total_w - expected_total1).abs() < 0.01);
        assert!((l1.apps_base_l + l1.apps_dx + 283.3 + gap - (l1.tray_base_l + l1.tray_dx)).abs() < 0.01);
        assert!((l1.cap_l * 2.0 + l1.cap_w - parent_w).abs() < 0.01);

        // Open a 4th app (44 DIP wider, shifted left by 22 DIP in untransformed repeater space)
        let l2 = compute_unified_dock_layout(
            parent_w,
            0.0,
            (689.3, 1016.6),
            tr_ox1,
            (0.0, tray_w1),
            pad_x,
            gap,
        )
        .unwrap();
        // Repeat call with identical untransformed inputs converges to identical deltas (zero feedback loop)
        let l2_repeat = compute_unified_dock_layout(
            parent_w,
            0.0,
            (689.3, 1016.6),
            tr_ox1,
            (0.0, tray_w1),
            pad_x,
            gap,
        )
        .unwrap();
        assert_eq!(l2, l2_repeat);
        assert!(l2.cap_w > l1.cap_w);
        assert!((l2.apps_base_l + l2.apps_dx + 327.3 + gap - (l2.tray_base_l + l2.tray_dx)).abs() < 0.01);

        // Tray shrinks by 32 DIP with right margin anchored
        let tray_w2 = 272.7;
        let tr_ox2 = (parent_w - tray_right_margin) - tray_w2;
        let l3 = compute_unified_dock_layout(
            parent_w,
            0.0,
            (711.3, 994.6),
            tr_ox2,
            (0.0, tray_w2),
            pad_x,
            gap,
        )
        .unwrap();
        assert!((l3.cap_w - (283.3 + gap + tray_w2 + pad_x * 2.0)).abs() < 0.01);
        assert!((l3.tray_base_l + l3.tray_dx + tray_w2 - (l3.cap_l + l3.cap_w - pad_x)).abs() < 0.01);

        // Left-aligned taskbar produces positive apps_dx to center both groups
        let left = compute_unified_dock_layout(
            parent_w,
            0.0,
            (12.0, 295.3),
            tr_ox1,
            (0.0, tray_w1),
            pad_x,
            gap,
        )
        .unwrap();
        assert!(left.apps_dx > 400.0);
        assert!(left.tray_dx < -400.0);

        // islands -> dock SystemTrayGrid padding settle: tray shrinks from padded
        // (11.3..316.0, tr_aw=353.3) to settled (0.0..304.7, tr_aw=316.7) while
        // keeping capsule geometry identical and updating tray_dx cleanly.
        let settle_before = compute_unified_dock_layout(
            parent_w,
            0.0,
            (711.3, 994.6),
            parent_w - 353.3,
            (11.3, 316.0),
            pad_x,
            gap,
        )
        .unwrap();
        let settle_after = compute_unified_dock_layout(
            parent_w,
            0.0,
            (711.3, 994.6),
            parent_w - 316.7,
            (0.0, 304.7),
            pad_x,
            gap,
        )
        .unwrap();
        assert!((settle_before.cap_l - settle_after.cap_l).abs() < 0.01);
        assert!((settle_before.cap_w - settle_after.cap_w).abs() < 0.01);
        assert!((settle_before.tray_dx - settle_after.tray_dx - 25.3).abs() < 0.1);
        assert!(
            (settle_after.tray_base_l + settle_after.tray_dx
                - (settle_after.cap_l + settle_after.cap_w - pad_x - 304.7))
                .abs()
                < 0.01
        );

        // Overflow returns None so caller falls back cleanly
        assert!(compute_unified_dock_layout(
            600.0,
            0.0,
            (10.0, 410.0),
            350.0,
            (0.0, 220.0),
            pad_x,
            gap,
        )
        .is_none());
    }

    #[test]
    fn smooth_islands_layout_centers_row_and_degrades_gracefully() {
        let sl = compute_smooth_islands_layout(
            1707.0,
            0.0,
            (700.0, 1020.0),
            Some((1400.0, (0.0, 260.0))),
            12.0,
            12.0,
            8.0,
            272.0,
            118.0,
        )
        .unwrap();
        assert!(sl.has_tray);
        let row_l = sl.dock_cap_l - 280.0;
        let row_r = sl.tray_cap_l + sl.tray_cap_w + 126.0;
        assert!(((row_l + row_r) * 0.5 - 853.5).abs() < 0.2);
        assert!(((sl.dock_cap_l + sl.dock_cap_w + 8.0) - sl.tray_cap_l).abs() < 0.01);

        // No tray (secondary monitor minimal bar)
        let no_tray = compute_smooth_islands_layout(
            1280.0,
            0.0,
            (500.0, 780.0),
            None,
            12.0,
            12.0,
            8.0,
            140.0,
            118.0,
        )
        .unwrap();
        assert!(!no_tray.has_tray);
        assert_eq!(no_tray.tray_cap_w, 0.0);

        // Narrow screen drops HUD reservations instead of failing
        let narrow = compute_smooth_islands_layout(
            700.0,
            0.0,
            (100.0, 400.0),
            Some((500.0, (0.0, 160.0))),
            12.0,
            12.0,
            8.0,
            280.0,
            140.0,
        )
        .unwrap();
        assert!(narrow.dock_cap_l >= 14.0);
        assert!(narrow.tray_cap_l + narrow.tray_cap_w <= 686.0);

        // True overflow returns None
        assert!(compute_smooth_islands_layout(
            420.0,
            0.0,
            (0.0, 300.0),
            Some((250.0, (0.0, 160.0))),
            12.0,
            12.0,
            8.0,
            0.0,
            0.0,
        )
        .is_none());

        // RunningIndicator classification & ancestor rejection
        let mut reg = TreeRegistry::default();
        let _ = reg.record_add(1, 2, "Taskbar.TaskbarFrame", "TaskbarFrame");
        let _ = reg.record_add(2, 3, "Taskbar.TaskListButton", "TaskListButton");
        assert_eq!(
            reg.record_add(3, 4, "Windows.UI.Xaml.Shapes.Rectangle", "RunningIndicator"),
            Some(TargetKind::RunningIndicator)
        );
        assert_eq!(
            reg.record_add(2, 5, "Windows.UI.Xaml.Shapes.Rectangle", "RunningIndicator"),
            None
        );
    }

    #[test]
    fn empty_geom_debounces_and_notch_styles_system_tray_pill() {
        let mut ticks = 0u8;
        assert!(!super::should_hide_for_empty_geom(&mut ticks));
        assert!(!super::should_hide_for_empty_geom(&mut ticks));
        assert!(!super::should_hide_for_empty_geom(&mut ticks));
        assert!(super::should_hide_for_empty_geom(&mut ticks));
        assert!(super::should_hide_for_empty_geom(&mut ticks));
        assert_eq!(ticks, 5);

        assert!(super::should_style_system_tray_pill(true, TAP_MODE_ISLANDS));
        assert!(super::should_style_system_tray_pill(true, TAP_MODE_SHELF));
        assert!(!super::should_style_system_tray_pill(true, TAP_MODE_NOTCH));
        assert!(!super::should_style_system_tray_pill(false, TAP_MODE_NOTCH));
        assert!(!super::should_style_system_tray_pill(true, TAP_MODE_CLEAR));
    }

    #[test]
    fn tiles_extract_rects_and_frost_palette_match_wallpaper() {
        let spans = vec![
            IslandChildSpan {
                key: 101, x0: 400.0, x1: 444.0, y0: 0.0, y1: 48.0, opacity: 1.0,
                is_start: true, is_task_btn: false, is_system_tray: false,
            },
            IslandChildSpan {
                key: 102, x0: 446.0, x1: 552.0, y0: 0.0, y1: 48.0, opacity: 1.0,
                is_start: false, is_task_btn: false, is_system_tray: false,
            },
            // Overlapping duplicate ignored (lower opacity than sibling).
            IslandChildSpan {
                key: 103, x0: 450.0, x1: 540.0, y0: 0.0, y1: 48.0, opacity: 0.9,
                is_start: false, is_task_btn: false, is_system_tray: false,
            },
            // Nearly invisible fading-out button (<0.08) ignored.
            IslandChildSpan {
                key: 104, x0: 556.0, x1: 600.0, y0: 0.0, y1: 48.0, opacity: 0.04,
                is_start: false, is_task_btn: true, is_system_tray: false,
            },
            // Mid-fade button (0.45) kept so its glass tile fades in lockstep with its icon.
            IslandChildSpan {
                key: 105, x0: 604.0, x1: 648.0, y0: 0.0, y1: 48.0, opacity: 0.45,
                is_start: false, is_task_btn: true, is_system_tray: false,
            },
            // Shrinking closing button (<28 dip) ignored so it never freezes as a sliver.
            IslandChildSpan {
                key: 109, x0: 650.0, x1: 672.0, y0: 0.0, y1: 48.0, opacity: 1.0,
                is_start: false, is_task_btn: true, is_system_tray: false,
            },
            // Offscreen button ignored.
            IslandChildSpan {
                key: 106, x0: -10044.0, x1: -10000.0, y0: 0.0, y1: 48.0, opacity: 1.0,
                is_start: false, is_task_btn: true, is_system_tray: false,
            },
            // Tray extension ignored.
            IslandChildSpan {
                key: 107, x0: 1400.0, x1: 1650.0, y0: 0.0, y1: 48.0, opacity: 1.0,
                is_start: false, is_task_btn: false, is_system_tray: true,
            },
            // Full-opacity replacement at same slot replaces low-opacity duplicate.
            IslandChildSpan {
                key: 108, x0: 556.0, x1: 600.0, y0: 0.0, y1: 48.0, opacity: 1.0,
                is_start: false, is_task_btn: true, is_system_tray: false,
            },
        ];
        let rects = super::extract_tiles_item_rects(&spans, (400.0, 650.0), 1706.0, 48.0);
        assert_eq!(
            rects,
            vec![
                (101, 400.0, 444.0, 1.0),
                (102, 446.0, 552.0, 1.0),
                (108, 556.0, 600.0, 1.0),
                (105, 604.0, 648.0, 0.45),
            ]
        );

        let mut settle = super::TileSettleState::idle();
        settle.arm();
        assert!(settle.record_tick(111, true));
        assert!(settle.record_tick(222, false));
        assert!(settle.record_tick(222, false));
        assert!(settle.record_tick(222, false));
        assert!(settle.record_tick(222, false));
        assert!(!settle.record_tick(222, false)); // Disarmed after 4 stable non-fading ticks.

        let light_cfg = TapConfigSnapshot {
            adaptive_frost: true,
            wallpaper_is_light: true,
            ..TapConfigSnapshot::default()
        };
        let dark_cfg = TapConfigSnapshot {
            adaptive_frost: true,
            wallpaper_is_light: false,
            ..TapConfigSnapshot::default()
        };
        let pl = super::tiles_frost_palette(&light_cfg);
        let pd = super::tiles_frost_palette(&dark_cfg);
        assert!(pl.base_rgb > pd.base_rgb);
        assert_eq!(pl.blur_sigma, 20.0);
        assert_eq!(pd.blur_sigma, 20.0);
        assert!(pl.tray_alpha < pd.tray_alpha);
        // Verify uniform tile tint/rim packing matches right-side TrayTile liquid_glass_brush inputs.
        let pack = |rgb: u32, a: f32| {
            (((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24) | (rgb & 0x00FF_FFFF)
        };
        let tl_tint = pack(pl.base_rgb, pl.tray_alpha);
        assert_eq!(tl_tint & 0x00FF_FFFF, pl.base_rgb & 0x00FF_FFFF);
        assert_eq!((tl_tint >> 24) & 0xFF, (pl.tray_alpha * 255.0).round() as u32);
        assert_eq!(pl.saturation, 1.35);
        assert_eq!(pd.saturation, 1.35);
    }

    #[test]
    fn d2d_notch_path_builds_closed_and_open_safely() {
        let f = super::d2d_factory().expect("d2d1 factory should load dynamically");
        let closed = unsafe {
            super::build_bottom_notch_path(&f, 400.0, 2.0, 680.0, 48.0, 14.0, 16.0, true)
        };
        assert!(closed.is_some());
        let open = unsafe {
            super::build_bottom_notch_path(&f, 400.5, 2.5, 679.0, 48.0, 13.5, 16.0, false)
        };
        assert!(open.is_some());
    }

    #[test]
    fn nested_modifying_guard_tracks_depth() {
        assert!(!super::is_modifying());
        {
            let _g1 = super::ModifyingGuard::enter();
            assert!(super::is_modifying());
            {
                let _g2 = super::ModifyingGuard::enter();
                assert!(super::is_modifying());
            }
            assert!(super::is_modifying());
        }
        assert!(!super::is_modifying());
    }

    #[test]
    fn desired_taskbar_element_theme_matches_light_and_dark_surfaces() {
        assert_eq!(
            desired_taskbar_element_theme(false, TAP_MODE_TILES, true, true, 0),
            None
        );
        assert_eq!(
            desired_taskbar_element_theme(true, TAP_MODE_SOLID, true, true, 0xFF00_0000),
            None
        );
        // Dark obsidian glass modes always request Dark element theme (white text/icons).
        for m in [TAP_MODE_NOTCH, TAP_MODE_ISLANDS, TAP_MODE_SHELF, TAP_MODE_DOCK] {
            assert_eq!(
                desired_taskbar_element_theme(true, m, true, true, 0),
                Some(2)
            );
            assert_eq!(
                desired_taskbar_element_theme(true, m, false, true, 0),
                Some(2)
            );
        }
        // Tiles switches to Light theme (black text) on light wallpapers when adaptive frost is on.
        assert_eq!(
            desired_taskbar_element_theme(true, TAP_MODE_TILES, true, true, 0),
            Some(1)
        );
        assert_eq!(
            desired_taskbar_element_theme(true, TAP_MODE_TILES, true, false, 0),
            Some(2)
        );
        assert_eq!(
            desired_taskbar_element_theme(true, TAP_MODE_TILES, false, true, 0),
            Some(2)
        );
        // Clear switches to Light theme on light wallpaper at low tint; at high tint it follows tint brightness.
        assert_eq!(
            desired_taskbar_element_theme(true, TAP_MODE_CLEAR, true, true, 0x2000_0000),
            Some(1)
        );
        assert_eq!(
            desired_taskbar_element_theme(true, TAP_MODE_CLEAR, true, true, 0xCC00_0000),
            Some(2)
        );
        assert_eq!(
            desired_taskbar_element_theme(true, TAP_MODE_CLEAR, false, true, 0xCCFF_FFFF),
            Some(1)
        );
    }

    #[test]
    fn expanded_task_button_owner_excludes_search_and_tiles_styles_buttons() {
        for (ty, name) in [
            ("Taskbar.TaskListButton", "TaskListButton"),
            ("Taskbar.ExperienceToggleButton", "LaunchListButton"),
            ("Taskbar.StartButton", "StartButton"),
            ("Taskbar.ToggleButton", "TaskViewButton"),
            ("Windows.UI.Xaml.Controls.Button", "StartButton"),
            ("Windows.UI.Xaml.Controls.Button", "TaskViewButton"),
        ] {
            assert!(is_task_button_owner(ty, name), "expected owner match for ({ty}, {name})");
        }
        // Wide Search box owns SearchPillBg; its inner BackgroundElement must stay excluded to avoid double borders.
        assert!(!is_task_button_owner("SearchUx.SearchUI.SearchButtonControl", "SearchButton"));
        assert!(!is_task_button_owner("Taskbar.TaskbarFrame", "TaskbarFrame"));

        let cfg = TapConfigSnapshot {
            enabled: true,
            mode: TAP_MODE_TILES,
            ..TapConfigSnapshot::default()
        };
        assert!(target_kind_is_styled(TargetKind::TaskButtonBg, &cfg));
        assert!(target_kind_is_styled(TargetKind::SearchPillBg, &cfg));
        assert!(target_kind_is_styled(TargetKind::SearchInnerBg, &cfg));
        assert!(target_kind_is_styled(TargetKind::TrayTile, &cfg));
        assert!(target_kind_is_styled(TargetKind::TrayInnerBg, &cfg));
        assert!(!target_kind_is_styled(TargetKind::SystemTrayGrid, &cfg));

        for other_mode in [
            TAP_MODE_CLEAR,
            TAP_MODE_ISLANDS,
            TAP_MODE_SHELF,
            TAP_MODE_DOCK,
            TAP_MODE_NOTCH,
        ] {
            let other_cfg = TapConfigSnapshot {
                enabled: true,
                mode: other_mode,
                ..TapConfigSnapshot::default()
            };
            assert!(
                !target_kind_is_styled(TargetKind::SearchInnerBg, &other_cfg),
                "SearchInnerBg should only style in TAP_MODE_TILES, not mode={other_mode}"
            );
        }

        let mut reg = TreeRegistry::default();
        assert!(reg.record_add(0, 1, "Taskbar.TaskbarFrame", "TaskbarFrame").is_some());
        assert!(reg.record_add(1, 2, "Windows.UI.Xaml.Controls.Grid", "RootGrid").is_some());
        assert!(reg
            .record_add(2, 3, "Microsoft.UI.Xaml.Controls.ItemsRepeater", "TaskbarFrameRepeater")
            .is_none());
        assert!(reg.record_add(3, 4, "Taskbar.TaskListButton", "TaskListButton").is_none());
        assert_eq!(
            reg.record_add(4, 5, "Windows.UI.Xaml.Controls.Border", "BackgroundElement"),
            Some(TargetKind::TaskButtonBg)
        );
        assert!(reg.record_add(3, 6, "Taskbar.TaskbarExtensionElement", "").is_none());
        assert!(reg.record_add(6, 7, "SearchUx.SearchUI.SearchButtonControl", "").is_none());
        assert!(reg
            .record_add(7, 8, "SearchUx.SearchUI.SearchPillButton", "SearchPill_2605")
            .is_none());
        assert!(reg
            .record_add(8, 9, "SearchUx.SearchUI.SearchButtonRootGrid", "SearchBoxButtonRootPanel")
            .is_none());
        assert_eq!(
            reg.record_add(9, 10, "Windows.UI.Xaml.Controls.Border", "BackgroundElement"),
            Some(TargetKind::SearchInnerBg)
        );
        assert_eq!(
            reg.record_add(9, 11, "Windows.UI.Xaml.Controls.Border", "SearchPillBackgroundElement"),
            Some(TargetKind::SearchPillBg)
        );
    }
}
