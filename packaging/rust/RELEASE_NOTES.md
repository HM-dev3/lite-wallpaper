# Lite Wallpaper 2.1.0 — Release Notes

Pure native Rust (`Win32 + Direct3D 11 + Media Foundation + WASAPI + Direct2D`) live wallpaper engine compiled with the static MSVC C runtime (`LiteWallpaper.exe` and `LiteWallpaper.Runtime.exe`) — zero C++ dependencies, zero external DLLs, zero WebView/Electron overhead.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D control app (3 aligned pages: **Wallpaper**, **Playlists**, **Preferences**). Exits completely when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper runtime (hardware DXVA NV12 & D3D11 BGRA pipeline, DXGI flip swapchains, occlusion coverage governor, WASAPI audio, system tray, Task Scheduler `--autostart`).
- `LiteWallpaper-2.1.0-Setup.exe` — Guided monochrome Setup Wizard embedding the SHA-256 verified portable package, customizable install directory, shortcut toggles, and shell icon-cache refresh.

## Highlights in 2.1.0

- **Linux KDE Plasma is here:** Native Linux port for KDE Plasma 6 / 5 (Wayland + X11) with the same pure-Rust core, the monochrome studio UI, KGlobalAccel hotkeys, PipeWire/PulseAudio auto-mute and a tray icon. Ships as a Debian/Ubuntu `.deb` and a portable `.tar.gz` (x86_64). **Note:** due to limited resources the Linux version has not been tested as thoroughly as Windows; we would appreciate your feedback via GitHub Issues.
- **Built-in update notifications (Windows):** The runtime checks GitHub Releases at startup and every 6 hours using the built-in WinHTTP stack (no extra dependencies). A new version shows a one-time tray notification, an "Update available" tray menu item, and a small glowing `Update X.Y ↗` pill in the studio header. Nothing is downloaded or installed automatically.
- **Faster previews, less memory:** Wallpaper previews load about 17× faster and use about 97% less preview RAM compared with 2.0.0.
- **Cold start in about 37 ms** (37.44 ms median measured on the Linux runtime).
- **New and improved controls:** Global hotkeys, per-app smart pause (pause wallpaper when chosen apps are in front), light/dark auto-switch by time of day, and cleaner synchronized audio.
- **Bug fixes:** Community-reported issues #1–#5 and other Windows/Linux audio, setup and policy problems resolved.
- **Version display:** The studio sidebar now shows the real build version (`2.1`) taken from the build identity instead of a hard-coded label.

Everything from 2.0.0 is retained: pure-Rust Win32 + Direct3D 11 + Media Foundation + Direct2D, hardware DXVA decode, `Fill`/`Fit`/`Stretch`/`Center` framing, `Per-Monitor`/`Duplicate`/`Span`, FPS caps, speed `0.10×`–`4.00×`, hardware color controls, WASAPI audio and occlusion-based auto-pause.