//! Native Linux & KDE Plasma integration library for Lite Wallpaper.
//! Reuses `litewall-core` for platform-independent policy, config, playlists,
//! optimizer math, and output mapping while implementing KDE Plasma, KWin,
//! PipeWire/PulseAudio, XDG, and `/proc` telemetry natively.

pub mod audio_monitor;
pub mod autostart;
pub mod fileio;
pub mod hotkeys;
pub mod ipc;
pub mod kwin;
pub mod library;
pub mod media_jobs;
pub mod paths;
pub mod plasma;
pub mod system_events;
pub mod telemetry;
pub mod topology;
pub mod tray;
