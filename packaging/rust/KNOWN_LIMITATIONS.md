# Known Limitations — Lite Wallpaper 2.0.0

## Verification scope
- Verified locally on Windows 11 x64 with full workspace compilation (`--release`, static MSVC CRT), `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), full `cargo test --workspace` suite (75+ tests), Setup Wizard `--verify-payload` & `check-package.ps1` integrity checks, and UI/Setup visual captures.
- Live desktop host parenting (`Progman`/`WorkerW`) requires an interactive `WinSta0\Default` user desktop session with Explorer running.
- Windows 10 Explorer `WorkerW` fallback, physical hot-plug/HDR panels, S3/Modern Standby hardware transitions, and multi-GPU laptops beyond the test machine depend on system drivers and are guarded by static fallback when unsupported.

## Displays
- Supports up to two unambiguous SDR outputs, each up to `3840×2160` (`4K`). Panels exceeding `3840×2160`, active HDR/ACM, monitor cloning/spanning, or >2 active outputs fall back safely to static wallpaper management.
- If Windows "Choose a fit" is set to **Span**, static poster placement fails (`wallpaper-position`). The control app detects this on **Apply** and offers to switch Windows wallpaper fit to **Fill**.

## Media
- Native Media Foundation hardware decode with NV12 surfaces is used for video (`H.264`, `HEVC Main`, `AV1 Profile 0`, progressive, square pixels, SDR/BT.709 up to `4K 60 FPS`), alongside WIC + `D3D11_USAGE_DEFAULT` BGRA upload for animated GIFs and still images up to 8K.
- Windows N editions require the optional Microsoft Media Feature Pack.
- Videos containing mobile rotation metadata play at raw decoded orientation unless re-exported upright.
- Paused, covered, and occluded states keep decoder allocations warm for instant resume (with zero active frame pumping); display topology changes, suspend, and **Restore** release them cleanly.

## Behavior & Offline Optimizer
- Low-memory conditions hold static wallpaper and re-check on a bounded cadence before resuming playback automatically.
- **Offline Optimizer** requires stopped playback, uses Media Foundation H.264 encoding, preserves originals untouched, and writes lossy copies only when requested.
- Release binaries without an Authenticode certificate remain unsigned.
