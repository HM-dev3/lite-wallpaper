# Security Policy — Lite Wallpaper

## Authentic Releases & Verification

Official releases are published at **https://github.com/HM-dev3/lite-wallpaper/releases** and built directly from tagged commits on `HM-dev3/lite-wallpaper` by public GitHub Actions CI (`Windows CI` and `Linux KDE CI`), with SHA-256 digests printed straight in the public workflow logs.

Before running downloaded binaries:
1. Verify the SHA-256 digest of `LiteWallpaper-<version>-Setup.exe` and `LiteWallpaper-<version>-windows-x64.zip` against `SHA256SUMS.txt` attached to the corresponding GitHub Release and the matching public GitHub Actions CI run logs.
2. Verify embedded Setup Wizard payload integrity with `.\LiteWallpaper-<version>-Setup.exe --verify-payload`, which checks `package.json` hashes, payload root, and the exact built commit SHA without installing.
3. Unless explicitly signed with a trusted Authenticode timestamped certificate, release binaries are unsigned. Do not disable Windows SmartScreen or Defender globally; verify source digests and checksums instead. If Defender flags an unsigned community installer heuristically, extract the script-free portable ZIP release instead and submit false-positive feedback to Microsoft Defender Security Intelligence (`https://www.microsoft.com/en-us/wdsi/filesubmission`).

## Reporting a Vulnerability

If you discover a security issue (such as IPC boundary bypass, unsafe path handling, privilege/Task Scheduler abuse, or parser crash):
- Please do **not** post exploit details, personal file paths, or credentials in public issues.
- Report via [GitHub Security Advisories](https://github.com/HM-dev3/lite-wallpaper/security/advisories/new) or open a minimal inquiry at [GitHub Issues](https://github.com/HM-dev3/lite-wallpaper/issues).

## Signing & SmartScreen / False-Positive Transparency

Release signing keys and certificates are never committed to source control or CI configuration. `tools/lite-wallpaper/sign-release.ps1` requires a pre-provisioned certificate in the local user store with a valid chain and RFC3161 SHA-256 timestamping.

To minimize heuristic antivirus false positives on unsigned community installers, `LiteWallpaper-<version>-Setup.exe` is compiled with `/highentropyva+`, `/debug-`, `/subsystemversion:6.01`, and complete PE `VERSIONINFO`/assembly metadata across all shipped binaries (`LiteWallpaper.exe`, `LiteWallpaper.Runtime.exe`, `LiteWallpaper.TaskbarTap.dll`, and `Setup.exe`), and performs package extraction strictly in-process in native .NET C# (in-memory ZIP SHA-256 verification and extraction, in-process `.NET` `FileSecurity` ACLs without spawning `icacls.exe`, native `IShellLinkW` shortcuts, direct Win32 `SHChangeNotify`, managed directory/write probes, and `Microsoft.Win32.Registry` uninstall metadata) without invoking `powershell.exe -ExecutionPolicy Bypass`, `ie4uinit.exe`, `HKCU\...\Run` autostart edits, late-bound Task Scheduler COM reflection, or hidden background runtime launches on fresh installs. Startup registration and queries delegate cleanly to `LiteWallpaper.Runtime.exe` (`--register-startup`, `--unregister-startup`, `--query-startup`). Alternatively, extract the portable ZIP release directly without using `Setup.exe`. When a release binary is unsigned, users can verify exact reproducibility from source and submit false-positive samples to Microsoft Defender Security Intelligence (`https://www.microsoft.com/en-us/wdsi/filesubmission`) alongside the published `SHA256SUMS` digest.
