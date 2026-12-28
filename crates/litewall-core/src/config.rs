use crate::json::Json;
use crate::settings::PlaybackSettings;
use crate::{Error, Result};

pub const MESSAGE_LIMIT: usize = 65536;

pub fn field(object: &Json, key: &str, fallback: &str) -> Result<String> {
    match object.get(key) {
        None => Ok(fallback.to_string()),
        Some(value) => {
            let text = value
                .as_str()
                .ok_or_else(|| Error::new(format!("invalid string {key}")))?;
            if text.len() > 4096 || text.contains('\0') || !is_valid_utf8(text) {
                return Err(Error::new(format!("invalid string {key}")));
            }
            Ok(text.to_string())
        }
    }
}

pub fn optional_string(object: &Json, key: &str) -> Result<String> {
    field(object, key, "")
}

pub fn keys(object: &Json, allowed: &[&str]) -> Result<()> {
    let map = object
        .as_object()
        .ok_or_else(|| Error::new("expected object"))?;
    for key in map.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(Error::new(format!("unknown field {key}")));
        }
    }
    Ok(())
}

pub const MAX_ASSIGNMENTS: usize = 8;

pub fn infer_media_kind(path: &str) -> &'static str {
    if crate::web_wallpaper::is_web_source_path(path) {
        return "web";
    }
    let ext = path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "gif" => "gif",
        "png" | "jpg" | "jpeg" | "bmp" | "webp" | "tif" | "tiff" => "image",
        _ => "video",
    }
}

pub fn fit_valid(fit: &str) -> Result<()> {
    if !matches!(fit, "fill" | "fit" | "stretch" | "center") {
        return Err(Error::new("fit must be fill, fit, stretch or center"));
    }
    Ok(())
}

pub fn monitor_mode_valid(mode: &str) -> Result<()> {
    if !matches!(mode, "per-monitor" | "duplicate" | "span") {
        return Err(Error::new(
            "monitor_mode must be per-monitor, duplicate or span",
        ));
    }
    Ok(())
}

pub fn rotation_valid(rotation: u16) -> Result<()> {
    if !matches!(rotation, 0 | 90 | 180 | 270) {
        return Err(Error::new("rotation must be 0, 90, 180 or 270"));
    }
    Ok(())
}

/// Computes normalized `[0..10_000]` source sub-crops for each monitor in Span mode
/// by first fitting `(src_w, src_h)` to the combined virtual desktop bounds using `fit`,
/// preventing uneven stretching or double-cropping on mixed landscape+portrait setups.
pub fn compute_span_crops_for_source(
    outputs: &[(u64, crate::coverage::Rect)],
    src_w: u32,
    src_h: u32,
    fit: &str,
) -> Vec<(u64, [i32; 4])> {
    if outputs.is_empty() {
        return Vec::new();
    }
    let mut v_left = i32::MAX;
    let mut v_top = i32::MAX;
    let mut v_right = i32::MIN;
    let mut v_bottom = i32::MIN;
    for &(_, b) in outputs {
        v_left = v_left.min(b.left);
        v_top = v_top.min(b.top);
        v_right = v_right.max(b.right);
        v_bottom = v_bottom.max(b.bottom);
    }
    let v_w = (i64::from(v_right) - i64::from(v_left)).max(1) as f64;
    let v_h = (i64::from(v_bottom) - i64::from(v_top)).max(1) as f64;

    // Visible normalized window inside the source canvas (0..1 on each axis)
    let (vis_x, vis_y, vis_w, vis_h) = if fit == "fill" && src_w > 0 && src_h > 0 {
        let src_ar = f64::from(src_w) / f64::from(src_h);
        let virt_ar = v_w / v_h;
        if src_ar > virt_ar {
            let w = (virt_ar / src_ar).clamp(0.01, 1.0);
            ((1.0 - w) * 0.5, 0.0, w, 1.0)
        } else {
            let h = (src_ar / virt_ar).clamp(0.01, 1.0);
            (0.0, (1.0 - h) * 0.5, 1.0, h)
        }
    } else {
        (0.0, 0.0, 1.0, 1.0)
    };

    outputs
        .iter()
        .map(|&(id, b)| {
            let rx0 = (f64::from(b.left) - f64::from(v_left)) / v_w;
            let ry0 = (f64::from(b.top) - f64::from(v_top)) / v_h;
            let rx1 = (f64::from(b.right) - f64::from(v_left)) / v_w;
            let ry1 = (f64::from(b.bottom) - f64::from(v_top)) / v_h;

            let l = ((vis_x + rx0 * vis_w) * 10_000.0).round().clamp(0.0, 9_999.0) as i32;
            let t = ((vis_y + ry0 * vis_h) * 10_000.0).round().clamp(0.0, 9_999.0) as i32;
            let r = ((vis_x + rx1 * vis_w) * 10_000.0)
                .round()
                .clamp(f64::from(l + 1), 10_000.0) as i32;
            let bt = ((vis_y + ry1 * vis_h) * 10_000.0)
                .round()
                .clamp(f64::from(t + 1), 10_000.0) as i32;
            (id, [l, t, r, bt])
        })
        .collect()
}

fn is_valid_utf8(text: &str) -> bool {
    // String input is always valid UTF-8 in Rust; reject lossy content that the
    // previous wide-character conversion would have refused.
    !text.contains('\u{FFFD}')
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputAssignment {
    pub monitor: String,
    pub path: String,
    pub poster: String,
    pub fit: String,
    pub rotation: u16,
    pub playlist: String,
    pub identity: String,
    pub settings: PlaybackSettings,
    pub playlist_index: usize,
}

impl Default for OutputAssignment {
    fn default() -> Self {
        Self {
            monitor: String::new(),
            path: String::new(),
            poster: String::new(),
            fit: "fill".into(),
            rotation: 0,
            playlist: String::new(),
            identity: String::new(),
            settings: PlaybackSettings::default(),
            playlist_index: 0,
        }
    }
}

impl OutputAssignment {
    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("monitor", self.monitor.clone())
            .set("path", self.path.clone())
            .set("poster", self.poster.clone())
            .set("fit", self.fit.clone())
            .set("rotation", f64::from(self.rotation))
            .set("settings", self.settings.json())
            .set("playlist", self.playlist.clone())
            .set("playlist_index", self.playlist_index as f64);
        if !self.identity.is_empty() {
            value.set("identity", self.identity.clone());
        }
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(
            value,
            &[
                "monitor",
                "path",
                "poster",
                "fit",
                "rotation",
                "settings",
                "playlist",
                "playlist_index",
                "identity",
            ],
        )?;
        let mut assignment = OutputAssignment {
            identity: field(value, "identity", "")?,
            monitor: field(value, "monitor", "")?,
            path: field(value, "path", "")?,
            poster: field(value, "poster", "")?,
            fit: field(value, "fit", "fill")?,
            playlist: field(value, "playlist", "")?,
            ..Default::default()
        };
        fit_valid(&assignment.fit)?;
        if let Some(rot) = value.get("rotation") {
            let n = rot
                .as_f64()
                .ok_or_else(|| Error::new("invalid rotation"))?;
            if !n.is_finite() || n != n.round() || !(0.0..=270.0).contains(&n) {
                return Err(Error::new("rotation must be 0, 90, 180 or 270"));
            }
            assignment.rotation = n as u16;
            rotation_valid(assignment.rotation)?;
        }
        if let Some(settings) = value.get("settings") {
            assignment.settings = PlaybackSettings::parse(settings)?;
        }
        if let Some(index) = value.get("playlist_index") {
            let number = index.as_f64().ok_or_else(|| Error::new("Playlist index"))?;
            if !(0.0..64.0).contains(&number) || number != number.floor() {
                return Err(Error::new("Playlist index"));
            }
            assignment.playlist_index = number as usize;
        }
        let is_video = infer_media_kind(&assignment.path) == "video";
        if assignment.monitor.is_empty()
            || assignment.path.is_empty()
            || (is_video && assignment.poster.is_empty())
        {
            return Err(Error::new("Output assignment identity/source/poster"));
        }
        Ok(assignment)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub kind: String,
    pub path: String,
    pub poster: String,
    pub fit: String,
    pub rotation: u16,
    pub monitor_mode: String,
    pub output: String,
    pub settings: PlaybackSettings,
    pub assignments: Vec<OutputAssignment>,
    pub active: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            kind: "none".into(),
            path: String::new(),
            poster: String::new(),
            fit: "fill".into(),
            rotation: 0,
            monitor_mode: "per-monitor".into(),
            output: String::new(),
            settings: PlaybackSettings::default(),
            assignments: Vec::new(),
            active: false,
        }
    }
}

impl Config {
    pub fn assignment(&self, monitor: &str) -> OutputAssignment {
        if let Some(found) = self.assignments.iter().find(|a| a.monitor == monitor) {
            return found.clone();
        }
        OutputAssignment {
            monitor: monitor.to_string(),
            path: self.path.clone(),
            poster: self.poster.clone(),
            fit: self.fit.clone(),
            rotation: self.rotation,
            playlist: String::new(),
            identity: String::new(),
            settings: self.settings.clone(),
            playlist_index: 0,
        }
    }

    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("schema", 1)
            .set("type", self.kind.clone())
            .set("path", self.path.clone())
            .set("poster", self.poster.clone())
            .set("fit", self.fit.clone())
            .set("rotation", f64::from(self.rotation))
            .set("monitor_mode", self.monitor_mode.clone());
        if !self.output.is_empty() {
            value.set("output", self.output.clone());
        }
        value
            .set("settings", self.settings.json())
            .set("active", self.active);
        if !self.assignments.is_empty() {
            let mut assignments = Json::array();
            for assignment in &self.assignments {
                assignments.push(assignment.json());
            }
            value.set("assignments", assignments);
        }
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(
            value,
            &[
                "schema",
                "type",
                "path",
                "poster",
                "fit",
                "rotation",
                "monitor_mode",
                "output",
                "settings",
                "assignments",
                "active",
            ],
        )?;
        let schema = value
            .get("schema")
            .and_then(Json::as_f64)
            .ok_or_else(|| Error::new("unsupported config schema"))?;
        if schema != 1.0 {
            return Err(Error::new("unsupported config schema"));
        }
        let mut config = Config {
            kind: field(value, "type", "")?,
            path: field(value, "path", "")?,
            poster: field(value, "poster", "")?,
            output: field(value, "output", "")?,
            fit: field(value, "fit", "fill")?,
            monitor_mode: field(value, "monitor_mode", "per-monitor")?,
            ..Default::default()
        };
        fit_valid(&config.fit)?;
        if let Some(rot) = value.get("rotation") {
            let n = rot
                .as_f64()
                .ok_or_else(|| Error::new("invalid rotation"))?;
            if !n.is_finite() || n != n.round() || !(0.0..=270.0).contains(&n) {
                return Err(Error::new("rotation must be 0, 90, 180 or 270"));
            }
            config.rotation = n as u16;
            rotation_valid(config.rotation)?;
        }
        monitor_mode_valid(&config.monitor_mode)?;
        if let Some(settings) = value.get("settings") {
            config.settings = PlaybackSettings::parse(settings)?;
        }
        if let Some(active) = value.get("active") {
            config.active = active
                .as_bool()
                .ok_or_else(|| Error::new("Active selection flag"))?;
        }
        if let Some(assignments) = value.get("assignments") {
            let array = assignments
                .as_array()
                .ok_or_else(|| Error::new("Output assignment bound"))?;
            if array.len() > MAX_ASSIGNMENTS {
                return Err(Error::new("Output assignment bound"));
            }
            let mut monitors = std::collections::BTreeSet::new();
            for item in array {
                let assignment = OutputAssignment::parse(item)?;
                if !monitors.insert(assignment.monitor.clone()) {
                    return Err(Error::new("Duplicate output assignment"));
                }
                config.assignments.push(assignment);
            }
        }
        if !matches!(config.kind.as_str(), "none" | "image" | "gif" | "video" | "web") {
            return Err(Error::new("unsupported wallpaper type"));
        }
        if config.kind != "none" && config.path.is_empty() {
            return Err(Error::new("path required"));
        }
        if config.kind == "video" && config.poster.is_empty() {
            return Err(Error::new("video poster required"));
        }
        Ok(config)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub verb: String,
    pub path: String,
    pub poster: String,
    pub fit: String,
    pub rotation: u16,
    pub monitor_mode: String,
    pub inject: String,
    pub output: String,
    pub identity: String,
    pub run_for: u32,
    pub settings: PlaybackSettings,
    pub assignments: Vec<OutputAssignment>,
    pub playlist: String,
    pub direction: i32,
    pub fix_fit: bool,
    pub payload: Json,
}

impl Default for Command {
    fn default() -> Self {
        Self {
            verb: "status".into(),
            path: String::new(),
            poster: String::new(),
            fit: "fill".into(),
            rotation: 0,
            monitor_mode: String::new(),
            inject: String::new(),
            output: String::new(),
            identity: String::new(),
            run_for: 0,
            settings: PlaybackSettings::default(),
            assignments: Vec::new(),
            playlist: String::new(),
            direction: 1,
            fix_fit: false,
            payload: Json::Null,
        }
    }
}

impl Command {
    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("command", self.verb.clone())
            .set("path", self.path.clone())
            .set("poster", self.poster.clone())
            .set("fit", self.fit.clone())
            .set("run_for", f64::from(self.run_for))
            .set("inject", self.inject.clone());
        if self.rotation != 0 || self.verb == "rotation" {
            value.set("rotation", f64::from(self.rotation));
        }
        if !self.monitor_mode.is_empty() {
            value.set("monitor_mode", self.monitor_mode.clone());
        }
        if !self.output.is_empty() {
            value.set("output", self.output.clone());
        }
        if !self.identity.is_empty() {
            value.set("identity", self.identity.clone());
        }
        if matches!(
            self.verb.as_str(),
            "settings" | "set-video" | "set-gif" | "set-image" | "set-web"
        ) {
            value.set("settings", self.settings.json());
        }
        if self.direction != 1 || self.verb == "hotkey" {
            value.set("direction", f64::from(self.direction));
        }
        if self.verb == "assign" {
            let mut assignments = Json::array();
            for assignment in &self.assignments {
                assignments.push(assignment.json());
            }
            value.set("assignments", assignments);
        }
        if !self.playlist.is_empty() {
            value.set("playlist", self.playlist.clone());
        }
        if self.fix_fit {
            value.set("fix_fit", true);
        }
        if !self.payload.is_null() {
            value.set("payload", self.payload.clone());
        }
        value
    }

    pub fn parse(raw: &str) -> Result<Self> {
        if raw.is_empty() || raw.len() > MESSAGE_LIMIT {
            return Err(Error::new("command size limit"));
        }
        let value = Json::parse(raw)
            .map_err(|error| Error::new(format!("invalid JSON command: {error}")))?;
        keys(
            &value,
            &[
                "command",
                "path",
                "poster",
                "fit",
                "rotation",
                "monitor_mode",
                "run_for",
                "inject",
                "output",
                "identity",
                "settings",
                "assignments",
                "playlist",
                "direction",
                "fix_fit",
                "payload",
            ],
        )?;
        let mut command = Command {
            verb: field(&value, "command", "")?,
            path: field(&value, "path", "")?,
            poster: field(&value, "poster", "")?,
            fit: field(&value, "fit", "fill")?,
            monitor_mode: field(&value, "monitor_mode", "")?,
            inject: field(&value, "inject", "")?,
            output: field(&value, "output", "")?,
            identity: field(&value, "identity", "")?,
            playlist: field(&value, "playlist", "")?,
            ..Default::default()
        };
        if let Some(rot) = value.get("rotation") {
            let n = rot
                .as_f64()
                .ok_or_else(|| Error::new("invalid rotation"))?;
            if !n.is_finite() || n != n.round() || !(0.0..=270.0).contains(&n) {
                return Err(Error::new("rotation must be 0, 90, 180 or 270"));
            }
            command.rotation = n as u16;
            rotation_valid(command.rotation)?;
        }
        if let Some(dir) = value.get("direction") {
            let n = dir.as_f64().ok_or_else(|| Error::new("invalid direction"))?;
            if !n.is_finite() || n != n.round() || !(-16.0..=16.0).contains(&n) {
                return Err(Error::new("invalid direction"));
            }
            command.direction = n as i32;
        }
        fit_valid(&command.fit)?;
        if !command.monitor_mode.is_empty() {
            monitor_mode_valid(&command.monitor_mode)?;
        }
        if let Some(fix) = value.get("fix_fit") {
            command.fix_fit = fix
                .as_bool()
                .ok_or_else(|| Error::new("invalid fix_fit flag"))?;
        }
        if let Some(settings) = value.get("settings") {
            command.settings = PlaybackSettings::parse(settings)?;
        }
        if let Some(payload) = value.get("payload") {
            command.payload = payload.clone();
        }
        if let Some(assignments) = value.get("assignments") {
            let array = assignments
                .as_array()
                .ok_or_else(|| Error::new("Output assignment bound"))?;
            if array.len() > MAX_ASSIGNMENTS {
                return Err(Error::new("Output assignment bound"));
            }
            let mut monitors = std::collections::BTreeSet::new();
            for item in array {
                let assignment = OutputAssignment::parse(item)?;
                if !monitors.insert(assignment.monitor.clone()) {
                    return Err(Error::new("Duplicate output assignment"));
                }
                command.assignments.push(assignment);
            }
        }
        if command.verb == "assign" && command.assignments.is_empty() {
            return Err(Error::new("Assignments required"));
        }
        const VERBS: &[&str] = &[
            "assign",
            "autostart",
            "playlist",
            "next",
            "previous",
            "hotkey",
            "set-video",
            "set-image",
            "set-gif",
            "set-web",
            "fit",
            "rotation",
            "monitor-mode",
            "settings",
            "pause",
            "resume",
            "stop",
            "restore",
            "status",
            "diagnostics",
            "start",
            "help",
            "register-startup",
            "unregister-startup",
            "query-startup",
            "taskbar-config",
            "taskbar-restore",
            "taskbar-hud-config",
            "taskbar-hud-restore",
            "start-menu-config",
            "start-menu-restore",
            "shell-panels-config",
            "shell-panels-restore",
            "explorer-config",
            "explorer-restore",
            "radial-config",
            "radial-open",
            "radial-close",
            "radial-toggle",
            "radial-capture",
            "widgets-config",
            "widgets-restore",
            "widgets-capture",
            "widget-preset-apply",
            "top-bar-config",
            "top-bar-restore",
            "cursor-config",
            "cursor-restore",
            "lock-screen-config",
            "lock-screen-activate",
            "lock-screen-dismiss",
            "lock-screen-sync-now",
            "lock-screen-service-install",
            "lock-screen-service-uninstall",
            "lock-screen-guard-reset",
        ];
        if !VERBS.contains(&command.verb.as_str()) && command.verb != "fix-fit" {
            return Err(Error::new("unknown command"));
        }
        if command.verb == "monitor-mode" && command.monitor_mode.is_empty() {
            return Err(Error::new("monitor_mode required"));
        }
        if let Some(limit) = value.get("run_for") {
            let number = limit
                .as_f64()
                .ok_or_else(|| Error::new("invalid bounded duration"))?;
            if !(0.0..=3600.0).contains(&number) || number != number.floor() {
                return Err(Error::new("invalid bounded duration"));
            }
            command.run_for = number as u32;
        }
        if matches!(
            command.verb.as_str(),
            "set-video" | "set-image" | "set-gif" | "set-web"
        ) && command.path.is_empty()
        {
            return Err(Error::new("asset required"));
        }
        if command.verb == "set-video" && command.poster.is_empty() {
            return Err(Error::new("select a representative --poster image"));
        }
        if !command.inject.is_empty() {
            return Err(Error::new("test injections disabled in production build"));
        }
        Ok(command)
    }
}

/// Parses the runtime command line into a command document. File-backed options
/// use the supplied reader so the core crate stays independent of the file system.
pub fn command_from_args(
    args: &[String],
    mut read: impl FnMut(&str) -> Result<Json>,
) -> Result<Command> {
    let mut command = Command::default();
    let mut verb_seen = false;
    let mut fit_seen = false;
    let mut fix_fit_flag = false;
    let mut index = 0;
    while index < args.len() {
        let key = args[index].clone();
        let value = |index: &mut usize| -> Result<String> {
            *index += 1;
            args.get(*index)
                .cloned()
                .ok_or_else(|| Error::new(format!("missing value for {key}")))
        };
        if key == "--assign-file" {
            if verb_seen {
                return Err(Error::new("one command required"));
            }
            verb_seen = true;
            command.verb = "assign".into();
            let file = value(&mut index)?;
            let parsed = read(&file)?;
            let array = parsed
                .as_array()
                .ok_or_else(|| Error::new("Assignment file array"))?;
            for item in array {
                command.assignments.push(OutputAssignment::parse(item)?);
            }
        } else if key == "--playlist-id" {
            command.playlist = value(&mut index)?;
        } else if key == "--poster" {
            command.poster = value(&mut index)?;
        } else if key == "--fit" {
            command.fit = value(&mut index)?;
            fit_seen = true;
        } else if key == "--rotation" {
            let text = value(&mut index)?;
            command.rotation = text
                .parse::<u16>()
                .map_err(|_| Error::new("rotation must be 0, 90, 180 or 270"))?;
            rotation_valid(command.rotation)?;
        } else if key == "--monitor-mode" {
            command.monitor_mode = value(&mut index)?;
        } else if key == "--fix-fit" {
            fix_fit_flag = true;
            command.fix_fit = true;
        } else if key == "--inject" {
            command.inject = value(&mut index)?;
        } else if key == "--output" {
            command.output = value(&mut index)?;
        } else if key == "--identity" {
            command.identity = value(&mut index)?;
        } else if key == "--settings-file" {
            let file = value(&mut index)?;
            command.settings = PlaybackSettings::parse(&read(&file)?)?;
        } else if key == "--payload-file" {
            let file = value(&mut index)?;
            command.payload = read(&file)?;
        } else if key == "--run-for" {
            let text = value(&mut index)?;
            let number: u32 = text.parse().map_err(|_| Error::new("invalid duration"))?;
            if number > 3600 || text.starts_with('-') || text.is_empty() {
                return Err(Error::new("invalid duration"));
            }
            command.run_for = number;
        } else {
            if verb_seen || !key.starts_with("--") {
                return Err(Error::new("one command required"));
            }
            command.verb = key[2..].to_string();
            verb_seen = true;
            if matches!(
                command.verb.as_str(),
                "set-video" | "set-image" | "set-gif" | "set-web"
            ) {
                command.path = value(&mut index)?;
            }
        }
        index += 1;
    }
    if !verb_seen {
        if !command.monitor_mode.is_empty() {
            command.verb = "monitor-mode".into();
        } else if fit_seen {
            command.verb = "fit".into();
        } else if fix_fit_flag {
            command.verb = "fix-fit".into();
            command.fix_fit = false;
        }
    }
    Command::parse(&command.json().dump())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taskbar_and_radial_commands_roundtrip_payload() {
        let mut cmd = Command::default();
        cmd.verb = "taskbar-config".into();
        let mut pl = Json::object();
        pl.set("enabled", true).set("style", "clear");
        cmd.payload = pl;
        let parsed = Command::parse(&cmd.json().dump()).unwrap();
        assert_eq!(parsed.verb, "taskbar-config");
        assert_eq!(parsed.payload.bool_field("enabled"), Some(true));

        let open = Command::parse(r#"{"command":"radial-toggle"}"#).unwrap();
        assert_eq!(open.verb, "radial-toggle");
        assert!(open.payload.is_null());

        let sm = Command::parse(
            r#"{"command":"start-menu-config","payload":{"enabled":true,"style":"glass","opacity":0}}"#,
        )
        .unwrap();
        assert_eq!(sm.verb, "start-menu-config");
        assert_eq!(sm.payload.bool_field("enabled"), Some(true));

        let sm_res = Command::parse(r#"{"command":"start-menu-restore"}"#).unwrap();
        assert_eq!(sm_res.verb, "start-menu-restore");

        let hud = Command::parse(
            r#"{"command":"taskbar-hud-config","payload":{"enabled":true,"cpu_unit":"ghz","ram_unit":"gb"}}"#,
        )
        .unwrap();
        assert_eq!(hud.verb, "taskbar-hud-config");
        assert_eq!(hud.payload.str_field("cpu_unit"), Some("ghz"));

        let hud_res = Command::parse(r#"{"command":"taskbar-hud-restore"}"#).unwrap();
        assert_eq!(hud_res.verb, "taskbar-hud-restore");

        let wgt = Command::parse(
            r#"{"command":"widgets-config","payload":{"enabled":true,"global_locked":false,"widgets":[]}}"#,
        )
        .unwrap();
        assert_eq!(wgt.verb, "widgets-config");
        assert_eq!(wgt.payload.bool_field("enabled"), Some(true));

        let wgt_res = Command::parse(r#"{"command":"widgets-restore"}"#).unwrap();
        assert_eq!(wgt_res.verb, "widgets-restore");

        let wgt_cap = Command::parse(
            r#"{"command":"widgets-capture","payload":{"dir":"C:\\Temp"}}"#,
        )
        .unwrap();
        assert_eq!(wgt_cap.verb, "widgets-capture");

        let rot = Command::parse(r#"{"command":"rotation","rotation":90,"output":"primary"}"#)
            .unwrap();
        assert_eq!(rot.verb, "rotation");
        assert_eq!(rot.rotation, 90);
        assert!(Command::parse(r#"{"command":"rotation","rotation":45}"#).is_err());

        let crops = compute_span_crops_for_source(
            &[
                (1, crate::coverage::Rect::new(0, 0, 1920, 1080)),
                (2, crate::coverage::Rect::new(1920, 0, 3000, 1920)),
            ],
            3840,
            2160,
            "fill",
        );
        assert_eq!(crops.len(), 2);
        assert!(crops[0].1[2] <= 10_000 && crops[1].1[2] <= 10_000);
        assert!(crops[0].1[0] < crops[1].1[0]);
    }
}
