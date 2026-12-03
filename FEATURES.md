# Features — Lite Wallpaper 2.0.0

| Area | Capabilities |
| --- | --- |
| **Wallpaper Engine** | Native hardware-accelerated live playback of local **MP4 / M4V / MOV / MKV / WebM / AVI / WMV** videos, **animated GIFs**, and **static images (up to 8K)** behind `Progman` / `WorkerW`; Apply, Pause/Resume with frame hold, and Stop & restore |
| **Control App (`LiteWallpaper.exe`)** | Pure Monochrome Sunlit Direct2D interface with 3 streamlined pages (**Wallpaper**, **Playlists**, **Preferences**), sculpted 3D monochrome prism logo, navigation rail, transport footer, drag-and-drop import, cached stills, keyboard & MSAA screen-reader accessibility, and **0 MB footprint on close** (closing the window exits the UI process completely) |
| **Background Runtime (`LiteWallpaper.Runtime.exe`)** | Independent, headless Win32 + Direct3D 11 + DXGI flip-chain runtime compiled with static MSVC CRT (zero external runtime DLLs); owns the system tray icon, playlist rotation timer, audio session, occlusion governor, and Windows startup task |
| **Multi-Display Support** | **Per-Monitor** (independent media & settings per screen), **Duplicate**, and **Span** across up to two SDR displays; per-output framing modes (**Fill**, **Fit**, **Stretch**, **Center**); automatic static wallpaper fallback |
| **Media & GPU Pipeline** | Zero-copy hardware **NV12** DXVA decode (H.264 / HEVC / AV1), **D3D11 VideoProcessor** color-space & scaling pipeline, `D3D11_USAGE_DEFAULT` BGRA upload path for animated GIFs & high-res stills, and `0` CPU frame readbacks |
| **Motion & Live Visuals** | Variable playback speed (`0.10×` – `4.00×`), frame rate caps (**Native**, **30**, **60**, **120 FPS**), and hardware-supported **Brightness**, **Contrast**, **Saturation**, **Hue**, and **Sharpness** adjustments with instant reset |
| **WASAPI Audio** | Integrated background audio with smooth volume slider, toggle mute, **Auto-mute on fullscreen**, and **Auto-mute when another app plays audio** |
| **Library & Playlists** | Up to 64 library items with cached stills, live search, **All / Favorites / Pinned** filters, manual / name / recent sorting, missing-file relink, playlists with shuffle/loop/previous/next/timed rotation (`10s` – `24h`) |
| **Self-Healing & Power Policies** | Presets plus independent rules for **Fullscreen apps**, **Focused apps**, **Covered desktop**, and **Energy Saver**; active `DXGI_STATUS_OCCLUDED` recovery probe; Windows 11 `raised-progman` Z-order self-healing; unified bounded exponential auto-recovery |
| **Offline Optimizer** | Non-destructive hardware H.264 conversion sized accurately to your display resolution, refresh rate, and selected fit mode — original files remain untouched |
| **Installer & Integration** | Custom monochrome **Setup Wizard** (`LiteWallpaper-2.0.0-Setup.exe`), SHA-256 verified payload integrity, customizable install directory, Start Menu & Desktop shortcuts, Task Scheduler logon startup (`--autostart`), and uniform multi-resolution Win32 icons (`16px`–`256px`) across taskbar, desktop, Explorer, and Task Manager |

Browsing the library does not decode videos. Only active display assignments decode and present frames, pausing automatically when covered or occluded.
