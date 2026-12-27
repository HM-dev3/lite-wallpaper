fn emit_pinned_hash(env_name: &str) {
    println!("cargo:rerun-if-env-changed={env_name}");
    if let Ok(raw) = std::env::var(env_name) {
        let t = raw.trim();
        if t.is_empty() {
            return;
        }
        if t.len() != 64 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
            panic!("{env_name} must be empty or exactly 64 hex characters");
        }
        println!("cargo:rustc-env={env_name}={}", t.to_ascii_lowercase());
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    emit_pinned_hash("LITEWALL_LOCK_SVC_SHA256");
    emit_pinned_hash("LITEWALL_LOCK_TAP_SHA256");
}
