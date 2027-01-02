//! D3D11 device domains and the 3-tier presentation pipeline:
//! 1. DirectComposition native NV12 swapchain (zero 3D shader passes when neutral)
//! 2. Precompiled minimal D3D11 pixel shader + source-capped swapchain
//! 3. Legacy D3D11 VideoProcessor fallback

use crate::capability;
use litewall_core::adaptive::{classify_hardware, HardwareFacts, HardwareTier};
use litewall_core::settings::VisualSettings;
use litewall_core::traits::ResourceIdentity;
use litewall_core::{Error, Json, Result};
use litewall_win::error::{hr, require};
use litewall_win::OwnedHandle;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{Interface, BOOL, GUID, HRESULT, PCSTR};
use windows::Win32::Foundation::{HANDLE, HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
    D3D_FEATURE_LEVEL_9_1, D3D_FEATURE_LEVEL_9_2, D3D_FEATURE_LEVEL_9_3,
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_SRV_DIMENSION_TEXTURE2D,
    D3D_SRV_DIMENSION_TEXTURE2DARRAY,
};
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionDevice, IDCompositionScaleTransform, IDCompositionTarget, IDCompositionTransform,
    IDCompositionVisual, COMPOSITIONOBJECT_READ, COMPOSITIONOBJECT_WRITE,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_UNSPECIFIED, DXGI_COLOR_SPACE_TYPE,
    DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P601, DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709,
    DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_FORMAT_R32G32_FLOAT,
    DXGI_FORMAT_R8G8_UNORM, DXGI_FORMAT_R8_UNORM, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIAdapter3, IDXGIDevice, IDXGIDevice1, IDXGIDevice3,
    IDXGIFactory2, IDXGIFactoryMedia, IDXGISwapChain1, IDXGISwapChain2, IDXGISwapChain3,
    DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, DXGI_MWA_NO_ALT_ENTER,
    DXGI_PRESENT_DO_NOT_WAIT, DXGI_PRESENT_PARAMETERS, DXGI_PRESENT_TEST, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_CHAIN_FLAG_YUV_VIDEO,
    DXGI_SWAP_EFFECT, DXGI_SWAP_EFFECT_DISCARD, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

fn dcomp_module() -> usize {
    static MOD: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *MOD.get_or_init(|| unsafe {
        LoadLibraryW(windows::core::w!("dcomp.dll"))
            .map(|h| h.0 as usize)
            .unwrap_or(0)
    })
}

fn dcomp_create_device(dxgi_device: &IDXGIDevice) -> windows::core::Result<IDCompositionDevice> {
    type CreateDevFn = unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *const GUID,
        *mut *mut core::ffi::c_void,
    ) -> HRESULT;
    static FN_ADDR: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let addr = *FN_ADDR.get_or_init(|| unsafe {
        let m = dcomp_module();
        if m == 0 {
            0
        } else {
            GetProcAddress(
                HMODULE(m as *mut core::ffi::c_void),
                PCSTR(c"DCompositionCreateDevice".as_ptr().cast()),
            )
            .map(|p| p as usize)
            .unwrap_or(0)
        }
    });
    if addr == 0 {
        return Err(windows::core::Error::from_hresult(HRESULT(
            0x8000_4001u32 as i32,
        )));
    }
    let mut out = core::ptr::null_mut();
    let f: CreateDevFn = unsafe { std::mem::transmute(addr) };
    let res = unsafe { f(dxgi_device.as_raw(), &IDCompositionDevice::IID, &mut out) };
    if res.is_err() || out.is_null() {
        Err(windows::core::Error::from_hresult(if res.is_err() {
            res
        } else {
            HRESULT(0x8000_4005u32 as i32)
        }))
    } else {
        Ok(unsafe { IDCompositionDevice::from_raw(out) })
    }
}

fn dcomp_create_surface_handle(access: u32) -> windows::core::Result<HANDLE> {
    type CreateSurfFn =
        unsafe extern "system" fn(u32, *const core::ffi::c_void, *mut HANDLE) -> HRESULT;
    static FN_ADDR: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let addr = *FN_ADDR.get_or_init(|| unsafe {
        let m = dcomp_module();
        if m == 0 {
            0
        } else {
            GetProcAddress(
                HMODULE(m as *mut core::ffi::c_void),
                PCSTR(c"DCompositionCreateSurfaceHandle".as_ptr().cast()),
            )
            .map(|p| p as usize)
            .unwrap_or(0)
        }
    });
    if addr == 0 {
        return Err(windows::core::Error::from_hresult(HRESULT(
            0x8000_4001u32 as i32,
        )));
    }
    let mut out = HANDLE::default();
    let f: CreateSurfFn = unsafe { std::mem::transmute(addr) };
    let res = unsafe { f(access, core::ptr::null(), &mut out) };
    if res.is_err() || out.is_invalid() || out.0.is_null() {
        Err(windows::core::Error::from_hresult(if res.is_err() {
            res
        } else {
            HRESULT(0x8000_4005u32 as i32)
        }))
    } else {
        Ok(out)
    }
}

pub fn is_budget_unavailable_hr(hr: i32) -> bool {
    let code = hr as u32;
    matches!(code, 0x8876_086A | 0x887A_0004 | 0x8000_4001)
}

pub fn crossfade_eased_alpha(elapsed_ticks: i64, duration_ticks: i64) -> f32 {
    if duration_ticks <= 0 {
        return 1.0;
    }
    let t = (elapsed_ticks.max(0) as f64 / duration_ticks as f64).clamp(0.0, 1.0);
    (t * t * t * (t * (t * 6.0 - 15.0) + 10.0)) as f32
}

mod shaders {
    #![allow(dead_code)]
    include!(concat!(env!("OUT_DIR"), "/shaders.rs"));
}

pub const DXGI_STATUS_OCCLUDED_HR: i32 = 0x087A_0001;
pub const DXGI_ERROR_WAS_STILL_DRAWING_HR: i32 = 0x887A_000Au32 as i32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentBackend {
    DirectCompNv12,
    Shader,
    VideoProcessor,
}

impl PresentBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            PresentBackend::DirectCompNv12 => "directcomp-nv12",
            PresentBackend::Shader => "d3d11-shader",
            PresentBackend::VideoProcessor => "video-processor",
        }
    }
}

pub fn feature_level_name(level: D3D_FEATURE_LEVEL) -> &'static str {
    if level == D3D_FEATURE_LEVEL_11_1 {
        "11_1"
    } else if level == D3D_FEATURE_LEVEL_11_0 {
        "11_0"
    } else if level == D3D_FEATURE_LEVEL_10_1 {
        "10_1"
    } else if level == D3D_FEATURE_LEVEL_10_0 {
        "10_0"
    } else if level == D3D_FEATURE_LEVEL_9_3 {
        "9_3"
    } else if level == D3D_FEATURE_LEVEL_9_2 {
        "9_2"
    } else if level == D3D_FEATURE_LEVEL_9_1 {
        "9_1"
    } else {
        "other"
    }
}

#[derive(Debug, Clone)]
pub struct VideoFormat {
    pub width: u32,
    pub height: u32,
    pub coded_width: u32,
    pub coded_height: u32,
    pub rate: u32,
    pub denominator: u32,
    pub profile: u32,
    pub yuv_matrix: u32,
    pub nominal_range: u32,
    pub rotation: u32,
    pub is_bgra: bool,
    pub is_sw_nv12: bool,
    pub codec: windows::core::GUID,
    pub source: RECT,
    pub json: Json,
}

impl VideoFormat {
    pub fn is_software(&self) -> bool {
        self.is_bgra || self.is_sw_nv12
    }
}

impl Default for VideoFormat {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            coded_width: 0,
            coded_height: 0,
            rate: 0,
            denominator: 0,
            profile: 0,
            yuv_matrix: 0,
            nominal_range: 0,
            rotation: 0,
            is_bgra: false,
            is_sw_nv12: false,
            codec: windows::core::GUID::zeroed(),
            source: RECT::default(),
            json: Json::object(),
        }
    }
}

struct StreamInputGuard {
    stream: [D3D11_VIDEO_PROCESSOR_STREAM; 1],
}

impl StreamInputGuard {
    fn new(input: ID3D11VideoProcessorInputView) -> Self {
        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM::default();
        stream.Enable = BOOL(1);
        stream.pInputSurface = core::mem::ManuallyDrop::new(Some(input));
        Self { stream: [stream] }
    }
}

impl Drop for StreamInputGuard {
    fn drop(&mut self) {
        unsafe {
            core::mem::ManuallyDrop::drop(&mut self.stream[0].pInputSurface);
        }
    }
}

pub struct AdapterDomain {
    pub identity: ResourceIdentity,
    pub adapter_luid: u64,
    pub shared_gpu: Option<Arc<litewall_win::gpu_shared::SharedD3dDevice>>,
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub video_device: Option<ID3D11VideoDevice>,
    pub video_context: Option<ID3D11VideoContext>,
    pub adapter: IDXGIAdapter1,
    pub manager: Option<IMFDXGIDeviceManager>,
    pub budget_event: OwnedHandle,
    pub low_memory: OwnedHandle,
    /// `IDXGIAdapter3` needs a WDDM 2.0+ driver. Older GPUs (e.g. WDDM 1.x) lack it,
    /// so the memory-budget machinery is optional and playback never depends on it.
    budget_adapter: Option<IDXGIAdapter3>,
    budget_cookie: u32,
    budget_registered: bool,
    pub adapter_name: String,
    pub feature_level: D3D_FEATURE_LEVEL,
    pub is_warp: bool,
    pub relaxed_ownership: bool,
    pub supports_nv12_srv: bool,
    pub supports_sw_nv12_planes: bool,
    pub supports_dcomp_nv12: bool,
    pub vp_nv12_supported: bool,
    pub vp_filter_mask: u32,
    pub vp_rotation_supported: bool,
    pub dedicated_vram_mb: u64,
    pub shared_mem_mb: u64,
    pub hw_h264_1080p: bool,
    pub hardware_facts: HardwareFacts,
    pub hardware_tier: HardwareTier,
}

// Device and video interfaces are free-threaded; the immediate/video contexts
// are only touched by the media-owner thread after handoff, so shared Arc use is
// limited to identity, lifetime and serialized presentation bookkeeping.
unsafe impl Send for AdapterDomain {}
unsafe impl Sync for AdapterDomain {}

pub(crate) fn create_d3d_device_for_adapter(
    adapter: &windows::Win32::Graphics::Dxgi::IDXGIAdapter,
    flags: D3D11_CREATE_DEVICE_FLAG,
) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext, D3D_FEATURE_LEVEL)> {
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
        unsafe {
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                windows::Win32::Foundation::HMODULE::default(),
                flags,
                levels,
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut actual),
                Some(&mut context),
            )
        }?;
        match (device, context) {
            (Some(d), Some(c)) => Ok((d, c, actual)),
            _ => Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                0x8000_4005u32 as i32,
            ))),
        }
    };
    try_create(Some(&LEVELS)).or_else(|_| try_create(None))
}

pub(crate) fn create_warp_d3d_device(
    flags: D3D11_CREATE_DEVICE_FLAG,
) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext, D3D_FEATURE_LEVEL)> {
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
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                flags,
                levels,
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut actual),
                Some(&mut context),
            )
        }?;
        match (device, context) {
            (Some(d), Some(c)) => Ok((d, c, actual)),
            _ => Err(windows::core::Error::from_hresult(HRESULT(
                0x8000_4005u32 as i32,
            ))),
        }
    };
    try_create(Some(&LEVELS)).or_else(|_| try_create(None))
}

fn format_supports_sample(device: &ID3D11Device, fmt: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT) -> bool {
    unsafe { device.CheckFormatSupport(fmt) }
        .is_ok_and(|sup| (sup & D3D11_FORMAT_SUPPORT_SHADER_SAMPLE.0 as u32) != 0)
}

pub(crate) fn probe_sw_nv12_planes(device: &ID3D11Device, level: D3D_FEATURE_LEVEL) -> bool {
    level.0 >= D3D_FEATURE_LEVEL_10_0.0
        && format_supports_sample(device, DXGI_FORMAT_R8_UNORM)
        && format_supports_sample(device, DXGI_FORMAT_R8G8_UNORM)
}

pub(crate) fn probe_nv12_srv(device: &ID3D11Device, level: D3D_FEATURE_LEVEL) -> bool {
    if !probe_sw_nv12_planes(device, level) {
        return false;
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: 16,
        Height: 16,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_NV12,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut tex = None;
    if unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex)) }.is_err() {
        return false;
    }
    let Some(tex) = tex else {
        return false;
    };
    VideoPresenter::create_nv12_srv_pair(device, &tex, 1, 0).is_ok()
}

fn create_nv12_media_swapchain(
    factory: &IDXGIFactory2,
    device: &windows::core::IUnknown,
    swap_size: (u32, u32),
    extra_flags: DXGI_SWAP_CHAIN_FLAG,
) -> Result<(IDXGISwapChain1, DXGI_SWAP_CHAIN_FLAG, OwnedHandle)> {
    let media_factory: IDXGIFactoryMedia = factory
        .cast()
        .or_else(|_| hr(unsafe { CreateDXGIFactory1() }, "DXGI media factory"))?;
    let access = (COMPOSITIONOBJECT_READ | COMPOSITIONOBJECT_WRITE) as u32;
    let raw_handle = hr(
        dcomp_create_surface_handle(access),
        "dcomp surface handle",
    )?;
    let surface_handle =
        OwnedHandle::new(raw_handle).ok_or_else(|| Error::new("dcomp surface handle"))?;
    let flags = DXGI_SWAP_CHAIN_FLAG(DXGI_SWAP_CHAIN_FLAG_YUV_VIDEO.0 | extra_flags.0);
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: swap_size.0,
        Height: swap_size.1,
        Format: DXGI_FORMAT_NV12,
        Stereo: BOOL(0),
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: DXGI_ALPHA_MODE_UNSPECIFIED,
        Flags: flags.0 as u32,
    };
    let swap = hr(
        unsafe {
            media_factory.CreateSwapChainForCompositionSurfaceHandle(
                device,
                Some(surface_handle.get()),
                &desc,
                None,
            )
        },
        "dcomp nv12 swapchain",
    )?;
    Ok((swap, flags, surface_handle))
}

fn probe_dcomp_nv12(adapter: &IDXGIAdapter1, device: &ID3D11Device, level: D3D_FEATURE_LEVEL) -> bool {
    if level.0 < D3D_FEATURE_LEVEL_10_0.0 {
        return false;
    }
    let Ok(dxgi_device) = device.cast::<IDXGIDevice>() else {
        return false;
    };
    let Ok(dcomp) = dcomp_create_device(&dxgi_device) else {
        return false;
    };
    let Ok(factory) = (unsafe { adapter.GetParent::<IDXGIFactory2>() }) else {
        return false;
    };
    let Ok(device_unknown) = device.cast::<windows::core::IUnknown>() else {
        return false;
    };
    let Ok((swap, _, surface_handle)) = create_nv12_media_swapchain(
        &factory,
        &device_unknown,
        (64, 64),
        DXGI_SWAP_CHAIN_FLAG(0),
    ) else {
        return false;
    };
    if unsafe { swap.GetBuffer::<ID3D11Texture2D>(0) }.is_err() {
        return false;
    }
    let Ok(swap3) = swap.cast::<IDXGISwapChain3>() else {
        return false;
    };
    if unsafe { swap3.SetColorSpace1(DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709) }.is_err() {
        return false;
    }
    unsafe { dcomp.CreateSurfaceFromHandle(surface_handle.get()) }.is_ok()
}

pub(crate) fn probe_dcomp_nv12_cached(
    adapter_luid: u64,
    adapter: &IDXGIAdapter1,
    device: &ID3D11Device,
    level: D3D_FEATURE_LEVEL,
) -> bool {
    if level.0 < D3D_FEATURE_LEVEL_10_0.0 {
        return false;
    }
    static CACHE: OnceLock<Mutex<HashMap<u64, bool>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if adapter_luid != 0 {
        if let Ok(guard) = cache.lock() {
            if let Some(&cached) = guard.get(&adapter_luid) {
                return cached;
            }
        }
    }
    let supported = probe_dcomp_nv12(adapter, device, level);
    if adapter_luid != 0 {
        if let Ok(mut guard) = cache.lock() {
            guard.insert(adapter_luid, supported);
        }
    }
    supported
}

fn probe_vp_nv12(video_device: &Option<ID3D11VideoDevice>) -> (bool, u32, bool) {
    let Some(video_device) = video_device.as_ref() else {
        return (false, 0, false);
    };
    let mut desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
        InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        InputFrameRate: DXGI_RATIONAL {
            Numerator: 30,
            Denominator: 1,
        },
        InputWidth: 64,
        InputHeight: 64,
        OutputFrameRate: DXGI_RATIONAL {
            Numerator: 30,
            Denominator: 1,
        },
        OutputWidth: 64,
        OutputHeight: 64,
        Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
    };
    let enumerator = match unsafe { video_device.CreateVideoProcessorEnumerator(&desc) } {
        Ok(enumerator) => enumerator,
        Err(_) => {
            desc.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
            let Ok(enumerator) = (unsafe { video_device.CreateVideoProcessorEnumerator(&desc) })
            else {
                return (false, 0, false);
            };
            enumerator
        }
    };
    let in_sup = unsafe { enumerator.CheckVideoProcessorFormat(DXGI_FORMAT_NV12) }.unwrap_or(0);
    let out_sup =
        unsafe { enumerator.CheckVideoProcessorFormat(DXGI_FORMAT_B8G8R8A8_UNORM) }.unwrap_or(0);
    if (in_sup & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT.0 as u32) == 0
        || (out_sup & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT.0 as u32) == 0
    {
        return (false, 0, false);
    }
    let mut caps = D3D11_VIDEO_PROCESSOR_CAPS::default();
    if unsafe { enumerator.GetVideoProcessorCaps(&mut caps) }.is_err() {
        return (true, 0, false);
    }
    let rotation_supported =
        (caps.FeatureCaps & D3D11_VIDEO_PROCESSOR_FEATURE_CAPS_ROTATION.0 as u32) != 0;
    const FILTERS: [D3D11_VIDEO_PROCESSOR_FILTER; 5] = [
        D3D11_VIDEO_PROCESSOR_FILTER_BRIGHTNESS,
        D3D11_VIDEO_PROCESSOR_FILTER_CONTRAST,
        D3D11_VIDEO_PROCESSOR_FILTER_SATURATION,
        D3D11_VIDEO_PROCESSOR_FILTER_HUE,
        D3D11_VIDEO_PROCESSOR_FILTER_EDGE_ENHANCEMENT,
    ];
    let mut filter_mask = 0u32;
    for (index, filter) in FILTERS.iter().enumerate() {
        if filter_cap_supported(caps.FilterCaps, *filter)
            && unsafe { enumerator.GetVideoProcessorFilterRange(*filter) }.is_ok()
        {
            filter_mask |= 1u32 << index;
        }
    }
    (true, filter_mask, rotation_supported)
}

impl AdapterDomain {
    pub fn owning_adapter(window: windows::Win32::Foundation::HWND) -> Result<IDXGIAdapter1> {
        if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(window)) }.as_bool() {
            return Err(Error::new("live output window required"));
        }
        let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY) };
        litewall_win::mapping::dxgi_output_owner(monitor)
    }

    pub fn owning_adapter_with_fallback(
        window: windows::Win32::Foundation::HWND,
    ) -> Result<(IDXGIAdapter1, bool)> {
        if let Ok(adapter) = Self::owning_adapter(window) {
            return Ok((adapter, false));
        }
        if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(window)) }.as_bool() {
            return Err(Error::new("live output window required"));
        }
        let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory1 =
            hr(unsafe { CreateDXGIFactory1() }, "DXGI factory")?;
        let mut first_any: Option<IDXGIAdapter1> = None;
        for index in 0..16u32 {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
                break;
            };
            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            if (desc.Flags & windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) == 0 {
                return Ok((adapter, true));
            }
            if first_any.is_none() {
                first_any = Some(adapter);
            }
        }
        first_any
            .map(|a| (a, true))
            .ok_or_else(|| Error::new("no DXGI adapter available for overlay"))
    }

    pub fn new(adapter: IDXGIAdapter1, identity: ResourceIdentity) -> Result<Self> {
        Self::new_for_overlay(adapter, identity, false, false)
    }

    pub fn new_with_options(
        adapter: IDXGIAdapter1,
        identity: ResourceIdentity,
        disable_dcomp_nv12: bool,
    ) -> Result<Self> {
        Self::new_for_overlay(adapter, identity, disable_dcomp_nv12, false)
    }

    pub fn new_for_overlay(
        adapter: IDXGIAdapter1,
        identity: ResourceIdentity,
        disable_dcomp_nv12: bool,
        relaxed_ownership: bool,
    ) -> Result<Self> {
        require(
            identity.id != 0 && identity.generation != 0,
            "valid owning adapter lease",
        )?;
        let desc = hr(unsafe { adapter.GetDesc1() }, "adapter description")?;
        let adapter_luid = litewall_win::mapping::luid(desc.AdapterLuid);
        let adapter_name = litewall_win::strings::to_utf8_lossy(&desc.Description);
        let budget_adapter: Option<IDXGIAdapter3> = adapter.cast().ok();
        let budget_event = OwnedHandle::new(hr(
            unsafe { windows::Win32::System::Threading::CreateEventW(None, false, false, None) },
            "resource events",
        )?)
        .ok_or_else(|| Error::new("resource notifications"))?;
        let low_memory = OwnedHandle::new(hr(
            unsafe {
                windows::Win32::System::Memory::CreateMemoryResourceNotification(
                    windows::Win32::System::Memory::LowMemoryResourceNotification,
                )
            },
            "resource notifications",
        )?)
        .ok_or_else(|| Error::new("resource notifications"))?;
        let mut is_warp = false;
        let (shared_gpu, device, context, feature_level) =
            match litewall_win::gpu_shared::acquire_for_adapter(&adapter) {
                Ok(shared) => {
                    let dev = shared.device.clone();
                    let ctx = shared.context.clone();
                    let fl = shared.feature_level;
                    (Some(shared), dev, ctx, fl)
                }
                Err(_) => {
                    let (dev, ctx, fl) = create_warp_d3d_device(D3D11_CREATE_DEVICE_BGRA_SUPPORT)
                        .map_err(|error| {
                            Error::new(format!(
                                "D3D11 video device HRESULT={}",
                                error.code().0 as u32
                            ))
                        })?;
                    is_warp = true;
                    (None, dev, ctx, fl)
                }
            };
        let (adapter, budget_adapter) = if is_warp {
            let warp_adapter = device
                .cast::<IDXGIDevice>()
                .and_then(|dxgi_dev| unsafe { dxgi_dev.GetAdapter() })
                .and_then(|a| a.cast::<IDXGIAdapter1>())
                .unwrap_or(adapter);
            (warp_adapter, None)
        } else {
            (adapter, budget_adapter)
        };
        let adapter_name = if is_warp {
            format!("WARP Software Rasterizer ({adapter_name})")
        } else {
            adapter_name
        };
        if let Ok(multithread) = device.cast::<ID3D10Multithread>() {
            unsafe {
                let _ = multithread.SetMultithreadProtected(true);
            }
        }
        // Keep background wallpaper rendering below foreground apps & games and cap queued GPU frames.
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
        let video_device: Option<ID3D11VideoDevice> = device.cast().ok();
        let video_context: Option<ID3D11VideoContext> = context.cast().ok();
        let (vp_nv12_supported, vp_filter_mask, vp_rotation_supported) =
            probe_vp_nv12(&video_device);
        let manager = if video_device.is_some() {
            let mut token = 0u32;
            let mut created: Option<IMFDXGIDeviceManager> = None;
            if unsafe { MFCreateDXGIDeviceManager(&mut token, &mut created) }.is_ok() {
                created.filter(|mgr| unsafe { mgr.ResetDevice(&device, token) }.is_ok())
            } else {
                None
            }
        } else {
            None
        };
        let budget_cookie = budget_adapter.as_ref().and_then(|adapter3| {
            unsafe {
                adapter3.RegisterVideoMemoryBudgetChangeNotificationEvent(budget_event.get())
            }
            .ok()
        });
        let supports_sw_nv12_planes = probe_sw_nv12_planes(&device, feature_level);
        let supports_nv12_srv = probe_nv12_srv(&device, feature_level);
        let supports_dcomp_nv12 = if is_warp || disable_dcomp_nv12 {
            false
        } else {
            probe_dcomp_nv12_cached(adapter_luid, &adapter, &device, feature_level)
        };
        let hw_h264_1080p = capability::probe_hw_h264_1080p(&video_device);
        let (logical_cpus, total_ram_mb) = capability::system_cpu_and_ram();
        let (fl_major, fl_minor) = capability::feature_level_parts(feature_level);
        let adapter_desc_for_facts = unsafe { adapter.GetDesc1() }.unwrap_or(desc);
        let dedicated_vram_mb = (adapter_desc_for_facts.DedicatedVideoMemory as u64) / (1024 * 1024);
        let shared_mem_mb = (adapter_desc_for_facts.SharedSystemMemory as u64) / (1024 * 1024);
        let hardware_facts = HardwareFacts {
            logical_cpus,
            total_ram_mb,
            dedicated_vram_mb,
            shared_mem_mb,
            feature_level_major: fl_major,
            feature_level_minor: fl_minor,
            is_warp,
            supports_dcomp_nv12,
            supports_nv12_srv,
            hw_h264_1080p,
        };
        let hardware_tier = classify_hardware(&hardware_facts);
        let domain = Self {
            identity,
            adapter_luid,
            shared_gpu,
            device,
            context,
            video_device,
            video_context,
            adapter,
            manager,
            budget_event,
            low_memory,
            budget_adapter,
            budget_cookie: budget_cookie.unwrap_or(0),
            budget_registered: budget_cookie.is_some(),
            adapter_name,
            feature_level,
            is_warp,
            relaxed_ownership,
            supports_nv12_srv,
            supports_sw_nv12_planes,
            supports_dcomp_nv12,
            vp_nv12_supported,
            vp_filter_mask,
            vp_rotation_supported,
            dedicated_vram_mb,
            shared_mem_mb,
            hw_h264_1080p,
            hardware_facts,
            hardware_tier,
        };
        domain.check_budget()?;
        Ok(domain)
    }

    pub fn lock_context(&self) -> Option<litewall_win::gpu_shared::D3dContextGuard<'_>> {
        self.shared_gpu.as_ref().map(|g| g.lock_context())
    }

    pub fn trim(&self) {
        if self.shared_gpu.is_some() {
            let _guard = self.lock_context();
            unsafe {
                self.context.Flush();
            }
            litewall_win::gpu_shared::trim_device_only(&self.device);
        } else {
            unsafe {
                self.context.ClearState();
                self.context.Flush();
            }
            if let Ok(dxgi) = self.device.cast::<IDXGIDevice3>() {
                unsafe { dxgi.Trim() };
            }
        }
    }

    pub fn complete(&self, query: Option<&ID3D11Query>) -> Result<bool> {
        let Some(query) = query else {
            return Ok(true);
        };
        let _guard = self.lock_context();
        let mut finished = BOOL(0);
        hr(
            unsafe {
                self.context.GetData(
                    query,
                    Some(&mut finished as *mut BOOL as *mut core::ffi::c_void),
                    std::mem::size_of::<BOOL>() as u32,
                    D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32,
                )
            },
            "GPU completion",
        )?;
        Ok(finished.as_bool())
    }

    pub fn owns(&self, window: windows::Win32::Foundation::HWND) -> bool {
        if self.is_warp || self.relaxed_ownership {
            return unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(window)) }
                .as_bool();
        }
        let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY) };
        for index in 0..16u32 {
            let Ok(output) = (unsafe { self.adapter.EnumOutputs(index) }) else {
                return false;
            };
            let Ok(desc) = (unsafe { output.GetDesc() }) else {
                return false;
            };
            if desc.AttachedToDesktop.as_bool() && desc.Monitor == monitor {
                return true;
            }
        }
        false
    }

    pub fn gpu_memory(&self) -> Json {
        let mut result = Json::object();
        for group in [
            DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
            DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
        ] {
            let mut info = windows::Win32::Graphics::Dxgi::DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            let key = if group == DXGI_MEMORY_SEGMENT_GROUP_LOCAL {
                "local_bytes"
            } else {
                "nonlocal_bytes"
            };
            result.set(
                key,
                if self.budget_adapter.as_ref().is_some_and(|adapter3| {
                    unsafe { adapter3.QueryVideoMemoryInfo(0, group, &mut info) }.is_ok()
                }) {
                    Json::Number(info.CurrentUsage as f64)
                } else {
                    Json::Null
                },
            );
        }
        result
    }

    pub fn check_vram_budget(&self) -> Result<()> {
        // Budget telemetry requires WDDM 2.0+; older drivers skip the check
        // rather than aborting playback.
        let Some(adapter3) = self.budget_adapter.as_ref() else {
            return Ok(());
        };
        for group in [
            DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
            DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
        ] {
            let mut info = windows::Win32::Graphics::Dxgi::DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            if unsafe { adapter3.QueryVideoMemoryInfo(0, group, &mut info) }.is_err() {
                continue;
            }
            require(
                info.Budget == 0 || info.CurrentUsage <= info.Budget,
                "graphics budget exceeded; static poster required",
            )?;
        }
        Ok(())
    }

    pub fn check_budget(&self) -> Result<()> {
        self.check_vram_budget()?;
        let pressure = litewall_win::session::read_memory_pressure(self.low_memory.get());
        require(
            !pressure.is_critical(),
            "system low-memory state; static poster required",
        )?;
        Ok(())
    }
}

impl Drop for AdapterDomain {
    fn drop(&mut self) {
        if self.budget_registered {
            if let Some(adapter3) = self.budget_adapter.as_ref() {
                unsafe {
                    adapter3.UnregisterVideoMemoryBudgetChangeNotification(self.budget_cookie);
                }
            }
        }
        if unsafe { self.device.GetDeviceRemovedReason().is_err() } {
            litewall_win::gpu_shared::invalidate(self.adapter_luid);
        }
        if self.shared_gpu.is_some() {
            let _guard = self.lock_context();
            unsafe {
                self.context.Flush();
            }
            litewall_win::gpu_shared::trim_device_only(&self.device);
        } else {
            unsafe {
                self.context.ClearState();
                self.context.Flush();
            }
            self.trim();
        }
    }
}

pub fn filter_cap_supported(filter_caps: u32, filter: D3D11_VIDEO_PROCESSOR_FILTER) -> bool {
    let bit = filter.0 as u32;
    bit < 32 && (filter_caps & (1u32 << bit)) != 0
}

fn unrotate_rect(base_src: RECT, oriented: RECT, rot_w: i32, rot_h: i32, rotation: u32) -> RECT {
    match rotation {
        90 => RECT {
            left: base_src.left + oriented.top,
            top: base_src.top + (rot_w - oriented.right),
            right: base_src.left + oriented.bottom,
            bottom: base_src.top + (rot_w - oriented.left),
        },
        180 => RECT {
            left: base_src.left + (rot_w - oriented.right),
            top: base_src.top + (rot_h - oriented.bottom),
            right: base_src.left + (rot_w - oriented.left),
            bottom: base_src.top + (rot_h - oriented.top),
        },
        270 => RECT {
            left: base_src.left + (rot_h - oriented.bottom),
            top: base_src.top + oriented.left,
            right: base_src.left + (rot_h - oriented.top),
            bottom: base_src.top + oriented.right,
        },
        _ => RECT {
            left: base_src.left + oriented.left,
            top: base_src.top + oriented.top,
            right: base_src.left + oriented.right,
            bottom: base_src.top + oriented.bottom,
        },
    }
}

pub fn compute_fit_rects(
    base_src: RECT,
    span_crop: Option<RECT>,
    out_w: u32,
    out_h: u32,
    fit: &str,
    rotation: u32,
) -> (RECT, RECT) {
    let target = RECT {
        left: 0,
        top: 0,
        right: out_w as i32,
        bottom: out_h as i32,
    };
    let mut destination = target;
    let base_w = (base_src.right - base_src.left).max(1);
    let base_h = (base_src.bottom - base_src.top).max(1);
    let swap_axes = matches!(rotation, 90 | 270);
    let (rot_w, rot_h) = if swap_axes {
        (base_h, base_w)
    } else {
        (base_w, base_h)
    };
    let mut oriented = if let Some(crop) = span_crop {
        let l = (i64::from(rot_w) * i64::from(crop.left.clamp(0, 9_999)) / 10_000) as i32;
        let t = (i64::from(rot_h) * i64::from(crop.top.clamp(0, 9_999)) / 10_000) as i32;
        let r = (i64::from(rot_w) * i64::from(crop.right.clamp(crop.left + 1, 10_000)) / 10_000)
            as i32;
        let b = (i64::from(rot_h) * i64::from(crop.bottom.clamp(crop.top + 1, 10_000)) / 10_000)
            as i32;
        RECT {
            left: l.clamp(0, rot_w - 1),
            top: t.clamp(0, rot_h - 1),
            right: r.clamp(l + 1, rot_w),
            bottom: b.clamp(t + 1, rot_h),
        }
    } else {
        RECT {
            left: 0,
            top: 0,
            right: rot_w,
            bottom: rot_h,
        }
    };
    let orient_w = (oriented.right - oriented.left).max(1);
    let orient_h = (oriented.bottom - oriented.top).max(1);
    let source_width = f64::from(orient_w);
    let source_height = f64::from(orient_h);
    let mut scale = f64::from(out_w) / source_width;
    if fit == "fit" {
        scale = scale.min(f64::from(out_h) / source_height);
        let width = ((source_width * scale).round() as i32).max(1);
        let height = ((source_height * scale).round() as i32).max(1);
        destination.left = (out_w as i32 - width) / 2;
        destination.top = (out_h as i32 - height) / 2;
        destination.right = destination.left + width;
        destination.bottom = destination.top + height;
    } else if fit == "fill" {
        scale = scale.max(f64::from(out_h) / source_height);
        let width = ((f64::from(out_w) / scale).round() as i32).clamp(1, orient_w);
        let height = ((f64::from(out_h) / scale).round() as i32).clamp(1, orient_h);
        oriented.left += (orient_w - width) / 2;
        oriented.top += (orient_h - height) / 2;
        oriented.right = oriented.left + width;
        oriented.bottom = oriented.top + height;
    } else if fit == "center" {
        let out_wi = out_w as i32;
        let out_hi = out_h as i32;
        let copy_w = orient_w.min(out_wi).max(1);
        let copy_h = orient_h.min(out_hi).max(1);
        oriented.left += (orient_w - copy_w) / 2;
        oriented.top += (orient_h - copy_h) / 2;
        oriented.right = oriented.left + copy_w;
        oriented.bottom = oriented.top + copy_h;
        destination.left = (out_wi - copy_w) / 2;
        destination.top = (out_hi - copy_h) / 2;
        destination.right = destination.left + copy_w;
        destination.bottom = destination.top + copy_h;
    }
    let source = unrotate_rect(base_src, oriented, rot_w, rot_h, rotation);
    (source, destination)
}

/// Computes the smallest swapchain pixel dimensions that preserve 100% of the
/// source detail without upscaling into a higher-DPI/higher-res backbuffer.
pub fn compute_swapchain_size(
    base_src: RECT,
    span_crop: Option<RECT>,
    win_w: u32,
    win_h: u32,
    fit: &str,
    rotation: u32,
    even_align: bool,
) -> (u32, u32) {
    let win_w = win_w.max(2);
    let win_h = win_h.max(2);
    if base_src.right <= base_src.left || base_src.bottom <= base_src.top {
        return if even_align {
            ((win_w & !1).max(2), (win_h & !1).max(2))
        } else {
            (win_w, win_h)
        };
    }
    let (source, dest) = compute_fit_rects(base_src, span_crop, win_w, win_h, fit, rotation);
    let raw_w = (source.right - source.left).max(1) as u32;
    let raw_h = (source.bottom - source.top).max(1) as u32;
    let (crop_w, crop_h) = if matches!(rotation, 90 | 270) {
        (raw_h, raw_w)
    } else {
        (raw_w, raw_h)
    };
    let (mut out_w, mut out_h) = if fit == "fit" || fit == "center" {
        let dst_w = f64::from((dest.right - dest.left).max(1));
        let dst_h = f64::from((dest.bottom - dest.top).max(1));
        let scale = (f64::from(crop_w) / dst_w)
            .max(f64::from(crop_h) / dst_h)
            .min(1.0);
        (
            (f64::from(win_w) * scale).round() as u32,
            (f64::from(win_h) * scale).round() as u32,
        )
    } else {
        (crop_w.min(win_w), crop_h.min(win_h))
    };
    if even_align {
        out_w = (out_w & !1).max(2);
        out_h = (out_h & !1).max(2);
    } else {
        out_w = out_w.max(2);
        out_h = out_h.max(2);
    }
    (out_w.min(win_w), out_h.min(win_h))
}

/// Clamps a DirectComposition NV12 copy box against both source texture and destination
/// swapchain dimensions with even alignment so `CopySubresourceRegion` never writes past
/// the backbuffer bounds.
pub(crate) fn clamp_dcomp_copy_box(
    dbox: D3D11_BOX,
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Option<D3D11_BOX> {
    let right_max = src_w & !1;
    let bottom_max = src_h & !1;
    let dst_w_even = dst_w & !1;
    let dst_h_even = dst_h & !1;
    if right_max < 2 || bottom_max < 2 || dst_w_even < 2 || dst_h_even < 2 {
        return None;
    }
    let left = (dbox.left & !1).min(right_max - 2);
    let top = (dbox.top & !1).min(bottom_max - 2);
    let right = (dbox.right & !1)
        .min(right_max)
        .min(left.saturating_add(dst_w_even));
    let bottom = (dbox.bottom & !1)
        .min(bottom_max)
        .min(top.saturating_add(dst_h_even));
    if right <= left || bottom <= top {
        return None;
    }
    Some(D3D11_BOX {
        left,
        top,
        front: 0,
        right,
        bottom,
        back: 1,
    })
}

pub fn validate_nv12_planes(
    buf_len: usize,
    width: u32,
    height: u32,
    stride: usize,
) -> Option<(u32, u32, usize, usize)> {
    validate_nv12_planes_with_coded_height(buf_len, width, height, 0, stride)
}

pub fn validate_nv12_planes_with_coded_height(
    buf_len: usize,
    width: u32,
    height: u32,
    coded_height: u32,
    stride: usize,
) -> Option<(u32, u32, usize, usize)> {
    let even_w = width & !1;
    let even_h = height & !1;
    if even_w < 2 || even_h < 2 || stride < even_w as usize {
        return None;
    }
    let uv_rows = (even_h / 2) as usize;
    let uv_bytes = stride.checked_mul(uv_rows)?;
    let max_coded_h = (even_h + 63) & !63;
    let resolved_coded_h = if coded_height >= even_h && (coded_height & 1) == 0 {
        coded_height
    } else if coded_height == 0 {
        let inferred = buf_len
            .checked_mul(2)
            .and_then(|n| n.checked_div(stride.checked_mul(3)?))
            .unwrap_or(0) as u32;
        let exact = stride
            .checked_mul(inferred as usize)
            .and_then(|y| y.checked_mul(3))
            .is_some_and(|t| t / 2 == buf_len);
        if exact && inferred >= even_h && inferred <= max_coded_h && (inferred & 1) == 0 {
            inferred
        } else {
            even_h
        }
    } else {
        even_h
    };
    let y_bytes = stride.checked_mul(resolved_coded_h as usize)?;
    let needed = y_bytes.checked_add(uv_bytes)?;
    if buf_len < needed {
        return None;
    }
    Some((even_w, even_h, y_bytes, y_bytes))
}

pub fn compute_shader_src_rect(src: RECT, tex_w: u32, tex_h: u32, is_nv12: bool) -> [f32; 4] {
    let tw = f32::from(tex_w.max(1) as u16).max(tex_w as f32);
    let th = f32::from(tex_h.max(1) as u16).max(tex_h as f32);
    let inset = if is_nv12 { 1.0 } else { 0.5 };
    let left = src.left as f32 / tw;
    let top = src.top as f32 / th;
    let right_px = if src.right < tex_w as i32 {
        (src.right as f32 - inset).max(src.left as f32 + 1.0)
    } else {
        src.right as f32
    };
    let bottom_px = if src.bottom < tex_h as i32 {
        (src.bottom as f32 - inset).max(src.top as f32 + 1.0)
    } else {
        src.bottom as f32
    };
    let w = (right_px / tw - left).max(1.0 / tw);
    let h = (bottom_px / th - top).max(1.0 / th);
    [left, top, w, h]
}

#[allow(clippy::too_many_arguments)]
pub fn compute_scaled_swapchain_size(
    base_src: RECT,
    span_crop: Option<RECT>,
    win_w: u32,
    win_h: u32,
    fit: &str,
    rotation: u32,
    even_align: bool,
    scale_pct: u32,
    max_w: u32,
    max_h: u32,
) -> (u32, u32) {
    let (base_w, base_h) =
        compute_swapchain_size(base_src, span_crop, win_w, win_h, fit, rotation, even_align);
    if scale_pct >= 100 && (max_w == 0 || max_h == 0) {
        return (base_w, base_h);
    }
    let mut s = (scale_pct.clamp(50, 100) as f64) / 100.0;
    if max_w > 0 && max_h > 0 {
        let (cap_w, cap_h) = if base_h > base_w {
            (max_h, max_w)
        } else {
            (max_w, max_h)
        };
        s = s
            .min(f64::from(cap_w) / f64::from(base_w.max(1)))
            .min(f64::from(cap_h) / f64::from(base_h.max(1)))
            .min(1.0);
    }
    let min_w = 320u32.min(base_w);
    let min_h = 180u32.min(base_h);
    let mut out_w = ((f64::from(base_w) * s).round() as u32).clamp(min_w, base_w);
    let mut out_h = ((f64::from(base_h) * s).round() as u32).clamp(min_h, base_h);
    if even_align {
        out_w = (out_w & !1).max(2).min(base_w);
        out_h = (out_h & !1).max(2).min(base_h);
    } else {
        out_w = out_w.max(2);
        out_h = out_h.max(2);
    }
    (out_w, out_h)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct QuadVertex {
    pos: [f32; 2],
    uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct ShaderParams {
    src_rect: [f32; 4],
    dst_rect: [f32; 4],
    color_params: [f32; 4],
    extra: [f32; 4],
    mode: [f32; 4],
}

struct ShaderPipeline {
    vs: ID3D11VertexShader,
    layout: ID3D11InputLayout,
    vb: ID3D11Buffer,
    cb: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    rasterizer: ID3D11RasterizerState,
    ps_nv12_fast: Option<ID3D11PixelShader>,
    ps_nv12_visual: Option<ID3D11PixelShader>,
    ps_nv12_sharp: Option<ID3D11PixelShader>,
    ps_nv12_crossfade: Option<ID3D11PixelShader>,
    ps_bgra_fast: Option<ID3D11PixelShader>,
    ps_bgra_visual: Option<ID3D11PixelShader>,
    ps_bgra_sharp: Option<ID3D11PixelShader>,
    ps_bgra_crossfade: Option<ID3D11PixelShader>,
    last_params: Option<ShaderParams>,
}

impl ShaderPipeline {
    fn new(device: &ID3D11Device) -> Result<Self> {
        let mut vs = None;
        hr(
            unsafe { device.CreateVertexShader(shaders::VS_QUAD, None, Some(&mut vs)) },
            "shader VS",
        )?;
        let vs = vs.ok_or_else(|| Error::new("shader VS"))?;
        let layout_desc = [
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: PCSTR(c"POSITION".as_ptr().cast()),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 0,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: PCSTR(c"TEXCOORD".as_ptr().cast()),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 8,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
        ];
        let mut layout = None;
        hr(
            unsafe { device.CreateInputLayout(&layout_desc, shaders::VS_QUAD, Some(&mut layout)) },
            "shader input layout",
        )?;
        let layout = layout.ok_or_else(|| Error::new("shader input layout"))?;

        const VERTS: [QuadVertex; 3] = [
            QuadVertex {
                pos: [-1.0, -1.0],
                uv: [0.0, 1.0],
            },
            QuadVertex {
                pos: [-1.0, 3.0],
                uv: [0.0, -1.0],
            },
            QuadVertex {
                pos: [3.0, -1.0],
                uv: [2.0, 1.0],
            },
        ];
        let vb_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of_val(&VERTS) as u32,
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
            StructureByteStride: 0,
        };
        let vb_data = D3D11_SUBRESOURCE_DATA {
            pSysMem: VERTS.as_ptr().cast(),
            SysMemPitch: 0,
            SysMemSlicePitch: 0,
        };
        let mut vb = None;
        hr(
            unsafe { device.CreateBuffer(&vb_desc, Some(&vb_data), Some(&mut vb)) },
            "shader vertex buffer",
        )?;
        let vb = vb.ok_or_else(|| Error::new("shader vertex buffer"))?;

        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<ShaderParams>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
            StructureByteStride: 0,
        };
        let mut cb = None;
        hr(
            unsafe { device.CreateBuffer(&cb_desc, None, Some(&mut cb)) },
            "shader constant buffer",
        )?;
        let cb = cb.ok_or_else(|| Error::new("shader constant buffer"))?;

        let samp_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MipLODBias: 0.0,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            BorderColor: [0.0; 4],
            MinLOD: 0.0,
            MaxLOD: f32::MAX,
        };
        let mut sampler = None;
        hr(
            unsafe { device.CreateSamplerState(&samp_desc, Some(&mut sampler)) },
            "shader sampler",
        )?;
        let sampler = sampler.ok_or_else(|| Error::new("shader sampler"))?;

        let rast_desc = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            FrontCounterClockwise: BOOL(0),
            DepthBias: 0,
            DepthBiasClamp: 0.0,
            SlopeScaledDepthBias: 0.0,
            DepthClipEnable: BOOL(1),
            ScissorEnable: BOOL(0),
            MultisampleEnable: BOOL(0),
            AntialiasedLineEnable: BOOL(0),
        };
        let mut rasterizer = None;
        hr(
            unsafe { device.CreateRasterizerState(&rast_desc, Some(&mut rasterizer)) },
            "shader rasterizer",
        )?;
        let rasterizer = rasterizer.ok_or_else(|| Error::new("shader rasterizer"))?;

        Ok(Self {
            vs,
            layout,
            vb,
            cb,
            sampler,
            rasterizer,
            ps_nv12_fast: None,
            ps_nv12_visual: None,
            ps_nv12_sharp: None,
            ps_nv12_crossfade: None,
            ps_bgra_fast: None,
            ps_bgra_visual: None,
            ps_bgra_sharp: None,
            ps_bgra_crossfade: None,
            last_params: None,
        })
    }

    fn ensure_ps<'a>(
        device: &ID3D11Device,
        slot: &'a mut Option<ID3D11PixelShader>,
        bytecode: &[u8],
    ) -> Result<&'a ID3D11PixelShader> {
        if slot.is_none() {
            let mut ps = None;
            hr(
                unsafe { device.CreatePixelShader(bytecode, None, Some(&mut ps)) },
                "pixel shader",
            )?;
            *slot = ps;
        }
        slot.as_ref().ok_or_else(|| Error::new("pixel shader"))
    }

    fn resolve_ps(
        &mut self,
        device: &ID3D11Device,
        is_nv12: bool,
        sharpness_nonzero: bool,
        neutral: bool,
        crossfade: bool,
    ) -> Result<ID3D11PixelShader> {
        if is_nv12 {
            let shader = if crossfade {
                Self::ensure_ps(device, &mut self.ps_nv12_crossfade, shaders::PS_NV12_CROSSFADE)?
            } else if sharpness_nonzero {
                Self::ensure_ps(device, &mut self.ps_nv12_sharp, shaders::PS_NV12_SHARP)?
            } else if !neutral {
                Self::ensure_ps(device, &mut self.ps_nv12_visual, shaders::PS_NV12_VISUAL)?
            } else {
                Self::ensure_ps(device, &mut self.ps_nv12_fast, shaders::PS_NV12_FAST)?
            };
            return Ok(shader.clone());
        }
        let created = if crossfade {
            Self::ensure_ps(device, &mut self.ps_bgra_crossfade, shaders::PS_BGRA_CROSSFADE).cloned()
        } else if sharpness_nonzero {
            Self::ensure_ps(device, &mut self.ps_bgra_sharp, shaders::PS_BGRA_SHARP).cloned()
        } else if !neutral {
            Self::ensure_ps(device, &mut self.ps_bgra_visual, shaders::PS_BGRA_VISUAL).cloned()
        } else {
            Self::ensure_ps(device, &mut self.ps_bgra_fast, shaders::PS_BGRA_FAST).cloned()
        };
        match created {
            Ok(shader) => Ok(shader),
            Err(_) => Ok(
                Self::ensure_ps(device, &mut self.ps_bgra_fast, shaders::PS_BGRA_FAST)?.clone(),
            ),
        }
    }
}

struct DCompState {
    device: IDCompositionDevice,
    target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    _surface: windows::core::IUnknown,
    _surface_handle: OwnedHandle,
    scale: IDCompositionScaleTransform,
}

enum SwapChainVariant {
    FlipWaitable(DXGI_SWAP_EFFECT, DXGI_SWAP_CHAIN_FLAG),
    FlipNoWaitable(DXGI_SWAP_EFFECT),
    LegacyDiscard,
}

fn create_hwnd_swapchain(
    factory: &IDXGIFactory2,
    device: &windows::core::IUnknown,
    window: HWND,
    width: u32,
    height: u32,
) -> Result<(IDXGISwapChain1, DXGI_SWAP_EFFECT, DXGI_SWAP_CHAIN_FLAG)> {
    let variants = [
        SwapChainVariant::FlipWaitable(
            DXGI_SWAP_EFFECT_FLIP_DISCARD,
            DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
        ),
        SwapChainVariant::FlipWaitable(
            DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
        ),
        SwapChainVariant::FlipNoWaitable(DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL),
        SwapChainVariant::LegacyDiscard,
    ];
    let mut last_err = None;
    for variant in variants {
        let (effect, flags, buffers, alpha) = match variant {
            SwapChainVariant::FlipWaitable(eff, fl) => (eff, fl, 2, DXGI_ALPHA_MODE_IGNORE),
            SwapChainVariant::FlipNoWaitable(eff) => {
                (eff, DXGI_SWAP_CHAIN_FLAG(0), 2, DXGI_ALPHA_MODE_IGNORE)
            }
            SwapChainVariant::LegacyDiscard => (
                DXGI_SWAP_EFFECT_DISCARD,
                DXGI_SWAP_CHAIN_FLAG(0),
                1,
                DXGI_ALPHA_MODE_UNSPECIFIED,
            ),
        };
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: BOOL(0),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: buffers,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: effect,
            AlphaMode: alpha,
            Flags: flags.0 as u32,
        };
        match unsafe { factory.CreateSwapChainForHwnd(device, window, &desc, None, None) } {
            Ok(swap) => return Ok((swap, effect, flags)),
            Err(err) => last_err = Some(err),
        }
    }
    let err = last_err.unwrap_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(-1)));
    Err(Error::new(format!(
        "host swapchain HRESULT={}",
        err.code().0 as u32
    )))
}

fn create_dcomp_nv12_swapchain(
    domain: &AdapterDomain,
    factory: &IDXGIFactory2,
    window: HWND,
    swap_size: (u32, u32),
    win_size: (u32, u32),
    color_space: DXGI_COLOR_SPACE_TYPE,
) -> Result<(IDXGISwapChain1, DXGI_SWAP_CHAIN_FLAG, DCompState)> {
    let (swap_w, swap_h) = swap_size;
    let (win_w, win_h) = win_size;
    let dxgi_device: IDXGIDevice = domain
        .device
        .cast()
        .map_err(|e| Error::new(format!("dxgi device HRESULT={}", e.code().0 as u32)))?;
    let dcomp: IDCompositionDevice = hr(dcomp_create_device(&dxgi_device), "dcomp device")?;
    let target = hr(
        unsafe { dcomp.CreateTargetForHwnd(window, true) },
        "dcomp target",
    )?;
    let visual = hr(unsafe { dcomp.CreateVisual() }, "dcomp visual")?;
    let scale = hr(unsafe { dcomp.CreateScaleTransform() }, "dcomp scale")?;
    let device_unknown: windows::core::IUnknown = domain
        .device
        .cast()
        .map_err(|e| Error::new(format!("dcomp unknown HRESULT={}", e.code().0 as u32)))?;

    let (swap, chosen_flags, surface_handle) = create_nv12_media_swapchain(
        factory,
        &device_unknown,
        swap_size,
        DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
    )
    .or_else(|_| {
        create_nv12_media_swapchain(factory, &device_unknown, swap_size, DXGI_SWAP_CHAIN_FLAG(0))
    })?;
    let swap3: IDXGISwapChain3 = swap
        .cast()
        .map_err(|e| Error::new(format!("swapchain3 HRESULT={}", e.code().0 as u32)))?;
    hr(
        unsafe { swap3.SetColorSpace1(color_space) },
        "nv12 colorspace",
    )?;
    let surface = hr(
        unsafe { dcomp.CreateSurfaceFromHandle(surface_handle.get()) },
        "dcomp surface from handle",
    )?;
    unsafe {
        let _ = scale.SetScaleX2(win_w as f32 / swap_w as f32);
        let _ = scale.SetScaleY2(win_h as f32 / swap_h as f32);
        if let Ok(t) = scale.cast::<IDCompositionTransform>() {
            let _ = visual.SetTransform(&t);
        }
    }
    hr(unsafe { visual.SetContent(&surface) }, "dcomp content")?;
    hr(unsafe { target.SetRoot(&visual) }, "dcomp root")?;
    hr(unsafe { dcomp.Commit() }, "dcomp commit")?;
    Ok((
        swap,
        chosen_flags,
        DCompState {
            device: dcomp,
            target,
            _visual: visual,
            _surface: surface,
            _surface_handle: surface_handle,
            scale,
        },
    ))
}

fn yuv_color_space(format: &VideoFormat) -> DXGI_COLOR_SPACE_TYPE {
    let bt601 = format.yuv_matrix == MFVideoTransferMatrix_BT601.0 as u32;
    let full = format.nominal_range == MFNominalRange_0_255.0 as u32;
    match (bt601, full) {
        (true, true) => DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P601,
        (true, false) => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601,
        (false, true) => DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709,
        (false, false) => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
    }
}

pub struct VideoPresenter {
    pub domain: Arc<AdapterDomain>,
    pub window: HWND,
    pub backend: PresentBackend,
    pub swap: Option<IDXGISwapChain1>,
    pub swap_effect: DXGI_SWAP_EFFECT,
    pub swap_flags: DXGI_SWAP_CHAIN_FLAG,
    pub buffer_count: u32,
    pub latency_swap: Option<IDXGISwapChain2>,
    pub capacity: Option<OwnedHandle>,
    pub backbuffer: Option<ID3D11Texture2D>,
    // Tier 1: DirectComposition
    dcomp: Option<DCompState>,
    dcomp_box: D3D11_BOX,
    // Tier 2: Precompiled Shader
    shader: Option<ShaderPipeline>,
    rtv: Option<ID3D11RenderTargetView>,
    nv12_srv_tex: Option<ID3D11Texture2D>,
    nv12_srv_size: (u32, u32),
    nv12_srv_pair: Option<(ID3D11ShaderResourceView, ID3D11ShaderResourceView)>,
    cached_srv_array_tex: Option<ID3D11Texture2D>,
    cached_srv_slices: Vec<Option<(ID3D11ShaderResourceView, ID3D11ShaderResourceView)>>,
    // Tier 3: Legacy VideoProcessor + shared BGRA staging texture
    pub enumerator: Option<ID3D11VideoProcessorEnumerator>,
    pub processor: Option<ID3D11VideoProcessor>,
    pub output_view: Option<ID3D11VideoProcessorOutputView>,
    pub staging_tex: Option<ID3D11Texture2D>,
    pub staging_srv: Option<ID3D11ShaderResourceView>,
    pub staging_input_view: Option<ID3D11VideoProcessorInputView>,
    pub staging_size: (u32, u32),
    staging_dynamic: bool,
    sw_nv12_y_tex: Option<ID3D11Texture2D>,
    sw_nv12_y_srv: Option<ID3D11ShaderResourceView>,
    sw_nv12_uv_tex: Option<ID3D11Texture2D>,
    sw_nv12_uv_srv: Option<ID3D11ShaderResourceView>,
    sw_nv12_size: (u32, u32),
    cached_array_tex: Option<ID3D11Texture2D>,
    cached_input_views: Vec<Option<ID3D11VideoProcessorInputView>>,
    flip_scratch: Vec<u8>,
    transition_prev_tex: Option<ID3D11Texture2D>,
    transition_prev_srv: Option<ID3D11ShaderResourceView>,
    transition_start_ticks: Option<i64>,
    transition_duration_ticks: i64,
    transition_alpha: f32,
    pub completion_query: ID3D11Query,
    pub width: u32,
    pub height: u32,
    pub swap_width: u32,
    pub swap_height: u32,
    render_scale_pct: u32,
    max_swap_size: (u32, u32),
    pub fit: String,
    pub user_rotation: u16,
    pub span_crop: Option<RECT>,
    pub last_format: VideoFormat,
    pub last_visual: VisualSettings,
    pub rotation_supported: bool,
    pub decoder_array_size: u32,
    pub filter_mask: u32,
    pub active_filters: u32,
    pub filter_ranges: [D3D11_VIDEO_PROCESSOR_FILTER_RANGE; 5],
}

impl VideoPresenter {
    pub fn new(domain: Arc<AdapterDomain>, window: HWND) -> Result<Self> {
        require(
            domain.owns(window),
            "presenter must use output-owning device domain",
        )?;
        let mut bounds = RECT::default();
        hr(
            unsafe { GetClientRect(window, &mut bounds) },
            "present bounds",
        )?;
        let width = (bounds.right.max(2)) as u32;
        let height = (bounds.bottom.max(2)) as u32;
        let query_desc = D3D11_QUERY_DESC {
            Query: D3D11_QUERY_EVENT,
            MiscFlags: 0,
        };
        let mut query = None;
        hr(
            unsafe { domain.device.CreateQuery(&query_desc, Some(&mut query)) },
            "sample completion query",
        )?;
        let completion_query = query.ok_or_else(|| Error::new("sample completion query"))?;
        Ok(Self {
            domain,
            window,
            backend: PresentBackend::Shader,
            swap: None,
            swap_effect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            swap_flags: DXGI_SWAP_CHAIN_FLAG(0),
            buffer_count: 2,
            latency_swap: None,
            capacity: None,
            backbuffer: None,
            dcomp: None,
            dcomp_box: D3D11_BOX::default(),
            shader: None,
            rtv: None,
            nv12_srv_tex: None,
            nv12_srv_size: (0, 0),
            nv12_srv_pair: None,
            cached_srv_array_tex: None,
            cached_srv_slices: Vec::new(),
            enumerator: None,
            processor: None,
            output_view: None,
            staging_tex: None,
            staging_srv: None,
            staging_input_view: None,
            staging_size: (0, 0),
            staging_dynamic: false,
            sw_nv12_y_tex: None,
            sw_nv12_y_srv: None,
            sw_nv12_uv_tex: None,
            sw_nv12_uv_srv: None,
            sw_nv12_size: (0, 0),
            cached_array_tex: None,
            cached_input_views: Vec::new(),
            flip_scratch: Vec::new(),
            transition_prev_tex: None,
            transition_prev_srv: None,
            transition_start_ticks: None,
            transition_duration_ticks: 0,
            transition_alpha: 1.0,
            completion_query,
            width,
            height,
            swap_width: 0,
            swap_height: 0,
            render_scale_pct: 100,
            max_swap_size: (0, 0),
            fit: "fill".into(),
            user_rotation: 0,
            span_crop: None,
            last_format: VideoFormat::default(),
            last_visual: VisualSettings::default(),
            rotation_supported: true,
            decoder_array_size: 0,
            filter_mask: 0x1F,
            active_filters: 0,
            filter_ranges: [D3D11_VIDEO_PROCESSOR_FILTER_RANGE::default(); 5],
        })
    }

    fn extract_waitable(
        swap: &IDXGISwapChain1,
        flags: DXGI_SWAP_CHAIN_FLAG,
    ) -> (Option<IDXGISwapChain2>, Option<OwnedHandle>) {
        if (flags.0 & DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0) == 0 {
            return (None, None);
        }
        let Ok(swap2) = swap.cast::<IDXGISwapChain2>() else {
            return (None, None);
        };
        if unsafe { swap2.SetMaximumFrameLatency(1) }.is_err() {
            return (None, None);
        }
        let handle = OwnedHandle::new(unsafe { swap2.GetFrameLatencyWaitableObject() });
        if handle.is_some() {
            (Some(swap2), handle)
        } else {
            (None, None)
        }
    }

    pub fn transition_active(&self) -> bool {
        self.transition_prev_srv.is_some() && self.transition_duration_ticks > 0
    }

    pub fn transition_started(&self) -> bool {
        self.transition_start_ticks.is_some()
    }

    pub fn clear_transition_state(&mut self) {
        self.transition_prev_srv = None;
        self.transition_prev_tex = None;
        self.transition_start_ticks = None;
        self.transition_duration_ticks = 0;
        self.transition_alpha = 1.0;
        if self.backend != PresentBackend::Shader {
            self.nv12_srv_pair = None;
            self.nv12_srv_tex = None;
            self.nv12_srv_size = (0, 0);
        }
        if let Some(shader) = self.shader.as_mut() {
            shader.last_params = None;
        }
    }

    pub fn capture_transition_snapshot(&mut self, duration_ms: u32) -> bool {
        self.clear_transition_state();
        if duration_ms == 0 || self.swap_width == 0 || self.swap_height == 0 {
            return false;
        }
        let duration_ms = duration_ms.min(litewall_core::settings::MAX_TRANSITION_MS);
        let Some(backbuffer) = self.backbuffer.clone() else {
            return false;
        };

        let result: Result<(ID3D11Texture2D, ID3D11ShaderResourceView)> = (|| {
            if self.backend != PresentBackend::DirectCompNv12 {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: self.swap_width,
                    Height: self.swap_height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                };
                let mut tex = None;
                hr(
                    unsafe { self.domain.device.CreateTexture2D(&desc, None, Some(&mut tex)) },
                    "transition snapshot BGRA",
                )?;
                let tex = tex.ok_or_else(|| Error::new("transition snapshot BGRA"))?;
                {
                    let _gpu_lock = self.domain.lock_context();
                    unsafe {
                        self.domain.context.CopyResource(&tex, &backbuffer);
                    }
                }
                let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_SRV {
                            MostDetailedMip: 0,
                            MipLevels: 1,
                        },
                    },
                };
                let mut srv = None;
                hr(
                    unsafe {
                        self.domain
                            .device
                            .CreateShaderResourceView(&tex, Some(&srv_desc), Some(&mut srv))
                    },
                    "transition snapshot SRV",
                )?;
                let srv = srv.ok_or_else(|| Error::new("transition snapshot SRV"))?;
                Ok((tex, srv))
            } else {
                require(self.domain.supports_nv12_srv, "NV12 SRV unavailable")?;
                if self.shader.is_none() {
                    self.shader = Some(ShaderPipeline::new(&self.domain.device)?);
                }
                if self.nv12_srv_tex.is_none()
                    || self.nv12_srv_size != (self.swap_width, self.swap_height)
                {
                    self.nv12_srv_pair = None;
                    self.nv12_srv_tex = None;
                    let sdesc = D3D11_TEXTURE2D_DESC {
                        Width: self.swap_width,
                        Height: self.swap_height,
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: DXGI_FORMAT_NV12,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Usage: D3D11_USAGE_DEFAULT,
                        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                        CPUAccessFlags: 0,
                        MiscFlags: 0,
                    };
                    let mut nv12_tex = None;
                    hr(
                        unsafe {
                            self.domain
                                .device
                                .CreateTexture2D(&sdesc, None, Some(&mut nv12_tex))
                        },
                        "transition NV12 scratch",
                    )?;
                    let nv12_tex =
                        nv12_tex.ok_or_else(|| Error::new("transition NV12 scratch"))?;
                    let pair =
                        Self::create_nv12_srv_pair(&self.domain.device, &nv12_tex, 1, 0)?;
                    self.nv12_srv_tex = Some(nv12_tex);
                    self.nv12_srv_pair = Some(pair);
                    self.nv12_srv_size = (self.swap_width, self.swap_height);
                }
                let src_nv12 = self.nv12_srv_tex.as_ref().unwrap();
                {
                    let _gpu_lock = self.domain.lock_context();
                    unsafe {
                        self.domain.context.CopySubresourceRegion(
                            src_nv12,
                            0,
                            0,
                            0,
                            0,
                            &backbuffer,
                            0,
                            None,
                        );
                    }
                }
                let (srv_y, srv_uv) = self.nv12_srv_pair.clone().unwrap();
                let snap_w = self.swap_width.min(self.width.max(2));
                let snap_h = self.swap_height.min(self.height.max(2));
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: snap_w,
                    Height: snap_h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                };
                let mut tex = None;
                hr(
                    unsafe { self.domain.device.CreateTexture2D(&desc, None, Some(&mut tex)) },
                    "transition snapshot target",
                )?;
                let tex = tex.ok_or_else(|| Error::new("transition snapshot target"))?;
                let rtv_desc = D3D11_RENDER_TARGET_VIEW_DESC {
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_RTV { MipSlice: 0 },
                    },
                };
                let mut snap_rtv = None;
                hr(
                    unsafe {
                        self.domain
                            .device
                            .CreateRenderTargetView(&tex, Some(&rtv_desc), Some(&mut snap_rtv))
                    },
                    "transition snapshot RTV",
                )?;
                let snap_rtv = snap_rtv.ok_or_else(|| Error::new("transition snapshot RTV"))?;
                let bt601 = if self.last_format.yuv_matrix == MFVideoTransferMatrix_BT601.0 as u32
                {
                    1.0
                } else {
                    0.0
                };
                let full = if self.last_format.nominal_range == MFNominalRange_0_255.0 as u32 {
                    1.0
                } else {
                    0.0
                };
                let mut bb_desc = D3D11_TEXTURE2D_DESC::default();
                unsafe { backbuffer.GetDesc(&mut bb_desc) };
                let bb_w = bb_desc.Width.max(1) as f32;
                let bb_h = bb_desc.Height.max(1) as f32;
                let snap_src_w = (self.swap_width as f32 / bb_w).clamp(0.0, 1.0);
                let snap_src_h = (self.swap_height as f32 / bb_h).clamp(0.0, 1.0);
                let params = ShaderParams {
                    src_rect: [0.0, 0.0, snap_src_w, snap_src_h],
                    dst_rect: [0.0, 0.0, 1.0, 1.0],
                    color_params: [0.0; 4],
                    extra: [
                        0.0,
                        1.0 / self.swap_width.max(1) as f32,
                        1.0 / self.swap_height.max(1) as f32,
                        1.0,
                    ],
                    mode: [0.0, bt601, full, 0.0],
                };
                let shader = self.shader.as_mut().unwrap();
                let ps = ShaderPipeline::ensure_ps(
                    &self.domain.device,
                    &mut shader.ps_nv12_fast,
                    shaders::PS_NV12_FAST,
                )?
                .clone();
                let ctx = &self.domain.context;
                shader.last_params = Some(params);
                let vp = [D3D11_VIEWPORT {
                    TopLeftX: 0.0,
                    TopLeftY: 0.0,
                    Width: snap_w as f32,
                    Height: snap_h as f32,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                }];
                let stride = std::mem::size_of::<QuadVertex>() as u32;
                let offset = 0u32;
                {
                    let _gpu_lock = self.domain.lock_context();
                    unsafe {
                        ctx.OMSetBlendState(None, None, 0xFFFF_FFFF);
                        ctx.OMSetDepthStencilState(None, 0);
                        ctx.GSSetShader(None, None);
                        ctx.HSSetShader(None, None);
                        ctx.DSSetShader(None, None);
                        ctx.RSSetScissorRects(None);
                        ctx.UpdateSubresource(
                            &shader.cb,
                            0,
                            None,
                            (&params as *const ShaderParams).cast(),
                            0,
                            0,
                        );
                        ctx.OMSetRenderTargets(Some(&[Some(snap_rtv)]), None);
                        ctx.RSSetViewports(Some(&vp));
                        ctx.RSSetState(&shader.rasterizer);
                        ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                        ctx.IASetInputLayout(&shader.layout);
                        ctx.IASetVertexBuffers(
                            0,
                            1,
                            Some(&Some(shader.vb.clone())),
                            Some(&stride),
                            Some(&offset),
                        );
                        ctx.VSSetShader(&shader.vs, None);
                        ctx.PSSetShader(&ps, None);
                        ctx.PSSetConstantBuffers(0, Some(&[Some(shader.cb.clone())]));
                        ctx.PSSetSamplers(0, Some(&[Some(shader.sampler.clone())]));
                        ctx.PSSetShaderResources(0, Some(&[Some(srv_y), Some(srv_uv), None]));
                        ctx.Draw(3, 0);
                        ctx.PSSetShaderResources(0, Some(&[None, None, None]));
                        ctx.OMSetRenderTargets(None, None);
                    }
                }
                let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_SRV {
                            MostDetailedMip: 0,
                            MipLevels: 1,
                        },
                    },
                };
                let mut srv = None;
                hr(
                    unsafe {
                        self.domain
                            .device
                            .CreateShaderResourceView(&tex, Some(&srv_desc), Some(&mut srv))
                    },
                    "transition snapshot SRV",
                )?;
                let srv = srv.ok_or_else(|| Error::new("transition snapshot SRV"))?;
                Ok((tex, srv))
            }
        })();

        match result {
            Ok((tex, srv)) => {
                self.transition_prev_tex = Some(tex);
                self.transition_prev_srv = Some(srv);
                self.transition_start_ticks = None;
                self.transition_duration_ticks = i64::from(duration_ms) * 10_000;
                self.transition_alpha = 0.0;
                true
            }
            Err(_) => {
                self.clear_transition_state();
                false
            }
        }
    }

    pub fn seed_transition_snapshot_from_bgra(
        &mut self,
        bgra: &[u8],
        width: u32,
        height: u32,
        duration_ms: u32,
    ) -> bool {
        self.clear_transition_state();
        let expected = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        if duration_ms == 0 || width == 0 || height == 0 || bgra.len() < expected {
            return false;
        }
        let duration_ms = duration_ms.min(litewall_core::settings::MAX_TRANSITION_MS);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: bgra.as_ptr().cast(),
            SysMemPitch: width.saturating_mul(4),
            SysMemSlicePitch: 0,
        };
        let mut tex = None;
        if unsafe {
            self.domain
                .device
                .CreateTexture2D(&desc, Some(&init), Some(&mut tex))
        }
        .is_err()
        {
            return false;
        }
        let Some(tex) = tex else {
            return false;
        };
        let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                },
            },
        };
        let mut srv = None;
        if unsafe {
            self.domain
                .device
                .CreateShaderResourceView(&tex, Some(&srv_desc), Some(&mut srv))
        }
        .is_err()
        {
            return false;
        }
        let Some(srv) = srv else {
            return false;
        };
        self.transition_prev_tex = Some(tex);
        self.transition_prev_srv = Some(srv);
        self.transition_start_ticks = None;
        self.transition_duration_ticks = i64::from(duration_ms) * 10_000;
        self.transition_alpha = 0.0;
        true
    }

    pub fn advance_transition(&mut self, now_ticks: i64) -> (f32, bool) {
        if !self.transition_active() {
            return (1.0, true);
        }
        let start = *self.transition_start_ticks.get_or_insert(now_ticks);
        let elapsed = now_ticks.saturating_sub(start).max(0);
        let alpha = crossfade_eased_alpha(elapsed, self.transition_duration_ticks);
        self.transition_alpha = alpha;
        (alpha, elapsed >= self.transition_duration_ticks)
    }

    /// Completes any active crossfade, drops the snapshot texture immediately, and promotes
    /// eligible NV12 streams back to Tier-1 DirectComposition when neutral. Returns `true` if
    /// the presenter reconfigured onto `DirectCompNv12`.
    pub fn finish_transition(&mut self) -> bool {
        self.clear_transition_state();
        if self.last_format.width > 0 && self.last_format.height > 0 {
            let wanted = self.desired_backend(&self.last_format);
            if wanted != self.backend {
                let prev = self.backend;
                let _ = self.reconfigure_backend();
                return prev != self.backend && self.backend == PresentBackend::DirectCompNv12;
            }
        }
        false
    }

    pub fn effective_rotation(&self, format: &VideoFormat) -> u32 {
        (format.rotation + u32::from(self.user_rotation)) % 360
    }

    fn vp_can_handle(&self, format: &VideoFormat) -> bool {
        if format.is_bgra
            || self.domain.video_device.is_none()
            || !self.domain.vp_nv12_supported
        {
            return false;
        }
        if self.effective_rotation(format) != 0 && !self.domain.vp_rotation_supported {
            return false;
        }
        let needed_mask = self.compute_active_mask(&self.last_visual);
        (needed_mask & self.domain.vp_filter_mask) == needed_mask
    }

    fn desired_backend(&self, format: &VideoFormat) -> PresentBackend {
        if format.is_sw_nv12 {
            return PresentBackend::Shader;
        }
        if self.transition_active() && (format.is_bgra || self.domain.supports_nv12_srv) {
            return PresentBackend::Shader;
        }
        let can_dcomp = !format.is_bgra
            && !format.is_sw_nv12
            && self.effective_rotation(format) == 0
            && self.last_visual.neutral()
            && (self.fit == "fill" || self.fit == "stretch")
            && self.domain.supports_dcomp_nv12;
        if can_dcomp {
            PresentBackend::DirectCompNv12
        } else if self.vp_can_handle(format) {
            PresentBackend::VideoProcessor
        } else if format.is_bgra || self.domain.supports_nv12_srv {
            PresentBackend::Shader
        } else {
            PresentBackend::VideoProcessor
        }
    }

    pub fn set_render_scale(&mut self, scale_pct: u32, max_size: (u32, u32)) {
        let clamped_pct = scale_pct.clamp(50, 100);
        if self.render_scale_pct == clamped_pct && self.max_swap_size == max_size {
            return;
        }
        self.render_scale_pct = clamped_pct;
        self.max_swap_size = max_size;
        if self.backend != PresentBackend::DirectCompNv12
            && self.last_format.width > 0
            && self.last_format.height > 0
        {
            let (tw, th) = compute_scaled_swapchain_size(
                self.last_format.source,
                self.span_crop,
                self.width,
                self.height,
                &self.fit,
                self.effective_rotation(&self.last_format),
                false,
                self.render_scale_pct,
                self.max_swap_size.0,
                self.max_swap_size.1,
            );
            if tw.abs_diff(self.swap_width) >= 16 || th.abs_diff(self.swap_height) >= 16 {
                self.refresh_geometry();
            }
        }
    }

    fn dcomp_crop_and_size(&self, format: &VideoFormat) -> (D3D11_BOX, u32, u32) {
        let (source, _) = compute_fit_rects(
            format.source,
            self.span_crop,
            self.width,
            self.height,
            &self.fit,
            0,
        );
        let max_w = (format.width & !1).max(2);
        let max_h = (format.height & !1).max(2);
        let left = ((source.left.max(0) as u32) & !1).min(max_w.saturating_sub(2));
        let top = ((source.top.max(0) as u32) & !1).min(max_h.saturating_sub(2));
        let mut copy_w = ((source.right - source.left).max(2) as u32) & !1;
        let mut copy_h = ((source.bottom - source.top).max(2) as u32) & !1;
        copy_w = copy_w.max(2).min(max_w - left);
        copy_h = copy_h.max(2).min(max_h - top);
        let dbox = D3D11_BOX {
            left,
            top,
            front: 0,
            right: left + copy_w,
            bottom: top + copy_h,
            back: 1,
        };
        (dbox, copy_w, copy_h)
    }

    fn clear_backend_views(&mut self) {
        self.output_view = None;
        self.processor = None;
        self.enumerator = None;
        self.rtv = None;
        self.backbuffer = None;
        self.staging_input_view = None;
        self.release_input_views();
    }

    fn release_swapchain(&mut self) {
        self.clear_backend_views();
        if let Some(dcomp) = self.dcomp.take() {
            unsafe {
                let _ = dcomp.target.SetRoot(None);
                let _ = dcomp.device.Commit();
            }
        }
        self.capacity = None;
        self.latency_swap = None;
        self.swap = None;
        self.swap_width = 0;
        self.swap_height = 0;
        if self.domain.shared_gpu.is_some() {
            let _gpu_lock = self.domain.lock_context();
            unsafe {
                self.domain.context.Flush();
            }
        } else {
            unsafe {
                self.domain.context.ClearState();
                self.domain.context.Flush();
            }
        }
    }

    fn dxgi_factory(&self) -> Result<IDXGIFactory2> {
        if let Ok(dxgi_dev) = self.domain.device.cast::<IDXGIDevice>() {
            if let Ok(adapter) = unsafe { dxgi_dev.GetAdapter() } {
                if let Ok(factory) = unsafe { adapter.GetParent::<IDXGIFactory2>() } {
                    return Ok(factory);
                }
            }
        }
        unsafe { self.domain.adapter.GetParent::<IDXGIFactory2>() }
            .or_else(|_| hr(unsafe { CreateDXGIFactory1() }, "DXGI factory"))
    }

    fn setup_hwnd_swapchain(&mut self, target_w: u32, target_h: u32) -> Result<()> {
        let need_rebuild = self.dcomp.is_some() || self.swap.is_none();
        if need_rebuild {
            self.release_swapchain();
            let factory = self.dxgi_factory()?;
            let device_unknown: windows::core::IUnknown =
                self.domain.device.cast().map_err(|e| {
                    Error::new(format!("host swapchain HRESULT={}", e.code().0 as u32))
                })?;
            let (swap, effect, flags) = create_hwnd_swapchain(
                &factory,
                &device_unknown,
                self.window,
                target_w,
                target_h,
            )?;
            let _ = unsafe { factory.MakeWindowAssociation(self.window, DXGI_MWA_NO_ALT_ENTER) };
            let (lat, cap) = Self::extract_waitable(&swap, flags);
            self.swap = Some(swap);
            self.swap_effect = effect;
            self.swap_flags = flags;
            self.buffer_count = if effect == DXGI_SWAP_EFFECT_DISCARD { 1 } else { 2 };
            self.latency_swap = lat;
            self.capacity = cap;
        } else {
            self.clear_backend_views();
            if self.domain.shared_gpu.is_some() {
                let _gpu_lock = self.domain.lock_context();
                unsafe {
                    self.domain.context.Flush();
                }
            } else {
                unsafe {
                    self.domain.context.ClearState();
                    self.domain.context.Flush();
                }
            }
            if self.swap_width != target_w || self.swap_height != target_h {
                let swap = self
                    .swap
                    .as_ref()
                    .ok_or_else(|| Error::new("BGRA swapchain missing"))?;
                hr(
                    unsafe {
                        swap.ResizeBuffers(
                            self.buffer_count,
                            target_w,
                            target_h,
                            DXGI_FORMAT_B8G8R8A8_UNORM,
                            self.swap_flags,
                        )
                    },
                    "resize swapchain",
                )?;
            }
        }
        self.swap_width = target_w;
        self.swap_height = target_h;
        let swap = self
            .swap
            .as_ref()
            .ok_or_else(|| Error::new("BGRA swapchain missing"))?;
        let backbuffer: ID3D11Texture2D =
            hr(unsafe { swap.GetBuffer(0) }, "BGRA backbuffer")?;
        self.backbuffer = Some(backbuffer);
        Ok(())
    }

    fn prepare_dcomp(&mut self, format: &VideoFormat) -> Result<()> {
        let (dbox, copy_w, copy_h) = self.dcomp_crop_and_size(format);
        let color_space = yuv_color_space(format);
        if self.dcomp.is_some()
            && self.backend == PresentBackend::DirectCompNv12
            && self.swap_width == copy_w
            && self.swap_height == copy_h
        {
            if let Some(swap3) = self
                .swap
                .as_ref()
                .and_then(|swap| swap.cast::<IDXGISwapChain3>().ok())
            {
                let _ = unsafe { swap3.SetColorSpace1(color_space) };
            }
            if let Some(dcomp) = &self.dcomp {
                unsafe {
                    let _ = dcomp.scale.SetScaleX2(self.width as f32 / copy_w as f32);
                    let _ = dcomp.scale.SetScaleY2(self.height as f32 / copy_h as f32);
                    let _ = dcomp.device.Commit();
                }
            }
            self.dcomp_box = dbox;
            self.active_filters = 0;
            return Ok(());
        }

        self.release_swapchain();
        let factory = self.dxgi_factory()?;
        let (swap, flags, dcomp) = create_dcomp_nv12_swapchain(
            &self.domain,
            &factory,
            self.window,
            (copy_w, copy_h),
            (self.width, self.height),
            color_space,
        )?;
        let (lat, cap) = Self::extract_waitable(&swap, flags);
        let backbuffer: ID3D11Texture2D =
            hr(unsafe { swap.GetBuffer(0) }, "NV12 dcomp backbuffer")?;
        self.swap = Some(swap);
        self.swap_effect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
        self.swap_flags = flags;
        self.buffer_count = 2;
        self.latency_swap = lat;
        self.capacity = cap;
        self.backbuffer = Some(backbuffer);
        self.dcomp = Some(dcomp);
        self.dcomp_box = dbox;
        self.swap_width = copy_w;
        self.swap_height = copy_h;
        self.backend = PresentBackend::DirectCompNv12;
        self.rotation_supported = true;
        self.filter_mask = 0x1F;
        self.active_filters = 0;
        Ok(())
    }

    fn prepare_shader(&mut self, format: &VideoFormat) -> Result<()> {
        let (target_w, target_h) = compute_scaled_swapchain_size(
            format.source,
            self.span_crop,
            self.width,
            self.height,
            &self.fit,
            self.effective_rotation(format),
            false,
            self.render_scale_pct,
            self.max_swap_size.0,
            self.max_swap_size.1,
        );
        self.setup_hwnd_swapchain(target_w, target_h)?;
        let backbuffer = self
            .backbuffer
            .as_ref()
            .ok_or_else(|| Error::new("BGRA backbuffer missing"))?;
        let rtv_desc = D3D11_RENDER_TARGET_VIEW_DESC {
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_RTV { MipSlice: 0 },
            },
        };
        let mut rtv = None;
        hr(
            unsafe {
                self.domain
                    .device
                    .CreateRenderTargetView(backbuffer, Some(&rtv_desc), Some(&mut rtv))
            },
            "shader RTV",
        )?;
        self.rtv = Some(rtv.ok_or_else(|| Error::new("shader RTV"))?);
        if self.shader.is_none() {
            self.shader = Some(ShaderPipeline::new(&self.domain.device)?);
        }
        self.backend = PresentBackend::Shader;
        self.rotation_supported = true;
        self.filter_mask = 0x1F;
        self.active_filters = self.compute_active_mask(&self.last_visual);
        Ok(())
    }

    fn prepare_video_processor(&mut self, format: &VideoFormat) -> Result<()> {
        let video_device = self
            .domain
            .video_device
            .as_ref()
            .ok_or_else(|| Error::new("video device unavailable"))?
            .clone();
        let (target_w, target_h) = compute_scaled_swapchain_size(
            format.source,
            self.span_crop,
            self.width,
            self.height,
            &self.fit,
            self.effective_rotation(format),
            false,
            self.render_scale_pct,
            self.max_swap_size.0,
            self.max_swap_size.1,
        );
        self.setup_hwnd_swapchain(target_w, target_h)?;
        let rate = DXGI_RATIONAL {
            Numerator: format.rate.max(1),
            Denominator: format.denominator.max(1),
        };
        let mut description = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: format.width.max(1),
            InputHeight: format.height.max(1),
            OutputFrameRate: rate,
            OutputWidth: target_w.max(1),
            OutputHeight: target_h.max(1),
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        let enumerator = match unsafe { video_device.CreateVideoProcessorEnumerator(&description) } {
            Ok(enumerator) => enumerator,
            Err(_) => {
                description.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
                hr(
                    unsafe { video_device.CreateVideoProcessorEnumerator(&description) },
                    "video enumerator",
                )?
            }
        };
        let required_in_fmt = if format.is_bgra {
            DXGI_FORMAT_B8G8R8A8_UNORM
        } else {
            DXGI_FORMAT_NV12
        };
        let input = hr(
            unsafe { enumerator.CheckVideoProcessorFormat(required_in_fmt) },
            "input format support",
        )?;
        let output = hr(
            unsafe { enumerator.CheckVideoProcessorFormat(DXGI_FORMAT_B8G8R8A8_UNORM) },
            "BGRA support",
        )?;
        require(
            input & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT.0 as u32 != 0
                && output & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT.0 as u32 != 0,
            "video processor formats",
        )?;
        let processor = hr(
            unsafe { video_device.CreateVideoProcessor(&enumerator, 0) },
            "video processor",
        )?;
        let mut view = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC::default();
        view.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
        let backbuffer = self
            .backbuffer
            .as_ref()
            .ok_or_else(|| Error::new("BGRA backbuffer missing"))?;
        let mut output_view = None;
        hr(
            unsafe {
                video_device.CreateVideoProcessorOutputView(
                    backbuffer,
                    &enumerator,
                    &view,
                    Some(&mut output_view),
                )
            },
            "direct backbuffer output view",
        )?;
        let output_view = output_view.ok_or_else(|| Error::new("direct backbuffer output view"))?;
        let mut caps = D3D11_VIDEO_PROCESSOR_CAPS::default();
        hr(
            unsafe { enumerator.GetVideoProcessorCaps(&mut caps) },
            "video filter capabilities",
        )?;
        self.rotation_supported =
            (caps.FeatureCaps & D3D11_VIDEO_PROCESSOR_FEATURE_CAPS_ROTATION.0 as u32) != 0;
        const FILTERS: [D3D11_VIDEO_PROCESSOR_FILTER; 5] = [
            D3D11_VIDEO_PROCESSOR_FILTER_BRIGHTNESS,
            D3D11_VIDEO_PROCESSOR_FILTER_CONTRAST,
            D3D11_VIDEO_PROCESSOR_FILTER_SATURATION,
            D3D11_VIDEO_PROCESSOR_FILTER_HUE,
            D3D11_VIDEO_PROCESSOR_FILTER_EDGE_ENHANCEMENT,
        ];
        self.filter_mask = 0;
        self.active_filters = 0;
        for (index, filter) in FILTERS.iter().enumerate() {
            if filter_cap_supported(caps.FilterCaps, *filter) {
                if let Ok(range) = unsafe { enumerator.GetVideoProcessorFilterRange(*filter) } {
                    self.filter_ranges[index] = range;
                    self.filter_mask |= 1u32 << index;
                }
            }
        }
        self.enumerator = Some(enumerator);
        self.processor = Some(processor);
        self.output_view = Some(output_view);
        self.backend = PresentBackend::VideoProcessor;
        self.apply_vp_rects();
        if !self.last_visual.neutral() {
            let saved = self.last_visual;
            self.apply_vp_visual(&saved);
        }
        Ok(())
    }

    pub fn prepare(&mut self, format: &VideoFormat, fit: &str) -> Result<()> {
        self.last_format = format.clone();
        self.fit = if fit.is_empty() {
            "fill".into()
        } else {
            fit.into()
        };
        self.reconfigure_backend()
    }

    /// Updates visual/rotation/scale settings atomically before a single `prepare()` call
    /// so intermediate `reconfigure_backend()` calls never clobber an active transition snapshot.
    pub fn prepare_for_swap(
        &mut self,
        format: &VideoFormat,
        fit: &str,
        visual: &VisualSettings,
        rotation: u16,
        render_scale_pct: u32,
        max_swap_size: (u32, u32),
    ) -> Result<()> {
        self.last_visual = *visual;
        self.user_rotation = match rotation % 360 {
            90 | 180 | 270 => rotation % 360,
            _ => 0,
        };
        self.render_scale_pct = render_scale_pct.clamp(50, 100);
        self.max_swap_size = max_swap_size;
        self.prepare(format, fit)
    }

    fn reconfigure_backend(&mut self) -> Result<()> {
        let format = self.last_format.clone();
        let wanted = self.desired_backend(&format);
        match wanted {
            PresentBackend::DirectCompNv12 => {
                if self.prepare_dcomp(&format).is_ok() {
                    return Ok(());
                }
                if self.domain.supports_nv12_srv && self.prepare_shader(&format).is_ok() {
                    return Ok(());
                }
                self.prepare_video_processor(&format)
            }
            PresentBackend::Shader => {
                if self.prepare_shader(&format).is_ok() {
                    return Ok(());
                }
                self.clear_transition_state();
                self.prepare_video_processor(&format)
            }
            PresentBackend::VideoProcessor => {
                self.clear_transition_state();
                self.prepare_video_processor(&format).or_else(|err| {
                    if format.is_bgra || self.domain.supports_nv12_srv {
                        self.prepare_shader(&format)
                    } else {
                        Err(err)
                    }
                })
            }
        }
    }

    pub fn set_fit(&mut self, fit: &str) {
        let next_fit = if fit.is_empty() { "fill" } else { fit };
        if self.fit == next_fit {
            return;
        }
        self.fit = next_fit.into();
        self.refresh_geometry();
    }

    pub fn set_user_rotation(&mut self, rotation: u16) {
        let norm = match rotation % 360 {
            90 | 180 | 270 => rotation % 360,
            _ => 0,
        };
        if self.user_rotation == norm {
            return;
        }
        self.user_rotation = norm;
        self.refresh_geometry();
    }

    pub fn set_span_crop(&mut self, crop: Option<RECT>) {
        if self.span_crop == crop {
            return;
        }
        self.span_crop = crop;
        self.refresh_geometry();
    }

    fn refresh_geometry(&mut self) {
        let format = self.last_format.clone();
        let wanted = self.desired_backend(&format);
        if wanted != self.backend || wanted == PresentBackend::DirectCompNv12 {
            let _ = self.reconfigure_backend();
            return;
        }
        match self.backend {
            PresentBackend::Shader => {
                let (tw, th) = compute_scaled_swapchain_size(
                    format.source,
                    self.span_crop,
                    self.width,
                    self.height,
                    &self.fit,
                    self.effective_rotation(&format),
                    false,
                    self.render_scale_pct,
                    self.max_swap_size.0,
                    self.max_swap_size.1,
                );
                if tw != self.swap_width || th != self.swap_height {
                    let _ = self.prepare_shader(&format);
                } else if let Some(shader) = self.shader.as_mut() {
                    shader.last_params = None;
                }
            }
            PresentBackend::VideoProcessor => {
                let (tw, th) = compute_scaled_swapchain_size(
                    format.source,
                    self.span_crop,
                    self.width,
                    self.height,
                    &self.fit,
                    self.effective_rotation(&format),
                    false,
                    self.render_scale_pct,
                    self.max_swap_size.0,
                    self.max_swap_size.1,
                );
                if tw != self.swap_width || th != self.swap_height {
                    let _ = self.prepare_video_processor(&format);
                } else {
                    self.apply_vp_rects();
                }
            }
            PresentBackend::DirectCompNv12 => {
                let _ = self.prepare_dcomp(&format);
            }
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let width = width.max(2);
        let height = height.max(2);
        if self.width == width && self.height == height {
            return Ok(());
        }
        self.width = width;
        self.height = height;
        self.reconfigure_backend()
    }

    fn apply_vp_rects(&self) {
        let (Some(processor), Some(video_context)) =
            (self.processor.as_ref(), self.domain.video_context.as_ref())
        else {
            return;
        };
        let out_w = if self.swap_width > 0 {
            self.swap_width
        } else {
            self.width
        };
        let out_h = if self.swap_height > 0 {
            self.swap_height
        } else {
            self.height
        };
        if out_w == 0 || out_h == 0 {
            return;
        }
        let target = RECT {
            left: 0,
            top: 0,
            right: out_w as i32,
            bottom: out_h as i32,
        };
        let effective_rot = if self.rotation_supported {
            self.effective_rotation(&self.last_format)
        } else {
            0
        };
        let (source, destination) = compute_fit_rects(
            self.last_format.source,
            self.span_crop,
            out_w,
            out_h,
            &self.fit,
            effective_rot,
        );
        unsafe {
            video_context.VideoProcessorSetStreamAutoProcessingMode(processor, 0, false);
            if self.rotation_supported {
                let (enable, rot_mode) = match effective_rot {
                    90 => (true, D3D11_VIDEO_PROCESSOR_ROTATION_90),
                    180 => (true, D3D11_VIDEO_PROCESSOR_ROTATION_180),
                    270 => (true, D3D11_VIDEO_PROCESSOR_ROTATION_270),
                    _ => (false, D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY),
                };
                video_context.VideoProcessorSetStreamRotation(processor, 0, enable, rot_mode);
            }
            video_context.VideoProcessorSetOutputTargetRect(processor, true, Some(&target));
            video_context.VideoProcessorSetStreamSourceRect(processor, 0, true, Some(&source));
            video_context.VideoProcessorSetStreamDestRect(processor, 0, true, Some(&destination));
            video_context.VideoProcessorSetStreamFrameFormat(
                processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
        }
        let input_color = if self.last_format.is_bgra {
            D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 }
        } else {
            D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
                _bitfield: (if self.last_format.yuv_matrix == MFVideoTransferMatrix_BT601.0 as u32
                {
                    0
                } else {
                    1 << 2
                }) | ((if self.last_format.nominal_range == MFNominalRange_0_255.0 as u32 {
                    2
                } else {
                    1
                }) << 4),
            }
        };
        let output_color = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 };
        let mut background = D3D11_VIDEO_COLOR::default();
        background.Anonymous.RGBA = D3D11_VIDEO_COLOR_RGBA {
            R: 0.0,
            G: 0.0,
            B: 0.0,
            A: 1.0,
        };
        unsafe {
            video_context.VideoProcessorSetStreamColorSpace(processor, 0, &input_color);
            video_context.VideoProcessorSetOutputColorSpace(processor, &output_color);
            video_context.VideoProcessorSetOutputBackgroundColor(processor, false, &background);
        }
    }

    fn compute_active_mask(&self, settings: &VisualSettings) -> u32 {
        let mut mask = 0u32;
        for (index, &val) in settings.values.iter().enumerate() {
            if val != 0 {
                mask |= 1u32 << index;
            }
        }
        mask
    }

    pub fn visual(&mut self, settings: &VisualSettings) {
        let prev = self.last_visual;
        self.last_visual = *settings;
        if prev == *settings {
            return;
        }
        let format = self.last_format.clone();
        let wanted = self.desired_backend(&format);
        if wanted != self.backend && format.width > 0 && format.height > 0 {
            let _ = self.reconfigure_backend();
            return;
        }
        match self.backend {
            PresentBackend::Shader => {
                self.active_filters = self.compute_active_mask(settings);
                if let Some(shader) = self.shader.as_mut() {
                    shader.last_params = None;
                }
            }
            PresentBackend::VideoProcessor => self.apply_vp_visual(settings),
            PresentBackend::DirectCompNv12 => {
                self.active_filters = 0;
            }
        }
    }

    fn apply_vp_visual(&mut self, settings: &VisualSettings) {
        const FILTERS: [D3D11_VIDEO_PROCESSOR_FILTER; 5] = [
            D3D11_VIDEO_PROCESSOR_FILTER_BRIGHTNESS,
            D3D11_VIDEO_PROCESSOR_FILTER_CONTRAST,
            D3D11_VIDEO_PROCESSOR_FILTER_SATURATION,
            D3D11_VIDEO_PROCESSOR_FILTER_HUE,
            D3D11_VIDEO_PROCESSOR_FILTER_EDGE_ENHANCEMENT,
        ];
        let (Some(processor), Some(video_context)) =
            (self.processor.as_ref(), self.domain.video_context.as_ref())
        else {
            return;
        };
        for (index, filter) in FILTERS.iter().enumerate() {
            let bit = 1u32 << index;
            if self.filter_mask & bit == 0 {
                continue;
            }
            let value = settings.values[index];
            let enabled = value != 0;
            if !enabled && self.active_filters & bit == 0 {
                continue;
            }
            let range = self.filter_ranges[index];
            let mut level = range.Default;
            if value > 0 {
                level += ((i64::from(range.Maximum) - i64::from(range.Default)) * i64::from(value)
                    / 100) as i32;
            } else {
                level += ((i64::from(range.Default) - i64::from(range.Minimum)) * i64::from(value)
                    / 100) as i32;
            }
            unsafe {
                video_context.VideoProcessorSetStreamFilter(processor, 0, *filter, enabled, level);
            }
            if enabled {
                self.active_filters |= bit;
            } else {
                self.active_filters &= !bit;
            }
        }
    }

    fn upload_bgra_staging(
        &mut self,
        bgra: &[u8],
        img_w: u32,
        img_h: u32,
        src_stride: usize,
        need_srv: bool,
    ) -> Result<()> {
        if self.staging_tex.is_none()
            || self.staging_size != (img_w, img_h)
            || (self.staging_dynamic && !need_srv)
            || (!self.staging_dynamic && need_srv && self.staging_srv.is_none())
        {
            self.staging_input_view = None;
            self.staging_srv = None;
            self.staging_tex = None;
            self.staging_dynamic = false;
            let mut tex = None;
            let mut is_dynamic = false;
            if need_srv {
                let dyn_desc = D3D11_TEXTURE2D_DESC {
                    Width: img_w,
                    Height: img_h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    MiscFlags: 0,
                };
                if unsafe { self.domain.device.CreateTexture2D(&dyn_desc, None, Some(&mut tex)) }
                    .is_ok()
                    && tex.is_some()
                {
                    is_dynamic = true;
                } else {
                    tex = None;
                }
            }
            if tex.is_none() {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: img_w,
                    Height: img_h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: if need_srv {
                        D3D11_BIND_SHADER_RESOURCE.0 as u32
                    } else {
                        0
                    },
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                };
                hr(
                    unsafe { self.domain.device.CreateTexture2D(&desc, None, Some(&mut tex)) },
                    "staging BGRA texture",
                )?;
            }
            let tex = tex.ok_or_else(|| Error::new("staging BGRA texture"))?;
            self.staging_tex = Some(tex);
            self.staging_size = (img_w, img_h);
            self.staging_dynamic = is_dynamic;
        }
        let tex = self
            .staging_tex
            .as_ref()
            .ok_or_else(|| Error::new("staging BGRA texture"))?;
        let row_bytes = (img_w as usize) * 4;
        let stride = src_stride.max(row_bytes);
        let full_bytes = (img_h as usize)
            .saturating_sub(1)
            .saturating_mul(stride)
            .saturating_add(row_bytes);
        let rows = if bgra.len() >= full_bytes {
            img_h as usize
        } else {
            (bgra.len() / stride).min(img_h as usize)
        };
        if self.staging_dynamic {
            if rows > 0 {
                let _gpu_lock = self.domain.lock_context();
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                hr(
                    unsafe {
                        self.domain.context.Map(
                            tex,
                            0,
                            D3D11_MAP_WRITE_DISCARD,
                            0,
                            Some(&mut mapped),
                        )
                    },
                    "map dynamic BGRA staging",
                )?;
                let dst_pitch = mapped.RowPitch as usize;
                let copy_bytes = row_bytes.min(dst_pitch);
                if !mapped.pData.is_null() && copy_bytes > 0 {
                    for y in 0..rows {
                        unsafe {
                            let src = bgra.as_ptr().add(y * stride);
                            let dst = (mapped.pData as *mut u8).add(y * dst_pitch);
                            std::ptr::copy_nonoverlapping(src, dst, copy_bytes);
                        }
                    }
                }
                unsafe {
                    self.domain.context.Unmap(tex, 0);
                }
            }
            return Ok(());
        }
        let _gpu_lock = self.domain.lock_context();
        if bgra.len() >= full_bytes {
            unsafe {
                self.domain.context.UpdateSubresource(
                    tex,
                    0,
                    None,
                    bgra.as_ptr().cast(),
                    stride as u32,
                    0,
                );
            }
        } else if rows > 0 {
            let dst_box = D3D11_BOX {
                left: 0,
                top: 0,
                front: 0,
                right: img_w,
                bottom: rows as u32,
                back: 1,
            };
            unsafe {
                self.domain.context.UpdateSubresource(
                    tex,
                    0,
                    Some(&dst_box),
                    bgra.as_ptr().cast(),
                    stride as u32,
                    0,
                );
            }
        }
        Ok(())
    }

    fn upload_sw_nv12(
        &mut self,
        data: &[u8],
        width: u32,
        height: u32,
        coded_height: u32,
        src_stride: usize,
    ) -> Result<(u32, u32)> {
        let (even_w, even_h, uv_offset, _) =
            validate_nv12_planes_with_coded_height(
                data.len(),
                width,
                height,
                coded_height,
                src_stride,
            )
            .ok_or_else(|| Error::new("invalid SW NV12 frame buffer"))?;
        if self.sw_nv12_y_tex.is_none()
            || self.sw_nv12_uv_tex.is_none()
            || self.sw_nv12_size != (even_w, even_h)
        {
            self.sw_nv12_y_srv = None;
            self.sw_nv12_y_tex = None;
            self.sw_nv12_uv_srv = None;
            self.sw_nv12_uv_tex = None;
            self.sw_nv12_size = (0, 0);

            let make_plane = |w: u32, h: u32, fmt| -> Result<(ID3D11Texture2D, ID3D11ShaderResourceView)> {
                let tdesc = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: fmt,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    MiscFlags: 0,
                };
                let mut tex = None;
                hr(
                    unsafe { self.domain.device.CreateTexture2D(&tdesc, None, Some(&mut tex)) },
                    "SW NV12 dynamic plane",
                )?;
                let tex = tex.ok_or_else(|| Error::new("SW NV12 dynamic plane"))?;
                let sdesc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                    Format: fmt,
                    ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_SRV {
                            MostDetailedMip: 0,
                            MipLevels: 1,
                        },
                    },
                };
                let mut srv = None;
                hr(
                    unsafe {
                        self.domain
                            .device
                            .CreateShaderResourceView(&tex, Some(&sdesc), Some(&mut srv))
                    },
                    "SW NV12 plane SRV",
                )?;
                let srv = srv.ok_or_else(|| Error::new("SW NV12 plane SRV"))?;
                Ok((tex, srv))
            };
            let (y_tex, y_srv) = make_plane(even_w, even_h, DXGI_FORMAT_R8_UNORM)?;
            let (uv_tex, uv_srv) = make_plane(even_w / 2, even_h / 2, DXGI_FORMAT_R8G8_UNORM)?;
            self.sw_nv12_y_tex = Some(y_tex);
            self.sw_nv12_y_srv = Some(y_srv);
            self.sw_nv12_uv_tex = Some(uv_tex);
            self.sw_nv12_uv_srv = Some(uv_srv);
            self.sw_nv12_size = (even_w, even_h);
        }

        let _gpu_lock = self.domain.lock_context();
        let copy_plane = |tex: &ID3D11Texture2D, src_base: usize, rows: usize| -> Result<()> {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            hr(
                unsafe {
                    self.domain
                        .context
                        .Map(tex, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                },
                "map SW NV12 plane",
            )?;
            let dst_pitch = mapped.RowPitch as usize;
            let row_bytes = (even_w as usize).min(dst_pitch);
            if !mapped.pData.is_null() && row_bytes > 0 {
                for r in 0..rows {
                    unsafe {
                        let src = data.as_ptr().add(src_base + r * src_stride);
                        let dst = (mapped.pData as *mut u8).add(r * dst_pitch);
                        std::ptr::copy_nonoverlapping(src, dst, row_bytes);
                    }
                }
            }
            unsafe {
                self.domain.context.Unmap(tex, 0);
            }
            Ok(())
        };

        let y_tex = self.sw_nv12_y_tex.as_ref().unwrap().clone();
        let uv_tex = self.sw_nv12_uv_tex.as_ref().unwrap().clone();
        copy_plane(&y_tex, 0, even_h as usize)?;
        copy_plane(&uv_tex, uv_offset, (even_h / 2) as usize)?;
        Ok((even_w, even_h))
    }

    pub fn render_sw_nv12(
        &mut self,
        nv12: &[u8],
        width: u32,
        height: u32,
        src_stride: usize,
    ) -> Result<ID3D11Query> {
        self.render_sw_nv12_coded(nv12, width, height, 0, src_stride)
    }

    pub fn render_sw_nv12_coded(
        &mut self,
        nv12: &[u8],
        width: u32,
        height: u32,
        coded_height: u32,
        src_stride: usize,
    ) -> Result<ID3D11Query> {
        let (even_w, even_h) =
            self.upload_sw_nv12(nv12, width, height, coded_height, src_stride)?;
        let srv_y = self
            .sw_nv12_y_srv
            .clone()
            .ok_or_else(|| Error::new("SW NV12 Y SRV"))?;
        let srv_uv = self
            .sw_nv12_uv_srv
            .clone()
            .ok_or_else(|| Error::new("SW NV12 UV SRV"))?;
        self.draw_shader(true, even_w, even_h, &srv_y, Some(&srv_uv))
    }

    fn build_shader_params(&self, is_nv12: bool, tex_w: u32, tex_h: u32) -> ShaderParams {
        let tw = f32::from(tex_w.max(1) as u16).max(tex_w as f32);
        let th = f32::from(tex_h.max(1) as u16).max(tex_h as f32);
        let sw = self.swap_width.max(1) as f32;
        let sh = self.swap_height.max(1) as f32;
        let mut base = self.last_format.source;
        if base.right <= base.left || base.bottom <= base.top {
            base = RECT {
                left: 0,
                top: 0,
                right: self.last_format.width.max(1) as i32,
                bottom: self.last_format.height.max(1) as i32,
            };
        }
        let rot = self.effective_rotation(&self.last_format);
        let (src, dst) = compute_fit_rects(
            base,
            self.span_crop,
            self.swap_width.max(1),
            self.swap_height.max(1),
            &self.fit,
            rot,
        );
        let rot_idx = match rot {
            90 => 1.0,
            180 => 2.0,
            270 => 3.0,
            _ => 0.0,
        };
        let bt601 = if self.last_format.yuv_matrix == MFVideoTransferMatrix_BT601.0 as u32 {
            1.0
        } else {
            0.0
        };
        let full = if self.last_format.nominal_range == MFNominalRange_0_255.0 as u32 {
            1.0
        } else {
            0.0
        };
        let v = self.last_visual.values;
        ShaderParams {
            src_rect: compute_shader_src_rect(src, tex_w, tex_h, is_nv12),
            dst_rect: [
                dst.left as f32 / sw,
                dst.top as f32 / sh,
                (dst.right - dst.left).max(1) as f32 / sw,
                (dst.bottom - dst.top).max(1) as f32 / sh,
            ],
            color_params: [
                v[0] as f32 / 100.0,
                v[1] as f32 / 100.0,
                v[2] as f32 / 100.0,
                (v[3] as f32) * std::f32::consts::PI / 100.0,
            ],
            extra: [
                v[4] as f32 / 100.0,
                1.0 / tw,
                1.0 / th,
                if self.transition_active() {
                    self.transition_alpha
                } else {
                    1.0
                },
            ],
            mode: [rot_idx, bt601, full, 0.0],
        }
    }

    fn draw_shader(
        &mut self,
        is_nv12: bool,
        tex_w: u32,
        tex_h: u32,
        srv0: &ID3D11ShaderResourceView,
        srv1: Option<&ID3D11ShaderResourceView>,
    ) -> Result<ID3D11Query> {
        let params = self.build_shader_params(is_nv12, tex_w, tex_h);
        let rtv = self
            .rtv
            .clone()
            .ok_or_else(|| Error::new("shader RTV missing"))?;
        let shader = self
            .shader
            .as_mut()
            .ok_or_else(|| Error::new("shader pipeline missing"))?;
        let ctx = &self.domain.context;
        let _gpu_lock = self.domain.lock_context();
        if shader.last_params.as_ref() != Some(&params) {
            unsafe {
                ctx.UpdateSubresource(&shader.cb, 0, None, (&params as *const ShaderParams).cast(), 0, 0);
            }
            shader.last_params = Some(params);
        }
        let prev_srv = self.transition_prev_srv.clone();
        let v = self.last_visual.values;
        let ps = shader.resolve_ps(
            &self.domain.device,
            is_nv12,
            v[4] != 0,
            self.last_visual.neutral(),
            prev_srv.is_some(),
        )?;

        let vp = [D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: self.swap_width.max(1) as f32,
            Height: self.swap_height.max(1) as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }];
        let stride = std::mem::size_of::<QuadVertex>() as u32;
        let offset = 0u32;
        let bind_srvs = [Some(srv0.clone()), srv1.cloned(), prev_srv];
        unsafe {
            // Reset pipeline state that Direct2D may alter when sharing this immediate context.
            ctx.OMSetBlendState(None, None, 0xFFFF_FFFF);
            ctx.OMSetDepthStencilState(None, 0);
            ctx.GSSetShader(None, None);
            ctx.HSSetShader(None, None);
            ctx.DSSetShader(None, None);
            ctx.RSSetScissorRects(None);
            ctx.OMSetRenderTargets(Some(&[Some(rtv)]), None);
            ctx.RSSetViewports(Some(&vp));
            ctx.RSSetState(&shader.rasterizer);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.IASetInputLayout(&shader.layout);
            ctx.IASetVertexBuffers(0, 1, Some(&Some(shader.vb.clone())), Some(&stride), Some(&offset));
            ctx.VSSetShader(&shader.vs, None);
            ctx.PSSetShader(&ps, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(shader.cb.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(shader.sampler.clone())]));
            ctx.PSSetShaderResources(0, Some(&bind_srvs));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None, None, None]));
            ctx.OMSetRenderTargets(None, None);
            ctx.End(&self.completion_query);
        }
        Ok(self.completion_query.clone())
    }

    pub fn render_bgra(
        &mut self,
        bgra: &[u8],
        img_w: u32,
        img_h: u32,
        src_stride: usize,
        frame: u32,
    ) -> Result<ID3D11Query> {
        require(img_w > 0 && img_h > 0, "BGRA frame dimensions")?;
        let use_shader = self.backend == PresentBackend::Shader;
        self.upload_bgra_staging(bgra, img_w, img_h, src_stride, use_shader)?;
        self.present_staging(img_w, img_h, frame, "BGRA to backbuffer")
    }

    pub fn reblit_staging(&mut self, frame: u32) -> Result<ID3D11Query> {
        let (img_w, img_h) = self.staging_size;
        require(img_w > 0 && img_h > 0, "staging BGRA texture")?;
        self.present_staging(img_w, img_h, frame, "BGRA reblit")
    }

    fn present_staging(
        &mut self,
        img_w: u32,
        img_h: u32,
        frame: u32,
        label: &str,
    ) -> Result<ID3D11Query> {
        if self.backend == PresentBackend::Shader {
            if self.staging_srv.is_none() {
                let tex = self
                    .staging_tex
                    .as_ref()
                    .ok_or_else(|| Error::new("staging BGRA texture"))?;
                let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_SRV {
                            MostDetailedMip: 0,
                            MipLevels: 1,
                        },
                    },
                };
                let mut srv = None;
                hr(
                    unsafe {
                        self.domain
                            .device
                            .CreateShaderResourceView(tex, Some(&srv_desc), Some(&mut srv))
                    },
                    "BGRA SRV",
                )?;
                self.staging_srv = srv;
            }
            let srv = self
                .staging_srv
                .clone()
                .ok_or_else(|| Error::new("BGRA SRV"))?;
            return self.draw_shader(false, img_w, img_h, &srv, None);
        }

        let tex = self
            .staging_tex
            .as_ref()
            .ok_or_else(|| Error::new("staging BGRA texture"))?;
        if self.staging_input_view.is_none() {
            let video_device = self
                .domain
                .video_device
                .as_ref()
                .ok_or_else(|| Error::new("video device unavailable"))?;
            let enumerator = self
                .enumerator
                .as_ref()
                .ok_or_else(|| Error::new("BGRA input view"))?;
            let mut view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC::default();
            view_desc.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
            let mut input = None;
            hr(
                unsafe {
                    video_device.CreateVideoProcessorInputView(
                        tex,
                        enumerator,
                        &view_desc,
                        Some(&mut input),
                    )
                },
                "BGRA input view",
            )?;
            self.staging_input_view = input;
        }
        let input = self
            .staging_input_view
            .clone()
            .ok_or_else(|| Error::new("BGRA input view"))?;
        self.blt_view(StreamInputGuard::new(input), frame, label)
    }

    fn blt_view(
        &self,
        guard: StreamInputGuard,
        frame: u32,
        label: &str,
    ) -> Result<ID3D11Query> {
        let processor = self
            .processor
            .as_ref()
            .ok_or_else(|| Error::new("video processor unavailable"))?;
        let output_view = self
            .output_view
            .as_ref()
            .ok_or_else(|| Error::new("video processor unavailable"))?;
        let video_context = self
            .domain
            .video_context
            .as_ref()
            .ok_or_else(|| Error::new("video context unavailable"))?;
        let _gpu_lock = self.domain.lock_context();
        hr(
            unsafe {
                video_context.VideoProcessorBlt(processor, output_view, frame, &guard.stream)
            },
            label,
        )?;
        unsafe {
            self.domain.context.End(&self.completion_query);
        }
        Ok(self.completion_query.clone())
    }

    pub fn release_input_views(&mut self) {
        self.cached_array_tex = None;
        self.cached_input_views.clear();
        self.cached_srv_array_tex = None;
        self.cached_srv_slices.clear();
        self.nv12_srv_tex = None;
        self.nv12_srv_pair = None;
        self.nv12_srv_size = (0, 0);
        self.sw_nv12_y_srv = None;
        self.sw_nv12_y_tex = None;
        self.sw_nv12_uv_srv = None;
        self.sw_nv12_uv_tex = None;
        self.sw_nv12_size = (0, 0);
    }

    fn create_nv12_srv_pair(
        device: &ID3D11Device,
        tex: &ID3D11Texture2D,
        array_size: u32,
        slice: u32,
    ) -> Result<(ID3D11ShaderResourceView, ID3D11ShaderResourceView)> {
        let make_desc = |fmt| {
            let mut d = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: fmt,
                ..Default::default()
            };
            if array_size > 1 {
                d.ViewDimension = D3D_SRV_DIMENSION_TEXTURE2DARRAY;
                d.Anonymous.Texture2DArray = D3D11_TEX2D_ARRAY_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                    FirstArraySlice: slice,
                    ArraySize: 1,
                };
            } else {
                d.ViewDimension = D3D_SRV_DIMENSION_TEXTURE2D;
                d.Anonymous.Texture2D = D3D11_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                };
            }
            d
        };
        let mut srv_y = None;
        let mut srv_uv = None;
        let dy = make_desc(DXGI_FORMAT_R8_UNORM);
        let duv = make_desc(DXGI_FORMAT_R8G8_UNORM);
        hr(
            unsafe { device.CreateShaderResourceView(tex, Some(&dy), Some(&mut srv_y)) },
            "NV12 Y SRV",
        )?;
        hr(
            unsafe { device.CreateShaderResourceView(tex, Some(&duv), Some(&mut srv_uv)) },
            "NV12 UV SRV",
        )?;
        Ok((
            srv_y.ok_or_else(|| Error::new("NV12 Y SRV"))?,
            srv_uv.ok_or_else(|| Error::new("NV12 UV SRV"))?,
        ))
    }

    fn render_nv12_shader(
        &mut self,
        texture: &ID3D11Texture2D,
        desc: &D3D11_TEXTURE2D_DESC,
        slice: u32,
    ) -> Result<ID3D11Query> {
        let can_bind_directly = (desc.BindFlags & D3D11_BIND_SHADER_RESOURCE.0 as u32) != 0;
        let (srv_y, srv_uv) = if can_bind_directly && (desc.ArraySize <= 1 || slice < desc.ArraySize)
        {
            let cache_len = desc.ArraySize.max(1) as usize;
            let cache_slice = if desc.ArraySize <= 1 { 0 } else { slice as usize };
            let same = self
                .cached_srv_array_tex
                .as_ref()
                .is_some_and(|c| Interface::as_raw(c) == Interface::as_raw(texture));
            if !same || self.cached_srv_slices.len() != cache_len {
                self.cached_srv_array_tex = Some(texture.clone());
                self.cached_srv_slices = vec![None; cache_len];
            }
            if self.cached_srv_slices[cache_slice].is_none() {
                let pair = Self::create_nv12_srv_pair(
                    &self.domain.device,
                    texture,
                    desc.ArraySize.max(1),
                    cache_slice as u32,
                )?;
                self.cached_srv_slices[cache_slice] = Some(pair);
            }
            self.cached_srv_slices[cache_slice].clone().unwrap()
        } else {
            if self.nv12_srv_tex.is_none() || self.nv12_srv_size != (desc.Width, desc.Height) {
                self.nv12_srv_pair = None;
                self.nv12_srv_tex = None;
                let sdesc = D3D11_TEXTURE2D_DESC {
                    Width: desc.Width,
                    Height: desc.Height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                };
                let mut tex = None;
                hr(
                    unsafe { self.domain.device.CreateTexture2D(&sdesc, None, Some(&mut tex)) },
                    "NV12 SRV scratch",
                )?;
                let tex = tex.ok_or_else(|| Error::new("NV12 SRV scratch"))?;
                let pair = Self::create_nv12_srv_pair(&self.domain.device, &tex, 1, 0)?;
                self.nv12_srv_tex = Some(tex);
                self.nv12_srv_pair = Some(pair);
                self.nv12_srv_size = (desc.Width, desc.Height);
            }
            let dst = self.nv12_srv_tex.as_ref().unwrap();
            {
                let _gpu_lock = self.domain.lock_context();
                unsafe {
                    self.domain
                        .context
                        .CopySubresourceRegion(dst, 0, 0, 0, 0, texture, slice, None);
                }
            }
            self.nv12_srv_pair.clone().unwrap()
        };
        self.draw_shader(true, desc.Width, desc.Height, &srv_y, Some(&srv_uv))
    }

    pub fn render(
        &mut self,
        sample: &IMFSample,
        frame: u32,
        format: &VideoFormat,
    ) -> Result<ID3D11Query> {
        self.render_sample_with_coded_height(
            sample,
            frame,
            format.is_bgra,
            format.is_sw_nv12,
            format.width,
            format.height,
            format.coded_height,
        )
    }

    pub fn render_sample(
        &mut self,
        sample: &IMFSample,
        frame: u32,
        is_bgra: bool,
        is_sw_nv12: bool,
        width: u32,
        height: u32,
    ) -> Result<ID3D11Query> {
        self.render_sample_with_coded_height(sample, frame, is_bgra, is_sw_nv12, width, height, 0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_sample_with_coded_height(
        &mut self,
        sample: &IMFSample,
        frame: u32,
        is_bgra: bool,
        is_sw_nv12: bool,
        width: u32,
        height: u32,
        coded_height: u32,
    ) -> Result<ID3D11Query> {
        let count = hr(unsafe { sample.GetBufferCount() }, "sample buffers")?;
        require(count >= 1, "one sample buffer")?;
        let buffer = hr(unsafe { sample.GetBufferByIndex(0) }, "sample buffer")?;
        if is_sw_nv12 {
            if count == 1 {
                if let Ok(two_d2) = buffer.cast::<IMF2DBuffer2>() {
                    struct Lock2D2Guard<'a> {
                        buf: &'a IMF2DBuffer2,
                    }
                    impl Drop for Lock2D2Guard<'_> {
                        fn drop(&mut self) {
                            unsafe {
                                let _ = self.buf.Unlock2D();
                            }
                        }
                    }
                    let mut scanline0: *mut u8 = std::ptr::null_mut();
                    let mut pitch: i32 = 0;
                    let mut buf_start: *mut u8 = std::ptr::null_mut();
                    let mut buf_len: u32 = 0;
                    if unsafe {
                        two_d2.Lock2DSize(
                            MF2DBuffer_LockFlags_Read,
                            &mut scanline0,
                            &mut pitch,
                            &mut buf_start,
                            &mut buf_len,
                        )
                    }
                    .is_ok()
                    {
                        let _unlock = Lock2D2Guard { buf: &two_d2 };
                        let even_w = (width & !1).max(2) as i32;
                        if pitch >= even_w && !scanline0.is_null() && !buf_start.is_null() {
                            let start_addr = buf_start as usize;
                            let scan_addr = scanline0 as usize;
                            let end_addr = start_addr.saturating_add(buf_len as usize);
                            if scan_addr >= start_addr && scan_addr <= end_addr {
                                let avail = end_addr - scan_addr;
                                let slice = unsafe { std::slice::from_raw_parts(scanline0, avail) };
                                return self.render_sw_nv12_coded(
                                    slice,
                                    width,
                                    height,
                                    coded_height,
                                    pitch as usize,
                                );
                            }
                        }
                    }
                }
            }
            struct LockGuard<'a> {
                buf: &'a IMFMediaBuffer,
            }
            impl Drop for LockGuard<'_> {
                fn drop(&mut self) {
                    unsafe {
                        let _ = self.buf.Unlock();
                    }
                }
            }
            let contiguous = if count > 1 {
                hr(unsafe { sample.ConvertToContiguousBuffer() }, "contiguous buffer")?
            } else {
                buffer
            };
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut len = 0u32;
            hr(
                unsafe { contiguous.Lock(&mut ptr, None, Some(&mut len)) },
                "lock SW NV12 buffer",
            )?;
            let _unlock = LockGuard { buf: &contiguous };
            require(!ptr.is_null(), "SW NV12 buffer pointer")?;
            let stride = (width & !1).max(2) as usize;
            let slice = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
            return self.render_sw_nv12_coded(slice, width, height, coded_height, stride);
        }
        if is_bgra {
            if count == 1 {
                if let Ok(two_d) = buffer.cast::<IMF2DBuffer>() {
                    struct Lock2DGuard<'a> {
                        buf: &'a IMF2DBuffer,
                    }
                    impl Drop for Lock2DGuard<'_> {
                        fn drop(&mut self) {
                            unsafe {
                                let _ = self.buf.Unlock2D();
                            }
                        }
                    }
                    let mut ptr: *mut u8 = std::ptr::null_mut();
                    let mut pitch: i32 = 0;
                    if unsafe { two_d.Lock2D(&mut ptr, &mut pitch) }.is_ok() {
                        let _unlock = Lock2DGuard { buf: &two_d };
                        let row_bytes = (width as usize) * 4;
                        if pitch >= 0 {
                            let stride = pitch as usize;
                            if stride >= row_bytes && !ptr.is_null() {
                                let bytes = (height as usize)
                                    .saturating_sub(1)
                                    .saturating_mul(stride)
                                    .saturating_add(row_bytes);
                                let slice = unsafe { std::slice::from_raw_parts(ptr, bytes) };
                                return self.render_bgra(slice, width, height, stride, frame);
                            }
                        } else if !ptr.is_null() {
                            let stride = pitch.unsigned_abs() as usize;
                            if stride >= row_bytes {
                                let mut flip = std::mem::take(&mut self.flip_scratch);
                                let total = row_bytes.saturating_mul(height as usize);
                                flip.resize(total, 0);
                                for y in 0..height as usize {
                                    unsafe {
                                        let src = ptr.offset((y as isize) * (pitch as isize));
                                        std::ptr::copy_nonoverlapping(
                                            src,
                                            flip.as_mut_ptr().add(y * row_bytes),
                                            row_bytes,
                                        );
                                    }
                                }
                                let result = self.render_bgra(&flip, width, height, row_bytes, frame);
                                self.flip_scratch = flip;
                                return result;
                            }
                        }
                    }
                }
            }
            struct LockGuard<'a> {
                buf: &'a IMFMediaBuffer,
            }
            impl Drop for LockGuard<'_> {
                fn drop(&mut self) {
                    unsafe {
                        let _ = self.buf.Unlock();
                    }
                }
            }
            let contiguous = if count > 1 {
                hr(unsafe { sample.ConvertToContiguousBuffer() }, "contiguous buffer")?
            } else {
                buffer
            };
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut len = 0u32;
            hr(
                unsafe { contiguous.Lock(&mut ptr, None, Some(&mut len)) },
                "lock BGRA buffer",
            )?;
            let _unlock = LockGuard { buf: &contiguous };
            let stride = ((width as usize) * 4).max(1);
            let slice = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
            return self.render_bgra(slice, width, height, stride, frame);
        }

        let interlaced = unsafe { sample.GetUINT32(&MFSampleExtension_Interlaced) }.unwrap_or(0);
        require(interlaced == 0, "interlaced decoded sample unsupported")?;
        let gpu: IMFDXGIBuffer = buffer.cast().map_err(|error| {
            Error::new(format!(
                "GPU-backed NV12 required; HRESULT={}",
                error.code().0 as u32
            ))
        })?;
        let mut texture_raw: *mut core::ffi::c_void = std::ptr::null_mut();
        hr(
            unsafe { gpu.GetResource(&ID3D11Texture2D::IID, &mut texture_raw) },
            "NV12 texture",
        )?;
        let texture: ID3D11Texture2D = if texture_raw.is_null() {
            return Err(Error::new("NV12 texture"));
        } else {
            unsafe { Interface::from_raw(texture_raw) }
        };
        let owner = hr(unsafe { texture.GetDevice() }, "same device sample")?;
        require(
            Interface::as_raw(&owner) == Interface::as_raw(&self.domain.device),
            "same device sample",
        )?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };
        require(
            desc.Format == DXGI_FORMAT_NV12
                && desc.CPUAccessFlags == 0
                && desc.Width >= width
                && desc.Height >= height,
            "native NV12 dimensions",
        )?;
        require(
            desc.BindFlags & D3D11_BIND_DECODER.0 as u32 != 0,
            "Native decoder surface required",
        )?;
        self.decoder_array_size = desc.ArraySize;
        let slice = hr(unsafe { gpu.GetSubresourceIndex() }, "sample slice")?;

        if self.backend == PresentBackend::DirectCompNv12 {
            let backbuffer = self
                .backbuffer
                .as_ref()
                .ok_or_else(|| Error::new("dcomp backbuffer missing"))?;
            let clamped = clamp_dcomp_copy_box(
                self.dcomp_box,
                desc.Width,
                desc.Height,
                self.swap_width,
                self.swap_height,
            )
            .ok_or_else(|| Error::new("NV12 dcomp crop bounds"))?;
            let _gpu_lock = self.domain.lock_context();
            unsafe {
                self.domain.context.CopySubresourceRegion(
                    backbuffer,
                    0,
                    0,
                    0,
                    0,
                    &texture,
                    slice,
                    Some(&clamped),
                );
                self.domain.context.End(&self.completion_query);
            }
            return Ok(self.completion_query.clone());
        }

        if self.backend == PresentBackend::Shader {
            match self.render_nv12_shader(&texture, &desc, slice) {
                Ok(q) => return Ok(q),
                Err(err) => {
                    if self.domain.video_device.is_some()
                        && self.prepare_video_processor(&self.last_format.clone()).is_ok()
                    {
                        // Fall through to legacy VideoProcessor below.
                    } else {
                        return Err(err);
                    }
                }
            }
        }

        let video_device = self
            .domain
            .video_device
            .as_ref()
            .ok_or_else(|| Error::new("video device unavailable"))?;
        let enumerator = self
            .enumerator
            .as_ref()
            .ok_or_else(|| Error::new("decoded input view"))?;
        let input = if desc.ArraySize > 1 && (slice as usize) < (desc.ArraySize as usize) {
            let same_tex = self.cached_array_tex.as_ref().is_some_and(|cached| {
                Interface::as_raw(cached) == Interface::as_raw(&texture)
            });
            if !same_tex || self.cached_input_views.len() != desc.ArraySize as usize {
                self.cached_array_tex = Some(texture.clone());
                self.cached_input_views = vec![None; desc.ArraySize as usize];
            }
            if self.cached_input_views[slice as usize].is_none() {
                let mut view = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC::default();
                view.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
                view.Anonymous.Texture2D = D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: slice,
                };
                let mut created = None;
                hr(
                    unsafe {
                        video_device.CreateVideoProcessorInputView(
                            &texture,
                            enumerator,
                            &view,
                            Some(&mut created),
                        )
                    },
                    "decoded input view",
                )?;
                self.cached_input_views[slice as usize] = created;
            }
            self.cached_input_views[slice as usize]
                .clone()
                .ok_or_else(|| Error::new("decoded input view"))?
        } else {
            let mut view = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC::default();
            view.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
            view.Anonymous.Texture2D = D3D11_TEX2D_VPIV {
                MipSlice: 0,
                ArraySlice: slice,
            };
            let mut input = None;
            hr(
                unsafe {
                    video_device.CreateVideoProcessorInputView(
                        &texture,
                        enumerator,
                        &view,
                        Some(&mut input),
                    )
                },
                "decoded input view",
            )?;
            input.ok_or_else(|| Error::new("decoded input view"))?
        };
        self.blt_view(StreamInputGuard::new(input), frame, "NV12 to BGRA backbuffer")
    }

    pub fn submit(&self, nonblocking: bool) -> i32 {
        let Some(swap) = &self.swap else {
            return 0;
        };
        let flags = if nonblocking && self.swap_effect != DXGI_SWAP_EFFECT_DISCARD {
            DXGI_PRESENT_DO_NOT_WAIT
        } else {
            windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)
        };
        if self.swap_effect == DXGI_SWAP_EFFECT_DISCARD {
            return unsafe { swap.Present(1, flags).0 };
        }
        let params = DXGI_PRESENT_PARAMETERS::default();
        let code = unsafe { swap.Present1(1, flags, &params).0 };
        if matches!(code as u32, 0x887A_0004 | 0x8000_4001) {
            unsafe { swap.Present(1, flags).0 }
        } else {
            code
        }
    }

    pub fn test_occlusion(&self) -> i32 {
        let Some(swap) = &self.swap else {
            return 0;
        };
        if self.swap_effect == DXGI_SWAP_EFFECT_DISCARD {
            return unsafe { swap.Present(0, DXGI_PRESENT_TEST).0 };
        }
        let params = DXGI_PRESENT_PARAMETERS::default();
        let code = unsafe { swap.Present1(0, DXGI_PRESENT_TEST, &params).0 };
        if matches!(code as u32, 0x887A_0004 | 0x8000_4001) {
            unsafe { swap.Present(0, DXGI_PRESENT_TEST).0 }
        } else {
            code
        }
    }
}

impl Drop for VideoPresenter {
    fn drop(&mut self) {
        self.clear_transition_state();
        self.release_swapchain();
        self.staging_srv = None;
        self.staging_tex = None;
        self.shader = None;
        self.nv12_srv_pair = None;
        self.nv12_srv_tex = None;
        self.cached_srv_slices.clear();
        self.cached_srv_array_tex = None;
    }
}

pub fn configure_reader(
    reader: &IMFSourceReader,
    domain: &AdapterDomain,
    allow_hw: bool,
) -> Result<VideoFormat> {
    hr(
        unsafe { reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) },
        "deselect audio and other streams",
    )?;
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    hr(
        unsafe { reader.SetStreamSelection(stream, true) },
        "video only",
    )?;
    let native = hr(
        unsafe { reader.GetNativeMediaType(stream, 0) },
        "native media type",
    )?;
    let codec = hr(unsafe { native.GetGUID(&MF_MT_SUBTYPE) }, "native codec")?;
    capability::rejection(&native)?;
    require(
        capability::decoder_installed(&codec),
        "Missing Windows codec: install its native decoder or choose H.264",
    )?;
    let mut format = VideoFormat {
        codec,
        ..Default::default()
    };
    let (width, height) = capability::mf_size(&native, &MF_MT_FRAME_SIZE)?;
    format.width = width;
    format.height = height;
    format.profile = unsafe { native.GetUINT32(&MF_MT_MPEG2_PROFILE) }.unwrap_or(0);
    let (rate, denominator) = capability::mf_ratio(&native, &MF_MT_FRAME_RATE).unwrap_or((30, 1));
    format.rate = rate;
    format.denominator = denominator;
    let hw_configs = if allow_hw {
        if let Some(video_device) = domain.video_device.as_ref() {
            let profile = capability::decoder_profile(&codec);
            let hw_supported = unsafe {
                video_device.CheckVideoDecoderFormat(&profile, DXGI_FORMAT_NV12)
            }
            .map(|b| b.as_bool())
            .unwrap_or(false);
            if hw_supported {
                let description = D3D11_VIDEO_DECODER_DESC {
                    Guid: profile,
                    SampleWidth: format.width,
                    SampleHeight: format.height,
                    OutputFormat: DXGI_FORMAT_NV12,
                };
                unsafe { video_device.GetVideoDecoderConfigCount(&description) }.unwrap_or(0)
            } else {
                0
            }
        } else {
            0
        }
    } else {
        0
    };
    let interlace = unsafe { native.GetUINT32(&MF_MT_INTERLACE_MODE) }.unwrap_or(0);
    require(
        capability::progressive_interlace(Some(interlace)),
        "progressive or sample-described video required",
    )?;
    let rotation = unsafe { native.GetUINT32(&MF_MT_VIDEO_ROTATION) }.unwrap_or(0);
    require(
        capability::rotation_supported(Some(rotation)),
        "unsupported video rotation angle",
    )?;
    format.rotation = rotation;
    if let Ok((par_n, par_d)) = capability::mf_ratio(&native, &MF_MT_PIXEL_ASPECT_RATIO) {
        require(par_n != 0 && par_n == par_d, "square pixels required")?;
    }
    format.source = RECT {
        left: 0,
        top: 0,
        right: format.width as i32,
        bottom: format.height as i32,
    };
    let mut area_bytes = [0u8; std::mem::size_of::<MFVideoArea>()];
    if unsafe { native.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area_bytes, None) }.is_ok() {
        let area: MFVideoArea =
            unsafe { std::ptr::read_unaligned(area_bytes.as_ptr() as *const _) };
        require(
            area.OffsetX.fract == 0 && area.OffsetY.fract == 0,
            "integral clean aperture required",
        )?;
        format.source = RECT {
            left: i32::from(area.OffsetX.value),
            top: i32::from(area.OffsetY.value),
            right: i32::from(area.OffsetX.value) + area.Area.cx,
            bottom: i32::from(area.OffsetY.value) + area.Area.cy,
        };
        require(
            format.source.left >= 0
                && format.source.top >= 0
                && format.source.right <= format.width as i32
                && format.source.bottom <= format.height as i32
                && area.Area.cx > 0
                && area.Area.cy > 0,
            "clean aperture bounds",
        )?;
    }
    let mut matrix = MFVideoTransferMatrix_Unknown.0 as u32;
    let mut range = MFNominalRange_Unknown.0 as u32;
    let mut transfer = MFVideoTransFunc_Unknown.0 as u32;
    let mut primaries = MFVideoPrimaries_Unknown.0 as u32;
    if let Ok(value) = unsafe { native.GetUINT32(&MF_MT_YUV_MATRIX) } {
        matrix = value;
        require(
            capability::sdr_matrix_supported(value),
            "SDR color matrix (BT.709/BT.601) required",
        )?;
    }
    if let Ok(value) = unsafe { native.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE) } {
        range = value;
        require(
            capability::sdr_nominal_range_supported(value),
            "SDR nominal range required",
        )?;
    }
    if let Ok(value) = unsafe { native.GetUINT32(&MF_MT_TRANSFER_FUNCTION) } {
        transfer = value;
        require(
            capability::sdr_transfer_supported(value),
            "SDR transfer function required",
        )?;
    }
    if let Ok(value) = unsafe { native.GetUINT32(&MF_MT_VIDEO_PRIMARIES) } {
        primaries = value;
        require(
            capability::sdr_primaries_supported(value),
            "SDR color primaries required",
        )?;
    }
    format.yuv_matrix = if matrix == MFVideoTransferMatrix_BT601.0 as u32 {
        MFVideoTransferMatrix_BT601.0 as u32
    } else {
        MFVideoTransferMatrix_BT709.0 as u32
    };
    format.nominal_range = if range == MFNominalRange_0_255.0 as u32 {
        MFNominalRange_0_255.0 as u32
    } else {
        MFNominalRange_16_235.0 as u32
    };
    let can_present_nv12 =
        domain.supports_dcomp_nv12 || domain.supports_nv12_srv || domain.video_device.is_some();
    let hw_ok = if allow_hw && can_present_nv12 && hw_configs > 0 && domain.manager.is_some() {
        let desired = hr(unsafe { MFCreateMediaType() }, "NV12 type")?;
        hr(
            unsafe { desired.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video) },
            "video major",
        )?;
        hr(
            unsafe { desired.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12) },
            "NV12 subtype",
        )?;
        if unsafe { reader.SetCurrentMediaType(stream, None, &desired) }.is_ok() {
            unsafe { reader.GetCurrentMediaType(stream) }
                .and_then(|actual| unsafe { actual.GetGUID(&MF_MT_SUBTYPE) })
                .is_ok_and(|sub| sub == MFVideoFormat_NV12)
        } else {
            false
        }
    } else {
        false
    };
    if !hw_ok {
        let sw_nv12_ok = if domain.supports_sw_nv12_planes && format.width >= 2 && format.height >= 2
        {
            let desired = hr(unsafe { MFCreateMediaType() }, "SW NV12 type")?;
            hr(
                unsafe { desired.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video) },
                "video major",
            )?;
            hr(
                unsafe { desired.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12) },
                "SW NV12 subtype",
            )?;
            if unsafe { reader.SetCurrentMediaType(stream, None, &desired) }.is_ok() {
                unsafe { reader.GetCurrentMediaType(stream) }
                    .and_then(|actual| unsafe { actual.GetGUID(&MF_MT_SUBTYPE) })
                    .is_ok_and(|sub| sub == MFVideoFormat_NV12)
            } else {
                false
            }
        } else {
            false
        };
        if sw_nv12_ok {
            format.is_sw_nv12 = true;
            format.is_bgra = false;
        } else {
            let desired = hr(unsafe { MFCreateMediaType() }, "RGB32 type")?;
            hr(
                unsafe { desired.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video) },
                "video major",
            )?;
            hr(
                unsafe { desired.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32) },
                "RGB32 subtype",
            )?;
            hr(
                unsafe { reader.SetCurrentMediaType(stream, None, &desired) },
                "SW RGB32 negotiation",
            )?;
            let actual = hr(
                unsafe { reader.GetCurrentMediaType(stream) },
                "decoded RGB32 type",
            )?;
            let subtype = hr(unsafe { actual.GetGUID(&MF_MT_SUBTYPE) }, "decoded subtype")?;
            require(subtype == MFVideoFormat_RGB32, "decoded RGB32")?;
            format.is_bgra = true;
            format.is_sw_nv12 = false;
        }
    }
    format
        .json
        .set("codec", capability::codec_name(&codec))
        .set("width", f64::from(format.width))
        .set("height", f64::from(format.height))
        .set("native_interlace_mode", f64::from(interlace))
        .set("rate_numerator", f64::from(format.rate))
        .set("rate_denominator", f64::from(format.denominator))
        .set("rotation", f64::from(format.rotation))
        .set(
            "decode_mode",
            if format.is_bgra {
                "software-rgb32"
            } else if format.is_sw_nv12 {
                "software-nv12"
            } else {
                "hardware-nv12"
            },
        )
        .set("adapter_name", domain.adapter_name.clone())
        .set("feature_level", feature_level_name(domain.feature_level))
        .set(
            "yuv_matrix",
            if format.yuv_matrix == MFVideoTransferMatrix_BT601.0 as u32 {
                "BT601"
            } else {
                "BT709"
            },
        )
        .set(
            "nominal_range",
            if format.nominal_range == MFNominalRange_0_255.0 as u32 {
                "full_0_255"
            } else {
                "studio_16_235"
            },
        )
        .set(
            "color_policy",
            "SDR (BT.709/BT.601/sRGB, studio or full range); missing metadata defaults to BT.709 studio; HDR/BT.2020/10-bit rejected",
        );
    let _ = (transfer, primaries);
    Ok(format)
}

/// Read-only DXGI video-memory budget probe for a target adapter LUID (or first hardware adapter when 0).
pub fn graphics_budget_available(adapter_luid: u64) -> bool {
    let Ok(factory) =
        (unsafe { CreateDXGIFactory1::<windows::Win32::Graphics::Dxgi::IDXGIFactory1>() })
    else {
        return true;
    };
    for index in 0u32..64 {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let luid = litewall_win::mapping::luid(desc.AdapterLuid);
        if adapter_luid != 0 {
            if luid != adapter_luid {
                continue;
            }
        } else if (desc.Flags & 2) != 0 {
            continue;
        }
        if let Ok(budget_adapter) = adapter.cast::<IDXGIAdapter3>() {
            for group in [
                DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
                DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
            ] {
                let mut info =
                    windows::Win32::Graphics::Dxgi::DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                if unsafe { budget_adapter.QueryVideoMemoryInfo(0, group, &mut info) }.is_ok()
                    && info.Budget > 0
                    && info.CurrentUsage > info.Budget
                {
                    return false;
                }
            }
        }
        return true;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_video_processor_input_view_succeeds() {
        let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory1 =
            unsafe { CreateDXGIFactory1() }.expect("factory");
        let mut tested = 0usize;
        for idx in 0..8 {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(idx) }) else {
                break;
            };
            let Ok(domain) = AdapterDomain::new(
                adapter,
                ResourceIdentity {
                    id: 1,
                    generation: 1,
                },
            ) else {
                continue;
            };
            let Some(video_device) = domain.video_device.as_ref() else {
                continue;
            };
            let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: DXGI_RATIONAL {
                    Numerator: 60,
                    Denominator: 1,
                },
                InputWidth: 640,
                InputHeight: 360,
                OutputFrameRate: DXGI_RATIONAL {
                    Numerator: 60,
                    Denominator: 1,
                },
                OutputWidth: 1920,
                OutputHeight: 1080,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            };
            let enumerator =
                unsafe { video_device.CreateVideoProcessorEnumerator(&desc) }.expect("enumerator");
            let fmt_sup =
                unsafe { enumerator.CheckVideoProcessorFormat(DXGI_FORMAT_B8G8R8A8_UNORM) }
                    .unwrap_or(0);
            if fmt_sup & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT.0 as u32 == 0 {
                continue;
            }
            let td = D3D11_TEXTURE2D_DESC {
                Width: 640,
                Height: 360,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: 0,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut tex = None;
            unsafe { domain.device.CreateTexture2D(&td, None, Some(&mut tex)) }
                .expect("BGRA default texture");
            let tex = tex.expect("BGRA texture");
            let view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            let mut view = None;
            unsafe {
                video_device.CreateVideoProcessorInputView(
                    &tex,
                    &enumerator,
                    &view_desc,
                    Some(&mut view),
                )
            }
            .expect("CreateVideoProcessorInputView for BGRA D3D11_USAGE_DEFAULT");
            assert!(view.is_some());
            tested += 1;
        }
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            assert!(
                tested >= 1,
                "at least one hardware adapter should support BGRA VideoProcessorInputView"
            );
        }
    }

    #[test]
    fn shader_pipeline_initializes_with_precompiled_bytecode() {
        let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory1 =
            unsafe { CreateDXGIFactory1() }.expect("factory");
        let mut checked = 0usize;
        for idx in 0..8 {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(idx) }) else {
                break;
            };
            let Ok(domain) = AdapterDomain::new(
                adapter,
                ResourceIdentity {
                    id: 1,
                    generation: 1,
                },
            ) else {
                continue;
            };
            let mut pipe = ShaderPipeline::new(&domain.device).expect("shader pipeline");
            assert!(ShaderPipeline::ensure_ps(
                &domain.device,
                &mut pipe.ps_bgra_fast,
                shaders::PS_BGRA_FAST
            )
            .is_ok());
            assert!(ShaderPipeline::ensure_ps(
                &domain.device,
                &mut pipe.ps_bgra_sharp,
                shaders::PS_BGRA_SHARP
            )
            .is_ok());
            assert!(ShaderPipeline::ensure_ps(
                &domain.device,
                &mut pipe.ps_bgra_crossfade,
                shaders::PS_BGRA_CROSSFADE
            )
            .is_ok());
            if domain.supports_nv12_srv {
                assert!(ShaderPipeline::ensure_ps(
                    &domain.device,
                    &mut pipe.ps_nv12_fast,
                    shaders::PS_NV12_FAST
                )
                .is_ok());
                assert!(ShaderPipeline::ensure_ps(
                    &domain.device,
                    &mut pipe.ps_nv12_visual,
                    shaders::PS_NV12_VISUAL
                )
                .is_ok());
                assert!(ShaderPipeline::ensure_ps(
                    &domain.device,
                    &mut pipe.ps_nv12_sharp,
                    shaders::PS_NV12_SHARP
                )
                .is_ok());
                assert!(ShaderPipeline::ensure_ps(
                    &domain.device,
                    &mut pipe.ps_nv12_crossfade,
                    shaders::PS_NV12_CROSSFADE
                )
                .is_ok());
            }
            checked += 1;
        }
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            assert!(checked >= 1);
        }
    }

    #[test]
    fn swapchain_size_caps_at_source_resolution_without_upscale() {
        let src_1080 = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert_eq!(
            super::compute_swapchain_size(src_1080, None, 2560, 1440, "fill", 0, false),
            (1920, 1080)
        );
        assert_eq!(
            super::compute_swapchain_size(src_1080, None, 2560, 1440, "fit", 0, false),
            (1920, 1080)
        );
        let src_4k = RECT {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 2160,
        };
        assert_eq!(
            super::compute_swapchain_size(src_4k, None, 2560, 1440, "fill", 0, false),
            (2560, 1440)
        );
        let odd_src = RECT {
            left: 0,
            top: 0,
            right: 1921,
            bottom: 1081,
        };
        assert_eq!(
            super::compute_swapchain_size(odd_src, None, 2560, 1440, "fill", 0, true),
            (1920, 1080)
        );
    }

    #[test]
    fn graphics_budget_available_queries_default_adapter() {
        let _ = super::graphics_budget_available(0);
        assert!(super::graphics_budget_available(u64::MAX));
    }

    #[test]
    fn filter_cap_bitmask_uses_d3d11_enum_positions() {
        assert!(super::filter_cap_supported(
            D3D11_VIDEO_PROCESSOR_FILTER_CAPS_SATURATION.0 as u32,
            D3D11_VIDEO_PROCESSOR_FILTER_SATURATION
        ));
        assert!(!super::filter_cap_supported(
            D3D11_VIDEO_PROCESSOR_FILTER_CAPS_HUE.0 as u32,
            D3D11_VIDEO_PROCESSOR_FILTER_SATURATION
        ));
        assert!(super::filter_cap_supported(
            D3D11_VIDEO_PROCESSOR_FILTER_CAPS_EDGE_ENHANCEMENT.0 as u32,
            D3D11_VIDEO_PROCESSOR_FILTER_EDGE_ENHANCEMENT
        ));
    }

    #[test]
    fn compute_fit_rects_handles_rotation_and_center_fill_fit() {
        let base = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let (src0, dst0) = super::compute_fit_rects(base, None, 1080, 1920, "fit", 0);
        assert_eq!((src0.left, src0.top, src0.right, src0.bottom), (0, 0, 1920, 1080));
        assert_eq!((dst0.left, dst0.right), (0, 1080));
        assert!(dst0.bottom - dst0.top < 1920);

        let (src90, dst90) = super::compute_fit_rects(base, None, 1080, 1920, "fill", 90);
        assert_eq!((src90.left, src90.top, src90.right, src90.bottom), (0, 0, 1920, 1080));
        assert_eq!((dst90.left, dst90.top, dst90.right, dst90.bottom), (0, 0, 1080, 1920));

        let (src_c, dst_c) = super::compute_fit_rects(base, None, 1920, 1080, "center", 90);
        assert_eq!(src_c.bottom - src_c.top, 1080);
        assert_eq!(src_c.right - src_c.left, 1080);
        assert_eq!(src_c.left, 420);
        assert_eq!(dst_c.right - dst_c.left, 1080);
        assert_eq!(dst_c.left, 420);
        assert_eq!(dst_c.bottom - dst_c.top, 1080);

        // Landscape 1920x1080 duplicated onto vertical 1080x1920 monitor across all fit modes.
        let (fill_src, fill_dst) = super::compute_fit_rects(base, None, 1080, 1920, "fill", 0);
        assert_eq!((fill_src.top, fill_src.bottom), (0, 1080));
        assert!(fill_src.right - fill_src.left < 1920);
        assert_eq!((fill_dst.left, fill_dst.top, fill_dst.right, fill_dst.bottom), (0, 0, 1080, 1920));
        assert_eq!(
            super::compute_swapchain_size(base, None, 1080, 1920, "fill", 0, false),
            (608, 1080)
        );
        let (stretch_src, stretch_dst) =
            super::compute_fit_rects(base, None, 1080, 1920, "stretch", 0);
        assert_eq!((stretch_src.left, stretch_src.right), (0, 1920));
        assert_eq!((stretch_dst.right, stretch_dst.bottom), (1080, 1920));
        let (center_src, center_dst) =
            super::compute_fit_rects(base, None, 1080, 1920, "center", 0);
        assert_eq!(center_src.right - center_src.left, 1080);
        assert_eq!(center_dst.right - center_dst.left, 1080);
        assert_eq!(center_dst.bottom - center_dst.top, 1080);
    }

    #[test]
    fn warp_fallback_and_shader_pipeline_work() {
        let (device, _context, level) =
            super::create_warp_d3d_device(D3D11_CREATE_DEVICE_BGRA_SUPPORT).expect("WARP D3D11");
        assert!(level.0 >= D3D_FEATURE_LEVEL_9_1.0);
        let pipeline = super::ShaderPipeline::new(&device).expect("shader pipeline on WARP");
        drop(pipeline);
    }

    #[test]
    fn crossfade_eased_alpha_is_monotonic_and_bounded() {
        assert_eq!(super::crossfade_eased_alpha(0, 0), 1.0);
        assert_eq!(super::crossfade_eased_alpha(0, 5_000_000), 0.0);
        let q1 = super::crossfade_eased_alpha(1_250_000, 5_000_000);
        let mid = super::crossfade_eased_alpha(2_500_000, 5_000_000);
        let q3 = super::crossfade_eased_alpha(3_750_000, 5_000_000);
        assert!((mid - 0.5).abs() < 1e-5, "mid={mid}");
        assert!(q1 > 0.0 && q1 < mid && mid < q3 && q3 < 1.0);
        assert_eq!(super::crossfade_eased_alpha(5_000_000, 5_000_000), 1.0);
        assert_eq!(super::crossfade_eased_alpha(9_000_000, 5_000_000), 1.0);
    }

    #[test]
    fn budget_unavailable_hr_recognizes_wddm1_legacy_errors() {
        assert!(super::is_budget_unavailable_hr(0x8876_086Au32 as i32));
        assert!(super::is_budget_unavailable_hr(0x887A_0004u32 as i32));
        assert!(super::is_budget_unavailable_hr(0x8000_4001u32 as i32));
        assert!(!super::is_budget_unavailable_hr(0));
    }

    #[test]
    fn validate_nv12_planes_handles_padded_and_truncated_buffers() {
        // Exact tightly-packed 4x4 NV12 = 16 Y + 8 UV = 24 bytes
        assert_eq!(super::validate_nv12_planes(24, 4, 4, 4), Some((4, 4, 16, 16)));
        assert_eq!(super::validate_nv12_planes(23, 4, 4, 4), None);
        // Padded stride (stride=8 for width=4, height=4 -> 8*4 + 8*2 = 48 bytes)
        assert_eq!(super::validate_nv12_planes(48, 4, 4, 8), Some((4, 4, 32, 32)));
        assert_eq!(super::validate_nv12_planes(47, 4, 4, 8), None);
        // Rejects stride < even_w and degenerate dimensions
        assert_eq!(super::validate_nv12_planes(100, 8, 4, 6), None);
        assert_eq!(super::validate_nv12_planes(100, 1, 4, 4), None);
        // Non-mod-16 coded height (1600x900 coded 912 -> UV offset = 1_459_200)
        let len_900_coded_912 = 1600usize * 912 * 3 / 2;
        assert_eq!(
            super::validate_nv12_planes_with_coded_height(
                len_900_coded_912,
                1600,
                900,
                912,
                1600
            ),
            Some((1600, 900, 1_459_200, 1_459_200))
        );
        assert_eq!(
            super::validate_nv12_planes(len_900_coded_912, 1600, 900, 1600),
            Some((1600, 900, 1_459_200, 1_459_200))
        );
        // 1920x1080 coded 1088 -> UV offset = 2_088_960
        let len_1080_coded_1088 = 1920usize * 1088 * 3 / 2;
        assert_eq!(
            super::validate_nv12_planes_with_coded_height(
                len_1080_coded_1088,
                1920,
                1080,
                1088,
                1920
            ),
            Some((1920, 1080, 2_088_960, 2_088_960))
        );
        assert_eq!(
            super::validate_nv12_planes(len_1080_coded_1088, 1920, 1080, 1920),
            Some((1920, 1080, 2_088_960, 2_088_960))
        );
    }

    #[test]
    fn compute_shader_src_rect_insets_padded_edges_only() {
        let cropped = RECT {
            left: 0,
            top: 0,
            right: 1600,
            bottom: 900,
        };
        let r_nv12 = super::compute_shader_src_rect(cropped, 1600, 912, true);
        assert!((r_nv12[0] - 0.0).abs() < 1e-6);
        assert!((r_nv12[1] - 0.0).abs() < 1e-6);
        assert!((r_nv12[2] - 1.0).abs() < 1e-6);
        assert!((r_nv12[3] - (899.0 / 912.0)).abs() < 1e-6);

        let r_rgb = super::compute_shader_src_rect(cropped, 1600, 912, false);
        assert!((r_rgb[3] - (899.5 / 912.0)).abs() < 1e-6);

        let full = super::compute_shader_src_rect(cropped, 1600, 900, true);
        assert!((full[2] - 1.0).abs() < 1e-6);
        assert!((full[3] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn scaled_swapchain_size_respects_percent_and_tier_cap() {
        let src_4k = RECT {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 2160,
        };
        assert_eq!(
            super::compute_scaled_swapchain_size(src_4k, None, 1920, 1080, "fill", 0, false, 100, 0, 0),
            (1920, 1080)
        );
        // 85% of 1920x1080 = 1632x918, capped by 1600x900 -> 1600x900
        assert_eq!(
            super::compute_scaled_swapchain_size(
                src_4k, None, 1920, 1080, "fill", 0, false, 85, 1600, 900
            ),
            (1600, 900)
        );
        // Legacy cap 1280x720 at 70%
        assert_eq!(
            super::compute_scaled_swapchain_size(
                src_4k, None, 1920, 1080, "fill", 0, false, 70, 1280, 720
            ),
            (1280, 720)
        );
        // Portrait keeps orientation when capping
        let src_portrait = RECT {
            left: 0,
            top: 0,
            right: 1080,
            bottom: 1920,
        };
        assert_eq!(
            super::compute_scaled_swapchain_size(
                src_portrait,
                None,
                1080,
                1920,
                "fill",
                0,
                false,
                70,
                1280,
                720
            ),
            (720, 1280)
        );
    }

    #[test]
    fn warp_sw_nv12_dynamic_upload_and_shader_draw_succeeds() {
        let (device, context, level) =
            super::create_warp_d3d_device(D3D11_CREATE_DEVICE_BGRA_SUPPORT).expect("WARP D3D11");
        if level.0 < D3D_FEATURE_LEVEL_10_0.0 || !super::probe_sw_nv12_planes(&device, level) {
            return;
        }
        let mut pipe = super::ShaderPipeline::new(&device).expect("shader pipeline");
        let w = 64u32;
        let h = 64u32;
        // Studio-range NV12 white (Y=235, U=128, V=128)
        let mut nv12 = vec![235u8; (w * h) as usize];
        nv12.resize((w * h * 3 / 2) as usize, 128u8);
        let (_, _, uv_offset, _) =
            super::validate_nv12_planes(nv12.len(), w, h, w as usize).expect("valid NV12");

        let make_dyn = |pw: u32, ph: u32, fmt| {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: pw,
                Height: ph,
                MipLevels: 1,
                ArraySize: 1,
                Format: fmt,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                MiscFlags: 0,
            };
            let mut tex = None;
            unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex)) }.expect("dyn tex");
            let tex = tex.unwrap();
            let sdesc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: fmt,
                ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_SRV {
                        MostDetailedMip: 0,
                        MipLevels: 1,
                    },
                },
            };
            let mut srv = None;
            unsafe { device.CreateShaderResourceView(&tex, Some(&sdesc), Some(&mut srv)) }
                .expect("srv");
            (tex, srv.unwrap())
        };
        let (y_tex, y_srv) = make_dyn(w, h, DXGI_FORMAT_R8_UNORM);
        let (uv_tex, uv_srv) = make_dyn(w / 2, h / 2, DXGI_FORMAT_R8G8_UNORM);

        for (tex, start, rows) in [(&y_tex, 0usize, h as usize), (&uv_tex, uv_offset, (h / 2) as usize)] {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            unsafe { context.Map(tex, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped)) }
                .expect("map");
            for r in 0..rows {
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        nv12.as_ptr().add(start + r * (w as usize)),
                        (mapped.pData as *mut u8).add(r * mapped.RowPitch as usize),
                        w as usize,
                    );
                }
            }
            unsafe { context.Unmap(tex, 0) };
        }

        let rt_desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut rt_tex = None;
        unsafe { device.CreateTexture2D(&rt_desc, None, Some(&mut rt_tex)) }.expect("rt tex");
        let rt_tex = rt_tex.unwrap();
        let mut rtv = None;
        unsafe { device.CreateRenderTargetView(&rt_tex, None, Some(&mut rtv)) }.expect("rtv");
        let rtv = rtv.unwrap();

        let params = super::ShaderParams {
            src_rect: [0.0, 0.0, 1.0, 1.0],
            dst_rect: [0.0, 0.0, 1.0, 1.0],
            color_params: [0.0, 0.0, 0.0, 0.0],
            extra: [0.0, 1.0 / w as f32, 1.0 / h as f32, 1.0],
            mode: [0.0, 0.0, 0.0, 0.0],
        };
        unsafe {
            context.UpdateSubresource(&pipe.cb, 0, None, (&params as *const super::ShaderParams).cast(), 0, 0);
        }
        let ps = pipe
            .resolve_ps(&device, true, false, true, false)
            .expect("PS_NV12_FAST");
        let vp = [D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: w as f32,
            Height: h as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }];
        let stride = std::mem::size_of::<super::QuadVertex>() as u32;
        let offset = 0u32;
        unsafe {
            context.OMSetRenderTargets(Some(&[Some(rtv)]), None);
            context.RSSetViewports(Some(&vp));
            context.RSSetState(&pipe.rasterizer);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.IASetInputLayout(&pipe.layout);
            context.IASetVertexBuffers(0, 1, Some(&Some(pipe.vb.clone())), Some(&stride), Some(&offset));
            context.VSSetShader(&pipe.vs, None);
            context.PSSetShader(&ps, None);
            context.PSSetConstantBuffers(0, Some(&[Some(pipe.cb.clone())]));
            context.PSSetSamplers(0, Some(&[Some(pipe.sampler.clone())]));
            context.PSSetShaderResources(0, Some(&[Some(y_srv), Some(uv_srv), None]));
            context.Draw(3, 0);
            context.PSSetShaderResources(0, Some(&[None, None, None]));
            context.OMSetRenderTargets(None, None);
        }

        let read_desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..rt_desc
        };
        let mut read_tex = None;
        unsafe { device.CreateTexture2D(&read_desc, None, Some(&mut read_tex)) }.expect("readback");
        let read_tex = read_tex.unwrap();
        unsafe {
            context.CopyResource(&read_tex, &rt_tex);
        }
        let mut out_mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe { context.Map(&read_tex, 0, D3D11_MAP_READ, 0, Some(&mut out_mapped)) }
            .expect("map readback");
        let px = unsafe { std::slice::from_raw_parts(out_mapped.pData as *const u8, 4) };
        let (b, g, r, a) = (px[0], px[1], px[2], px[3]);
        unsafe { context.Unmap(&read_tex, 0) };
        assert!(r >= 245 && g >= 245 && b >= 245 && a == 255, "RGBA=({r},{g},{b},{a})");
    }

    #[test]
    fn clamp_dcomp_copy_box_bounds_to_both_source_and_destination() {
        let raw = D3D11_BOX {
            left: 1,
            top: 3,
            front: 0,
            right: 1920,
            bottom: 1080,
            back: 1,
        };
        let clamped = clamp_dcomp_copy_box(raw, 1920, 1080, 1280, 720).expect("valid");
        assert_eq!(clamped.left, 0);
        assert_eq!(clamped.top, 2);
        assert_eq!(clamped.right, 1280);
        assert_eq!(clamped.bottom, 722);
        assert_eq!(clamped.left % 2, 0);
        assert_eq!(clamped.top % 2, 0);
        assert_eq!(clamped.right % 2, 0);
        assert_eq!(clamped.bottom % 2, 0);
        assert!((clamped.right - clamped.left) <= 1280);
        assert!((clamped.bottom - clamped.top) <= 720);
        assert!(clamped.right <= 1920 && clamped.bottom <= 1080);

        let smaller_src = clamp_dcomp_copy_box(raw, 640, 360, 1280, 720).expect("valid");
        assert_eq!(smaller_src.right, 640);
        assert_eq!(smaller_src.bottom, 360);

        assert!(clamp_dcomp_copy_box(raw, 1, 1080, 1280, 720).is_none());
        assert!(clamp_dcomp_copy_box(raw, 1920, 1080, 1, 720).is_none());
    }
}
