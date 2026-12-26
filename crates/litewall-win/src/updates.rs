//! Native WinHTTP release update fetcher, local cache store, and HTTPS browser launcher.

use crate::fileio::{read_json, write_json, MESSAGE_LIMIT};
use crate::paths;
use crate::strings::to_wide;
use litewall_core::build;
use litewall_core::updates::{
    is_newer, parse_release_manifest, should_check, UpdateInfo, UpdateState,
};
use litewall_core::{Error, Result};
use std::ffi::c_void;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const DEFAULT_TIMEOUT_MS: u32 = 5_000;

struct WinHttpHandle(*mut c_void);

impl WinHttpHandle {
    fn wrap(raw: *mut c_void, context: &str) -> Result<Self> {
        if raw.is_null() {
            Err(Error::new(context))
        } else {
            Ok(Self(raw))
        }
    }

    fn get(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedEndpoint {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_endpoint(url: &str, allow_local_http: bool) -> Result<ParsedEndpoint> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(char::is_control) {
        return Err(Error::new("invalid update URL"));
    }
    let (secure, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(Error::new("unsupported update URL scheme"));
    };

    let slash_idx = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..slash_idx];
    let path_part = &rest[slash_idx..];
    let path = if path_part.is_empty() {
        "/".to_string()
    } else if path_part.starts_with('/') {
        path_part.to_string()
    } else {
        format!("/{path_part}")
    };

    if authority.is_empty() || authority.contains('@') {
        return Err(Error::new("invalid update host"));
    }
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p
            .parse::<u16>()
            .map_err(|_| Error::new("invalid update port"))?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), if secure { 443 } else { 80 })
    };

    if host.is_empty() {
        return Err(Error::new("empty update host"));
    }
    if !secure {
        let local = host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost");
        if !(allow_local_http && local) {
            return Err(Error::new("non-HTTPS update URL rejected"));
        }
    } else if !build::safe_link(trimmed) {
        return Err(Error::new("unsafe HTTPS update URL"));
    }

    Ok(ParsedEndpoint {
        secure,
        host,
        port,
        path,
    })
}

pub fn resolve_endpoint() -> (String, bool) {
    if let Ok(overridden) = std::env::var("LITEWALLPAPER_UPDATE_URL") {
        let trimmed = overridden.trim();
        if !trimmed.is_empty() {
            return (trimmed.to_string(), true);
        }
    }
    (build::UPDATE_URL.to_string(), false)
}

pub fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn fetch_manifest(url: &str, allow_local_http: bool, timeout_ms: u32) -> Result<String> {
    let ep = parse_endpoint(url, allow_local_http)?;
    let agent = to_wide(&format!("LiteWallpaper/{}", build::VERSION));
    let host_w = to_wide(&ep.host);
    let verb_w = to_wide("GET");
    let path_w = to_wide(&ep.path);
    let headers_w = to_wide("Accept: application/json\r\n");

    let session = WinHttpHandle::wrap(
        unsafe {
            WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        },
        "WinHttpOpen",
    )?;

    let to = i32::try_from(timeout_ms).unwrap_or(5_000);
    unsafe {
        let _ = WinHttpSetTimeouts(session.get(), to, to, to, to);
    }

    let connect = WinHttpHandle::wrap(
        unsafe { WinHttpConnect(session.get(), PCWSTR(host_w.as_ptr()), ep.port, 0) },
        "WinHttpConnect",
    )?;

    let flags = if ep.secure {
        WINHTTP_FLAG_SECURE
    } else {
        Default::default()
    };
    let request = WinHttpHandle::wrap(
        unsafe {
            WinHttpOpenRequest(
                connect.get(),
                PCWSTR(verb_w.as_ptr()),
                PCWSTR(path_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                flags,
            )
        },
        "WinHttpOpenRequest",
    )?;

    unsafe {
        WinHttpSendRequest(
            request.get(),
            Some(&headers_w[..headers_w.len() - 1]),
            None,
            0,
            0,
            0,
        )
        .map_err(|_| Error::new("WinHttpSendRequest"))?;
        WinHttpReceiveResponse(request.get(), std::ptr::null_mut())
            .map_err(|_| Error::new("WinHttpReceiveResponse"))?;
    }

    let mut status_code: u32 = 0;
    let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
    let mut header_index: u32 = 0;
    unsafe {
        WinHttpQueryHeaders(
            request.get(),
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast::<c_void>()),
            &mut status_len,
            &mut header_index,
        )
        .map_err(|_| Error::new("WinHttpQueryHeaders status"))?;
    }
    if status_code != 200 {
        return Err(Error::new(format!("HTTP {status_code}")));
    }

    let mut body = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    loop {
        let mut read: u32 = 0;
        unsafe {
            WinHttpReadData(
                request.get(),
                chunk.as_mut_ptr().cast::<c_void>(),
                chunk.len() as u32,
                &mut read,
            )
            .map_err(|_| Error::new("WinHttpReadData"))?;
        }
        if read == 0 {
            break;
        }
        let take = (read as usize).min(MAX_MANIFEST_BYTES.saturating_sub(body.len()));
        body.extend_from_slice(&chunk[..take]);
        if body.len() >= MAX_MANIFEST_BYTES {
            break;
        }
    }

    String::from_utf8(body).map_err(|_| Error::new("invalid UTF-8 update payload"))
}

/// Strict HTTPS parser for background media/metadata fetches (`fetch_https_bytes`).
/// Permits standard query characters (`&`, `=`, `%`, `+`, `:`) while blocking non-HTTPS,
/// control chars, whitespace, quotes, angle brackets, pipes, backticks, backslashes, and userinfo.
fn parse_https_fetch_url(url: &str) -> Result<ParsedEndpoint> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.len() > 2048
        || trimmed.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, '<' | '>' | '"' | '\'' | '\\' | '|' | '`')
        })
    {
        return Err(Error::new("invalid HTTPS fetch URL"));
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(Error::new("HTTPS required"));
    };
    let slash_idx = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..slash_idx];
    let raw_tail = &rest[slash_idx..];
    let tail_no_frag = raw_tail.split('#').next().unwrap_or("");
    let path = if tail_no_frag.is_empty() {
        "/".to_string()
    } else if tail_no_frag.starts_with('/') {
        tail_no_frag.to_string()
    } else {
        format!("/{tail_no_frag}")
    };
    if authority.is_empty() || authority.contains('@') {
        return Err(Error::new("invalid HTTPS fetch host"));
    }
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p
            .parse::<u16>()
            .map_err(|_| Error::new("invalid HTTPS fetch port"))?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), 443)
    };
    let host_trimmed = host.trim_end_matches('.');
    if host.is_empty()
        || host_trimmed.is_empty()
        || !host_trimmed.contains('.')
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return Err(Error::new("invalid HTTPS fetch domain"));
    }
    Ok(ParsedEndpoint {
        secure: true,
        host,
        port,
        path,
    })
}

/// Fetches raw bytes from a strict HTTPS URL via WinHTTP (capped at 4 MiB).
pub fn fetch_https_bytes(url: &str, max_bytes: usize, timeout_ms: u32) -> Result<Vec<u8>> {
    const HARD_CAP: usize = 4 * 1024 * 1024;
    let limit = max_bytes.clamp(1, HARD_CAP);
    let ep = parse_https_fetch_url(url)?;
    let agent = to_wide(&format!("LiteWallpaper/{}", build::VERSION));
    let host_w = to_wide(&ep.host);
    let verb_w = to_wide("GET");
    let path_w = to_wide(&ep.path);
    let headers_w = to_wide("Accept: */*\r\n");

    let session = WinHttpHandle::wrap(
        unsafe {
            WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        },
        "WinHttpOpen",
    )?;
    let to = i32::try_from(timeout_ms).unwrap_or(4_000);
    unsafe {
        let _ = WinHttpSetTimeouts(session.get(), to, to, to, to);
    }
    let connect = WinHttpHandle::wrap(
        unsafe { WinHttpConnect(session.get(), PCWSTR(host_w.as_ptr()), ep.port, 0) },
        "WinHttpConnect",
    )?;
    let request = WinHttpHandle::wrap(
        unsafe {
            WinHttpOpenRequest(
                connect.get(),
                PCWSTR(verb_w.as_ptr()),
                PCWSTR(path_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        },
        "WinHttpOpenRequest",
    )?;
    unsafe {
        WinHttpSendRequest(
            request.get(),
            Some(&headers_w[..headers_w.len() - 1]),
            None,
            0,
            0,
            0,
        )
        .map_err(|_| Error::new("WinHttpSendRequest"))?;
        WinHttpReceiveResponse(request.get(), std::ptr::null_mut())
            .map_err(|_| Error::new("WinHttpReceiveResponse"))?;
    }
    let mut status_code: u32 = 0;
    let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
    let mut header_index: u32 = 0;
    unsafe {
        WinHttpQueryHeaders(
            request.get(),
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast::<c_void>()),
            &mut status_len,
            &mut header_index,
        )
        .map_err(|_| Error::new("WinHttpQueryHeaders status"))?;
    }
    if status_code != 200 {
        return Err(Error::new(format!("HTTP {status_code}")));
    }
    let mut body = Vec::with_capacity(limit.min(64 * 1024));
    let mut chunk = [0u8; 8192];
    loop {
        if body.len() >= limit {
            break;
        }
        let mut read: u32 = 0;
        unsafe {
            WinHttpReadData(
                request.get(),
                chunk.as_mut_ptr().cast::<c_void>(),
                chunk.len() as u32,
                &mut read,
            )
            .map_err(|_| Error::new("WinHttpReadData"))?;
        }
        if read == 0 {
            break;
        }
        let take = (read as usize).min(limit.saturating_sub(body.len()));
        body.extend_from_slice(&chunk[..take]);
    }
    Ok(body)
}

pub fn load_state() -> UpdateState {
    let Ok(dir) = paths::data_directory() else {
        return UpdateState::default();
    };
    let path = dir.join("update-state.json");
    match read_json(&path, MESSAGE_LIMIT) {
        Ok(doc) => UpdateState::from_json(&doc),
        Err(_) => UpdateState::default(),
    }
}

pub fn save_state(state: &UpdateState) {
    if let Ok(dir) = paths::data_directory() {
        let _ = write_json(&dir.join("update-state.json"), &state.to_json());
    }
}

pub fn check_for_update(forced: bool) -> Option<UpdateInfo> {
    let (endpoint, is_override) = resolve_endpoint();
    let now = current_unix_secs();
    let mut state = load_state();
    if !should_check(&state, now, forced || is_override) {
        return state
            .available
            .clone()
            .filter(|info| is_newer(build::VERSION, &info.version));
    }

    let Ok(raw) = fetch_manifest(&endpoint, is_override, DEFAULT_TIMEOUT_MS) else {
        return state
            .available
            .clone()
            .filter(|info| is_newer(build::VERSION, &info.version));
    };

    state.last_checked_unix = now;
    let parsed = parse_release_manifest(&raw);
    state.available = parsed.filter(|info| is_newer(build::VERSION, &info.version));
    save_state(&state);
    state.available
}

pub fn open_https_url(hwnd: Option<HWND>, url: &str) -> bool {
    let cleaned = litewall_core::updates::sanitize_release_url(url, "");
    if !build::safe_link(&cleaned) {
        return false;
    }
    let op = to_wide("open");
    let target = to_wide(&cleaned);
    let res = unsafe {
        ShellExecuteW(
            hwnd,
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    res.0 as isize > 32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_endpoint_enforces_https_or_explicit_local_override() {
        let https = parse_endpoint("https://updates.example.com/latest.json?v=1", false).unwrap();
        assert!(https.secure);
        assert_eq!(https.host, "updates.example.com");
        assert_eq!(https.port, 443);
        assert_eq!(https.path, "/latest.json?v=1");

        assert!(parse_endpoint("http://127.0.0.1:8080/latest.json", false).is_err());
        let local = parse_endpoint("http://127.0.0.1:8080/latest.json", true).unwrap();
        assert!(!local.secure);
        assert_eq!(local.host, "127.0.0.1");
        assert_eq!(local.port, 8080);
        assert_eq!(local.path, "/latest.json");

        assert!(parse_endpoint("http://example.com/latest.json", true).is_err());
        assert!(parse_endpoint("https://192.168.1.10/latest.json", false).is_err());
    }

    #[test]
    fn parse_https_fetch_url_allows_oembed_ampersand_and_blocks_unsafe() {
        let ep = parse_https_fetch_url(
            "https://www.youtube.com/oembed?url=https://www.youtube.com/watch?v=LXb3EKWsInQ&format=json",
        )
        .unwrap();
        assert!(ep.secure);
        assert_eq!(ep.host, "www.youtube.com");
        assert_eq!(ep.port, 443);
        assert_eq!(
            ep.path,
            "/oembed?url=https://www.youtube.com/watch?v=LXb3EKWsInQ&format=json"
        );
        for bad in [
            "http://www.youtube.com/oembed?a=1&b=2",
            "https://user:pass@example.com/x",
            "https://example.com/<script>",
            "https://localhost/test",
            "https://example.com/a|b",
            "https://example.com/a b",
        ] {
            assert!(parse_https_fetch_url(bad).is_err(), "should reject: {bad}");
        }
    }
}
