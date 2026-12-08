# Lite Wallpaper ARM64 Phone Benchmarks (Release LTO)

Measured natively on **Poco F5 (`23049PCD8G`, Snapdragon 7+ Gen 2 `aarch64`, 8 cores)** inside Ubuntu 26.04.1 LTS chroot (5 runs per latency metric).

## Startup Latency (Target: `< 700 ms`)

| Metric | Min (ms) | Median (ms) | Max (ms) | Status |
|---|---:|---:|---:|---|
| Cold `litewallpaper-runtime --autostart` | 66.04 | **70.25** | 108.73 | PASS |
| Cold `litewallpaper --render-preview` (1280x800 PNG) | 46.84 | **48.3** | 55.66 | PASS |
| Live X11 `litewallpaper` first frame (`first_frame_ms`) | 21.1 | **21.6** | 22.6 | PASS |

## Hot IPC Round-Trip Latency

| Command | Min (ms) | Median (ms) | Max (ms) |
|---|---:|---:|---:|
| `--status` | 39.61 | 40.26 | 40.92 |
| `--pause` | 44.1 | 81.0 | 81.88 |
| `--resume` | 40.65 | 40.89 | 83.51 |

## Resource Footprint (RAM & Paused CPU)

| Metric | Measured |
|---|---|
| `litewallpaper-runtime` VmRSS (active) | 4.54 MB |
| `litewallpaper-runtime` VmRSS (paused) | 4.7 MB |
| `litewallpaper` UI VmRSS (live 1280x800 window) | 22.63 MB |
| Paused daemon CPU usage over 3s window | 0.4% |
