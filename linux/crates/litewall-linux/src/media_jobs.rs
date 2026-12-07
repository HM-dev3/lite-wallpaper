//! Media probing, thumbnail/poster generation, and offline VA-API/NVENC/x264 optimizer.

use crate::fileio::{copy_file, file_facts};
use litewall_core::config::infer_media_kind;
use litewall_core::optimizer::{optimizer_target, partial_copy_name};
use litewall_core::{Error, Json, Result};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn media_kind_for_path(path: &Path) -> &'static str {
    infer_media_kind(&path.to_string_lossy())
}

pub fn make_preview(source: &Path, poster_out: &Path) -> Result<Json> {
    let source = crate::paths::absolute(source)?;
    let facts = file_facts(&source)?;
    let kind = media_kind_for_path(&source);

    if let Some(parent) = poster_out.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| Error::new(format!("Poster dir: {e}")))?;
    }

    if kind == "image" {
        let img = image::open(&source)
            .map_err(|e| Error::new(format!("Open image {}: {e}", source.display())))?;
        let w = img.width();
        let h = img.height();
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return Err(Error::new("Image dimensions out of supported range"));
        }
        img.save(poster_out)
            .map_err(|e| Error::new(format!("Save preview PNG: {e}")))?;
        let mut obj = Json::object();
        obj.set("path", source.to_string_lossy().to_string())
            .set("kind", "image")
            .set("width", f64::from(w))
            .set("height", f64::from(h))
            .set("fps", 0.0)
            .set("seconds", 0.0)
            .set("bytes", facts.size as f64)
            .set("revision", facts.modified.to_string())
            .set("codec", "image")
            .set("poster", poster_out.to_string_lossy().to_string())
            .set("compatibility", "Supported")
            .set("compatibility_reason", "")
            .set("compatibility_version", 7)
            .set("profile_candidate", true)
            .set("preview_available", true)
            .set("bitrate", 0.0);
        return Ok(obj);
    }

    let probe = ffprobe_video(&source)?;
    if kind == "gif" {
        if let Ok(img) = image::open(&source) {
            let _ = img.save(poster_out);
        }
    }
    if !poster_out.is_file() {
        extract_video_poster(&source, poster_out)?;
    }

    let mut obj = Json::object();
    obj.set("path", source.to_string_lossy().to_string())
        .set("kind", kind)
        .set("width", f64::from(probe.width))
        .set("height", f64::from(probe.height))
        .set("fps", probe.fps)
        .set("fps_num", f64::from(probe.fps_num))
        .set("fps_den", f64::from(probe.fps_den))
        .set("seconds", probe.seconds)
        .set("bytes", facts.size as f64)
        .set("revision", facts.modified.to_string())
        .set("codec", probe.codec)
        .set("bitrate", f64::from(probe.bitrate))
        .set("poster", poster_out.to_string_lossy().to_string())
        .set("compatibility", probe.compatibility)
        .set("compatibility_reason", probe.compatibility_reason)
        .set("compatibility_version", 7)
        .set("profile_candidate", probe.playable)
        .set("preview_available", poster_out.is_file());
    Ok(obj)
}

#[derive(Debug, Clone)]
pub struct VideoProbe {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub fps: f64,
    pub seconds: f64,
    pub bitrate: u32,
    pub codec: String,
    pub compatibility: String,
    pub compatibility_reason: String,
    pub playable: bool,
}

pub fn parse_ffprobe_json(raw: &str, file_bytes: u64) -> Result<VideoProbe> {
    let root = Json::parse(raw)?;
    let streams = root
        .get("streams")
        .and_then(Json::as_array)
        .ok_or_else(|| Error::new("No media streams found"))?;
    let stream = streams
        .iter()
        .find(|s| s.str_field("codec_type") == Some("video"))
        .ok_or_else(|| Error::new("No video stream found"))?;

    let width = stream.num_field("width").unwrap_or(0.0).round() as u32;
    let height = stream.num_field("height").unwrap_or(0.0).round() as u32;
    if width == 0 || height == 0 || width > 7680 || height > 7680 {
        return Err(Error::new("Unsupported video dimensions"));
    }

    let (fps_num, fps_den) = stream
        .str_field("avg_frame_rate")
        .or_else(|| stream.str_field("r_frame_rate"))
        .and_then(parse_fraction)
        .unwrap_or((30, 1));
    let fps = if fps_den > 0 {
        f64::from(fps_num) / f64::from(fps_den)
    } else {
        30.0
    };

    let format = root.get("format");
    let seconds = stream
        .str_field("duration")
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| {
            format
                .and_then(|f| f.str_field("duration"))
                .and_then(|s| s.parse::<f64>().ok())
        })
        .unwrap_or(0.0)
        .max(0.0);

    let stream_br = stream
        .str_field("bit_rate")
        .and_then(|s| s.parse::<u64>().ok());
    let format_br = format
        .and_then(|f| f.str_field("bit_rate"))
        .and_then(|s| s.parse::<u64>().ok());
    let derived_br = if seconds > 0.25 {
        Some(((file_bytes as f64 * 8.0) / seconds) as u64)
    } else {
        None
    };
    let bitrate = stream_br
        .or(format_br)
        .or(derived_br)
        .unwrap_or(0)
        .min(u64::from(u32::MAX)) as u32;

    let codec = stream
        .str_field("codec_name")
        .unwrap_or("unknown")
        .to_string();
    let field_order = stream.str_field("field_order").unwrap_or("progressive");
    let interlaced = !matches!(field_order, "" | "progressive" | "unknown");

    let (compatibility, compatibility_reason, playable) = if interlaced {
        (
            "Warning · Interlaced".into(),
            "Interlaced source; offline conversion recommended.".into(),
            true,
        )
    } else if width > 4096 || height > 4096 {
        (
            "High Resolution · Optimize Recommended".into(),
            "Exceeds 4K panel size; creating an efficient copy is recommended.".into(),
            true,
        )
    } else {
        ("Native".into(), String::new(), true)
    };

    Ok(VideoProbe {
        width,
        height,
        fps_num,
        fps_den,
        fps,
        seconds,
        bitrate,
        codec,
        compatibility,
        compatibility_reason,
        playable,
    })
}

fn parse_fraction(s: &str) -> Option<(u32, u32)> {
    let (n, d) = s.split_once('/')?;
    let num = n.trim().parse::<u32>().ok()?;
    let den = d.trim().parse::<u32>().ok()?;
    if num == 0 || den == 0 {
        None
    } else {
        Some((num, den))
    }
}

pub fn ffprobe_video(source: &Path) -> Result<VideoProbe> {
    let facts = file_facts(source)?;
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(source)
        .output()
        .map_err(|e| Error::new(format!("Run ffprobe: {e}")))?;
    if !out.status.success() {
        return Err(Error::new("ffprobe could not read this media file"));
    }
    parse_ffprobe_json(&String::from_utf8_lossy(&out.stdout), facts.size)
}

fn extract_video_poster(source: &Path, poster_out: &Path) -> Result<()> {
    let tmp = poster_out.with_extension("part.png");
    let status = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-ss", "0.2", "-i"])
        .arg(source)
        .args(["-frames:v", "1", "-q:v", "2"])
        .arg(&tmp)
        .status()
        .map_err(|e| Error::new(format!("Run ffmpeg thumbnail: {e}")))?;
    if !status.success() || !tmp.is_file() {
        let status2 = Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-i"])
            .arg(source)
            .args(["-frames:v", "1", "-q:v", "2"])
            .arg(&tmp)
            .status()
            .map_err(|e| Error::new(format!("Run ffmpeg frame 0: {e}")))?;
        if !status2.success() || !tmp.is_file() {
            return Err(Error::new("Could not extract preview frame from video"));
        }
    }
    std::fs::rename(&tmp, poster_out)
        .map_err(|e| Error::new(format!("Save preview PNG: {e}")))?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn optimization_plan(
    source: &Path,
    monitor_w: u32,
    monitor_h: u32,
    preset: &str,
    _adapter: u64,
    refresh: f64,
    fit: &str,
    _monitor_name: &str,
    attached_displays: u32,
) -> Result<Json> {
    let facts = file_facts(source)?;
    let probe = ffprobe_video(source)?;
    let target = optimizer_target(
        probe.width,
        probe.height,
        probe.fps_num,
        probe.fps_den,
        probe.bitrate,
        monitor_w,
        monitor_h,
        refresh,
        preset,
        fit,
    );
    let target_fps = f64::from(target.numerator) / f64::from(target.denominator);
    let estimated_bytes = if probe.seconds > 0.1 {
        ((f64::from(target.bitrate) * probe.seconds) / 8.0).round()
    } else {
        facts.size as f64 * 0.65
    };
    let useful = target.width < probe.width
        || target.height < probe.height
        || target_fps + 0.5 < probe.fps
        || (probe.bitrate > 0 && target.bitrate + 500_000 < probe.bitrate);
    let benefit = if useful {
        "Lower decoder memory bandwidth and smoother desktop frame pacing."
    } else {
        "Source is already close to display target; original recommended."
    };

    let mut plan = Json::object();
    plan.set("source", source.to_string_lossy().to_string())
        .set("revision", facts.modified.to_string())
        .set("bytes", facts.size as f64)
        .set("source_width", f64::from(probe.width))
        .set("source_height", f64::from(probe.height))
        .set("source_fps", probe.fps)
        .set("source_bitrate", f64::from(probe.bitrate))
        .set("seconds", probe.seconds)
        .set("width", f64::from(target.width))
        .set("height", f64::from(target.height))
        .set("fps", target_fps)
        .set("fps_num", f64::from(target.numerator))
        .set("fps_den", f64::from(target.denominator))
        .set("bitrate", f64::from(target.bitrate))
        .set("estimated_bytes", estimated_bytes)
        .set("conversion_useful", useful)
        .set("expected_benefit", benefit)
        .set("attached_displays", f64::from(attached_displays))
        .set("monitor_width", f64::from(monitor_w))
        .set("monitor_height", f64::from(monitor_h))
        .set("monitor_refresh", refresh)
        .set("monitor_fit", fit);
    Ok(plan)
}

pub fn validate_image(path: &Path) -> Result<()> {
    if !path.is_file() {
        return Err(Error::new("Choose an existing local image file"));
    }
    let img = image::open(path).map_err(|e| Error::new(format!("Invalid image: {e}")))?;
    if img.width() == 0 || img.height() == 0 || img.width() > 16384 || img.height() > 16384 {
        return Err(Error::new("Image dimensions out of supported range"));
    }
    Ok(())
}

pub fn copy_poster_atomic(source: &Path, target: &Path) -> Result<()> {
    validate_image(source)?;
    copy_file(source, target)
}

pub fn optimize_copy(
    source: &Path,
    dest: &Path,
    plan: &Json,
    mut on_progress: impl FnMut(u32),
    cancel: &AtomicBool,
) -> Result<Json> {
    let w = plan.num_field("width").unwrap_or(1920.0).round() as u32;
    let h = plan.num_field("height").unwrap_or(1080.0).round() as u32;
    let fps = plan.num_field("fps").unwrap_or(30.0);
    let bitrate = plan.num_field("bitrate").unwrap_or(6_000_000.0).round() as u32;
    let total_us = (plan.num_field("seconds").unwrap_or(10.0) * 1_000_000.0).max(100_000.0);

    let parent = dest.parent().ok_or_else(|| Error::new("Destination dir"))?;
    std::fs::create_dir_all(parent).map_err(|e| Error::new(format!("Prepared dir: {e}")))?;
    let stem = dest
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "copy".into());
    let serial = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(1);
    let part = parent.join(partial_copy_name(&stem, std::process::id(), serial));

    let vf = format!("scale={w}:{h}:flags=lanczos,fps={fps:.3}");
    let br_arg = format!("{}k", (bitrate / 1000).max(500));

    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-v", "error", "-progress", "pipe:1", "-nostats", "-i"])
        .arg(source)
        .args([
            "-vf",
            &vf,
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-pix_fmt",
            "yuv420p",
            "-b:v",
            &br_arg,
            "-movflags",
            "+faststart",
            "-an",
        ])
        .arg(&part)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| Error::new(format!("Launch ffmpeg: {e}")))?;

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(std::result::Result::ok) {
            if cancel.load(Ordering::Acquire) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&part);
                return Err(Error::new("Offline conversion cancelled"));
            }
            if let Some(us_str) = line.strip_prefix("out_time_us=") {
                if let Ok(us) = us_str.trim().parse::<f64>() {
                    let pct = ((us / total_us) * 100.0).clamp(0.0, 99.0).round() as u32;
                    on_progress(pct);
                }
            }
        }
    }

    let status = child
        .wait()
        .map_err(|e| Error::new(format!("Wait ffmpeg: {e}")))?;
    if !status.success() {
        let _ = std::fs::remove_file(&part);
        return Err(Error::new("Offline ffmpeg conversion failed"));
    }
    on_progress(100);
    std::fs::rename(&part, dest)
        .map_err(|e| Error::new(format!("Finalize prepared copy: {e}")))?;
    let mut res = Json::object();
    res.set("ok", true)
        .set("path", dest.to_string_lossy().to_string());
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffprobe_json_accurately() {
        let raw = r#"{
            "streams": [
                {
                    "codec_type": "video",
                    "codec_name": "h264",
                    "width": 2560,
                    "height": 1440,
                    "avg_frame_rate": "60000/1001",
                    "duration": "12.5",
                    "bit_rate": "14500000",
                    "field_order": "progressive"
                }
            ],
            "format": { "duration": "12.5" }
        }"#;
        let probe = parse_ffprobe_json(raw, 22_000_000).unwrap();
        assert_eq!(probe.width, 2560);
        assert_eq!(probe.height, 1440);
        assert_eq!(probe.fps_num, 60000);
        assert_eq!(probe.fps_den, 1001);
        assert_eq!(probe.codec, "h264");
        assert_eq!(probe.bitrate, 14_500_000);
        assert!(probe.playable);
    }
}
