use crate::paths::{self, LAUNCH_AGENT_LABEL};
use litewall_core::{Error, Result};
use std::fs;
use std::path::Path;
use std::process::Command;

pub fn is_autostart_enabled() -> bool {
    paths::launch_agent_file()
        .map(|p| p.is_file())
        .unwrap_or(false)
}

fn xml_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn build_launch_agent_plist(runtime_bin: &Path) -> String {
    let bin_escaped = xml_escape(&runtime_bin.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LAUNCH_AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{bin_escaped}</string>
        <string>--autostart</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
    <key>EnvironmentVariables</key>
    <dict>
        <key>MallocSpaceEfficient</key>
        <string>1</string>
    </dict>
</dict>
</plist>
"#
    )
}

pub fn set_autostart_enabled(enabled: bool) -> Result<()> {
    let plist_path = paths::launch_agent_file()?;
    if enabled {
        let runtime_bin = paths::find_runtime_binary()
            .ok_or_else(|| Error::new("Could not locate LiteWallpaperRuntime binary"))?;
        if let Some(parent) = plist_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| Error::new(format!("LaunchAgents dir: {e}")))?;
        }
        let body = build_launch_agent_plist(&runtime_bin);
        fs::write(&plist_path, body)
            .map_err(|e| Error::new(format!("Write LaunchAgent plist: {e}")))?;
        let _ = Command::new("launchctl")
            .args(["load", "-w"])
            .arg(&plist_path)
            .status();
    } else if plist_path.is_file() {
        let _ = Command::new("launchctl")
            .args(["unload", "-w"])
            .arg(&plist_path)
            .status();
        let _ = fs::remove_file(&plist_path);
    }
    Ok(())
}
