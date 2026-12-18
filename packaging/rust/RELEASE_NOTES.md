# Lite Wallpaper 3.0.0 — Release Notes

Pure native Rust (`Win32 + Direct3D 11 + Media Foundation + WASAPI + Direct2D`) live wallpaper engine compiled with the static MSVC C runtime (`LiteWallpaper.exe`, `LiteWallpaper.Runtime.exe`, and `LiteWallpaper.TaskbarTap.dll`) — zero C++ dependencies, zero external runtime DLLs, zero WebView/Electron overhead.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app across 5 aligned pages (**Wallpaper**, **Playlists**, **Preferences**, **Desktop**, **Widgets**), featuring the interactive **"What's New & Fixed"** update changelog modal. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime (Adaptive Hardware Engine, pre-unlock frame-0 priming, smooth GPU crossfade shaders, Desktop Tools, 31 Desktop Widgets, WASAPI audio, occlusion governor, system tray, Task Scheduler `--autostart`).
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (with full PE `VERSIONINFO` resources) for Taskbar & Start Menu glass/prism styling with safe width clamping across small displays.
- `LiteWallpaper-3.0.0-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified portable package with in-process `.NET` verification/ACLs (zero child `icacls` or hidden PowerShell spawns).

## Highlights in 3.0.0

- **Adaptive Hardware Efficiency Engine & Pre-Unlock Priming:** Closed-loop `AdaptiveGovernor` adapts render resolution and HUD telemetry cadence automatically on older CPUs/iGPUs (`Auto / Eco / Quality / Custom`) while keeping your live wallpaper ready behind the lock screen before logon unlock.
- **Desktop Tools & 31 Native Widgets (#11):** Custom Glass/Shelf/Clear Taskbar, Translucent Start Menu, Live CPU/RAM/GPU/NET/SSD Taskbar HUD, 31 Direct2D Desktop Widgets, and Liquid-Glass Radial App Wheel defaulting to **This PC**, **Browser**, **Task Manager**, **Drive D**, and **Settings** with automatic fullscreen & app-overlap hiding toggles.
- **Smooth GPU Crossfade Transitions (#9):** Precompiled HLSL `PS_NV12_CROSSFADE` and `PS_BGRA_CROSSFADE` quintic transitions (`Off / 300ms / 500ms / 1s`) with bounded background preloading.
- **Rich Update Notifications:** Both the Windows tray balloon toast and the glowing studio `Update X.Y ↗` pill surface release highlights and fixes clearly before you click through to GitHub Releases.
- **All Open & Community Issues Resolved (#1–#12):** Classic `WorkerW` host recovery (#1), AV heuristic hardening & metadata (#2/#8), single-monitor switching (#3), clean stereo WASAPI audio (#4), Task Scheduler SID/domain ownership & startup toggle fix (#5), legacy WDDM 1.x HRESULT `2209436776` compatibility (#6/#7), RustyFiles Desktop/Shell Mode compatibility (#10), Radial Wheel fullscreen/app-overlap auto-hide controls (#11), and vertical/portrait display detection across Duplicate/Per-Monitor/Span (#12).

Everything from 2.x is retained: pure-Rust Win32 + Direct3D 11 + Media Foundation + Direct2D, Linux KDE Plasma port in `linux/`, `Fill`/`Fit`/`Stretch`/`Center` framing, `Per-Monitor`/`Duplicate`/`Span`, FPS caps, speed `0.10×`–`4.00×`, hardware color controls, and occlusion-based auto-pause.
