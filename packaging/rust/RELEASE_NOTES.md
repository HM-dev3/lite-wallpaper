# Lite Wallpaper 3.0.2 — Release Notes

Bug-fix update built on 3.0.1 resolving live video & static image startup failures when Windows blocks static wallpaper verification (#16), fixing the black Windows 10 taskbar across all glass styles, and clarifying Windows 11-only Start Menu controls (#19).

## Fixes in 3.0.2

- **Live Video & Image Startup (#16):** Live Direct3D 11 / DirectComposition playback now attaches independently even when Windows rejects static wallpaper verification (Spotlight, Slideshow, Span, or Group Policy). Managed posters moved from `Pictures\LiteWallpaper` (often locked by OneDrive / Controlled Folder Access) to `%LOCALAPPDATA%\LiteWallpaper\posters`, with `PerMonitorV2` DPI, `IDesktopWallpaper::Enable(true)`, async readback retries, single-monitor `SystemParametersInfoW` fallback, and normalized Unicode path matching.
- **Windows 10 Taskbar Glass Styles (#19):** Replaced the `ACCENT_DISABLED` fallback (which caused a solid black taskbar for `Shelf`, `Pill`, `Islands`, and `Prism`) with monochrome Windows 10 acrylic glass (`ACCENT_ENABLE_ACRYLICBLURBEHIND` with non-zero alpha on build >= 17134). Added Start-button-safe `<= 4` DIP margin clamping, fullscreen reset, `SWP_FRAMECHANGED`/`RedrawWindow` restore repainting, and a lightweight 500ms keep-alive reapply against Explorer resets.
- **Windows 10 Start Menu Clarity (#19):** Disabled and unchecked custom Start Menu controls in Studio on Windows 10 with the clear note *"Windows 11 required · Native Windows 10 Start Menu is kept"*.
- **Includes All 3.0.1 Fixes (#10–#12, #17):** Retains Start Menu & Phone Link clipping fixes, multi-monitor Taskbar Live Stats HUD bounds, Smart App Control policy-block fallback & activation retries, RustyFiles compatibility, radial wheel auto-hide, and vertical/portrait display detection.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (v21 / Start v15).
- `LiteWallpaper-3.0.2-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified portable package.

> **Smart App Control & unsigned binary notice:** Because official builds do not yet carry a paid Authenticode signature, Windows 11 Smart App Control in strict *On* mode may block unsigned executables. Verify SHA-256 checksums against `SHA256SUMS.txt` and run `--verify-payload` before installing; see `SECURITY.md`.
