//! Native KDE Plasma 6 & 5 desktop integration via D-Bus evaluateScript,
//! plus persistent restore journal and zero-polling runtime state publication.

use crate::{fileio, paths};
use litewall_core::{Error, Json, Result};
use std::path::Path;
use std::process::Command;

pub const PLASMA_PLUGIN_ID: &str = "com.hasib.litewallpaper";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlasmaInfo {
    pub major_version: u8,
    pub session_type: String,
    pub dbus_available: bool,
    pub plugin_installed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlasmaAttachResult {
    pub attached_containments: usize,
    pub mode: String,
    pub detail: String,
}

pub fn detect_plasma_version() -> PlasmaInfo {
    let session_type = std::env::var("XDG_SESSION_TYPE")
        .unwrap_or_else(|_| "unknown".into())
        .to_ascii_lowercase();

    let dbus_available = evaluate_plasma_script("desktops().length").is_ok();
    let plugin_installed = find_installed_plugin_dir().is_some();

    let env_major = std::env::var("KDE_SESSION_VERSION")
        .ok()
        .and_then(|v| v.trim().parse::<u8>().ok())
        .unwrap_or(0);

    let major_version = if env_major > 0 {
        env_major
    } else if dbus_available {
        let version_output = Command::new("plasmashell")
            .arg("--version")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default();
        parse_plasma_major(&version_output).unwrap_or(0)
    } else {
        0
    };

    PlasmaInfo {
        major_version,
        session_type,
        dbus_available,
        plugin_installed,
    }
}

pub fn parse_plasma_major(version_text: &str) -> Option<u8> {
    for tok in version_text.split_whitespace() {
        if let Some(first) = tok.split('.').next() {
            if let Ok(major) = first.parse::<u8>() {
                if (5..=7).contains(&major) {
                    return Some(major);
                }
            }
        }
    }
    None
}

pub fn find_installed_plugin_dir() -> Option<std::path::PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(data) = std::env::var("XDG_DATA_HOME") {
        if !data.is_empty() {
            candidates.push(Path::new(&data).join("plasma/wallpapers").join(PLASMA_PLUGIN_ID));
        }
    }
    if let Some(home) = dirs_next::home_dir() {
        candidates.push(home.join(".local/share/plasma/wallpapers").join(PLASMA_PLUGIN_ID));
    }
    candidates.push(Path::new("/usr/share/plasma/wallpapers").join(PLASMA_PLUGIN_ID));
    candidates.push(Path::new("/usr/local/share/plasma/wallpapers").join(PLASMA_PLUGIN_ID));
    candidates.into_iter().find(|p| p.join("metadata.json").is_file())
}

fn evaluate_plasma_script(script: &str) -> Result<String> {
    let conn = zbus::blocking::Connection::session()
        .map_err(|e| Error::new(format!("Session D-Bus: {e}")))?;
    let proxy = zbus::blocking::Proxy::new(
        &conn,
        "org.kde.plasmashell",
        "/PlasmaShell",
        "org.kde.PlasmaShell",
    )
    .map_err(|e| Error::new(format!("PlasmaShell D-Bus proxy: {e}")))?;

    // PlasmaShell::evaluateScript returns string (Plasma 5/6); accept unit or String.
    match proxy.call::<_, _, String>("evaluateScript", &(script,)) {
        Ok(out) => Ok(out),
        Err(_) => {
            proxy
                .call::<_, _, ()>("evaluateScript", &(script,))
                .map_err(|e| Error::new(format!("PlasmaShell.evaluateScript: {e}")))?;
            Ok(String::new())
        }
    }
}

fn js_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn build_snapshot_script() -> &'static str {
    r#"
var result = [];
var ds = desktops();
for (var i = 0; i < ds.length; i++) {
    var d = ds[i];
    d.currentConfigGroup = ["Wallpaper", d.wallpaperPlugin, "General"];
    var img = d.readConfig("Image", "");
    result.push(i + "|" + d.wallpaperPlugin + "|" + String(img));
}
print(result.join("\n"));
"#
}

pub fn build_activate_script(state_file: &Path, screens: &[String]) -> String {
    let escaped_state = js_escape(&state_file.to_string_lossy());
    let screens_js: Vec<String> = screens
        .iter()
        .map(|s| format!("\"{}\"", js_escape(s)))
        .collect();
    let screens_array = screens_js.join(", ");
    format!(
        r#"
var screens = [{screens_array}];
var ds = desktops();
var attached = 0;
for (var i = 0; i < ds.length; i++) {{
    var d = ds[i];
    d.wallpaperPlugin = "{plugin}";
    d.currentConfigGroup = ["Wallpaper", "{plugin}", "General"];
    d.writeConfig("stateFile", "{escaped_state}");
    var screenLabel = (i < screens.length) ? screens[i] : (screens.length > 0 ? screens[0] : "*");
    d.writeConfig("screenName", screenLabel);
    d.reloadConfig();
    attached++;
}}
print("ATTACHED=" + attached);
"#,
        plugin = PLASMA_PLUGIN_ID
    )
}

pub fn build_restore_script(entries: &[(usize, String, String)]) -> String {
    let mut lines = String::from("var ds = desktops();\nvar restored = 0;\n");
    for (idx, plugin, image) in entries {
        let plug = if plugin.is_empty() || plugin == PLASMA_PLUGIN_ID {
            "org.kde.image"
        } else {
            plugin.as_str()
        };
        lines.push_str(&format!(
            "if ({idx} < ds.length) {{\n  var d = ds[{idx}];\n  d.wallpaperPlugin = \"{plug}\";\n",
            plug = js_escape(plug)
        ));
        if !image.is_empty() {
            lines.push_str(&format!(
                "  d.currentConfigGroup = [\"Wallpaper\", \"{plug}\", \"General\"];\n  d.writeConfig(\"Image\", \"{img}\");\n",
                plug = js_escape(plug),
                img = js_escape(image)
            ));
        }
        lines.push_str("  d.reloadConfig();\n  restored++;\n}\n");
    }
    lines.push_str("print(\"RESTORED=\" + restored);\n");
    lines
}

pub fn parse_snapshot_lines(raw: &str) -> Vec<(usize, String, String)> {
    let mut rows = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(3, '|');
        let Some(idx_s) = parts.next() else { continue };
        let Some(plug) = parts.next() else { continue };
        let img = parts.next().unwrap_or("");
        if let Ok(idx) = idx_s.parse::<usize>() {
            rows.push((idx, plug.to_string(), img.to_string()));
        }
    }
    rows
}

pub fn snapshot_original_wallpapers_if_needed() -> Result<()> {
    let journal_path = paths::restore_journal_file()?;
    if journal_path.is_file() {
        return Ok(());
    }
    let output = evaluate_plasma_script(build_snapshot_script())?;
    let parsed = parse_snapshot_lines(&output);
    let mut array = Json::array();
    for (idx, plugin, image) in parsed {
        if plugin == PLASMA_PLUGIN_ID {
            continue;
        }
        let mut row = Json::object();
        row.set("containment", idx as f64)
            .set("plugin", plugin)
            .set("image", image);
        array.push(row);
    }
    fileio::write_json(&journal_path, &array)
}

pub fn activate_plasma_wallpaper(screens: &[String], state_file: &Path) -> Result<PlasmaAttachResult> {
    let _ = snapshot_original_wallpapers_if_needed();
    let script = build_activate_script(state_file, screens);
    let reply = evaluate_plasma_script(&script)?;
    let attached = reply
        .lines()
        .find_map(|l| l.trim().strip_prefix("ATTACHED="))
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or_else(|| screens.len().max(1));
    Ok(PlasmaAttachResult {
        attached_containments: attached,
        mode: "plasma-wallpaper-plugin".into(),
        detail: reply.trim().to_string(),
    })
}

pub fn restore_original_wallpapers() -> Result<Json> {
    let journal_path = paths::restore_journal_file()?;
    let mut summary = Json::object();
    let entries = if journal_path.is_file() {
        let val = fileio::read_json(&journal_path, fileio::MESSAGE_LIMIT)?;
        let arr = val.as_array().cloned().unwrap_or_default();
        arr.into_iter()
            .filter_map(|row| {
                let idx = row.num_field("containment")?.round() as usize;
                let plugin = row.str_field("plugin")?.to_string();
                let image = row.str_field("image").unwrap_or("").to_string();
                Some((idx, plugin, image))
            })
            .collect::<Vec<_>>()
    } else {
        vec![(0usize, "org.kde.image".to_string(), String::new())]
    };
    let count = entries.len();
    let script = build_restore_script(&entries);
    match evaluate_plasma_script(&script) {
        Ok(out) => {
            if journal_path.is_file() {
                let _ = std::fs::remove_file(&journal_path);
            }
            summary
                .set("ok", true)
                .set("restored", count as f64)
                .set("pending", 0)
                .set("detail", out.trim().to_string());
        }
        Err(e) => {
            summary
                .set("ok", false)
                .set("restored", 0)
                .set("pending", count as f64)
                .set("error", e.to_string());
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plasma_script_generation_and_snapshot_parsing() {
        assert_eq!(parse_plasma_major("plasmashell 6.6.5\n"), Some(6));
        assert_eq!(parse_plasma_major("plasmashell 5.27.11\n"), Some(5));
        assert_eq!(parse_plasma_major("unknown"), None);

        let snap = "0|org.kde.image|file:///usr/share/wallpapers/breeze.png\n1|org.kde.slideshow|\n";
        let rows = parse_snapshot_lines(snap);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, 0);
        assert_eq!(rows[0].1, "org.kde.image");
        assert!(rows[0].2.contains("breeze.png"));

        let act = build_activate_script(
            Path::new("/run/user/1000/lite-wallpaper/wallpaper-state.json"),
            &["eDP-1".into(), "HDMI-A-1".into()],
        );
        assert!(act.contains(PLASMA_PLUGIN_ID));
        assert!(act.contains("eDP-1"));
        assert!(act.contains("HDMI-A-1"));

        let rst = build_restore_script(&rows);
        assert!(rst.contains("org.kde.image"));
        assert!(rst.contains("breeze.png"));
    }
}
