LITE WALLPAPER 4.1.6

A lightweight native Windows live-wallpaper engine powered by pure Rust,
Direct3D 11, Media Foundation, WASAPI, and Direct2D. Zero C++ runtime DLLs,
zero WebView or Electron overhead.

QUICK START
1. Run LiteWallpaper-4.1.6-Setup.exe (or extract the script-free portable ZIP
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

WHAT 4.1.6 INCLUDES
- 0 MB Covered Hibernation & Wake (#105): Maximized apps pause video to 0 MB
  VRAM (~0.6% idle CPU, 0.0 ms toast hook) and resume cleanly on Win+D / uncover.
- Island Toasts, Accents & Contrast (#102, #101, #99, #88): Locale-safe toast
  cloak, accent-colored sliders, glass luminance contrast & fast fullscreen poll.
- Island Panic & Non-Mod-16 NV12 Fix (#117, #118): Safe volume slider clamps,
  coded-height NV12 plane offsets & chroma edge insets, clearer paused status.
- Taskbar & Start Fixes (#109, #116): Hover dock wake, auto-hide safety, Win10
  combine/height fix, DPI-scaled power pill & Start Menu retry watchdog.
- Redesigned Verification & Discord Community: Clean monochrome YouTube
  verification modal + optional Discord invite (https://discord.gg/mwfHqfJZp)
  for community help, issues, and suggestions.
- Studio & Widget Polish (#110, #107): Saves Taskbar Tweaks tab (31) and adds
  an 18 DIP drag strip above unlocked custom HTML/CSS/JS widgets.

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
with: LiteWallpaper-4.1.6-Setup.exe --verify-payload.
