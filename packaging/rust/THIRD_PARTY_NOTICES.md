# Packaged dependencies

This private Rust build does not ship Microsoft Visual C++ runtime DLLs. The
Rust MSVC targets are linked with the static C runtime, and the package contains
only the two product executables, documentation, installation scripts and the
package metadata.

Windows, Media Foundation, Direct3D 11, Direct2D, DirectWrite, Windows Imaging
Component and DXGI are operating-system components, not bundled codecs. No
original video wallpapers or media samples are packaged. The UI screenshots
depict only the product interface with no wallpaper content.

Rust crates linked by the product are listed with their Cargo metadata licenses
in RUST_THIRD_PARTY_NOTICES.md. Those components retain their own terms.

The project's software license remains an owner decision. This notice does not
choose or change it.
