//! Windows platform layer. Unsafe API calls stay here; callers receive RAII
//! handles, checked results and plain data.

pub mod coverage;
pub mod cursor;
pub mod d2d_shared;
pub mod desktop;
pub mod dpi;
pub mod error;
pub mod event_hooks;
pub mod fileio;
pub mod gpu_shared;
pub mod handles;
pub mod hotkeys;
pub mod icon;
pub mod imaging;
pub mod ipc;
pub mod lock_screen;
pub mod lock_service;
pub mod mapping;
pub mod paths;
pub mod process;
pub mod qos;
pub mod radial;
pub mod session;
pub mod shell_icons;
pub mod start_menu;
pub mod startup_task;
pub mod strings;
pub mod taskbar;
pub mod taskbar_hud;
pub mod telemetry;
pub mod top_bar;
pub mod tray;
pub mod trigger;
pub mod uninstall;
pub mod updates;
pub mod wallpaper;
pub mod webview;
pub mod widget_providers;
pub mod widget_providers_v4;
pub mod widget_render;
pub mod widgets;

pub use error::{check_hr, hr, last_error, require, win32_error};
pub use handles::{Event, OwnedHandle};
pub use strings::{to_utf8, to_wide};
