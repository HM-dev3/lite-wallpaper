//! Codec, color-space and decoder capability gates.

use litewall_core::adaptive::{classify_hardware, HardwareFacts, HardwareTier};
use litewall_core::{Error, Result};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use windows::core::{Interface, GUID};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_9_1, D3D_FEATURE_LEVEL_9_2,
    D3D_FEATURE_LEVEL_9_3,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11VideoDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11_VIDEO_DECODER_DESC,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, DXGI_ADAPTER_DESC1,
    DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::Media::MediaFoundation::{
    MFMediaType_Video, MFNominalRange_0_255, MFNominalRange_16_235, MFNominalRange_Unknown,
    MFTEnumEx, MFVideoFormat_AV1, MFVideoFormat_H264, MFVideoFormat_HEVC,
    MFVideoPrimaries_BT470_2_SysBG, MFVideoPrimaries_BT709, MFVideoPrimaries_SMPTE170M,
    MFVideoPrimaries_Unknown, MFVideoTransFunc_22, MFVideoTransFunc_709, MFVideoTransFunc_709_sym,
    MFVideoTransFunc_Unknown, MFVideoTransferMatrix_BT601, MFVideoTransferMatrix_BT709,
    MFVideoTransferMatrix_Unknown, MFT_CATEGORY_VIDEO_DECODER, MFT_ENUM_FLAG, MFT_ENUM_FLAG_ALL,
    MFT_REGISTER_TYPE_INFO,
};

pub const MF_VIDEO_FORMAT_VP80: GUID = GUID::from_u128(0x30385056_0000_0010_8000_00aa00389b71);
pub const MF_VIDEO_FORMAT_VP90: GUID = GUID::from_u128(0x30395056_0000_0010_8000_00aa00389b71);

pub fn is_supported_codec(codec: &GUID) -> bool {
    *codec == MFVideoFormat_H264
        || *codec == MFVideoFormat_HEVC
        || *codec == MFVideoFormat_AV1
        || *codec == MF_VIDEO_FORMAT_VP80
        || *codec == MF_VIDEO_FORMAT_VP90
}

pub fn decoder_profile(codec: &GUID) -> GUID {
    if *codec == MFVideoFormat_H264 {
        return GUID::from_u128(0x1b81be68_a0c7_11d3_b984_00c04f2e73c5);
    }
    if *codec == MFVideoFormat_HEVC {
        return GUID::from_u128(0x5b11d51b_2f4c_4452_bcc3_09f2a1160cc0);
    }
    if *codec == MF_VIDEO_FORMAT_VP80 {
        return GUID::from_u128(0x90b899ea_3a62_4705_88b3_8df04b2744e7);
    }
    if *codec == MF_VIDEO_FORMAT_VP90 {
        return GUID::from_u128(0x463707f8_a1d0_4585_876d_83aa6d60b89e);
    }
    GUID::from_u128(0xb8be4ccb_cf53_46ba_8d59_d6b8a6da5d2a)
}

pub fn codec_name(codec: &GUID) -> &'static str {
    if *codec == MFVideoFormat_H264 {
        "H.264"
    } else if *codec == MFVideoFormat_HEVC {
        "HEVC"
    } else if *codec == MFVideoFormat_AV1 {
        "AV1"
    } else if *codec == MF_VIDEO_FORMAT_VP90 {
        "VP9"
    } else if *codec == MF_VIDEO_FORMAT_VP80 {
        "VP8"
    } else {
        "Unsupported codec"
    }
}

/// Enumeration is an import/open-time hint. Only the owning device and actual
/// DXGI samples establish playback support.
pub fn decoder_installed(codec: &GUID) -> bool {
    let input = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: *codec,
    };
    let mut activations: *mut Option<windows::Win32::Media::MediaFoundation::IMFActivate> =
        std::ptr::null_mut();
    let mut count = 0u32;
    let status = unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_DECODER,
            MFT_ENUM_FLAG(MFT_ENUM_FLAG_ALL.0),
            Some(&input),
            None,
            &mut activations,
            &mut count,
        )
    };
    if status.is_ok() && !activations.is_null() {
        for index in 0..count as usize {
            unsafe {
                let slot = &mut *activations.add(index);
                *slot = None;
            }
        }
        unsafe {
            windows::Win32::System::Com::CoTaskMemFree(Some(
                activations as *const core::ffi::c_void,
            ));
        }
    }
    status.is_ok() && count > 0
}

pub fn native_device_support(codec: &GUID, width: u32, height: u32, adapter_id: u64) -> bool {
    let factory: IDXGIFactory1 = match unsafe { CreateDXGIFactory1() } {
        Ok(factory) => factory,
        Err(_) => return false,
    };
    let mut adapter: Option<IDXGIAdapter1> = None;
    for index in 0..16u32 {
        let Ok(candidate) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        let desc = match unsafe { candidate.GetDesc1() } {
            Ok(desc) => desc,
            Err(_) => continue,
        };
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let identity = litewall_win::mapping::luid(desc.AdapterLuid);
        if adapter_id == 0 || adapter_id == identity {
            adapter = Some(candidate);
            break;
        }
    }
    let Some(adapter) = adapter else {
        return false;
    };
    let mut device: Option<ID3D11Device> = None;
    if unsafe {
        D3D11CreateDevice(
            &adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            windows::Win32::Foundation::HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    }
    .is_err()
    {
        return false;
    }
    let Some(device) = device else {
        return false;
    };
    let Ok(video) = device.cast::<ID3D11VideoDevice>() else {
        return false;
    };
    let profile = decoder_profile(codec);
    let supported = match unsafe { video.CheckVideoDecoderFormat(&profile, DXGI_FORMAT_NV12) } {
        Ok(supported) => supported,
        Err(_) => return false,
    };
    if !supported.as_bool() {
        return false;
    }
    let description = D3D11_VIDEO_DECODER_DESC {
        Guid: profile,
        SampleWidth: width,
        SampleHeight: height,
        OutputFormat: DXGI_FORMAT_NV12,
    };
    matches!(unsafe { video.GetVideoDecoderConfigCount(&description) }, Ok(count) if count > 0)
}

pub fn sdr_transfer_supported(value: u32) -> bool {
    value == MFVideoTransFunc_Unknown.0 as u32
        || value == MFVideoTransFunc_709.0 as u32
        || value == MFVideoTransFunc_709_sym.0 as u32
        || value == MFVIDEO_TRANS_FUNC_S_RGB_CONST
        || value == MFVideoTransFunc_22.0 as u32
}

const MFVIDEO_TRANS_FUNC_S_RGB_CONST: u32 = 13;

pub fn sdr_primaries_supported(value: u32) -> bool {
    value == MFVideoPrimaries_Unknown.0 as u32
        || value == MFVideoPrimaries_BT709.0 as u32
        || value == MFVideoPrimaries_SMPTE170M.0 as u32
        || value == MFVideoPrimaries_BT470_2_SysBG.0 as u32
}

pub fn sdr_matrix_supported(value: u32) -> bool {
    value == MFVideoTransferMatrix_Unknown.0 as u32
        || value == MFVideoTransferMatrix_BT709.0 as u32
        || value == MFVideoTransferMatrix_BT601.0 as u32
}

pub fn sdr_nominal_range_supported(value: u32) -> bool {
    value == MFNominalRange_Unknown.0 as u32
        || value == MFNominalRange_16_235.0 as u32
        || value == MFNominalRange_0_255.0 as u32
}

/// Missing interlace metadata is treated as progressive for compatibility with
/// encoders that omit the attribute. MFVideoInterlace_Unknown is 0, Progressive
/// is 2 and MixedInterlaceOrProgressive is 7; field-interlaced modes are not.
pub fn progressive_interlace(value: Option<u32>) -> bool {
    value.is_none_or(|value| matches!(value, 0 | 2 | 7))
}

/// Validates explicit nominal frame rates within 1..=240 FPS. Missing frame rate
/// metadata is allowed at validation time and normalized to 30 FPS at decode.
pub fn valid_frame_rate(numerator: u32, denominator: u32) -> bool {
    denominator != 0 && numerator != 0 && u64::from(numerator) <= 240 * u64::from(denominator)
}

/// Accepts orthogonal container rotations handled by the D3D video processor.
pub fn rotation_supported(value: Option<u32>) -> bool {
    value.is_none_or(|value| matches!(value, 0 | 90 | 180 | 270))
}

pub fn rejection(media_type: &windows::Win32::Media::MediaFoundation::IMFMediaType) -> Result<()> {
    use windows::Win32::Media::MediaFoundation::*;
    let codec = unsafe { media_type.GetGUID(&MF_MT_SUBTYPE) }
        .map_err(|_| Error::new("Missing video codec metadata"))?;
    if !is_supported_codec(&codec) {
        return Err(Error::new("Unsupported native playback codec"));
    }
    let mut width = 0u32;
    let mut height = 0u32;
    if mf_size(media_type, &MF_MT_FRAME_SIZE)
        .map(|(w, h)| {
            width = w;
            height = h;
        })
        .is_err()
        || width == 0
        || height == 0
        || width > 7680
        || height > 4320
        || u64::from(width) * u64::from(height) > 7680 * 4320
    {
        return Err(Error::new("Video exceeds maximum pixel budget"));
    }
    if let Ok((numerator, denominator)) = mf_ratio(media_type, &MF_MT_FRAME_RATE) {
        if !valid_frame_rate(numerator, denominator) {
            return Err(Error::new(
                "Invalid timing or nominal frame rate outside 1..240 FPS",
            ));
        }
    }
    let _profile = unsafe { media_type.GetUINT32(&MF_MT_MPEG2_PROFILE) }.unwrap_or(0);
    if !progressive_interlace(unsafe { media_type.GetUINT32(&MF_MT_INTERLACE_MODE) }.ok()) {
        return Err(Error::new("Interlaced video is unsupported"));
    }
    if !rotation_supported(unsafe { media_type.GetUINT32(&MF_MT_VIDEO_ROTATION) }.ok()) {
        return Err(Error::new(
            "Unsupported video rotation angle (only 0/90/180/270 supported)",
        ));
    }
    if mf_ratio(media_type, &MF_MT_PIXEL_ASPECT_RATIO)
        .map(|(n, d)| n == 0 || n != d)
        .unwrap_or(false)
    {
        return Err(Error::new("Non-square pixels are unsupported"));
    }
    if let Ok(value) = unsafe { media_type.GetUINT32(&MF_MT_TRANSFER_FUNCTION) } {
        if !sdr_transfer_supported(value) {
            return Err(Error::new(
                "Unsupported HDR/transfer path; SDR (BT.709/sRGB) required",
            ));
        }
    }
    if let Ok(value) = unsafe { media_type.GetUINT32(&MF_MT_VIDEO_PRIMARIES) } {
        if !sdr_primaries_supported(value) {
            return Err(Error::new(
                "Unsupported color primaries; SDR (BT.709/BT.601) required",
            ));
        }
    }
    if let Ok(value) = unsafe { media_type.GetUINT32(&MF_MT_YUV_MATRIX) } {
        if !sdr_matrix_supported(value) {
            return Err(Error::new(
                "Unsupported color matrix; SDR (BT.709/BT.601) required",
            ));
        }
    }
    if let Ok(value) = unsafe { media_type.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE) } {
        if !sdr_nominal_range_supported(value) {
            return Err(Error::new("Unsupported color range; SDR range required"));
        }
    }
    Ok(())
}

pub fn error_hint(status: u32) -> &'static str {
    match status {
        0xC00D5212 => "Windows has no compatible decoder for this video. Windows N editions need the Media Feature Pack; otherwise install the native codec.",
        0xC00D36B4 => "Media Foundation does not support this file format.",
        0xC00D36C4 => "The file is corrupt or its container format is not supported.",
        0xC00D36F0 => "Media Foundation could not parse this video file. Re-export it as a standard MP4 (H.264).",
        0xC00D3E85 => "The installed decoder cannot decode this video profile.",
        0xC00D6D76 => "The display adapter or driver does not support hardware decoding for this file. Update the GPU driver or choose an H.264 copy.",
        0xC00D6D72 => "The display adapter does not expose the required video decoder.",
        0xC00D36BB => "The file has no video stream.",
        0x8876086A | 2209436776 => "The display adapter or legacy WDDM 1.x driver does not expose DXGI video memory budget queries; update the GPU driver or rely on software/static fallback.",
        0x887A0004 => "The display adapter or driver does not support a required video feature for this file.",
        0x887A0005 => "The graphics driver was reset or removed. Update the GPU driver and press Apply to restart playback.",
        0x887A0006 => "The graphics driver stopped responding. Update the GPU driver and try again.",
        0x887A0007 => "The display adapter reset while rendering. Press Apply to restart playback.",
        0x887A0020 => "The graphics driver reported an internal error. Lite Wallpaper will switch to safe rendering mode.",
        0x8007001F => "A device I/O error occurred while reading the file. Copy it to a local folder and try again.",
        0x800700E8 => "Windows reported a system-resource shortage (no system resources).",
        _ => "",
    }
}

pub fn hint_for_message(message: &str) -> &'static str {
    let Some(position) = message.find("HRESULT=") else {
        return "";
    };
    let begin = position + 8;
    let digits: String = message[begin..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u32>().map(error_hint).unwrap_or("")
}

pub fn describe(error: &Error) -> String {
    let hint = hint_for_message(error.message());
    if hint.is_empty() {
        error.to_string()
    } else {
        format!("{error} {hint}")
    }
}

pub fn system_cpu_and_ram() -> (u32, u64) {
    litewall_win::session::system_cpu_and_ram()
}

pub fn feature_level_parts(level: D3D_FEATURE_LEVEL) -> (u8, u8) {
    if level == D3D_FEATURE_LEVEL_11_1 {
        (11, 1)
    } else if level == D3D_FEATURE_LEVEL_11_0 {
        (11, 0)
    } else if level == D3D_FEATURE_LEVEL_10_1 {
        (10, 1)
    } else if level == D3D_FEATURE_LEVEL_10_0 {
        (10, 0)
    } else if level == D3D_FEATURE_LEVEL_9_3 {
        (9, 3)
    } else if level == D3D_FEATURE_LEVEL_9_2 {
        (9, 2)
    } else if level == D3D_FEATURE_LEVEL_9_1 {
        (9, 1)
    } else if level.0 >= 0xC000 {
        (12, 0)
    } else {
        (0, 0)
    }
}

pub fn probe_hw_h264_1080p(video_device: &Option<ID3D11VideoDevice>) -> bool {
    let Some(video) = video_device.as_ref() else {
        return false;
    };
    let profile = decoder_profile(&MFVideoFormat_H264);
    let supported = match unsafe { video.CheckVideoDecoderFormat(&profile, DXGI_FORMAT_NV12) } {
        Ok(supported) => supported,
        Err(_) => return false,
    };
    if !supported.as_bool() {
        return false;
    }
    let description = D3D11_VIDEO_DECODER_DESC {
        Guid: profile,
        SampleWidth: 1920,
        SampleHeight: 1080,
        OutputFormat: DXGI_FORMAT_NV12,
    };
    matches!(unsafe { video.GetVideoDecoderConfigCount(&description) }, Ok(count) if count > 0)
}

pub fn probe_system_hardware_tier(adapter_id: u64) -> (HardwareTier, HardwareFacts) {
    static CACHE: OnceLock<Mutex<HashMap<u64, (HardwareTier, HardwareFacts)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&adapter_id) {
            return *hit;
        }
    }

    let (logical_cpus, total_ram_mb) = system_cpu_and_ram();
    let computed = (|| -> Option<(HardwareTier, HardwareFacts)> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
        let mut chosen: Option<(IDXGIAdapter1, DXGI_ADAPTER_DESC1)> = None;
        for index in 0..16u32 {
            let Ok(candidate) = (unsafe { factory.EnumAdapters1(index) }) else {
                break;
            };
            let Ok(desc) = (unsafe { candidate.GetDesc1() }) else {
                continue;
            };
            if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            let identity = litewall_win::mapping::luid(desc.AdapterLuid);
            if adapter_id == 0 || adapter_id == identity {
                chosen = Some((candidate, desc));
                break;
            }
        }
        let Some((adapter, desc)) = chosen else {
            let facts = HardwareFacts {
                logical_cpus,
                total_ram_mb,
                is_warp: true,
                ..Default::default()
            };
            return Some((classify_hardware(&facts), facts));
        };
        let adapter_base: windows::Win32::Graphics::Dxgi::IDXGIAdapter = adapter.cast().ok()?;
        let mut is_warp = false;
        let (device, _ctx, level) = crate::d3d::create_d3d_device_for_adapter(
            &adapter_base,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
        )
        .or_else(|_| {
            crate::d3d::create_d3d_device_for_adapter(
                &adapter_base,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            )
        })
        .or_else(|_| {
            is_warp = true;
            crate::d3d::create_warp_d3d_device(D3D11_CREATE_DEVICE_BGRA_SUPPORT)
        })
        .ok()?;
        let (fl_major, fl_minor) = feature_level_parts(level);
        let video_device: Option<ID3D11VideoDevice> = device.cast().ok();
        let hw_h264_1080p = probe_hw_h264_1080p(&video_device);
        let supports_nv12_srv = crate::d3d::probe_nv12_srv(&device, level);
        let adapter_luid = litewall_win::mapping::luid(desc.AdapterLuid);
        let supports_dcomp_nv12 = if is_warp {
            false
        } else {
            crate::d3d::probe_dcomp_nv12_cached(adapter_luid, &adapter, &device, level)
        };
        let facts = HardwareFacts {
            logical_cpus,
            total_ram_mb,
            dedicated_vram_mb: (desc.DedicatedVideoMemory as u64) / (1024 * 1024),
            shared_mem_mb: (desc.SharedSystemMemory as u64) / (1024 * 1024),
            feature_level_major: fl_major,
            feature_level_minor: fl_minor,
            is_warp,
            supports_dcomp_nv12,
            supports_nv12_srv,
            hw_h264_1080p,
        };
        Some((classify_hardware(&facts), facts))
    })();

    let pair = computed.unwrap_or_else(|| {
        let facts = HardwareFacts {
            logical_cpus,
            total_ram_mb,
            ..Default::default()
        };
        (classify_hardware(&facts), facts)
    });
    if let Ok(mut guard) = cache.lock() {
        guard.insert(adapter_id, pair);
    }
    pair
}

pub fn adapter_desc(adapter: &IDXGIAdapter1) -> Option<DXGI_ADAPTER_DESC1> {
    unsafe { adapter.GetDesc1() }.ok()
}

pub fn mf_size(
    media_type: &windows::Win32::Media::MediaFoundation::IMFMediaType,
    key: &windows::core::GUID,
) -> Result<(u32, u32)> {
    let packed =
        unsafe { media_type.GetUINT64(key) }.map_err(|_| Error::new("media dimensions"))?;
    Ok(((packed >> 32) as u32, packed as u32))
}

pub fn mf_ratio(
    media_type: &windows::Win32::Media::MediaFoundation::IMFMediaType,
    key: &windows::core::GUID,
) -> Result<(u32, u32)> {
    let packed =
        unsafe { media_type.GetUINT64(key) }.map_err(|_| Error::new("invalid media timing"))?;
    Ok(((packed >> 32) as u32, packed as u32))
}

#[cfg(test)]
mod tests {
    use super::progressive_interlace;

    #[test]
    fn interlace_accepts_absent_unknown_progressive_and_mixed() {
        for value in [None, Some(0), Some(2), Some(7)] {
            assert!(progressive_interlace(value), "{value:?}");
        }
    }

    #[test]
    fn interlace_rejects_field_modes() {
        for value in [Some(1), Some(3), Some(4), Some(5), Some(6), Some(8)] {
            assert!(!progressive_interlace(value), "{value:?}");
        }
    }

    #[test]
    fn supported_codecs_include_h264_hevc_av1_vp8_vp9() {
        use windows::Win32::Media::MediaFoundation::*;
        assert!(super::is_supported_codec(&MFVideoFormat_H264));
        assert!(super::is_supported_codec(&MFVideoFormat_HEVC));
        assert!(super::is_supported_codec(&MFVideoFormat_AV1));
        assert!(super::is_supported_codec(&super::MF_VIDEO_FORMAT_VP80));
        assert!(super::is_supported_codec(&super::MF_VIDEO_FORMAT_VP90));
        assert!(!super::is_supported_codec(&MFVideoFormat_WMV3));
    }

    #[test]
    fn decoder_profile_maps_vp8_distinctly_and_checks_rotation_and_fps() {
        let vp8 = super::decoder_profile(&super::MF_VIDEO_FORMAT_VP80);
        assert_eq!(
            vp8,
            windows::core::GUID::from_u128(0x90b899ea_3a62_4705_88b3_8df04b2744e7)
        );
        assert_ne!(
            vp8,
            super::decoder_profile(&windows::Win32::Media::MediaFoundation::MFVideoFormat_AV1)
        );
        for angle in [None, Some(0), Some(90), Some(180), Some(270)] {
            assert!(super::rotation_supported(angle), "{angle:?}");
        }
        for bad in [Some(45), Some(135), Some(360)] {
            assert!(!super::rotation_supported(bad), "{bad:?}");
        }
        assert!(super::valid_frame_rate(24000, 1001));
        assert!(super::valid_frame_rate(240, 1));
        assert!(!super::valid_frame_rate(0, 1));
        assert!(!super::valid_frame_rate(30, 0));
        assert!(!super::valid_frame_rate(241, 1));
    }

    #[test]
    fn error_hint_handles_legacy_wddm_budget_errors() {
        let desc = super::describe(&litewall_core::Error::new("allocation budget HRESULT=2289436778"));
        assert!(desc.contains("WDDM 1.x"), "{desc}");
        let desc_alt = super::describe(&litewall_core::Error::new("allocation budget HRESULT=2209436776"));
        assert!(desc_alt.contains("WDDM 1.x"), "{desc_alt}");
    }
}
