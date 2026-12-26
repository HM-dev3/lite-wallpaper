//! Native WinHTTP release update fetcher, local cache store, and HTTPS browser launcher.

use crate::fileio::{read_json, write_json, MESSAGE_LIMIT};
use crate::paths;
use crate::strings::to_wide;
use litewall_core::build;
use litewall_core::updates::{
    is_newer, is_valid_sha256_hex, parse_release_manifest, parse_sha256sums_entry,
    release_download_url, should_check, Sha256Hasher, UpdateInfo, UpdateState,
};
use litewall_core::{Error, Result};
use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_INSTALLER_BYTES: u64 = 100 * 1024 * 1024;
const DEFAULT_TIMEOUT_MS: u32 = 5_000;
const DOWNLOAD_TIMEOUT_MS: u32 = 30_000;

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

/// Downloads the official Windows installer asset into `%TEMP%\LiteWallpaper-Update\`,
/// streaming SHA-256 verification on the fly before atomically renaming `.part` -> `.exe`.
pub fn download_verified_installer<F>(
    info: &UpdateInfo,
    allow_local_http: bool,
    mut on_progress: F,
) -> Result<PathBuf>
where
    F: FnMut(u64, u64),
{
    let name = info.installer_name.trim();
    if name.is_empty()
        || name.contains(['/', '\\'])
        || name.contains("..")
        || !name.to_ascii_lowercase().ends_with(".exe")
    {
        return Err(Error::new(
            "No compatible Windows installer for this device — use Go to Release.",
        ));
    }

    let url = if allow_local_http {
        info.installer_url.trim().to_string()
    } else {
        release_download_url(&info.installer_url).ok_or_else(|| {
            Error::new("Untrusted installer URL — use Go to Release.")
        })?
    };

    let expected_sha = if is_valid_sha256_hex(&info.installer_sha256) {
        info.installer_sha256.trim().to_ascii_lowercase()
    } else if !info.checksums_url.is_empty() {
        let sums_url = if allow_local_http {
            info.checksums_url.trim().to_string()
        } else {
            release_download_url(&info.checksums_url).ok_or_else(|| {
                Error::new("Untrusted checksums URL — use Go to Release.")
            })?
        };
        let sums_body = fetch_manifest(&sums_url, allow_local_http, DEFAULT_TIMEOUT_MS)?;
        parse_sha256sums_entry(&sums_body, name).ok_or_else(|| {
            Error::new("Missing SHA-256 checksum for installer — use Go to Release.")
        })?
    } else {
        return Err(Error::new(
            "Installer checksum unavailable — use Go to Release.",
        ));
    };

    let ep = parse_endpoint(&url, allow_local_http)?;
    let agent = to_wide(&format!("LiteWallpaper/{}", build::VERSION));
    let host_w = to_wide(&ep.host);
    let verb_w = to_wide("GET");
    let path_w = to_wide(&ep.path);
    let headers_w = to_wide("Accept: application/octet-stream\r\n");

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
    let to = i32::try_from(DOWNLOAD_TIMEOUT_MS).unwrap_or(30_000);
    unsafe {
        let _ = WinHttpSetTimeouts(session.get(), to, to, to, to);
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        let _ = WinHttpSetOption(
            Some(session.get()),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&policy.to_ne_bytes()),
        );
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
        .map_err(|_| Error::new("Download failed — check connection or use Go to Release."))?;
        WinHttpReceiveResponse(request.get(), std::ptr::null_mut())
            .map_err(|_| Error::new("Download failed — no response from GitHub."))?;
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
        return Err(Error::new(format!(
            "Download returned HTTP {status_code} — use Go to Release."
        )));
    }

    let mut content_len_str = [0u16; 32];
    let mut cl_bytes = (content_len_str.len() * 2) as u32;
    let mut cl_idx = 0u32;
    let total_bytes: u64 = unsafe {
        if WinHttpQueryHeaders(
            request.get(),
            WINHTTP_QUERY_CONTENT_LENGTH,
            PCWSTR::null(),
            Some(content_len_str.as_mut_ptr().cast::<c_void>()),
            &mut cl_bytes,
            &mut cl_idx,
        )
        .is_ok()
        {
            let chars = (cl_bytes as usize / 2).min(content_len_str.len());
            String::from_utf16_lossy(&content_len_str[..chars])
                .trim_matches('\0')
                .trim()
                .parse::<u64>()
                .unwrap_or(0)
        } else {
            0
        }
    };
    if total_bytes > MAX_INSTALLER_BYTES {
        return Err(Error::new("Installer exceeds maximum allowed size."));
    }

    let temp_dir = std::env::temp_dir().join("LiteWallpaper-Update");
    std::fs::create_dir_all(&temp_dir)
        .map_err(|_| Error::new("Could not create temporary update folder."))?;
    let part_path = temp_dir.join(format!("{name}.part"));
    let final_path = temp_dir.join(name);

    let mut file = std::fs::File::create(&part_path)
        .map_err(|_| Error::new("Could not write temporary installer file."))?;
    let mut hasher = Sha256Hasher::new();
    let mut downloaded: u64 = 0;
    let mut chunk = vec![0u8; 64 * 1024];

    let read_result = (|| -> Result<()> {
        loop {
            let mut read: u32 = 0;
            unsafe {
                WinHttpReadData(
                    request.get(),
                    chunk.as_mut_ptr().cast::<c_void>(),
                    chunk.len() as u32,
                    &mut read,
                )
                .map_err(|_| Error::new("Download interrupted — use Go to Release."))?;
            }
            if read == 0 {
                break;
            }
            downloaded = downloaded.saturating_add(u64::from(read));
            if downloaded > MAX_INSTALLER_BYTES {
                return Err(Error::new("Installer exceeds maximum allowed size."));
            }
            let slice = &chunk[..read as usize];
            file.write_all(slice)
                .map_err(|_| Error::new("Could not write downloaded chunk."))?;
            hasher.update(slice);
            on_progress(downloaded, total_bytes);
        }
        file.flush()
            .map_err(|_| Error::new("Could not flush downloaded installer."))?;
        Ok(())
    })();

    drop(file);
    if let Err(err) = read_result {
        let _ = std::fs::remove_file(&part_path);
        return Err(err);
    }

    let actual_sha = hasher.finish_hex();
    if !actual_sha.eq_ignore_ascii_case(&expected_sha) {
        let _ = std::fs::remove_file(&part_path);
        return Err(Error::new(
            "Checksum verification failed — use Go to Release.",
        ));
    }

    if final_path.exists() {
        let _ = std::fs::remove_file(&final_path);
    }
    std::fs::rename(&part_path, &final_path)
        .map_err(|_| Error::new("Could not finalize verified installer file."))?;
    Ok(final_path)
}

/// Launches a downloaded verified installer, optionally requesting `--auto-update`.
pub fn launch_downloaded_installer(hwnd: Option<HWND>, path: &Path, auto_update: bool) -> bool {
    let op = to_wide("open");
    let target = to_wide(&path.to_string_lossy());
    let params_w = if auto_update {
        Some(to_wide("--auto-update"))
    } else {
        None
    };
    let dir_w = path.parent().map(|p| to_wide(&p.to_string_lossy()));
    let res = unsafe {
        ShellExecuteW(
            hwnd,
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            params_w.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            dir_w.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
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

    #[test]
    fn download_verified_installer_streams_and_verifies_sha256_against_local_server() {
        use std::io::Read;
        use std::net::TcpListener;

        let payload = b"MZ-synthetic-setup-payload-for-sha256-test".to_vec();
        let good_sha = litewall_core::updates::sha256_hex(&payload);
        let sums = format!("{good_sha}  Test-Setup.exe\n");

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let payload_srv = payload.clone();
        let sums_srv = sums.clone();
        let server = std::thread::spawn(move || {
            for _ in 0..3 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut req = [0u8; 1024];
                let n = stream.read(&mut req).unwrap_or(0);
                let head = String::from_utf8_lossy(&req[..n]);
                let (ctype, body): (&str, &[u8]) = if head.starts_with("GET /SHA256SUMS.txt") {
                    ("text/plain", sums_srv.as_bytes())
                } else {
                    ("application/octet-stream", &payload_srv)
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        });

        // 1. Valid checksum resolved from SHA256SUMS.txt succeeds.
        let mut progress_calls = 0usize;
        let info_ok = UpdateInfo {
            version: "4.0.1".into(),
            url: "https://github.com/HM-dev3/lite-wallpaper/releases/tag/v4.0.1".into(),
            notes: "test".into(),
            details: vec![],
            installer_url: format!("http://127.0.0.1:{port}/Test-Setup.exe"),
            installer_name: "Test-Setup.exe".into(),
            installer_sha256: String::new(),
            checksums_url: format!("http://127.0.0.1:{port}/SHA256SUMS.txt"),
        };
        let path = download_verified_installer(&info_ok, true, |dl, tot| {
            assert!(dl <= tot);
            progress_calls += 1;
        })
        .expect("verified download");
        assert!(progress_calls >= 1);
        assert_eq!(std::fs::read(&path).unwrap(), payload);
        let _ = std::fs::remove_file(&path);

        // 2. Bad checksum fails and deletes .part file cleanly.
        let info_bad = UpdateInfo {
            installer_sha256: "0".repeat(64),
            ..info_ok
        };
        let err = download_verified_installer(&info_bad, true, |_, _| {}).unwrap_err();
        assert!(err.to_string().contains("Checksum verification failed"));
        let part = std::env::temp_dir()
            .join("LiteWallpaper-Update")
            .join("Test-Setup.exe.part");
        assert!(!part.exists());

        let _ = server.join();
    }
}
