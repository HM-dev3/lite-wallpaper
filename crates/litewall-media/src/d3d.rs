//! D3D11 device domains and the video-processor presenter.

use crate::capability;
use litewall_core::settings::VisualSettings;
use litewall_core::traits::ResourceIdentity;
use litewall_core::{Error, Json, Result};
use litewall_win::error::{hr, require};
use litewall_win::OwnedHandle;
use std::sync::Arc;
use windows::core::{Interface, BOOL};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_RATIONAL,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIAdapter3, IDXGIDevice3, IDXGIFactory2, IDXGISwapChain1,
    IDXGISwapChain2, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
    DXGI_MWA_NO_ALT_ENTER, DXGI_PRESENT_DO_NOT_WAIT, DXGI_PRESENT_PARAMETERS, DXGI_PRESENT_TEST,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

pub const DXGI_STATUS_OCCLUDED_HR: i32 = 0x087A_0001;
pub const DXGI_ERROR_WAS_STILL_DRAWING_HR: i32 = 0x887A_000Au32 as i32;

#[derive(Debug, Clone)]
pub struct VideoFormat {
    pub width: u32,
    pub height: u32,
    pub rate: u32,
    pub denominator: u32,
    pub profile: u32,
    pub yuv_matrix: u32,
    pub nominal_range: u32,
    pub rotation: u32,
    pub is_bgra: bool,
    pub codec: windows::core::GUID,
    pub source: RECT,
    pub json: Json,
}

impl Default for VideoFormat {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            rate: 0,
            denominator: 0,
            profile: 0,
            yuv_matrix: 0,
            nominal_range: 0,
            rotation: 0,
            is_bgra: false,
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
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub video_device: ID3D11VideoDevice,
    pub video_context: ID3D11VideoContext,
    pub adapter: IDXGIAdapter1,
    pub manager: IMFDXGIDeviceManager,
    pub budget_event: OwnedHandle,
    pub low_memory: OwnedHandle,
    /// `IDXGIAdapter3` needs a WDDM 2.0+ driver. Older GPUs (e.g. WDDM 1.x) lack it,
    /// so the memory-budget machinery is optional and playback never depends on it.
    budget_adapter: Option<IDXGIAdapter3>,
    budget_cookie: u32,
    budget_registered: bool,
    pub adapter_name: String,
}

// Device and video interfaces are free-threaded; the immediate/video contexts
// are only touched by the media-owner thread after handoff, so shared Arc use is
// limited to identity, lifetime and serialized presentation bookkeeping.
unsafe impl Send for AdapterDomain {}
unsafe impl Sync for AdapterDomain {}

impl AdapterDomain {
    pub fn owning_adapter(window: windows::Win32::Foundation::HWND) -> Result<IDXGIAdapter1> {
        if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(window)) }.as_bool() {
            return Err(Error::new("live output window required"));
        }
        let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY) };
        litewall_win::mapping::dxgi_output_owner(monitor)
    }

    pub fn new(adapter: IDXGIAdapter1, identity: ResourceIdentity) -> Result<Self> {
        require(
            identity.id != 0 && identity.generation != 0,
            "valid owning adapter lease",
        )?;
        let desc = hr(unsafe { adapter.GetDesc1() }, "adapter description")?;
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
        let adapter_base: windows::Win32::Graphics::Dxgi::IDXGIAdapter =
            adapter.cast().map_err(|error| {
                Error::new(format!(
                    "adapter identity HRESULT={}",
                    error.code().0 as u32
                ))
            })?;
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        hr(
            unsafe {
                D3D11CreateDevice(
                    &adapter_base,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    windows::Win32::Foundation::HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            },
            "D3D11 video device",
        )?;
        let device = device.ok_or_else(|| Error::new("D3D11 video device"))?;
        let context = context.ok_or_else(|| Error::new("D3D11 video device"))?;
        let multithread: ID3D10Multithread = device.cast().map_err(|error| {
            Error::new(format!(
                "MF D3D protection HRESULT={}",
                error.code().0 as u32
            ))
        })?;
        unsafe {
            let _ = multithread.SetMultithreadProtected(true);
        }
        let video_device: ID3D11VideoDevice = device.cast().map_err(|error| {
            Error::new(format!(
                "video device interface HRESULT={}",
                error.code().0 as u32
            ))
        })?;
        let video_context: ID3D11VideoContext = context.cast().map_err(|error| {
            Error::new(format!(
                "video context interface HRESULT={}",
                error.code().0 as u32
            ))
        })?;
        let mut token = 0u32;
        let mut manager: Option<IMFDXGIDeviceManager> = None;
        hr(
            unsafe { MFCreateDXGIDeviceManager(&mut token, &mut manager) },
            "DXGI manager",
        )?;
        let manager = manager.ok_or_else(|| Error::new("DXGI manager"))?;
        hr(unsafe { manager.ResetDevice(&device, token) }, "MF device")?;
        let budget_cookie = budget_adapter.as_ref().and_then(|adapter| {
            unsafe {
                adapter.RegisterVideoMemoryBudgetChangeNotificationEvent(budget_event.get())
            }
            .ok()
        });
        let domain = Self {
            identity,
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
        };
        domain.check_budget()?;
        Ok(domain)
    }

    pub fn trim(&self) {
        unsafe {
            self.context.Flush();
        }
        if let Ok(dxgi) = self.device.cast::<IDXGIDevice3>() {
            unsafe { dxgi.Trim() };
        }
    }

    pub fn complete(&self, query: Option<&ID3D11Query>) -> Result<bool> {
        let Some(query) = query else {
            return Ok(true);
        };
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
                if self.budget_adapter.as_ref().is_some_and(|adapter| {
                    unsafe { adapter.QueryVideoMemoryInfo(0, group, &mut info) }.is_ok()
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
        for group in [
            DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
            DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
        ] {
            let mut info = windows::Win32::Graphics::Dxgi::DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            // Budget telemetry is a WDDM 2.0+ feature; when the driver cannot report
            // it, playback proceeds without the budget guard instead of failing.
            let Some(adapter) = self.budget_adapter.as_ref() else {
                return Ok(());
            };
            if unsafe { adapter.QueryVideoMemoryInfo(0, group, &mut info) }.is_err() {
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
            if let Some(adapter) = self.budget_adapter.as_ref() {
                unsafe {
                    adapter.UnregisterVideoMemoryBudgetChangeNotification(self.budget_cookie);
                }
            }
        }
        unsafe {
            self.context.ClearState();
            self.context.Flush();
        }
        self.trim();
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

pub struct VideoPresenter {
    pub domain: Arc<AdapterDomain>,
    pub swap: IDXGISwapChain1,
    pub latency_swap: IDXGISwapChain2,
    pub enumerator: Option<ID3D11VideoProcessorEnumerator>,
    pub processor: Option<ID3D11VideoProcessor>,
    pub backbuffer: Option<ID3D11Texture2D>,
    pub output_view: Option<ID3D11VideoProcessorOutputView>,
    pub staging_tex: Option<ID3D11Texture2D>,
    pub staging_input_view: Option<ID3D11VideoProcessorInputView>,
    pub staging_size: (u32, u32),
    cached_array_tex: Option<ID3D11Texture2D>,
    cached_input_views: Vec<Option<ID3D11VideoProcessorInputView>>,
    flip_scratch: Vec<u8>,
    pub completion_query: ID3D11Query,
    pub capacity: OwnedHandle,
    pub width: u32,
    pub height: u32,
    pub fit: String,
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
    pub fn new(
        domain: Arc<AdapterDomain>,
        window: windows::Win32::Foundation::HWND,
    ) -> Result<Self> {
        require(
            domain.owns(window),
            "presenter must use output-owning device domain",
        )?;
        let mut bounds = RECT::default();
        hr(
            unsafe { GetClientRect(window, &mut bounds) },
            "present bounds",
        )?;
        let width = bounds.right.max(0) as u32;
        let height = bounds.bottom.max(0) as u32;
        let factory: IDXGIFactory2 = unsafe { domain.adapter.GetParent() }
            .or_else(|_| hr(unsafe { CreateDXGIFactory1() }, "DXGI factory"))?;
        let chain = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: BOOL(0),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
        };
        let device_unknown: windows::core::IUnknown = domain.device.cast().map_err(|error| {
            Error::new(format!("host swapchain HRESULT={}", error.code().0 as u32))
        })?;
        let swap = hr(
            unsafe { factory.CreateSwapChainForHwnd(&device_unknown, window, &chain, None, None) },
            "host swapchain",
        )?;
        hr(
            unsafe { factory.MakeWindowAssociation(window, DXGI_MWA_NO_ALT_ENTER) },
            "disable fullscreen promotion",
        )?;
        let latency_swap: IDXGISwapChain2 = swap.cast().map_err(|error| {
            Error::new(format!("swap capacity HRESULT={}", error.code().0 as u32))
        })?;
        hr(
            unsafe { latency_swap.SetMaximumFrameLatency(1) },
            "maximum latency one",
        )?;
        let capacity = OwnedHandle::new(unsafe { latency_swap.GetFrameLatencyWaitableObject() })
            .ok_or_else(|| Error::new("capacity handle"))?;
        let backbuffer: ID3D11Texture2D = hr(unsafe { swap.GetBuffer(0) }, "BGRA backbuffer")?;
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
            swap,
            latency_swap,
            enumerator: None,
            processor: None,
            backbuffer: Some(backbuffer),
            output_view: None,
            staging_tex: None,
            staging_input_view: None,
            staging_size: (0, 0),
            cached_array_tex: None,
            cached_input_views: Vec::new(),
            flip_scratch: Vec::new(),
            completion_query,
            capacity,
            width,
            height,
            fit: "fill".into(),
            span_crop: None,
            last_format: VideoFormat::default(),
            last_visual: VisualSettings::default(),
            rotation_supported: false,
            decoder_array_size: 0,
            filter_mask: 0,
            active_filters: 0,
            filter_ranges: [D3D11_VIDEO_PROCESSOR_FILTER_RANGE::default(); 5],
        })
    }

    pub fn prepare(&mut self, format: &VideoFormat, fit: &str) -> Result<()> {
        self.staging_input_view = None;
        self.release_input_views();
        self.last_format = format.clone();
        self.fit = if fit.is_empty() {
            "fill".into()
        } else {
            fit.into()
        };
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
            OutputWidth: self.width.max(1),
            OutputHeight: self.height.max(1),
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        let enumerator = match unsafe {
            self.domain
                .video_device
                .CreateVideoProcessorEnumerator(&description)
        } {
            Ok(enumerator) => enumerator,
            Err(_) => {
                description.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
                hr(
                    unsafe {
                        self.domain
                            .video_device
                            .CreateVideoProcessorEnumerator(&description)
                    },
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
            unsafe {
                self.domain
                    .video_device
                    .CreateVideoProcessor(&enumerator, 0)
            },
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
                self.domain.video_device.CreateVideoProcessorOutputView(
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
        self.apply_rects();
        if !self.last_visual.neutral() {
            let saved = self.last_visual;
            self.visual(&saved);
        }
        Ok(())
    }

    pub fn set_fit(&mut self, fit: &str) {
        self.fit = if fit.is_empty() {
            "fill".into()
        } else {
            fit.into()
        };
        self.apply_rects();
    }

    pub fn set_span_crop(&mut self, crop: Option<RECT>) {
        self.span_crop = crop;
        self.apply_rects();
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let width = width.max(1);
        let height = height.max(1);
        if self.width == width && self.height == height {
            return Ok(());
        }
        self.output_view = None;
        self.backbuffer = None;
        self.staging_input_view = None;
        self.release_input_views();
        unsafe {
            self.domain.context.ClearState();
            self.domain.context.Flush();
        }
        hr(
            unsafe {
                self.swap.ResizeBuffers(
                    2,
                    width,
                    height,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
                )
            },
            "resize swapchain",
        )?;
        let backbuffer: ID3D11Texture2D =
            hr(unsafe { self.swap.GetBuffer(0) }, "resized backbuffer")?;
        self.backbuffer = Some(backbuffer);
        self.width = width;
        self.height = height;
        let fmt = self.last_format.clone();
        let fit = self.fit.clone();
        self.prepare(&fmt, &fit)
    }

    fn apply_rects(&self) {
        let Some(processor) = self.processor.as_ref() else {
            return;
        };
        if self.width == 0 || self.height == 0 {
            return;
        }
        let target = RECT {
            left: 0,
            top: 0,
            right: self.width as i32,
            bottom: self.height as i32,
        };
        let effective_rot = if self.rotation_supported {
            self.last_format.rotation
        } else {
            0
        };
        let (source, destination) = compute_fit_rects(
            self.last_format.source,
            self.span_crop,
            self.width,
            self.height,
            &self.fit,
            effective_rot,
        );
        unsafe {
            self.domain
                .video_context
                .VideoProcessorSetStreamAutoProcessingMode(processor, 0, false);
            if self.rotation_supported {
                let (enable, rot_mode) = match effective_rot {
                    90 => (true, D3D11_VIDEO_PROCESSOR_ROTATION_90),
                    180 => (true, D3D11_VIDEO_PROCESSOR_ROTATION_180),
                    270 => (true, D3D11_VIDEO_PROCESSOR_ROTATION_270),
                    _ => (false, D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY),
                };
                self.domain
                    .video_context
                    .VideoProcessorSetStreamRotation(processor, 0, enable, rot_mode);
            }
            self.domain.video_context.VideoProcessorSetOutputTargetRect(
                processor,
                true,
                Some(&target),
            );
            self.domain.video_context.VideoProcessorSetStreamSourceRect(
                processor,
                0,
                true,
                Some(&source),
            );
            self.domain.video_context.VideoProcessorSetStreamDestRect(
                processor,
                0,
                true,
                Some(&destination),
            );
            self.domain
                .video_context
                .VideoProcessorSetStreamFrameFormat(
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
            self.domain.video_context.VideoProcessorSetStreamColorSpace(
                processor,
                0,
                &input_color,
            );
            self.domain
                .video_context
                .VideoProcessorSetOutputColorSpace(processor, &output_color);
            self.domain
                .video_context
                .VideoProcessorSetOutputBackgroundColor(processor, false, &background);
        }
    }

    pub fn visual(&mut self, settings: &VisualSettings) {
        self.last_visual = *settings;
        const FILTERS: [D3D11_VIDEO_PROCESSOR_FILTER; 5] = [
            D3D11_VIDEO_PROCESSOR_FILTER_BRIGHTNESS,
            D3D11_VIDEO_PROCESSOR_FILTER_CONTRAST,
            D3D11_VIDEO_PROCESSOR_FILTER_SATURATION,
            D3D11_VIDEO_PROCESSOR_FILTER_HUE,
            D3D11_VIDEO_PROCESSOR_FILTER_EDGE_ENHANCEMENT,
        ];
        let Some(processor) = self.processor.as_ref() else {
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
                continue; // Default path performs no filter setter calls.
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
                self.domain
                    .video_context
                    .VideoProcessorSetStreamFilter(processor, 0, *filter, enabled, level);
            }
            if enabled {
                self.active_filters |= bit;
            } else {
                self.active_filters &= !bit;
            }
        }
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
        if self.staging_tex.is_none() || self.staging_size != (img_w, img_h) {
            self.staging_input_view = None;
            self.staging_tex = None;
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
                BindFlags: 0,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut tex = None;
            hr(
                unsafe { self.domain.device.CreateTexture2D(&desc, None, Some(&mut tex)) },
                "staging BGRA texture",
            )?;
            let tex = tex.ok_or_else(|| Error::new("staging BGRA texture"))?;
            self.staging_tex = Some(tex);
            self.staging_size = (img_w, img_h);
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
        } else {
            let max_rows = (bgra.len() / stride).min(img_h as usize);
            if max_rows > 0 {
                let dst_box = D3D11_BOX {
                    left: 0,
                    top: 0,
                    front: 0,
                    right: img_w,
                    bottom: max_rows as u32,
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
        }
        if self.staging_input_view.is_none() {
            let enumerator = self
                .enumerator
                .as_ref()
                .ok_or_else(|| Error::new("BGRA input view"))?;
            let mut view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC::default();
            view_desc.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
            let mut input = None;
            hr(
                unsafe {
                    self.domain.video_device.CreateVideoProcessorInputView(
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
        let guard = StreamInputGuard::new(input);
        self.blt_view(guard, frame, "BGRA to backbuffer")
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
        hr(
            unsafe {
                self.domain
                    .video_context
                    .VideoProcessorBlt(processor, output_view, frame, &guard.stream)
            },
            label,
        )?;
        unsafe {
            self.domain.context.End(&self.completion_query);
        }
        Ok(self.completion_query.clone())
    }

    pub fn reblit_staging(&mut self, frame: u32) -> Result<ID3D11Query> {
        let tex = self
            .staging_tex
            .as_ref()
            .ok_or_else(|| Error::new("staging BGRA texture"))?;
        if self.staging_input_view.is_none() {
            let enumerator = self
                .enumerator
                .as_ref()
                .ok_or_else(|| Error::new("BGRA input view"))?;
            let mut view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC::default();
            view_desc.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
            let mut input = None;
            hr(
                unsafe {
                    self.domain.video_device.CreateVideoProcessorInputView(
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
        self.blt_view(StreamInputGuard::new(input), frame, "BGRA reblit")
    }

    pub fn release_input_views(&mut self) {
        self.cached_array_tex = None;
        self.cached_input_views.clear();
    }

    pub fn render(
        &mut self,
        sample: &IMFSample,
        frame: u32,
        format: &VideoFormat,
    ) -> Result<ID3D11Query> {
        self.render_sample(sample, frame, format.is_bgra, format.width, format.height)
    }

    pub fn render_sample(
        &mut self,
        sample: &IMFSample,
        frame: u32,
        is_bgra: bool,
        width: u32,
        height: u32,
    ) -> Result<ID3D11Query> {
        let count = hr(unsafe { sample.GetBufferCount() }, "sample buffers")?;
        require(count >= 1, "one sample buffer")?;
        let buffer = hr(unsafe { sample.GetBufferByIndex(0) }, "sample buffer")?;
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
                        self.domain.video_device.CreateVideoProcessorInputView(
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
                    self.domain.video_device.CreateVideoProcessorInputView(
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
        let params = DXGI_PRESENT_PARAMETERS::default();
        unsafe {
            self.swap
                .Present1(
                    1,
                    if nonblocking {
                        DXGI_PRESENT_DO_NOT_WAIT
                    } else {
                        windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)
                    },
                    &params,
                )
                .0
        }
    }

    pub fn test_occlusion(&self) -> i32 {
        let params = DXGI_PRESENT_PARAMETERS::default();
        unsafe { self.swap.Present1(0, DXGI_PRESENT_TEST, &params).0 }
    }
}

impl Drop for VideoPresenter {
    fn drop(&mut self) {
        self.release_input_views();
        self.staging_input_view = None;
        self.staging_tex = None;
        self.output_view = None;
        self.backbuffer = None;
        self.processor = None;
        self.enumerator = None;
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
        let profile = capability::decoder_profile(&codec);
        let hw_supported = unsafe {
            domain
                .video_device
                .CheckVideoDecoderFormat(&profile, DXGI_FORMAT_NV12)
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
            unsafe { domain.video_device.GetVideoDecoderConfigCount(&description) }.unwrap_or(0)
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
    let hw_ok = if allow_hw && hw_configs > 0 {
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
    }
    format.json
        .set("codec", capability::codec_name(&codec))
        .set("width", f64::from(format.width))
        .set("height", f64::from(format.height))
        .set("native_interlace_mode", f64::from(interlace))
        .set("rate_numerator", f64::from(format.rate))
        .set("rate_denominator", f64::from(format.denominator))
        .set("rotation", f64::from(format.rotation))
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
            let enumerator = unsafe {
                domain
                    .video_device
                    .CreateVideoProcessorEnumerator(&desc)
            }
            .expect("enumerator");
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
                domain.video_device.CreateVideoProcessorInputView(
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
        // 0 deg fit 1080x1920 -> letterboxed vertically in destination
        let (src0, dst0) = super::compute_fit_rects(base, None, 1080, 1920, "fit", 0);
        assert_eq!((src0.left, src0.top, src0.right, src0.bottom), (0, 0, 1920, 1080));
        assert_eq!((dst0.left, dst0.right), (0, 1080));
        assert!(dst0.bottom - dst0.top < 1920);

        // 90 deg portrait rotated into 1080x1920 -> full-bleed fill (no crop needed)
        let (src90, dst90) = super::compute_fit_rects(base, None, 1080, 1920, "fill", 90);
        assert_eq!((src90.left, src90.top, src90.right, src90.bottom), (0, 0, 1920, 1080));
        assert_eq!((dst90.left, dst90.top, dst90.right, dst90.bottom), (0, 0, 1080, 1920));

        // 90 deg portrait centered in 1920x1080 -> source clipped to 1080x1080 around center
        let (src_c, dst_c) = super::compute_fit_rects(base, None, 1920, 1080, "center", 90);
        assert_eq!(src_c.bottom - src_c.top, 1080);
        assert_eq!(src_c.right - src_c.left, 1080);
        assert_eq!(src_c.left, 420);
        assert_eq!(dst_c.right - dst_c.left, 1080);
        assert_eq!(dst_c.left, 420);
        assert_eq!(dst_c.bottom - dst_c.top, 1080);
    }
}
