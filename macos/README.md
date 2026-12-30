# Lite Wallpaper — Native macOS (Rust + AppKit + AVFoundation)

**Pure Rust native macOS live wallpaper studio, headless background runtime, and desktop customization engine.**

## Architecture

- **`crates/litewall-core`**: Shared OS-neutral configuration schema, playback settings, policy gates, occlusion coverage engine, playlists, YouTube/web parser, Dynamic Island layout, Radial Wheel math, and 54-widget catalog.
- **`macos/crates/litewall-macos`**: Native macOS platform bridge compiled directly by Cargo (`build.rs` + `clang -fobjc-arc`) linking `AppKit`, `AVFoundation`, `CoreImage`, `QuartzCore`, `CoreGraphics`, `CoreText`, `ImageIO`, `WebKit`, `CoreAudio`, `IOKit`, `Carbon`, and `UniformTypeIdentifiers` with zero third-party runtime dependencies.
- **`macos/crates/litewall-macos-runtime` (`LiteWallpaperRuntime`)**: Headless single-instance `NSApplicationActivationPolicyAccessory` daemon owning:
  - Desktop wallpaper windows (`kCGDesktopWindowLevel + 1`, behind desktop icons, across all Spaces) powered by `AVQueuePlayer` / `AVPlayerLooper`, `ImageIO` animated GIFs, static 8K images, and `WKWebView` URL / YouTube wallpapers
  - Real-time GPU `CoreImage` color grading (`Brightness`, `Contrast`, `Saturation`, `Hue`, `Sharpness`) and smooth crossfade transitions
  - Multi-display support (`Per-Display`, `Duplicate`, `Span` normalized crops)
  - Policy engine (fullscreen pause/unload, `pause_apps`, >=85% desktop occlusion pause, battery/Low Power mode, screen lock & sleep, `CoreAudio` per-process audio ducking, Light/Dark & scheduled Auto-Switch)
  - Menu Bar `NSStatusItem` + Live Telemetry HUD (`CPU · RAM · GPU · NET · SSD`), Dynamic Island / Notch overlay, Radial App Wheel, 54 Desktop Widgets, Standby Lock Screen, Carbon global hotkeys, and `LaunchAgent` autostart.
- **`macos/crates/litewall-macos-ui` (`LiteWallpaper`)**: Native macOS Studio app (`CoreGraphics` + `CoreText` Retina canvas inside a dark `NSWindow` with drag-and-drop import, `NSOpenPanel`, and `0 MB` UI RAM on window close).

## Build, Test & Package

```bash
cd macos

# Lint & test
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo test --offline --workspace

# Build signed LiteWallpaper.app bundle, drag-and-drop .dmg, & portable .tar.gz into macos/dist/
bash packaging/build-app.sh
```
