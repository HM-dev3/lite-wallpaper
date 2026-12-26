# Known Limitations — Lite Wallpaper 4.0.0

## Verification scope

- **Verified locally (Windows 11 x64):**
  - Clean zero-warning lint gate (`cargo clippy --workspace --all-targets -- -D warnings`) and full Rust workspace regression suite (`cargo test --workspace`).
  - Static-CRT release builds (`LiteWallpaper.exe`, `LiteWallpaper.Runtime.exe`, `LiteWallpaper.TaskbarTap.dll`), end-to-end packaging (`package-rust.ps1`), Setup Wizard compilation (`build-setup.ps1`), embedded payload & hash cross-verification (`check-package.ps1` + `--verify-payload`), and per-user deployment.
  - Direct3D 11 + Media Foundation 3-tier `HW NV12 -> SW NV12 -> SW RGB32` pipelines, HLSL GPU crossfade shaders, DXGI occlusion probe/recovery logic, WASAPI audio policies, Desktop Tools (Taskbar/Start Menu/HUD/Radial Wheel/Widgets), and responsive Direct2D UI layout rendering.
- **Environment notes:**
  - Live Explorer desktop host parenting (`Progman`/`WorkerW`) requires an interactive `WinSta0\Default` desktop session with Windows Explorer running.
  - Windows 10 Explorer `WorkerW` parenting, HDR panels, physical multi-display hot-plug, S3/Modern Standby transitions, and uncommon GPU drivers rely on Windows system drivers and gracefully fall back to static wallpaper management when unsupported. On Windows 10, custom Taskbar styles (`Clear`, `Pill`, `Islands`, `Shelf`, `Prism`) use native monochrome acrylic glass (`ACCENT_ENABLE_ACRYLICBLURBEHIND`, build ≥ 17134) while custom Start Menu styling remains Windows 11-only.

## Displays

- Supports up to two unambiguous SDR displays, each up to `3840×2160` (`4K`). Panels exceeding `3840×2160`, active HDR / Automatic Color Management, hardware monitor cloning/spanning, >2 active outputs, or mismatched adapters safely stay on the static wallpaper.
- If Windows Wallpaper fit ("Choose a fit for your desktop image") is set to **Span**, static poster installation fails (`wallpaper-position`). The control app detects this during **Apply** and offers to switch Windows wallpaper fit to **Fill**.
- Displays whose internal Windows path changes across driver/cable reconnects are matched via stored stable display identity; if a monitor cannot be matched automatically, select it again and click **Apply**.

## Media

- Uses native Windows Media Foundation hardware decode with `NV12` surfaces for video (`H.264 Baseline/Main/High`, `HEVC Main`, compatible `AV1 Profile 0`, `VP8`, `VP9`, progressive, square pixels, SDR/BT.709 up to `4K 60 FPS`, with software `RGB32` `IMF2DBuffer::Lock2D` fallback when hardware decode is unavailable) and Windows Imaging Component (WIC) + `D3D11_USAGE_DEFAULT` BGRA upload for animated `GIF`s and static images up to `8K`. Windows N editions require the official Microsoft Media Feature Pack.
- Videos carrying standard orthogonal mobile rotation metadata (`0°`, `90°`, `180°`, `270°`) are rotated on GPU by the Direct3D 11 Video Processor when supported by the adapter; arbitrary non-orthogonal rotation angles remain unsupported.
- **Zero-copy runtime design:** Decoded frames stay on GPU surfaces (`0` CPU frame readbacks, `0` `CopyResource` readback calls; runtime retained decoded frame cap is `3`). Paused, covered, and occluded states hold the decoder warm for instant wake, whereas system suspend, remote sessions, display topology changes, and **Restore** release hardware allocations cleanly.

## Behavior & Offline Optimizer

- Low system memory holds static wallpaper temporarily and re-checks at bounded intervals before resuming automatically.
- **Browser / URL Wallpapers:** Dynamically reuse the system Microsoft Edge WebView2 Runtime (zero `WebView2Loader.dll` bundled). Interactive webpages use more RAM/CPU than native hardware-decoded video wallpapers; occlusion/fullscreen suspend and mute apply automatically.
- **Lock Screen Security Boundary:** Windows isolates the `Win+L` `Winlogon` secure desktop from user-mode apps. Lite Wallpaper pairs native WinRT `LockScreen::SetImageFileAsync` wallpaper syncing with an optional pre-lock **Live Standby** overlay (`Ctrl+Alt+L`, idle timer, or `/s` screensaver mode).
- Default Power policy **Reduce** halves playback speed while running on Battery Saver / Energy Saver; **Pause** pauses playback altogether.
- **Offline Optimizer** requires playback to be stopped, uses Windows Media Foundation H.264 encoding sized strictly for the chosen display/refresh/fit mode (never upscaled), and leaves original media untouched.
- Builds without a trusted Authenticode signature remain unsigned; always verify SHA-256 checksums and commit provenance from the official release page.
