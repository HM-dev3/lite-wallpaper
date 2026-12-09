use crate::build::safe_link;
use crate::json::Json;

pub const CHECK_INTERVAL_SECS: u64 = 6 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub notes: String,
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

fn clean_notes(raw: &str) -> String {
    let first = raw
        .lines()
        .map(|line| {
            line.trim()
                .trim_start_matches(['#', '*', '-', '>', ' '])
                .trim()
        })
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let mut out = String::new();
    let mut count = 0usize;
    for ch in first.chars() {
        if count >= 117 {
            out.push_str("...");
            break;
        }
        if !ch.is_control() {
            out.push(ch);
            count += 1;
        }
    }
    out
}

/// Supports both the compact Cloudflare Worker JSON (`version`, `url`, `notes`)
/// and raw GitHub Releases API JSON (`tag_name`, `html_url`, `body`).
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
    let url = doc
        .str_field("url")
        .or_else(|| doc.str_field("html_url"))?
        .trim()
        .to_string();
    if !safe_link(&url) {
        return None;
    }
    let notes_raw = doc
        .str_field("notes")
        .or_else(|| doc.str_field("body"))
        .unwrap_or("");
    let notes = clean_notes(notes_raw);
    Some(UpdateInfo {
        version,
        url,
        notes,
    })
}

pub fn should_check(state: &UpdateState, now_unix: u64, forced: bool) -> bool {
    if forced {
        return true;
    }
    now_unix.saturating_sub(state.last_checked_unix) >= CHECK_INTERVAL_SECS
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
            let url = node.str_field("url")?.trim().to_string();
            if !safe_link(&url) {
                return None;
            }
            let notes = node.str_field("notes").unwrap_or("").trim().to_string();
            Some(UpdateInfo {
                version,
                url,
                notes,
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

        let gh = r#"{"tag_name":"v2.3.0","html_url":"https://github.com/HM-dev3/lite-wallpaper/releases/tag/v2.3.0","body":"Bug fixes & KDE improvements","draft":false,"prerelease":false}"#;
        let info_gh = parse_release_manifest(gh).expect("gh manifest");
        assert_eq!(info_gh.version, "2.3.0");
        assert_eq!(info_gh.notes, "Bug fixes & KDE improvements");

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
            }),
        };
        let dumped = state.to_json().dump();
        let parsed = UpdateState::from_json(&Json::parse(&dumped).unwrap());
        assert_eq!(parsed, state);
        assert!(!should_check(&parsed, 1_796_750_100, false));
        assert!(should_check(&parsed, 1_796_750_100 + CHECK_INTERVAL_SECS, false));
        assert!(should_check(&parsed, 1_796_750_100, true));
    }
}
