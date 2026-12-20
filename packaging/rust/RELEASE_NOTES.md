# Lite Wallpaper 3.0.3 — Release Notes

Bug-fix update fixing the Update button and tray notification opening raw GitHub API JSON instead of the GitHub Releases webpage, auto-healing cached update URLs, and including all 3.0.2 and 3.0.1 fixes (#10–#12, #16, #17, #19).

## Fixes in 3.0.3

- **Update Link Fix:** `parse_release_manifest` now prefers GitHub's `html_url` over its raw REST `url` field so clicking **Download Update ↗** (or the tray update notification) opens the human-readable GitHub Releases webpage.
- **Cached URL Self-Healing:** `sanitize_release_url` rewrites any `api.github.com/repos/...` URL into `https://github.com/.../releases/tag/v...` when loading cached `update-state.json` and before opening links in the browser.
- **Update Modal Polish:** Tightened bullet label row height (`22.0` -> `20.0`) so long highlights truncate cleanly with a single-line ellipsis on narrow windows.
- **Includes All 3.0.2 & 3.0.1 Fixes (#10–#12, #16, #17, #19):** Live video/image startup independent of static wallpaper verification, AppData poster storage, monochrome Windows 10 acrylic glass taskbar, Windows 11-only Start Menu clarity, Start Menu / Phone Link clipping fixes, multi-monitor HUD bounds, Smart App Control fallback/activation retries, RustyFiles compatibility, radial wheel auto-hide, and portrait display detection.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (v21 / Start v15).
- `LiteWallpaper-3.0.3-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified portable package.

> **Smart App Control & unsigned binary notice:** Because official builds do not yet carry a paid Authenticode signature, Windows 11 Smart App Control in strict *On* mode may block unsigned executables. Verify SHA-256 checksums against `SHA256SUMS.txt` and run `--verify-payload` before installing; see `SECURITY.md`.
