//! KDE display topology discovery via kscreen-doctor, X11 RandR fallback, and sysfs DRM.

use litewall_core::coverage::Rect;
use litewall_core::output_topology::OutputMapping;
use litewall_core::{Error, Json, Result};
use std::process::Command;

/// Inspect connected, enabled desktop outputs in deterministic primary-first order.
pub fn inspect_outputs() -> Vec<OutputMapping> {
    if let Ok(raw) = run_kscreen_doctor() {
        if let Ok(mut list) = parse_kscreen_json(&raw) {
            if !list.is_empty() {
                sort_outputs(&mut list);
                return list;
            }
        }
    }
    if let Ok(mut list) = inspect_x11_randr() {
        if !list.is_empty() {
            sort_outputs(&mut list);
            return list;
        }
    }
    if let Ok(mut list) = inspect_drm_sysfs() {
        if !list.is_empty() {
            sort_outputs(&mut list);
            return list;
        }
    }
    vec![fallback_virtual_output()]
}

fn run_kscreen_doctor() -> Result<String> {
    let out = Command::new("kscreen-doctor")
        .arg("-j")
        .output()
        .map_err(|e| Error::new(format!("kscreen-doctor: {e}")))?;
    if !out.status.success() {
        return Err(Error::new("kscreen-doctor exited non-zero"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn parse_kscreen_json(raw: &str) -> Result<Vec<OutputMapping>> {
    let root = Json::parse(raw)?;
    let outputs = root
        .get("outputs")
        .and_then(Json::as_array)
        .ok_or_else(|| Error::new("kscreen JSON missing outputs array"))?;

    let mut result = Vec::new();
    let mut best_priority = i64::MAX;
    let mut priorities = Vec::new();

    for entry in outputs {
        let connected = entry.bool_field("connected").unwrap_or(false);
        let enabled = entry.bool_field("enabled").unwrap_or(false);
        if !connected || !enabled {
            continue;
        }
        let name = entry
            .str_field("name")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::new("kscreen output missing name"))?
            .to_string();

        let pos_x = entry
            .get("pos")
            .and_then(|p| p.num_field("x"))
            .unwrap_or(0.0)
            .round() as i32;
        let pos_y = entry
            .get("pos")
            .and_then(|p| p.num_field("y"))
            .unwrap_or(0.0)
            .round() as i32;
        let scale = entry.num_field("scale").unwrap_or(1.0).max(0.25);

        let mut width = entry
            .get("size")
            .and_then(|s| s.num_field("width"))
            .unwrap_or(0.0)
            .round() as i32;
        let mut height = entry
            .get("size")
            .and_then(|s| s.num_field("height"))
            .unwrap_or(0.0)
            .round() as i32;

        let current_mode_id = entry.str_field("currentModeId").unwrap_or("");
        let mut refresh = 60.0f64;
        if let Some(modes) = entry.get("modes").and_then(Json::as_array) {
            let matched_mode = modes
                .iter()
                .find(|m| !current_mode_id.is_empty() && m.str_field("id") == Some(current_mode_id))
                .or_else(|| modes.first());
            if let Some(mode) = matched_mode {
                if let Some(r) = mode.num_field("refreshRate") {
                    if r.is_finite() && r > 1.0 {
                        refresh = r;
                    }
                }
                if width <= 0 || height <= 0 {
                    if let Some(msize) = mode.get("size") {
                        width = msize.num_field("width").unwrap_or(1920.0).round() as i32;
                        height = msize.num_field("height").unwrap_or(1080.0).round() as i32;
                    }
                }
            }
        }
        if width <= 0 || height <= 0 {
            width = 1920;
            height = 1080;
        }

        let explicit_primary = entry.bool_field("primary").unwrap_or(false);
        let priority = entry
            .num_field("priority")
            .map(|n| n.round() as i64)
            .unwrap_or(if explicit_primary { 1 } else { 999 });
        if priority > 0 && priority < best_priority {
            best_priority = priority;
        }
        priorities.push((explicit_primary, priority));

        let uuid = entry.str_field("uuid").unwrap_or("");
        let stable_identity = if !uuid.is_empty() {
            format!("kscreen:{name}:{uuid}")
        } else {
            let id = entry.num_field("id").unwrap_or(0.0) as i64;
            format!("kscreen:{name}:{id}")
        };

        let mut mapping = OutputMapping::default();
        mapping.monitor = name;
        mapping.stable_identity = stable_identity;
        mapping.bounds = Rect::new(pos_x, pos_y, pos_x + width, pos_y + height);
        mapping.dpi = (96.0 * scale).round().clamp(48.0, 576.0) as u32;
        mapping.refresh_numerator = (refresh * 1000.0).round().max(1000.0) as u32;
        mapping.refresh_denominator = 1000;
        mapping.supported = true;
        mapping.primary = explicit_primary || priority == 1;
        mapping.source = result.len() as u32;
        mapping.target = result.len() as u32;
        mapping.adapter = 1;
        mapping.anchor = 1;
        mapping.shell_birth = 1;
        result.push(mapping);
    }

    if !result.is_empty() && !result.iter().any(|m| m.primary) {
        if let Some(idx) = priorities
            .iter()
            .position(|&(_, p)| p == best_priority)
            .or(Some(0))
        {
            result[idx].primary = true;
        }
    }
    Ok(result)
}

pub fn inspect_x11_randr() -> Result<Vec<OutputMapping>> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::randr::{self, ConnectionExt as _};

    let (conn, screen_num) =
        x11rb::connect(None).map_err(|e| Error::new(format!("X11 connect: {e}")))?;
    let screen = conn
        .setup()
        .roots
        .get(screen_num)
        .ok_or_else(|| Error::new("X11 screen missing"))?;
    let root = screen.root;
    let res = conn
        .randr_get_screen_resources_current(root)
        .map_err(|e| Error::new(format!("RandR request: {e}")))?
        .reply()
        .map_err(|e| Error::new(format!("RandR reply: {e}")))?;
    let primary_out = conn
        .randr_get_output_primary(root)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.output);

    let mut list = Vec::new();
    for out_id in &res.outputs {
        let Ok(Ok(info)) = conn
            .randr_get_output_info(*out_id, res.config_timestamp)
            .map(|c| c.reply())
        else {
            continue;
        };
        if info.connection != randr::Connection::CONNECTED || info.crtc == 0 {
            continue;
        }
        let Ok(Ok(crtc)) = conn
            .randr_get_crtc_info(info.crtc, res.config_timestamp)
            .map(|c| c.reply())
        else {
            continue;
        };
        if crtc.width == 0 || crtc.height == 0 {
            continue;
        }
        let name = String::from_utf8_lossy(&info.name).to_string();
        let refresh = res
            .modes
            .iter()
            .find(|m| m.id == crtc.mode)
            .and_then(|m| {
                let denom = u64::from(m.htotal) * u64::from(m.vtotal);
                if denom > 0 {
                    Some((m.dot_clock as f64 / denom as f64).clamp(1.0, 500.0))
                } else {
                    None
                }
            })
            .unwrap_or(60.0);
        let mut mapping = OutputMapping::default();
        mapping.monitor = name.clone();
        mapping.stable_identity = format!("xrandr:{name}:{}", *out_id);
        mapping.bounds = Rect::new(
            i32::from(crtc.x),
            i32::from(crtc.y),
            i32::from(crtc.x) + i32::from(crtc.width),
            i32::from(crtc.y) + i32::from(crtc.height),
        );
        mapping.dpi = 96;
        mapping.refresh_numerator = (refresh * 1000.0).round() as u32;
        mapping.refresh_denominator = 1000;
        mapping.supported = true;
        mapping.primary = primary_out == Some(*out_id);
        mapping.source = list.len() as u32;
        mapping.target = list.len() as u32;
        mapping.adapter = 1;
        mapping.anchor = 1;
        mapping.shell_birth = 1;
        list.push(mapping);
    }
    if !list.is_empty() && !list.iter().any(|m| m.primary) {
        list[0].primary = true;
    }
    Ok(list)
}

fn inspect_drm_sysfs() -> Result<Vec<OutputMapping>> {
    let drm = std::path::Path::new("/sys/class/drm");
    if !drm.is_dir() {
        return Err(Error::new("No sysfs DRM"));
    }
    let mut list = Vec::new();
    let entries = std::fs::read_dir(drm).map_err(|e| Error::new(format!("Read DRM: {e}")))?;
    let mut x_cursor = 0i32;
    for entry in entries.flatten() {
        let p = entry.path();
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if !name.contains('-') || !p.join("status").is_file() {
            continue;
        }
        let status = std::fs::read_to_string(p.join("status")).unwrap_or_default();
        if status.trim() != "connected" {
            continue;
        }
        let connector = name
            .split_once('-')
            .map(|(_, rest)| rest.to_string())
            .unwrap_or(name);
        let mode_str = std::fs::read_to_string(p.join("modes")).unwrap_or_default();
        let (w, h) = mode_str
            .lines()
            .next()
            .and_then(|l| l.split_once('x'))
            .and_then(|(w, h)| {
                Some((
                    w.trim().parse::<i32>().ok()?,
                    h.trim_end_matches(|c: char| !c.is_ascii_digit())
                        .parse::<i32>()
                        .ok()?,
                ))
            })
            .unwrap_or((1920, 1080));

        let mut mapping = OutputMapping::default();
        mapping.monitor = connector.clone();
        mapping.stable_identity = format!("drm:{connector}");
        mapping.bounds = Rect::new(x_cursor, 0, x_cursor + w, h);
        x_cursor += w;
        mapping.dpi = 96;
        mapping.refresh_numerator = 60_000;
        mapping.refresh_denominator = 1000;
        mapping.supported = true;
        mapping.primary = list.is_empty();
        mapping.source = list.len() as u32;
        mapping.target = list.len() as u32;
        mapping.adapter = 1;
        mapping.anchor = 1;
        mapping.shell_birth = 1;
        list.push(mapping);
    }
    Ok(list)
}

fn fallback_virtual_output() -> OutputMapping {
    OutputMapping {
        monitor: "WAYLAND-1".into(),
        stable_identity: "virtual:WAYLAND-1".into(),
        bounds: Rect::new(0, 0, 1920, 1080),
        dpi: 96,
        refresh_numerator: 60_000,
        refresh_denominator: 1000,
        supported: true,
        primary: true,
        adapter: 1,
        anchor: 1,
        shell_birth: 1,
        ..Default::default()
    }
}

fn sort_outputs(list: &mut [OutputMapping]) {
    list.sort_by(|a, b| {
        b.primary
            .cmp(&a.primary)
            .then_with(|| a.bounds.left.cmp(&b.bounds.left))
            .then_with(|| a.bounds.top.cmp(&b.bounds.top))
            .then_with(|| a.monitor.cmp(&b.monitor))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kscreen_json_dual_hidpi_and_filters_disabled() {
        let sample = r#"{
            "outputs": [
                {
                    "id": 1,
                    "name": "HDMI-A-1",
                    "uuid": "uuid-hdmi",
                    "connected": true,
                    "enabled": true,
                    "priority": 2,
                    "pos": { "x": 1920, "y": 0 },
                    "size": { "width": 2560, "height": 1440 },
                    "scale": 1.25,
                    "currentModeId": "m1",
                    "modes": [ { "id": "m1", "refreshRate": 144.0 } ]
                },
                {
                    "id": 2,
                    "name": "eDP-1",
                    "uuid": "uuid-edp",
                    "connected": true,
                    "enabled": true,
                    "priority": 1,
                    "pos": { "x": 0, "y": 0 },
                    "size": { "width": 1920, "height": 1080 },
                    "scale": 1.5,
                    "currentModeId": "m0",
                    "modes": [ { "id": "m0", "refreshRate": 60.0 } ]
                },
                {
                    "id": 3,
                    "name": "DP-2",
                    "connected": false,
                    "enabled": false,
                    "pos": { "x": 0, "y": 0 },
                    "size": { "width": 1920, "height": 1080 }
                }
            ]
        }"#;
        let mut parsed = parse_kscreen_json(sample).unwrap();
        assert_eq!(parsed.len(), 2);
        sort_outputs(&mut parsed);
        assert_eq!(parsed[0].monitor, "eDP-1");
        assert!(parsed[0].primary);
        assert_eq!(parsed[0].dpi, 144);
        assert_eq!(parsed[0].stable_identity, "kscreen:eDP-1:uuid-edp");

        assert_eq!(parsed[1].monitor, "HDMI-A-1");
        assert!(!parsed[1].primary);
        assert_eq!(parsed[1].bounds, Rect::new(1920, 0, 1920 + 2560, 1440));
        assert_eq!(parsed[1].refresh_numerator, 144_000);
        assert_eq!(parsed[1].dpi, 120);
    }
}
