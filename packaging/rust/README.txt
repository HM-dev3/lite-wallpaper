LITE WALLPAPER 4.1.5

A lightweight native Windows live-wallpaper engine powered by pure Rust,
Direct3D 11, Media Foundation, WASAPI, and Direct2D. Zero C++ runtime DLLs,
zero WebView or Electron overhead.

QUICK START
1. Run LiteWallpaper-4.1.5-Setup.exe (or extract the script-free portable ZIP
   and run LiteWallpaper.exe directly) for a per-user installation. You can
   choose any writable install folder, Desktop/Start Menu shortcuts, and Windows
   startup behavior. Zero .cmd/.ps1 scripts, administrator permission, or VC++
   redistributable are required.
2. Add local videos (MP4/MKV/MOV/WebM), animated GIFs, or static images
   (up to 8K) via drag-and-drop, + Add Files, or + Folder (up to 2,048 items),
   pick a display and Fill/Fit/Stretch/Center, and click Apply.
3. Pause/Resume keeps playback state. Restore stops the runtime and restores
   previous static wallpapers. Closing the control window exits the UI cleanly
   while the runtime keeps playing.
4. Power policies, WASAPI audio mute/volume, FPS caps, playback speed, live
   hardware color controls, startup, playlists, Studio theme, and offline
   optimization are inside the app.

WHAT 4.1.5 INCLUDES
- Draggable & Lockable Island: Drag the compact Island directly to place it
  anywhere, lock/unlock via its header padlock or Studio, and reset anytime.
- Start Menu Freeze & Dual-TAP Fix (#115, #111, #96): Eliminates the 550 ms
  reapply loop, lowers XAML priority so clicks win, and safely recycles stuck
  legacy Start/Search host processes during upgrades (Start TAP v33).
- Instant Glass File Explorer Blur (#111): Faster cold-open blur attachment
  with retry timer, DWMSBT_TRANSIENTWINDOW fallback, and accurate close counts.
- Lock Screen Startup Color Fix (#108): Strict BGRA format/stride checks +
  D3D11 Flush before readback with faster software-decode fallback.
- Dynamic Island Fixes (#101, #114, #104, #99, #100): Accent propagation,
  squiggle progress bar, morphing dot nav, ring battery, full AM/PM clocks,
  smooth slider dragging, hidden zero-peek, glass contrast & refined Cat orb.
- Mond Clock, Widgets & Studio (#95, #100, #110): Bolder stencil Mond clock,
  crisper widget/radial contrast, version-only Welcome & saved tab/scroll state.

START WITH WINDOWS
On by default for fresh installs; existing user choices are preserved. Creates
one current-user Task Scheduler logon task ("Lite Wallpaper Startup") that
launches LiteWallpaper.Runtime.exe --autostart with normal user privileges and
no UI. Toggle off in Preferences or run LiteWallpaper.exe --uninstall to remove the task.

UPGRADE AND UNINSTALL
Close the control window, then run Setup (or extract the new portable ZIP).
Your library, settings, playlists, and startup preferences are kept. Windows
Settings > Apps or LiteWallpaper.exe --uninstall removes the installed files,
shortcuts, and startup task while preserving %LOCALAPPDATA%\LiteWallpaper and
your original media files.

INTEGRITY
Builds without a trusted Authenticode signature are unsigned. Compare SHA-256
against SHA256SUMS.txt or package.json. Verify Setup payload integrity anytime
with: LiteWallpaper-4.1.5-Setup.exe --verify-payload.
