# Install Lite Wallpaper 2.0.0

Builds without a trusted Authenticode signature are unsigned. Compare SHA-256
digests against SHA256SUMS.txt or package.json before installing.

## Install and use

1. Run `LiteWallpaper-2.0.0-Setup.exe` for the guided per-user installer, OR
   extract the whole ZIP and run `Install.cmd` (or launch `LiteWallpaper.exe`
   directly for portable use; keep `LiteWallpaper.Runtime.exe` beside it).
   No bundled DLLs or administrator rights are required.
   Run from Windows File Explorer. Launches from inside another MSIX app are
   rejected so writes are never redirected away from normal Windows login.
2. Add a local supported video, GIF, or image, select output and framing, then
   click **Apply**.
3. Configure policies in **Preferences**, then close the window to leave only
   the background runtime running (`0 MB` UI footprint when closed).
4. **Pause/Resume** preserves playback position. **Restore** exits the runtime
   and returns Windows to your static desktop background.

**Start with Windows** creates one per-user Task Scheduler logon task
(`"Lite Wallpaper Startup"`) invoking `LiteWallpaper.Runtime.exe --autostart`
with normal privileges and zero UI launch.

## Upgrade and uninstall

Close the UI window, then run the new Setup executable or `Install.cmd`.
Previous active wallpaper state, library, playlists, settings, and startup
choice are preserved automatically while executables and Explorer/Task Manager
icon caches refresh cleanly. Run `Uninstall.cmd` or Windows Settings > Apps to
remove binaries, shortcuts, and the startup task while keeping `%LOCALAPPDATA%\LiteWallpaper`.

## Package integrity

`Install.cmd` verifies every file listed in `package.json` against its recorded
SHA-256 digest before installation. Verify the installer payload standalone with
`LiteWallpaper-2.0.0-Setup.exe --verify-payload`.
