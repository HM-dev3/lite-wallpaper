# Lite Wallpaper 3.0.1 — Release Notes

Bug-fix update built on 3.0.0 addressing Windows 11 Start Menu & Phone Link clipping, multi-monitor taskbar HUD collisions, Smart App Control fallback/activation resilience, and compatibility fixes (#10–#12, #17).

## Fixes in 3.0.1

- **Start Menu & Phone Link Clipping (#17):** Outer flex containers (`StartBlendedFlexFrame` / `FrameRoot`) are no longer width/height-clamped, monitor work-area DPI now queries the Start `CoreWindow` monitor directly, and the Phone Link companion sidebar is detected dynamically across DPIs and screen sizes.
- **Multi-Monitor Taskbar Live Stats HUD (#17):** `LiteWallpaper.TaskbarTap.dll` (v21) publishes exact per-monitor content, Widgets, and tray bounds so the Live Stats HUD never overlaps the Start button, Search box, or secondary-monitor clusters — trimming trailing metrics or hiding cleanly on crowded taskbars.
- **Smart App Control Resilience (#17):** Policy-blocked helper loads (`4551` / `1260` / `577` / `0xC0000428`) stop retrying immediately and fall back cleanly with honest status notes instead of leaving Start Menu or Taskbar half-broken. Added `Unblock-File` in `Install.ps1` and `InternalName` PE metadata across executables.
- **Single-Instance Activation & Tray Notice:** Opening Lite Wallpaper from the tray checks for an existing Studio window before spawning a process, retries window lookup during startup, and shows an actionable tray balloon if Windows Smart App Control blocks `LiteWallpaper.exe`.
- **Recent Compatibility Fixes (#10–#12):** Includes RustyFiles desktop/shell overlay compatibility (#10), radial wheel fullscreen & app-overlap auto-hide (#11), and vertical/portrait display detection across Duplicate, Per-Monitor, and Span modes (#12).

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (v21 / Start v15).
- `LiteWallpaper-3.0.1-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified portable package.

> **Smart App Control & unsigned binary notice:** Because official builds do not yet carry a paid Authenticode signature, Windows 11 Smart App Control in strict *On* mode may block unsigned executables. Verify SHA-256 checksums against `SHA256SUMS.txt` and run `--verify-payload` before installing; see `SECURITY.md`.
