use std::path::PathBuf;
use std::process::Command;

fn valid_sha256_lower(val: &str) -> Option<String> {
    let t = val.trim();
    if t.is_empty() {
        return None;
    }
    if t.len() != 64 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        panic!("LITEWALL_LOCK_TAP_SHA256 must be empty or exactly 64 hex characters");
    }
    Some(t.to_ascii_lowercase())
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.ancestors().nth(2).unwrap().to_path_buf();
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "4.1.4".into());
    let mut parts = version
        .split('.')
        .map(|part| {
            part.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
        })
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<u16>().unwrap_or(0));
    let a = parts.next().unwrap_or(4);
    let b = parts.next().unwrap_or(1);
    let c = parts.next().unwrap_or(0);
    let csv = format!("{a},{b},{c},0");
    let commit = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(&root)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_default();
    let author = std::env::var("LITEWALL_AUTHOR").unwrap_or_else(|_| "Hasib (@HM-dev3)".into());
    let copyright = std::env::var("LITEWALL_COPYRIGHT")
        .unwrap_or_else(|_| "Copyright (c) 2026 Hasib (HM-dev3)".into());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc = out.join("version.rc");
    let text = format!(
        "#pragma code_page(65001)\r\n#include <windows.h>\r\n\
         1 VERSIONINFO\r\n\
         FILEVERSION {csv}\r\n\
         PRODUCTVERSION {csv}\r\n\
         FILEOS VOS_NT_WINDOWS32\r\n\
         FILETYPE VFT_APP\r\n\
         BEGIN\r\n\
          BLOCK \"StringFileInfo\"\r\n\
          BEGIN\r\n\
           BLOCK \"040904B0\"\r\n\
           BEGIN\r\n\
            VALUE \"FileDescription\", \"Lite Wallpaper Lock & Fast-Boot Service\\0\"\r\n\
            VALUE \"ProductName\", \"Lite Wallpaper\\0\"\r\n\
            VALUE \"ProductVersion\", \"{version}\\0\"\r\n\
            VALUE \"FileVersion\", \"{version}\\0\"\r\n\
            VALUE \"CompanyName\", \"{author}\\0\"\r\n\
            VALUE \"LegalCopyright\", \"{copyright}\\0\"\r\n\
            VALUE \"BuildCommit\", \"{commit}\\0\"\r\n\
            VALUE \"ReleaseChannel\", \"release\\0\"\r\n\
            VALUE \"InternalName\", \"LiteWallpaper.LockSvc\\0\"\r\n\
            VALUE \"OriginalFilename\", \"LiteWallpaper.LockSvc.exe\\0\"\r\n\
           END\r\n\
          END\r\n\
          BLOCK \"VarFileInfo\"\r\n\
          BEGIN\r\n\
           VALUE \"Translation\", 0x409, 1200\r\n\
          END\r\n\
         END\r\n"
    );
    std::fs::write(&rc, text).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=LITEWALL_AUTHOR");
    println!("cargo:rerun-if-env-changed=LITEWALL_COPYRIGHT");
    println!("cargo:rerun-if-env-changed=LITEWALL_LOCK_TAP_SHA256");
    if let Ok(raw) = std::env::var("LITEWALL_LOCK_TAP_SHA256") {
        if let Some(hex) = valid_sha256_lower(&raw) {
            println!("cargo:rustc-env=LITEWALL_LOCK_TAP_SHA256={hex}");
        }
    }
    embed_resource::compile(&rc, embed_resource::NONE);
}
