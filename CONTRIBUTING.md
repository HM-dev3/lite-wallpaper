# Contributing to Lite Wallpaper

Contributions, bug reports, and pull requests are welcome!

## Development Prerequisites (Windows x64)

- **Windows 10 / 11 (x64)** with hardware D3D11 & Media Foundation support
- **Rust toolchain** (`1.85+`, MSVC target — see [`rust-toolchain.toml`](rust-toolchain.toml))
- **Visual Studio Build Tools / Windows 11 SDK** (`windows-0.62.2` MSVC linking & resource compilation)
- **Windows Kits Resource Compiler / .NET Framework 4** (`csc.exe` for `SetupWizard.cs`)

## Verification Gate

Before submitting any pull request, ensure all workspace checks pass cleanly:

```powershell
# 1. Strict linter (zero warnings allowed)
cargo clippy --workspace --all-targets -- -D warnings

# 2. Full workspace unit & regression test suite
cargo test --workspace

# 3. Static-CRT Release build
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --release --workspace
```

When changing packaging, installer, or UI/runtime assets, also verify the end-to-end package & setup integrity gate:

```powershell
$head = (git rev-parse HEAD).Trim()
./tools/lite-wallpaper/package-rust.ps1 -BinaryDirectory target\release -Destination dist\dev\LiteWallpaper-2.1.0 -Version '2.1.0'
./tools/lite-wallpaper/build-setup.ps1 -PackageZip dist\dev\LiteWallpaper-2.1.0-windows-x64.zip -OutputExe dist\dev\LiteWallpaper-2.1.0-Setup.exe
./tools/lite-wallpaper/check-package.ps1 -PackageZip dist\dev\LiteWallpaper-2.1.0-windows-x64.zip -SetupExe dist\dev\LiteWallpaper-2.1.0-Setup.exe -ExpectCommit $head -ExpectVersion '2.1.0'
```

## Guidelines

- Keep `litewall-core` free of direct Win32/COM windowing state so policy, occlusion, and optimizer invariants remain unit-testable.
- Never commit build artifacts (`/target/`, `/dist/`), large media binaries, personal diagnostics, signing keys, or payment credentials.
- Preserve existing behavior contracts documented in [`FEATURES.md`](FEATURES.md) and [`KNOWN_LIMITATIONS.md`](KNOWN_LIMITATIONS.md).
