LITE WALLPAPER 3.0.4

A lightweight native Windows live-wallpaper engine powered by pure Rust,
Direct3D 11, Media Foundation, WASAPI, and Direct2D. Zero C++ runtime DLLs,
zero WebView or Electron overhead.

QUICK START
1. Run LiteWallpaper-3.0.4-Setup.exe (or extract the ZIP and run Install.cmd)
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

WHAT 3.0.4 INCLUDES
- Pure monochrome sunlit Direct2D UI & matching Setup Wizard with sculpted
  3D prism icon embedded uniformly across every executable and shortcut.
- Adaptive Hardware Efficiency Engine, pre-unlock frame-0 boot priming, and
  legacy WDDM 1.x compatibility alongside zero-copy HW NV12 / SW NV12 / RGB32
  decode and D3D11 USAGE_DEFAULT BGRA image/GIF playback.
- Desktop Tools: Glass/Shelf/Clear Taskbar, Compact Glass Start Menu, Live HUD,
  31 interactive Desktop Widgets, and Liquid-Glass Radial App Wheel.
- Smooth GPU Crossfade transitions (Off / 300ms / 500ms / 1s) with preloader,
  per-monitor/duplicate/span multi-display, WASAPI audio, and Update Changelog.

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
with: LiteWallpaper-3.0.4-Setup.exe --verify-payload.
