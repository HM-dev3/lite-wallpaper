use crate::policy::{
    APP_RULE, DESKTOP_COVERED, DISPLAY_OFF, FOCUSED_APP, FULLSCREEN, LOCKED, PAUSED, REMOTE,
    RESOURCE_PRESSURE, SAVER, STOPPING, SUSPENDING,
};

#[derive(Debug, Clone, Default)]
pub struct BlockerInput {
    pub gates: u32,
    pub dynamic: bool,
    pub waiting_desktop: bool,
    pub unresolved_display: bool,
    pub unsupported_display: bool,
    pub poster_verified: bool,
    pub failure: String,
    /// Empty when the desktop-wide Windows wallpaper position permits per-output
    /// posters. Otherwise a specific, actionable sentence.
    pub wallpaper_position: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocker {
    pub code: &'static str,
    pub text: String,
}

/// The first blocking state actually present, with a sentence a user can act on.
pub fn playback_blocker(input: &BlockerInput) -> Blocker {
    let g = input.gates;
    if input.unresolved_display {
        return Blocker {
            code: "display-unresolved",
            text: "The selected display is not currently attached or could not be matched. Choose a display and press Apply.".into(),
        };
    }
    if g & RESOURCE_PRESSURE != 0 {
        return Blocker {
            code: "low-memory",
            text: "Windows reports low memory, so the static wallpaper is shown. Motion resumes automatically when memory frees up, or press Apply to retry now.".into(),
        };
    }
    if input.waiting_desktop {
        return Blocker {
            code: "waiting-desktop",
            text: "Waiting for Windows to finish loading the desktop.".into(),
        };
    }
    if g & LOCKED != 0 {
        return Blocker {
            code: "session-locked",
            text: "The Windows session is signing in or locked. Motion starts when the desktop is unlocked.".into(),
        };
    }
    if g & PAUSED != 0 {
        return Blocker {
            code: "paused",
            text: "Paused by you. Press Resume to continue.".into(),
        };
    }
    if g & FULLSCREEN != 0 {
        return Blocker {
            code: "fullscreen",
            text: "A full-screen or maximized app is in front (Preferences \u{2192} Fullscreen policy).".into(),
        };
    }
    if g & APP_RULE != 0 {
        return Blocker {
            code: "app-rule",
            text: "Paused while a configured app is in front (Preferences \u{2192} Pause on apps).".into(),
        };
    }
    if g & FOCUSED_APP != 0 {
        return Blocker {
            code: "focused-app",
            text: "Paused while another app has focus (Preferences \u{2192} Focus policy).".into(),
        };
    }
    if g & DESKTOP_COVERED != 0 {
        return Blocker {
            code: "covered",
            text: "The desktop is covered by windows, so no frames are drawn.".into(),
        };
    }
    if g & SAVER != 0 {
        return Blocker {
            code: "power",
            text: "Paused by the battery / Energy Saver policy (Preferences \u{2192} Power)."
                .into(),
        };
    }
    if g & (SUSPENDING | REMOTE | DISPLAY_OFF | STOPPING) != 0 {
        return Blocker {
            code: "system",
            text: "Windows is sleeping, the display is off, or this is a remote session.".into(),
        };
    }
    if input.unsupported_display {
        return Blocker {
            code: "unsupported-display",
            text: "This display is not supported for motion (HDR/color management, size limit, or clone mode).".into(),
        };
    }
    if !input.dynamic && !input.wallpaper_position.is_empty() {
        return Blocker {
            code: "wallpaper-position",
            text: input.wallpaper_position.clone(),
        };
    }
    if !input.dynamic {
        return Blocker {
            code: "static-fallback",
            text: if input.failure.is_empty() {
                "Showing the static wallpaper; the video could not start.".into()
            } else {
                format!("Showing the static wallpaper: {}", input.failure)
            },
        };
    }
    Blocker {
        code: "",
        text: String::new(),
    }
}
