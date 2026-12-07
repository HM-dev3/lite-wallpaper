# Lite Wallpaper Linux Benchmarks (Release LTO)

Measured in WSL2 (`litewall-kde`, Ubuntu 26.04.1 LTS, 5 runs per latency metric).

## Startup Latency (Target: `< 700 ms`)

| Metric | Min (ms) | Median (ms) | Max (ms) | Status |
|---|---:|---:|---:|---|
| Cold `litewallpaper-runtime --autostart` (wall-clock to state+IPC) | 34.73 | **37.44** | 132.2 | PASS |
| Cold `litewallpaper --render-preview` (1280x800 PNG) | 69.45 | **75.45** | 88.51 | PASS |
| Live X11 `litewallpaper` first frame (`first_frame_ms`) | 27.2 | **27.4** | 29.4 | PASS |

## Hot IPC Round-Trip Latency

| Command | Min (ms) | Median (ms) | Max (ms) |
|---|---:|---:|---:|
| `--status` | 13.41 | 40.38 | 40.55 |
| `--pause` | 46.21 | 46.67 | 51.1 |
| `--resume` | 85.2 | 86.04 | 90.2 |

## Resource Footprint (RAM & Paused CPU)

| Metric | Measured |
|---|---|
| `litewallpaper-runtime` VmRSS (active) | 4.58 MB |
| `litewallpaper-runtime` VmRSS (paused) | 4.67 MB |
| `litewallpaper` UI VmRSS (live 1280x800 window) | 39.21 MB |
| Paused daemon CPU usage over 3s window | 0.0% |
