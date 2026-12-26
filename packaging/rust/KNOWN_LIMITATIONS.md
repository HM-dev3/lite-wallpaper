# Known Limitations — Lite Wallpaper 4.0.1

## Verification scope
- Verified locally on Windows 11 x64 with full workspace compilation (`--release`, static MSVC CRT), `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), full `cargo test --workspace` suite (75+ tests), Setup Wizard `--verify-payload` & `check-package.ps1` integrity checks, and UI/Setup visual captures.
- Live desktop host parenting (`Progman`/`WorkerW`) requires an interactive `WinSta0\Default` user desktop session with Explorer running.
- Windows 10 Explorer `WorkerW` fallback, physical hot-plug/HDR panels, S3/Modern Standby hardware transitions, and multi-GPU laptops beyond the test machine depend on system drivers and are guarded by static fallback when unsupported. On Windows 10, custom Taskbar styles use native monochrome acrylic glass (`ACCENT_ENABLE_ACRYLICBLURBEHIND`, build ≥ 17134) while custom Start Menu styling remains Windows 11-only.

## Displays
- Supports up to two unambiguous SDR outputs, each up to `3840×2160` (`4K`). Panels exceeding `3840×2160`, active HDR/ACM, monitor cloning/spanning, or >2 active outputs fall back safely to static wallpaper management.
- If Windows "Choose a fit" is set to **Span**, static poster placement fails (`wallpaper-position`). The control app detects this on **Apply** and offers to switch Windows wallpaper fit to **Fill**.

## Media
- Native Media Foundation hardware decode with NV12 surfaces is used for video (`H.264`, `HEVC Main`, `AV1 Profile 0`, `VP8`, `VP9`, progressive, square pixels, SDR/BT.709 up to `4K 60 FPS`, with software `RGB32` fallback), alongside WIC + `D3D11_USAGE_DEFAULT` BGRA upload for animated GIFs and still images up to 8K.
- Windows N editions require the optional Microsoft Media Feature Pack.
- Standard `0° / 90° / 180° / 270°` video rotation metadata is handled on GPU by the D3D11 Video Processor when supported; non-orthogonal rotation angles remain unsupported.
- Paused, covered, and occluded states keep decoder allocations warm for instant resume (with zero active frame pumping); display topology changes, suspend, and **Restore** release them cleanly.

## Behavior & Offline Optimizer
- Low-memory conditions hold static wallpaper and re-check on a bounded cadence before resuming playback automatically.
- Browser/URL wallpapers require the system Microsoft Edge WebView2 Runtime (zero `WebView2Loader.dll` bundled). Windows `Win+L` lock screen sync uses native WinRT `LockScreen::SetImageFileAsync` alongside an optional pre-lock Live Standby overlay.
- **Offline Optimizer** requires stopped playback, uses Media Foundation H.264 encoding, preserves originals untouched, and writes lossy copies only when requested.
- Release binaries without an Authenticode certificate remain unsigned.
