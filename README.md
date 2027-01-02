<div align="center">

<br />

<img src="./logo.png" alt="Lite Wallpaper Logo" width="144" />

# Lite Wallpaper

**Zero-copy native Windows x64 live wallpaper, desktop tools & widget engine built with pure Rust, Direct3D 11, Direct2D, and Media Foundation.**

<p>
  <a href="https://github.com/HM-dev3/lite-wallpaper/releases/latest">
    <img src="https://img.shields.io/badge/Release-v4.1.6-ffffff?style=for-the-badge&labelColor=0b0b0b&color=ffffff" alt="Release v4.1.6" />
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
  <a href="https://discord.gg/mwfHqfJZp">
    <img src="https://img.shields.io/badge/Community-Discord-181818?style=for-the-badge&labelColor=0b0b0b&color=262626" alt="Discord Community" />
  </a>
</p>

<p>
  <a href="#download-v410">Download</a> ·
  <a href="#3d-motion-graphics--real-live-footage-showcase-v410">3D Showcase</a> ·
  <a href="#dynamic-island--every-shape-surface-mascot--glow">Dynamic Island</a> ·
  <a href="#visual-showcase">Screenshots</a> ·
  <a href="#core-engineering-capabilities">Capabilities</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#performance--footprint">Performance</a> ·
  <a href="#linux-kde-plasma-6--5">Linux (KDE)</a> ·
  <a href="#install-upgrade--cli-reference">Install &amp; CLI</a> ·
  <a href="#build-from-source">Build from Source</a>
</p>

<br />

<img src="./docs/images/hero-banner.png" alt="Lite Wallpaper 4.1.0 Showcase" width="100%" />

</div>

---

<p align="center">
  <a href="https://buymeacoffee.com/Lite.Wallpaper">
    <img src=".github/support-banner.svg" alt="Buy me a coffee - support this project" width="900" />
  </a>
</p>

---

## 3D Motion Graphics & Real Live Footage Showcase (v4.1.0)

Deterministic Three.js 3D obsidian motion graphics paired with **real unedited Windows 11 v4.1.0 desktop captures** showing **Dynamic Island across 6 live showcases (5 shapes, 5 surfaces, 4 mascots &amp; 8 glows)**, **Liquid Glass File Explorer (`Explorer TAP v7`)**, **Liquid Glass Notification Center & Quick Settings (`Panels TAP v6`, real `0–40 px` blur)**, **Reworked Taskbar Glass (`Taskbar TAP v43`: Frosted Tiles, SmoothIslands & True Concave Notch)**, **55 Native Direct2D Widgets**, **Liquid-Glass Radial Wheel**, **Live Standby Lock Screen**, and **verified live benchmarks (`0.31%` idle core CPU · `20.6 MB` Working Set · `136 ms` cold shell startup)**:

<div align="center">
  <img src="./docs/images/v41-live-preview.gif" alt="Lite Wallpaper 4.1.0 3D Motion Graphics & Real Desktop Live Preview — Dynamic Island Modes, Liquid Glass File Explorer, Shell Panels, Taskbar Glass & 0.31% CPU Proof" width="100%" />
  <br /><br />
  <a href="./docs/media/LiteWallpaper-4.1.0-3D-Showcase-16x9.mp4">
    <img src="./docs/images/promo-poster.png" alt="Watch Lite Wallpaper 4.1.0 3D Motion Graphics & Real Live Footage Showcase" width="100%" />
  </a>
  <p>
    <a href="./docs/media/LiteWallpaper-4.1.0-3D-Showcase-16x9.mp4"><strong>Watch 3D Motion Graphics + Real Showcase MP4 (1080p, 8.7 MB)</strong></a> ·
    <a href="https://github.com/HM-dev3/lite-wallpaper/releases/latest"><strong>Latest Release Downloads</strong></a>
    <br />
    <sub>Open Source Native Release — <a href="https://hasibm.com">hasibm.com</a> · <a href="https://github.com/HM-dev3/lite-wallpaper">github.com/HM-dev3/lite-wallpaper</a></sub>
  </p>
</div>

---

## Dynamic Island — Every Shape, Surface, Mascot & Glow

Switch instantly between **Notch**, **Dynamic**, **Twin**, **Orb**, and **Edge** shapes across **Glass**, **Adaptive**, **Obsidian**, **Clear**, and **Frame** surfaces with animated mascots (**Eyes**, **Cat**, **Pulse**, **Off**) and **8 ambient aura glow themes** — all sharing a single hardware `ID3D11Device` with `Alt+Drag` free positioning, hover delays, click-only/hotkey triggers, and per-app rules:

<div align="center">
  <a href="./docs/images/real-island-modes.png">
    <img src="./docs/images/real-island-modes.png" alt="Lite Wallpaper 4.1.0 Dynamic Island — 6 Real Windows 11 Modes, Surfaces, Mascots & Aura Glows" width="100%" />
  </a>
  <p><sub>Real unedited Windows 11 captures: Notch (Obsidian + Eyes) · Dynamic (Glass + Cat) · Twin (Obsidian + Pulse) · Orb (Adaptive + Eyes) · Notch (Glass + Eyes) · Expanded Hub (Emerald Aura Glow).</sub></p>
</div>

---

## Why Lite Wallpaper?

Most live-wallpaper utilities bundle Chromium/WebView hosts or C++ helper daemons that stay resident even when you aren't looking at your desktop. **Lite Wallpaper 4.0.0** is engineered from the ground up in pure Rust to give you native GPU video, Dynamic Island, 55 widgets, 8 animated cursor packs, Lock Screen sync, and web wallpapers with **zero bloat**:

- **Zero Browser / Electron Overhead:** Pure Win32 + Direct3D 11 + Media Foundation + Direct2D — zero WebView processes, zero Node runtimes, zero busy polling loops.
- **3-Tier Adaptive Hardware Engine (`Auto` / `Eco` / `Quality` / `Always` / `Custom`):** Modern systems run zero-copy DXVA `NV12` (`H.264`, `HEVC`, `AV1`, `VP8`, `VP9`) through `D3D11` Video Processor + `FLIP_DISCARD` (`0` CPU frame readbacks); older laptops and legacy WDDM 1.x GPUs automatically activate dynamic `SW NV12`, closed-loop CPU/FPS scaling, 85% partial-occlusion pause, and throttled HUD polling so CPU stays ultra-low.
- **Decoupled Dual-Process Design:** Opening **Lite Wallpaper** launches `LiteWallpaper.exe` on demand. Close the window when you finish configuring and it exits cleanly (`0 MB` UI memory), leaving only the lightweight headless `LiteWallpaper.Runtime.exe` driving your wallpaper, taskbar tools, radial wheel, and desktop widgets.
- **Static-CRT Portability:** Compiled with `+crt-static` into self-contained Windows x64 binaries requiring zero VC++ redistributable downloads or admin rights.

### How It Compares

| Dimension | Lite Wallpaper 4.0 | Lively Wallpaper | Wallpaper Engine |
| --- | --- | --- | --- |
| **Price & License** | **100% Free & Open Source** | Free & Open Source | Paid (Steam Store) |
| **Package / Installer Footprint** | **`~16.4 MB` Setup (`~16.2 MB` ZIP, incl. 8 animated cursor packs)** | ~200–300+ MB + WebView2 / .NET | Large Steam install + Workshop client |
| **Core Stack** | **Pure Rust + D3D11 + Direct2D + MF** | .NET + WebView2 / Chromium hosts | Proprietary C++ + Steam integration + CEF web views |
| **Desktop Customization Included** | **Dynamic Island, Taskbar/Start Styler, Live HUD, Radial Wheel, 8 Cursors, Lock Screen & 55 Widgets** | Wallpaper only | Wallpaper only |
| **UI RAM When Window Closed** | **`0 MB` (`LiteWallpaper.exe` exits)** | Background tray/UI host remains resident | Background Steam/UI host remains resident |
| **Fullscreen & Covered Gaming Impact** | **Instant `DXGI_STATUS_OCCLUDED` + smart coverage pause (`0` frames)** | Rule-based process/fullscreen pause | Rule-based pause |
| **Setup & Dependencies** | **Zero external runtime DLLs · Static CRT** | Requires .NET / WebView2 runtime | Requires Steam client |

---

## What's New in 4.1.0

- **Liquid Glass File Explorer (`Explorer TAP v7`):** Seamless edge-to-edge clipped frosted titlebar aligned to `DWMWA_CAPTION_BUTTON_BOUNDS`, adjustable Crystal blur (`0–24`), tint opacity, corner radius (`0–28`), drive storage bar shapes (`Capsule`, `Segmented`, `Hairline`, `Chamfer`, `Classic`), pill icon framing, clean scrollbars, hidden command dividers, and clean COM teardown (`SiteReleaseGuard` + `WM_MUX_CLEANUP`).
- **Liquid Glass Shell Panels (`Panels TAP v6`):** Pure Liquid Glass Notification Center, Calendar, Toast, and Quick Settings with real `0–40 px` adjustable blur (`CreateBackdropBrush()` + property-change callbacks), tray overflow (`^`) white-background fix, and PLM-suspended `ShellExperienceHost` standby detection (`Notif: standby`, instant `Win+N` wake).
- **Reworked Taskbar Glass (`Taskbar TAP v43` / `Start TAP v30`):** Distinct **true concave Notch** vs **Shelf**, reworked **Frosted Tiles** matching right-side tray capsules, **SmoothIslands** with 320 ms timer-based transient stabilization (zero ±11 DIP jitter), and adaptive `wallpaper_is_light` dark-ink HUD metrics.
- **70× Lower Idle CPU, ~20.6 MB RAM & 8.6× Faster Startup:** Verified live on Windows 11 Build 26300 — idle core CPU dropped **`21.76% → 0.31%`** (`0.02%` total), Working Set settled at **`20.55–21.18 MB`** (`23.29–26.06 MB` private), page faults fell **`250×–1,156×`** (`~43,500/s → 37.6–173.7/s`), and cold shell startup fell **`1,293.7 ms → 136.2 ms`** (`low_end_mode` blur degradation included for older PCs).
- **Locked Curated Defaults & Hidden Instant Boot:** Fresh installs start out-of-the-box with curated `Tiles` taskbar, `Clear` Start Menu, `Liquid Glass` Panels (`blur=40`), `Crystal` File Explorer (`blur=16`, `Segmented`, `Pill`), Dynamic Island, and hidden `LiteWallpaper.LockSvc` child launches.
- **Studio Polish, Island Cleanup & Library Deduplication:** New **Desktop → Panels** and **Desktop → Explorer** Studio tabs, real monochrome vector brand/social icons, removed legacy Dynamic Island **Menu Bar** mode (auto-migrating existing configs cleanly to **Notch**), and idempotent `deduplicate_optimized_entries` preserving `favorite`/`pinned` flags on optimized videos.

Full details: [CHANGELOG.md](CHANGELOG.md).

---

## Download v4.1.0

Get the latest official release directly from [GitHub Releases](https://github.com/HM-dev3/lite-wallpaper/releases/latest) (see [CHANGELOG.md](CHANGELOG.md)):

| Artifact | Purpose | Details |
| --- | --- | --- |
| **`LiteWallpaper-4.1.0-Setup.exe`** | **Guided Installer (Recommended)** | Hardened monochrome Setup Wizard embedding the cryptographically verified portable ZIP; customizable folder, Start Menu/Desktop shortcuts, startup task, and shell icon refresh |
| **`LiteWallpaper-4.1.0-windows-x64.zip`** | **Portable Package (Script-Free)** | Pure native archive — extract and run `LiteWallpaper.exe` directly (zero `.cmd`/`.ps1` scripts; native `LiteWallpaper.exe --uninstall`) |
| **`lite-wallpaper_4.1.0_amd64.deb`** | **Linux KDE (Debian/Ubuntu)** | `sudo apt install ./lite-wallpaper_4.1.0_amd64.deb` |
| **`LiteWallpaper-4.1.0-linux-x86_64.tar.gz`** | **Linux KDE (portable)** | Extract and run the bundled installer (`--user` / `--system`); see [linux/README.md](linux/README.md) |
| **`SHA256SUMS.txt`** | **Integrity Verification** | SHA-256 checksums for all release downloads |

Verify downloaded binaries before installation:

```powershell
# Check SHA-256 digests against SHA256SUMS.txt
Get-FileHash .\LiteWallpaper-4.1.0-Setup.exe -Algorithm SHA256
Get-FileHash .\LiteWallpaper-4.1.0-windows-x64.zip -Algorithm SHA256

# Verify the Setup Wizard's embedded payload & release commit offline
.\LiteWallpaper-4.1.0-Setup.exe --verify-payload
```

> **Unsigned binary & Smart App Control notice:** Release executables do not carry a paid Authenticode signature yet. Compare SHA-256 checksums, build logs from GitHub Actions CI, and commit provenance from `HM-dev3/lite-wallpaper`. Note that Windows 11 Smart App Control in strict *On* mode may block unsigned binaries even when clean in VirusTotal/Defender. See [SECURITY.md](SECURITY.md).

---

## Visual Showcase

### Real Windows 11 Live Desktop Captures (v4.1.0)

<table>
  <tr>
    <td width="33%" valign="top">
      <a href="./docs/images/real-explorer-glass.png">
        <img src="./docs/images/real-explorer-glass.png" alt="Liquid Glass File Explorer with Frosted Titlebar and Segmented Drives" width="100%" />
      </a>
      <p align="center"><strong>Liquid Glass File Explorer (v7)</strong><br /><sub>Seamless frosted titlebar, adjustable blur, segmented drive bars &amp; icon pills (personal names blurred)</sub></p>
    </td>
    <td width="33%" valign="top">
      <a href="./docs/images/real-panels-glass.png">
        <img src="./docs/images/real-panels-glass.png" alt="Liquid Glass Quick Settings with Real 0-40px Live Blur" width="100%" />
      </a>
      <p align="center"><strong>Liquid Glass Shell Panels (v6)</strong><br /><sub>Quick Settings &amp; Notification Center with real 0–40 px live wallpaper blur &amp; tray overflow fix</sub></p>
    </td>
    <td width="33%" valign="top">
      <a href="./docs/images/real-desktop-showcase.png">
        <img src="./docs/images/real-desktop-showcase.png" alt="4K Samurai Warrior Live Wallpaper, Dynamic Island, Mond Clock & Clear Taskbar" width="100%" />
      </a>
      <p align="center"><strong>4K Live Wallpaper + Notch + HUD</strong><br /><sub>DXVA video behind Taskbar Glass, Mond serif clock, Dynamic Island &amp; Live Stats HUD</sub></p>
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <a href="./docs/images/real-dynamic-island.png">
        <img src="./docs/images/real-dynamic-island.png" alt="Expanded Dynamic Island Control Center over Celestial Veil Live Wallpaper" width="100%" />
      </a>
      <p align="center"><strong>Expanded Dynamic Island Hub</strong><br /><sub>Brightness &amp; volume sliders, media transport, Lock, Shot &amp; Studio quick actions</sub></p>
    </td>
    <td width="33%" valign="top">
      <a href="./docs/images/real-widgets-cursors.png">
        <img src="./docs/images/real-widgets-cursors.png" alt="54 Native Direct2D Widgets and Animated Custom Cursor over Black Skull" width="100%" />
      </a>
      <p align="center"><strong>55 Widgets + Animated Cursor</strong><br /><sub>Vinyl Turntable, Calendar, Weather, Telemetry gauges, Twin Island &amp; Azure Chrome cursor</sub></p>
    </td>
    <td width="33%" valign="top">
      <a href="./docs/images/real-startmenu.png">
        <img src="./docs/images/real-startmenu.png" alt="Compact Glass Start Menu & Glass Taskbar over Live Drift Car Wallpaper" width="100%" />
      </a>
      <p align="center"><strong>Compact Glass Start Menu</strong><br /><sub>Translucent Windows 11 Start styling &amp; glass taskbar over live video (pins blurred for privacy)</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="./docs/images/real-radial-wheel.png">
        <img src="./docs/images/real-radial-wheel.png" alt="5-App Liquid-Glass Radial Wheel over Live Wallpaper and Widgets" width="100%" />
      </a>
      <p align="center"><strong>5-App Radial App Wheel</strong><br /><sub>This PC · Browser · Task Manager · Drive D · Settings in spring-animated glass</sub></p>
    </td>
    <td width="50%" valign="top">
      <a href="./docs/images/real-lockscreen.png">
        <img src="./docs/images/real-lockscreen.png" alt="Monochrome Live Standby Lock Screen Overlay with Now Playing Controls" width="100%" />
      </a>
      <p align="center"><strong>Live Standby Lock Screen</strong><br /><sub>Pre-lock monochrome clock, date, battery &amp; Now Playing controls alongside Win+L live video service</sub></p>
    </td>
  </tr>
</table>

<p align="center">
  <a href="./docs/images/real-taskbar-notch.png">
    <img src="./docs/images/real-taskbar-notch.png" alt="Reworked Windows 11 Taskbar Glass v43 — Frosted Tiles, SmoothIslands & True Concave Notch" width="100%" />
  </a>
  <br />
  <sub><strong>Taskbar Glass v43 Comparison:</strong> Frosted Tiles (matching tray capsules + adaptive dark ink) · SmoothIslands (CPU/RAM/GPU/NET/Storage pills) · True Concave Notch (zero overlap, 320 ms stabilization).</sub>
</p>

### Monochrome Direct2D Studio (`LiteWallpaper.exe` 4.1)

Every screen inside **Lite Wallpaper 4.1.0** is crafted in a restrained **Pure Monochrome Sunlit** palette (`#050505` obsidian surfaces, crisp `1px` borders, real vector brand icons, subtle Winter Snowfall ambiance, and aligned layouts across scaling levels from `1100×660` up to 4K DPI).

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-desktop-explorer.png">
        <img src="./docs/images/ui-desktop-explorer.png" alt="Desktop Studio — Liquid Glass File Explorer v7" width="100%" />
      </a>
      <p align="center"><strong>File Explorer Studio (Explorer TAP v7)</strong><br /><sub>Adjustable Crystal blur (0–24), tint, corner radius, 5 drive bar shapes &amp; icon pill framing</sub></p>
    </td>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-desktop-panels.png">
        <img src="./docs/images/ui-desktop-panels.png" alt="Desktop Studio — Liquid Glass Shell Panels v6" width="100%" />
      </a>
      <p align="center"><strong>Shell Panels Studio (Panels TAP v6)</strong><br /><sub>Pure Liquid Glass Notification Center &amp; Quick Settings with real 0–40 px blur &amp; tile shapes</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-desktop-island.png">
        <img src="./docs/images/ui-desktop-island.png" alt="Desktop Studio — Dynamic Island & Top Control Bar" width="100%" />
      </a>
      <p align="center"><strong>Dynamic Island &amp; Top Control Bar</strong><br /><sub>5 shapes, 5 surfaces, 4 mascots, 8 ambient glows, 24h toggle &amp; Trigger/Placement tab</sub></p>
    </td>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-desktop-tools.png">
        <img src="./docs/images/ui-desktop-tools.png" alt="Desktop Studio — Taskbar Glass Styles v43" width="100%" />
      </a>
      <p align="center"><strong>Taskbar Glass Studio (TAP v43)</strong><br /><sub>Clear, Unified, Frosted Tiles, SmoothIslands, Shelf &amp; True Concave Notch with Rim Glow</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-wallpaper-playback.png">
        <img src="./docs/images/ui-wallpaper-playback.png" alt="Wallpaper Stage — Display, Rotation, Motion & Crossfade" width="100%" />
      </a>
      <p align="center"><strong>Stage — Playback, Rotation &amp; Crossfade</strong><br /><sub>Library filters, 0°/90°/180°/270° rotation, Auto-Optimize, speed, FPS cap &amp; GPU crossfade</sub></p>
    </td>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-wallpaper-adjust.png">
        <img src="./docs/images/ui-wallpaper-adjust.png" alt="Wallpaper Stage — Hardware Picture & WASAPI Audio" width="100%" />
      </a>
      <p align="center"><strong>Live Color Filters &amp; WASAPI Audio</strong><br /><sub>Hardware Brightness, Contrast, Saturation, Hue, Sharpness sliders &amp; smart auto-mute</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-desktop-cursors.png">
        <img src="./docs/images/ui-desktop-cursors.png" alt="Desktop Studio — 8 Animated Custom Cursor Packs" width="100%" />
      </a>
      <p align="center"><strong>8 Animated Custom Cursor Packs</strong><br /><sub>Azure Chrome, Sakura Aurora, My Melody, Matrix, Rin, Black Cat, Pixel &amp; Old School with ripples</sub></p>
    </td>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-desktop-lockscreen.png">
        <img src="./docs/images/ui-desktop-lockscreen.png" alt="Desktop Studio — Lock Screen Sync & Live Standby" width="100%" />
      </a>
      <p align="center"><strong>Lock Screen Sync &amp; Live Standby</strong><br /><sub>Native Windows Win+L live video service + configurable pre-lock Live Standby overlay</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-widgets.png">
        <img src="./docs/images/ui-widgets.png" alt="54 Native Direct2D Desktop Widgets Studio" width="100%" />
      </a>
      <p align="center"><strong>55 Native Desktop Widgets</strong><br /><sub>Interactive live preview, wallpaper-linked presets (#24), conditional visibility &amp; Starter Pack</sub></p>
    </td>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-playlists.png">
        <img src="./docs/images/ui-playlists.png" alt="Playlists & Rotation Modes" width="100%" />
      </a>
      <p align="center"><strong>Playlists &amp; Rotation Modes</strong><br /><sub>Manual, Timed, On Startup, On Logon &amp; Both modes with quick intervals, shuffle &amp; loop (#25)</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-preferences.png">
        <img src="./docs/images/ui-preferences.png" alt="Preferences, Adaptive Engine & Offline Optimizer" width="100%" />
      </a>
      <p align="center"><strong>Adaptive Engine &amp; Offline Optimizer</strong><br /><sub>Adaptive / Eco / Cinema profiles, global hotkeys, Auto-Optimize toggle &amp; H.264 optimizer</sub></p>
    </td>
    <td width="50%" valign="top">
      <a href="./docs/images/ui-update-available.png">
        <img src="./docs/images/ui-update-available.png" alt="Lite Wallpaper 4.0 Update Changelog Modal" width="100%" />
      </a>
      <p align="center"><strong>Update Notifications &amp; Changelog Modal</strong><br /><sub>Glowing <code>Update X.Y ↗</code> header pill and tray toast summarize every feature &amp; fix</sub></p>
    </td>
  </tr>
</table>

<details>
<summary><strong>Preview: Monochrome Guided Setup Wizard &amp; Radial Wheel Preview</strong></summary>
<br />
<p align="center">
  <a href="./docs/images/setup-wizard.png">
    <img src="./docs/images/setup-wizard.png" alt="Lite Wallpaper 3.0.0 Setup Wizard" width="680" />
  </a>
</p>
<p align="center"><sub>Hardened Setup Wizard with customizable destination path, per-user AppData isolation, Start Menu &amp; Desktop shortcuts, Task Scheduler startup toggle, in-process ACLs, and instant shell icon refresh.</sub></p>
<p align="center">
  <a href="./docs/images/radial-wheel-preview.png">
    <img src="./docs/images/radial-wheel-preview.png" alt="5-App Default Radial App Wheel" width="420" />
  </a>
</p>
<p align="center"><sub>Default 5-item Radial Wheel: This PC · Browser · Task Manager · Drive D · Settings.</sub></p>
</details>

---

## Core Engineering Capabilities

### Media, Crossfade & Direct3D 11 Pipeline
- **Multi-Format Playback:** Native **MP4 / M4V / MOV / MKV / WebM / AVI / WMV** hardware video (`H.264`, `HEVC Main`, `AV1 Profile 0`, `VP8`, `VP9` up to `4K 60 FPS`), **animated GIFs**, **static images up to `8K`**, and **Browser / URL / YouTube wallpapers** via dynamic Edge WebView2 COM hosting (zero `WebView2Loader.dll` bundled).
- **3-Tier Hardware + Dynamic Fallback (`HW NV12` → `SW NV12` → `SW RGB32`):** Uses zero-copy DXVA `NV12` on modern GPUs, a GPU shader `MAP_WRITE_DISCARD` `SW NV12` path that cuts CPU→GPU upload bandwidth by 62.5% on software fallback, and clean WDDM 1.x / D3D Feature Level `10_1` compatibility (`0x8876086A` bypass).
- **Smooth HLSL Crossfade Transitions (#9 & #34):** Dual-stream quintic pixel shaders (`PS_NV12_CROSSFADE` and `PS_BGRA_CROSSFADE`) with video loop crossfades paired with a bounded background `WallpaperPreloader` (max 2 items / `8 MB` ceiling + OS file-cache fallback) deliver smooth `300ms / 500ms / 1s` transitions on keyboard shortcuts, loops, or playlist rotation.
- **Live Hardware Visual Controls & Motion Precision:** Real-time **Brightness**, **Contrast**, **Saturation**, **Hue**, and **Sharpness**, playback speed (`0.10×` – `4.00×`), and per-output frame rate caps (**Native**, **30**, **60**, **120 FPS**).

### Desktop Customization, Widgets, Displays & Audio
- **Dynamic Island, Taskbar, Start Menu, Cursors, Lock Screen & Radial Wheel:** Native DWM + Windows 11 Explorer XAML tap styling (`LiteWallpaper.TaskbarTap.dll`, TAP v34 / Start v29), **Dynamic Island & Top Control Bar** sharing the primary hardware `ID3D11Device`, **8 animated custom cursor packs** (`LiteWallpaper.Cursors.pak`, streaming 64 KB extractor + `.pak-stamp` disk cache), **Lock Screen Sync + Live Standby**, stable Live CPU/RAM/GPU/NET/SSD HUD, and spring-animated Radial App Wheel.
- **55 Native Direct2D Widgets:** Shared GPU Direct2D/WIC surface cache rendering editorial clocks, Nothing dot-matrix dials, liquid-glass cards, audio spectrum/controls, productivity/focus modules, and system telemetry meters cleanly behind desktop icons with wallpaper-linked presets (#24).
- **Multi-Display & Intelligent WASAPI Audio:** Up to two unambiguous SDR displays (**Per-Monitor**, **Duplicate**, **Span** + **Fill / Fit / Stretch / Center**), stereo-safe WASAPI playback with `AUTOCONVERTPCM`, `audio_domain` sync, endpoint hot-switch recovery, **Auto-mute in fullscreen**, and **Auto-mute on other audio**.
- **Global Hotkeys, App Rules, Auto-Switch & Tier-Aware Optimizer:** System-wide `RegisterHotKey` shortcuts (`Ctrl+Alt+P/M/Left/Right`), **Per-App Smart Pause Rules**, **Smart Auto-Switch** (Light/Dark or Day/Night schedule), and tier-aware offline H.264 optimization.

### Self-Healing Runtime Reliability
- **Closed-Loop `AdaptiveGovernor` & Pre-Unlock Priming:** Samples lightweight process CPU time (`GetProcessTimes`) on a 4-second cadence to scale render resolution and HUD refresh rates on constrained hardware without interfering with modern GPUs, while priming Frame 0 behind the lock screen during Windows boot.
- **Active DXGI Occlusion Recovery & Windows 11 Z-Order Healing:** Probes `DXGI_STATUS_OCCLUDED` every `500 ms` only while hidden, heals `Progman` / classic `WorkerW` parenting across unlock/resume/`EVENT_OBJECT_REORDER`, guards stale async `OnReadSample` callbacks, and recovers via a unified bounded exponential ladder (`250 ms` – `30 s`).

---

## Architecture

**Lite Wallpaper** is organized as six focused pure-Rust crates communicating over a hardened binary-free JSON named pipe (`\\.\pipe\...`):

```mermaid
flowchart LR
    UI["LiteWallpaper.exe<br/>(litewall-ui · Direct2D)<br/>Exits to 0 MB when closed"]
    IPC["Named Pipe IPC<br/>Status · Apply · Tools · Widgets"]
    RT["LiteWallpaper.Runtime.exe<br/>(litewall-runtime · Tray, Policies &amp; HUD)"]
    TAP["LiteWallpaper.TaskbarTap.dll<br/>(litewall-taskbar-tap · Win11 XAML)"]
    MF["litewall-media<br/>MF DXVA/SW NV12 · HLSL Crossfade · WASAPI"]
    WIN["litewall-win &amp; D3D11<br/>Progman / WorkerW · Widgets · Radial Wheel"]
    CORE["litewall-core<br/>Adaptive Engine · State · Schema · Rules"]

    UI <--> IPC <--> RT
    RT --> MF --> WIN
    RT --> TAP
    RT -. Rules &amp; Schema .-> CORE
    UI -. Shared Model .-> CORE
```

| Crate | Role | Key Responsibilities |
| --- | --- | --- |
| [`litewall-core`](crates/litewall-core) | Pure Core Logic | Config/selection schema, `AdaptiveGovernor` & tier logic, Radial Wheel/Taskbar/Start Menu/Widget models, occlusion policy engine, update changelog parser |
| [`litewall-win`](crates/litewall-win) | Win32 & Desktop Surfaces | `Progman`/`WorkerW` self-healing, 55 Direct2D widget renderers & telemetry providers, Dynamic Island, 8 animated cursor packs, Lock Screen sync/Standby, dynamic Edge WebView2 host, shared `ID3D11Device`, Radial Wheel, Taskbar styler & HUD, IPC |
| [`litewall-media`](crates/litewall-media) | GPU Media & Crossfade Pipeline | Direct3D 11 device & VideoProcessor, 3-tier `HW NV12` / `SW NV12` / `SW RGB32` decode, precompiled HLSL crossfade & loop fade shaders, bounded `8 MB` `WallpaperPreloader`, DXGI flip swapchains, WASAPI audio |
| [`litewall-runtime`](crates/litewall-runtime) | Headless Background Engine | Controller message loop (`WNDCLASSEXW`), closed-loop adaptive governor, pre-unlock priming, bounded recovery ladder, tray menu & rich update toast, playlist rotation |
| [`litewall-taskbar-tap`](crates/litewall-taskbar-tap) | Windows 11 Explorer XAML Tap | Safe-clamped Taskbar, Start Menu, Shell Panels & File Explorer visual tree styling (`Taskbar v43` / `Start v30` / `Panels v6` / `Explorer v7`) |
| [`litewall-ui`](crates/litewall-ui) | Control Studio App | Custom Direct2D / DirectWrite monochrome renderer across 5 pages (**Wallpaper**, **Playlists**, **Preferences**, **Desktop**, **Widgets**), update changelog modal, background jobs, `--capture` mode |

---

## Performance & Footprint

| Characteristic | Architectural Guarantee |
| --- | --- |
| **Idle Core CPU (Verified Win11 26300)** | **`0.31%`** (`0.02%` total — **70× lower** than `21.76%` baseline) |
| **Runtime Working Set / Private Commit** | **`20.55–21.18 MB` WS** / `23.29–26.06 MB` PM (`173.7 → 37.6` page faults/s) |
| **Cold Shell Startup (`last-autostart.json`)** | **`136.2 ms`** shell detected / `151.9 ms` host ready (**8.6× faster** than `1,293.7 ms`) |
| **Idle UI Memory Footprint** | `0 MiB` when closed (`LiteWallpaper.exe` terminates cleanly; does not minimize to background RAM) |
| **Runtime Dependencies** | Self-contained static MSVC CRT executables — `0` external VC++/WebView/Chromium DLLs |
| **CPU Frame Readbacks** | `0` (`application_cpu_readbacks = 0`; decoded NV12/BGRA textures stay on GPU) |
| **Retained Frame Cap** | Max `3` decoded GPU frames per decoder domain + bounded `8 MB` preloader cache (OS file-cache fallback) |
| **Older / Constrained Hardware** | Automatic `Standard`/`Legacy` tier scaling (`SW NV12`, `70–85%` render scale, `85%` coverage pause, `3–5s` HUD cadence) |
| **Fullscreen & Covered Desktop** | Automatically pauses presentation & pumps `0` frames under fullscreen games/apps or covered desktops |

---

## Install, Upgrade & CLI Reference

### Interactive Setup vs Portable Mode

1. **Setup Wizard:** Double-click `LiteWallpaper-4.1.0-Setup.exe`, pick your directory, shortcuts, and **Start with Windows** option, then click **Install**.
2. **Script-Free Portable Mode:** Extract `LiteWallpaper-4.1.0-windows-x64.zip` and run `LiteWallpaper.exe` directly (no `.cmd`/`.ps1` scripts included).
3. **Uninstall:** Remove natively via **Settings > Apps > Lite Wallpaper** or run `LiteWallpaper.exe --uninstall`. Your library, playlists, widgets, and settings in `%LOCALAPPDATA%\LiteWallpaper` stay intact.

### Command-Line Interfaces

| Binary | Arguments | Purpose |
| --- | --- | --- |
| `LiteWallpaper.exe` | `--capture <out.png> --page <0..4> --tab <0..2> --size <WxH>` | Render deterministic UI page screenshot to PNG |
| `LiteWallpaper.exe` | `--preview <media> <poster.png> <meta.json>` | Inspect media streams & generate WIC/MF poster frame |
| `LiteWallpaper.Runtime.exe` | `--start` / `--autostart` / `--status` / `--pause` / `--resume` / `--restore` | Direct headless runtime control and JSON status inspection |
| `LiteWallpaper-4.1.0-Setup.exe` | `--verify-payload` | Cryptographically verify embedded ZIP hash, manifest & commit SHA without installing |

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
./tools/lite-wallpaper/package-rust.ps1 -BinaryDirectory target\release -Destination dist\LiteWallpaper-4.1.0 -Version '4.1.0'
./tools/lite-wallpaper/build-setup.ps1 -PackageZip dist\LiteWallpaper-4.1.0-windows-x64.zip -OutputExe dist\LiteWallpaper-4.1.0-Setup.exe
./tools/lite-wallpaper/check-package.ps1 -PackageZip dist\LiteWallpaper-4.1.0-windows-x64.zip -SetupExe dist\LiteWallpaper-4.1.0-Setup.exe -ExpectCommit $commit -ExpectVersion '4.1.0'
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
    <img src=".github/support-banner.svg" alt="Buy me a coffee - support this project" width="900" />
  </a>
</p>

**Thank you very much to everyone who supports this work, shares it, reports issues or leaves a star. You make it possible.**
