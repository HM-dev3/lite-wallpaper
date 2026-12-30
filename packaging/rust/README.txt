LITE WALLPAPER 4.1.4

A lightweight native Windows live-wallpaper engine powered by pure Rust,
Direct3D 11, Media Foundation, WASAPI, and Direct2D. Zero C++ runtime DLLs,
zero WebView or Electron overhead.

QUICK START
1. Run LiteWallpaper-4.1.4-Setup.exe (or extract the script-free portable ZIP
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

WHAT 4.1.4 INCLUDES
- Quick Settings Split Pills (#98): Seamless 0px Wi-Fi & Bluetooth inner seam
  across pill, rounded & square tile shapes (Panels TAP v9).
- Taskbar Hover Orb Fix (#98): Removes circular hover/active orbs on app icons
  and the Start button across all custom taskbar styles (Taskbar TAP v48).
- Taskbar Contrast & Win10 Fix (#96, #97): Light/dark icon font adaptation and
  Windows 10 taskbar border/acrylic compatibility fix.
- Start Menu Recovery Fix (#96): Fixes overlay flapping after Explorer restart
  with deferred burst reapply and dead-dispatcher recovery (Start TAP v32).
- Instant Glass File Explorer (#96): Fast WinUI attach on every open, removing
  the opaque header bar and vertical pane separator (Explorer TAP v9).
- Explorer Text Contrast (#96): Alpha-preserving black/white ink across the nav
  tree, headers, file list, status bar, and caption buttons.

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
with: LiteWallpaper-4.1.4-Setup.exe --verify-payload.
