LITE WALLPAPER 4.0.0

A lightweight native Windows live-wallpaper engine powered by pure Rust,
Direct3D 11, Media Foundation, WASAPI, and Direct2D. Zero C++ runtime DLLs,
zero WebView or Electron overhead.

QUICK START
1. Run LiteWallpaper-4.0.0-Setup.exe (or extract the ZIP and run Install.cmd)
   for a per-user installation. You can choose any writable install folder,
   Desktop/Start Menu shortcuts, and Windows startup behavior. No
   administrator permission or VC++ redistributable is required.
2. Add local videos (MP4/MKV/MOV/WebM), animated GIFs, or static images
   (up to 8K) via drag-and-drop or + Add wallpaper, pick a display and
   Fill/Fit/Stretch/Center, and click Apply.
3. Pause/Resume keeps playback state. Restore stops the runtime and restores
   previous static wallpapers. Closing the control window exits the UI cleanly
   while the runtime keeps playing.
4. Power policies, WASAPI audio mute/volume, FPS caps, playback speed, live
   hardware color controls, startup, playlists, and offline optimization are
   inside the app.

WHAT 4.0.0 INCLUDES
- Dynamic Island & Top Control Bar (Notch/Dynamic/Twin/Orb/Edge/Menu Bar)
  with mascots, aura themes, sliders, notifications & fixed Next button.
- 54 Native Direct2D Desktop Widgets with wallpaper-linked presets (#24) &
  conditional visibility, plus 8 Animated Cursor Packs (LiteWallpaper.Cursors.pak).
- Browser/URL & YouTube wallpapers (dynamic Edge WebView2), Lock Screen Win+L
  sync + Live Standby, Winter Snowfall Studio ambiance & curated defaults.
- Shared D3D11 GPU device & tight hibernation (up to 85% lower hibernated RAM),
  Taskbar TAP v33 / Start TAP v28, playlist rotation modes (#25), and fixes
  for #32, #34, #35, #37, stale maximized wallpaper & Studio close crash.

START WITH WINDOWS
On by default for fresh installs; existing user choices are preserved. Creates
one current-user Task Scheduler logon task ("Lite Wallpaper Startup") that
launches LiteWallpaper.Runtime.exe --autostart with normal user privileges and
no UI. Toggle off in Preferences or run Uninstall.cmd to remove the task.

UPGRADE AND UNINSTALL
Close the control window, then run Setup or Install.cmd. Your library,
settings, playlists, and startup preferences are kept. Uninstall.cmd removes the
installed files, shortcuts, and startup task while preserving
%LOCALAPPDATA%\LiteWallpaper and your original media files.

INTEGRITY
Builds without a trusted Authenticode signature are unsigned. Compare SHA-256
against SHA256SUMS.txt or package.json. Verify Setup payload integrity anytime
with: LiteWallpaper-4.0.0-Setup.exe --verify-payload.
