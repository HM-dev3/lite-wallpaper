# Install Lite Wallpaper 4.0.0

## Download & Verify

Download official release assets from the [GitHub Releases](https://github.com/HM-dev3/lite-wallpaper/releases/latest) page:

- **`LiteWallpaper-4.0.0-Setup.exe`** — Guided monochrome Setup Wizard (recommended for most users). Embeds and cryptographically verifies the exact portable package payload before installation.
- **`LiteWallpaper-4.0.0-windows-x64.zip`** — Standalone portable package with `Install.cmd` / `Uninstall.cmd`.
- **`SHA256SUMS.txt`** — Authoritative SHA-256 digests for all release assets.

Verify your download in PowerShell before running:

```powershell
Get-FileHash .\LiteWallpaper-4.0.0-Setup.exe -Algorithm SHA256
Get-FileHash .\LiteWallpaper-4.0.0-windows-x64.zip -Algorithm SHA256
```

You can also verify the Setup Wizard's embedded payload directly without installing:

```powershell
.\LiteWallpaper-4.0.0-Setup.exe --verify-payload
```

> **Note on code signing & Smart App Control:** Release builds are currently unsigned unless accompanied by a valid Authenticode signature. Windows SmartScreen may display an informational prompt on first launch, and Windows 11 Smart App Control in strict *On* mode may block unsigned binaries altogether. Always verify commit/tag, release notes, and SHA-256 hashes from `HM-dev3/lite-wallpaper`. Never disable Windows security globally.

---

## Guided Setup Wizard (Recommended)

1. Run `LiteWallpaper-4.0.0-Setup.exe`.
2. Choose any writable installation directory (defaults to `%LOCALAPPDATA%\Programs\LiteWallpaper` — no administrator permission required).
3. Select optional **Start Menu shortcut**, **Desktop shortcut**, and **Start with Windows** preferences.
4. Click **Install**. Setup stops/restores any prior runtime cleanly, validates every file against `package.json`, installs the self-contained static-CRT binaries (`LiteWallpaper.exe` and `LiteWallpaper.Runtime.exe`), flushes the Windows Shell icon cache so Task Manager and Explorer show the latest emblem immediately, and registers an optional per-user Apps & Features entry.

---

## Portable & Scripted Install

1. Extract `LiteWallpaper-4.0.0-windows-x64.zip` completely into a stable folder.
2. **Per-user script install:** Run `Install.cmd` (or pass custom flags to `Install.ps1`, e.g. `-InstallDir 'D:\Apps\LiteWallpaper' -DesktopShortcut`).
3. **Pure portable mode:** Launch `LiteWallpaper.exe` directly from Windows File Explorer, keeping `LiteWallpaper.Runtime.exe` in the same folder. Zero external C++ redistributables or DLLs are required.

> Launching from inside a third-party MSIX-sandboxed file manager is intentionally rejected so settings are never silently redirected away from Windows logon startup.

---

## First-Time Usage

1. Click **+ Add wallpaper** or drag and drop local **MP4 / MKV / MOV / WebM / GIF / PNG / JPG / WebP** files into the window.
2. Pick your target display mode (**Per-Monitor**, **Duplicate**, or **Span**), framing (**Fill**, **Fit**, **Stretch**, **Center**), speed, FPS cap, and optional audio/color settings.
3. Click **Apply**.
4. Close the window whenever you finish configuring — `LiteWallpaper.exe` exits completely while `LiteWallpaper.Runtime.exe` keeps your desktop live from the system tray.

---

## Windows Logon Startup

- **Start with Windows** creates a single per-user Task Scheduler logon task named **`Lite Wallpaper Startup`** with normal privileges.
- Its action runs the installed `LiteWallpaper.Runtime.exe --autostart` directly (never the control UI) and restores only if a wallpaper assignment was active.
- Clicking **Restore** marks playback inactive for the next login without deleting your saved library.
- Toggling startup off in **Preferences** removes the owned task cleanly.

---

## Upgrade & Uninstall

- **Upgrade:** Close the control UI window and run the new `LiteWallpaper-4.0.0-Setup.exe` or `Install.cmd`. The runtime stops/restores cleanly, preserves active selection/settings, and updates binaries in place.
- **Uninstall:** Use **Settings > Apps > Lite Wallpaper** or run `Uninstall.cmd` from your install folder. Executables, shortcuts, and the startup task are removed cleanly while preserving your library, playlists, settings, and original media files in `%LOCALAPPDATA%\LiteWallpaper`.
