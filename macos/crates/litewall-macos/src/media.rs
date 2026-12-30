use crate::ffi::{
    cstr_buf_to_string, lw_macos_extract_poster, lw_macos_optimize_video, lw_macos_probe_media,
    LwMediaInfo,
};
use crate::fileio::file_facts;
use crate::paths;
use litewall_core::config::infer_media_kind;
use litewall_core::optimizer::optimizer_target;
use litewall_core::{Error, Json, Result};
use std::ffi::CString;
use std::os::raw::c_char;
use std::path::Path;
use std::process::Command;

pub fn media_kind_for_path(path: &Path) -> &'static str {
    infer_media_kind(&path.to_string_lossy())
}

pub fn make_preview(source: &Path, poster_out: &Path) -> Result<Json> {
    let source = paths::absolute(source)?;
    let facts = file_facts(&source)?;
    let kind = media_kind_for_path(&source);

    if let Some(parent) = poster_out.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| Error::new(format!("Create poster dir: {e}")))?;
    }

    let c_src = CString::new(source.to_string_lossy().as_bytes())
        .map_err(|_| Error::new("Invalid media path"))?;
    let c_dst = CString::new(poster_out.to_string_lossy().as_bytes())
        .map_err(|_| Error::new("Invalid poster path"))?;

    let mut info = LwMediaInfo::default();
    unsafe { lw_macos_probe_media(c_src.as_ptr(), &mut info) };

    let mut err_buf = vec![0 as c_char; 256];
    let mut poster_ok = unsafe {
        lw_macos_extract_poster(c_src.as_ptr(), c_dst.as_ptr(), err_buf.as_mut_ptr(), err_buf.len())
    };

    // Fallback to ffmpeg/ffprobe if AVFoundation cannot decode MKV/WebM/AVI natively
    if (!info.ok || !poster_ok) && kind == "video" {
        if let Some(ffp) = try_ffprobe(&source, facts.size) {
            info = ffp;
        }
        if !poster_ok {
            poster_ok = try_ffmpeg_poster(&source, poster_out);
        }
    }

    if !info.ok {
        let reason = cstr_buf_to_string(&info.reason);
        return Err(Error::new(if reason.is_empty() {
            "Unsupported media file".to_string()
        } else {
            reason
        }));
    }
    if !poster_ok || !poster_out.is_file() {
        let reason = cstr_buf_to_string(&err_buf);
        return Err(Error::new(if reason.is_empty() {
            "Could not extract poster image".to_string()
        } else {
            reason
        }));
    }

    let codec = cstr_buf_to_string(&info.codec);
    let compat = cstr_buf_to_string(&info.compatibility);
    let compat_reason = cstr_buf_to_string(&info.reason);

    let mut obj = Json::object();
    obj.set("path", source.to_string_lossy().to_string())
        .set("kind", kind)
        .set("width", f64::from(info.width))
        .set("height", f64::from(info.height))
        .set("fps", info.fps)
        .set("fps_num", f64::from(info.fps_num))
        .set("fps_den", f64::from(info.fps_den))
        .set("seconds", info.seconds)
        .set("bytes", facts.size as f64)
        .set("revision", facts.modified.to_string())
        .set("codec", if codec.is_empty() { kind.to_string() } else { codec })
        .set("bitrate", f64::from(info.bitrate))
        .set("poster", poster_out.to_string_lossy().to_string())
        .set(
            "compatibility",
            if compat.is_empty() {
                "Supported".to_string()
            } else {
                compat
            },
        )
        .set("compatibility_reason", compat_reason)
        .set("compatibility_version", 7)
        .set("profile_candidate", info.playable)
        .set("preview_available", true);
    Ok(obj)
}

pub fn optimization_plan(
    source: &Path,
    display_w: u32,
    display_h: u32,
    mode: &str,
) -> Result<Json> {
    let source = paths::absolute(source)?;
    let facts = file_facts(&source)?;
    let c_src = CString::new(source.to_string_lossy().as_bytes())
        .map_err(|_| Error::new("Invalid path"))?;
    let mut info = LwMediaInfo::default();
    unsafe { lw_macos_probe_media(c_src.as_ptr(), &mut info) };
    let sw = info.width.max(1);
    let sh = info.height.max(1);
    let target = optimizer_target(
        sw,
        sh,
        info.fps_num.max(30),
        info.fps_den.max(1),
        info.bitrate,
        display_w.max(1280),
        display_h.max(720),
        60.0,
        mode,
        "fill",
    );
    let mut doc = Json::object();
    doc.set("source", source.to_string_lossy().to_string())
        .set("bytes", facts.size as f64)
        .set("revision", facts.modified.to_string())
        .set("source_width", f64::from(sw))
        .set("source_height", f64::from(sh))
        .set("target_width", f64::from(target.width))
        .set("target_height", f64::from(target.height))
        .set("prefer_hevc", mode == "efficient" && (sw > 1920 || sh > 1080))
        .set("playable", info.playable);
    Ok(doc)
}

pub fn optimize_copy(source: &Path, destination: &Path, plan: &Json) -> Result<Json> {
    let source = paths::absolute(source)?;
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| Error::new(format!("Prepared dir: {e}")))?;
    }
    let max_w = plan.num_field("target_width").unwrap_or(1920.0) as i32;
    let max_h = plan.num_field("target_height").unwrap_or(1080.0) as i32;
    let prefer_hevc = plan.bool_field("prefer_hevc").unwrap_or(false);

    let c_src = CString::new(source.to_string_lossy().as_bytes())
        .map_err(|_| Error::new("Invalid source path"))?;
    let c_dst = CString::new(destination.to_string_lossy().as_bytes())
        .map_err(|_| Error::new("Invalid destination path"))?;
    let mut err_buf = vec![0 as c_char; 256];
    let mut ok = unsafe {
        lw_macos_optimize_video(
            c_src.as_ptr(),
            c_dst.as_ptr(),
            max_w,
            max_h,
            prefer_hevc,
            err_buf.as_mut_ptr(),
            err_buf.len(),
        )
    };
    if !ok {
        ok = try_ffmpeg_optimize(&source, destination, max_w, max_h);
    }
    if !ok || !destination.is_file() {
        let msg = cstr_buf_to_string(&err_buf);
        return Err(Error::new(if msg.is_empty() {
            "Video optimization failed".to_string()
        } else {
            msg
        }));
    }
    let facts = file_facts(destination)?;
    let mut out = Json::object();
    out.set("ok", true)
        .set("prepared_path", destination.to_string_lossy().to_string())
        .set("bytes", facts.size as f64)
        .set("revision", facts.modified.to_string());
    Ok(out)
}

fn try_ffprobe(source: &Path, bytes: u64) -> Option<LwMediaInfo> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height,avg_frame_rate,duration,bit_rate:format=duration,bit_rate",
            "-of",
            "json",
        ])
        .arg(source)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let raw = String::from_utf8(out.stdout).ok()?;
    let root = Json::parse(&raw).ok()?;
    let streams = root.get("streams")?.as_array()?;
    let stream = streams
        .iter()
        .find(|s| s.str_field("codec_type") == Some("video"))?;
    let w = stream.num_field("width")?.round() as u32;
    let h = stream.num_field("height")?.round() as u32;
    if w == 0 || h == 0 {
        return None;
    }
    let mut info = LwMediaInfo {
        ok: true,
        playable: false, // needs conversion for native AVFoundation
        width: w,
        height: h,
        fps: 30.0,
        fps_num: 30000,
        fps_den: 1000,
        ..Default::default()
    };
    if let Some(secs) = stream
        .str_field("duration")
        .or_else(|| root.get("format").and_then(|f| f.str_field("duration")))
        .and_then(|s| s.parse::<f64>().ok())
    {
        info.seconds = secs.max(0.0);
    }
    if info.seconds > 0.2 {
        info.bitrate = ((bytes as f64 * 8.0) / info.seconds) as u32;
    }
    let codec = stream.str_field("codec_name").unwrap_or("video");
    for (dst, src) in info.codec.iter_mut().zip(codec.bytes().take(31)) {
        *dst = src as c_char;
    }
    let compat = b"Optimize Needed";
    for (dst, &b) in info.compatibility.iter_mut().zip(compat.iter()) {
        *dst = b as c_char;
    }
    let reason = b"Click Optimize to convert MKV/WebM/AVI into hardware MP4";
    for (dst, &b) in info.reason.iter_mut().zip(reason.iter()) {
        *dst = b as c_char;
    }
    Some(info)
}

fn try_ffmpeg_poster(source: &Path, poster_out: &Path) -> bool {
    Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-ss", "0.1", "-i"])
        .arg(source)
        .args(["-vframes", "1", "-vf", "scale=min(1920\\,iw):-2"])
        .arg(poster_out)
        .status()
        .is_ok_and(|s| s.success() && poster_out.is_file())
}

fn try_ffmpeg_optimize(source: &Path, destination: &Path, max_w: i32, max_h: i32) -> bool {
    let scale = format!("scale='min({max_w},iw)':'min({max_h},ih)':force_original_aspect_ratio=decrease,scale=trunc(iw/2)*2:trunc(ih/2)*2");
    Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-i"])
        .arg(source)
        .args([
            "-c:v",
            "h264_videotoolbox",
            "-b:v",
            "8M",
            "-pix_fmt",
            "yuv420p",
            "-vf",
            &scale,
            "-movflags",
            "+faststart",
            "-c:a",
            "aac",
        ])
        .arg(destination)
        .status()
        .is_ok_and(|s| s.success() && destination.is_file())
}
