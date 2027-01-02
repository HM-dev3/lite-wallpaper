# Lite Wallpaper 4.1.6 — Release Notes

0 MB Covered Hibernation, Island Toasts, Taskbar Tweaks, NV12 Fix & Community Hub!

## Highlights in 4.1.6

- **0 MB Hibernation & Wake (#105):** Maximized apps pause to 0 MB VRAM (~0.6% CPU) and wake cleanly on Win+D.
- **Island Toasts & Controls (#102, #101, #99):** Locale-safe toast cloak, accent sliders & glass contrast.
- **Island Panic & NV12 Fix (#117, #118):** Guards volume slider clamps and fixes non-mod-16 video green bars.
- **Taskbar & Start Fixes (#109, #116, #88):** Hover dock wake, DPI power pill, auto-hide & retry watchdog.
- **Verification & Discord Community:** Redesigned YouTube verification modal with optional Discord invite.
- **Studio & Widget Polish (#110, #107):** Saves Tweaks tab, adds web widget drag strip & cleaner status.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app with Dark/Light mode & native `--uninstall`. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (Taskbar `v53` / Start `v35` / Panels `v11` / Explorer `v9`).
- `LiteWallpaper.LockTap.dll` — Optional in-process `LogonUI.exe` XAML live lock screen helper.
- `LiteWallpaper.LockSvc.exe` — Optional `AUTO_START` `LocalSystem` lock & fast-boot helper service.
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.1.6-Setup.exe` — Hardened monochrome Setup Wizard built directly on GitHub Actions CI embedding the SHA-256 verified script-free portable package.

---

# Lite Wallpaper 4.1.5 — Release Notes

Draggable & Lockable Island, Start Menu Freeze Fix, Instant Explorer Blur & Lock Color Fix!

## Highlights in 4.1.5

- **Draggable & Lockable Island:** Direct pill drag, header padlock toggle, Studio lock & reset.
- **Start Menu Freeze Fix (#115, #111, #96):** Targeted burst coalescing, Normal priority & Start TAP v33.
- **File Explorer Instant Blur (#111):** Cold-open blur retries, DWM fallback & accurate window counts.
- **Lock Screen Color Fix (#108):** Strict BGRA format checks, D3D11 Flush & faster SW fallback.
- **Dynamic Island Fixes (#101, #114, #104, #99):** Accents, squiggle bar, dot nav, ring battery, AM/PM & sliders.
- **Mond Clock, Widgets & Studio (#95, #100, #110):** Bold stencils, crisp ink, Welcome & UI persistence.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app with Dark/Light mode & native `--uninstall`. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (Taskbar `v48` / Start `v33` / Panels `v9` / Explorer `v9`).
- `LiteWallpaper.LockTap.dll` — Optional in-process `LogonUI.exe` XAML live lock screen helper.
- `LiteWallpaper.LockSvc.exe` — Optional `AUTO_START` `LocalSystem` lock & fast-boot helper service.
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.1.5-Setup.exe` — Hardened monochrome Setup Wizard built directly on GitHub Actions CI embedding the SHA-256 verified script-free portable package.

---

# Lite Wallpaper 4.1.4 — Release Notes

Quick Settings Split Pills, Taskbar Hover/Contrast, Win10 Fix & Instant Glass Explorer!

## Highlights in 4.1.4

- **Quick Settings Split Pills (#98):** 0px Wi-Fi & Bluetooth inner seam across pill, rounded & square.
- **Taskbar Hover Orb Fix (#98):** Removes circular orbs on app icons & Start button across all styles.
- **Taskbar Contrast & Win10 (#96, #97):** Light/dark icon fonts and Win10 border/acrylic fix.
- **Start Menu Recovery Fix (#96):** Fixes overlay flapping after Explorer restart via burst reapply.
- **Instant Glass File Explorer (#96):** Fast WinUI attach on open; removes header bar & separator.
- **Explorer Text Contrast (#96):** Crisp alpha-preserving ink across nav tree, list & caption.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app with Dark/Light mode & native `--uninstall`. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (Taskbar `v48` / Start `v32` / Panels `v9` / Explorer `v9`).
- `LiteWallpaper.LockTap.dll` — Optional in-process `LogonUI.exe` XAML live lock screen helper.
- `LiteWallpaper.LockSvc.exe` — Optional `AUTO_START` `LocalSystem` lock & fast-boot helper service.
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.1.4-Setup.exe` — Hardened monochrome Setup Wizard built directly on GitHub Actions CI embedding the SHA-256 verified script-free portable package.

---

# Lite Wallpaper 4.1.3 — Release Notes

WinRust / 3rd-Party Explorer Fix, Transparent Flyouts & Premium Island Hub!

## Highlights in 4.1.3

- **3rd-Party Explorer & WinRust Fix (#93):** Stops DCOM hangs when Explorer is replaced; adds WinRust support.
- **Bounded IPC & Studio Timeouts (#93):** Wall-clock polling deadlines prevent Studio UI lockups on slow shells.
- **DisplayConfig Fallback & Smart Polling (#93):** Maps monitors without Explorer COM; slows absent-shell polls.
- **Transparent Hidden-Icons Overflow (TAP v47):** Pure Liquid Glass overflow flyout with zero opaque DWM frame.
- **Transparent Language Switcher (TAP v47):** Liquid Glass InputSwitcher & Win+Space with safe tray-thread guard.
- **Redesigned Dynamic Island Hub:** Crisp monochrome Media, Shelf, Focus, Controls & System pages with vector UI.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app with Dark/Light mode & native `--uninstall`. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (Taskbar `v47` / Start `v31` / Panels `v8` / Explorer `v8`).
- `LiteWallpaper.LockTap.dll` — Optional in-process `LogonUI.exe` XAML live lock screen helper.
- `LiteWallpaper.LockSvc.exe` — Optional `AUTO_START` `LocalSystem` lock & fast-boot helper service.
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.1.3-Setup.exe` — Hardened monochrome Setup Wizard built directly on GitHub Actions CI embedding the SHA-256 verified script-free portable package.

---

# Lite Wallpaper 4.1.2 — Release Notes

Bulk Folder Import, Island Hover Fix, Fullscreen, Widgets, Explorer & Light Mode!

## Highlights in 4.1.2

- **Bulk Folder Import (#82):** + Folder recursive scan, IFileOpenDialog multi-select & 2,048-item limit.
- **Island Hover & Controls (#91):** Fixes fast-sweep lockout; Controls tab drives active media playback.
- **Fullscreen & Windhawk (#84, #85, #88):** Auto-hide F11 Chromium detection & stops false Windhawk pauses.
- **Widgets Quote & Reset Fix (#83, #90):** Real keyboard focus, corrupt backup & safe preset switches.
- **Explorer & Panels Glass (#87, #91):** Details Pane, split pills, flyouts, drag-drop & Start burst fix.
- **Studio Light Mode & Snowfall (#85):** Monochrome Dark/Light Studio theme toggle & Snowfall defaults OFF.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app with Dark/Light mode & native `--uninstall`. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (Taskbar `v45` / Start `v31` / Panels `v8` / Explorer `v8`).
- `LiteWallpaper.LockTap.dll` — Optional in-process `LogonUI.exe` XAML live lock screen helper.
- `LiteWallpaper.LockSvc.exe` — Optional `AUTO_START` `LocalSystem` lock & fast-boot helper service.
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.1.2-Setup.exe` — Hardened monochrome Setup Wizard built directly on GitHub Actions CI embedding the SHA-256 verified script-free portable package.

---

# Lite Wallpaper 4.1.1 — Release Notes

Startup Fix, Redesigned Island Hub, Auto-Snap Widgets, Mond Clock & CI Builds!

## Highlights in 4.1.1

- **Startup Fix (#80):** Priority-7 retry, HKCU Run fallback & graceful Setup on access denied.
- **Redesigned Island Hub (#81):** Labeled full-width pill tab bar & Focus timer tab toggle.
- **Widget Auto-Snap (#79):** Per-widget X/Y start, center & end snap with live guide lines.
- **Mond Rainmeter Clock (#77):** #73 Anurati-style geometric vector clock with 12h/24h mode.
- **CI-Built Releases (#78):** Packages built by public GitHub Actions with SHA-256 CI logs.
- **Clean Repo & Polish:** Removed Telegram links, fixed main CI & idempotent Setup ACLs.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app with native `--uninstall`. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper.
- `LiteWallpaper.LockTap.dll` — Optional in-process `LogonUI.exe` XAML live lock screen helper.
- `LiteWallpaper.LockSvc.exe` — Optional `AUTO_START` `LocalSystem` lock & fast-boot helper service.
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.1.1-Setup.exe` — Hardened monochrome Setup Wizard built directly on GitHub Actions CI embedding the SHA-256 verified script-free portable package.

---

# Lite Wallpaper 4.1.0 — Release Notes

Liquid Glass File Explorer & Panels, 70x Lower Idle CPU, Reworked Taskbar & Instant Boot!

## Highlights in 4.1.0

- **Liquid Glass File Explorer & Panels:** Frosted titlebar, blur controls, active Wi-Fi tile fix & keyboard flyout.
- **Reworked Taskbar & Start (v43 / v30):** True Notch, frosted Tiles, auto-hide reveal (#68) & 23H2 Start wake (#63).
- **70x Lower Idle CPU & 21 MB RAM:** Tightened Island redraws, PLM standby & 8.6x faster shell startup.
- **Dual-Monitor & Alt+Drag (#65, #75):** External monitor brightness, multi-monitor Wheel icon & smooth Alt+drag.
- **HUD SSD Free Space & Polish (#58, #76):** Free Space drive picker (C:/D:), zero Stage flicker & borderless widgets.
- **Studio Cleanup & Dedup:** Real vector social icons, Explorer & Panels tabs, overflow fix & deduped library.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app with native `--uninstall`. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime (`~0.31%` idle core CPU, `~20.6 MB` Working Set).
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (Taskbar `v43` / Start `v30` / Panels `v7` / Explorer `v7`).
- `LiteWallpaper.LockTap.dll` — Optional in-process `LogonUI.exe` XAML live lock screen helper.
- `LiteWallpaper.LockSvc.exe` — Optional `AUTO_START` `LocalSystem` lock & fast-boot helper service.
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.1.0-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified script-free portable package.

---

# Lite Wallpaper 4.0.6 — Release Notes

Security Integrity Pinning, Live Island Telemetry, Win11 Taskbar & Win10 HUD Fixes!

## Fixes & Improvements in 4.0.6

- **Lock Service Security (GHSA-m9gj-hrcw-5462):** Pinned SHA-256 checks & locked handles prevent helper tampering.
- **Dynamic Island Telemetry (#61):** Live CPU, GPU, RAM & NET even with Taskbar Stats off.
- **Win11 Taskbar Attach (#61):** Clean v35 handoff, bounded retries & instant fallback styling.
- **Win10 Taskbar Stats (#60):** Exact icon probing stops overlap; crisp Dot Matrix arrows & layout.
- **Mond Clock & Toggle Fixes (#61):** Centered unlocked default, safe migration & redraw retries.
- **One-Click 12h / 24h Clocks (#61):** Easy AM/PM toggles for desktop clocks & Dynamic Island.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app with native `--uninstall`. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (v35 / Start v29).
- `LiteWallpaper.LockTap.dll` — Optional in-process `LogonUI.exe` XAML live lock screen helper.
- `LiteWallpaper.LockSvc.exe` — Optional `AUTO_START` `LocalSystem` lock & fast-boot helper service.
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.0.6-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified script-free portable package.

---

# Lite Wallpaper 4.0.5 — Release Notes

Lock Service Security, Smooth 60 FPS Island, Fullscreen & Search Fixes!

## Fixes & Improvements in 4.0.5

- **Lock Service Hardening (#52):** Admin-only `sys` dir, owner ACL, LogonUI & local video checks.
- **Islands Tray Fix (#48):** Excludes repeater-hosted `SystemTray` extension from center pill.
- **Clipboard Privacy (#51):** Masked by default with `SHOW`/`HIDE`, `PAUSE` toggle & lock clear.
- **Smooth 60 FPS Island (#54):** Upgrades media wave & progress bar from 12 FPS to 60 FPS.
- **Start Search & Fullscreen (#55, #56):** Hides hover boxes; keeps taskbar styled in fullscreen.
- **Widgets & Build Fixes (#50, #53):** Centered unlocked clock, clean remove & clean build metadata.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app with native `--uninstall`. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (v34 / Start v29).
- `LiteWallpaper.LockTap.dll` — Optional in-process `LogonUI.exe` XAML live lock screen helper.
- `LiteWallpaper.LockSvc.exe` — Optional `AUTO_START` `LocalSystem` lock & fast-boot helper service.
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.0.5-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified script-free portable package.

---

# Lite Wallpaper 4.0.4 — Release Notes

True Win+L Live Lock Screen Video, Instant Boot Launch & Playlist Fix!

## Fixes & Improvements in 4.0.4

- **True Win+L Live Video (Admin):** 60 FPS GPU video on real Windows `Win+L` & boot lock screens.
- **Instant Boot Launch:** Auto-start service launches wallpaper, taskbar & island at logon.
- **Instant Frame 0 & Any-Device Ready:** Pre-cached `frame0`, OneDrive staging, 2-session crash guard.
- **Playlist 30s Timer Fix:** Auto-rotates cleanly with browsers/Studio open & live interval sync.
- **Taskbar & Start TAP Fix:** Prevents unattached bridge drops from resetting active styles, self-heals drift & keeps IPC sequence monotonic.
- **Cross-Device Lock Safety:** Battery Saver & SW throttling, portrait/ultrawide & Win10/11 safe.
- **Script-Free Native Packaging:** Verified Setup, portable ZIP & clean `--uninstall` cleanup.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app with native `--uninstall`. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (v34 / Start v29).
- `LiteWallpaper.LockTap.dll` — Optional in-process `LogonUI.exe` XAML live lock screen helper.
- `LiteWallpaper.LockSvc.exe` — Optional `AUTO_START` `LocalSystem` lock & fast-boot helper service.
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.0.4-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified script-free portable package.

---

# Lite Wallpaper 4.0.3 — Release Notes

Fast Boot, Dynamic Island Brightness Sync, Taskbar Attach & Start Menu Fixes!

## Fixes & Improvements in 4.0.3

- **Win11 Taskbar Attach Fix (#45):** Removed false Windhawk pause; scans all XAML slots (`VisualDiagConnection1..N`), checks for real conflicting stylers before pausing, self-heals `TapCache`, resets retries on Apply/Restore, and falls back to Win32 styling cleanly when XAML TAP is unavailable.
- **Faster Boot & Instant Island:** Non-blocking tray + ACL fix cut boot to `~0.6s`; Dynamic Island starts right away.
- **Dynamic Island Brightness Sync:** Real-time Windows/Fn-key sync, live OSD & `0-100%` slider control via Windows Power Manager (`powrprof.dll` loaded dynamically).
- **Unified Taskbar & Start (v34/v29):** Fixed pill anchoring, missing power buttons & height clipping.
- **Lock Screen Live Standby:** Fixed HUD bleed over live lock screen & clarified `Win+L` vs `Ctrl+Alt+L`.
- **Script-Free Packaging:** Zero `.cmd`/`.ps1` scripts with verified Setup & native `--uninstall`.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app with native `--uninstall`. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (v34 / Start v29).
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.0.3-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified script-free portable package.

---

# Lite Wallpaper 4.0.2 — Release Notes

Dynamic Island Controls & Peek, Windows 10 Taskbar Fix, Script-Free ZIP & Lock Screen!

## Fixes & Improvements in 4.0.2

- **Dynamic Island Controls (#39):** Hover delay (`0–1500 ms`), modifier-hover/click-only triggers, global toggle hotkey, 6 presets plus `Alt+Drag` free positioning, per-app hide & auto-reposition rules, and a clean 2-tab Studio UI (`Style & Modules` | `Trigger & Placement`).
- **Edge Mode Kitten Peek (#43):** In Edge (`auto-reveal`) mode, removing hover or collapsing via hotkey pauses briefly (`800 ms`) on the compact kitten/mascot pill before gliding smoothly back into the top edge.
- **Windows 10 Taskbar Fix (#42):** Excluded click-through (`WS_EX_TRANSPARENT`) & Windows 10 shell overlays from fullscreen detection, fixed Clear `0x0100_0000` alpha handling on Windows 10, added automatic `EnableTransparency == 0` fallback with Studio notice, tightened Explorer reset recovery, and added explicit status diagnostics (`swca_ok`, `swca_error`, `fullscreen_paused`, `transparency_enabled`).
- **Script-Free ZIP & Native Uninstall (#40):** Removed all legacy `.cmd`/`.ps1` scripts that triggered Defender heuristics, replaced them with native Win32/COM `LiteWallpaper.exe --uninstall`, cleaned up legacy scripts during upgrades, and enforced a zero-script package check.
- **Sun & Moon Auto-Location (#41):** Replaced the hardcoded Kabul default and offline fallback with automatic geolocation detection, legacy config migration, and custom city or `lat,lon,label` support.
- **Lock Screen Live Wallpaper:** Improved live video standby playback, sync, and instant wake across devices.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app with native `--uninstall`. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (v33 / Start v28).
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.0.2-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified script-free portable package.

---

# Lite Wallpaper 4.0.1 — Release Notes

Focused bug-fix, performance, and usability update fixing Dynamic Island fullscreen detection & idle CPU usage, adding direct inline typing for Focus Sticky Note & Minimal Quote widgets, and opening the one-click update modal directly from Windows tray notifications.

## Fixes & Improvements in 4.0.1

- **Dynamic Island Fullscreen Fix:** Detects borderless/no-chrome zoomed fullscreen apps even when Windows Taskbar Auto-Hide is active (`rcWork == rcMonitor`), scans top-level windows top-to-bottom via `GetTopWindow(None)` so non-topmost fullscreen windows and null-`bar_hwnd` widget checks are caught reliably, checks fullscreen per monitor (including secondary monitors without taskbars), cancels hover/drag/expanded state immediately when fullscreen begins, and drops both GPU Composition surfaces and software DIBs while hidden.
- **Idle CPU Spin Eliminated:** Fixed the Dynamic Island 1,000 Hz busy-spin when `blink_next_at` / `mood_cycle_next_at` fell in the past during `Starry`, `Sleepy`, or `Pulse` moods, removed the perpetual 5.5 FPS `Sleepy` animation loop so `d2d_shared` targets release cleanly at idle, restricted 1 ms `timeBeginPeriod(1)` strictly to active GPU Composition animations, and paced software layered animations to 16 ms (~60 FPS).
- **Glitch-Free Dynamic Island Morphs:** Uses tighter normalized `0..1` spring convergence (`spring_step_eps`), raises accidental hover dwell (`95ms -> 180ms`), ignores hover triggers while dragging browser tabs or window titlebars (`VK_LBUTTON`/`VK_RBUTTON` held), tightens idle hit padding, and paints full rects on settle so `UpdateLayeredWindowIndirect` leaves zero ghost trails.
- **Direct Inline Note & Quote Writing:** Click **Sticky Note** (or **EDIT**) to type multi-line notes or quotes directly on the desktop (`Enter` newline, `Ctrl+V` paste, `Backspace` delete, `Ctrl+Backspace` clear, `ESC` or clicking outside saves). **Minimal Quote** supports **EDIT** plus multiple `|`-separated `"Quote — Author"` entries. Raises Studio option limit to 320 chars and syncs per-widget via `inst.param`.
- **HUD, Studio & Adaptive Governor Optimization:** Skips DXGI/network/power telemetry when the taskbar HUD is hidden in fullscreen/auto-hide, pauses Studio UI 30 FPS Winter Snowfall and update glow timers when the Studio window is unfocused, and escalates `AdaptiveGovernor` immediately on `20%+` / `35%+` CPU spikes.
- **One-Click Tray Update Modal:** Clicking the Windows tray update balloon or **Open Update** launches `LiteWallpaper.exe --open-update` directly into the **Go to Release ↗** / **Download & Install** modal.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (v33 / Start v28).
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.0.1-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified portable package.

---

# Lite Wallpaper 4.0.0 — Release Notes

Major v4.0 release built 100% in pure Rust with strict monochrome (`R == G == B`) Direct2D UI, zero unnecessary idle polling timers, static CRT linking, and zero extra bundled DLLs.

## Major New Features in 4.0.0

- **Dynamic Island & Top Control Bar:** Monochrome concave Notch, Dynamic Island, Twin, Orb, Edge, and full Menu Bar modes with GSMTC Now Playing controls, animated mascots (`Eyes`, `Cat`, `Pulse`), ambient aura themes, interactive brightness & volume sliders, battery, clock, and notifications. Includes the **Next** track transport button fix (SMTC `Ok(false)` fallback to extended `VK_MEDIA_NEXT_TRACK` and expanded prev/next hit zones).
- **54 Native Desktop Widgets & Wallpaper-Linked Presets (#24):** Expands the widget catalog to **54 monochrome widgets** across Productivity/Focus, Audio, Clocks, and System (Todo Checklist, Sticky Note, Pomodoro Studio, Event Countdown, Habit Streak, Vinyl Turntable, Live Synced Lyrics, Per-App WASAPI Volume Mixer, Audio Output Switcher, Binary/BCD Clock, Year & Day Progress, Sun & Moon Arc, Quotes, Clipboard Vault, Top Processes, GitHub Heatmap, Per-Core CPU Matrix, Folder Quick Drawer, Procedural Ambient Soundscape Synth, and Live Currency & Crypto Rates). Adds conditional visibility (`always` / `music` / `battery`) and per-wallpaper linked widget presets.
- **8 Animated Cursor Packs:** Bundles **8 animated cursor packs** (`Azure Chrome`, `Sakura Aurora`, `My Melody`, `Matrix`, `Kagamine Rin`, `Black Cat`, `Floating Pixel`, `Old School`) in `LiteWallpaper.Cursors.pak` with reactive click shapes, glow, and streaming 64 KB extraction + `.pak-stamp` disk cache.
- **Browser / URL Wallpapers:** Paste a YouTube link, HTTPS webpage, or local `.html` file as a live desktop wallpaper via a pure-Rust dynamic Edge WebView2 COM host (`EmbeddedBrowserWebView.dll` — zero `WebView2Loader.dll` bundled). Uses chromeless `youtube-nocookie.com/embed` playback with automatic occlusion suspend/resume and audio mute.
- **Lock Screen Wallpaper Sync & Live Standby:**
  - *Layer 1 (Real Windows `Win+L` Lock Screen):* Syncs your active wallpaper poster through WinRT `StorageFile::GetFileFromPathAsync` + `LockScreen::SetImageFileAsync` without bypassing `Winlogon` secure desktop boundaries.
  - *Layer 2 (Interactive Live Standby):* Optional topmost pre-lock overlay (`Ctrl+Alt+L`, idle timer via `GetLastInputInfo`, or `--screensaver` / `/s`) displaying your wallpaper backdrop, monochrome clock/date/weather/battery, and interactive Now Playing controls, with optional `LockWorkStation()` on wake.
- **Ultra-Low RAM, GPU & Handle Footprint:** Shares the primary hardware `ID3D11Device` between video decode and Dynamic Island `glass`, tightens hibernation timers, adds disk-cached Studio thumbnails, drops idle D2D/cursor/media caches, and shrinks the preloader cache (`32 MB -> 8 MB` with OS file-cache fallback) — reducing hibernated Private Bytes by **84.9%** (`156.7 MB -> 23.59 MB`), Peak WS by **61.2%**, Handles by **65.3%**, and Threads by **44–50%**.
- **Expanded Taskbar & Start Menu Styles (TAP v33 / Start v28):** Adds `dock`, `rail`, `nothing`, `notch`, and `tiles` taskbar styles with Rim Glow, Adaptive Frost, and Compact Height controls, plus `obsidian`, `bento`, `docked`, and `frame` Start Menu themes with Float Gap.
- **Winter Snowfall Studio, Curated Defaults & Community Features:** Adds Winter Snowfall ambiance in Studio, post-install Setup Recommendations, curated fresh-install defaults (Radial Wheel unchanged), per-monitor `0°/90°/180°/270°` rotation, Day/Night playlists, and playlist rotation modes (`manual`, `interval`, `startup`, `logon`, `both`, #25).

## Fixes in 4.0.0

- **#35 Critical Taskbar Leak / Stuck State:** `ModifyingGuard` + snapshot guards, `ClearValue` restore, `remove_tray_subclasses_on_ui_thread`, full DWM/region/repaint cleanup, elevated-safe runtime exit watchdog, and disabled-boot shared-memory cleanup.
- **#37 Windows 10 Widgets Vanishing:** Preserves z-order above Win10 `ClassicWorkerW` when desktop icons are hidden or Studio closes.
- **#32 Live Stats HUD & #34 Crossfade Transitions:** Fixed HUD width stability and dual-pocket layout so all enabled metrics stay visible without overlap or jitter; removed `allow_crossfade` swap gating and added video loop crossfade (thanks to `@amanjangrawork-lab`, PR #36).
- **Maximized-App Stale Wallpaper & Studio Exit Crash (`0xc000000d`):** Self-healing poster fallback with verified-poster hibernation gating prevents stale wallpapers behind transparent taskbars when apps maximize; reverse-order D2D/DWrite teardown (including `release_widget_preview_canvas()`) + `ExitCode` return eliminates Studio close crashes including on the Widgets page.
- **One-Click Verified Auto-Updater (#33) & YouTube Help Shortcut:** Added **Download & Install** alongside **Go to Release ↗** with pure-Rust streaming SHA-256 verification, HTTPS-only redirects, unsupported-device fallback notice, remembered Setup preferences (`install-prefs.json`), and `--auto-update` support (thanks to `@opsonusdh`). Added a monochrome **`Help ↗`** header pill linking to `https://www.youtube.com/@Hasib_on`.
- **Win+D Widgets & Modern Level 1 FPS (#38):** Kept `Progman`-owned layered widgets visible on `Win+D` / Show Desktop and preserved native FPS on `Modern` hardware at governor level 1 (thanks to `@Pratyush-Tekale`).

## Honest OS & Runtime Notes

- **Lock Screen Security Boundary:** Windows strictly isolates the `Win+L` `Winlogon` secure desktop from user-mode apps. Lite Wallpaper respects OS security by combining native `LockScreen::SetImageFileAsync` image syncing with an optional Live Standby overlay before lock.
- **Browser Wallpaper Dependency:** Web/URL wallpapers reuse the system Edge WebView2 Runtime dynamically at runtime (no extra DLLs shipped in the package). Interactive webpages use more RAM/CPU than native hardware-decoded video wallpapers; suspend/mute kicks in automatically when occluded or fullscreen.
- **Smart App Control & unsigned binary notice:** Because official builds do not yet carry a paid Authenticode signature, Windows 11 Smart App Control in strict *On* mode may block unsigned executables. Verify SHA-256 checksums against `SHA256SUMS.txt` and run `--verify-payload` before installing; see `SECURITY.md`.

## What Is Included

- `LiteWallpaper.exe` — Pure Monochrome Sunlit Direct2D studio app. Exits completely (`0 MB`) when closed.
- `LiteWallpaper.Runtime.exe` — Headless live wallpaper & desktop-tools runtime.
- `LiteWallpaper.TaskbarTap.dll` — Windows 11 Explorer XAML visual tap helper (v33 / Start v28).
- `LiteWallpaper.Cursors.pak` — Bundled archive containing 8 animated cursor packs (streamed on demand).
- `LiteWallpaper-4.0.0-Setup.exe` — Hardened monochrome Setup Wizard embedding the SHA-256 verified portable package.

---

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
