LITE WALLPAPER 4.1.0

A lightweight native Windows live-wallpaper engine powered by pure Rust,
Direct3D 11, Media Foundation, WASAPI, and Direct2D. Zero C++ runtime DLLs,
zero WebView or Electron overhead.

QUICK START
1. Run LiteWallpaper-4.1.0-Setup.exe (or extract the script-free portable ZIP
   and run LiteWallpaper.exe directly) for a per-user installation. You can
   choose any writable install folder, Desktop/Start Menu shortcuts, and Windows
   startup behavior. Zero .cmd/.ps1 scripts, administrator permission, or VC++
   redistributable are required.
2. Add local videos (MP4/MKV/MOV/WebM), animated GIFs, or static images
   (up to 8K) via drag-and-drop or + Add wallpaper, pick a display and
   Fill/Fit/Stretch/Center, and click Apply.
3. Pause/Resume keeps playback state. Restore stops the runtime and restores
   previous static wallpapers. Closing the control window exits the UI cleanly
   while the runtime keeps playing.
4. Power policies, WASAPI audio mute/volume, FPS caps, playback speed, live
   hardware color controls, startup, playlists, and offline optimization are
   inside the app.

WHAT 4.1.0 INCLUDES
- Liquid Glass File Explorer (v7): Seamless clipped frosted titlebar, adjustable
  blur, segmented drive bars & icon pills with clean COM teardown.
- Liquid Glass Panels (v6): Pure Liquid Glass Notification Center & Quick
  Settings with real 0-40px blur, white overflow fix & PLM standby wake.
- 70x Lower Idle CPU & ~21 MB RAM: 0.31% core idle CPU, 250x-1156x fewer page
  faults & 8.6x faster cold shell startup (136 ms).
- Reworked Taskbar Glass (v43 / Start v30): True concave Notch, frosted Tiles,
  zero-jitter SmoothIslands & adaptive dark ink.
- Instant Boot & Low-End Ready: Locked curated defaults, hidden lock-svc launch
  & automatic legacy PC blur degradation.
- Studio Polish: Real vector social icons, Explorer & Panels tabs & deduped
  optimized library.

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
with: LiteWallpaper-4.1.0-Setup.exe --verify-payload.
