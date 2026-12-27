use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn git(args: &[&str], root: &PathBuf) -> String {
    Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest
        .ancestors()
        .nth(2)
        .map(|p| p.to_path_buf())
        .unwrap_or(manifest);
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=LITEWALL_VERSION");
    println!("cargo:rerun-if-env-changed=LITEWALL_COMMIT");
    println!("cargo:rerun-if-env-changed=LITEWALL_AUTHOR");
    println!("cargo:rerun-if-env-changed=LITEWALL_COPYRIGHT");
    println!("cargo:rerun-if-env-changed=LITEWALL_REPOSITORY");
    println!("cargo:rerun-if-env-changed=LITEWALL_SUPPORT");
    println!("cargo:rerun-if-env-changed=LITEWALL_UPDATE_URL");
    println!("cargo:rerun-if-changed=../../release/identity.json");
    let git_head = root.join(".git").join("HEAD");
    if git_head.is_file() {
        println!("cargo:rerun-if-changed={}", git_head.display());
        if let Ok(head_text) = fs::read_to_string(&git_head) {
            if let Some(rel_ref) = head_text.trim().strip_prefix("ref: ") {
                let ref_file = root.join(".git").join(rel_ref.trim());
                if ref_file.is_file() {
                    println!("cargo:rerun-if-changed={}", ref_file.display());
                }
            }
        }
    }

    let version = std::env::var("LITEWALL_VERSION")
        .or_else(|_| std::env::var("CARGO_PKG_VERSION"))
        .unwrap_or_else(|_| "3.0.0".into());
    let commit =
        std::env::var("LITEWALL_COMMIT").unwrap_or_else(|_| git(&["rev-parse", "HEAD"], &root));
    let mut author = String::from("Hasib (@HM-dev3)");
    let mut copyright = String::from("Copyright (c) 2026 Hasib (HM-dev3)");
    let mut repository = String::from("https://github.com/HM-dev3/lite-wallpaper");
    let mut support = String::from("https://github.com/HM-dev3/lite-wallpaper/issues");
    let mut update_url =
        String::from("https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/latest");
    if let Ok(text) = fs::read_to_string(root.join("release/identity.json")) {
        // Minimal extraction: the file is tiny, stable JSON written by the owner.
        if let Some(value) = json_string(&text, "author") {
            if !value.is_empty() {
                author = value;
            }
        }
        if let Some(value) = json_string(&text, "copyright") {
            if !value.is_empty() {
                copyright = value;
            }
        }
        if let Some(value) = json_string(&text, "repository") {
            repository = value;
        }
        if let Some(value) = json_string(&text, "support_url") {
            support = value;
        }
        if let Some(value) = json_string(&text, "update_url") {
            if !value.is_empty() {
                update_url = value;
            }
        }
    }
    if let Ok(value) = std::env::var("LITEWALL_AUTHOR") {
        author = value;
    }
    if let Ok(value) = std::env::var("LITEWALL_COPYRIGHT") {
        copyright = value;
    }
    if let Ok(value) = std::env::var("LITEWALL_REPOSITORY") {
        repository = value;
    }
    if let Ok(value) = std::env::var("LITEWALL_SUPPORT") {
        support = value;
    }
    if let Ok(value) = std::env::var("LITEWALL_UPDATE_URL") {
        update_url = value;
    }
    println!("cargo:rustc-env=LITEWALL_VERSION={version}");
    println!("cargo:rustc-env=LITEWALL_COMMIT={commit}");
    println!("cargo:rustc-env=LITEWALL_AUTHOR={author}");
    println!("cargo:rustc-env=LITEWALL_COPYRIGHT={copyright}");
    println!("cargo:rustc-env=LITEWALL_REPOSITORY={repository}");
    println!("cargo:rustc-env=LITEWALL_SUPPORT={support}");
    println!("cargo:rustc-env=LITEWALL_UPDATE_URL={update_url}");
    println!("cargo:rustc-env=LITEWALL_ROOT={}", root.display());
}

fn json_string(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = text.find(&needle)? + needle.len();
    let rest = &text[start..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = rest[1..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    None
}
