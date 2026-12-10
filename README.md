<div align="center">

<br />

<img src="./logo.png" alt="Lite Wallpaper Logo" width="144" />

# Lite Wallpaper

**Zero-copy native Windows x64 live wallpaper engine built with pure Rust, Direct3D 11, and Media Foundation.**

<p>
  <a href="https://github.com/HM-dev3/lite-wallpaper/releases/latest">
    <img src="https://img.shields.io/badge/Release-v2.1.0-ffffff?style=for-the-badge&labelColor=0b0b0b&color=ffffff" alt="Release v2.1.0" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20x64-181818?style=for-the-badge&labelColor=0b0b0b&color=262626" alt="Windows 10/11 x64" />
  <img src="https://img.shields.io/badge/Linux-KDE%20Plasma%206%20%2F%205-181818?style=for-the-badge&labelColor=0b0b0b&color=262626" alt="Linux KDE Plasma 6 / 5" />
  <img src="https://img.shields.io/badge/Stack-Pure%20Rust%20%2B%20D3D11%20%2F%20Qt6%20libmpv-181818?style=for-the-badge&labelColor=0b0b0b&color=262626" alt="Pure Rust + Direct3D 11 / Qt6 libmpv" />
  <img src="https://img.shields.io/badge/CRT-Static%20MSVC%20(No%20DLLs)-181818?style=for-the-badge&labelColor=0b0b0b&color=262626" alt="Static MSVC CRT" />
  <a href="https://github.com/HM-dev3/lite-wallpaper/actions/workflows/ci.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/HM-dev3/lite-wallpaper/ci.yml?branch=main&style=for-the-badge&label=Windows%20CI&labelColor=0b0b0b&color=262626" alt="Windows CI" />
  </a>
  <a href="https://github.com/HM-dev3/lite-wallpaper/actions/workflows/linux.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/HM-dev3/lite-wallpaper/linux.yml?branch=main&style=for-the-badge&label=Linux%20CI&labelColor=0b0b0b&color=262626" alt="Linux CI" />
  </a>
</p>

<p>
  <a href="#download-v200">Download</a> ·
  <a href="#visual-showcase">Showcase</a> ·
  <a href="#core-engineering-capabilities">Capabilities</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#performance--footprint">Performance</a> ·
  <a href="#linux-kde-plasma-6--5">Linux (KDE)</a> ·
  <a href="#install-upgrade--cli-reference">Install &amp; CLI</a> ·
  <a href="#build-from-source">Build from Source</a>
</p>

<br />

<img src="./docs/images/hero-banner.png" alt="Lite Wallpaper 2.1 Showcase" width="100%" />

</div>

---

<p align="center">
  <a href="https://buymeacoffee.com/Lite.Wallpaper">
    <img src="https://img.shields.io/badge/Buy%20Me%20a%20Coffee-Support%20this%20project-FFDD00?style=for-the-badge&logo=buymeacoffee&logoColor=black&labelColor=0b0b0b" alt="Buy Me a Coffee" height="48" />
  </a>
  <br />
  <sub>Free and open source. If this project helps you, a coffee keeps it growing. Thank you!</sub>
</p>

---

## Official 3D Launch Film (16:9 · 60 FPS)

<div align="center">
  <a href="./docs/media/LiteWallpaper-2.0.0-Launch-Promo-16x9.mp4">
    <img src="./docs/images/promo-poster.png" alt="Watch Lite Wallpaper 2.1 Official 3D Launch Film" width="100%" />
  </a>
  <p>
    <a href="./docs/media/LiteWallpaper-2.0.0-Launch-Promo-16x9.mp4"><strong>Watch in Repository (1080p60 MP4)</strong></a> ·
    <a href="https://github.com/HM-dev3/lite-wallpaper/releases/download/v2.0.0/LiteWallpaper-2.0.0-Launch-Promo-16x9.mp4"><strong>Download Release MP4</strong></a> ·
    <sub>Signed Official Release — <a href="https://hasibm.com">hasibm.com</a> · <a href="https://github.com/HM-dev3/lite-wallpaper">github.com/HM-dev3/lite-wallpaper</a></sub>
  </p>
</div>

---

## Why Lite Wallpaper?

Most live-wallpaper utilities bundle Chromium/WebView hosts or C++ helper daemons that stay resident even when you aren't looking at your desktop. **Lite Wallpaper 2.1.0** is engineered from the ground up in pure Rust to give you native GPU video behind your icons with **zero bloat**:

- **Zero Browser / Electron Overhead:** Pure Win32 + Direct3D 11 + Media Foundation + Direct2D — zero WebView processes, zero node runtimes, zero polling loops.
- **Zero-Copy Hardware Pipeline:** Hardware DXVA `NV12` decode (`H.264`, `HEVC`, `AV1`, `VP8`, `VP9`), hardware `0/90/180/270°` rotation, and `D3D11_USAGE_DEFAULT` `BGRA` surfaces (animated `GIF`s and up to `8K` static images with zero-copy GPU retention) render directly through the Direct3D 11 Video Processor into `FLIP_DISCARD` swapchains (`0` CPU frame readbacks).
- **Decoupled Dual-Process Design:** Opening **Lite Wallpaper** launches `LiteWallpaper.exe` on demand. Close the window when you finish configuring and it exits cleanly (`0 MB` UI memory), leaving only the lightweight headless `LiteWallpaper.Runtime.exe` driving your desktop.
- **Static-CRT Portability:** Compiled with `+crt-static` into two self-contained Windows x64 executables requiring zero VC++ redistributable downloads or admin rights.

### How It Compares

| Dimension | Lite Wallpaper 2.1 | Lively Wallpaper | Wallpaper Engine |
| --- | --- | --- | --- |
| **Price & License** | **100% Free & Open Source** | Free & Open Source | Paid (Steam Store) |
| **Package / Installer Footprint** | **`1.4 MB` Setup (`1.27 MB` ZIP)** | ~200–300+ MB + WebView2 / .NET | Large Steam install + Workshop client |
| **Core Stack** | **Pure Rust + D3D11 + Media Foundation** | .NET + WebView2 / Chromium hosts | Proprietary C++ + Steam integration + CEF web views |
| **UI RAM When Window Closed** | **`0 MB` (`LiteWallpaper.exe` exits)** | Background tray/UI host remains resident | Background Steam/UI host remains resident |
| **Fullscreen Gaming Impact** | **Instant `DXGI_STATUS_OCCLUDED` auto-pause (`0` frames pumped)** | Rule-based process/fullscreen pause | Rule-based pause |
| **Setup & Dependencies** | **Zero DLLs · Portable static-CRT** | Requires .NET / WebView2 runtime | Requires Steam client |

---

## What's New in 2.1.0

- **Linux KDE Plasma is here** — native port for Plasma 6 / 5 (Wayland + X11). See [Linux (KDE)](#linux-kde-plasma-6--5).
- **Update notifications (Windows)** — a one-time tray notification, a tray menu entry and a small glowing `Update X.Y ↗` pill in the studio header when a newer GitHub release exists. Nothing is installed automatically.
- **Faster, lighter previews** — about 17× faster preview loading and about 97% less preview RAM versus 2.0.0, with a ~37 ms cold start.
- **Global hotkeys, per-app smart pause, light/dark auto-switch and cleaner synced audio.**
- **Community bug reports resolved.**

Full details: [CHANGELOG.md](CHANGELOG.md).

---

## Download v2.1.0

Get the latest official release directly from [GitHub Releases](https://github.com/HM-dev3/lite-wallpaper/releases/latest):

| Artifact | Purpose | Details |
| --- | --- | --- |
| **`LiteWallpaper-2.1.0-Setup.exe`** | **Guided Installer (Recommended)** | Custom monochrome Setup Wizard embedding the cryptographically verified portable ZIP; customizable folder, Start Menu/Desktop shortcuts, startup task, and shell icon refresh |
| **`LiteWallpaper-2.1.0-windows-x64.zip`** | **Portable / Scripted Package** | Extract and run `LiteWallpaper.exe` directly or run `Install.cmd` for automated per-user install with `Uninstall.cmd` |
| **`lite-wallpaper_2.1.0_amd64.deb`** | **Linux KDE (Debian/Ubuntu)** | `sudo apt install ./lite-wallpaper_2.1.0_amd64.deb` |
| **`LiteWallpaper-2.1.0-linux-x86_64.tar.gz`** | **Linux KDE (portable)** | Extract and run the bundled installer (`--user` / `--system`); see [linux/README.md](linux/README.md) |
| **`SHA256SUMS.txt`** | **Integrity Verification** | SHA-256 checksums for both release artifacts |

Verify downloaded binaries before installation:

```powershell
# Check SHA-256 digests against SHA256SUMS.txt
Get-FileHash .\LiteWallpaper-2.1.0-Setup.exe -Algorithm SHA256
Get-FileHash .\LiteWallpaper-2.1.0-windows-x64.zip -Algorithm SHA256

# Verify the Setup Wizard's embedded payload & release commit offline
.\LiteWallpaper-2.1.0-Setup.exe --verify-payload
```

> **Unsigned binary notice:** Release executables do not carry a paid Authenticode signature yet. Compare SHA-256 checksums and commit provenance from `HM-dev3/lite-wallpaper` rather than disabling Windows SmartScreen globally. See [SECURITY.md](SECURITY.md).

---

## Visual Showcase

Every screen inside **Lite Wallpaper 2.1.0** is crafted in a restrained **Pure Monochrome Sunlit** palette (`#050505` obsidian surfaces, crisp `1px` borders, subtle top-left directional depth, and aligned 2-column layouts across scaling levels from `1100×660` up to 4K DPI).

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-wallpaper-playback.png">
        <img src="./docs/images/ui-wallpaper-playback.png" alt="Wallpaper Studio — Display & Motion" width="100%" />
      </a>
      <p align="center"><strong>Wallpaper Studio — Playback &amp; Framing</strong><br /><sub>Library filtering, live 16:9 canvas, display mode, framing (Fill/Fit/Stretch/Center), speed &amp; FPS cap</sub></p>
    </td>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-wallpaper-adjust.png">
        <img src="./docs/images/ui-wallpaper-adjust.png" alt="Wallpaper Studio — Hardware Picture & Audio" width="100%" />
      </a>
      <p align="center"><strong>Live Color Filters &amp; WASAPI Audio</strong><br /><sub>Hardware Brightness, Contrast, Saturation, Hue, Sharpness sliders plus smart fullscreen &amp; concurrent audio auto-mute</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-playlists.png">
        <img src="./docs/images/ui-playlists.png" alt="Playlists & Timed Rotation" width="100%" />
      </a>
      <p align="center"><strong>Playlists &amp; Timed Rotation</strong><br /><sub>Custom playlists with drag-free reordering, shuffle, loop, and configurable rotation intervals (10 s – 24 h)</sub></p>
    </td>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-preferences.png">
        <img src="./docs/images/ui-preferences.png" alt="Preferences, Power Policies & Offline Optimizer" width="100%" />
      </a>
      <p align="center"><strong>Smart Automation, Power Policies &amp; Optimizer</strong><br /><sub>Global hotkeys, per-app smart pause, light/dark auto-switch, fullscreen/covered/energy-saver policies, logon startup, and offline optimizer</sub></p>
    </td>
  </tr>
  <tr>
    <td colspan="2" valign="top">
      <a href="./docs/images/ui-update-available.png">
        <img src="./docs/images/ui-update-available.png" alt="Lite Wallpaper 2.1 update notification pill" width="100%" />
      </a>
      <p align="center"><strong>New in 2.1 — Update Notifications</strong><br /><sub>A small glowing <code>Update X.Y ↗</code> pill appears in the studio header when a newer GitHub release is available (plus a one-time tray notification)</sub></p>
    </td>
  </tr>
</table>

<details>
<summary><strong>Preview: Monochrome Guided Setup Wizard</strong></summary>
<br />
<p align="center">
  <a href="./docs/images/setup-wizard.png">
    <img src="./docs/images/setup-wizard.png" alt="Lite Wallpaper 2.1.0 Setup Wizard" width="760" />
  </a>
</p>
<p align="center"><sub>Customizable destination path, per-user AppData isolation check, Start Menu &amp; Desktop shortcuts, logon startup toggle, and instant Windows Shell icon cache refresh.</sub></p>
</details>

---

## Core Engineering Capabilities

### Media & Direct3D 11 Pipeline
- **Multi-Format Playback:** Native **MP4 / M4V / MOV / MKV / WebM / AVI / WMV** hardware video (`H.264`, `HEVC Main`, `AV1 Profile 0` up to `4K 60 FPS`), **animated GIFs**, and **static images up to `8K`**.
- **GPU-Resident BGRA & NV12 Paths:** Animated GIFs and high-resolution images upload directly via `ID3D11DeviceContext::UpdateSubresource` into `D3D11_USAGE_DEFAULT` (`BindFlags: 0`) textures for hardware **D3D11 VideoProcessor** conversion (`0` CPU readbacks; at most `3` retained decoded frames).
- **Live Hardware Visual Controls:** Real-time **Brightness**, **Contrast**, **Saturation**, **Hue**, and **Sharpness** filter adjustments when supported by the display adapter driver, with single-click reset.
- **Motion Precision:** Smooth playback speed (`0.10×` – `4.00×`) and per-output frame rate caps (**Native**, **30**, **60**, **120 FPS**).

### Displays, Audio & Library Workflow
- **Multi-Display Control:** Up to two unambiguous SDR displays with independent per-screen assignments (**Per-Monitor**), **Duplicate**, or **Span**, plus **Fill**, **Fit**, **Stretch**, and **Center** framing.
- **Intelligent WASAPI Audio:** Per-wallpaper volume slider and mute toggle with surround-compatible `AUTOCONVERTPCM`, audio endpoint hot-switch recovery, **Auto-mute in fullscreen**, and exact `IsSystemSoundsSession() == S_OK` **Auto-mute on other audio**.
- **Global Hotkeys, App Rules & Auto-Switch:** System-wide `RegisterHotKey` shortcuts (`Ctrl+Alt+P/M/Left/Right`), **Per-App Smart Pause Rules** (executable rules + exclusive D3D fullscreen detection), and **Smart Auto-Switch** (Windows Light/Dark theme or Day/Night schedule).
- **Library, Playlists & Web Portals:** Up to `64` items with fast frame-0 stills, file & folder drag-and-drop import, **Live Telemetry** in the header, mixed-media playlists, and direct quick-links to **[WallpaperWaves](https://wallpaperwaves.com/)** and **[MotionBGs](https://motionbgs.com/)**.
- **Non-Destructive Offline Optimizer:** Generates an optional lightweight H.264 copy sized strictly for your display resolution, refresh rate, and active fit mode while keeping originals untouched.

### Self-Healing Runtime Reliability
- **Active DXGI Occlusion Recovery:** While occluded (`DXGI_STATUS_OCCLUDED`), `VideoPresenter::test_occlusion()` probes swapchain visibility on a `500 ms` cadence and fires an immediate presentation wake signal when your desktop returns — eliminating permanent desktop freeze after games or lock screens.
- **Windows 11 `raised-progman` Z-Order Self-Healing:** `DesktopHost::ensure_attached()` automatically repairs desktop parenting/visibility across unlock, resume, desktop reveal, and `EVENT_OBJECT_REORDER` shell changes.
- **Bounded Auto-Recovery & Async Decoder Hygiene:** Guards stale Media Foundation `OnReadSample` callbacks so rapid switches/seeks never wedge decoding queues, paired with unified exponential auto-recovery (`250 ms` – `30 s` backoff) across runtime transitions.
- **Clean Task Manager & Shell Identity:** Multi-resolution uncompressed 32-bit BGRA `.ico` (`16px` – `256px`) embedded identically across both executables, tray notifications, shortcuts, and Setup Wizard, plus automatic `SHChangeNotify` / `ie4uinit.exe` cache refresh on install.

---

## Architecture

**Lite Wallpaper** is organized as five focused pure-Rust crates communicating over a hardened binary-free JSON named pipe (`\.\pipe\...`):

```mermaid
flowchart LR
    UI["LiteWallpaper.exe<br/>(litewall-ui · Direct2D)<br/>Exits to 0 MB when closed"]
    IPC["Named Pipe IPC<br/>Status · Apply · Pause · Restore · Playlists"]
    RT["LiteWallpaper.Runtime.exe<br/>(litewall-runtime · Tray &amp; Policies)"]
    MF["litewall-media<br/>MF DXVA NV12 · WIC BGRA · WASAPI"]
    WIN["litewall-win &amp; D3D11<br/>Progman / WorkerW · DXGI Flip Swapchain"]
    CORE["litewall-core<br/>Pure State · Occlusion Governor · Config"]

    UI <--> IPC <--> RT
    RT --> MF --> WIN
    RT -. Rules &amp; Schema .-> CORE
    UI -. Shared Model .-> CORE
```

| Crate | Role | Key Responsibilities |
| --- | --- | --- |
| [`litewall-core`](crates/litewall-core) | Pure Core Logic | Config/selection schema, speed math, occlusion & coverage policy engine, optimizer target sizing, playlist/library state, unit-tested without Win32 side effects |
| [`litewall-win`](crates/litewall-win) | Win32 & Desktop Host | `Progman`/`WorkerW` attachment & Z-order self-healing, uniform multi-res icons, named-pipe IPC client/server, WIC still cache, Task Scheduler task management, MSAA helpers |
| [`litewall-media`](crates/litewall-media) | GPU Media Pipeline | Direct3D 11 device & VideoProcessor, DXVA `NV12` decoder, `BGRA` animated GIF/8K image uploader, DXGI flip swapchains, occlusion probe, WASAPI audio engine |
| [`litewall-runtime`](crates/litewall-runtime) | Headless Background Engine | Controller message loop (`WNDCLASSEXW`), policy state machine, bounded exponential recovery ladder, tray icon & context menu, playlist rotation timer |
| [`litewall-ui`](crates/litewall-ui) | Control Studio App | Custom Direct2D / DirectWrite monochrome renderer, aligned responsive grid (`1100×660`+), drag-and-drop import, background preview/optimizer worker jobs, screenshot `--capture` mode |

---

## Performance & Footprint

| Characteristic | Architectural Guarantee |
| --- | --- |
| **Idle UI Memory Footprint** | `0 MiB` when closed (`LiteWallpaper.exe` terminates cleanly; does not minimize to background RAM) |
| **Runtime Binary Size & Dependencies** | Self-contained static MSVC CRT executables — `0` bundled `.dll` files, `0` Chromium/WebView runtime |
| **CPU Frame Readbacks** | `0` (`application_cpu_readbacks = 0`; decoded NV12/BGRA textures stay in GPU memory) |
| **Retained Frame Cap** | Max `3` decoded GPU frames buffered per active decoder domain |
| **Background Event Loop** | Event-driven WinEvents (`WinEventHook`), `DXGI_STATUS_OCCLUDED` wakeup probe (`500 ms` only while occluded), and zero busy-wait polling on an open desktop |
| **Fullscreen & Covered Desktop** | Automatically pauses presentation & pumps `0` frames under fullscreen games/apps or covered desktops |

---

## Install, Upgrade & CLI Reference

### Interactive Setup vs Scripted Install

1. **Setup Wizard:** Double-click `LiteWallpaper-2.1.0-Setup.exe`, pick your directory, shortcuts, and **Start with Windows** option, then click **Install**.
2. **Silent / Automated PowerShell Install:**
   ```powershell
   powershell -NoProfile -ExecutionPolicy Bypass -File .\Install.ps1 -InstallDir "$env:LOCALAPPDATA\Programs\LiteWallpaper" -DesktopShortcut -NoLaunch
   ```
3. **Uninstall:** Remove via **Settings > Apps > Lite Wallpaper** or run `Uninstall.cmd`. Your library, playlists, and settings in `%LOCALAPPDATA%\LiteWallpaper` stay intact.

### Command-Line Interfaces

| Binary | Arguments | Purpose |
| --- | --- | --- |
| `LiteWallpaper.exe` | `--capture <out.png> --page <0..2> --tab <0..1> --size <WxH>` | Render deterministic UI page screenshot to PNG |
| `LiteWallpaper.exe` | `--preview <media> <poster.png> <meta.json>` | Inspect media streams & generate WIC/MF poster frame |
| `LiteWallpaper.Runtime.exe` | `--start` / `--autostart` / `--status` / `--pause` / `--resume` / `--restore` | Direct headless runtime control and JSON status inspection |
| `LiteWallpaper-2.1.0-Setup.exe` | `--verify-payload` | Cryptographically verify embedded ZIP hash, manifest & commit SHA without installing |

---

## Build from Source

### Prerequisites (Windows x64)
- **Rust toolchain `1.85+`** (`x86_64-pc-windows-msvc` — pinned in [`rust-toolchain.toml`](rust-toolchain.toml))
- **Visual Studio Build Tools** with Windows 11 SDK (`windows` crate linking & Windows resource compiler)
- **.NET Framework 4 `csc.exe`** (included with Windows; compiles [`SetupWizard.cs`](tools/lite-wallpaper/SetupWizard.cs))

### Compile, Lint, Test & Package

```powershell
# 1. Zero-warning lint check
cargo clippy --workspace --all-targets -- -D warnings

# 2. Full Rust workspace test suite
cargo test --workspace

# 3. Build self-contained static-CRT Release executables
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --release --workspace

# 4. Package portable ZIP, compile Setup Wizard, and verify bit-for-bit integrity
$commit = (git rev-parse HEAD).Trim()
./tools/lite-wallpaper/package-rust.ps1 -BinaryDirectory target\release -Destination dist\LiteWallpaper-2.1.0 -Version '2.1.0'
./tools/lite-wallpaper/build-setup.ps1 -PackageZip dist\LiteWallpaper-2.1.0-windows-x64.zip -OutputExe dist\LiteWallpaper-2.1.0-Setup.exe
./tools/lite-wallpaper/check-package.ps1 -PackageZip dist\LiteWallpaper-2.1.0-windows-x64.zip -SetupExe dist\LiteWallpaper-2.1.0-Setup.exe -ExpectCommit $commit -ExpectVersion '2.1.0'
```

---

## Linux (KDE Plasma 6 & 5)

A native Linux desktop port targeting **KDE Plasma 6 / 5** on Wayland and X11 lives in [`linux/`](linux/README.md):

- **Native Plasma Wallpaper + Studio:** Qt6 `QQuickFramebufferObject` + `libmpv` QML plugin (`liblitewallqml.so`), KDE KWin Scripting D-Bus window watcher, `KGlobalAccel` customizable global shortcuts, PipeWire/PulseAudio auto-mute, and `ksni` tray icon paired with the Pure Monochrome Sunlit studio UI (`litewallpaper`).
- **Measured Performance:** `37.44 ms` cold runtime autostart median, `27.4 ms` live X11 first frame median (`37.7 ms` Wayland), `4.58 MB` daemon `VmRSS`, `0.0%` paused daemon CPU, and `0 MB` UI RAM once closed.
- **Distribution Formats:** Debian/Ubuntu `.deb`, portable `.tar.gz` (with `--user` / `--system` installers), `.AppImage`, and Flatpak manifest (`packaging/flatpak/com.hasib.LiteWallpaper.yml`).

> [!NOTE]
> **Community testing wanted.** Due to limited resources, the Linux (KDE Plasma) version has not yet been tested as thoroughly as the Windows version, and it has only been verified on a small number of systems. We would greatly appreciate it if you tried it and shared your experience: what works, what doesn't, and your distribution, Plasma version and session type (Wayland or X11). Please report feedback through [GitHub Issues](https://github.com/HM-dev3/lite-wallpaper/issues).

Read the full architecture, verified KDE benchmarks, screenshots, compatibility matrix, and build instructions in **[linux/README.md](linux/README.md)**.

---

## Documentation

- [Features Overview](FEATURES.md)
- [Installation & Verification Guide](INSTALL.md)
- [Changelog](CHANGELOG.md)
- [Known Limitations & Display Contracts](KNOWN_LIMITATIONS.md)
- [Privacy Policy](PRIVACY.md)
- [Security & Release Verification](SECURITY.md)
- [Contributing Guide](CONTRIBUTING.md)
- [Third-Party Notices](THIRD_PARTY_NOTICES.md)

---

## Author & Links

Created by **Hasib (`@HM-dev3`)**.

<p>
  <a href="https://hasibm.com">Website (hasibm.com)</a> ·
  <a href="https://github.com/HM-dev3">GitHub (@HM-dev3)</a> ·
  <a href="https://t.me/hasib_on">Telegram (@hasib_on)</a> ·
  <a href="https://x.com/hasib_on">X (@hasib_on)</a> ·
  <a href="https://www.instagram.com/hasib_on_?jplx=MTV6bnNvMDF1c3V1cA==">Instagram (@hasib_on_)</a> ·
  <a href="https://tiktok.com/@hasib_on">TikTok (@hasib_on)</a> ·
  <a href="https://www.facebook.com/share/19vHjuY2Ys/">Facebook</a>
</p>

---

## Support the Project

This project is free and open source, built and maintained independently. If it saves you time or you simply enjoy it, you can support its development with a coffee. Every contribution, big or small, directly funds new features, testing and maintenance.

<p align="center">
  <a href="https://buymeacoffee.com/Lite.Wallpaper">
    <img src="https://img.shields.io/badge/Buy%20Me%20a%20Coffee-Support%20this%20project-FFDD00?style=for-the-badge&logo=buymeacoffee&logoColor=black&labelColor=0b0b0b" alt="Buy Me a Coffee" height="52" />
  </a>
</p>

**Thank you very much to everyone who supports this work, shares it, reports issues or leaves a star. You make it possible.**
