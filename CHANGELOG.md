# Changelog

## 4.0.5 — Lock Service Security Hardening, Smooth 60 FPS Island, Fullscreen & Search Fixes

- **Lock Service Security Hardening (#52):** Moved all `SYSTEM`-written state, logs, and trusted launch policy (`policy.json`) into a dedicated admin-only `ProgramData\LiteWallpaper\lock-live\sys` directory; replaced broad `Users` Modify on `data` with owner-SID-only Modify; added reparse-point checks across all directories and files; derived install/runtime paths solely from the elevated binary location; enforced exact `System32\LogonUI.exe` + `S-1-5-18` verification before injection; made non-elevated linked-token launch fail closed; added strict local video-path validation in `LockTap` (no UNC/URL/traversal/system/reparse paths, capped reads, removed `SYSTEM` writes to `data`); and added elevated `--reset-guard`.
- **Islands Mode Tray Overlap (#48, PR #49):** Excluded repeater-hosted `SystemTray.SystemTrayFrame` extensions from center capsule clustering while preserving `tray_left` bounds so the center dock stops cleanly before the system tray pill.
- **Clipboard History Privacy (#51, PR #57):** Masked entries by default (`••••••••`) with `SHOW`/`HIDE` and `PAUSE`/`PAUSED` header controls, and automatically cleared + re-masked clipboard history when the Windows session locks.
- **Smooth 60 FPS Dynamic Island (#54):** Replaced `85 ms` / `160 ms` wave throttling with `16 ms` (expanded GPU) / `20 ms` (SW) and `33 ms` / `40 ms` (collapsed) pacing plus active high-res timer during media playback so the progress bar and equalizer animate smoothly.
- **Start Menu & Search Hover Boxes (#55, PR #57):** Collapsed XAML `ToolTip` popups and suppressed WebView2 native HTML `title` tooltips and tooltip border styles on Search hover.
- **Fullscreen Taskbar Persistence (#56, PR #57):** Stopped resetting custom taskbar styling when a fullscreen application is open (while preserving fullscreen detection for Dynamic Island and Desktop Widgets).
- **Default Clock & Widget Removal (#53):** Centered the default clock dynamically using the primary monitor's logical work width, left it unlocked for easy dragging, and ensured removing/clearing/disabling widgets always sends `widgets-config` (and hardened `widgets-restore` against resurrecting deleted widgets).
- **Clean Build Metadata (#50):** Excluded untracked files when computing `worktree_dirty` in `package-rust.ps1`, and tracked `.git/HEAD` + its ref file in `crates/litewall-core/build.rs` so the exact `HEAD` commit is always embedded.

## 4.0.4 — True Win+L Live Lock Screen Video, Instant Boot Launch & Playlist Auto-Rotation Fix

- **True Win+L & Boot Lock Screen Live Video (Admin):** Optional pure-Rust `LiteWallpaper.LockSvc.exe` + `LiteWallpaper.LockTap.dll` engine replaces `LockLogonImage` / `SwapLockLogonImage` directly inside `LogonUI.exe` behind the native Windows 11 Clock, Date, Weather, Notifications, and blurred PIN/Hello screen. Includes pre-cached `frame0.bgra` for instant first frame, `5 ms` window discovery, `16 ms` initial tree scan, `30 s` slow-HDD fail-safe restore, persistent 2-session crash guard, tamper-proof `ProgramData\LiteWallpaper\lock-live\bin` ACLs (`Users:(RX)` only), Battery Saver (`~15 FPS`) and software-decode (`~30 FPS`) throttling, OneDrive/removable/UNC/EFS auto-staging, dynamic `%PROGRAMDATA%` support, and portrait/ultrawide/low-core canvas sizing.
- **Instant Boot Launch:** Event-driven `SERVICE_CONTROL_SESSIONCHANGE` (`WTS_SESSION_LOGON` / `WTS_SESSION_UNLOCK` / ARSO) launches `LiteWallpaper.Runtime.exe --autostart` immediately at logon using a non-elevated `DuplicateTokenEx(..., TokenPrimary)` + `CreateProcessAsUserW` token (with 15 s slow-HDD `explorer.exe` wait and 5× `WTSQueryUserToken` retry).
- **Playlist Auto-Rotation Fix:** Fixed all 6 root causes blocking 30-second/timed playlists: removed `DESKTOP_COVERED`/`FOCUSED_APP`/`self.media.is_some()` gating so Video, GIF, Image, and Web playlists keep rotating when browsers or Studio are open; preserves remaining countdown across lock/fullscreen/pause; live-reloads `playlists.json` edits while playing; auto-commits `PLAYLIST_INTERVAL` before starting playback and auto-syncs `rotation_mode` in Studio; tolerates Web URLs and harmless mtime drift while skipping invalid entries with 10 s retry backoff; and allows starting playlists directly from `desktop-tools` state.
- **Taskbar & Start Menu TAP Resilience:** Prevented unattached or transient `TapBridge` / `StartMenuTapBridge` drops from disabling an active runtime's taskbar or Start Menu style, added live-owner PID checks before fallback restores, enabled shared-memory drift self-healing (plus Win32 SWCA/border re-sync), and made IPC sequence bumps strictly monotonic.
- **Studio UI & Clean Uninstall:** Added **True Win+L Live Video (Admin)**, **Install (Admin) / Reset Guard / Remove Service**, **Instant Boot Launch**, and **Pause on PIN screen** controls in **Desktop → Lock**; `LiteWallpaper.exe --uninstall` cleanly removes the optional service.

## 4.0.3 — Fast Boot, Dynamic Island Brightness Sync, Taskbar Attach Fix (#45) & Start Menu

- **Win11 Taskbar Attach & Fallback (#45):** Scans all `VisualDiagConnection` endpoints instead of stopping on the first busy/stale slot, detects real conflicting stylers (`Windhawk`, `TranslucentTB`, `StartAllBack`, `ExplorerPatcher`, `RoundedTB`, `TaskbarX`) before pausing, automatically falls back to Win32 styling when XAML TAP is unavailable instead of falsely reporting Windhawk, self-heals cached `TapCache` DLL paths, and resets retries on **Apply** / **Restore**.
- **Faster Boot & Instant Dynamic Island:** Removed the recursive AppContainer ACL rewrite across `WebView2Data`/cursor caches (`shell_detected` dropped from `6,769 ms` to `85.8 ms`), moved `Shell_NotifyIconW(NIM_ADD)` off the main thread (eliminating a `4.45 s` stall), starts Dynamic Island immediately at boot, and defers non-critical tools until after frame 1 (`first_successful_present` in `~585 ms`).
- **Dynamic Island Brightness Sync:** Listens to Windows `GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS` notifications, controls internal LCD brightness through Windows Power Manager (`powrprof.dll` loaded dynamically), adds `0–100%` slider clamping with smooth `brightness_fill_p` spring + live OSD popup on external Fn-key/Quick Settings changes, and echoes real-time brightness to desktop widgets.
- **Unified Taskbar & Start Menu (TAP v34 / Start v29):** Fixed Unified Taskbar pill anchor persistence and transient miss handling, kept the Start Menu power & account footer visible by default under the Minimal preset, and raised safe Start Menu heights so footer controls never clip.
- **Lock Screen Live Standby:** Suppressed Live Stats HUD and desktop widget bleed while Live Standby is active and clarified `Win+L` (`Winlogon` Secure Desktop OS limit) vs `Ctrl+Alt+L` / Auto-Idle live playback with **Lock Win on wake**.

## 4.0.2 — Dynamic Island Controls & Peek, Windows 10 Taskbar Fix, Script-Free ZIP & Lock Screen

- **Dynamic Island Controls & Placement (#39):** Added configurable hover delay (`0–1500 ms`), modifier-hover (`Ctrl`/`Alt`/`Shift`) and click-only triggers, global toggle hotkey, 6 anchor presets plus `Alt+Drag` free custom positioning, per-app hide and auto-reposition rules, and a clean 2-tab Studio UI (`Style & Modules` | `Trigger & Placement`).
- **Edge Mode Closing Kitten Peek (#43):** In `auto-reveal` (Edge) mode, removing hover or collapsing via hotkey pauses briefly (`800 ms`) on the compact kitten/mascot pill before gliding smoothly back into the top edge.
- **Windows 10 Taskbar Fix & Diagnostics (#42):** Excluded click-through (`WS_EX_TRANSPARENT`) and Windows 10 shell overlays from fullscreen detection so full-monitor overlays no longer pause taskbar styling; used `0x0100_0000` alpha for Windows 10 `Clear` so `udwm.dll` never resets to the accent color; added automatic fallback + Studio guidance when Windows `EnableTransparency` is Off; tightened Windows 10 Explorer reset recovery (`250 ms` keepalive / `30 ms` event debounce); and surfaced `swca_ok`, `swca_error`, `fullscreen_paused`, and `transparency_enabled` diagnostics in Studio and `last-status.json`.
- **Script-Free Windows Packaging & Native Uninstall (#40):** Removed all 5 legacy `.cmd`/`.ps1` helper scripts from `LiteWallpaper-4.0.2-windows-x64.zip` and Setup payloads (which triggered `Trojan:Script/Wacatac.B!ml` heuristics), replaced them with native Win32/COM `LiteWallpaper.exe --uninstall`, cleaned up legacy scripts during upgrades, and enforced a zero-script check in `package-rust.ps1` and `check-package.ps1`.
- **Sun & Moon Arc Auto-Location (#41):** Removed the hardcoded `"34.5,69.2,Kabul"` default and offline fallback in favor of automatic geolocation detection, legacy `"Kabul"` config migration, persisted weather coordinates, and custom city or `lat,lon,label` support.
- **Lock Screen Live Wallpaper Overhaul:** Improved Live Standby video playback, sync, and instant wake behavior across displays.

## 4.0.1 — Dynamic Island Fullscreen & CPU Fix, Editable Notes/Quotes & One-Click Updates

- **Dynamic Island Fullscreen Detection & Glitch Fixes:**
  - Updated `hwnd_is_fullscreen_on_monitor` / `is_fullscreen_rect_and_style` to prefer `DWMWA_EXTENDED_FRAME_BOUNDS` and detect borderless/no-chrome zoomed fullscreen windows even when Windows Taskbar Auto-Hide sets `rcWork == rcMonitor`.
  - Updated `monitor_has_fullscreen` to scan visible top-level windows top-to-bottom via `GetTopWindow(None)` so normal non-topmost fullscreen windows and widget checks (`bar_hwnd == null`) never slip through.
  - Switched Dynamic Island fullscreen checks to per-monitor `bar.hidden_for_fs` (covering secondary monitors without taskbars), removed `!is_busy_animating()` gating so fullscreen immediately preempts animations, cancelled expanded/hover/drag state on fullscreen entry, and dropped both GPU surfaces and software DIBs while hidden.
  - Added `spring_step_eps` / `SpringVal::step_unit()` for clean normalized `0..1` animations, raised `HOVER_DWELL` (`95ms -> 180ms`), ignored hover while mouse buttons are held (tab/titlebar drags), tightened idle hit padding, and repainted full rects on settle to eliminate ghost trails.
- **Idle CPU Spin Eliminated:** Fixed `TopBarController` `blink_next_at` / `mood_cycle_next_at` staying in the past during `Starry`, `Sleepy`, or `Pulse` moods (causing a live 1,000 Hz wake loop), removed perpetual 5.5 FPS `Sleepy` animation so idle software D2D targets release cleanly, restricted `timeBeginPeriod(1)` strictly to GPU Composition animations, and paced software layered animations to 16 ms (~60 FPS).
- **HUD, Studio & Adaptive Governor Optimization:** Skips DXGI/network/power telemetry when the taskbar HUD is hidden in fullscreen/auto-hide, pauses Studio UI 30 FPS Winter Snowfall and update glow timers when unfocused, and immediately escalates `AdaptiveGovernor` on `20%+` / `35%+` CPU spikes.
- **Direct Inline Note & Quote Writing (Focus Widgets):** Click **Sticky Note** (or **EDIT**) to type multi-line notes or quotes directly on the desktop (`Enter` newline, `Ctrl+V` paste, `ESC` / click-outside saves). Added **EDIT** and `|`-separated `"Quote — Author"` parsing (`parse_quote_entry`) to **Minimal Quote**, raised `EDT_WGT_PARAM` to 320 chars, and synced edits directly via per-widget `inst.param`.
- **Tray One-Click Update Modal Launch:** Added `--open-update` CLI support in Studio so clicking the Windows tray update notification balloon or tray **Open Update** opens straight to the **Go to Release ↗** / **Download & Install** modal.

## 4.0.0 — Dynamic Island, 54 Widgets, 8 Animated Cursors, Web Wallpapers & Ultra-Low RAM

- **Dynamic Island & Top Control Bar:** Pure-monochrome concave Notch, Dynamic Island, Twin, Orb, Edge, and full Menu Bar modes with interactive GSMTC Now Playing controls, animated mascots (`Eyes`, `Cat`, `Pulse`), ambient aura themes, brightness/volume sliders, battery, clock, and notifications. Also fixed the **Next** track transport button (rejected `Ok(false)` SMTC replies so multi-session retry and extended `VK_MEDIA_NEXT_TRACK` fallback fire reliably, and expanded prev/next hit zones above the dot-indicator corridor).
- **54 Native Direct2D Desktop Widgets & Wallpaper-Linked Presets (#24):** Expands the built-in catalog to **54 monochrome widgets** across Productivity/Focus, Audio, Clocks, and System (including Todo Checklist, Sticky Note, Pomodoro Studio, Event Countdown, Habit Streak, Vinyl Turntable, Synced Lyrics, Per-App WASAPI Volume Mixer, Audio Output Switcher, Binary/BCD Clock, Year & Day Progress, Sun & Moon Arc, Quotes, Clipboard Vault, Top Processes, GitHub Heatmap, Per-Core CPU Matrix, Folder Drawer, Ambient Soundscape Synth, and Live Currency/Crypto Rates). Supports conditional visibility (`always` / `music` / `battery`), linked widget layout presets per wallpaper (supports both array and object JSON shapes), and automatic preset switching during playlist rotation.
- **8 Animated Custom Cursor Packs:** Bundles **8 animated cursor packs** (`Azure Chrome`, `Sakura Aurora`, `My Melody`, `Matrix`, `Kagamine Rin`, `Black Cat`, `Floating Pixel`, `Old School`) in `LiteWallpaper.Cursors.pak` with reactive click shapes, ripples, glow, optional trail, and a streaming 64 KB extractor + `.pak-stamp` disk cache (eliminating full-file RAM spikes).
- **Browser / URL & YouTube Wallpapers:** Paste HTTPS webpages, YouTube links (chromeless `youtube-nocookie.com/embed`), or local `.html` files as live desktop wallpapers via pure-Rust dynamic Edge WebView2 COM hosting (zero `WebView2Loader.dll` bundled), with automatic fullscreen/occlusion mute and suspend.
- **Lock Screen Wallpaper Sync & Live Standby:** Syncs your active wallpaper poster to the real Windows `Win+L` lock screen via WinRT `LockScreen::SetImageFileAsync`, plus an optional topmost monochrome Live Standby overlay (`Ctrl+Alt+L`, idle timer, or `/s` screensaver mode) with clock, date, weather, battery, and Now Playing controls.
- **Major RAM, Peak RAM, GPU & Handle Optimization:** Shares a single primary hardware `ID3D11Device` across video decode and Dynamic Island `glass` (only `+2.26 MB` dedicated VRAM overhead), drops idle `d2d_shared`/widget/cursor caches, reduces preloader RAM limit (`32 MB -> 8 MB` with OS file-cache fallback), adds write-once disk-cached Studio thumbnails (`%LOCALAPPDATA%\LiteWallpaper\thumbs\`), and tightens hibernation timers — cutting hibernated Private Bytes by **84.9%** (`156.7 MB -> 23.59 MB`), Peak WS by **61.2%**, Handles by **65.3%**, and Threads by **44–50%**.
- **Expanded Taskbar, Start Menu, Rotation & Curated Defaults:** Upgrades to **Taskbar TAP v33 / Start TAP v28** (`dock`, `rail`, `nothing`, `notch`, `tiles` taskbar styles; `obsidian`, `bento`, `docked`, `frame` Start Menu themes), adds **Winter Snowfall** ambiance in Studio, post-install Setup Recommendations, Day/Night playlists, and playlist rotation modes (`manual`, `interval`, `startup`, `logon`, `both`, #25). Fresh installs ship with curated defaults enabled across Taskbar, Start Menu, HUD, Dynamic Island, Cursor, Lock Screen, and Widgets (**Radial Wheel** remains unchanged at its existing defaults).
- **Bug Fixes & Stability (#24, #25, #32, #34, #35, #37):**
  - **#35 Critical Taskbar Leak / Stuck State:** Added `ModifyingGuard` and snapshot guards, `ClearValue` restore, `remove_tray_subclasses_on_ui_thread`, full `DWMWA_BORDER_COLOR`/`SetWindowRgn`/`SWP_FRAMECHANGED`/`RedrawWindow` cleanup, elevated-safe runtime exit watchdog, 250 ms restore wait, and disabled-boot shared-memory cleanup.
  - **#37 Windows 10 Widgets Vanishing:** Keeps widgets properly z-ordered above Win10 `ClassicWorkerW` even when desktop icons are hidden or Studio closes, skipping cloaked/topmost windows and refreshing z-order on shell/UI events.
  - **#32 Live Stats HUD Overlap & Width Jitter & #34 Crossfade Transitions:** Fixed worst-case HUD width sizing and dual-pocket placement so metrics never jitter or vanish, removed `allow_crossfade` gating on swaps, propagated `transition_ms` live, and added video loop crossfade (with thanks to `@amanjangrawork-lab` for PR #36).
  - **Maximized-App Stale Wallpaper Flash:** Added self-healing poster fallback from `Library\`/`Prepared\`, per-output multi-monitor fullscreen/maximized gating, and verified-poster gating before hibernation so entering a maximized app never exposes a stale wallpaper behind transparent taskbars.
  - **Studio Exit Crash (`0xc000000d`):** Releases D2D/DWrite/WARP resources (including `release_widget_preview_canvas()`) in reverse dependency order before `DestroyWindow`/`CoUninitialize` and returns `ExitCode` from `main()` instead of calling `std::process::exit`.
- **One-Click Verified Auto-Updater & Remembered Setup Preferences (#33):** Updated the **"New Release Available"** modal with both **Go to Release ↗** and **Download & Install** buttons (with pure-Rust streaming SHA-256 verification into `%TEMP%\LiteWallpaper-Update\`, HTTPS-only redirects, progress bar, and explicit fallback notice on devices without an automatic installer asset). `SetupWizard` and `Install.ps1` persist your install folder and shortcut/startup choices in `install-prefs.json` and support `--auto-update` for seamless one-click upgrades.
- **YouTube Help Link & Community Fixes (#38):** Added a monochrome **`Help ↗`** pill in the Studio header linking directly to `https://www.youtube.com/@Hasib_on` for setup and troubleshooting guides. Also includes `@Pratyush-Tekale`'s PR #38 fixes keeping `Modern` hardware at native FPS through governor level 1 and keeping `Progman`-owned widgets visible on `Win+D` / Show Desktop.

## 3.0.4 — Bug-Fix Update: GPU Crash Guard, Start Menu, Taskbar & Update Fixes

- **GPU Driver Crash Guard & Safe GPU Mode (#31):** Detects WDDM display-driver resets/hangs (`0x887A0005` / `0x887A0006` / `0x887A0007` / `0x887A0020`), persists `gpu-safe-mode.json` to switch into D3D11 shader/software-decode mode (bypassing `DirectCompNv12` YUV swapchain probing), waits 3s for TDR recovery before restarting, trips a circuit breaker into static wallpaper mode after repeated resets inside 180s to prevent crash loops across restarts, and clamps `DirectCompNv12` `CopySubresourceRegion` bounds to both source and destination dimensions.
- **Taskbar White Rectangle Fix (#20, TAP v22):** Subclasses legacy Win32 taskbar child windows (`ReBarWindow32`, `MSTaskSwWClass`, `TrayNotifyWnd`, `TrayDummySearchControl`, `WorkerW`) on Windows 11 XAML taskbars to clear GDI redirection-bitmap erases/paints to zero premultiplied alpha (`PatBlt(..., BLACKNESS)`), preventing `#F0F0F0` from compositing as a solid white rectangle behind icons. Also re-pins SWCA and invalidates legacy children on power/session events and keeps `Clear` `BackgroundFill` opacity at `1.0` when its fill brush is already `#00000000`.
- **Start Menu Phone Link Shrink Fix (#28, Start TAP v16):** Prevents Start chrome wrappers (`StartInnerFrame`, `AcrylicBorder`, `AcrylicOverlay`, `NavPanePlaceholder`, `TopLevelHeader`, plus `FrameRoot`/`AnimationRoot`/ancestors) from being counted as Phone Link companion panes, walks ancestor visibility so collapsed companion containers never fabricate a phantom 340 DIP reserve, and keeps `MainMenu` width anchored to the stable monitor work area.
- **Update Link Hardening & Seamless In-Place Upgrade (#27):** Enforces strict `release_page_url` validation across manifest parsing, cached `update-state.json` loading, tray clicks, and Studio buttons so clicks only ever open official `https://github.com/HM-dev3/lite-wallpaper/releases/...` pages. `SetupWizard.exe` and `Install.ps1` now gracefully close a running `LiteWallpaper.exe` Studio window (5s wait) for in-place upgrades without uninstalling first.
- **Community Fixes (#21 & #25):** Includes Aman Jangra's PR #22 (Clear surface widgets stay draggable when unlocked; WASAPI 32-bar equalizer auto-reconnects on device changes and supports 24/32-bit PCM) and Alphwarde's PR #26 ("Use original" persists across repeated Apply/relink, removing a prepared copy unlinks its original, and Quality presets skip the 1080p30 automatic copy).
- **Hybrid-GPU Monitor Reconnection & Hibernation Status:** Added non-zero EDID panel key fallback (`edid_panel_key`) in `resolve_target` for Advanced Optimus / MUX switches, refreshed Start Menu/widgets/radial geometry with a 350ms settle delay on `WM_DISPLAYCHANGE`/`WM_DEVICECHANGE`, reset stale `hibernated` state on rebuild, and reported `covered`/`fullscreen` instead of `static-fallback` during normal occlusion hibernation.
- **Creator YouTube Welcome / Post-Update Screen:** Added a pure-monochrome welcome card shown once after each fresh install or version update; clicking **Subscribe on YouTube** (`https://www.youtube.com/@Hasib_on`) unlocks Lite Wallpaper automatically after 2 seconds.

## 3.0.3 — Bug-Fix Update: Update Link Fix, Live Video & Windows 10 Taskbar

- **Update Link Fix:** GitHub Releases API JSON contains both `"url"` (raw JSON REST endpoint) and `"html_url"` (human webpage). `parse_release_manifest` previously checked `"url"` first, causing **Download Update ↗** and tray update notifications to open raw JSON in the browser instead of the GitHub Releases page. `parse_release_manifest` now prefers `"html_url"`, `sanitize_release_url` rewrites any `api.github.com/repos/...` URL to `https://github.com/.../releases/tag/v...`, `UpdateState::from_json` auto-heals cached `update-state.json` entries on load, and `open_https_url` sanitizes URLs before opening.
- **Update Modal Truncation Polish:** Lowered bullet label rect height in Studio's *"What's New & Fixed"* modal (`22.0` -> `20.0`) so long items cleanly truncate with a single-line ellipsis instead of vertically clipping on narrow windows.
- **Includes All 3.0.2 & 3.0.1 Fixes (#10–#12, #16, #17, #19):** Retains live video/image startup independent of static wallpaper verification, AppData poster storage, monochrome Windows 10 acrylic glass taskbar across all styles, Windows 11-only Start Menu clarity, Start Menu / Phone Link clipping fixes, multi-monitor HUD bounds, Smart App Control fallback/activation retries, RustyFiles compatibility, radial wheel auto-hide, and portrait display detection.

## 3.0.2 — Bug-Fix Update: Live Video Playback & Windows 10 Taskbar Fixes

- **Live Video & Image Startup (#16):** Live Direct3D 11 / DirectComposition playback now attaches independently even when Windows rejects static wallpaper verification (e.g., Windows Spotlight, Slideshow, Span, or Group Policy restrictions). Moved managed composed posters from `Pictures\LiteWallpaper` (often locked or redirected by OneDrive / Controlled Folder Access) to `%LOCALAPPDATA%\LiteWallpaper\posters`, added `PerMonitorV2` DPI context + `IDesktopWallpaper::Enable(true)` + async readback retry + single-monitor `SystemParametersInfoW` fallback + normalized Unicode/canonical path comparison, and preserved legacy `Pictures\LiteWallpaper` cleanup/restore compatibility.
- **Windows 10 Taskbar Glass Styles (#19):** Replaced the `ACCENT_DISABLED` fallback (which turned the Windows 10 taskbar pitch black for `Shelf`, `Pill`, `Islands`, and `Prism`) with monochrome Windows 10 acrylic glass (`ACCENT_ENABLE_ACRYLICBLURBEHIND` with non-zero alpha on build >= 17134, blur fallback earlier). Clamped Windows 10 horizontal `SetWindowRgn` insets to `<= 4` DIPs so the Start button is never clipped, added fullscreen reset and `SWP_FRAMECHANGED`/`RedrawWindow` restore repainting, and added a lightweight 500ms keep-alive reapply on Windows 10 so Explorer hover/flyouts do not flash the bar back to black.
- **Windows 10 Start Menu Clarity (#19):** Custom Start Menu styling relies on Windows 11 XAML Diagnostics; Studio now disables and unchecks Start Menu controls on Windows 10 and displays *"Windows 11 required · Native Windows 10 Start Menu is kept"*.
- **Includes All 3.0.1 Fixes (#10–#12, #17):** Retains Start Menu / Phone Link clipping fixes, multi-monitor Taskbar Live Stats HUD bounds, Smart App Control policy-block fallback & activation retries, RustyFiles compatibility, radial wheel auto-hide, and vertical/portrait display detection.

## 3.0.1 — Bug-Fix Update: Start Menu & Phone Link Clipping, Multi-Monitor HUD & Stability

- **Start Menu & Phone Link Clipping (#17):** Removed forced width/height/alignment clamps from outer Windows 11 Start Menu flex containers (`StartBlendedFlexFrame` / `FrameRoot`), switched work-area DPI measurement to the Start `CoreWindow` monitor (`MonitorFromWindow` + dynamic `GetDpiForWindow`), and added live Phone Link companion detection/styling so neither the Start Menu nor companion sidebar clips across DPIs or screen sizes.
- **Multi-Monitor Taskbar Live Stats HUD (#17):** Expanded `LiteWallpaper.TaskbarTap.dll` shared state (v21) to publish exact per-monitor content, Widgets, and tray bounds from `explorer.exe`. Replaced the blind `0.40 * width` estimate with responsive collision-free fitting that trims trailing metrics or moves/hides cleanly instead of overlapping Start, Search, or secondary-monitor bars, and shifts for Widgets only on primary monitors.
- **Smart App Control Resilience & Activation (#17):** Added `TapStatus::PolicyBlocked` detection (`4551` / `1260` / `577` / `0xC0000428`) so blocked XAML helpers stop retrying and fall back cleanly instead of leaving UI half-broken. `Controller::open_ui()` activates existing Studio windows before spawning and notifies via tray balloon when Windows policy blocks `LiteWallpaper.exe`; `LiteWallpaper.exe` retries window lookup briefly during startup; `Install.ps1` calls `Unblock-File` on installed files; and `InternalName` PE metadata is embedded on all executables.
- **Included Post-3.0.0 Fixes (#10–#12):** Ships RustyFiles desktop/shell compatibility (`5d27927`, #10), radial wheel fullscreen & app-overlap auto-hide (`5d27927`, #11), and vertical/portrait display detection across Duplicate, Per-Monitor, and Span modes (`d544430`, #12).

## 3.0.0 — Adaptive Hardware Engine, Desktop Tools, 31 Widgets, Smooth Crossfade & All Fixes

- **Adaptive Hardware Efficiency Engine & Pre-Unlock Boot Priming:** Closed-loop `AdaptiveGovernor` measures host capabilities and real-time CPU load/frame cadence across Modern, Standard, and Legacy hardware profiles (`Auto / Eco / Quality / Custom`), automatically throttling HUD polling and scaling internal swapchain resolution (`compute_scaled_swapchain_size`) without quality loss on modern desktops — while pre-unlock frame-0 priming ensures your live wallpaper is already ready behind the lock screen at Windows boot.
- **Desktop Tools — Glass Taskbar, Compact Start Menu & Live HUD:** Customize the Windows 11/10 taskbar (**Clear**, **Pill**, **Split**, **Shelf**, **Prism HUD**) alongside a translucent Liquid-Glass / Prism **Start Menu** (now safely clamped across all Windows 11 builds and small screens so right-side controls never clip) and a hardware-monitored **Taskbar Live Stats HUD** (CPU, RAM, GPU, Network, SSD).
- **Liquid-Glass Radial App Wheel (`Ctrl+Alt+Space` / customizable key or mouse, #11):** Frameless spring-animated shortcut ring with crisp native 48px Windows shell icons, shipping with 5 universal Windows defaults (**This PC**, **Browser**, **Task Manager**, **Drive D**, **Settings**), plus automatic hiding when a fullscreen app is active or when any app window overlaps the floating edge tab (with dedicated **Hide on overlap** and **Hide in fullscreen** toggles).
- **31 Native Direct2D Desktop Widgets:** Analog/digital Clocks, Nothing OS dot-matrix widgets, Liquid Glass cards, Audio spectrum/controls, and live System telemetry widgets with draggable positioning, opacity/scale/accent controls, and curated 5-widget starter pack.
- **Smooth Wallpaper Crossfade Transitions & Preloader (#9):** Precompiled HLSL `PS_NV12_CROSSFADE` and `PS_BGRA_CROSSFADE` quintic transitions (`Off`, `300ms`, `500ms`, `1s`), bounded background `WallpaperPreloader` (max 2 items / 64 MB ceiling), and zero-stutter hot media swap across videos, GIFs, and static images.
- **Rich Update Changelog Notifications:** Clicking the glowing `Update X.Y ↗` studio pill opens a monochrome **"What's New & Fixed"** summary modal detailing every highlight and fix alongside the enhanced tray update toast.
- **Community Bug Fixes & Packaging Hardening (#1–#12):**
  - **#1 Desktop Host:** Classic `WorkerW` fallback under `raised-progman` without direct icons, mixed-DPI `TOL = 8` tolerance, unconditional `0x052C` fallback, and explicit unready-output diagnostics.
  - **#2 / #8 AV False-Positive Mitigation & Startup Task Ownership (#5):** Replaced child `icacls.exe` spawns with in-process `.NET` ACL APIs, removed hidden window launch flags, embedded `VERSIONINFO` resources on `LiteWallpaper.TaskbarTap.dll`, hardened Setup Wizard flags (`/highentropyva+ /debug- /subsystemversion:6.01`), fixed Task Scheduler SID/domain/`.\` user matching & **Start with Windows** toggle sync, and updated `SECURITY.md` verification guidance.
  - **#3 / #4 Multi-Monitor & Audio:** Fixed single-monitor `PRIMARY_TARGET` selection, enforced stereo WASAPI prefill & clean EOS draining, and added `audio_domain` reconciliation.
  - **#6 / #7 Legacy WDDM 1.x GPU & Resource Budget:** Bypassed unsupported WDDM 1.x budget HRESULT `2209436776` (`0x8876086A`), added `Present` fallback for unsupported flip flags, and reopened software `RGB32` readers cleanly without `MF_SOURCE_READER_D3D_MANAGER`.
  - **#10 RustyFiles Desktop & Shell Mode Compatibility:** Excluded `rustyfiles.DesktopCover` / `rustyfiles.CornerPatch` shell overlays and unowned non-app `WS_EX_TOOLWINDOW` surfaces from fullscreen, focused-app, taskbar, and occlusion coverage detection, and added `rustyfiles.exe` `Progman`/`WorkerW` topology support so clicking or using RustyFiles' desktop never stops live wallpapers.
  - **#11 Radial Wheel Fullscreen & App-Overlap Auto-Hide:** Automatically hides the floating edge trigger tab and open radial wheel in fullscreen apps/games, hides the floating tab whenever an app window overlaps it, and adds **Hide on overlap** / **Hide in fullscreen** toggles in Desktop settings.
  - **#12 Vertical & Portrait Display Detection:** Added per-monitor-v2 DPI enforcement, `DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME` GDI device matching, and rotated bounds resolution (`90`/`270` deg) plus relaxed unique-monitor poster fallback so vertical/portrait monitors are reliably detected and work across Duplicate, Per-Monitor, and Span modes.

## 2.1.0 — Linux KDE Plasma, Update Notifications & Faster Previews

- **Linux KDE Plasma is here:** Native Linux port for KDE Plasma 6 / 5 (Wayland + X11) with the same pure-Rust core, the monochrome studio UI, KGlobalAccel hotkeys, PipeWire/PulseAudio auto-mute and a tray icon. Ships as a Debian/Ubuntu `.deb` and a portable `.tar.gz` (x86_64). **Note:** due to limited resources the Linux version has not been tested as thoroughly as Windows; we would appreciate your feedback via GitHub Issues.
- **Built-in update notifications (Windows):** The runtime checks GitHub Releases at startup and every 6 hours using the built-in WinHTTP stack (no extra dependencies). A new version shows a one-time tray notification, an "Update available" tray menu item, and a small glowing `Update X.Y ↗` pill in the studio header. Nothing is downloaded or installed automatically.
- **Faster previews, less memory:** Wallpaper previews load about 17× faster and use about 97% less preview RAM compared with 2.0.0.
- **Cold start in about 37 ms** (37.44 ms median measured on the Linux runtime).
- **New and improved controls:** Global hotkeys, per-app smart pause (pause wallpaper when chosen apps are in front), light/dark auto-switch by time of day, and cleaner synchronized audio.
- **Bug fixes:** Community-reported issues #1–#5 and other Windows/Linux audio, setup and policy problems resolved.
- **Version display:** The studio sidebar now shows the real build version (`2.1`) taken from the build identity instead of a hard-coded label.

Everything from 2.0.0 is retained: pure-Rust Win32 + Direct3D 11 + Media Foundation + Direct2D, hardware DXVA decode, `Fill`/`Fit`/`Stretch`/`Center` framing, `Per-Monitor`/`Duplicate`/`Span`, FPS caps, speed `0.10×`–`4.00×`, hardware color controls, WASAPI audio and occlusion-based auto-pause.

## 2.0.0 — Pure Native Rust Engine, Monochrome Sunlit UI & Brand Overhaul

- **Full Pure-Rust Workspace Port (`litewall-core`, `litewall-win`, `litewall-media`, `litewall-runtime`, `litewall-ui`):**
  - Replaced legacy C++/CMake executables with two self-contained static-CRT Windows x64 binaries (`LiteWallpaper.exe` and `LiteWallpaper.Runtime.exe`) with zero external VC++ redistributables, WebView, or Electron dependencies.
- **Sculpted 3D Monochrome Prism Brand & System-Wide Icon Parity:**
  - Redesigned the official emblem (`assets/branding.png`, `logo.png`) and built a Win32-compliant 9-resolution uncompressed BGRA+PNG icon (`assets/lite-wallpaper.ico`, `16px`–`256px`).
  - Applied uniform icons across `LiteWallpaper.exe`, `LiteWallpaper.Runtime.exe` (`WNDCLASSEXW`), the runtime system tray, `LiteWallpaper-2.0.0-Setup.exe` (`LoadImage` + `WM_SETICON`), Start Menu & Desktop shortcuts, and automatic Windows Shell icon cache refresh (`SHChangeNotify` + `ie4uinit.exe -show`) during installation so Task Manager, Explorer, and the taskbar update immediately.
- **Pure Monochrome Sunlit UI & Setup Wizard:**
  - Aligned 2-column Direct2D interface across three streamlined views (**Wallpaper**, **Playlists**, **Preferences**) with zero diagnostics clutter, focused transport controls, responsive scaling (`1100×660` to 4K DPI), drag-and-drop import, cached stills, and `0 MB` UI memory footprint when closed.
  - Added dark custom-themed **Lite Wallpaper Setup Wizard** (`LiteWallpaper-2.0.0-Setup.exe`) embedding and SHA-256 verifying the exact portable package payload with custom directory selection, shortcut toggles, and Task Scheduler startup options.
- **Expanded Media Pipeline & Workflow Controls:**
  - Hardware DXVA `NV12` video decode (`H.264`, `HEVC`, `AV1`) paired with `D3D11_USAGE_DEFAULT` (`BindFlags: 0`) `UpdateSubresource` BGRA upload for animated **GIFs** and static images up to **8K**.
  - Added **Center** framing alongside **Fill / Fit / Stretch**, **Per-Monitor / Duplicate / Span** output modes, frame rate caps (**Native / 30 / 60 / 120 FPS**), speed control (`0.10×`–`4.00×`), hardware video processor color controls (**Brightness / Contrast / Saturation / Hue / Sharpness**), and **WASAPI** audio with fullscreen and concurrent-audio auto-mute.
- **Root-Cause Runtime Self-Healing & Auto-Recovery Fixes:**
  - Added active `DXGI_STATUS_OCCLUDED` recovery probing (`VideoPresenter::test_occlusion()` every `500ms` while occluded) and presentation-change wake events so playback resumes immediately when the desktop returns.
  - Added stale async `OnReadSample` guard preventing Media Foundation `source.pending` stalls across rapid seeks/switches.
  - Added Windows 11 `raised-progman` Z-order & visibility self-healing (`DesktopHost::ensure_attached()`) on desktop reveal, unlock, resume, and shell reorder events.
  - Unified all runtime failure/fallback paths under a single bounded exponential auto-recovery ladder (`250ms`–`30s`) and added COM initialization (`ComInit`) for image/GIF `--preview` inspection.

## 1.1.2: poster publish fix

- **Root cause: composed poster rename raced its own WIC stream.** `compose_output_poster`
  wrote the pending PNG, committed the encoder, released only the stream pointer, and
  immediately called `MoveFileExW`. The frame and encoder still held the file open, so the
  publish failed with `ERROR_SHARING_VIOLATION` (32). The topology transaction treated the
  unverified poster as an unsupported target, never built the video host, and reported only
  the generic static fallback. The encoder, frame and stream are now released before the
  atomic publish; transient sharing/access errors get a short bounded retry.
- **The fallback reason is now visible.** Poster composition/installation errors are retained
  and reported as the output blocker and top-level status error, instead of being swallowed.
- **Regression test.** `product-tests` composes a valid PNG into a private temporary
  directory, verifies publication, and verifies reuse. This fails on the pre-fix code because
  the publish step cannot rename the still-open pending file.
- No UI layout, runtime architecture, decoder, presenter, coverage, topology, thread or timer
  design changed. The 1.1.1 monochrome control app and all 1.1.0 fixes remain.

## 1.1.1: monochrome refinement of the 1.1.0 control app

- **Refined, not replaced.** The 1.1.0 layout, navigation, page composition, control IDs and
  behavior are retained. The rejected 1.2.0 editorial/dashboard experiment is not part of this
  release; only presentation changed.
- **Neutral monochrome surface.** The blue/green accent system is gone: black and gray only,
  flat shell, restrained single-pixel borders, consistent 8–10 px radii, a grayscale brand
  asset, white primary actions and a selected-destination block in white. No gradients,
  shadows, neon, blur or decorative color.
- **Typography and alignment.** Card titles, overlines, metadata and library rows use a more
  legible scale; values and labels align to the same 18 px content edge; the About column uses
  hairline sections instead of stacked cards; the Preferences optimizer area no longer
  stretches into empty space.
- **Truthful states.** ERROR is now a first-class page chip, the preview names an unavailable
  source, and the footer keeps the full explanation. Empty library and empty playlist states
  remain explicit. The default window opens without a misleading focus ring on Add.
- **Minimum-size behavior.** The library list uses whole rows in the compact layout, scrolls the
  selected row into view, and cannot collide with the action buttons. The 200% layout was
  captured through a test-only DPI hook; the hook is excluded from the shipped build.
- **No runtime change.** No decoder, presentation, coverage, topology, thread, timer or polling
  code changed. The UI still paints only on change and closing it exits the UI process.

## 1.1.0: redesigned control app, measured memory work, Windows 10 coverage fix

- **Complete control-app redesign.** New navigation rail with drawn icons, page headers and an accurate runtime-state chip, premium card surfaces, consistent 4/8/16/24 spacing, Segoe UI Variable typography with Segoe UI fallback, segmented Fill/Fit/Stretch controls, quiet toggle switches, refined dropdowns/sliders/library rows, real empty states for library/preview/playlist, and a transport footer. The window uses a dark caption on Windows 11 and current Windows 10 (attribute 20 with 19 fallback), rounded corners where supported, and no custom frame hacks. All existing functions and control IDs are preserved; policies remain only in Preferences and live visuals/speed remain on Wallpaper. Closing the window still exits the UI process.
- **Windows 10 coverage fix.** `DWMWA_SYSTEMBACKDROP_TYPE` is a Windows 11 22621+ attribute. On Windows 10 the query fails and the classifier previously treated every window as uncertain, so a fully covered desktop could never issue a coverage certificate. An unsupported attribute is now correctly read as "no system backdrop"; real DWM failures remain uncertain. Covered playback can pause on Windows 10 instead of rendering behind windows.
- **No per-launch composed-poster writes.** Per-display static posters are named by a hash of the source poster revision, output geometry and fit, written atomically and reused when intact. The old code wrote a new `beta-<GUID>.png` on every runtime start and repeated the WIC decode/scale. The in-memory composed-poster cache is capped at 12.
- **Bounded, path-keyed UI still cache.** Library thumbnails are cached by poster path and only newly visible rows are decoded; re-filtering or scrolling no longer re-decodes the same stills. The preview stays 1280×720 and the cache is bounded by the 64-item library plus one preview.
- **Measured memory attribution.** `status`/`diagnostics` now report process working set, private working set/commit, pagefile usage, paged/nonpaged pool, page faults, DXGI local/shared GPU usage, decoder retained frames/surface budget and an arithmetic swapchain estimate. Preferences → Build & diagnostics shows the live values. A new report explains why different laptops report different memory and includes isolated 1080p30/60, 1440p30 and 4K30/60 measurements.
- **Actionable media errors.** Media Foundation failures now carry a plain-language cause where one is verified: missing codec / Windows N Media Feature Pack, unsupported hardware decode, unsupported file format, corrupt file, no video stream, I/O error. Unmapped HRESULTs add nothing invented.
- **Accessibility and state accuracy.** Combos and edits have explicit accessible names; toggle buttons report as check buttons with On/Off state; failed startup-task changes restore the displayed toggle. The display combo no longer claims "Static fallback" before the runtime has decided.
- **No runtime architecture change.** Still event-driven, demand-driven, one decoder domain per asset/adapter, at most three retained decoded frames and one presenter per output. No polling, helper process, new runtime thread, or memory-trimming trick.

## 1.0.3: release integrity and recovery hardening

- The installer is compiled from the exact portable ZIP produced in the same run, and the build fails unless the payload embedded in the Setup executable is byte-identical to that ZIP (root, version, commit, every file hash). The release pipeline no longer hard-codes the archive root; it discovers and cross-checks it. A new `check-package.ps1` gate runs in the build, in CI and in fixture tests.
- Release metadata is measured from this run's artifacts and logs: version, commit, sizes, SHA-256 hashes and the CTest pass count are read from the outputs, not typed in. A stale hard-coded test tally was removed, and a generated verification report lists what was and was not verified.
- Startup mapping recovery is bounded and event-anchored: fast ladder (250 ms / 1 s / 3 s / 8 s / 15 s) plus a 60 s tail, five times maximum, re-armed by shell, display and lifecycle events; desktop-pending waits for native evidence and an exhausted recovery stays quiet. No polling, no new thread.
- Windows fit **Span** is now a named blocker (wallpaper-position). The control app detects it during Apply and offers to set the fit to **Fill** and continue, after a short confirmation, because it changes a Windows setting. The status line states "Windows fit is Span".
- The production host-qualification rule moved to one shared predicate used by both the topology check and the tests; the test-only Windows-build pin that never existed in production was removed.
- A terminal decoder exit writes a small breadcrumb (reason, version, commit, time) that `status` and the control app report as guidance; the next successful start clears it.
- IPC replies that would exceed the 16 KiB pipe limit degrade to an explicit bounded error document instead of terminating inside the write; the boundary is covered by tests.
- Offline optimizer copies are sized for one explicit display (selected output, else primary) following the current Windows fit: Fill covers, Fit contains, Stretch maps per axis, High Quality keeps detail; never upscaled; exact integer sizing so the same inputs always give the same target; the plan records the display, refresh, fit and display count, and labels the estimated size as rough.
- Interrupted conversions are retryable: unique per-attempt partial names plus a stale-partial sweep that runs only while the conversion mutex is held and only for files older than an hour.
- The generated-poster cache deletes a file only when no live display references it and Windows is not currently showing it.
- Autostart diagnostics record the actual Task Scheduler state and any leftover legacy Run key; the obsolete stored command was removed.
- Installing registers a per-user Apps and Features entry (HKCU, no elevation); uninstall removes it when it points at that installation.
- Windows CI added: configure/build with the shipped feature set, full CTest suite, release-script contracts and package-integrity fixtures, then package + setup + cross-check with artifact upload.
- Still unofficial and unsigned: no author identity, license or support URL is configured, and the release notes say so. No change to decode, presentation, coverage or topology architecture.

## 1.0.2: reliability fixes

- Fixed motion staying off after login when the session was still reported as locked. The lock state is now read from the session and from the input desktop, and re-checked on later desktop events without any timer, instead of once at startup.
- Fixed the low-memory static fallback never clearing. The runtime re-reads current memory on later events and at least every 15 seconds while the fallback is active (it no longer needs the separate high-memory signal and never depends on an unrelated event), waits at least 10 seconds to avoid start/stop churn, and Apply or Resume clears a stale state at once. Genuine low memory still keeps the static wallpaper.
- Apply now sends the stored display identity with the monitor path, and an existing saved assignment whose path changed is migrated instead of duplicated. Saved configurations keep working.
- The status line states the real reason when motion is not playing (locked session, low memory, paused, fullscreen, covered, power policy, unresolved display, static fallback).
- Offline optimization: a copy is offered only for about 2x fewer decoded pixels, a lower frame rate, or a compatibility need (not for file size alone). Frame-rate capping no longer halves a 45 FPS source to 22.5. A result that is not smaller and reduces nothing is discarded. The rotated-video message no longer promises a conversion that cannot be made. The original is never modified.
- About, installer and version strings now agree on 1.0.2, and the comparison card is labeled as one earlier test of Lite 0.5 and includes the metric where Lively was lower.
- No change to decode, presentation, coverage or topology architecture. Builds remain unsigned; no source license is chosen.

## 0.6.4 Beta release candidate — final engine pass

- System resume rebuilds playback automatically after an armed suspend release, using native events and preserving independent inhibits. Stop cancels restore intent; duplicate wake notifications do not rebuild an active decoder.
- Relinking a moved original preserves the reversible optimized-copy relationship when cached size/revision evidence matches. A replacement with different identity detaches stale links; relinking also works at library capacity.
- Restore and system suspension have truthful status labels. Final real reboot/logon and physical sleep/wake checks remain pending.
- Supported native video filters and immediate Reset are on Wallpaper below Playback; no separate Adjustments page. Policies remain only in Preferences.
- Interrupted startup topology transactions remain Waiting for desktop and recover from shell/display events. Verified native posters are not redundantly reinstalled.
- Fixed startup phase timestamps expose process, shell, topology, host, device, decoder, first decoded sample and successful Present boundaries.
- Offline preparation accounts for monitor refresh, retains cinematic rational rates and allows High Quality to retain source detail. Ideal sources are not recompressed without a useful expected benefit.
- No new runtime thread, polling loop, decoder or rendering pass. The local original/prepared comparison is documented separately; it is not a universal savings claim.
- Actual final-build reboot/logon verification remains required before a 1.0 release; public identity, license and signing remain unconfigured.

## 0.6.3 Beta release candidate

- Rebuilt native control UI using Direct2D/DirectWrite and cached WIC stills; pure-black shell, fixed footer and independent clipped panes.
- Separated product model, layout, rendering, interaction, IPC and background work.
- Stable logical keyboard order, native slider accessibility names and legacy selection policy recovery.
- Runtime-owned notification icon with Open, Pause/Resume, playlist Next/Previous, Stop & restore and Exit; TaskbarCreated recreation.
- Immediate compatible per-output policy updates retain decoder/host ownership; independent inhibit sources remain independent.
- Installed 0.5 fullscreen Release failure reproduced with actual Chrome video and its no-redirection style; current candidate verified with that real app.
- Public publication remains deferred; unsigned local candidate, owner identity/license decisions pending.

## 0.6.2 Beta candidate

- Final native black UI and approved branding; cached still preview and file information.
- Library/playlists, per-output framing/settings, speed, supported live adjustments and policies.
- Optional runtime-only startup and offline prepared copies preserving originals.
- Guarded media compatibility and two-output adapter-domain architecture.
- Correct fullscreen admission including composition-only foreground windows.
- Immediate policy synchronization and older-runtime replacement on Apply.
- Compiled identity, per-user installer/removal and release integrity pipeline.

Public release awaits owner identity/license decisions. Historical architecture failures and local performance evidence remain in docs and Git history; no universal performance claim is made.
