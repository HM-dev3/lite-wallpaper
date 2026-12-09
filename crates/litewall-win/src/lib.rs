//! Windows platform layer. Unsafe API calls stay here; callers receive RAII
//! handles, checked results and plain data.

pub mod coverage;
pub mod desktop;
pub mod error;
pub mod event_hooks;
pub mod fileio;
pub mod handles;
pub mod hotkeys;
pub mod icon;
pub mod imaging;
pub mod ipc;
pub mod mapping;
pub mod paths;
pub mod process;
pub mod qos;
pub mod session;
pub mod startup_task;
pub mod strings;
pub mod tray;
pub mod updates;
pub mod wallpaper;

pub use error::{check_hr, hr, last_error, require, win32_error};
pub use handles::{Event, OwnedHandle};
pub use strings::{to_utf8, to_wide};
