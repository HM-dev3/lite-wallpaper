<p align="center">
  <img src="./logo.png" alt="Lite Wallpaper Logo" width="160" />
</p>

<h1 align="center">Lite Wallpaper</h1>

<p align="center">
  <strong>Ultra-lightweight, zero-copy native Windows x64 live video wallpaper engine.</strong>
</p>

---

## What is Lite Wallpaper?

**Lite Wallpaper** is built from the ground up for people who want smooth video wallpapers on Windows without sacrificing gaming FPS, battery life, or RAM. There is no Electron, no embedded browser, no polling loops, and no always-resident UI.

It splits into a **headless background runtime** and an **on-demand control UI** that exits completely when closed—keeping your desktop alive while staying virtually invisible in Task Manager.

---

## Key Capabilities

- **Zero-Copy GPU Video Pipeline**
  - Hardware-native **Windows Media Foundation** DXVA decode (H.264, HEVC, AV1 up to 4K 60 FPS) rendered directly through **Direct3D 11 / DXGI** with zero CPU frame readbacks.
- **Event-Driven Power & Visibility Intelligence**
  - Automatically pauses or halves playback rate when windows cover the desktop, fullscreen apps/games launch, the session locks, or Energy Saver / low-memory conditions trigger.
  - Seamless static poster fallback when motion is paused or blocked.
- **Multi-Monitor & Visual Controls**
  - Independent per-display video selection and framing (**Fill / Fit / Stretch**) across dual SDR monitors.
  - Playback speed (`0.10×` – `4.00×`) plus hardware-accelerated brightness, contrast, saturation, and hue adjustments.
- **Library, Playlists & Offline Optimizer**
  - Cached thumbnails, search, favorites, pins, and playlists with shuffle, loop, and timed rotation.
  - Built-in non-destructive **Offline Optimizer** to re-encode heavy videos into lightweight H.264 copies.
- **Clean Windows Integration**
  - System tray controls, optional Task Scheduler logon startup (without opening the UI), and full MSAA screen-reader accessibility.

---

## Architecture

- **Primary Stack:** C++23 (Win32, Direct2D, DirectWrite, WIC, D3D11, DXGI, Media Foundation)
- **Rust Workspace Port:** Pure `windows` crate implementation (`litewall-core`, `litewall-win`, `litewall-media`, `litewall-runtime`, `litewall-ui`)
