# Lite Wallpaper 2.0.0 — Release Notes

Pure native Rust (`Win32 + Direct3D 11 + Media Foundation + WASAPI + Direct2D`) live wallpaper engine compiled with the static MSVC C runtime (`LiteWallpaper.exe` and `LiteWallpaper.Runtime.exe`) — zero C++ dependencies, zero external DLLs, zero WebView/Electron overhead.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D control app (3 aligned pages: **Wallpaper**, **Playlists**, **Preferences**). Exits completely when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper runtime (hardware DXVA NV12 & D3D11 BGRA pipeline, DXGI flip swapchains, occlusion coverage governor, WASAPI audio, system tray, Task Scheduler `--autostart`).
- `LiteWallpaper-2.0.0-Setup.exe` — Guided monochrome Setup Wizard embedding the SHA-256 verified portable package, customizable install directory, shortcut toggles, and shell icon-cache refresh.

## Highlights in 2.0.0

- **New sculpted monochrome prism brand (`256px`..`16px`):** Uncompressed 32-bit BGRA Win32 multi-resolution `.ico` applied consistently across Explorer, Start Menu, taskbar, Task Manager (`WNDCLASSEXW` + runtime tray + `SetupWizard`), and Shell icon cache flush (`SHChangeNotify` + `ie4uinit.exe -show`).
- **Pure monochrome architectural UI redesign:** Clean 2-column alignment across all views, zero diagnostics clutter, focused transport bar, and responsive layout from `1100×660` up to 4K DPI.
- **Root-cause runtime self-healing fixes:**
  - Active `DXGI_STATUS_OCCLUDED` recovery probe (`test_occlusion()` every 500ms while occluded) + immediate wake signal on presentation change — eliminates permanent desktop freeze after fullscreen/lock transitions.
  - Stale async Media Foundation `OnReadSample` guard preventing decoder `source.pending` stalls.
  - Windows 11 `raised-progman` Z-order/visibility self-healing (`DesktopHost::ensure_attached()`).
  - Unified bounded exponential auto-recovery ladder (`250ms`–`30s`) across all runtime error/fallback paths.
- **Full format & workflow coverage:** Hardware NV12 video + `D3D11_USAGE_DEFAULT` (`BindFlags: 0`) BGRA path for animated GIFs and up to 8K stills (`--preview` COM-initialized for images), `Fill`/`Fit`/`Stretch`/`Center` framing, `Per-Monitor`/`Duplicate`/`Span`, FPS caps (`Native`/`30`/`60`/`120`), speed (`0.10×`–`4.00×`), hardware color controls, and WASAPI audio with auto-mute policies.
