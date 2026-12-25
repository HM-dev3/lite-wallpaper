# Lite Wallpaper 3.0.4 — Release Notes

Bug-fix update adding GPU driver crash protection with persisted Safe GPU Mode (#31), fixing the Windows 11 taskbar white rectangle (#20), fixing Start Menu shrinking after closing Phone Link (#28), hardening update links and seamless in-place upgrades (#27), including community fixes (#21, #25), improving hybrid-GPU monitor reconnection, and adding a creator YouTube welcome screen after install/update.

## Fixes in 3.0.4

- **GPU Driver Crash Guard (#31):** Persisted Safe GPU Mode (`gpu-safe-mode.json`), 3s TDR recovery cooldown, circuit breaker stopping repeated reset loops, and clamped `DirectCompNv12` `CopySubresourceRegion` bounds.
- **Taskbar White Rectangle Fix (#20):** Taskbar TAP v22 subclasses legacy Win32 child windows (`ReBarWindow32`, `MSTaskSwWClass`, `TrayNotifyWnd`, `TrayDummySearchControl`, `WorkerW`) to clear GDI redirection-bitmap paints to zero premultiplied alpha, and re-pins SWCA on power/session events.
- **Start Menu Phone Link Fix (#28):** Start TAP v16 excludes Start chrome wrappers from companion detection, checks ancestor visibility so collapsed companion panels never shrink `MainMenu`, and keeps sizing anchored to the monitor work area.
- **Update Link & Seamless In-Place Upgrade (#27):** Strict `release_page_url` validation ensures clicks only open official GitHub Releases pages. `Setup.exe` and `Install.ps1` gracefully close a running Studio window to upgrade in place without uninstalling first.
- **Community Fixes (#21 & #25):** Clear surface widgets stay draggable when unlocked; WASAPI 32-bar equalizer auto-reconnects on endpoint changes and supports 24/32-bit PCM; "Use original" persists across repeated applies and Quality presets skip automatic 1080p30 copies.
- **Hybrid-GPU Monitor Reconnection & Hibernation Status:** EDID panel key fallback for Advanced Optimus/MUX switches, 350ms settle rebuild on display/device change, and accurate `covered`/`fullscreen` hibernation status.
- **YouTube Welcome Screen:** Pure-monochrome welcome card shown once after fresh install or update; clicking **Subscribe on YouTube** (`https://www.youtube.com/@Hasib_on`) unlocks Lite Wallpaper automatically after 2 seconds.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (v22 / Start v16).
- `LiteWallpaper-3.0.4-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified portable package.

> **Smart App Control & unsigned binary notice:** Because official builds do not yet carry a paid Authenticode signature, Windows 11 Smart App Control in strict *On* mode may block unsigned executables. Verify SHA-256 checksums against `SHA256SUMS.txt` and run `--verify-payload` before installing; see `SECURITY.md`.
