//! Platform-independent product logic shared by the runtime, the control app
//! and the regression suites. No Windows API is used here.

pub mod adapter_domains;
pub mod adaptive;
pub mod admission;
pub mod blocker;
pub mod build;
pub mod config;
pub mod coverage;
pub mod cursor;
pub mod error;
pub mod gpu_guard;
pub mod host;
pub mod ipc;
pub mod json;
pub mod library_logic;
pub mod lock_screen;
pub mod optimizer;
pub mod output_policy;
pub mod output_selection;
pub mod output_topology;
pub mod playlist;
pub mod policy;
pub mod poster;
pub mod presenters;
pub mod producer;
pub mod radial;
pub mod resource_gate;
pub mod restore_journal;
pub mod session_gate;
pub mod settings;
pub mod setup;
pub mod sha256;
pub mod speed;
pub mod start_menu;
pub mod startup_mapping;
pub mod startup_trace;
pub mod status;
pub mod taskbar;
pub mod taskbar_hud;
pub mod time;
pub mod top_bar;
pub mod trace;
pub mod traits;
pub mod updates;
pub mod web_wallpaper;
pub mod widgets;

pub use config::{Command, Config, OutputAssignment};
pub use error::Error;
pub use json::Json;
pub use result::Result;

mod result {
    pub type Result<T> = std::result::Result<T, crate::Error>;
}

/// Monotonic microseconds used by admission, coverage and media deadlines.
pub fn now_us() -> i64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let epoch = EPOCH.get_or_init(Instant::now);
    epoch.elapsed().as_micros() as i64
}
