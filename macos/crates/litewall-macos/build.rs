use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_tool(env_var: &str, clt_path: &str, fallback: &str) -> String {
    if let Ok(val) = env::var(env_var) {
        if !val.trim().is_empty() {
            return val;
        }
    }
    if Path::new(clt_path).is_file() {
        return clt_path.to_string();
    }
    fallback.to_string()
}

fn find_sdk() -> Option<String> {
    if let Ok(sdk) = env::var("SDKROOT") {
        if !sdk.trim().is_empty() && Path::new(&sdk).exists() {
            return Some(sdk);
        }
    }
    let clt_sdk = "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk";
    if Path::new(clt_sdk).exists() {
        return Some(clt_sdk.to_string());
    }
    Command::new("xcrun")
        .args(["--show-sdk-path"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let native_dir = manifest_dir.join("native");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    let sources = [
        "lw_macos_sys.m",
        "lw_macos_media.m",
        "lw_macos_engine.m",
    ];

    println!("cargo:rerun-if-changed=build.rs");
    println!(
        "cargo:rerun-if-changed={}",
        native_dir.join("lw_macos_bridge.h").display()
    );
    for src in &sources {
        println!("cargo:rerun-if-changed={}", native_dir.join(src).display());
    }

    let clang = find_tool(
        "CC",
        "/Library/Developer/CommandLineTools/usr/bin/clang",
        "clang",
    );
    let ar = find_tool("AR", "/Library/Developer/CommandLineTools/usr/bin/ar", "ar");
    let sdk = find_sdk();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "aarch64".into());
    let clang_arch = if arch == "aarch64" { "arm64" } else { &arch };

    let mut objects = Vec::with_capacity(sources.len());
    for src in &sources {
        let src_path = native_dir.join(src);
        let obj_path = out_dir.join(format!("{src}.o"));
        let mut cmd = Command::new(&clang);
        cmd.args([
            "-c",
            "-arch",
            clang_arch,
            "-mmacosx-version-min=13.0",
            "-fobjc-arc",
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-parameter",
            "-I",
            &native_dir.to_string_lossy(),
        ]);
        if let Some(sdk_path) = &sdk {
            cmd.args(["-isysroot", sdk_path]);
        }
        cmd.arg(&src_path).arg("-o").arg(&obj_path);
        let output = cmd
            .output()
            .unwrap_or_else(|e| panic!("Failed to invoke {clang}: {e}"));
        if !output.status.success() {
            panic!(
                "Objective-C compile failed for {src}:\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        objects.push(obj_path);
    }

    let lib_path = out_dir.join("liblw_macos_native.a");
    if lib_path.exists() {
        let _ = std::fs::remove_file(&lib_path);
    }
    let mut ar_cmd = Command::new(&ar);
    ar_cmd.arg("crus").arg(&lib_path);
    for obj in &objects {
        ar_cmd.arg(obj);
    }
    let ar_out = ar_cmd
        .output()
        .unwrap_or_else(|e| panic!("Failed to invoke {ar}: {e}"));
    if !ar_out.status.success() {
        panic!(
            "ar failed:\n{}",
            String::from_utf8_lossy(&ar_out.stderr)
        );
    }

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=lw_macos_native");

    for fw in [
        "AppKit",
        "Foundation",
        "CoreGraphics",
        "CoreText",
        "QuartzCore",
        "CoreImage",
        "AVFoundation",
        "CoreMedia",
        "CoreVideo",
        "ImageIO",
        "CoreAudio",
        "IOKit",
        "Carbon",
        "UniformTypeIdentifiers",
    ] {
        println!("cargo:rustc-link-lib=framework={fw}");
    }
}
