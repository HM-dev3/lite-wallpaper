# Lite Wallpaper — Native Linux (KDE Plasma 6 & 5)

**Native pure-Rust live wallpaper studio, headless policy daemon, and Qt6 + `libmpv` KDE Plasma wallpaper plugin.**

- **Cold launch `< 0.7s` target achieved:** `37.44 ms` runtime autostart median, `27.4 ms` live X11 first frame median, `37.7 ms` live Wayland first frame.
- **Minimal memory & idle CPU:** `4.58 MB` runtime daemon `VmRSS` (`0.0%` CPU while paused), `0 MB` UI memory when window is closed (`litewallpaper` exits cleanly).
- **RAM-only telemetry:** Header status displays RAM usage only (zero GPU usage telemetry).
- **Pure Monochrome Sunlit UI:** Matching visual identity (`winit` + `softbuffer` + `tiny-skia` + `cosmic-text`) with zero Electron/Chromium/WebView overhead.

> [!NOTE]
> **Community testing wanted.** Due to limited resources, the Linux (KDE Plasma) version has not yet been tested as thoroughly as the Windows version, and it has only been verified on a small number of systems. We would greatly appreciate it if you tried it and shared your experience: what works, what doesn't, and your distribution, Plasma version and session type (Wayland or X11). Please report feedback through [GitHub Issues](https://github.com/HM-dev3/lite-wallpaper/issues).

---

## Architecture

```mermaid
flowchart LR
    UI["litewallpaper<br/>(litewall-linux-ui · tiny-skia)<br/>Exits to 0 MB when closed"]
    IPC["Unix Domain Socket IPC<br/>$XDG_RUNTIME_DIR/lite-wallpaper/control.sock"]
    RT["litewallpaper-runtime<br/>(litewall-linux-runtime · Tray, KWin, Hotkeys)"]
    STATE["Atomic JSON State<br/>wallpaper-state.json (inotify) + last-state.json"]
    QML["Qt6 QML Plugin (liblitewallqml.so)<br/>MpvWallpaperItem + LiteWallBridge"]
    X11P["litewallpaper-player<br/>X11 _NET_WM_WINDOW_TYPE_DESKTOP fallback"]
    CORE["litewall-core<br/>Shared Schema · Policies · Playlists"]

    UI <--> IPC <--> RT
    RT --> STATE
    STATE -. inotify .-> QML
    STATE -. inotify / args .-> X11P
    RT -. Rules & Schema .-> CORE
    UI -. Shared Model .-> CORE
```

### Components

| Component | Path | Responsibility |
|---|---|---|
| `litewall-core` | [`../crates/litewall-core`](../crates/litewall-core) | Shared OS-neutral schema, multi-display assignment model, Auto-Switch time/theme rules, policy bitmask, playlists |
| `litewall-linux` | [`crates/litewall-linux`](crates/litewall-linux) | XDG paths, `kscreen-doctor`/XRandR display topology, `PlasmaShell.evaluateScript`, KWin D-Bus `/Watcher`, KGlobalAccel shortcuts, PipeWire/PulseAudio monitor, UPower/logind/ScreenSaver events, `ksni` SNI tray, `ffmpeg` jobs |
| `litewall-linux-runtime` | [`crates/litewall-linux-runtime`](crates/litewall-linux-runtime) | Single-instance headless daemon (`litewallpaper-runtime`), policy evaluator, playlist rotation, CLI control, atomic state writer |
| `litewall-linux-ui` | [`crates/litewall-linux-ui`](crates/litewall-linux-ui) | Monochrome studio UI (`litewallpaper`), live preview canvas, Preferences/Hotkey capture, RAM-only telemetry pill, native KDE file picker (`kdialog`/`zenity`) |
| `litewall-linux-player` | [`crates/litewall-linux-player`](crates/litewall-linux-player) | Dedicated X11 desktop-window fallback (`litewallpaper-player`) embedding `mpv --wid` when Plasma wallpaper scripting is unavailable |
| `liblitewallqml.so` | [`plasma/plugin`](plasma/plugin) | Qt6 `QQuickFramebufferObject` (`MpvWallpaperItem`) rendering hardware-decoded `libmpv` video directly behind Plasma desktop icons, with fullscreen release/reload |
| Plasma KPackages | [`plasma/package-plasma6`](plasma/package-plasma6), [`plasma/package-plasma5`](plasma/package-plasma5) | Native Plasma 6 (Qt6) and Plasma 5 (`org.kde.plasma.core`) wallpaper plugins |
| KWin Watcher Script | [`plasma/kwin-watcher`](plasma/kwin-watcher) | Wayland + X11 KWin Scripting plugin reporting active window / fullscreen / desktop-coverage changes over D-Bus |

---

## Feature Parity

- **Formats:** Video (`MP4`, `MKV`, `WebM`, `MOV`, `M4V`, `AVI`, `WMV`), animated `GIF`, static images (`PNG`, `JPG`, `WebP`, `BMP`).
- **Framing & Multi-Display:** `Fill`, `Fit`, `Stretch`, `Center`; `Per-Monitor`, `Duplicate`, and `Span` (normalized viewport crop per screen); primary/concrete display deduplication matching Windows.
- **Visual Grading & Motion:** Real-time `Brightness`, `Contrast`, `Saturation`, `Hue`, `Sharpness`, playback speed (`0.10x`–`4.00x`), FPS cap.
- **Policies & Power:** Pause or unload GPU/decoder (`release`) on fullscreen, Pause on covered desktop, pause/reduce on battery / power-saver, Lock-screen & `logind` Suspend/Resume automatic pause and recovery.
- **Pause Apps (Customizable):** User-editable process rules (`.exe` suffixes stripped automatically on Linux) matching both KWin focused windows (`focused_app`) and visible current-screen/desktop windows (`visible_apps`, including unfocused X11 apps like `xclock`), with X11 `_NET_WM_PID` / `WM_CLASS` fallback.
- **Auto-Switch & Feedback-Loop Protection:** Switch wallpapers automatically by 24h Day/Night schedule or KDE Light/Dark color-scheme changes (`org.freedesktop.portal.Settings`), preserving both configured assignments without overwrite feedback loops.
- **Global Hotkeys (Customizable):** Editable keybindings registered cleanly via KDE `org.kde.kglobalaccel` (`Ctrl+Alt+P`, `Ctrl+Alt+M`, `Ctrl+Alt+Right`, `Ctrl+Alt+Left` defaults).
- **Audio & Tray:** Volume & mute controls, fullscreen/concurrent PipeWire+PulseAudio auto-mute, native KDE StatusNotifierItem (`ksni`) tray menu.
- **Startup Integration:** XDG autostart desktop entry with `X-KDE-autostart-phase=1` and persistent `last-state.json` boot fast-path.

---

## Compatibility Matrix

### Verified in Real KDE Testbed

Measured in WSL2 (`Ubuntu 26.04.1 LTS`, Linux `6.18.58.1-microsoft-standard-WSL2`, Plasma `6.6.7`, KWin Wayland `6.6.7`, KWin X11 `6.6.4`, Qt `6.10.2`, `libmpv` API `2.5.0` / `mpv v0.41.0`, `ffmpeg 8.0.1`):

| Configuration | Status | Observed Evidence |
|---|---|---|
| KDE Plasma 6 Wayland (`kwin_wayland` + `plasmashell`) | **Verified** | Live Wayland session started, `kwin_watcher_active: true`, `4/4` `KGlobalAccel` shortcuts registered, UI first frame `37.7 ms` ([`verification/kde-wayland-test.log`](verification/kde-wayland-test.log)) |
| KDE Plasma 6 X11 (`kwin_x11` + `Xvfb`) | **Verified** | Live X11 session started with `litewallpaper-player` (`backend: x11-player`), `kwin_watcher_active: true`, UI rendered cleanly at `27.4 ms` median first frame ([`verification/kde-x11-test.log`](verification/kde-x11-test.log), [`verification/x11-live-ui.png`](verification/x11-live-ui.png)) |
| Qt6 `libmpv` FBO Wallpaper Plugin (`MpvWallpaperItem`) | **Verified** | Upright `nvdec-copy` hardware frame rendering (`/dev/dxg`), `--pause` frame freeze (`20 -> 20`), `--resume`, D-Bus fullscreen `release` (`hwdec=none`) & clean decoder reload, `--restore` unload ([`verification/qml-live-test.log`](verification/qml-live-test.log), [`verification/qml-mpv-frame.png`](verification/qml-mpv-frame.png)) |
| Formats (`.mp4`, `.mkv`, `.webm`, `.gif`, `.png`) & Error Recovery | **Verified** | Poster extraction, runtime state publication, clean error on missing file, automatic recovery ([`verification/lifecycle-and-pkg-test.log`](verification/lifecycle-and-pkg-test.log)) |
| Packaging (`.deb`, `.tar.gz`, `.AppImage`) | **Verified** | Metadata validation (`desktop-file-validate`, `appstreamcli`), `dpkg -i` install/reinstall/remove, user `--user` install/uninstall, AppImage execution ([`verification/lifecycle-and-pkg-test.log`](verification/lifecycle-and-pkg-test.log)) |

### Verified on Physical ARM64 Hardware (`aarch64` / KDE Plasma 6.6.7)

Tested natively on a rooted **Poco F5 (`23049PCD8G`, Snapdragon 7+ Gen 2 `aarch64`, 8 cores)** inside an isolated **Ubuntu 26.04.1 LTS `aarch64`** chroot (KDE Plasma `6.6.7`, KWin `6.6.7`, Qt6, `libmpv` `2.5.0` / `mpv v0.41.0`, `ffmpeg 8.0.1`, Termux PulseAudio `17.0-dirty` over TCP, real kernel `/sys/class/power_supply` sysfs). Note that Android SELinux isolates `SurfaceFlinger` from chroot clients and the Android kernel disables SVE in `AT_HWCAP` (causing Mesa `llvmpipe` LLVM 22 MCJIT to raise `SIGILL`), so live compositor verification ran inside `Xvfb :10`/`:12` and `kwin_wayland --virtual` with `GALLIUM_DRIVER=softpipe LIBGL_ALWAYS_SOFTWARE=1`:

| Configuration / Scenario | Status | Observed Evidence |
|---|---|---|
| Native ARM64 Build, Lint & Tests | **Verified** | `cargo clippy -- -D warnings` (0 warnings), `cargo test --workspace` (**27/27 passed**: `15 + 4 + 5 + 3`), `appstreamcli validate` (`pedantic: 1`) |
| Qt6 `MpvWallpaperItem` 6-Phase Lifecycle (`aarch64`) | **Verified** | Active playback (`frames=5`, `hwdec=no`, `grabbed=1`), `--pause` freeze (`5 -> 5`), `--resume` (`6`), fullscreen `release` (`hwdec=none`) & reload (`frames=2`), `--restore` ([`verification/arm64-phone/qml-arm64-test.log`](verification/arm64-phone/qml-arm64-test.log), [`verification/arm64-phone/qml-arm64-frame.png`](verification/arm64-phone/qml-arm64-frame.png)) |
| Live KDE Plasma 6 X11 (`kwin_x11` + `plasmashell`) | **Verified** | Attached (`plasma.attached: true`, `kwin_watcher_active: true` via KWin 6 `/Scripting/Script<id>`), `xclock` triggered `app_rule: true -> false`, `mpv --fs` triggered `policy_released: true -> false`, `--restore` `RESTORED=1`, UI `27.4–37.6 ms` first frame ([`verification/arm64-phone/kde-x11-live-test.log`](verification/arm64-phone/kde-x11-live-test.log)) |
| Real PulseAudio Concurrent Audio Auto-Mute | **Verified** | Termux PulseAudio `17.0-dirty` + `ffmpeg` / `paplay` playback auto-muted (`other_audio_active: true`, `muted: true`) and restored cleanly on stop ([`verification/arm64-phone/pulseaudio-automute-test.log`](verification/arm64-phone/pulseaudio-automute-test.log)) |
| Sysfs Battery, Auto-Switch & 30-Cycle Soak Test | **Verified** | Read real kernel `/sys/class/power_supply/battery` (`Full`, `100%`) + `USB`/`Wireless`; verified Theme (`kdeglobals`) & Schedule switching; 30 rapid cycles (`.mkv`/`.mp4`/4K/`.webm`/`.gif`/`.png`, playlists, pause/resume) with `3412 KB -> 3780 KB` RSS, `PAUSED_3S_TICKS=1`, `0` leaked players ([`verification/arm64-phone/soak-and-policies-test.log`](verification/arm64-phone/soak-and-policies-test.log)) |
| ARM64 KDE Wayland (`kwin_wayland --virtual`) | **Verified** | Live Wayland session started, `kwin_watcher_active: true`, `4/4` `KGlobalAccel` hotkeys active, live Wayland UI `138.6 ms` first frame ([`verification/arm64-phone/kde-wayland-arm64-test.log`](verification/arm64-phone/kde-wayland-arm64-test.log)) |

### Implemented, Unverified on Physical Hardware

- Physical bare-metal **AMD VA-API**, **Intel QSV / VA-API**, Adreno native EGL/Vulkan zero-copy, and native Linux NVIDIA EGL zero-copy (`hwdec=nvdec` vs `nvdec-copy`).
- Physical bare-metal multi-monitor Wayland/X11 desktop outside virtual compositors (`Xvfb` / `--virtual` / WSL2) with active panel/desktop containment integration across reboots.
- Physical **KDE Plasma 5.27** (Qt5 QML fallback plugin in [`plasma/package-plasma5`](plasma/package-plasma5) — QML scene plugin compiled for Qt6 only; Plasma 5 uses the `package-plasma5` QML package paired with Qt5/compatible build or `litewallpaper-player` X11 fallback).
- Physical laptop battery discharge power-saving state transitions (`Discharging` threshold curve) and suspend/resume hardware wake behavior (phone tests observed AC/`Full` kernel sysfs state).
- Full `flatpak-builder` sandbox build of [`packaging/flatpak/com.hasib.LiteWallpaper.yml`](packaging/flatpak/com.hasib.LiteWallpaper.yml).

---

## Verified Benchmarks (Release LTO)

See [`verification/benchmarks.md`](verification/benchmarks.md) (`x86_64` WSL2) and [`verification/arm64-phone/arm64-benchmarks.md`](verification/arm64-phone/arm64-benchmarks.md) (`aarch64` Poco F5 Snapdragon 7+ Gen 2):

#### x86_64 Testbed Benchmarks (`Ubuntu 26.04.1 WSL2`, Release LTO)

| Metric | Min | Median | Max | Target |
|---|---:|---:|---:|---|
| Cold `litewallpaper-runtime --autostart` (wall-clock to state + IPC) | `34.73 ms` | **`37.44 ms`** | `132.2 ms` | `< 700 ms` |
| Cold `litewallpaper --render-preview` (1280×800 PNG) | `69.45 ms` | **`75.45 ms`** | `88.51 ms` | `< 700 ms` |
| Live X11 `litewallpaper` first frame | `27.2 ms` | **`27.4 ms`** | `29.4 ms` | `< 700 ms` |
| Live Wayland `litewallpaper` first frame | — | **`37.7 ms`** (single run) | — | `< 700 ms` |
| Hot IPC (`--status` / `--pause` / `--resume`) | `13.41 ms` | `40.38` / `46.67` / `86.04 ms` | `90.2 ms` | — |
| Daemon memory (`litewallpaper-runtime` `VmRSS`) | `4.58 MB` (active) | — | `4.67 MB` (paused) | — |
| Studio UI memory (`litewallpaper` `VmRSS` live 1280×800) | — | **`39.21 MB`** (`0 MB` when closed) | — | — |
| Paused daemon CPU usage (3 s window) | — | **`0.0%`** | — | `~0%` |

#### ARM64 Phone Benchmarks (Poco F5 `aarch64`, Release LTO, 5 Runs Each)

| Metric | Min | Median | Max | Target |
|---|---:|---:|---:|---|
| Cold `litewallpaper-runtime --autostart` | `66.04 ms` | **`70.25 ms`** | `108.73 ms` | `< 700 ms` |
| Cold `litewallpaper --render-preview` (1280×800 PNG) | `46.84 ms` | **`48.3 ms`** | `55.66 ms` | `< 700 ms` |
| Live X11 `litewallpaper` first frame (`first_frame_ms`) | `21.1 ms` | **`21.6 ms`** | `22.6 ms` | `< 700 ms` |
| Hot IPC (`--status` / `--pause` / `--resume`) | `39.61 ms` | `40.26` / `81.0` / `40.89 ms` | `83.51 ms` | — |
| Daemon memory (`litewallpaper-runtime` `VmRSS`) | `4.54 MB` (active) | — | `4.7 MB` (paused) | — |
| Studio UI memory (`litewallpaper` `VmRSS` live 1280×800) | — | **`22.63 MB`** (`0 MB` when closed) | — | — |
| Paused daemon CPU usage (3 s window) | — | **`0.4%`** (soak `1` CPU tick / 3 s) | — | `~0%` |

---

## Visual Verification

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="./verification/ui-wallpaper.png"><img src="./verification/ui-wallpaper.png" alt="Linux UI — Wallpaper Studio" width="100%" /></a>
      <p align="center"><strong>Wallpaper Studio (RAM-Only Telemetry Pill)</strong></p>
    </td>
    <td width="50%" valign="top">
      <a href="./verification/ui-preferences.png"><img src="./verification/ui-preferences.png" alt="Linux UI — Preferences & KDE Integration" width="100%" /></a>
      <p align="center"><strong>Preferences, Pause Apps, Hotkeys &amp; KDE Status</strong></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="./verification/x11-live-ui.png"><img src="./verification/x11-live-ui.png" alt="Live KWin X11 Window" width="100%" /></a>
      <p align="center"><strong>Live KWin X11 Session (<code>x11-player</code> backend)</strong></p>
    </td>
    <td width="50%" valign="top">
      <a href="./verification/qml-mpv-frame.png"><img src="./verification/qml-mpv-frame.png" alt="Qt6 libmpv QML Wallpaper Frame" width="100%" /></a>
      <p align="center"><strong>Qt6 + <code>libmpv</code> QML FBO Frame (<code>nvdec-copy</code>)</strong></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="./verification/arm64-phone/arm64-x11-ui-wallpaper.png"><img src="./verification/arm64-phone/arm64-x11-ui-wallpaper.png" alt="ARM64 Live KDE Plasma 6 Studio UI" width="100%" /></a>
      <p align="center"><strong>ARM64 Poco F5 — Live Studio on Plasma 6 (<code>RAM 9 MB</code>)</strong></p>
    </td>
    <td width="50%" valign="top">
      <a href="./verification/arm64-phone/arm64-x11-ui-preferences.png"><img src="./verification/arm64-phone/arm64-x11-ui-preferences.png" alt="ARM64 Live KDE Plasma 6 Preferences &amp; Wallpaper" width="100%" /></a>
      <p align="center"><strong>ARM64 Poco F5 — Live <code>Plasma 6 • x11</code> &amp; Pause Rules</strong></p>
    </td>
  </tr>
</table>

---

## Installation & Removal

### Option 1: Debian / Ubuntu / KDE Neon (`.deb`, `amd64` & `arm64`)

```bash
sudo apt install ./lite-wallpaper_2.1.0_amd64.deb   # or _arm64.deb on aarch64
```

Remove (keeps user library & settings in `~/.config/lite-wallpaper` and `~/.local/share/lite-wallpaper`):

```bash
sudo apt remove lite-wallpaper
```

### Option 2: Portable Archive (`.tar.gz`, Any Distro, `x86_64` & `aarch64`)

Requires Qt6 Quick/QML/OpenGL and `libmpv2` (plus optional `ffmpeg`, `kdialog`, `mpv`) installed from your distro packages.

```bash
tar -xzf LiteWallpaper-2.1.0-linux-x86_64.tar.gz   # or LiteWallpaper-2.1.0-linux-aarch64.tar.gz
cd LiteWallpaper-2.1.0-linux-x86_64
./install.sh --user        # or: sudo ./install.sh --system
```

Log out and log back in (or restart `plasmashell`) once after a `--user` install so `~/.config/plasma-workspace/env/litewallpaper-qml.sh` adds the user QML import path to `plasmashell`.

Uninstall:

```bash
./uninstall.sh --user      # add --purge to remove user config & library
```

### Option 3: AppImage (`.AppImage`)

```bash
chmod +x LiteWallpaper-2.1.0-x86_64.AppImage
./LiteWallpaper-2.1.0-x86_64.AppImage --install-kde-integration
./LiteWallpaper-2.1.0-x86_64.AppImage
```

Run `--runtime` to launch the headless daemon directly:

```bash
./LiteWallpaper-2.1.0-x86_64.AppImage --runtime --autostart
```

### Option 4: Flatpak Manifest

A Flatpak manifest is provided at [`packaging/flatpak/com.hasib.LiteWallpaper.yml`](packaging/flatpak/com.hasib.LiteWallpaper.yml) (generate offline Cargo sources with `flatpak-cargo-generator` if building disconnected inside `flatpak-builder`). Note that Flatpak sandboxes cannot inject shared Qt6 QML plugins directly into host `plasmashell`; use `.deb` or `./install.sh` for native KDE Plasma wallpaper hosting.

---

## Build from Source

### Dependencies (Ubuntu / Debian / Kubuntu / KDE Neon)

```bash
sudo apt install cmake ninja-build pkg-config qt6-base-dev qt6-declarative-dev \
  libmpv-dev libgl-dev desktop-file-utils appstream fakeroot
```

### Build, Lint, Test & Package

```bash
# 1. Build Qt6 + libmpv QML plugin
cmake -S linux/plasma/plugin -B /tmp/litewall-qml-build -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build /tmp/litewall-qml-build

# 2. Lint, test, and build Linux Rust workspace
cd linux
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace

# 3. Build distribution packages into linux/dist/
BIN_DIR=$PWD/target/release QML_DIR=/tmp/litewall-qml-build/qml/com/hasib/litewallpaper \
  bash packaging/build-tarball.sh
BIN_DIR=$PWD/target/release QML_DIR=/tmp/litewall-qml-build/qml/com/hasib/litewallpaper \
  bash packaging/build-deb.sh
BIN_DIR=$PWD/target/release QML_DIR=/tmp/litewall-qml-build/qml/com/hasib/litewallpaper \
  bash packaging/build-appimage.sh
```

---

## Known Limitations & Troubleshooting

- **Wayland vs X11 fallback:** On native KDE Plasma 6 sessions with `org.kde.plasmashell` over D-Bus and `liblitewallqml.so` installed in `QT_INSTALL_QML`, `litewallpaper-runtime` attaches directly to Plasma Desktop containments via `evaluateScript`. When `plasmashell` D-Bus or the QML plugin is unavailable (e.g., standalone compositors or X11 tests), runtime automatically falls back to `litewallpaper-player` (`_NET_WM_WINDOW_TYPE_DESKTOP` under X11/XWayland).
- **Qt6 QML plugin load order after user install:** `plasmashell` reads `QML_IMPORT_PATH` at session login; run `systemctl --user restart plasma-plasmashell.service` or re-login after `--user` installation if Plasma reports module `"com.hasib.litewallpaper"` is not installed.
- **Software GL on non-SVE ARM64 kernels:** In software-rendered containers/chroots on ARM64 kernels that disable SVE in `AT_HWCAP`, Mesa `llvmpipe` (LLVM 22 MCJIT) can raise `SIGILL`; export `GALLIUM_DRIVER=softpipe LIBGL_ALWAYS_SOFTWARE=1` when hardware Vulkan/GLES drivers are absent.
- **PipeWire/PulseAudio monitoring:** Audio auto-mute inspects active streams via `pw-dump` / `pactl`; in headless sessions without PipeWire/PulseAudio sockets, audio ducking stays idle cleanly with zero errors.
