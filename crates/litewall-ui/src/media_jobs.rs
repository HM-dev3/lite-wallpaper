//! One-frame preview and the explicit offline optimizer. Both run on the
//! bounded UI worker; no decode happens while browsing.

use litewall_core::adaptive::optimizer_caps_for_tier;
use litewall_core::json::Json;
use litewall_core::optimizer::{
    is_partial_copy_for, optimizer_target_for_tier, partial_copy_name, stale_partial_copy,
};
use litewall_core::{Error, Result};
use litewall_media::capability;
use litewall_win::fileio::file_facts;
use litewall_win::imaging;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Imaging::GUID_WICPixelFormat32bppBGRA;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcessId, ReleaseMutex, WaitForSingleObject,
};
use windows::Win32::System::Variant::{VT_I8, VT_UI8};

struct ComMedia {
    co: bool,
}

impl ComMedia {
    fn new() -> Result<Self> {
        let status = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        if status.is_err() && status != windows::core::HRESULT(0x8001_0106u32 as i32) {
            return Err(Error::new(format!(
                "preview COM HRESULT={}",
                status.0 as u32
            )));
        }
        let mf = unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) };
        if let Err(error) = mf {
            if status.is_ok() {
                unsafe {
                    windows::Win32::System::Com::CoUninitialize();
                }
            }
            return Err(Error::new(format!(
                "preview Media Foundation HRESULT={}",
                error.code().0 as u32
            )));
        }
        Ok(Self { co: status.is_ok() })
    }
}

impl Drop for ComMedia {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            if self.co {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

struct ComInit {
    co: bool,
}

impl ComInit {
    fn new() -> Result<Self> {
        let status = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        if status.is_err() && status != windows::core::HRESULT(0x8001_0106u32 as i32) {
            return Err(Error::new(format!(
                "preview COM HRESULT={}",
                status.0 as u32
            )));
        }
        Ok(Self { co: status.is_ok() })
    }
}

impl Drop for ComInit {
    fn drop(&mut self) {
        if self.co {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

fn prop_uint64(value: &PROPVARIANT) -> Option<u64> {
    unsafe {
        let inner = &value.Anonymous.Anonymous;
        if inner.vt != VT_UI8 {
            return None;
        }
        Some(inner.Anonymous.uhVal)
    }
}

fn prop_i64(value: &PROPVARIANT) -> Option<i64> {
    unsafe {
        let inner = &value.Anonymous.Anonymous;
        if inner.vt != VT_I8 {
            return None;
        }
        Some(inner.Anonymous.hVal)
    }
}

fn media_type_aperture(
    media_type: &IMFMediaType,
    coded_width: u32,
    coded_height: u32,
) -> Option<(u32, u32, u32, u32)> {
    let mut area: MFVideoArea = Default::default();
    let bytes = unsafe {
        media_type.GetBlob(
            &MF_MT_MINIMUM_DISPLAY_APERTURE,
            std::slice::from_raw_parts_mut(
                &mut area as *mut MFVideoArea as *mut u8,
                std::mem::size_of::<MFVideoArea>(),
            ),
            None,
        )
    };
    if bytes.is_err() {
        return None;
    }
    if area.OffsetX.value >= 0
        && area.OffsetY.value >= 0
        && area.Area.cx > 0
        && area.Area.cy > 0
        && u64::from(area.OffsetX.value as u32) + area.Area.cx as u64 <= u64::from(coded_width)
        && u64::from(area.OffsetY.value as u32) + area.Area.cy as u64 <= u64::from(coded_height)
    {
        Some((
            area.OffsetX.value as u32,
            area.OffsetY.value as u32,
            area.Area.cx as u32,
            area.Area.cy as u32,
        ))
    } else {
        None
    }
}

struct DecodedFrame {
    pixels: Vec<u8>,
    width: u32,
    height: u32,
}

fn avg_bgra_luma(bgra: &[u8]) -> f32 {
    if bgra.len() < 4 {
        return 0.0;
    }
    let px_count = bgra.len() / 4;
    let stride = (px_count / 2048).max(1);
    let mut sum = 0.0f64;
    let mut sampled = 0u64;
    let mut idx = 0usize;
    while idx < px_count {
        let off = idx * 4;
        let b = f64::from(bgra[off]);
        let g = f64::from(bgra[off + 1]);
        let r = f64::from(bgra[off + 2]);
        sum += 0.114 * b + 0.587 * g + 0.299 * r;
        sampled += 1;
        idx += stride;
    }
    if sampled == 0 {
        0.0
    } else {
        (sum / sampled as f64) as f32
    }
}

pub(crate) fn frame_is_near_black(bgra: &[u8]) -> bool {
    avg_bgra_luma(bgra) < 12.0
}

fn decode_sample_to_frame(
    sample: &IMFSample,
    actual: &IMFMediaType,
    native_width: u32,
    native_height: u32,
) -> Result<DecodedFrame> {
    let (decoded_width, decoded_height) = capability::mf_size(actual, &MF_MT_FRAME_SIZE)?;
    if decoded_width == 0
        || decoded_height == 0
        || decoded_width > 7680
        || decoded_height > 7680
        || u64::from(decoded_width) * u64::from(decoded_height) > 7680 * 4320
    {
        return Err(Error::new("preview pixel budget"));
    }
    let (mut width, mut height) = (
        decoded_width.min(native_width),
        decoded_height.min(native_height),
    );
    let (mut crop_left, mut crop_top) = (0u32, 0u32);
    if let Some((x, y, cx, cy)) = media_type_aperture(actual, decoded_width, decoded_height) {
        crop_left = x;
        crop_top = y;
        width = cx;
        height = cy;
    }
    let buffer = unsafe { sample.ConvertToContiguousBuffer()? };
    let mut out = vec![0u8; width as usize * height as usize * 4];
    let two_d: Option<IMF2DBuffer> = buffer.cast().ok();
    let mut top_ptr: *mut u8 = std::ptr::null_mut();
    let mut pitch: i32 = 0;
    let locked2d = if let Some(two_d) = &two_d {
        !unsafe { two_d.Lock2D(&mut top_ptr, &mut pitch) }.is_err()
    } else {
        false
    };
    let mut length = 0u32;
    if !locked2d {
        unsafe {
            buffer.Lock(&mut top_ptr, None, Some(&mut length))?;
        }
        pitch = rgb_stride(
            unsafe { actual.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.ok(),
            decoded_width,
        ) as i32;
        if (pitch.unsigned_abs() as u64) * u64::from(decoded_height) > u64::from(length) {
            unsafe {
                let _ = buffer.Unlock();
            }
            return Err(Error::new("Invalid preview stride"));
        }
        if pitch < 0 {
            unsafe {
                top_ptr =
                    top_ptr.add((decoded_height - 1) as usize * pitch.unsigned_abs() as usize);
            }
        }
    }
    if pitch.unsigned_abs() < decoded_width * 4 {
        if locked2d {
            unsafe {
                if let Some(two_d) = &two_d {
                    let _ = two_d.Unlock2D();
                }
            }
        } else {
            unsafe {
                let _ = buffer.Unlock();
            }
        }
        return Err(Error::new("Invalid preview row"));
    }
    for row in 0..height as usize {
        let destination = &mut out[row * width as usize * 4..(row + 1) * width as usize * 4];
        let source = unsafe {
            std::slice::from_raw_parts(
                top_ptr
                    .offset((row + crop_top as usize) as isize * pitch as isize)
                    .add(crop_left as usize * 4),
                width as usize * 4,
            )
        };
        destination.copy_from_slice(source);
        for pixel in destination.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
    }
    if locked2d {
        unsafe {
            if let Some(two_d) = &two_d {
                let _ = two_d.Unlock2D();
            }
        }
    } else {
        unsafe {
            let _ = buffer.Unlock();
        }
    }
    Ok(DecodedFrame {
        pixels: out,
        width,
        height,
    })
}

fn decode_frame(
    reader: &IMFSourceReader,
    native_width: u32,
    native_height: u32,
) -> Result<DecodedFrame> {
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let rgb = unsafe { MFCreateMediaType()? };
    unsafe {
        rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(stream, None, &rgb)?;
    }
    let mut best: Option<(DecodedFrame, f32)> = None;
    let mut decoded_count = 0u32;
    for _ in 0..96 {
        let mut flags = 0u32;
        let mut pts = 0i64;
        let mut read: Option<IMFSample> = None;
        unsafe {
            reader.ReadSample(
                stream,
                0,
                None,
                Some(&mut flags),
                Some(&mut pts),
                Some(&mut read),
            )?;
        }
        if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0
            || flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0
        {
            break;
        }
        let Some(sample) = read else {
            continue;
        };
        let actual = unsafe { reader.GetCurrentMediaType(stream)? };
        let frame = decode_sample_to_frame(&sample, &actual, native_width, native_height)?;
        let luma = avg_bgra_luma(&frame.pixels);
        let near_black = frame_is_near_black(&frame.pixels);
        decoded_count += 1;
        if best.as_ref().is_none_or(|(_, prev)| luma > *prev) {
            best = Some((frame, luma));
        }
        // Stop immediately on a non-black frame; otherwise inspect up to 24 more frames to skip fade-in intros.
        if !near_black || decoded_count > 24 {
            break;
        }
    }
    best.map(|(frame, _)| frame)
        .ok_or_else(|| Error::new("No presentable video frame"))
}

pub fn media_kind_for_path(path: &Path) -> &'static str {
    let raw = path.to_string_lossy();
    if litewall_core::web_wallpaper::is_web_source_path(&raw) {
        return "web";
    }
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "gif" => "gif",
        "png" | "jpg" | "jpeg" | "bmp" | "webp" | "tif" | "tiff" => "image",
        _ => "video",
    }
}

pub fn query_startup_status() -> bool {
    litewall_win::startup_task::task_startup_enabled()
        || litewall_win::startup_task::legacy_startup_enabled()
}

fn decode_html_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#x27;", "'")
}

fn extract_html_tag_text(html: &str, tag: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let open = format!("<{tag}");
    let start = lower.find(&open)?;
    let gt = lower[start..].find('>')? + start + 1;
    let close = format!("</{tag}>");
    let end = lower[gt..].find(&close)? + gt;
    let cleaned = decode_html_entities(html[gt..end].trim())
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!cleaned.is_empty()).then_some(cleaned)
}

fn extract_meta_image_url(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    for needle in [
        "property=\"og:image\"",
        "property='og:image'",
        "name=\"twitter:image\"",
        "name='twitter:image'",
    ] {
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find(needle) {
            let hit = search_from + rel;
            let tag_start = lower[..hit].rfind('<').unwrap_or(hit);
            let tag_end = lower[hit..].find('>').map(|e| hit + e).unwrap_or(html.len());
            let tag = &html[tag_start..tag_end];
            let tag_low = tag.to_ascii_lowercase();
            if let Some(c_pos) = tag_low.find("content=") {
                let val_part = tag[c_pos + 8..].trim_start();
                let url = if let Some(rest) = val_part.strip_prefix('"') {
                    rest.split('"').next()
                } else if let Some(rest) = val_part.strip_prefix('\'') {
                    rest.split('\'').next()
                } else {
                    val_part.split_whitespace().next()
                };
                if let Some(u) = url {
                    let clean = decode_html_entities(u.trim());
                    if clean.starts_with("https://") {
                        return Some(clean);
                    }
                }
            }
            search_from = tag_end.saturating_add(1);
        }
    }
    None
}

fn save_monochrome_web_fallback_poster(image: &Path, is_youtube: bool) -> Result<()> {
    let w = 1280u32;
    let h = 720u32;
    let mut px = vec![0u8; (w as usize) * (h as usize) * 4];
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let max_d = (cx * cx + cy * cy).sqrt();
    let ring_r = if is_youtube { 66.0f32 } else { 62.0f32 };
    for y in 0..h {
        let dy = y as f32 - cy;
        for x in 0..w {
            let dx = x as f32 - cx;
            let d = (dx * dx + dy * dy).sqrt();
            let norm = (d / max_d).clamp(0.0, 1.0);
            let mut v = 12.0 + (1.0 - norm) * (1.0 - norm) * 26.0;
            // Subtle crisp ring emblem.
            if (d - ring_r).abs() <= 2.0 {
                v = 165.0;
            } else if is_youtube {
                // Minimal monochrome play triangle centered inside ring.
                let px_x = dx + 6.0;
                let px_y = dy.abs();
                if (-14.0..=24.0).contains(&px_x) && px_y <= (24.0 - px_x) * 0.58 {
                    v = 215.0;
                }
            } else if d < ring_r - 2.0 {
                // Minimal meridian cross lines for generic web/HTML source.
                if dy.abs() <= 1.5 || dx.abs() <= 1.5 || (((dx * 0.72).powi(2) + (dy * 0.92).powi(2)).sqrt() - ring_r * 0.52).abs() <= 1.6 {
                    v = 120.0;
                }
            }
            let b = v.clamp(0.0, 255.0) as u8;
            let idx = ((y * w + x) as usize) * 4;
            px[idx] = b;
            px[idx + 1] = b;
            px[idx + 2] = b;
            px[idx + 3] = 255;
        }
    }
    let _com = ComInit::new()?;
    imaging::save_png_from_bgra(&px, w, h, image, w, h)
}

fn download_image_to_png(url: &str, out_png: &Path) -> bool {
    let Ok(bytes) = litewall_win::updates::fetch_https_bytes(url, 3 * 1024 * 1024, 4_000) else {
        return false;
    };
    if bytes.len() < 512 {
        return false;
    }
    let ext = if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(b"\xFF\xD8\xFF") {
        "jpg"
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        "img"
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = std::env::temp_dir().join(format!(
        "litewall-web-thumb-{}-{stamp}.{ext}",
        std::process::id()
    ));
    let wrote = std::fs::write(&tmp, &bytes).is_ok();
    let ok = if wrote {
        let decoded = ComInit::new()
            .and_then(|_com| imaging::read_image_metadata_and_preview(&tmp, 1280, 720))
            .and_then(|p| {
                if p.native_width >= 120 && p.native_height >= 90 {
                    imaging::save_png_from_bgra(
                        &p.still.pixels,
                        p.still.width,
                        p.still.height,
                        out_png,
                        1280,
                        720,
                    )
                } else {
                    Err(Error::new("thumbnail too small"))
                }
            });
        decoded.is_ok()
    } else {
        false
    };
    let _ = std::fs::remove_file(&tmp);
    ok
}

pub fn make_web_preview(url_or_path: &str, image: &Path) -> Result<Json> {
    let src = litewall_core::web_wallpaper::parse_web_source(url_or_path)?;
    if let Some(parent) = image.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut title = src.title.clone();
    let mut got_thumb = false;
    let codec = if src.is_youtube { "YouTube" } else { "Web" };

    if src.is_youtube {
        if let Some(ref vid) = src.youtube_id {
            for thumb_url in litewall_core::web_wallpaper::youtube_thumbnail_urls(vid) {
                if download_image_to_png(&thumb_url, image) {
                    got_thumb = true;
                    break;
                }
            }
            let oembed_url = litewall_core::web_wallpaper::youtube_oembed_url(vid);
            if let Ok(bytes) = litewall_win::updates::fetch_https_bytes(&oembed_url, 32 * 1024, 2_500)
            {
                if let Ok(text) = String::from_utf8(bytes) {
                    if let Ok(parsed) = Json::parse(&text) {
                        if let Some(t) = parsed.str_field("title") {
                            let clean = t.trim();
                            if !clean.is_empty() {
                                title = if clean.chars().count() > 64 {
                                    format!("{}…", clean.chars().take(63).collect::<String>())
                                } else {
                                    clean.to_string()
                                };
                            }
                        }
                    }
                }
            }
        }
    } else if src.raw_url.to_ascii_lowercase().starts_with("https://") {
        if let Ok(bytes) =
            litewall_win::updates::fetch_https_bytes(&src.raw_url, 96 * 1024, 2_500)
        {
            let html = String::from_utf8_lossy(&bytes);
            if let Some(t) = extract_html_tag_text(&html, "title") {
                title = if t.chars().count() > 64 {
                    format!("{}…", t.chars().take(63).collect::<String>())
                } else {
                    t
                };
            }
            if let Some(og) = extract_meta_image_url(&html) {
                got_thumb = download_image_to_png(&og, image);
            }
        }
    } else if src.resolved_url.starts_with("file://") {
        if let Ok(text) = std::fs::read_to_string(&src.raw_url) {
            if let Some(t) = extract_html_tag_text(&text, "title") {
                title = if t.chars().count() > 64 {
                    format!("{}…", t.chars().take(63).collect::<String>())
                } else {
                    t
                };
            }
        }
    }

    if !got_thumb {
        save_monochrome_web_fallback_poster(image, src.is_youtube)?;
    }

    let mut result = Json::object();
    result
        .set("path", src.raw_url)
        .set("name", title)
        .set("poster", image.to_string_lossy().to_string())
        .set("kind", "web")
        .set("width", 1920.0)
        .set("height", 1080.0)
        .set("fps", 60.0)
        .set("seconds", 0.0)
        .set("bytes", 0.0)
        .set("revision", "web-v1")
        .set("codec", codec)
        .set("prepared_path", "")
        .set("prepared_revision", "")
        .set("profile_candidate", false)
        .set("compatibility", "WebView2")
        .set("compatibility_reason", "")
        .set("preview_available", true)
        .set("coded_width", 1920.0)
        .set("coded_height", 1080.0)
        .set("rate_numerator", 60.0)
        .set("rate_denominator", 1.0)
        .set("compatibility_version", 7);
    Ok(result)
}

pub fn make_preview(video: &Path, image: &Path) -> Result<Json> {
    make_preview_scaled(video, image, 1280, 720)
}

pub fn make_lock_poster(source: &Path, image: &Path) -> Result<Json> {
    make_preview_scaled(source, image, 3840, 2160)
}

fn make_preview_scaled(video: &Path, image: &Path, max_w: u32, max_h: u32) -> Result<Json> {
    if media_kind_for_path(video) == "web" {
        return make_web_preview(&video.to_string_lossy(), image);
    }
    if video.to_string_lossy().starts_with(r"\\") || !video.is_file() {
        return Err(Error::new("Choose an existing local media file"));
    }
    let kind = media_kind_for_path(video);
    if kind == "gif" {
        let _com = ComInit::new()?;
        let facts = file_facts(video)?;
        let gif = imaging::inspect_gif_first_frame(video)?;
        imaging::save_png_from_bgra(
            &gif.still.pixels,
            gif.still.width,
            gif.still.height,
            image,
            max_w,
            max_h,
        )?;
        let facts_after = file_facts(video)?;
        if facts_after.size != facts.size || facts_after.modified != facts.modified {
            return Err(Error::new("Media changed during preview; choose it again"));
        }
        let seconds = f64::from(gif.total_delay_ms) / 1000.0;
        let fps = if seconds > 0.0 {
            f64::from(gif.frame_count) / seconds
        } else {
            10.0
        };
        let mut result = Json::object();
        result
            .set("path", video.to_string_lossy().to_string())
            .set("poster", image.to_string_lossy().to_string())
            .set("kind", "gif")
            .set("width", f64::from(gif.width))
            .set("height", f64::from(gif.height))
            .set("fps", fps)
            .set("seconds", seconds)
            .set("bytes", facts.size as f64)
            .set("revision", facts.modified.to_string())
            .set("codec", "GIF")
            .set("prepared_path", "")
            .set("prepared_revision", "")
            .set("profile_candidate", false)
            .set("compatibility", "Native")
            .set("compatibility_reason", "")
            .set("preview_available", true)
            .set("coded_width", f64::from(gif.width))
            .set("coded_height", f64::from(gif.height))
            .set("rate_numerator", fps.round().max(1.0))
            .set("rate_denominator", 1.0)
            .set("compatibility_version", 7);
        return Ok(result);
    }
    if kind == "image" {
        let _com = ComInit::new()?;
        let facts = file_facts(video)?;
        let preview = imaging::read_image_metadata_and_preview(video, max_w, max_h)?;
        imaging::save_png_from_bgra(
            &preview.still.pixels,
            preview.still.width,
            preview.still.height,
            image,
            max_w,
            max_h,
        )?;
        let facts_after = file_facts(video)?;
        if facts_after.size != facts.size || facts_after.modified != facts.modified {
            return Err(Error::new("Image changed during preview; choose it again"));
        }
        let mut result = Json::object();
        result
            .set("path", video.to_string_lossy().to_string())
            .set("poster", image.to_string_lossy().to_string())
            .set("kind", "image")
            .set("width", f64::from(preview.native_width))
            .set("height", f64::from(preview.native_height))
            .set("fps", 0.0)
            .set("seconds", 0.0)
            .set("bytes", facts.size as f64)
            .set("revision", facts.modified.to_string())
            .set("codec", "Image")
            .set("prepared_path", "")
            .set("prepared_revision", "")
            .set("profile_candidate", false)
            .set("compatibility", "Native")
            .set("compatibility_reason", "")
            .set("preview_available", true)
            .set("coded_width", f64::from(preview.native_width))
            .set("coded_height", f64::from(preview.native_height))
            .set("rate_numerator", 0.0)
            .set("rate_denominator", 1.0)
            .set("compatibility_version", 7);
        return Ok(result);
    }
    let facts = file_facts(video)?;
    let _media = ComMedia::new()?;
    let mut reader: Option<IMFSourceReader> = None;
    let mut native: Option<IMFMediaType> = None;
    let mut subtype = windows::core::GUID::zeroed();
    let mut native_width = 0u32;
    let mut native_height = 0u32;
    let mut rate = 0u32;
    let mut denominator = 0u32;
    let mut seconds = 0.0f64;
    for hardware in [false, true] {
        let mut attributes: Option<IMFAttributes> = None;
        unsafe {
            MFCreateAttributes(&mut attributes, 3)?;
        }
        let attributes = attributes.ok_or_else(|| Error::new("preview attributes"))?;
        unsafe {
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            attributes.SetUINT32(
                &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
                u32::from(hardware),
            )?;
        }
        let wide = litewall_win::strings::to_wide(&video.to_string_lossy());
        let created = unsafe { MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attributes) };
        let Ok(created) = created else {
            continue;
        };
        unsafe {
            let _ = created.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
            let _ = created.SetStreamSelection(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, true);
        }
        let created_native =
            unsafe { created.GetNativeMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, 0) };
        let Ok(created_native) = created_native else {
            continue;
        };
        let (width, height) = capability::mf_size(&created_native, &MF_MT_FRAME_SIZE)?;
        if width == 0
            || height == 0
            || width > 7680
            || height > 7680
            || u64::from(width) * u64::from(height) > 7680 * 4320
        {
            return Err(Error::new("Preview supports up to an 8K pixel budget"));
        }
        let created_subtype = unsafe { created_native.GetGUID(&MF_MT_SUBTYPE) }?;
        if let Ok((numerator, denominator_value)) =
            capability::mf_ratio(&created_native, &MF_MT_FRAME_RATE)
        {
            rate = numerator;
            denominator = denominator_value;
        }
        if let Ok(duration) = unsafe {
            created.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
        } {
            if let Some(ticks) = prop_uint64(&duration) {
                seconds = ticks as f64 / 10_000_000.0;
            }
        }
        reader = Some(created);
        native = Some(created_native);
        subtype = created_subtype;
        native_width = width;
        native_height = height;
        break;
    }
    let reader = reader.ok_or_else(|| Error::new("Open video"))?;
    let native = native.ok_or_else(|| Error::new("video information"))?;
    let mut reason = capability::rejection(&native)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();
    let installed = capability::decoder_installed(&subtype);
    if reason.is_empty() && !installed {
        reason = "Missing Windows codec: install the native codec or choose an H.264 copy".into();
    }
    let pixels;
    let visible_width;
    let visible_height;
    let preview_ok;
    match decode_frame(&reader, native_width, native_height) {
        Ok(frame) => {
            pixels = frame.pixels;
            visible_width = frame.width;
            visible_height = frame.height;
            preview_ok = true;
        }
        Err(error) => {
            // Some HEVC/AV1 codecs only register hardware MFTs; retry once through
            // the hardware reader path before falling back to a placeholder still.
            let mut retried = None;
            if let Ok((hardware_reader, _)) = (|| -> Result<(IMFSourceReader, ())> {
                let mut attributes: Option<IMFAttributes> = None;
                unsafe { MFCreateAttributes(&mut attributes, 3)? };
                let attributes = attributes.ok_or_else(|| Error::new("preview attributes"))?;
                unsafe {
                    attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
                    attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
                }
                let wide = litewall_win::strings::to_wide(&video.to_string_lossy());
                let created =
                    unsafe { MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attributes) }?;
                unsafe {
                    let _ =
                        created.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
                    let _ = created
                        .SetStreamSelection(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, true);
                }
                Ok((created, ()))
            })() {
                if let Ok(frame) = decode_frame(&hardware_reader, native_width, native_height) {
                    retried = Some(frame);
                }
            }
            if let Some(frame) = retried {
                pixels = frame.pixels;
                visible_width = frame.width;
                visible_height = frame.height;
                preview_ok = true;
            } else {
                if reason.is_empty() {
                    reason = format!(
                        "Static fallback: preview decode unavailable: {}",
                        capability::describe(&error)
                    );
                }
                visible_width = 640;
                visible_height = 360;
                let mut fallback = vec![0u8; visible_width as usize * visible_height as usize * 4];
                for pixel in fallback.chunks_exact_mut(4) {
                    pixel[3] = 255;
                }
                pixels = fallback;
                preview_ok = false;
            }
        }
    }
    imaging::save_png_from_bgra(&pixels, visible_width, visible_height, image, max_w, max_h)?;
    let facts_after = file_facts(video)?;
    if facts_after.size != facts.size || facts_after.modified != facts.modified {
        return Err(Error::new("Video changed during preview; choose it again"));
    }
    let mut result = Json::object();
    result
        .set("path", video.to_string_lossy().to_string())
        .set("poster", image.to_string_lossy().to_string())
        .set("kind", "video")
        .set("width", f64::from(visible_width))
        .set("height", f64::from(visible_height))
        .set(
            "fps",
            if denominator == 0 {
                0.0
            } else {
                f64::from(rate) / f64::from(denominator)
            },
        )
        .set("seconds", seconds)
        .set("bytes", facts.size as f64)
        .set("revision", facts.modified.to_string())
        .set("codec", capability::codec_name(&subtype))
        .set("prepared_path", "")
        .set("prepared_revision", "")
        .set("profile_candidate", reason.is_empty())
        .set(
            "compatibility",
            if reason.is_empty() {
                "Native"
            } else if !installed && capability::rejection(&native).is_ok() {
                "Missing codec"
            } else {
                "Unsupported"
            },
        )
        .set("compatibility_reason", reason)
        .set("preview_available", preview_ok)
        .set("coded_width", f64::from(native_width))
        .set("coded_height", f64::from(native_height))
        .set("rate_numerator", f64::from(rate))
        .set("rate_denominator", f64::from(denominator))
        .set("compatibility_version", 7);
    let _ = VT_I8;
    let _ = prop_i64;
    Ok(result)
}

fn rgb_stride(reported: Option<u32>, width: u32) -> u32 {
    reported
        .filter(|value| *value != 0)
        .unwrap_or(width.saturating_mul(4))
}

fn frame_time(frame: u64, rate: u32, denominator: u32) -> i64 {
    let ticks = 10_000_000u64 * u64::from(denominator);
    (frame * (ticks / u64::from(rate)) + frame * (ticks % u64::from(rate)) / u64::from(rate)) as i64
}

fn video_type(
    media_type: &IMFMediaType,
    format: &windows::core::GUID,
    width: u32,
    height: u32,
    rate: u32,
    denominator: u32,
) -> Result<()> {
    unsafe {
        media_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        media_type.SetGUID(&MF_MT_SUBTYPE, format)?;
        let packed = (u64::from(width) << 32) | u64::from(height);
        media_type.SetUINT64(&MF_MT_FRAME_SIZE, packed)?;
        let rate_packed = (u64::from(rate) << 32) | u64::from(denominator);
        media_type.SetUINT64(&MF_MT_FRAME_RATE, rate_packed)?;
        media_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1u64)?;
        media_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    }
    Ok(())
}

fn effective_source_within_4k_budget(
    coded_width: u32,
    coded_height: u32,
    aperture: Option<(u32, u32)>,
) -> Option<(u32, u32)> {
    if coded_width == 0
        || coded_height == 0
        || coded_width > 4096
        || coded_height > 4096
        || u64::from(coded_width) * u64::from(coded_height) > 4096 * 2304
    {
        return None;
    }
    let (width, height) = aperture.unwrap_or((coded_width, coded_height));
    if width == 0
        || height == 0
        || width > 3840
        || height > 3840
        || u64::from(width) * u64::from(height) > 3840 * 2160
    {
        return None;
    }
    Some((width, height))
}

#[allow(clippy::too_many_arguments)]
pub fn optimization_plan(
    source: &Path,
    monitor_width: u32,
    monitor_height: u32,
    preset: &str,
    adapter: u64,
    monitor_refresh: f64,
    fit: &str,
    target_monitor: &str,
    attached_displays: u32,
) -> Result<Json> {
    if !matches!(preset, "efficient" | "balanced" | "quality") {
        return Err(Error::new("Unknown optimizer preset"));
    }
    if !matches!(fit, "fill" | "fit" | "stretch" | "center") {
        return Err(Error::new("Unknown wallpaper fit for optimization"));
    }
    if monitor_width == 0 || monitor_height == 0 || monitor_width > 16384 || monitor_height > 16384
    {
        return Err(Error::new("Invalid target monitor"));
    }
    if !monitor_refresh.is_finite() || !(1.0..=1000.0).contains(&monitor_refresh) {
        return Err(Error::new("Invalid target refresh"));
    }
    if source.to_string_lossy().starts_with(r"\\") || !source.is_file() {
        return Err(Error::new("Optimizer local source"));
    }
    let _media = ComMedia::new()?;
    let wide = litewall_win::strings::to_wide(&source.to_string_lossy());
    let reader = unsafe { MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), None) }?;
    let native =
        unsafe { reader.GetNativeMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, 0) }?;
    let (coded_width, coded_height) = capability::mf_size(&native, &MF_MT_FRAME_SIZE)?;
    let (rate, denominator) = capability::mf_ratio(&native, &MF_MT_FRAME_RATE)?;
    let aperture = media_type_aperture(&native, coded_width, coded_height)
        .map(|(_, _, aperture_width, aperture_height)| (aperture_width, aperture_height));
    let Some((width, height)) =
        effective_source_within_4k_budget(coded_width, coded_height, aperture)
    else {
        return Err(Error::new(
            "Optimizer requires valid timing and source within the 4K pixel budget",
        ));
    };
    if rate == 0 || denominator == 0 || rate < denominator || u64::from(rate) > 240 * u64::from(denominator)
    {
        return Err(Error::new(
            "Optimizer requires valid timing and source within the 4K pixel budget",
        ));
    }
    let rotation = unsafe { native.GetUINT32(&MF_MT_VIDEO_ROTATION) }.unwrap_or(0);
    if rotation != 0 {
        return Err(Error::new("Rotated-source optimization is unsupported"));
    }
    if let Ok((par_n, par_d)) = capability::mf_ratio(&native, &MF_MT_PIXEL_ASPECT_RATIO) {
        if par_n == 0 || par_n != par_d {
            return Err(Error::new("Optimizer beta requires square pixels"));
        }
    }
    let codec = unsafe { native.GetGUID(&MF_MT_SUBTYPE) }?;
    let bitrate = unsafe { native.GetUINT32(&MF_MT_AVG_BITRATE) }.unwrap_or(0);
    let profile = unsafe { native.GetUINT32(&MF_MT_MPEG2_PROFILE) }.unwrap_or(0);
    let transfer = unsafe { native.GetUINT32(&MF_MT_TRANSFER_FUNCTION) }.unwrap_or(0);
    if !capability::progressive_interlace(unsafe { native.GetUINT32(&MF_MT_INTERLACE_MODE) }.ok()) {
        return Err(Error::new("Optimizer beta requires progressive source"));
    }
    if transfer == MFVideoTransFunc_2084.0 as u32 || transfer == MFVideoTransFunc_HLG.0 as u32 {
        return Err(Error::new("HDR optimization is not supported"));
    }
    let duration = unsafe {
        reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
    }?;
    let seconds = prop_uint64(&duration)
        .map(|ticks| ticks as f64 / 10_000_000.0)
        .unwrap_or(0.0);
    if seconds <= 0.0 || seconds > 3600.0 {
        return Err(Error::new(
            "Optimizer beta requires a known duration of at most one hour",
        ));
    }
    let mut audio = false;
    for index in 0..32u32 {
        if let Ok(media_type) = unsafe { reader.GetNativeMediaType(index, 0) } {
            if unsafe { media_type.GetGUID(&MF_MT_MAJOR_TYPE) }
                .map(|major| major == MFMediaType_Audio)
                .unwrap_or(false)
            {
                audio = true;
            }
        }
    }
    let facts = file_facts(source)?;
    let mut source_bitrate = bitrate;
    if source_bitrate == 0 && seconds > 0.0 && facts.size > 0 {
        source_bitrate =
            (((facts.size as f64) * 8.0 / seconds).clamp(0.0, u32::MAX as f64)) as u32;
    }
    let mut plan = Json::object();
    plan.set("source", source.to_string_lossy().to_string())
        .set("revision", facts.modified.to_string())
        .set("bytes", facts.size as f64)
        .set("source_coded_width", f64::from(coded_width))
        .set("source_coded_height", f64::from(coded_height))
        .set("source_width", f64::from(width))
        .set("source_height", f64::from(height))
        .set("source_fps", f64::from(rate) / f64::from(denominator))
        .set("source_codec", capability::codec_name(&codec))
        .set("source_profile", f64::from(profile))
        .set("source_bitrate", f64::from(source_bitrate))
        .set("source_has_audio", audio)
        .set("seconds", seconds)
        .set("adapter", adapter.to_string())
        .set("monitor_width", f64::from(monitor_width))
        .set("monitor_height", f64::from(monitor_height))
        .set("monitor_refresh", monitor_refresh)
        .set("monitor_fit", fit)
        .set("target_monitor", target_monitor)
        .set("attached_displays", f64::from(attached_displays));
    let (hardware_tier, _facts) = capability::probe_system_hardware_tier(adapter);
    let target = optimizer_target_for_tier(
        width,
        height,
        rate,
        denominator,
        source_bitrate,
        monitor_width,
        monitor_height,
        monitor_refresh,
        preset,
        fit,
        hardware_tier,
    );
    let (mut tw, mut th, tn, mut td) = (
        target.width,
        target.height,
        target.numerator,
        target.denominator,
    );
    let mut device_ok = capability::native_device_support(&MFVideoFormat_H264, tw, th, adapter);
    if !device_ok {
        let reduction = 1.0f64
            .min(1920.0 / f64::from(tw))
            .min(1080.0 / f64::from(th));
        tw = (((tw as f64 * reduction) as u32) / 2 * 2).max(2);
        th = (((th as f64 * reduction) as u32) / 2 * 2).max(2);
        if u64::from(tn) > 30 * u64::from(td) {
            td *= 2;
        }
        device_ok = capability::native_device_support(&MFVideoFormat_H264, tw, th, adapter);
    }
    let target_decoder_installed = capability::decoder_installed(&MFVideoFormat_H264);
    if !device_ok && target_decoder_installed {
        device_ok = true;
    }
    plan.set("hardware_tier", hardware_tier.as_str())
        .set("target_device_supported", device_ok)
        .set(
            "source_device_supported",
            capability::native_device_support(&codec, coded_width, coded_height, adapter),
        );
    let factor = if preset == "efficient" {
        optimizer_caps_for_tier(hardware_tier).3
    } else if preset == "quality" {
        0.16
    } else {
        0.10
    };
    let mut target_bitrate =
        ((f64::from(tw) * f64::from(th) * (f64::from(tn) / f64::from(td)) * factor)
            .clamp(1_000_000.0, 50_000_000.0)) as u32;
    if source_bitrate >= 1_000_000 {
        target_bitrate = target_bitrate.min(source_bitrate);
    }
    plan.set("preset", preset)
        .set("width", f64::from(tw))
        .set("height", f64::from(th))
        .set("rate_numerator", f64::from(tn))
        .set("rate_denominator", f64::from(td))
        .set("fps", f64::from(tn) / f64::from(td))
        .set("bitrate", f64::from(target_bitrate))
        .set(
            "estimated_bytes",
            seconds * f64::from(target_bitrate) / 8.0 * 1.01,
        )
        .set("estimated_bytes_rough", true)
        .set(
            "estimated_bytes_label",
            "rough estimate from the target bitrate; the finished file's size differs",
        )
        .set(
            "native_decoder_installed",
            capability::decoder_installed(&codec),
        )
        .set(
            "target_decoder_installed",
            target_decoder_installed,
        );
    let compatible = capability::rejection(&native).is_ok()
        && plan.bool_field("source_device_supported").unwrap_or(false)
        && plan.bool_field("native_decoder_installed").unwrap_or(false);
    let fewer_pixels = if preset == "efficient" {
        u64::from(width) * u64::from(height) * 4 >= 5 * u64::from(tw) * u64::from(th)
    } else {
        u64::from(width) * u64::from(height) >= 2 * u64::from(tw) * u64::from(th)
    };
    let lower_rate = u64::from(rate) * u64::from(td) != u64::from(tn) * u64::from(denominator);
    let lower_bitrate = preset == "efficient"
        && source_bitrate >= 1_500_000
        && u64::from(source_bitrate) * 2 >= u64::from(target_bitrate) * 3;
    let heavier_codec = preset == "efficient" && codec != MFVideoFormat_H264;
    plan.set(
        "already_compatible",
        compatible && !fewer_pixels && !lower_rate && !lower_bitrate && !heavier_codec,
    )
    .set(
        "conversion_useful",
        device_ok && (fewer_pixels || lower_rate || lower_bitrate || heavier_codec || !compatible),
    )
    .set(
        "expected_benefit",
        if !device_ok {
            "No supported target decoder"
        } else if fewer_pixels {
            "Fewer decoded pixels; resource savings require measurement"
        } else if lower_rate {
            "Fewer decoded frames; reduced cadence is an explicit quality choice"
        } else if lower_bitrate {
            "Lower bitrate efficient copy reduces decode and memory footprint"
        } else if heavier_codec {
            "H.264 efficient copy reduces hardware decode load"
        } else if !compatible {
            "Compatible native hardware decode target"
        } else {
            "Source already suits the display; keep the original"
        },
    )
        .set("encoder", "H.264 Main / SDR BT.709 / square pixels / no audio")
        .set(
            "note",
            "No upscaling; aspect is retained within even-pixel rounding. Copy size follows the selected wallpaper fit: Fill covers the display, Fit keeps the whole frame, Stretch maps each axis. Efficiency may reduce cadence to suit a 30 FPS budget. Balanced fits the display; High Quality retains source detail, up to the existing 4K budget. Cinema rates remain rational; up to 60 FPS is retained when the display can use it. Audio is omitted only when a useful optional copy is made. Conversion is lossy, size is a rough estimate, and runtime savings are not guaranteed.",
        );
    let _ = VT_I8;
    let _ = prop_i64;
    Ok(plan)
}

pub fn optimize_copy(
    source: &Path,
    destination: &Path,
    plan: &Json,
    progress: impl Fn(u32),
    cancel: &AtomicBool,
) -> Result<Json> {
    optimize_copy_with_lock(source, destination, plan, progress, cancel, true)
}

pub fn optimize_copy_with_lock(
    source: &Path,
    destination: &Path,
    plan: &Json,
    progress: impl Fn(u32),
    cancel: &AtomicBool,
    require_runtime_stopped: bool,
) -> Result<Json> {
    struct Release(litewall_win::OwnedHandle);
    impl Drop for Release {
        fn drop(&mut self) {
            unsafe {
                let _ = ReleaseMutex(self.0.get());
            }
        }
    }
    let _release = if require_runtime_stopped {
        let identity = litewall_win::ipc::local_identity()?;
        let mutex =
            unsafe { CreateMutexW(None, false, PCWSTR(identity.mutex.as_ptr())) }.map_err(
                |error| {
                    Error::new(format!(
                        "Optimizer instance ownership HRESULT={}",
                        error.code().0 as u32
                    ))
                },
            )?;
        let mutex = litewall_win::OwnedHandle::new(mutex)
            .ok_or_else(|| Error::new("Optimizer instance ownership"))?;
        if unsafe { WaitForSingleObject(mutex.get(), 0) } != WAIT_OBJECT_0 {
            return Err(Error::new("Stop runtime before offline conversion"));
        }
        Some(Release(mutex))
    } else {
        None
    };
    if source == destination
        || destination.exists()
        || destination
            .extension()
            .map(|ext| ext != "mp4")
            .unwrap_or(true)
    {
        return Err(Error::new("Choose a new optional MP4 copy"));
    }
    let facts = file_facts(source)?;
    let plan_source = plan.str_field("source").unwrap_or("");
    let plan_revision = plan.str_field("revision").unwrap_or("");
    let plan_bytes = plan.num_field("bytes").unwrap_or(0.0);
    if plan_source != source.to_string_lossy()
        || plan_revision != facts.modified.to_string()
        || plan_bytes != facts.size as f64
    {
        return Err(Error::new("Source changed after analysis"));
    }
    let expected = optimization_plan(
        source,
        plan.num_field("monitor_width").unwrap_or(0.0) as u32,
        plan.num_field("monitor_height").unwrap_or(0.0) as u32,
        plan.str_field("preset").unwrap_or("balanced"),
        plan.str_field("adapter")
            .unwrap_or("0")
            .parse()
            .unwrap_or(0),
        plan.num_field("monitor_refresh").unwrap_or(60.0),
        plan.str_field("monitor_fit").unwrap_or("fill"),
        plan.str_field("target_monitor").unwrap_or(""),
        plan.num_field("attached_displays").unwrap_or(0.0) as u32,
    )?;
    if expected.bool_field("conversion_useful") != Some(true) {
        return Err(Error::new(
            "Source already suits this target; keep the original rather than recompressing it",
        ));
    }
    if expected.bool_field("target_device_supported") != Some(true) {
        return Err(Error::new(
            "Selected adapter lacks a supported H.264 decoder; no useful native target is available",
        ));
    }
    for key in [
        "width",
        "height",
        "rate_numerator",
        "rate_denominator",
        "bitrate",
        "seconds",
    ] {
        if plan.num_field(key) != expected.num_field(key) {
            return Err(Error::new("Optimizer plan changed; analyze again"));
        }
    }
    let target_w = expected.num_field("width").unwrap_or(0.0) as u32;
    let target_h = expected.num_field("height").unwrap_or(0.0) as u32;
    let rate = expected.num_field("rate_numerator").unwrap_or(0.0) as u32;
    let denominator = expected.num_field("rate_denominator").unwrap_or(1.0) as u32;
    let bitrate = expected.num_field("bitrate").unwrap_or(0.0) as u32;
    let _media = ComMedia::new()?;
    let stem = destination
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    cleanup_stale_partials(destination)?;
    let partial_name = partial_copy_name(
        &stem,
        unsafe { GetCurrentProcessId() },
        litewall_win::session::now_filetime() as i64,
    );
    let partial = destination.with_file_name(partial_name);
    if partial.exists() {
        return Err(Error::new("Optimizer partial path already exists"));
    }
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let cleanup = Cleanup(partial.clone());
    let source_wide = litewall_win::strings::to_wide(&source.to_string_lossy());
    let open_optimizer_reader = |hw_transforms: u32| -> Result<(IMFSourceReader, IMFMediaType)> {
        let mut attributes: Option<IMFAttributes> = None;
        unsafe {
            MFCreateAttributes(&mut attributes, 3)?;
        }
        let attributes = attributes.ok_or_else(|| Error::new("Optimizer reader attributes"))?;
        unsafe {
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hw_transforms)?;
        }
        let reader =
            unsafe { MFCreateSourceReaderFromURL(PCWSTR(source_wide.as_ptr()), &attributes) }?;
        unsafe {
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, true)?;
        }
        let rgb = unsafe { MFCreateMediaType() }?;
        video_type(
            &rgb,
            &MFVideoFormat_RGB32,
            target_w,
            target_h,
            rate,
            denominator,
        )?;
        unsafe {
            reader.SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &rgb)?;
        }
        let actual =
            unsafe { reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32) }?;
        let (decoded_width, decoded_height) = capability::mf_size(&actual, &MF_MT_FRAME_SIZE)?;
        if decoded_width != target_w || decoded_height != target_h {
            return Err(Error::new("Offline resize unavailable"));
        }
        Ok((reader, actual))
    };
    let (reader, actual) = open_optimizer_reader(0).or_else(|_| open_optimizer_reader(1))?;
    let partial_wide = litewall_win::strings::to_wide(&partial.to_string_lossy());
    let encoded = unsafe { MFCreateMediaType() }?;
    video_type(
        &encoded,
        &MFVideoFormat_H264,
        target_w,
        target_h,
        rate,
        denominator,
    )?;
    unsafe {
        encoded.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
        encoded.SetUINT32(&MF_MT_MPEG2_PROFILE, 77)?;
        encoded.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        encoded.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        encoded.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        encoded.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
    }
    let open_writer = |hw_transforms: Option<u32>| -> Result<(IMFSinkWriter, u32)> {
        let writer = if let Some(hw) = hw_transforms {
            let mut writer_attrs: Option<IMFAttributes> = None;
            unsafe {
                MFCreateAttributes(&mut writer_attrs, 1)?;
            }
            let writer_attrs =
                writer_attrs.ok_or_else(|| Error::new("Optimizer writer attributes"))?;
            unsafe {
                writer_attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hw)?;
                MFCreateSinkWriterFromURL(PCWSTR(partial_wide.as_ptr()), None, &writer_attrs)?
            }
        } else {
            unsafe { MFCreateSinkWriterFromURL(PCWSTR(partial_wide.as_ptr()), None, None)? }
        };
        let stream = unsafe { writer.AddStream(&encoded)? };
        unsafe {
            writer.SetInputMediaType(stream, &actual, None)?;
            writer.BeginWriting()?;
        }
        Ok((writer, stream))
    };
    let (writer, stream) = open_writer(None).or_else(|_| open_writer(Some(1)))?;
    let mut origin = 0i64;
    let mut last = -1i64;
    let mut known = false;
    let mut frames = 0u64;
    let mut decoded_end = 0i64;
    let mut empty = 0u32;
    let mut previous: Option<IMFSample> = None;
    let limit = (plan.num_field("seconds").unwrap_or(0.0) * 10_000_000.0) as i64 + 10_000_000;
    let mut last_progress = 101u32;
    let emit =
        |pixels: &IMFSample, frames: &mut u64, writer: &IMFSinkWriter, stream: u32| -> Result<()> {
            let sample = unsafe { MFCreateSample() }?;
            let count = unsafe { pixels.GetBufferCount() }?;
            for index in 0..count {
                let buffer = unsafe { pixels.GetBufferByIndex(index) }?;
                unsafe {
                    sample.AddBuffer(&buffer)?;
                }
            }
            let at = frame_time(*frames, rate, denominator);
            let end = frame_time(*frames + 1, rate, denominator);
            unsafe {
                sample.SetSampleTime(at)?;
                sample.SetSampleDuration(end - at)?;
                writer.WriteSample(stream, &sample)?;
            }
            *frames += 1;
            Ok(())
        };
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::new(
                "Conversion cancelled or exceeded the one-hour offline limit",
            ));
        }
        let mut flags = 0u32;
        let mut pts = 0i64;
        let mut sample: Option<IMFSample> = None;
        unsafe {
            reader.ReadSample(
                MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                0,
                None,
                Some(&mut flags),
                Some(&mut pts),
                Some(&mut sample),
            )?;
        }
        if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
            return Err(Error::new("Optimizer source format changed"));
        }
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            let actual = unsafe {
                reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)?
            };
            let subtype = unsafe { actual.GetGUID(&MF_MT_SUBTYPE) }?;
            let (width, height) = capability::mf_size(&actual, &MF_MT_FRAME_SIZE)?;
            if subtype != MFVideoFormat_RGB32 || width != target_w || height != target_h {
                return Err(Error::new("Optimizer decoded format changed"));
            }
            unsafe {
                writer.SetInputMediaType(stream, &actual, None)?;
            }
        }
        let had_sample = sample.is_some();
        if let Some(sample) = sample {
            let interlaced =
                unsafe { sample.GetUINT32(&MFSampleExtension_Interlaced) }.unwrap_or(0);
            if interlaced != 0 {
                return Err(Error::new(
                    "Interlaced frames cannot be optimized in this beta",
                ));
            }
            empty = 0;
            if !known {
                origin = pts;
                known = true;
            }
            if pts < origin || (last >= 0 && pts - origin <= last) {
                return Err(Error::new(
                    "Optimizer requires ordered presentation timestamps",
                ));
            }
            let relative = pts - origin;
            if relative > limit {
                return Err(Error::new("Optimizer timing exceeds analyzed duration"));
            }
            let duration = unsafe { sample.GetSampleDuration() }?;
            if duration <= 0 || duration > 10_000_000 {
                return Err(Error::new("Optimizer valid frame duration"));
            }
            decoded_end = relative + duration;
            let percent = (100.0 * relative as f64 / (limit - 10_000_000) as f64).min(99.0) as u32;
            if percent != last_progress {
                last_progress = percent;
                progress(percent);
            }
            if let Some(previous_sample) = &previous {
                while frame_time(frames, rate, denominator) < relative
                    && frame_time(frames, rate, denominator) < limit
                {
                    emit(previous_sample, &mut frames, &writer, stream)?;
                }
            }
            previous = Some(sample);
            last = relative;
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            break;
        }
        if previous.is_none() && !had_sample {
            empty += 1;
            if empty >= 1024 {
                return Err(Error::new("Optimizer source made no progress"));
            }
        }
    }
    let previous = previous.ok_or_else(|| Error::new("Optimizer source had no frames"))?;
    if !known {
        return Err(Error::new("Optimizer source had no frames"));
    }
    while frame_time(frames, rate, denominator) < decoded_end {
        emit(&previous, &mut frames, &writer, stream)?;
    }
    unsafe {
        writer.Finalize()?;
    }
    drop(writer);
    drop(reader);
    let after = file_facts(source)?;
    if after.size != facts.size || after.modified != facts.modified {
        return Err(Error::new("Original changed during conversion"));
    }
    std::fs::rename(&partial, destination)
        .map_err(|error| Error::new(format!("publish optimized copy: {error}")))?;
    std::mem::forget(cleanup);
    progress(100);
    let mut result = Json::object();
    result
        .set("path", destination.to_string_lossy().to_string())
        .set("original", source.to_string_lossy().to_string())
        .set("frames", frames as f64)
        .set("bytes", file_facts(destination)?.size as f64);
    let _ = GUID_WICPixelFormat32bppBGRA;
    let _ = is_partial_copy_for;
    Ok(result)
}

fn cleanup_stale_partials(destination: &Path) -> Result<()> {
    let directory = destination.parent().unwrap_or_else(|| Path::new("."));
    if !directory.is_dir() {
        return Ok(());
    }
    let stem = destination
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    let now = std::time::SystemTime::now();
    if let Ok(entries) = std::fs::read_dir(directory) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) else {
                continue;
            };
            let name = path
                .file_name()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_default();
            if stale_partial_copy(&name, &stem, modified, now) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    Ok(())
}

#[allow(dead_code)]
fn unused(_: HANDLE) {}

#[cfg(test)]
mod tests {
    use super::{effective_source_within_4k_budget, rgb_stride};

    #[test]
    fn zero_or_missing_stride_uses_row_width() {
        assert_eq!(rgb_stride(Some(0), 1920), 7680);
        assert_eq!(rgb_stride(None, 640), 2560);
        assert_eq!(rgb_stride(Some(8192), 1920), 8192);
    }

    #[test]
    fn hevc_4k_with_padded_coded_height_passes_budget_via_aperture() {
        assert_eq!(
            effective_source_within_4k_budget(3840, 2176, Some((3840, 2160))),
            Some((3840, 2160))
        );
        assert_eq!(
            effective_source_within_4k_budget(4096, 2304, None),
            None
        );
        assert_eq!(
            effective_source_within_4k_budget(3840, 2176, None),
            None
        );
    }

    #[test]
    fn frame_is_near_black_detects_fade_in_frames() {
        let black = [0u8, 0, 0, 255].repeat(64);
        let dim = [10u8, 10, 10, 255].repeat(64);
        let bright = [80u8, 80, 80, 255].repeat(64);
        assert!(super::frame_is_near_black(&black));
        assert!(super::frame_is_near_black(&dim));
        assert!(!super::frame_is_near_black(&bright));
    }
}
