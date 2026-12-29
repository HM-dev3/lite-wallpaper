LITE WALLPAPER 4.1.1

A lightweight native Windows live-wallpaper engine powered by pure Rust,
Direct3D 11, Media Foundation, WASAPI, and Direct2D. Zero C++ runtime DLLs,
zero WebView or Electron overhead.

QUICK START
1. Run LiteWallpaper-4.1.1-Setup.exe (or extract the script-free portable ZIP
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

WHAT 4.1.1 INCLUDES
- Startup Fix (Win10 #80): Priority-7 Task Scheduler retry, HKCU\Run fallback &
  graceful Setup completion if startup registration is blocked.
- Redesigned Dynamic Island Hub (#81): Permanent full-width labeled pill tab
  bar & Focus timer tab toggle in Desktop Studio -> Island.
- Per-Widget Auto-Snap (#79): Magnetic X/Y start/center/end snapping with live
  monochrome alignment guides & Alt temporary bypass.
- Mond Rainmeter Clock (#77): New #73 geometric Anurati-style vector clock with
  12h/24h support & auto-fitted wide tracking.
- CI-Built Releases (#78): Official packages built directly by public GitHub
  Actions CI with SHA-256 digests printed in CI logs.
- Clean Repo: Removed Telegram links & kept Setup ACL writes idempotent.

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
with: LiteWallpaper-4.1.1-Setup.exe --verify-payload.
