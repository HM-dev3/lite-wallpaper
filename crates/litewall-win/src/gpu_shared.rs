//! Weak-referenced shared primary hardware `ID3D11Device` registry.
//!
//! Lets `AdapterDomain` (video playback) and `TopBarCompRuntime` (Dynamic Island
//! frosted glass via `Windows.UI.Composition` + `ID2D1Device`) share a single
//! hardware `ID3D11Device` per adapter LUID, avoiding duplicate GPU driver heaps,
//! shader caches, and driver worker threads.
//!
//! Thread-safety: every shared device enables `ID3D10Multithread::SetMultithreadProtected(true)`
//! and callers sharing the immediate context guard bursts with `SharedD3dDevice::lock_context()`.
//! Ownership is strictly weak-referenced inside the registry so dropping all owners immediately
//! destroys the underlying GPU device.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_9_1, D3D_FEATURE_LEVEL_9_2,
    D3D_FEATURE_LEVEL_9_3,
};
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_FLAG, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIDevice1, IDXGIDevice3,
    IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};

pub struct D3dContextGuard<'a> {
    mt: Option<&'a ID3D10Multithread>,
}

impl Drop for D3dContextGuard<'_> {
    fn drop(&mut self) {
        if let Some(mt) = self.mt {
            unsafe {
                mt.Leave();
            }
        }
    }
}

pub struct SharedD3dDevice {
    pub adapter_luid: u64,
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub multithread: Option<ID3D10Multithread>,
    pub feature_level: D3D_FEATURE_LEVEL,
    pub has_video_support: bool,
}

// `ID3D11Device` is free-threaded; immediate-context access is serialized via
// `ID3D10Multithread` (`SetMultithreadProtected(true)` + `lock_context()`).
unsafe impl Send for SharedD3dDevice {}
unsafe impl Sync for SharedD3dDevice {}

impl SharedD3dDevice {
    pub fn lock_context(&self) -> D3dContextGuard<'_> {
        if let Some(ref mt) = self.multithread {
            unsafe {
                mt.Enter();
            }
            D3dContextGuard { mt: Some(mt) }
        } else {
            D3dContextGuard { mt: None }
        }
    }

    pub fn is_alive(&self) -> bool {
        unsafe { self.device.GetDeviceRemovedReason().is_ok() }
    }
}

fn registry() -> &'static Mutex<HashMap<u64, Weak<SharedD3dDevice>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<u64, Weak<SharedD3dDevice>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn luid_key(luid: windows::Win32::Foundation::LUID) -> u64 {
    ((luid.HighPart as u32 as u64) << 32) | (luid.LowPart as u64)
}

fn create_hardware_device(
    adapter: &IDXGIAdapter,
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
            _ => Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                0x8000_4005u32 as i32,
            ))),
        }
    };
    try_create(Some(&LEVELS)).or_else(|_| try_create(None))
}

/// Acquires (or reuses) a multithread-protected hardware `ID3D11Device` for `adapter`.
pub fn acquire_for_adapter(adapter: &IDXGIAdapter1) -> windows::core::Result<Arc<SharedD3dDevice>> {
    let desc = unsafe { adapter.GetDesc1() }?;
    let adapter_luid = luid_key(desc.AdapterLuid);

    // Hold the registry lock across lookup+creation to prevent two threads from
    // racing to spin up duplicate devices for the same adapter LUID.
    let mut reg = registry().lock().unwrap();
    reg.retain(|_, w| w.strong_count() > 0);
    if let Some(existing) = reg.get(&adapter_luid).and_then(Weak::upgrade) {
        if existing.is_alive() {
            return Ok(existing);
        }
        reg.remove(&adapter_luid);
    }

    let adapter_base: IDXGIAdapter = adapter.cast()?;
    let mut has_video_support = true;
    let (device, context, feature_level) = create_hardware_device(
        &adapter_base,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
    )
    .or_else(|_| {
        has_video_support = false;
        create_hardware_device(&adapter_base, D3D11_CREATE_DEVICE_BGRA_SUPPORT)
    })?;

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

    let shared = Arc::new(SharedD3dDevice {
        adapter_luid,
        device,
        context,
        multithread,
        feature_level,
        has_video_support,
    });
    reg.insert(adapter_luid, Arc::downgrade(&shared));
    Ok(shared)
}

/// Acquires (or reuses) a hardware `ID3D11Device` on the primary non-software DXGI adapter.
pub fn acquire_primary_hardware() -> Option<Arc<SharedD3dDevice>> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut fallback: Option<IDXGIAdapter1> = None;
    for i in 0..8u32 {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(i) }) else {
            break;
        };
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let is_sw = (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0;
        if !is_sw {
            return acquire_for_adapter(&adapter).ok();
        }
        if fallback.is_none() {
            fallback = Some(adapter);
        }
    }
    // No hardware adapter found; return None so caller falls back cleanly to software DIB.
    let _ = fallback;
    None
}

/// Removes a cached adapter entry after device loss or removal.
pub fn invalidate(adapter_luid: u64) {
    let mut reg = registry().lock().unwrap();
    reg.remove(&adapter_luid);
}

/// Trims unused driver-managed memory without clearing immediate-context pipeline state.
pub fn trim_device_only(device: &ID3D11Device) {
    if let Ok(dxgi3) = device.cast::<IDXGIDevice3>() {
        unsafe {
            dxgi3.Trim();
        }
    }
}

#[cfg(test)]
pub fn live_entry_count() -> usize {
    let mut reg = registry().lock().unwrap();
    reg.retain(|_, w| w.strong_count() > 0);
    reg.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_device_reuses_pointer_invalidates_and_clears_when_dropped() {
        let Some(d1) = acquire_primary_hardware() else {
            return;
        };
        let luid = d1.adapter_luid;
        let d2 = acquire_primary_hardware().expect("reuse primary device");
        assert_eq!(Interface::as_raw(&d1.device), Interface::as_raw(&d2.device));
        assert!(live_entry_count() >= 1);

        {
            let _g = d1.lock_context();
            trim_device_only(&d1.device);
        }

        invalidate(luid);
        let d3 = acquire_primary_hardware().expect("recreate after invalidate");
        assert_ne!(Interface::as_raw(&d1.device), Interface::as_raw(&d3.device));

        drop(d1);
        drop(d2);
        drop(d3);
        let reg = registry().lock().unwrap();
        assert!(
            reg.get(&luid).is_none_or(|w| w.strong_count() == 0),
            "weak registry entry must not retain device after all Arcs drop"
        );
    }
}
