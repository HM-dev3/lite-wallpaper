//! Shared Smooth GPU glass helpers (`Windows.UI.Composition` + dynamic `CoreMessaging.dll`
//! + Smooth HSL/obsidian palette math + multi-layer floating pill shadow).
//!
//! Zero static `dcomp.dll` or `CoreMessaging.dll` PE imports.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use windows::core::{GUID, HRESULT, HSTRING, Interface, PCSTR, PCWSTR};
use windows::Foundation::PropertyValue;
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource};
use windows::Graphics::IGeometrySource2D;
use windows::UI::Composition::{
    CompositionBrush, CompositionEffectBrush, CompositionEffectFactory,
    CompositionEffectFactoryLoadStatus, CompositionEffectSourceParameter,
    CompositionGraphicsDevice, Compositor, ICompositionBrush,
};
use windows::Win32::Foundation::{
    COLORREF, E_INVALIDARG, E_NOINTERFACE, E_POINTER, HANDLE, HMODULE, HWND, S_OK,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Device, ID2D1Factory1, ID2D1Geometry, ID2D1RenderTarget,
    D2D1_FACTORY_TYPE_MULTI_THREADED, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_9_1, D3D_FEATURE_LEVEL_9_2,
    D3D_FEATURE_LEVEL_9_3,
};
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_EXCLUDED_FROM_PEEK,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIDevice1, IDXGIDevice3,
    IDXGIFactory1, IDXGIFactory6, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE_MINIMUM_POWER,
};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::Foundation::POINT;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::WinRT::Composition::ICompositorInterop;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{SetLayeredWindowAttributes, SetPropW, LWA_ALPHA};

#[repr(C)]
struct DispatcherQueueOptions {
    dw_size: u32,
    thread_type: i32,
    apartment_type: i32,
}

type CreateDispatcherQueueControllerFn =
    unsafe extern "system" fn(DispatcherQueueOptions, *mut *mut c_void) -> HRESULT;

thread_local! {
    static DISPATCHER_QUEUE: RefCell<Option<windows::core::IUnknown>> = const { RefCell::new(None) };
}

/// Ensures the calling thread has an active WinRT `DispatcherQueue` controller (released cleanly
/// when the thread exits). Dynamically loads `CoreMessaging.dll` to avoid static imports.
pub(crate) fn ensure_dispatcher_queue() -> bool {
    DISPATCHER_QUEUE.with(|cell| {
        if cell.borrow().is_some() {
            return true;
        }
        unsafe {
            let Ok(hmod) = LoadLibraryW(windows::core::w!("CoreMessaging.dll")) else {
                return false;
            };
            let Some(proc_addr) = GetProcAddress(
                hmod,
                PCSTR(c"CreateDispatcherQueueController".as_ptr().cast()),
            ) else {
                return false;
            };
            let create_fn: CreateDispatcherQueueControllerFn =
                std::mem::transmute(proc_addr as usize);
            let opts = DispatcherQueueOptions {
                dw_size: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                thread_type: 2,    // DQTYPE_THREAD_CURRENT
                apartment_type: 0, // DQTAT_COM_NONE
            };
            let mut out: *mut c_void = std::ptr::null_mut();
            let hr = create_fn(opts, &mut out);
            if hr.is_ok() && !out.is_null() {
                let ctrl = <windows::core::IUnknown as windows::core::Interface>::from_raw(out);
                *cell.borrow_mut() = Some(ctrl);
                return true;
            }
            // Queue may already exist on this thread; `Compositor::new()` will verify.
            true
        }
    })
}

// ---------- Dedicated UI Composition-Only Hardware D3D11 Device ----------
//
// Strictly isolated from `gpu_shared` (`litewall-media` video decode/VideoProcessorBlt/ClearState)
// so YUV video blits and `ClearState()` can NEVER corrupt Direct2D tessellation state or
// `CompositionDrawingSurface` VRAM for Smooth HUD pills or Dynamic Island.

pub struct UiCompContextGuard<'a> {
    mt: Option<&'a ID3D10Multithread>,
}

impl Drop for UiCompContextGuard<'_> {
    fn drop(&mut self) {
        if let Some(mt) = self.mt {
            unsafe {
                mt.Leave();
            }
        }
    }
}

static LOW_END_GPU_DETECTED: AtomicBool = AtomicBool::new(false);
static LOW_END_POLICY_OVERRIDE: AtomicBool = AtomicBool::new(false);

pub fn set_low_end_policy(active: bool) {
    LOW_END_POLICY_OVERRIDE.store(active, Ordering::Release);
}

pub struct UiCompD3dDevice {
    pub adapter_luid: u64,
    pub device: ID3D11Device,
    pub _context: ID3D11DeviceContext,
    pub feature_level: D3D_FEATURE_LEVEL,
    pub low_end_gpu: bool,
    multithread: Option<ID3D10Multithread>,
}

unsafe impl Send for UiCompD3dDevice {}
unsafe impl Sync for UiCompD3dDevice {}

impl UiCompD3dDevice {
    pub fn lock_context(&self) -> UiCompContextGuard<'_> {
        if let Some(ref mt) = self.multithread {
            unsafe {
                mt.Enter();
            }
            UiCompContextGuard { mt: Some(mt) }
        } else {
            UiCompContextGuard { mt: None }
        }
    }

    pub fn is_alive(&self) -> bool {
        unsafe { self.device.GetDeviceRemovedReason().is_ok() }
    }

    pub fn trim(&self) {
        if let Ok(dxgi3) = self.device.cast::<IDXGIDevice3>() {
            unsafe {
                dxgi3.Trim();
            }
        }
    }
}

/// Shared per-thread `Windows.UI.Composition` + `ID2D1Factory1` + `CompositionGraphicsDevice`
/// runtime so Smooth HUD and Dynamic Island share one `Compositor` and one D2D/D3D device on
/// the controller UI thread (saving ~3–5 threads and ~150–250 kernel handles).
pub(crate) struct SharedUiCompBase {
    pub(crate) shared_gpu: Arc<UiCompD3dDevice>,
    pub(crate) _d2d_device: ID2D1Device,
    pub(crate) d2d_factory: ID2D1Factory1,
    pub(crate) compositor: Compositor,
    pub(crate) gfx_device: CompositionGraphicsDevice,
}

thread_local! {
    static SHARED_UI_COMP: RefCell<Option<Weak<SharedUiCompBase>>> = const { RefCell::new(None) };
}

pub(crate) fn acquire_shared_ui_comp() -> Option<Arc<SharedUiCompBase>> {
    if !ensure_dispatcher_queue() {
        return None;
    }
    SHARED_UI_COMP.with(|cell| {
        if let Some(weak) = cell.borrow().as_ref() {
            if let Some(existing) = weak.upgrade() {
                if existing.shared_gpu.is_alive() {
                    return Some(existing);
                }
            }
        }
        let shared_gpu = acquire_ui_comp_device()?;
        let base = unsafe {
            let dxgi_dev: IDXGIDevice = shared_gpu.device.cast().ok()?;
            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None).ok()?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_dev).ok()?;
            let compositor = Compositor::new().ok()?;
            let comp_interop: ICompositorInterop = compositor.cast().ok()?;
            let gfx_device = comp_interop.CreateGraphicsDevice(&d2d_device).ok()?;
            Arc::new(SharedUiCompBase {
                shared_gpu,
                _d2d_device: d2d_device,
                d2d_factory,
                compositor,
                gfx_device,
            })
        };
        *cell.borrow_mut() = Some(Arc::downgrade(&base));
        Some(base)
    })
}

/// Returns true on legacy GPUs (Feature Level < 10_0), low-memory systems (<= 4 GB RAM),
/// or when Eco/Legacy/battery policy is active so multi-pass GPU blurs degrade to fast tint.
pub(crate) fn is_low_end_graphics() -> bool {
    if LOW_END_GPU_DETECTED.load(Ordering::Relaxed)
        || LOW_END_POLICY_OVERRIDE.load(Ordering::Relaxed)
    {
        return true;
    }
    static LOW_RAM: OnceLock<bool> = OnceLock::new();
    *LOW_RAM.get_or_init(|| unsafe {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut status).is_ok() {
            (status.ullTotalPhys / (1024 * 1024)) <= 4096
        } else {
            false
        }
    })
}

fn ui_comp_registry() -> &'static Mutex<HashMap<u64, Weak<UiCompD3dDevice>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<u64, Weak<UiCompD3dDevice>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn luid_key(luid: windows::Win32::Foundation::LUID) -> u64 {
    ((luid.HighPart as u32 as u64) << 32) | (luid.LowPart as u64)
}

fn create_ui_bgra_device(
    adapter: &IDXGIAdapter,
) -> Option<(ID3D11Device, ID3D11DeviceContext, D3D_FEATURE_LEVEL)> {
    const LEVELS: [D3D_FEATURE_LEVEL; 7] = [
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
        D3D_FEATURE_LEVEL_9_3,
        D3D_FEATURE_LEVEL_9_2,
        D3D_FEATURE_LEVEL_9_1,
    ];
    let try_create = |levels: Option<&[D3D_FEATURE_LEVEL]>| {
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let mut actual = D3D_FEATURE_LEVEL::default();
        let res = unsafe {
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                levels,
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut actual),
                Some(&mut context),
            )
        };
        if res.is_ok() {
            if let (Some(d), Some(c)) = (device, context) {
                return Some((d, c, actual));
            }
        }
        None
    };
    try_create(Some(&LEVELS)).or_else(|| try_create(None))
}

/// Selects the lowest-power non-software DXGI adapter owning the primary monitor,
/// falling back to `IDXGIFactory6::EnumAdapterByGpuPreference(MINIMUM_POWER)` and then
/// the first hardware adapter. Keeps idle discrete GPUs asleep on hybrid laptops.
pub(crate) fn select_preferred_hardware_adapter(factory: &IDXGIFactory1) -> Option<IDXGIAdapter1> {
    let primary_mon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let mut first_hw: Option<IDXGIAdapter1> = None;
    for i in 0..8u32 {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(i) }) else {
            break;
        };
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        if !primary_mon.0.is_null() {
            for o in 0..8u32 {
                let Ok(output) = (unsafe { adapter.EnumOutputs(o) }) else {
                    break;
                };
                if let Ok(odesc) = unsafe { output.GetDesc() } {
                    if odesc.AttachedToDesktop.as_bool() && odesc.Monitor == primary_mon {
                        return Some(adapter);
                    }
                }
            }
        }
        if first_hw.is_none() {
            first_hw = Some(adapter);
        }
    }
    if let Ok(factory6) = factory.cast::<IDXGIFactory6>() {
        if let Ok(adapter) = unsafe {
            factory6.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                0,
                DXGI_GPU_PREFERENCE_MINIMUM_POWER,
            )
        } {
            if let Ok(desc) = unsafe { adapter.GetDesc1() } {
                if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) == 0 {
                    return Some(adapter);
                }
            }
        }
    }
    first_hw
}

/// Acquires (or reuses) a dedicated BGRA-only hardware `ID3D11Device` exclusively for
/// UI `Windows.UI.Composition` surfaces (never shared with media video decoding).
pub fn acquire_ui_comp_device() -> Option<Arc<UiCompD3dDevice>> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let adapter = select_preferred_hardware_adapter(&factory)?;
    let desc = unsafe { adapter.GetDesc1() }.ok()?;
    let adapter_luid = luid_key(desc.AdapterLuid);
    let mut reg = ui_comp_registry().lock().unwrap();
    reg.retain(|_, w| w.strong_count() > 0);
    if let Some(existing) = reg.get(&adapter_luid).and_then(Weak::upgrade) {
        if existing.is_alive() {
            return Some(existing);
        }
        reg.remove(&adapter_luid);
    }
    let adapter_base: IDXGIAdapter = adapter.cast().ok()?;
    let (device, context, feature_level) = create_ui_bgra_device(&adapter_base)?;
    let low_end_gpu = feature_level.0 < D3D_FEATURE_LEVEL_10_0.0;
    LOW_END_GPU_DETECTED.store(low_end_gpu, Ordering::Relaxed);
    let multithread: Option<ID3D10Multithread> = device.cast().ok();
    if let Some(ref mt) = multithread {
        unsafe {
            let _ = mt.SetMultithreadProtected(true);
        }
    }
    if let Ok(dxgi_dev) = device.cast::<IDXGIDevice>() {
        unsafe {
            let _ = dxgi_dev.SetGPUThreadPriority(-7);
        }
    }
    if let Ok(dxgi_dev1) = device.cast::<IDXGIDevice1>() {
        unsafe {
            let _ = dxgi_dev1.SetMaximumFrameLatency(1);
        }
    }
    let ui_dev = Arc::new(UiCompD3dDevice {
        adapter_luid,
        device,
        _context: context,
        feature_level,
        low_end_gpu,
        multithread,
    });
    reg.insert(adapter_luid, Arc::downgrade(&ui_dev));
    Some(ui_dev)
}

/// Removes a cached UI Composition device after device loss or removal.
pub fn invalidate_ui_comp_device(adapter_luid: u64) {
    let mut reg = ui_comp_registry().lock().unwrap();
    reg.remove(&adapter_luid);
}

/// Configures `hwnd` for live `Windows.UI.Composition` `CreateBackdropBrush()` sampling on
/// Windows 11 Build 26300+ (DWM extended frame + layered alpha=255 + NonRudeHWND + peek exclusion).
pub(crate) fn enable_host_backdrop_for_hwnd(hwnd: HWND) {
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        let _ = SetPropW(
            hwnd,
            windows::core::w!("NonRudeHWND"),
            Some(HANDLE(std::ptr::dangling_mut())),
        );
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let enable: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_EXCLUDED_FROM_PEEK,
            (&enable as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
    }
}

// ---------- Minimal COM interop for Composition Effects & Clip Geometry ----------

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_C000_000000000046);
const IID_IINSPECTABLE: GUID = GUID::from_u128(0xAF86E2E0_B12D_4C6A_9C5A_D7AA65101E90);
const IID_IGRAPHICS_EFFECT_D2D1_INTEROP: GUID =
    GUID::from_u128(0x2FC57384_A068_44D7_A331_30982FCF7177);
const IID_IGEOMETRY_SOURCE_2D: GUID = GUID::from_u128(0xCAFF7902_670C_4181_A624_DA977203B845);
const IID_IGEOMETRY_SOURCE_2D_INTEROP: GUID =
    GUID::from_u128(0x0657AF73_53FD_47CF_84FF_C8492D2A80A3);
const CLSID_D2D1_GAUSSIAN_BLUR: GUID = GUID::from_u128(0x1FEB6D69_2FE6_4AC9_8C58_1D7F93E7A6A5);
const CLSID_D2D1_SATURATION: GUID = GUID::from_u128(0x5CB2D9CF_327D_459F_A0CE_40C0B2086BF7);

#[repr(C)]
struct IUnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IInspectableVtbl {
    base: IUnknownVtbl,
    get_iids: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut GUID) -> HRESULT,
    get_runtime_class_name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_trust_level: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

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
struct IGeometrySource2DInteropVtbl {
    base: IUnknownVtbl,
    get_geometry: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    try_get_geometry_using_factory:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}

unsafe fn com_add_ref(ptr: *mut c_void) {
    if !ptr.is_null() {
        let vtbl = &**(ptr as *const *const IUnknownVtbl);
        (vtbl.add_ref)(ptr);
    }
}

unsafe fn com_release(ptr: *mut c_void) {
    if !ptr.is_null() {
        let vtbl = &**(ptr as *const *const IUnknownVtbl);
        (vtbl.release)(ptr);
    }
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
                com_release(p);
            }
            for &s in &self.sources {
                com_release(s);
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
        get_iids: insp_get_iids,
        get_runtime_class_name: insp_get_class_name,
        get_trust_level: insp_get_trust_level,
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
    unsafe fn create(
        clsid: GUID,
        props: Vec<*mut c_void>,
        borrowed_sources: &[*mut c_void],
    ) -> *mut c_void {
        let mut sources = Vec::with_capacity(borrowed_sources.len());
        for &src in borrowed_sources {
            if !src.is_null() {
                com_add_ref(src);
                sources.push(src);
            }
        }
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

unsafe extern "system" fn insp_get_iids(_: *mut c_void, c: *mut u32, i: *mut *mut GUID) -> HRESULT {
    if !c.is_null() {
        *c = 0;
    }
    if !i.is_null() {
        *i = std::ptr::null_mut();
    }
    S_OK
}
unsafe extern "system" fn insp_get_class_name(_: *mut c_void, n: *mut *mut c_void) -> HRESULT {
    if !n.is_null() {
        *n = std::ptr::null_mut();
    }
    S_OK
}
unsafe extern "system" fn insp_get_trust_level(_: *mut c_void, t: *mut i32) -> HRESULT {
    if !t.is_null() {
        *t = 0;
    }
    S_OK
}
unsafe extern "system" fn d2d_effect_get_name(_: *mut c_void, n: *mut *mut c_void) -> HRESULT {
    if !n.is_null() {
        *n = std::ptr::null_mut();
    }
    S_OK
}
unsafe extern "system" fn d2d_effect_put_name(_: *mut c_void, _: *mut c_void) -> HRESULT {
    S_OK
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
    let prev = (&*(this as *const D2dEffectNode))
        .refs
        .fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut D2dEffectNode));
    }
    prev - 1
}
unsafe extern "system" fn d2d_interop_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dEffectNode, interop_vtbl));
    d2d_effect_qi(base.cast(), riid, ppv)
}
unsafe extern "system" fn d2d_interop_add_ref(this: *mut c_void) -> u32 {
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dEffectNode, interop_vtbl));
    d2d_effect_add_ref(base.cast())
}
unsafe extern "system" fn d2d_interop_release(this: *mut c_void) -> u32 {
    let base = (this as *mut u8).sub(std::mem::offset_of!(D2dEffectNode, interop_vtbl));
    d2d_effect_release(base.cast())
}
unsafe extern "system" fn d2d_interop_get_effect_id(this: *mut c_void, id: *mut GUID) -> HRESULT {
    if id.is_null() {
        return E_POINTER;
    }
    *id = D2dEffectNode::from_interop(this).clsid;
    S_OK
}
unsafe extern "system" fn d2d_interop_get_named_property_mapping(
    _: *mut c_void,
    _: PCWSTR,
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
unsafe extern "system" fn d2d_interop_get_property_count(this: *mut c_void, c: *mut u32) -> HRESULT {
    if c.is_null() {
        return E_POINTER;
    }
    *c = D2dEffectNode::from_interop(this).props.len() as u32;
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
    let Some(&p) = D2dEffectNode::from_interop(this).props.get(index as usize) else {
        *value = std::ptr::null_mut();
        return E_INVALIDARG;
    };
    com_add_ref(p);
    *value = p;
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
    let Some(&s) = D2dEffectNode::from_interop(this).sources.get(index as usize) else {
        *source = std::ptr::null_mut();
        return E_INVALIDARG;
    };
    com_add_ref(s);
    *source = s;
    S_OK
}
unsafe extern "system" fn d2d_interop_get_source_count(this: *mut c_void, c: *mut u32) -> HRESULT {
    if c.is_null() {
        return E_POINTER;
    }
    *c = D2dEffectNode::from_interop(this).sources.len() as u32;
    S_OK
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
    get_iids: insp_get_iids,
    get_runtime_class_name: insp_get_class_name,
    get_trust_level: insp_get_trust_level,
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

pub(crate) unsafe fn create_d2d_geometry_source(geometry: ID2D1Geometry) -> IGeometrySource2D {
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

unsafe fn pv_f32(v: f32) -> Option<*mut c_void> {
    let insp = PropertyValue::CreateSingle(v).ok()?;
    let pv: windows::Foundation::IPropertyValue = insp.cast().ok()?;
    Some(pv.into_raw())
}
unsafe fn pv_u32(v: u32) -> Option<*mut c_void> {
    let insp = PropertyValue::CreateUInt32(v).ok()?;
    let pv: windows::Foundation::IPropertyValue = insp.cast().ok()?;
    Some(pv.into_raw())
}

/// Builds a live GPU `BackdropBrush` effect graph (`GaussianBlur` -> `Saturation`).
/// When `sigma <= 0.05`, skips the blur node and applies saturation only.
pub(crate) unsafe fn build_host_blur_brush(
    compositor: &Compositor,
    host_bd: &impl Interface,
    sigma: f32,
    saturation: f32,
) -> Option<(CompositionEffectFactory, CompositionEffectBrush)> {
    // Skip multi-pass Gaussian blur on legacy FL 9_x GPUs or <3 GB RAM machines.
    if is_low_end_graphics() && sigma > 0.05 {
        return None;
    }
    let src_param = CompositionEffectSourceParameter::Create(&HSTRING::from("Backdrop")).ok()?;
    let src_iface: IGraphicsEffectSource = src_param.cast().ok()?;
    let src_ptr = src_iface.as_raw();

    let mut blur_node: *mut c_void = std::ptr::null_mut();
    let sat_source = if sigma > 0.05 {
        let p_sigma = pv_f32(sigma)?;
        let p_opt = pv_u32(1)?; // BALANCED
        let p_border = pv_u32(1)?; // HARD
        blur_node = D2dEffectNode::create(
            CLSID_D2D1_GAUSSIAN_BLUR,
            vec![p_sigma, p_opt, p_border],
            &[src_ptr],
        );
        blur_node
    } else {
        src_ptr
    };

    let Some(p_sat) = pv_f32(saturation.clamp(0.0, 2.0)) else {
        if !blur_node.is_null() {
            com_release(blur_node);
        }
        return None;
    };
    let sat_node = D2dEffectNode::create(CLSID_D2D1_SATURATION, vec![p_sat], &[sat_source]);
    if !blur_node.is_null() {
        com_release(blur_node);
    }

    let effect = IGraphicsEffect::from_raw(sat_node);
    let factory = compositor.CreateEffectFactory(&effect).ok()?;
    if let Ok(status) = factory.LoadStatus() {
        if !matches!(
            status,
            CompositionEffectFactoryLoadStatus::Success
                | CompositionEffectFactoryLoadStatus::Pending
        ) {
            return None;
        }
    }
    let brush = factory.CreateBrush().ok()?;
    let bd_brush: CompositionBrush = host_bd.cast().ok()?;
    brush
        .SetSourceParameter(&HSTRING::from("Backdrop"), &bd_brush)
        .ok()?;
    let _ = brush.cast::<ICompositionBrush>().ok()?;
    Some((factory, brush))
}

// ---------- Smooth Palette & Elevation Shadow Math ----------

#[inline]
pub(crate) fn rgb_to_hsl(rgb: u32) -> (f32, f32, f32) {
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

#[inline]
pub(crate) fn smooth_hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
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
    let q = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    (q(r), q(g), q(b))
}

#[inline]
fn srgb_luminance(rgb: u32) -> f32 {
    let chan = |shift: u32| -> f32 {
        let c = ((rgb >> shift) & 0xFF) as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * chan(16) + 0.7152 * chan(8) + 0.0722 * chan(0)
}

#[inline]
fn contrast_ratio(a: u32, b: u32) -> f32 {
    let la = srgb_luminance(a);
    let lb = srgb_luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[inline]
fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}

/// Extracts a readable, vivid wallpaper accent (or cool silver-ice `#C8D4E8` for grey/neutral).
pub(crate) fn smooth_vivid_accent(adaptive_rgb: u32) -> u32 {
    let rgb = adaptive_rgb & 0x00FF_FFFF;
    if rgb == 0 {
        return 0xC8D4E8;
    }
    let (h, s, l) = rgb_to_hsl(rgb);
    if s < 0.06 {
        return 0xC8D4E8;
    }
    let (r, g, b) = smooth_hsl_to_rgb(h, s.clamp(0.55, 0.85), l.clamp(0.60, 0.72));
    let mut out = pack_rgb(r, g, b);
    for _ in 0..8 {
        if contrast_ratio(out, 0x131318) >= 5.0 {
            break;
        }
        let mix_w = |shift: u32| -> u8 {
            let v = ((out >> shift) & 0xFF) as f32;
            (v + (255.0 - v) * 0.08).round().clamp(0.0, 255.0) as u8
        };
        out = pack_rgb(mix_w(16), mix_w(8), mix_w(0));
    }
    out
}

/// Returns Smooth's `(top_rgb, bot_rgb)` 2-stop smoked-obsidian gradient tint carrying a whisper
/// of the wallpaper hue.
pub(crate) fn smooth_obsidian_stops(adaptive_rgb: u32, adaptive_frost: bool) -> (u32, u32) {
    let rgb = adaptive_rgb & 0x00FF_FFFF;
    if !adaptive_frost || rgb == 0 {
        return (0x13151B, 0x0A0B10);
    }
    let (h, s, _) = rgb_to_hsl(rgb);
    if s < 0.06 {
        return (0x13151B, 0x0A0B10);
    }
    let (tr, tg, tb) = smooth_hsl_to_rgb(h, 0.16, 0.085);
    let (br, bg, bb) = smooth_hsl_to_rgb(h, 0.20, 0.052);
    (pack_rgb(tr, tg, tb), pack_rgb(br, bg, bb))
}

/// Returns Smooth's luminous glass rim base color (78% white + 22% vivid wallpaper accent).
pub(crate) fn smooth_rim_rgb(adaptive_rgb: u32, adaptive_frost: bool) -> u32 {
    if !adaptive_frost || (adaptive_rgb & 0x00FF_FFFF) == 0 {
        return 0xE8EEF8;
    }
    let acc = smooth_vivid_accent(adaptive_rgb);
    let mix = |shift: u32| -> u8 {
        let a = ((acc >> shift) & 0xFF) as f32;
        (255.0 * 0.78 + a * 0.22).round().clamp(0.0, 255.0) as u8
    };
    pack_rgb(mix(16), mix(8), mix(0))
}

/// Draws Smooth's 2-layer 3D floating elevation shadow (6 stepped wide soft fall-off fills
/// plus a tight contact shadow directly underneath) onto a Direct2D render target.
pub(crate) fn draw_smooth_pill_shadow(
    target: &ID2D1RenderTarget,
    rect: D2D_RECT_F,
    radius: f32,
    strength: f32,
) {
    let s = strength.clamp(0.0, 1.5);
    if s <= 0.01 {
        return;
    }
    // Wide soft fall-off expanding outward and downward.
    const SOFT_LAYERS: [(f32, f32, f32); 6] = [
        (11.0, 5.5, 0.032),
        (9.0, 4.8, 0.044),
        (7.0, 4.2, 0.058),
        (5.0, 3.6, 0.072),
        (3.2, 3.0, 0.088),
        (1.6, 2.5, 0.105),
    ];
    for &(expand, dy, alpha) in &SOFT_LAYERS {
        let col = D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: (alpha * s).clamp(0.0, 1.0),
        };
        if let Ok(brush) = unsafe { target.CreateSolidColorBrush(&col, None) } {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: rect.left - expand,
                    top: rect.top - expand * 0.45 + dy,
                    right: rect.right + expand,
                    bottom: rect.bottom + expand * 0.75 + dy,
                },
                radiusX: radius + expand,
                radiusY: radius + expand,
            };
            unsafe {
                target.FillRoundedRectangle(&rr, &brush);
            }
        }
    }
    // Tight contact shadow directly underneath the pill edge.
    let contact_col = D2D1_COLOR_F {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: (0.28 * s).clamp(0.0, 0.65),
    };
    if let Ok(brush) = unsafe { target.CreateSolidColorBrush(&contact_col, None) } {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.left - 0.5,
                top: rect.top + 1.5,
                right: rect.right + 0.5,
                bottom: rect.bottom + 2.2,
            },
            radiusX: radius + 0.5,
            radiusY: radius + 0.5,
        };
        unsafe {
            target.FillRoundedRectangle(&rr, &brush);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsl_round_trip_and_smooth_palette_invariants() {
        for hex in [0x336699u32, 0xFFCC00, 0x10FF80, 0x7F7F7F, 0xD76689] {
            let (h, s, l) = rgb_to_hsl(hex);
            let (r, g, b) = smooth_hsl_to_rgb(h, s, l);
            let back = pack_rgb(r, g, b);
            assert_eq!(back, hex, "round-trip mismatch for 0x{hex:06X}");
        }
        assert_eq!(smooth_vivid_accent(0), 0xC8D4E8);
        assert_eq!(smooth_vivid_accent(0x808080), 0xC8D4E8);
        for hue_rgb in [0x2244AA, 0xAA2233, 0x0A7A4E, 0x8A3AB9] {
            let acc = smooth_vivid_accent(hue_rgb);
            assert!(contrast_ratio(acc, 0x131318) >= 5.0);
        }
        let (top, bot) = smooth_obsidian_stops(0x10AA66, true);
        assert!(srgb_luminance(top) > srgb_luminance(bot));
        assert!(srgb_luminance(top) < 0.05);
        assert_eq!(smooth_obsidian_stops(0xFF0000, false), (0x13151B, 0x0A0B10));

        let rim = smooth_rim_rgb(0x10AA66, true);
        assert!(srgb_luminance(rim) > 0.72);
        assert_eq!(smooth_rim_rgb(0x10AA66, false), 0xE8EEF8);
    }

    #[test]
    fn ui_comp_device_is_distinct_from_media_shared_device() {
        let Some(ui1) = acquire_ui_comp_device() else {
            return;
        };
        let ui2 = acquire_ui_comp_device().expect("reuse ui comp device");
        assert_eq!(Interface::as_raw(&ui1.device), Interface::as_raw(&ui2.device));

        if let Some(media) = crate::gpu_shared::acquire_primary_hardware() {
            assert_ne!(
                Interface::as_raw(&ui1.device),
                Interface::as_raw(&media.device),
                "UI composition device must never share media video ID3D11Device"
            );
        }

        let luid = ui1.adapter_luid;
        invalidate_ui_comp_device(luid);
        let ui3 = acquire_ui_comp_device().expect("recreate ui comp device after invalidate");
        assert_ne!(Interface::as_raw(&ui1.device), Interface::as_raw(&ui3.device));
    }
}
