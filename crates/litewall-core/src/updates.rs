use crate::build::safe_link;
use crate::json::Json;

pub const CHECK_INTERVAL_SECS: u64 = 6 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub notes: String,
    pub details: Vec<String>,
    pub installer_url: String,
    pub installer_name: String,
    pub installer_sha256: String,
    pub checksums_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateState {
    pub last_checked_unix: u64,
    pub last_notified_version: String,
    pub available: Option<UpdateInfo>,
}

/// Parse `major.minor[.patch]` strictly (no pre-release or build metadata suffixes).
pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let trimmed = raw.trim();
    let body = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    if body.is_empty() {
        return None;
    }
    let mut parts = body.split('.');
    let major_s = parts.next()?;
    let minor_s = parts.next()?;
    let patch_s = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let parse_num = |s: &str| -> Option<u32> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<u32>().ok()
    };
    let major = parse_num(major_s)?;
    let minor = parse_num(minor_s)?;
    let patch = match patch_s {
        Some(s) => parse_num(s)?,
        None => 0,
    };
    Some((major, minor, patch))
}

pub fn normalize_version(raw: &str) -> Option<String> {
    let (maj, min, pat) = parse_semver(raw)?;
    Some(format!("{maj}.{min}.{pat}"))
}

pub fn short_version(raw: &str) -> String {
    match parse_semver(raw) {
        Some((maj, min, 0)) => format!("{maj}.{min}"),
        Some((maj, min, pat)) => format!("{maj}.{min}.{pat}"),
        None => raw
            .trim()
            .trim_start_matches(['v', 'V'])
            .to_string(),
    }
}

pub fn is_newer(current: &str, remote: &str) -> bool {
    matches!(
        (parse_semver(remote), parse_semver(current)),
        (Some(r), Some(c)) if r > c
    )
}

fn strip_inline_markdown(raw: &str) -> String {
    let clean_raw = raw.trim_start_matches('\u{feff}');
    // Replace `[label](url)` markdown links with `label`.
    let mut unlinked = String::with_capacity(clean_raw.len());
    let mut rest = clean_raw;
    while let Some(open) = rest.find('[') {
        unlinked.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(mid) = after_open.find("](") {
            let label = &after_open[..mid];
            let after_mid = &after_open[mid + 2..];
            if let Some(close) = after_mid.find(')') {
                let target = after_mid[..close].trim();
                if !label.is_empty()
                    && (target.starts_with("http://")
                        || target.starts_with("https://")
                        || target.starts_with('#')
                        || target.ends_with(".md"))
                {
                    unlinked.push_str(label);
                    rest = &after_mid[close + 1..];
                    continue;
                }
            }
        }
        unlinked.push('[');
        rest = after_open;
    }
    unlinked.push_str(rest);

    let mut collapsed = String::with_capacity(unlinked.len());
    let mut last_space = true;
    for ch in unlinked.chars() {
        if ch.is_control() || matches!(ch, '*' | '`') {
            if ch == '`' || ch == '*' {
                continue;
            }
            if !last_space {
                collapsed.push(' ');
                last_space = true;
            }
            continue;
        }
        if ch.is_whitespace() {
            if !last_space {
                collapsed.push(' ');
                last_space = true;
            }
        } else {
            collapsed.push(ch);
            last_space = false;
        }
    }
    collapsed.trim().to_string()
}

fn truncate_clean(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(3);
    let mut prefix: String = chars[..keep].iter().collect();
    if let Some(space) = prefix.rfind(' ') {
        if space >= keep / 2 {
            prefix.truncate(space);
        }
    }
    format!("{}...", prefix.trim_end_matches([' ', '.', ',', ';', ':']))
}

fn is_version_only_heading(cleaned: &str) -> bool {
    let lower = cleaned.trim().to_ascii_lowercase();
    let rest = lower
        .strip_prefix("lite wallpaper")
        .unwrap_or(lower.as_str())
        .trim_start_matches([' ', '-', '—', ':', 'v']);
    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '.')
}

fn clean_notes(raw: &str) -> String {
    let clean_raw = raw.trim_start_matches('\u{feff}');
    let mut candidates = clean_raw.lines().filter_map(|line| {
        let stripped = line
            .trim()
            .trim_start_matches(['#', '*', '-', '>', ' '])
            .trim();
        let cleaned = strip_inline_markdown(stripped);
        if cleaned.is_empty()
            || cleaned.starts_with('|')
            || cleaned.chars().all(|c| c == '-' || c == '—' || c == '=')
        {
            None
        } else {
            Some(cleaned)
        }
    });
    let first = candidates.next().unwrap_or_default();
    let chosen = if is_version_only_heading(&first) {
        candidates.next().unwrap_or(first)
    } else {
        first
    };
    truncate_clean(&chosen, 150)
}

pub fn extract_highlights(raw: &str) -> Vec<String> {
    let clean_raw = raw.trim_start_matches('\u{feff}');
    let headline = clean_notes(clean_raw);
    let mut in_code = false;
    let mut out = Vec::new();
    for line in clean_raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code || trimmed.is_empty() || trimmed.starts_with('|') || trimmed.starts_with('>') {
            continue;
        }
        let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
            .or_else(|| trimmed.strip_prefix("• "))
        else {
            continue;
        };
        let lower = rest.to_ascii_lowercase();
        if lower.contains(".exe")
            || lower.contains(".zip")
            || lower.contains(".deb")
            || lower.contains(".tar.gz")
            || lower.contains(".appimage")
            || lower.contains("sha256sums")
        {
            continue;
        }
        let cleaned = strip_inline_markdown(rest);
        if cleaned.len() < 8
            || cleaned.eq_ignore_ascii_case(&headline)
            || out
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&cleaned))
        {
            continue;
        }
        out.push(truncate_clean(&cleaned, 110));
        if out.len() >= 6 {
            break;
        }
    }
    out
}

/// Rewrites raw GitHub API release URLs (`https://api.github.com/repos/<owner>/<repo>/...`)
/// into the human-readable GitHub Releases webpage URL.
pub fn sanitize_release_url(raw: &str, version: &str) -> String {
    let trimmed = raw.trim();
    const API_PREFIX: &str = "https://api.github.com/repos/";
    if trimmed.len() >= API_PREFIX.len()
        && trimmed[..API_PREFIX.len()].eq_ignore_ascii_case(API_PREFIX)
    {
        let rest = &trimmed[API_PREFIX.len()..];
        let mut segments = rest.split('/').filter(|s| !s.is_empty());
        if let (Some(owner), Some(repo)) = (segments.next(), segments.next()) {
            let valid_seg = |s: &str| {
                !s.is_empty()
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            };
            if valid_seg(owner) && valid_seg(repo) {
                if let Some(norm) = normalize_version(version) {
                    return format!("https://github.com/{owner}/{repo}/releases/tag/v{norm}");
                }
                return format!("https://github.com/{owner}/{repo}/releases/latest");
            }
        }
    }
    trimmed.to_string()
}

/// Final guard for every link an update notification, tray click or Studio button opens.
///
/// Only pages of this project's own GitHub Releases are ever returned
/// (`<repo>/releases`, `<repo>/releases/latest`, `<repo>/releases/tag/<tag>`). Raw API
/// JSON endpoints, other hosts or other repositories fall back to the release page of
/// `version` (or `releases/latest` when the version is unknown), so a click can never
/// land on JSON or anywhere except the official GitHub Releases page.
pub fn release_page_url(raw: &str, version: &str) -> String {
    let repo = crate::build::REPOSITORY.trim_end_matches('/');
    let fallback = match normalize_version(version) {
        Some(v) => format!("{repo}/releases/tag/v{v}"),
        None => format!("{repo}/releases/latest"),
    };
    let cleaned = sanitize_release_url(raw, version);
    if !safe_link(&cleaned) || cleaned.contains(['?', '#']) {
        return fallback;
    }
    let trimmed = cleaned.trim_end_matches('/');
    let releases = format!("{repo}/releases");
    let Some(rest) = trimmed.get(..releases.len()) else {
        return fallback;
    };
    if !rest.eq_ignore_ascii_case(&releases) {
        return fallback;
    }
    match &trimmed[releases.len()..] {
        "" | "/latest" => cleaned,
        tail => match tail.strip_prefix("/tag/") {
            Some(tag) if !tag.is_empty() && !tag.contains('/') => cleaned,
            _ => fallback,
        },
    }
}

/// Validates that a direct release asset URL belongs strictly to this repository's
/// official GitHub Releases downloads (`<repo>/releases/download/<tag>/<filename>`).
pub fn release_download_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if !safe_link(trimmed) || trimmed.contains(['?', '#']) {
        return None;
    }
    let repo = crate::build::REPOSITORY.trim_end_matches('/');
    let prefix = format!("{repo}/releases/download/");
    let head = trimmed.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(&prefix) {
        return None;
    }
    let rest = &trimmed[prefix.len()..];
    let (tag, filename) = rest.split_once('/')?;
    if tag.is_empty()
        || filename.is_empty()
        || filename.contains('/')
        || filename.contains("..")
        || tag.contains("..")
        || !tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        || !filename
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return None;
    }
    Some(trimmed.to_string())
}

pub fn is_valid_sha256_hex(raw: &str) -> bool {
    let t = raw.trim();
    t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit())
}

fn normalize_asset_sha256(raw: &str) -> String {
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))
        .unwrap_or(trimmed);
    if is_valid_sha256_hex(hex) {
        hex.to_ascii_lowercase()
    } else {
        String::new()
    }
}

/// Selects the official installer asset matching `(os, arch)` plus `SHA256SUMS.txt`.
/// Returns `(installer_url, installer_name, installer_sha256, checksums_url)`.
/// Unsupported devices return empty `installer_url` so the UI directs users to Releases.
pub fn select_platform_installer_asset(
    doc: &Json,
    os: &str,
    arch: &str,
) -> (String, String, String, String) {
    let Some(assets) = doc.get("assets").and_then(Json::as_array) else {
        return (String::new(), String::new(), String::new(), String::new());
    };
    let mut checksums_url = String::new();
    let mut chosen: Option<(String, String, String)> = None;

    for asset in assets {
        let Some(name) = asset.str_field("name").map(str::trim) else {
            continue;
        };
        let Some(raw_url) = asset.str_field("browser_download_url") else {
            continue;
        };
        let Some(url) = release_download_url(raw_url) else {
            continue;
        };
        if name.eq_ignore_ascii_case("SHA256SUMS.txt") {
            checksums_url = url;
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let matches_platform = match (os, arch) {
            ("windows", "x86_64") => lower.ends_with("-setup.exe"),
            _ => false,
        };
        if matches_platform && chosen.is_none() {
            let digest = asset
                .str_field("digest")
                .map(normalize_asset_sha256)
                .unwrap_or_default();
            chosen = Some((url, name.to_string(), digest));
        }
    }

    match chosen {
        Some((url, name, digest)) => (url, name, digest, checksums_url),
        None => (String::new(), String::new(), String::new(), checksums_url),
    }
}

/// Extracts the 64-hex SHA-256 digest matching `filename` from `SHA256SUMS.txt`.
pub fn parse_sha256sums_entry(text: &str, filename: &str) -> Option<String> {
    let target = filename.trim();
    if target.is_empty() {
        return None;
    }
    for line in text.lines() {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name.eq_ignore_ascii_case(target) && is_valid_sha256_hex(hash) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Compact pure-Rust FIPS 180-4 SHA-256 streaming hasher (zero external DLL imports).
pub struct Sha256Hasher {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bytes: u64,
}

impl Default for Sha256Hasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256Hasher {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bytes: 0,
        }
    }

    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(Self::K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let need = 64 - self.buf_len;
            let take = data.len().min(need);
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                Self::compress(&mut self.state, &self.buf);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            Self::compress(&mut self.state, &block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finish_hex(mut self) -> String {
        let bit_len = self.total_bytes.wrapping_mul(8);
        self.update(&[0x80]);
        if self.buf_len > 56 {
            let zeros = [0u8; 64];
            let pad = 64 - self.buf_len;
            self.update(&zeros[..pad]);
        }
        let zeros = [0u8; 64];
        let pad = 56 - self.buf_len;
        if pad > 0 {
            self.update(&zeros[..pad]);
        }
        let len_bytes = bit_len.to_be_bytes();
        self.buf[56..64].copy_from_slice(&len_bytes);
        Self::compress(&mut self.state, &self.buf);

        let mut out = String::with_capacity(64);
        for word in self.state {
            for b in word.to_be_bytes() {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 0x0f) as usize] as char);
            }
        }
        out
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256Hasher::new();
    h.update(bytes);
    h.finish_hex()
}

/// Supports both raw GitHub Releases API JSON (`tag_name`, `html_url`, `body`)
/// and the compact Cloudflare Worker JSON (`version`, `url`, `notes`).
/// Always prefers `html_url` over `url` because GitHub API responses use `url`
/// for the raw JSON endpoint rather than the human webpage.
pub fn parse_release_manifest(body: &str) -> Option<UpdateInfo> {
    let doc = Json::parse(body).ok()?;
    if !doc.is_object() {
        return None;
    }
    if doc.bool_field("draft") == Some(true) || doc.bool_field("prerelease") == Some(true) {
        return None;
    }
    let version_raw = doc
        .str_field("version")
        .or_else(|| doc.str_field("tag_name"))?;
    let version = normalize_version(version_raw)?;
    let raw_url = doc
        .str_field("html_url")
        .or_else(|| doc.str_field("url"))?;
    if !safe_link(raw_url.trim()) {
        return None;
    }
    let url = release_page_url(raw_url, &version);
    if !safe_link(&url) {
        return None;
    }
    let notes_raw = doc
        .str_field("notes")
        .or_else(|| doc.str_field("body"))
        .unwrap_or("");
    let notes = clean_notes(notes_raw);
    let details = extract_highlights(notes_raw);
    let (installer_url, installer_name, installer_sha256, checksums_url) =
        select_platform_installer_asset(&doc, std::env::consts::OS, std::env::consts::ARCH);
    Some(UpdateInfo {
        version,
        url,
        notes,
        details,
        installer_url,
        installer_name,
        installer_sha256,
        checksums_url,
    })
}

pub fn should_check(state: &UpdateState, now_unix: u64, forced: bool) -> bool {
    if forced {
        return true;
    }
    now_unix.saturating_sub(state.last_checked_unix) >= CHECK_INTERVAL_SECS
}

/// Returns `true` when the welcome / creator screen should be displayed:
/// once on every fresh install (`last_seen_version` empty/invalid) and once right
/// after updating to a new version.
pub fn should_show_welcome_screen(last_seen_version: &str, current_version: &str) -> bool {
    let Some(cur) = normalize_version(current_version) else {
        return false;
    };
    match normalize_version(last_seen_version) {
        Some(seen) => seen != cur,
        None => true,
    }
}

/// Returns `true` when the welcome / creator screen should be displayed for the
/// running `(current_version, current_commit)` build: on fresh install or on any
/// version change (never re-shown for same-version rebuilds/commit changes).
pub fn should_show_welcome_screen_for_build(
    last_seen_version: &str,
    _last_seen_commit: &str,
    current_version: &str,
    _current_commit: &str,
) -> bool {
    should_show_welcome_screen(last_seen_version, current_version)
}

impl UpdateState {
    pub fn to_json(&self) -> Json {
        let mut root = Json::object();
        root.set("last_checked_unix", self.last_checked_unix as f64)
            .set("last_notified_version", self.last_notified_version.as_str());
        if let Some(info) = &self.available {
            let mut av = Json::object();
            av.set("version", info.version.as_str())
                .set("url", info.url.as_str())
                .set("notes", info.notes.as_str());
            if !info.details.is_empty() {
                let mut arr = Json::array();
                for item in info.details.iter().take(6) {
                    arr.push(Json::from(item.as_str()));
                }
                av.set("details", arr);
            }
            if !info.installer_url.is_empty() {
                av.set("installer_url", info.installer_url.as_str());
            }
            if !info.installer_name.is_empty() {
                av.set("installer_name", info.installer_name.as_str());
            }
            if !info.installer_sha256.is_empty() {
                av.set("installer_sha256", info.installer_sha256.as_str());
            }
            if !info.checksums_url.is_empty() {
                av.set("checksums_url", info.checksums_url.as_str());
            }
            root.set("available", av);
        } else {
            root.set("available", Json::Null);
        }
        root
    }

    pub fn from_json(doc: &Json) -> Self {
        let last_checked_unix = doc
            .num_field("last_checked_unix")
            .filter(|v| *v >= 0.0 && v.is_finite())
            .map(|v| v as u64)
            .unwrap_or(0);
        let last_notified_version = doc
            .str_field("last_notified_version")
            .unwrap_or("")
            .trim()
            .to_string();
        let available = doc.get("available").and_then(|node| {
            let version = normalize_version(node.str_field("version")?)?;
            let url = release_page_url(node.str_field("url")?, &version);
            if !safe_link(&url) {
                return None;
            }
            let notes = node.str_field("notes").unwrap_or("").trim().to_string();
            let details = node
                .get("details")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
                        .map(str::to_string)
                        .take(6)
                        .collect()
                })
                .unwrap_or_default();
            let installer_url = node
                .str_field("installer_url")
                .and_then(release_download_url)
                .unwrap_or_default();
            let installer_name = if installer_url.is_empty() {
                String::new()
            } else {
                node.str_field("installer_name")
                    .map(str::trim)
                    .filter(|s| {
                        !s.is_empty()
                            && !s.contains(['/', '\\'])
                            && !s.contains("..")
                    })
                    .unwrap_or("")
                    .to_string()
            };
            let installer_sha256 = node
                .str_field("installer_sha256")
                .map(normalize_asset_sha256)
                .unwrap_or_default();
            let checksums_url = node
                .str_field("checksums_url")
                .and_then(release_download_url)
                .unwrap_or_default();
            Some(UpdateInfo {
                version,
                url,
                notes,
                details,
                installer_url,
                installer_name,
                installer_sha256,
                checksums_url,
            })
        });
        Self {
            last_checked_unix,
            last_notified_version,
            available,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_ordering() {
        assert_eq!(parse_semver("2.1.0"), Some((2, 1, 0)));
        assert_eq!(parse_semver("v2.10.3"), Some((2, 10, 3)));
        assert_eq!(parse_semver("V2.2"), Some((2, 2, 0)));
        assert_eq!(parse_semver("2.2.0-rc1"), None);
        assert_eq!(parse_semver("invalid"), None);
        assert_eq!(short_version("2.1.0"), "2.1");
        assert_eq!(short_version("v2.2.0"), "2.2");
        assert_eq!(short_version("2.2.1"), "2.2.1");

        assert!(is_newer("2.1.0", "2.2.0"));
        assert!(is_newer("2.1.0", "v2.1.1"));
        assert!(is_newer("2.1.0", "2.10.0"));
        assert!(!is_newer("2.1.0", "2.1.0"));
        assert!(!is_newer("2.1.0", "2.0.9"));
        assert!(!is_newer("2.1.0", "2.2.0-beta.1"));
    }

    #[test]
    fn cloudflare_and_github_manifests_parse_safely() {
        let cf = r####"{"version":"2.2.0","url":"https://github.com/HM-dev3/lite-wallpaper/releases/latest","notes":"### Performance update\nFaster shader load"}"####;
        let info = parse_release_manifest(cf).expect("cf manifest");
        assert_eq!(info.version, "2.2.0");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/latest"
        );
        assert_eq!(info.notes, "Performance update");

        let gh = r#"{"tag_name":"v3.0.0","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/489976076","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.0","body":"\uFEFF## Lite Wallpaper 3.0.0\nAdaptive CPU Engine, Glass Taskbar, 31 Widgets & Smooth Crossfade!\n\n### Highlights\n- **Adaptive Engine:** Auto-scales GPU/CPU budget on older laptops.\n- **Smooth Crossfade:** Hardware transition between wallpapers (#9).\n- `LiteWallpaper-3.0.0-Setup.exe` — Windows installer\n- See [CHANGELOG.md](https://github.com/HM-dev3/lite-wallpaper/blob/main/CHANGELOG.md) for more.","draft":false,"prerelease":false}"#;
        let info_gh = parse_release_manifest(gh).expect("gh manifest");
        assert_eq!(info_gh.version, "3.0.0");
        assert_eq!(
            info_gh.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.0"
        );
        assert_eq!(
            info_gh.notes,
            "Adaptive CPU Engine, Glass Taskbar, 31 Widgets & Smooth Crossfade!"
        );
        assert_eq!(info_gh.details.len(), 3);
        assert_eq!(
            info_gh.details[0],
            "Adaptive Engine: Auto-scales GPU/CPU budget on older laptops."
        );
        assert_eq!(
            info_gh.details[2],
            "See CHANGELOG.md for more."
        );

        let unsafe_url = r#"{"version":"2.9.0","url":"http://127.0.0.1/evil.exe"}"#;
        assert!(parse_release_manifest(unsafe_url).is_none());

        let draft = r#"{"tag_name":"v2.9.0","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases","draft":true}"#;
        assert!(parse_release_manifest(draft).is_none());
    }

    #[test]
    fn update_state_json_round_trip() {
        let state = UpdateState {
            last_checked_unix: 1_796_750_000,
            last_notified_version: "2.2.0".into(),
            available: Some(UpdateInfo {
                version: "2.2.0".into(),
                url: "https://github.com/HM-dev3/lite-wallpaper/releases/latest".into(),
                notes: "New release".into(),
                details: vec![
                    "Smooth crossfade transitions".into(),
                    "Adaptive efficiency engine".into(),
                ],
                installer_url: "https://github.com/HM-dev3/lite-wallpaper/releases/download/v2.2.0/LiteWallpaper-2.2.0-Setup.exe".into(),
                installer_name: "LiteWallpaper-2.2.0-Setup.exe".into(),
                installer_sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".into(),
                checksums_url: "https://github.com/HM-dev3/lite-wallpaper/releases/download/v2.2.0/SHA256SUMS.txt".into(),
            }),
        };
        let dumped = state.to_json().dump();
        let parsed = UpdateState::from_json(&Json::parse(&dumped).unwrap());
        assert_eq!(parsed, state);
        assert!(!should_check(&parsed, 1_796_750_100, false));
        assert!(should_check(&parsed, 1_796_750_100 + CHECK_INTERVAL_SECS, false));
        assert!(should_check(&parsed, 1_796_750_100, true));
    }

    #[test]
    fn v301_release_notes_parse_cleanly_for_v300_and_v210_clients() {
        let manifest = r###"{"tag_name":"v3.0.1","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.1","body":"## Bug-Fix Update: Start Menu & Phone Link Clipping, Multi-Monitor HUD & Stability\n\n### Fixes in 3.0.1\n- Start Menu & Phone Link (#17): Fixed left/right/bottom clipping across DPIs and companion panels.\n- Multi-Monitor HUD (#17): Live taskbar bounds prevent overlapping Start, Search, and Widgets.\n- Smart App Control (#17): Clean policy-block fallback, tray notice, and unblocked installs.\n- Single-Instance Activation: Reliable Studio window focus when runtime is already running.\n- Recent Fixes (#10-#12): RustyFiles compatibility, radial wheel auto-hide, and portrait displays.\n\n### Downloads\n| File | Platform / Purpose |\n| --- | --- |\n| `LiteWallpaper-3.0.1-Setup.exe` | Windows x64 installer |","draft":false,"prerelease":false}"###;
        let info = parse_release_manifest(manifest).expect("v3.0.1 manifest");
        assert_eq!(info.version, "3.0.1");
        assert!(is_newer("3.0.0", &info.version));
        assert!(is_newer("2.1.0", &info.version));
        assert_eq!(
            info.notes,
            "Bug-Fix Update: Start Menu & Phone Link Clipping, Multi-Monitor HUD & Stability"
        );
        assert!(info.notes.chars().count() <= 117);
        assert!(!info.notes.contains("..."));
        assert!(!info.notes.contains('#'));
        assert!(!info.notes.contains('*'));
        assert!(!info.notes.contains('`'));
        assert_eq!(info.details.len(), 5);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
    }

    #[test]
    fn v302_release_notes_parse_cleanly_for_v301_v300_and_v210_clients() {
        let manifest = r###"{"tag_name":"v3.0.2","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.2","body":"## Bug-Fix Update: Live Video Playback & Windows 10 Taskbar Fixes\n\n### Fixes in 3.0.2\n- Fixed live video & image startup when static wallpaper fails (#16).\n- Fixed black Windows 10 taskbar; all glass styles now work (#19).\n- Stored posters locally in AppData to avoid OneDrive & Spotlight blocks.\n- Clarified Windows 11 requirement on Start Menu controls in Studio (#19).\n- Includes all 3.0.1 fixes (Start Menu clipping, HUD overlap, stability).\n\n### Downloads\n| File | Platform / Purpose |\n| --- | --- |\n| `LiteWallpaper-3.0.2-Setup.exe` | Windows x64 installer |","draft":false,"prerelease":false}"###;
        let info = parse_release_manifest(manifest).expect("v3.0.2 manifest");
        assert_eq!(info.version, "3.0.2");
        assert!(is_newer("3.0.1", &info.version));
        assert!(is_newer("3.0.0", &info.version));
        assert!(is_newer("2.1.0", &info.version));
        assert_eq!(
            info.notes,
            "Bug-Fix Update: Live Video Playback & Windows 10 Taskbar Fixes"
        );
        assert!(info.notes.chars().count() <= 117);
        assert!(!info.notes.contains("..."));
        assert!(!info.notes.contains('#'));
        assert!(!info.notes.contains('*'));
        assert!(!info.notes.contains('`'));
        assert_eq!(info.details.len(), 5);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
    }

    #[test]
    fn github_api_url_never_overrides_html_url_and_cached_api_url_self_heals() {
        let gh_both = r###"{"tag_name":"v3.0.3","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/489976076","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.3","body":"## Bug-Fix Update\n- Fixed update URL.","draft":false,"prerelease":false}"###;
        let info = parse_release_manifest(gh_both).expect("gh manifest with both urls");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.3"
        );

        let gh_api_only = r###"{"tag_name":"v3.0.3","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/489976076","body":"## Bug-Fix Update\n- Fixed update URL.","draft":false,"prerelease":false}"###;
        let info_api = parse_release_manifest(gh_api_only).expect("api-only manifest");
        assert_eq!(
            info_api.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.3"
        );

        let cached = Json::parse(r#"{"available":{"version":"3.0.2","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/489976076","notes":"Update"},"last_checked_unix":1,"last_notified_version":"3.0.0"}"#).unwrap();
        let healed = UpdateState::from_json(&cached);
        assert_eq!(
            healed.available.expect("healed available").url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.2"
        );

        assert_eq!(
            sanitize_release_url(
                "https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/489976076",
                ""
            ),
            "https://github.com/HM-dev3/lite-wallpaper/releases/latest"
        );
    }

    #[test]
    fn release_page_url_only_ever_returns_official_release_pages() {
        let repo = crate::build::REPOSITORY.trim_end_matches('/');
        let tag = format!("{repo}/releases/tag/v3.0.4");
        // Official pages pass through untouched.
        assert_eq!(release_page_url(&tag, "3.0.4"), tag);
        assert_eq!(
            release_page_url(&format!("{repo}/releases/latest"), "3.0.4"),
            format!("{repo}/releases/latest")
        );
        assert_eq!(
            release_page_url(&format!("{repo}/releases"), "3.0.4"),
            format!("{repo}/releases")
        );
        // Raw API JSON, other hosts, other repos, assets, queries and bad input all
        // collapse to the release page for the announced version.
        for bad in [
            "https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/490237826",
            "https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/latest",
            "https://example.com/releases/tag/v3.0.4",
            "https://github.com/someone/else/releases/tag/v3.0.4",
            "https://github.com/HM-dev3/lite-wallpaper",
            "https://github.com/HM-dev3/lite-wallpaper/issues/1",
            "https://github.com/HM-dev3/lite-wallpaper/releases/download/v3.0.4/x.exe",
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.4?x=1",
            "http://github.com/HM-dev3/lite-wallpaper/releases/latest",
            "",
            "not a url",
        ] {
            assert_eq!(release_page_url(bad, "3.0.4"), tag, "{bad}");
        }
        assert_eq!(
            release_page_url("https://api.github.com/repos/a/b/releases/1", ""),
            format!("{repo}/releases/latest")
        );
    }

    #[test]
    fn parsed_and_cached_update_urls_are_always_release_pages() {
        let repo = crate::build::REPOSITORY.trim_end_matches('/');
        let manifest = r###"{"tag_name":"v3.0.4","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/1","html_url":"https://evil.example/x","body":"## Fix\n- Fixed things."}"###;
        let info = parse_release_manifest(manifest).expect("manifest");
        assert_eq!(info.url, format!("{repo}/releases/tag/v3.0.4"));
        let cached = Json::parse(r#"{"available":{"version":"3.0.4","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/9","notes":"n"}}"#).unwrap();
        assert_eq!(
            UpdateState::from_json(&cached).available.unwrap().url,
            format!("{repo}/releases/tag/v3.0.4")
        );
    }

    #[test]
    fn v303_release_notes_parse_cleanly_for_v302_v301_v300_and_v210_clients() {
        let manifest = r###"{"tag_name":"v3.0.3","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/999999","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.3","body":"## Bug-Fix Update: Update Link Fix, Live Video & Windows 10 Taskbar\n\n### Fixes in 3.0.3\n- Fixed Update button opening raw GitHub API JSON instead of release page.\n- Auto-heals cached update links so tray and Studio open GitHub Releases.\n- Includes all 3.0.2 fixes: live video startup (#16) and Win10 taskbar (#19).\n- Includes all 3.0.1 fixes: Start Menu clipping, HUD overlap, and stability.\n\n### Downloads\n| File | Platform / Purpose |\n| --- | --- |\n| `LiteWallpaper-3.0.3-Setup.exe` | Windows x64 installer |","draft":false,"prerelease":false}"###;
        let info = parse_release_manifest(manifest).expect("v3.0.3 manifest");
        assert_eq!(info.version, "3.0.3");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.3"
        );
        assert!(is_newer("3.0.2", &info.version));
        assert!(is_newer("3.0.1", &info.version));
        assert!(is_newer("3.0.0", &info.version));
        assert!(is_newer("2.1.0", &info.version));
        assert_eq!(
            info.notes,
            "Bug-Fix Update: Update Link Fix, Live Video & Windows 10 Taskbar"
        );
        assert!(info.notes.chars().count() <= 117);
        assert!(!info.notes.contains("..."));
        assert!(!info.notes.contains('#'));
        assert!(!info.notes.contains('*'));
        assert!(!info.notes.contains('`'));
        assert_eq!(info.details.len(), 4);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
    }

    #[test]
    fn welcome_screen_shows_on_fresh_install_and_every_version_update() {
        assert!(should_show_welcome_screen("", "3.0.4"));
        assert!(should_show_welcome_screen("3.0.3", "3.0.4"));
        assert!(!should_show_welcome_screen("3.0.4", "3.0.4"));
        assert!(!should_show_welcome_screen("v3.0.4", "3.0.4"));
        assert!(should_show_welcome_screen("3.0.4", "3.0.5"));
        assert!(!should_show_welcome_screen("3.0.4", "not-a-version"));
    }

    #[test]
    fn welcome_screen_for_build_only_triggers_on_version_change() {
        assert!(should_show_welcome_screen_for_build("", "", "3.0.4", "cd1d1f3"));
        assert!(should_show_welcome_screen_for_build(
            "3.0.3", "aaa1111", "3.0.4", "bbb2222"
        ));
        assert!(!should_show_welcome_screen_for_build(
            "3.0.4", "", "3.0.4", "cd1d1f3"
        ));
        assert!(!should_show_welcome_screen_for_build(
            "3.0.4", "dce747d", "3.0.4", "cd1d1f3"
        ));
        assert!(!should_show_welcome_screen_for_build(
            "3.0.4", "CD1D1F3", "3.0.4", "cd1d1f3"
        ));
        assert!(!should_show_welcome_screen_for_build(
            "3.0.4", "dce747d", "not-a-version", "cd1d1f3"
        ));
    }

    #[test]
    fn v304_release_notes_parse_cleanly_for_older_clients() {
        let manifest = r###"{"tag_name":"v3.0.4","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/999999","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.4","body":"## Bug-Fix Update: GPU Crash Guard, Start Menu, Taskbar & Update Fixes\n\n### Fixes in 3.0.4\n- Added GPU driver crash guard with persisted Safe GPU Mode (#31).\n- Fixed white rectangle artifact on Windows 11 transparent taskbar (#20).\n- Fixed Start Menu shrinking after closing Phone Link companion (#28).\n- Fixed Update button & seamless in-place upgrades without uninstall (#27).\n- Fixed clear widget drag, WASAPI equalizer (#21) & Use Original quality (#25).\n- Improved hybrid-GPU monitor reconnection and hibernated status reporting.\n\n### Downloads\n| File | Platform / Purpose |\n| --- | --- |\n| `LiteWallpaper-3.0.4-Setup.exe` | Windows x64 installer |","draft":false,"prerelease":false}"###;
        let info = parse_release_manifest(manifest).expect("v3.0.4 manifest");
        assert_eq!(info.version, "3.0.4");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v3.0.4"
        );
        for old in ["3.0.3", "3.0.2", "3.0.1", "3.0.0", "2.1.0"] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert_eq!(
            info.notes,
            "Bug-Fix Update: GPU Crash Guard, Start Menu, Taskbar & Update Fixes"
        );
        assert!(info.notes.chars().count() <= 117);
        assert!(!info.notes.contains("..."));
        assert!(!info.notes.contains('#'));
        assert!(!info.notes.contains('*'));
        assert!(!info.notes.contains('`'));
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
    }

    #[test]
    fn v400_release_notes_parse_cleanly_for_all_previous_clients() {
        let manifest = r###"{"tag_name":"v4.0.0","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/999999","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.0","body":"## Dynamic Island, 54 Widgets, 8 Animated Cursors, Web Wallpapers & Ultra-Low RAM!\n\n### What's New & Fixed in 4.0.0\n- **Dynamic Island & Control Bar:** Notch/Island media controls, mascots, sliders & notifications.\n- **54 Native Widgets & Presets (#24):** 23 new productivity, audio & clock widgets + wallpaper presets.\n- **8 Animated Cursor Packs & Lock Screen:** Custom cursors, Win+L sync & Live Standby overlay.\n- **Web & YouTube Wallpapers:** Play HTTPS pages, YouTube links & local HTML via Edge WebView2.\n- **Up to 85% Lower Hibernated RAM:** Shared D3D11 GPU device, streaming cache & faster sleep.\n- **All Reported Bugs Fixed (#25, #32, #34, #35, #37):** Taskbar, HUD, crossfade, Win10 & crash fixes.\n\n### Downloads\n| File | Platform / Purpose |\n| --- | --- |\n| `LiteWallpaper-4.0.0-Setup.exe` | Windows x64 installer |","draft":false,"prerelease":false}"###;
        let info = parse_release_manifest(manifest).expect("v4.0.0 manifest");
        assert_eq!(info.version, "4.0.0");
        assert_eq!(short_version(&info.version), "4.0");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.0"
        );
        for old in ["3.0.4", "3.0.3", "3.0.2", "3.0.1", "3.0.0", "2.1.0"] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert_eq!(
            info.notes,
            "Dynamic Island, 54 Widgets, 8 Animated Cursors, Web Wallpapers & Ultra-Low RAM!"
        );
        assert!(info.notes.chars().count() <= 117);
        assert!(!info.notes.contains("..."));
        assert!(!info.notes.contains('#'));
        assert!(!info.notes.contains('*'));
        assert!(!info.notes.contains('`'));
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
    }

    #[test]
    fn v401_release_notes_parse_cleanly_for_v400_and_older_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.0.1","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/999999","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.1","body":"## Dynamic Island Fullscreen & CPU Fix, Editable Notes/Quotes & One-Click Updates!\n\n### What's Fixed in 4.0.1\n- **Dynamic Island Fullscreen Fix:** Hides cleanly in borderless, auto-hide & multi-monitor apps.\n- **Idle CPU Spin Eliminated:** Fixed timer busy-spin & Sleepy loop; idle CPU drops to ~0%.\n- **Editable Notes & Quotes:** Click Sticky Note or Minimal Quote to type, Enter, Ctrl+V & ESC.\n- **HUD & Studio Optimization:** Skips hidden HUD telemetry & pauses snowfall when unfocused.\n- **Faster CPU Spike Guard:** Adaptive governor reacts instantly to 20%+ & 35%+ CPU spikes.\n- **Tray Update Modal Launch:** Clicking update balloon opens Studio straight to Download & Install.","assets":[{{"name":"LiteWallpaper-4.0.1-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.1/LiteWallpaper-4.0.1-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.1/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.0.1 manifest");
        assert_eq!(info.version, "4.0.1");
        assert_eq!(short_version(&info.version), "4.0.1");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.1"
        );
        for old in ["4.0.0", "3.0.4", "3.0.3", "3.0.2", "3.0.1", "3.0.0", "2.1.0"] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert_eq!(
            info.notes,
            "Dynamic Island Fullscreen & CPU Fix, Editable Notes/Quotes & One-Click Updates!"
        );
        assert!(info.notes.chars().count() <= 117);
        assert!(!info.notes.contains("..."));
        assert!(!info.notes.contains('#') && !info.notes.contains('*') && !info.notes.contains('`'));
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.0.1-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn v402_release_notes_parse_cleanly_for_v401_and_older_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.0.2","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/999999","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.2","body":"## Dynamic Island Controls & Peek, Windows 10 Taskbar Fix, Script-Free ZIP & Lock Screen!\n\n### What's Fixed in 4.0.2\n- **Dynamic Island Controls (#39):** Hover delay, click/hotkey triggers, placement & per-app rules.\n- **Edge Mode Kitten Peek (#43):** Compact mascot pill briefly peeks on mouse leave before hiding.\n- **Windows 10 Taskbar Fix (#42):** Fixed overlay pause, Clear tint, Transparency fallback & status.\n- **Script-Free ZIP & Native Uninstall (#40):** Removed scripts flagging Defender; native uninstall.\n- **Sun & Moon Auto-Location (#41):** Replaced Kabul default with auto geolocation & custom cities.\n- **Lock Screen Live Wallpaper:** Improved live video standby playback, sync & instant wake.","assets":[{{"name":"LiteWallpaper-4.0.2-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.2/LiteWallpaper-4.0.2-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.2/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.0.2 manifest");
        assert_eq!(info.version, "4.0.2");
        assert_eq!(short_version(&info.version), "4.0.2");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.2"
        );
        for old in ["4.0.1", "4.0.0", "3.0.4", "3.0.3", "3.0.2", "3.0.1", "3.0.0", "2.1.0"] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert_eq!(
            info.notes,
            "Dynamic Island Controls & Peek, Windows 10 Taskbar Fix, Script-Free ZIP & Lock Screen!"
        );
        assert!(info.notes.chars().count() <= 117);
        assert!(!info.notes.contains("..."));
        assert!(!info.notes.contains('#') && !info.notes.contains('*') && !info.notes.contains('`'));
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.0.2-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn parse_v403_release_manifest_and_highlights_for_all_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.0.3","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/999999","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.3","body":"## Fast Boot, Dynamic Island Brightness Sync, Taskbar Attach & Start Menu Fixes!\n\n### What's Fixed in 4.0.3\n- **Win11 Taskbar Attach Fix (#45):** Removed false Windhawk pause; scans all XAML slots & falls back.\n- **Faster Boot & Instant Island:** Non-blocking tray + ACL fix cut boot to ~0.6s; Island starts right away.\n- **Dynamic Island Brightness Sync:** Real-time Windows/Fn-key sync, live OSD & 0-100% slider control.\n- **Unified Taskbar & Start (v34/v29):** Fixed pill anchoring, missing power buttons & height clipping.\n- **Lock Screen Live Standby:** Fixed HUD bleed over live lock screen & clarified Win+L vs Ctrl+Alt+L.\n- **Script-Free Packaging:** Zero .cmd/.ps1 scripts with verified Setup & native --uninstall.","assets":[{{"name":"LiteWallpaper-4.0.3-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.3/LiteWallpaper-4.0.3-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.3/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.0.3 manifest");
        assert_eq!(info.version, "4.0.3");
        assert_eq!(short_version(&info.version), "4.0.3");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.3"
        );
        for old in ["4.0.2", "4.0.1", "4.0.0", "3.0.4", "3.0.3", "3.0.2", "3.0.1", "3.0.0", "2.1.0"] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert_eq!(
            info.notes,
            "Fast Boot, Dynamic Island Brightness Sync, Taskbar Attach & Start Menu Fixes!"
        );
        assert!(info.notes.chars().count() <= 117);
        assert!(!info.notes.contains("..."));
        assert!(!info.notes.contains('#') && !info.notes.contains('*') && !info.notes.contains('`'));
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.0.3-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn parse_v404_release_manifest_and_highlights_for_all_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.0.4","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/1000000","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.4","body":"## True Win+L Live Lock Screen Video, Instant Boot Launch & Playlist Fix!\n\n### What's New & Fixed in 4.0.4\n- **True Win+L Live Video (Admin):** 60 FPS GPU video on real Windows Win+L & boot lock screens.\n- **Instant Boot Launch:** Auto-start service launches wallpaper, taskbar & island at logon.\n- **Instant Frame 0 & Any-Device Ready:** Pre-cached frame0, OneDrive staging, 2-session crash guard.\n- **Playlist 30s Timer Fix:** Auto-rotates cleanly with browsers/Studio open & live interval sync.\n- **Cross-Device Lock Safety:** Battery Saver & SW throttling, portrait/ultrawide & Win10/11 safe.\n- **Script-Free Native Packaging:** Verified Setup, portable ZIP & clean --uninstall cleanup.","assets":[{{"name":"LiteWallpaper-4.0.4-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.4/LiteWallpaper-4.0.4-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.4/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.0.4 manifest");
        assert_eq!(info.version, "4.0.4");
        assert_eq!(short_version(&info.version), "4.0.4");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.4"
        );
        for old in ["4.0.3", "4.0.2", "4.0.1", "4.0.0", "3.0.4", "3.0.3", "3.0.2", "3.0.1", "3.0.0", "2.1.0"] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert_eq!(
            info.notes,
            "True Win+L Live Lock Screen Video, Instant Boot Launch & Playlist Fix!"
        );
        assert!(info.notes.chars().count() <= 117);
        assert!(!info.notes.contains("..."));
        assert!(!info.notes.contains('#') && !info.notes.contains('*') && !info.notes.contains('`'));
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.0.4-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn parse_v405_release_manifest_and_highlights_for_all_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.0.5","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/1000001","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.5","body":"## Lock Service Security, Smooth 60 FPS Island, Fullscreen & Search Fixes!\n\n### Fixes & Improvements in 4.0.5\n- **Lock Service Hardening (#52):** Admin-only sys dir, owner ACL, LogonUI & local video checks.\n- **Islands Tray Fix (#48):** Excludes repeater-hosted SystemTray extension from center pill.\n- **Clipboard Privacy (#51):** Masked by default with SHOW/HIDE, PAUSE toggle & lock clear.\n- **Smooth 60 FPS Island (#54):** Upgrades media wave & progress bar from 12 FPS to 60 FPS.\n- **Start Search & Fullscreen (#55, #56):** Hides hover boxes; keeps taskbar styled in fullscreen.\n- **Widgets & Build Fixes (#50, #53):** Centered unlocked clock, clean remove & clean build metadata.","assets":[{{"name":"LiteWallpaper-4.0.5-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.5/LiteWallpaper-4.0.5-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.5/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.0.5 manifest");
        assert_eq!(info.version, "4.0.5");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.5"
        );
        for old in ["4.0.4", "4.0.3", "4.0.2", "4.0.1", "4.0.0", "3.0.4"] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert!(info.notes.chars().count() <= 117);
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.0.5-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn parse_v406_release_manifest_and_highlights_for_all_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.0.6","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/1000002","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.6","body":"## Security Integrity Pinning, Live Island Telemetry, Win11 Taskbar & Win10 HUD Fixes!\n\n### Fixes & Improvements in 4.0.6\n- **Lock Service Security (GHSA-m9gj-hrcw-5462):** Pinned SHA-256 checks & locked handles prevent helper tampering.\n- **Dynamic Island Telemetry (#61):** Live CPU, GPU, RAM & NET even with Taskbar Stats off.\n- **Win11 Taskbar Attach (#61):** Clean v35 handoff, bounded retries & instant fallback styling.\n- **Win10 Taskbar Stats (#60):** Exact icon probing stops overlap; crisp Dot Matrix arrows & layout.\n- **Mond Clock & Toggle Fixes (#61):** Centered unlocked default, safe migration & redraw retries.\n- **One-Click 12h / 24h Clocks (#61):** Easy AM/PM toggles for desktop clocks & Dynamic Island.","assets":[{{"name":"LiteWallpaper-4.0.6-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.6/LiteWallpaper-4.0.6-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.6/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.0.6 manifest");
        assert_eq!(info.version, "4.0.6");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.6"
        );
        for old in ["4.0.5", "4.0.4", "4.0.3", "4.0.2", "4.0.1", "4.0.0", "3.0.4"] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert!(info.notes.chars().count() <= 117);
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.0.6-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn parse_v410_release_manifest_and_highlights_for_all_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.1.0","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/1000003","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.0","body":"## Liquid Glass File Explorer & Panels, 70x Lower Idle CPU, Reworked Taskbar & Instant Boot!\n\n### Highlights in 4.1.0\n- **Liquid Glass File Explorer:** Seamless frosted titlebar, adjustable blur, segmented drives & icon pills.\n- **Liquid Glass Panels:** Pure Liquid Glass Notification Center & Quick Settings with real 0-40px blur.\n- **70x Lower Idle CPU & 21 MB RAM:** Tightened Island redraws, PLM standby & 8.6x faster shell startup.\n- **Reworked Taskbar Glass (v43):** True concave Notch, frosted Tiles, zero-jitter SmoothIslands & dark ink.\n- **Instant Boot & Low-End Ready:** Locked curated defaults, hidden lock-svc launch & legacy PC support.\n- **Studio Polish:** Real vector social icons, Explorer & Panels tabs, overflow fix & deduped library.","assets":[{{"name":"LiteWallpaper-4.1.0-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.0/LiteWallpaper-4.1.0-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.0/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.1.0 manifest");
        assert_eq!(info.version, "4.1.0");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.0"
        );
        for old in [
            "4.0.6", "4.0.5", "4.0.4", "4.0.3", "4.0.2", "4.0.1", "4.0.0", "3.0.4", "3.0.0",
            "2.1.0", "2.0.0",
        ] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert!(info.notes.chars().count() <= 117);
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.1.0-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn parse_v411_release_manifest_and_highlights_for_all_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.1.1","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/1000004","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.1","body":"## Startup Fix, Redesigned Island Hub, Auto-Snap Widgets, Mond Clock & CI Builds!\n\n### Highlights in 4.1.1\n- **Startup Fix (#80):** Priority-7 retry, HKCU Run fallback & graceful Setup on access denied.\n- **Redesigned Island Hub (#81):** Labeled full-width pill tab bar & Focus timer tab toggle.\n- **Widget Auto-Snap (#79):** Per-widget X/Y start, center & end snap with live guide lines.\n- **Mond Rainmeter Clock (#77):** #73 Anurati-style geometric vector clock with 12h/24h mode.\n- **CI-Built Releases (#78):** Packages built by public GitHub Actions with SHA-256 CI logs.\n- **Clean Repo & Polish:** Removed Telegram links, fixed main CI & idempotent Setup ACLs.","assets":[{{"name":"LiteWallpaper-4.1.1-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.1/LiteWallpaper-4.1.1-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.1/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.1.1 manifest");
        assert_eq!(info.version, "4.1.1");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.1"
        );
        for old in [
            "4.1.0", "4.0.6", "4.0.5", "4.0.4", "4.0.3", "4.0.2", "4.0.1", "4.0.0", "3.0.4",
            "3.0.0", "2.1.0", "2.0.0",
        ] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert!(info.notes.chars().count() <= 117);
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.1.1-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn parse_v412_release_manifest_and_highlights_for_all_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.1.2","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/1000005","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.2","body":"## Bulk Folder Import, Island Hover Fix, Fullscreen, Widgets, Explorer & Light Mode!\n\n### Highlights in 4.1.2\n- **Bulk Folder Import (#82):** + Folder recursive scan, IFileOpenDialog multi-select & 2,048-item limit.\n- **Island Hover & Controls (#91):** Fixes fast-sweep lockout; Controls tab drives active media playback.\n- **Fullscreen & Windhawk (#84, #85, #88):** Auto-hide F11 Chromium detection & stops false Windhawk pauses.\n- **Widgets Quote & Reset Fix (#83, #90):** Real keyboard focus, corrupt backup & safe preset switches.\n- **Explorer & Panels Glass (#87, #91):** Details Pane, split pills, flyouts, drag-drop & Start burst fix.\n- **Studio Light Mode & Snowfall (#85):** Monochrome Dark/Light Studio theme toggle & Snowfall defaults OFF.","assets":[{{"name":"LiteWallpaper-4.1.2-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.2/LiteWallpaper-4.1.2-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.2/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.1.2 manifest");
        assert_eq!(info.version, "4.1.2");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.2"
        );
        for old in [
            "4.1.1", "4.1.0", "4.0.6", "4.0.5", "4.0.4", "4.0.3", "4.0.2", "4.0.1", "4.0.0",
            "3.0.4", "3.0.0", "2.1.0", "2.0.0",
        ] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert!(info.notes.chars().count() <= 117);
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.1.2-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn parse_v413_release_manifest_and_highlights_for_all_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.1.3","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/1000006","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.3","body":"## WinRust / 3rd-Party Explorer Fix, Transparent Flyouts & Premium Island Hub!\n\n### Highlights in 4.1.3\n- **3rd-Party Explorer & WinRust Fix (#93):** Stops DCOM hangs when Explorer is replaced; adds WinRust support.\n- **Bounded IPC & Studio Timeouts (#93):** Wall-clock polling deadlines prevent Studio UI lockups on slow shells.\n- **DisplayConfig Fallback & Smart Polling (#93):** Maps monitors without Explorer COM; slows absent-shell polls.\n- **Transparent Hidden-Icons Overflow (TAP v47):** Pure Liquid Glass overflow flyout with zero opaque DWM frame.\n- **Transparent Language Switcher (TAP v47):** Liquid Glass InputSwitcher & Win+Space with safe tray-thread guard.\n- **Redesigned Dynamic Island Hub:** Crisp monochrome Media, Shelf, Focus, Controls & System pages with vector UI.","assets":[{{"name":"LiteWallpaper-4.1.3-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.3/LiteWallpaper-4.1.3-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.3/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.1.3 manifest");
        assert_eq!(info.version, "4.1.3");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.3"
        );
        for old in [
            "4.1.2", "4.1.1", "4.1.0", "4.0.6", "4.0.5", "4.0.4", "4.0.3", "4.0.2", "4.0.1",
            "4.0.0", "3.0.4", "3.0.0", "2.1.0", "2.0.0",
        ] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert!(info.notes.chars().count() <= 117);
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.1.3-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn parse_v414_release_manifest_and_highlights_for_all_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.1.4","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/1000007","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.4","body":"## Quick Settings Split Pills, Taskbar Hover/Contrast, Win10 Fix & Instant Glass Explorer!\n\n### Highlights in 4.1.4\n- **Quick Settings Split Pills (#98):** 0px Wi-Fi & Bluetooth inner seam across pill, rounded & square.\n- **Taskbar Hover Orb Fix (#98):** Removes circular orbs on app icons & Start button across all styles.\n- **Taskbar Contrast & Win10 (#96, #97):** Light/dark icon fonts and Win10 border/acrylic fix.\n- **Start Menu Recovery Fix (#96):** Fixes overlay flapping after Explorer restart via burst reapply.\n- **Instant Glass File Explorer (#96):** Fast WinUI attach on open; removes header bar & separator.\n- **Explorer Text Contrast (#96):** Crisp alpha-preserving ink across nav tree, list & caption.","assets":[{{"name":"LiteWallpaper-4.1.4-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.4/LiteWallpaper-4.1.4-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.4/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.1.4 manifest");
        assert_eq!(info.version, "4.1.4");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.4"
        );
        for old in [
            "4.1.3", "4.1.2", "4.1.1", "4.1.0", "4.0.6", "4.0.5", "4.0.4", "4.0.3", "4.0.2",
            "4.0.1", "4.0.0", "3.0.4", "3.0.0", "2.1.0", "2.0.0",
        ] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert!(info.notes.chars().count() <= 117);
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.1.4-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn parse_v415_release_manifest_and_highlights_for_all_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.1.5","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/1000008","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.5","body":"## Draggable & Lockable Island, Start Menu Freeze Fix, Instant Explorer Blur & Lock Color Fix!\n\n### Highlights in 4.1.5\n- **Draggable & Lockable Island:** Direct pill drag, header padlock toggle, Studio lock & reset.\n- **Start Menu Freeze Fix (#115, #111, #96):** Targeted burst coalescing, Normal priority & Start TAP v33.\n- **File Explorer Instant Blur (#111):** Cold-open blur retries, DWM fallback & accurate window counts.\n- **Lock Screen Color Fix (#108):** Strict BGRA format checks, D3D11 Flush & faster SW fallback.\n- **Dynamic Island Fixes (#101, #114, #104, #99):** Accents, squiggle bar, dot nav, ring battery, AM/PM & sliders.\n- **Mond Clock, Widgets & Studio (#95, #100, #110):** Bold stencils, crisp ink, Welcome & UI persistence.","assets":[{{"name":"LiteWallpaper-4.1.5-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.5/LiteWallpaper-4.1.5-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.5/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.1.5 manifest");
        assert_eq!(info.version, "4.1.5");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.5"
        );
        for old in [
            "4.1.4", "4.1.3", "4.1.2", "4.1.1", "4.1.0", "4.0.6", "4.0.5", "4.0.4", "4.0.3",
            "4.0.2", "4.0.1", "4.0.0", "3.0.4", "3.0.0", "2.1.0", "2.0.0",
        ] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert!(info.notes.chars().count() <= 117);
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.1.5-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn parse_v416_release_manifest_and_highlights_for_all_clients() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let manifest = format!(
            r###"{{"tag_name":"v4.1.6","url":"https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/1000009","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.6","body":"## 0 MB Covered Hibernation, Island Toasts, Taskbar Tweaks, NV12 Fix & Community Hub!\n\n### Highlights in 4.1.6\n- **0 MB Hibernation & Wake (#105):** Maximized apps pause to 0 MB VRAM (~0.6% CPU) and wake cleanly on Win+D.\n- **Island Toasts & Controls (#102, #101, #99):** Locale-safe toast cloak, accent sliders & glass contrast.\n- **Island Panic & NV12 Fix (#117, #118):** Guards volume slider clamps and fixes non-mod-16 video green bars.\n- **Taskbar & Start Fixes (#109, #116, #88):** Hover dock wake, DPI power pill, auto-hide & retry watchdog.\n- **Verification & Discord Community:** Redesigned YouTube verification modal with optional Discord invite.\n- **Studio & Widget Polish (#110, #107):** Saves Tweaks tab, adds web widget drag strip & cleaner status.","assets":[{{"name":"LiteWallpaper-4.1.6-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.6/LiteWallpaper-4.1.6-Setup.exe","digest":"sha256:{digest}"}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.1.6/SHA256SUMS.txt"}}],"draft":false,"prerelease":false}}"###
        );
        let info = parse_release_manifest(&manifest).expect("v4.1.6 manifest");
        assert_eq!(info.version, "4.1.6");
        assert_eq!(
            info.url,
            "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.1.6"
        );
        for old in [
            "4.1.5", "4.1.4", "4.1.3", "4.1.2", "4.1.1", "4.1.0", "4.0.6", "4.0.5", "4.0.4",
            "4.0.3", "4.0.2", "4.0.1", "4.0.0", "3.0.4", "3.0.0", "2.1.0", "2.0.0",
        ] {
            assert!(is_newer(old, &info.version), "not newer than {old}");
        }
        assert!(info.notes.chars().count() <= 117);
        assert_eq!(info.details.len(), 6);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(info.installer_name, "LiteWallpaper-4.1.6-Setup.exe");
            assert_eq!(info.installer_sha256, digest);
            assert!(info.checksums_url.ends_with("/SHA256SUMS.txt"));
        }
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let msg = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        let mut h = Sha256Hasher::new();
        h.update(&msg[..17]);
        h.update(&msg[17..]);
        assert_eq!(
            h.finish_hex(),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn release_download_url_rejects_external_hosts_queries_and_traversal() {
        let ok = "https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.0/LiteWallpaper-4.0.0-Setup.exe";
        assert_eq!(release_download_url(ok).as_deref(), Some(ok));
        for bad in [
            "http://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.0/a.exe",
            "https://evil.example/HM-dev3/lite-wallpaper/releases/download/v4.0.0/a.exe",
            "https://github.com/other/repo/releases/download/v4.0.0/a.exe",
            "https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.0/../a.exe",
            "https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.0/a.exe?dl=1",
            "https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.0/dir/a.exe",
        ] {
            assert!(release_download_url(bad).is_none(), "should reject: {bad}");
        }
    }

    #[test]
    fn select_platform_installer_picks_setup_on_win_x64_and_none_on_unsupported_device() {
        let doc = Json::parse(r#"{"assets":[
            {"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.0/SHA256SUMS.txt"},
            {"name":"LiteWallpaper-4.0.0-windows-x64.zip","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.0/LiteWallpaper-4.0.0-windows-x64.zip"},
            {"name":"LiteWallpaper-4.0.0-Setup.exe","browser_download_url":"https://github.com/HM-dev3/lite-wallpaper/releases/download/v4.0.0/LiteWallpaper-4.0.0-Setup.exe","digest":"sha256:ee96a2ed09c9d6585c588c3f108fdd4f1aacc67e5f1577f700477ea88d483112"},
            {"name":"evil-Setup.exe","browser_download_url":"https://evil.example/evil-Setup.exe"}
        ]}"#).unwrap();
        let (url, name, sha, sums) = select_platform_installer_asset(&doc, "windows", "x86_64");
        assert_eq!(name, "LiteWallpaper-4.0.0-Setup.exe");
        assert!(url.ends_with("/LiteWallpaper-4.0.0-Setup.exe"));
        assert_eq!(sha, "ee96a2ed09c9d6585c588c3f108fdd4f1aacc67e5f1577f700477ea88d483112");
        assert!(sums.ends_with("/SHA256SUMS.txt"));

        let (u2, n2, s2, sums2) = select_platform_installer_asset(&doc, "windows", "aarch64");
        assert!(u2.is_empty() && n2.is_empty() && s2.is_empty());
        assert!(sums2.ends_with("/SHA256SUMS.txt"));
        let (u3, _, _, _) = select_platform_installer_asset(&doc, "macos", "aarch64");
        assert!(u3.is_empty());
    }

    #[test]
    fn parse_sha256sums_entry_finds_matching_digest_safely() {
        let sums = "\
ee96a2ed09c9d6585c588c3f108fdd4f1aacc67e5f1577f700477ea88d483112  LiteWallpaper-4.0.0-Setup.exe
b8f7dbc67128a48874559c418c4367f58c00ab863028703ad6f52818cf147884 *LiteWallpaper-4.0.0-windows-x64.zip
notahash  bad.exe
";
        assert_eq!(
            parse_sha256sums_entry(sums, "LiteWallpaper-4.0.0-Setup.exe").as_deref(),
            Some("ee96a2ed09c9d6585c588c3f108fdd4f1aacc67e5f1577f700477ea88d483112")
        );
        assert_eq!(
            parse_sha256sums_entry(sums, "LiteWallpaper-4.0.0-windows-x64.zip").as_deref(),
            Some("b8f7dbc67128a48874559c418c4367f58c00ab863028703ad6f52818cf147884")
        );
        assert!(parse_sha256sums_entry(sums, "bad.exe").is_none());
        assert!(parse_sha256sums_entry(sums, "missing.exe").is_none());
    }
}
