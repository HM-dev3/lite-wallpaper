use crate::json::Json;

pub const VERSION: &str = env!("LITEWALL_VERSION");
pub const COMMIT: &str = env!("LITEWALL_COMMIT");
pub const CHANNEL: &str = "Release";
pub const AUTHOR: &str = env!("LITEWALL_AUTHOR");
pub const COPYRIGHT: &str = env!("LITEWALL_COPYRIGHT");
pub const REPOSITORY: &str = env!("LITEWALL_REPOSITORY");
pub const SUPPORT: &str = env!("LITEWALL_SUPPORT");

/// Reject credentials, local targets, shell syntax and non-HTTPS protocols.
pub fn safe_link(value: &str) -> bool {
    if !value.starts_with("https://") || value.len() > 2048 {
        return false;
    }
    if value
        .chars()
        .any(|c| matches!(c, '\\' | '"' | '<' | '>' | ' ' | '\r' | '\n' | '\t'))
    {
        return false;
    }
    let host = &value[8..];
    let host = host.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty()
        || host.contains('@')
        || host.contains(':')
        || !host.contains('.')
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return false;
    }
    if host == "localhost" || host.starts_with("127.") || host == "0.0.0.0" {
        return false;
    }
    true
}

pub fn metadata() -> Json {
    let mut value = Json::object();
    value
        .set("version", VERSION)
        .set("commit", COMMIT)
        .set("channel", CHANNEL)
        .set("author", AUTHOR)
        .set("copyright", COPYRIGHT)
        .set("repository", REPOSITORY)
        .set("support_url", SUPPORT);
    value
}

pub fn version() -> &'static str {
    VERSION
}

pub fn commit() -> &'static str {
    COMMIT
}
