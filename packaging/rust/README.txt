LITE WALLPAPER 4.1.2

A lightweight native Windows live-wallpaper engine powered by pure Rust,
Direct3D 11, Media Foundation, WASAPI, and Direct2D. Zero C++ runtime DLLs,
zero WebView or Electron overhead.

QUICK START
1. Run LiteWallpaper-4.1.2-Setup.exe (or extract the script-free portable ZIP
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

WHAT 4.1.2 INCLUDES
- Bulk Folder Import (#82): + Folder recursive scan, IFileOpenDialog
  multi-select & 2,048-item library/playlist limit.
- Island Hover & Controls (#91): Self-healing hover re-arm stops rapid-sweep
  lockout; Controls tab drives active media playback.
- Fullscreen & Windhawk (#84, #85, #88): Auto-hide F11 Chromium detection &
  stops false Windhawk taskbar pauses.
- Widgets Quote & Reset Fix (#83, #90): Real keyboard focus for Quote/Note
  typing, corrupt JSON backup & safe linked preset switches.
- Explorer & Panels Glass (#87, #91): Details Pane, split Quick Settings pills,
  overflow/input flyouts, drag-drop fix & Start Menu burst limiter.
- Studio Light Mode & Snowfall (#85): Monochrome Dark/Light Studio theme toggle
  & Snowfall defaults OFF.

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
with: LiteWallpaper-4.1.2-Setup.exe --verify-payload.
