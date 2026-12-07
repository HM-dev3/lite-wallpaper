use crate::json::Json;
use crate::policy::{
    APP_RULE, DESKTOP_COVERED, DISPLAY_OFF, FOCUSED_APP, FULLSCREEN, LOCKED, PAUSED, REMOTE,
    RESOURCE_PRESSURE, SAVER, STOPPING, SUSPENDING,
};

fn has(row: &Json, key: &str) -> bool {
    row.get(key).and_then(Json::as_bool).unwrap_or(false)
}

pub fn output_status(row: &Json, mask: u32, restoring: bool) -> &'static str {
    if mask & RESOURCE_PRESSURE != 0 {
        return "Static fallback: low memory";
    }
    if has(row, "waiting_desktop") {
        return "Waiting for desktop";
    }
    if mask & PAUSED != 0 {
        return "Paused";
    }
    if has(row, "policy_released") || mask & FULLSCREEN != 0 {
        return "Suspended: fullscreen / maximized";
    }
    if mask & APP_RULE != 0 {
        return "Suspended: app rule";
    }
    if mask & FOCUSED_APP != 0 {
        return "Suspended: focused app";
    }
    if mask & DESKTOP_COVERED != 0 {
        return "Suspended: covered";
    }
    if mask & SAVER != 0 {
        return "Suspended: power";
    }
    if mask & (SUSPENDING | REMOTE | LOCKED | DISPLAY_OFF | STOPPING) != 0 {
        return "Suspended: system";
    }
    if has(row, "presentation_blocked") {
        return "Suspended: display";
    }
    if !has(row, "dynamic") {
        if row.get("fallback_reason").and_then(Json::as_str) == Some("unsupported display") {
            return "Static fallback: unsupported display";
        }
        if row.get("blocker").and_then(Json::as_str) == Some("wallpaper-position") {
            return "Static: Windows fit is Span";
        }
        return if has(row, "poster_verified") {
            "Static fallback"
        } else {
            "Error"
        };
    }
    if mask != 0 || !has(row, "ready") || !has(row, "presenting") {
        return if restoring {
            "Restoring wallpaper"
        } else {
            "Starting wallpaper"
        };
    }
    if has(row, "power_reduced") {
        "Reducing activity"
    } else {
        "Playing"
    }
}

/// Strips raw internal HRESULT=/Win32= numeric suffixes while preserving any
/// actionable plain-language hint appended by media error mapping.
pub fn format_control_error(mut message: String) -> String {
    fn strip(message: &mut String, marker: &str, generic_suffix: &str) {
        let Some(pos) = message.find(marker) else {
            return;
        };
        let digits = pos + marker.len();
        let end = message[digits..]
            .find(|c: char| !c.is_ascii_digit())
            .map(|offset| digits + offset);
        let prefix = message[..pos].trim_end();
        let suffix = match end {
            Some(end) => message[end..].trim_start(),
            None => "",
        };
        *message = if !suffix.is_empty() {
            if prefix.is_empty() {
                suffix.to_string()
            } else {
                format!("{prefix}: {suffix}")
            }
        } else if prefix.is_empty() {
            generic_suffix.trim_start_matches('.').trim().to_string()
        } else {
            format!("{prefix}{generic_suffix}")
        };
    }
    strip(
        &mut message,
        " HRESULT=",
        ". Try again or choose another video.",
    );
    strip(
        &mut message,
        "HRESULT=",
        ". Try again or choose another video.",
    );
    strip(&mut message, " Win32=", ".");
    strip(&mut message, "Win32=", ".");
    message
}
