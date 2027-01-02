//! Native Windows 11/10 real-time Notification Interceptor, Downloads Watcher,
//! Live Call Detector, and Zero-Flash Bottom-Right Toast Suppression Engine.
//!
//! Architecture:
//! - Loads `winsqlite3.dll` dynamically via `LoadLibraryW` + `GetProcAddress` (zero
//!   forbidden static PE imports).
//! - Watches `%LOCALAPPDATA%\Microsoft\Windows\Notifications` via
//!   `FindFirstChangeNotificationW` (0% idle CPU) to ingest new `Type = 'toast'` rows
//!   from `wpndatabase.db` within ~40 ms.
//! - Parses real Toast XML (`ToastGeneric`, `ToastText02`, WhatsApp, Discord, Teams,
//!   incomingCall, reminders, progress) into typed `IslandNotification` records with
//!   sender/app avatar loading and AUMID activation.
//! - Installs an out-of-context `SetWinEventHook` that immediately cloaks Windows's
//!   bottom-right `"New notification"` popup `CoreWindow` (while leaving `Win+N`
//!   Notification Center completely untouched!) and cleanly uncloaks every tracked
//!   HWND on disable or drop.
//! - Watches `%USERPROFILE%\Downloads` for active partial downloads (`.crdownload`,
//!   `.part`, `.opdownload`, `.download`, `.tmp`) and measures live byte speed.

use crate::imaging::Still;
use crate::strings::to_wide;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{GUID, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FindCloseChangeNotification, FindFirstChangeNotificationW,
    FindNextChangeNotification, ReadFile, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, SetEvent,
    WaitForMultipleObjects, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{
    FOLDERID_AppsFolder, IShellItemImageFactory, SHCreateItemInKnownFolder, KF_FLAG_DEFAULT,
    SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, GetClassNameW, GetMessageW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostThreadMessageW,
    PostMessageW, SetForegroundWindow, SetWindowPos, ShowWindow,
    TranslateMessage, MSG, OBJID_WINDOW, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_QUIT,
};

const DWMWA_CLOAK: u32 = 13;
const DWMWA_CLOAKED: u32 = 14;
const EVENT_OBJECT_CREATE: u32 = 0x8000;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
const EVENT_OBJECT_NAMECHANGE: u32 = 0x800C;
const EVENT_OBJECT_UNCLOAKED: u32 = 0x8018;

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;
const SQLITE_OPEN_URI: c_int = 0x0000_0040;

const MAX_INBOX: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandNoticeKind {
    IncomingCall,
    Message,
    System,
    Standard,
}

#[derive(Clone)]
pub struct IslandNotification {
    pub id: i64,
    pub aumid: String,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub launch_args: String,
    pub avatar_path: Option<String>,
    pub icon: Option<Arc<Still>>,
    pub kind: IslandNoticeKind,
    pub received_at: Instant,
    pub unix_secs: u64,
}

impl std::fmt::Debug for IslandNotification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IslandNotification")
            .field("id", &self.id)
            .field("aumid", &self.aumid)
            .field("app_name", &self.app_name)
            .field("title", &self.title)
            .field("kind", &self.kind)
            .field("has_icon", &self.icon.is_some())
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DownloadStatus {
    pub active: bool,
    pub file_name: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: f64,
    pub updated_at: Instant,
}

pub struct NotificationEvents {
    pub new_toasts: Vec<IslandNotification>,
    pub inbox_seed: Option<Vec<IslandNotification>>,
    pub download: Option<DownloadStatus>,
}

// ---------- Dynamic winsqlite3.dll loader (zero forbidden static imports) ----------

type SqliteOpenV2 =
    unsafe extern "system" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
type SqliteCloseV2 = unsafe extern "system" fn(*mut c_void) -> c_int;
type SqliteBusyTimeout = unsafe extern "system" fn(*mut c_void, c_int) -> c_int;
type SqlitePrepareV2 = unsafe extern "system" fn(
    *mut c_void,
    *const c_char,
    c_int,
    *mut *mut c_void,
    *mut *const c_char,
) -> c_int;
type SqliteBindInt64 = unsafe extern "system" fn(*mut c_void, c_int, i64) -> c_int;
type SqliteStep = unsafe extern "system" fn(*mut c_void) -> c_int;
type SqliteFinalize = unsafe extern "system" fn(*mut c_void) -> c_int;
type SqliteColumnInt64 = unsafe extern "system" fn(*mut c_void, c_int) -> i64;
type SqliteColumnText = unsafe extern "system" fn(*mut c_void, c_int) -> *const u8;
type SqliteColumnBytes = unsafe extern "system" fn(*mut c_void, c_int) -> c_int;

struct WinSqlite {
    open_v2: SqliteOpenV2,
    close_v2: SqliteCloseV2,
    busy_timeout: SqliteBusyTimeout,
    prepare_v2: SqlitePrepareV2,
    bind_int64: SqliteBindInt64,
    step: SqliteStep,
    finalize: SqliteFinalize,
    column_int64: SqliteColumnInt64,
    column_text: SqliteColumnText,
    column_bytes: SqliteColumnBytes,
}

fn winsqlite() -> Option<&'static WinSqlite> {
    static API: OnceLock<Option<WinSqlite>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let dll = LoadLibraryW(windows::core::w!("winsqlite3.dll")).ok()?;
        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                let p = GetProcAddress(dll, PCSTR(concat!($name, "\0").as_ptr()))?;
                std::mem::transmute::<usize, $ty>(p as usize)
            }};
        }
        Some(WinSqlite {
            open_v2: sym!("sqlite3_open_v2", SqliteOpenV2),
            close_v2: sym!("sqlite3_close_v2", SqliteCloseV2),
            busy_timeout: sym!("sqlite3_busy_timeout", SqliteBusyTimeout),
            prepare_v2: sym!("sqlite3_prepare_v2", SqlitePrepareV2),
            bind_int64: sym!("sqlite3_bind_int64", SqliteBindInt64),
            step: sym!("sqlite3_step", SqliteStep),
            finalize: sym!("sqlite3_finalize", SqliteFinalize),
            column_int64: sym!("sqlite3_column_int64", SqliteColumnInt64),
            column_text: sym!("sqlite3_column_text", SqliteColumnText),
            column_bytes: sym!("sqlite3_column_bytes", SqliteColumnBytes),
        })
    })
    .as_ref()
}

// ---------- Pure-Rust Toast XML Parser ----------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedToastXml {
    pub scenario: String,
    pub launch: String,
    pub title: String,
    pub body: String,
    pub avatar_path: Option<String>,
    pub kind: Option<IslandNoticeKind>,
}

fn unescape_xml(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';').filter(|&i| i <= 10) {
            let ent = &after[..semi];
            match ent {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    if let Ok(cp) = u32::from_str_radix(&ent[2..], 16) {
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        }
                    }
                }
                _ if ent.starts_with('#') => {
                    if let Ok(cp) = ent[1..].parse::<u32>() {
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        }
                    }
                }
                _ => {
                    out.push('&');
                    out.push_str(ent);
                    out.push(';');
                }
            }
            rest = &after[semi + 1..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn extract_xml_attr(tag_attrs: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=");
    let mut search = tag_attrs;
    while let Some(pos) = search.find(&needle) {
        if pos > 0 {
            let prev = search.as_bytes()[pos - 1];
            if !prev.is_ascii_whitespace() {
                search = &search[pos + needle.len()..];
                continue;
            }
        }
        let val_part = search[pos + needle.len()..].trim_start();
        let quote = val_part.as_bytes().first().copied()?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        let inner = &val_part[1..];
        let end = inner.find(quote as char)?;
        return Some(unescape_xml(&inner[..end]));
    }
    None
}

pub fn parse_toast_xml(xml: &str, aumid: &str) -> ParsedToastXml {
    let mut out = ParsedToastXml::default();
    if let Some(t_start) = xml.find("<toast") {
        let rest = &xml[t_start + 6..];
        if let Some(t_end) = rest.find('>') {
            let attrs = &rest[..t_end];
            if let Some(sc) = extract_xml_attr(attrs, "scenario") {
                out.scenario = sc.trim().to_ascii_lowercase();
            }
            if let Some(l) = extract_xml_attr(attrs, "launch") {
                out.launch = l;
            }
        }
    }

    let mut texts: Vec<String> = Vec::new();
    let mut scan = xml;
    while let Some(idx) = scan.find("<text") {
        let after = &scan[idx + 5..];
        let Some(gt) = after.find('>') else {
            break;
        };
        // Skip self-closing `<text .../>` or tags like `<textarea`.
        if let Some(ch) = after.as_bytes().first() {
            if *ch != b'>' && !ch.is_ascii_whitespace() {
                scan = &after[gt + 1..];
                continue;
            }
        }
        let content_start = &after[gt + 1..];
        if after[..gt].trim_end().ends_with('/') {
            scan = content_start;
            continue;
        }
        let Some(close) = content_start.find("</text>") else {
            break;
        };
        let raw_text = &content_start[..close];
        let cleaned = unescape_xml(raw_text)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !cleaned.is_empty() {
            texts.push(cleaned);
        }
        scan = &content_start[close + 7..];
    }

    if let Some(first) = texts.first() {
        out.title = first.clone();
    }
    if texts.len() > 1 {
        out.body = texts[1..].join(" · ");
    }

    let mut img_scan = xml;
    let mut fallback_img: Option<String> = None;
    while let Some(idx) = img_scan.find("<image") {
        let after = &img_scan[idx + 6..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let attrs = &after[..gt];
        if let Some(src) = extract_xml_attr(attrs, "src") {
            let placement = extract_xml_attr(attrs, "placement")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let norm_src = src.strip_prefix("file:///").unwrap_or(&src).replace('/', "\\");
            let norm_src = norm_src.strip_prefix("file://").unwrap_or(&norm_src).to_string();
            if placement == "applogooverride" {
                out.avatar_path = Some(norm_src);
                break;
            } else if fallback_img.is_none() && !norm_src.is_empty() {
                fallback_img = Some(norm_src);
            }
        }
        img_scan = &after[gt + 1..];
    }
    if out.avatar_path.is_none() {
        out.avatar_path = fallback_img;
    }

    out.kind = Some(classify_toast_kind(&out.scenario, aumid, &out.title, &out.body));
    out
}

pub fn classify_toast_kind(scenario: &str, aumid: &str, title: &str, body: &str) -> IslandNoticeKind {
    let sc = scenario.to_ascii_lowercase();
    let app = aumid.to_ascii_lowercase();
    let text_l = format!("{title} {body}").to_ascii_lowercase();
    if sc == "incomingcall"
        || text_l.contains("incoming call")
        || text_l.contains("voice call")
        || text_l.contains("video call")
        || text_l.contains("is calling")
    {
        return IslandNoticeKind::IncomingCall;
    }
    if app.contains("whatsapp")
        || app.contains("discord")
        || app.contains("telegram")
        || app.contains("slack")
        || app.contains("teams")
        || app.contains("signal")
        || app.contains("messenger")
        || app.contains("skype")
        || app.contains("messages")
        || app.contains("yourphone")
    {
        return IslandNoticeKind::Message;
    }
    if app.starts_with("windows.systemtoast")
        || app.contains("microsoft.windows.")
        || app.contains("security")
    {
        return IslandNoticeKind::System;
    }
    IslandNoticeKind::Standard
}

pub fn friendly_app_name(aumid: &str) -> String {
    let lower = aumid.to_ascii_lowercase();
    if lower.contains("whatsapp") {
        return "WhatsApp".into();
    }
    if lower.contains("discord") {
        return "Discord".into();
    }
    if lower.contains("telegram") {
        return "Telegram".into();
    }
    if lower.contains("t3code") {
        return "T3 Code".into();
    }
    if lower.contains("slack") {
        return "Slack".into();
    }
    if lower.contains("teams") {
        return "Teams".into();
    }
    if lower.contains("zoom") {
        return "Zoom".into();
    }
    if lower.contains("chrome") {
        return "Chrome".into();
    }
    if lower.contains("msedge") || lower.contains("edge") {
        return "Edge".into();
    }
    if lower.contains("brave") {
        return "Brave".into();
    }
    if lower.contains("firefox") {
        return "Firefox".into();
    }
    if lower.contains("codex") {
        return "Codex".into();
    }
    if lower.contains("qoder") {
        return "Qoder".into();
    }
    if lower.contains("autoplay") {
        return "Device".into();
    }
    if lower.contains("powershell") {
        return "PowerShell".into();
    }
    let trimmed = aumid.split('!').next().unwrap_or(aumid);
    let trimmed = trimmed.split('_').next().unwrap_or(trimmed);
    let tail = trimmed.rsplit('.').next().unwrap_or(trimmed);
    let clean = tail.trim_end_matches("Desktop").trim_end_matches("App");
    let chosen = if clean.len() >= 2 { clean } else { tail };
    let mut chars = chosen.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
        None => "App".into(),
    }
}

pub fn is_communication_app_name(exe_or_aumid: &str) -> bool {
    let l = exe_or_aumid.to_ascii_lowercase();
    [
        "discord", "whatsapp", "teams", "zoom", "slack", "skype", "telegram", "signal", "meet",
        "facetime",
    ]
    .iter()
    .any(|k| l.contains(k))
}

fn wpndb_dir() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(local).join("Microsoft").join("Windows").join("Notifications"))
}

fn percent_encode_uri_path(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let mut out = String::with_capacity(s.len() + 16);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'/' | b':' => {
                out.push(b as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

fn immutable_sqlite_uri(db_path: &Path) -> String {
    format!(
        "file:///{}?mode=ro&immutable=1",
        percent_encode_uri_path(db_path)
    )
}

fn query_toast_rows(db_path: &Path, after_id: i64, limit: i64) -> Vec<(i64, String, String, u64)> {
    let Some(api) = winsqlite() else {
        return Vec::new();
    };
    let mut db: *mut c_void = std::ptr::null_mut();
    let plain_path = CString::new(db_path.to_string_lossy().as_bytes()).ok();
    let mut rc = -1;
    if let Some(ref p_c) = plain_path {
        rc = unsafe {
            (api.open_v2)(p_c.as_ptr(), &mut db, SQLITE_OPEN_READONLY, std::ptr::null())
        };
    }
    if rc != SQLITE_OK || db.is_null() {
        if !db.is_null() {
            unsafe {
                (api.close_v2)(db);
            }
            db = std::ptr::null_mut();
        }
        // Fallback: open with immutable=1 URI if WAL is transiently exclusive.
        let uri_imm = immutable_sqlite_uri(db_path);
        let Ok(uri_imm_c) = CString::new(uri_imm) else {
            return Vec::new();
        };
        let rc2 = unsafe {
            (api.open_v2)(
                uri_imm_c.as_ptr(),
                &mut db,
                SQLITE_OPEN_READONLY | SQLITE_OPEN_URI,
                std::ptr::null(),
            )
        };
        if rc2 != SQLITE_OK || db.is_null() {
            if !db.is_null() {
                unsafe {
                    (api.close_v2)(db);
                }
            }
            return Vec::new();
        }
    }
    unsafe {
        (api.busy_timeout)(db, 150);
    }
    let sql = if after_id >= 0 {
        c"SELECT n.Id, COALESCE(h.PrimaryId, ''), CAST(n.Payload AS TEXT), COALESCE(n.ArrivalTime, 0) FROM Notification n LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId WHERE n.Type = 'toast' AND n.Id > ?1 ORDER BY n.Id ASC LIMIT ?2"
    } else {
        c"SELECT n.Id, COALESCE(h.PrimaryId, ''), CAST(n.Payload AS TEXT), COALESCE(n.ArrivalTime, 0) FROM Notification n LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId WHERE n.Type = 'toast' ORDER BY n.Id DESC LIMIT ?1"
    };
    let mut stmt: *mut c_void = std::ptr::null_mut();
    let prep = unsafe {
        (api.prepare_v2)(db, sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut())
    };
    let mut rows = Vec::new();
    if prep == SQLITE_OK && !stmt.is_null() {
        unsafe {
            if after_id >= 0 {
                (api.bind_int64)(stmt, 1, after_id);
                (api.bind_int64)(stmt, 2, limit);
            } else {
                (api.bind_int64)(stmt, 1, limit);
            }
            while (api.step)(stmt) == SQLITE_ROW {
                let id = (api.column_int64)(stmt, 0);
                let read_str = |col: c_int| -> String {
                    let p = (api.column_text)(stmt, col);
                    let n = (api.column_bytes)(stmt, col);
                    if p.is_null() || n <= 0 {
                        String::new()
                    } else {
                        let slice = std::slice::from_raw_parts(p, n as usize);
                        String::from_utf8_lossy(slice).into_owned()
                    }
                };
                let aumid = read_str(1);
                let payload = read_str(2);
                let ft_100ns = (api.column_int64)(stmt, 3).max(0) as u64;
                // Windows FILETIME (1601) -> Unix epoch seconds.
                let unix_secs = ft_100ns
                    .checked_div(10_000_000)
                    .and_then(|s| s.checked_sub(11_644_473_600))
                    .unwrap_or(0);
                if !payload.is_empty() {
                    rows.push((id, aumid, payload, unix_secs));
                }
            }
            (api.finalize)(stmt);
        }
    }
    unsafe {
        (api.close_v2)(db);
    }
    rows
}

fn hbitmap_to_still(hbmp: HBITMAP, target_size: i32) -> Option<Still> {
    if hbmp.0.is_null() {
        return None;
    }
    unsafe {
        let mut bm = windows::Win32::Graphics::Gdi::BITMAP::default();
        if windows::Win32::Graphics::Gdi::GetObjectW(
            HGDIOBJ(hbmp.0),
            std::mem::size_of::<windows::Win32::Graphics::Gdi::BITMAP>() as i32,
            Some((&mut bm as *mut windows::Win32::Graphics::Gdi::BITMAP).cast()),
        ) == 0
        {
            return None;
        }
        let w = bm.bmWidth.clamp(1, target_size.max(64));
        let h = bm.bmHeight.abs().clamp(1, target_size.max(64));
        let hdc = GetDC(None);
        if hdc.0.is_null() {
            return None;
        }
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let got = GetDIBits(
            hdc,
            hbmp,
            0,
            h as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut bi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, hdc);
        if got == 0 {
            return None;
        }
        // Ensure BGRA pixels have premultiplied alpha when all alpha bytes are zero.
        let any_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
        if !any_alpha {
            for px in pixels.chunks_exact_mut(4) {
                if px[0] != 0 || px[1] != 0 || px[2] != 0 {
                    px[3] = 255;
                }
            }
        }
        Some(Still::new_premultiplied(w as u32, h as u32, pixels))
    }
}

fn load_aumid_icon(aumid: &str) -> Option<Arc<Still>> {
    if aumid.is_empty() {
        return None;
    }
    let w_aumid = to_wide(aumid);
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemInKnownFolder(
            &FOLDERID_AppsFolder,
            KF_FLAG_DEFAULT,
            PCWSTR(w_aumid.as_ptr()),
        )
        .ok()?;
        let sz = windows::Win32::Foundation::SIZE { cx: 48, cy: 48 };
        let hbmp = factory
            .GetImage(sz, SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY)
            .ok()?;
        let still = hbitmap_to_still(hbmp, 48).map(Arc::new);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        still
    }
}

fn load_notice_icon(
    aumid: &str,
    avatar_path: Option<&str>,
    cache: &mut HashMap<String, Option<Arc<Still>>>,
) -> Option<Arc<Still>> {
    if let Some(p) = avatar_path {
        let clean = p.trim();
        if !clean.is_empty() && Path::new(clean).is_file() {
            if let Ok(still) = crate::imaging::read_still(Path::new(clean), 64, 64) {
                return Some(Arc::new(still));
            }
        }
    }
    if let Some(cached) = cache.get(aumid) {
        return cached.clone();
    }
    let loaded = load_aumid_icon(aumid);
    if cache.len() > 64 {
        cache.clear();
    }
    cache.insert(aumid.to_string(), loaded.clone());
    loaded
}

fn build_notice(
    id: i64,
    aumid: String,
    payload: &str,
    unix_secs: u64,
    icon_cache: &mut HashMap<String, Option<Arc<Still>>>,
) -> Option<IslandNotification> {
    let parsed = parse_toast_xml(payload, &aumid);
    if parsed.title.is_empty() && parsed.body.is_empty() {
        return None;
    }
    let app_name = friendly_app_name(&aumid);
    let title = if parsed.title.is_empty() {
        app_name.clone()
    } else {
        parsed.title
    };
    let icon = load_notice_icon(&aumid, parsed.avatar_path.as_deref(), icon_cache);
    Some(IslandNotification {
        id,
        aumid,
        app_name,
        title,
        body: parsed.body,
        launch_args: parsed.launch,
        avatar_path: parsed.avatar_path,
        icon,
        kind: parsed.kind.unwrap_or(IslandNoticeKind::Standard),
        received_at: Instant::now(),
        unix_secs,
    })
}

/// Activates/focuses the source app for an intercepted notification.
pub fn activate_notification_app(aumid: &str, launch_args: &str) -> bool {
    // 1. Try modern Win32 `IApplicationActivationManager::ActivateApplication`.
    const CLSID_APP_ACT_MGR: GUID = GUID::from_u128(0x45BA127D_10A8_46EA_8AB7_56EA9078943C);
    const IID_APP_ACT_MGR: GUID = GUID::from_u128(0x2E941141_7F97_4756_BA1D_9DECDE894A3D);
    if !aumid.is_empty() {
        let activated = unsafe {
            let mgr_res: windows::core::Result<windows::core::IUnknown> =
                CoCreateInstance(&CLSID_APP_ACT_MGR, None, CLSCTX_ALL);
            if let Ok(unk) = mgr_res {
                use windows::core::Interface;
                let mut mgr_ptr: *mut c_void = std::ptr::null_mut();
                let qi = (*(unk.as_raw() as *const *const usize)).add(0);
                let qi_fn: unsafe extern "system" fn(
                    *mut c_void,
                    *const GUID,
                    *mut *mut c_void,
                ) -> windows::core::HRESULT = std::mem::transmute_copy(&*qi);
                if qi_fn(unk.as_raw(), &IID_APP_ACT_MGR, &mut mgr_ptr).is_ok()
                    && !mgr_ptr.is_null()
                {
                    let vtbl = *(mgr_ptr as *const *const usize);
                    // Slot 3: ActivateApplication(appUserModelId, arguments, options, processId)
                    let act_fn: unsafe extern "system" fn(
                        *mut c_void,
                        PCWSTR,
                        PCWSTR,
                        u32,
                        *mut u32,
                    ) -> windows::core::HRESULT = std::mem::transmute_copy(&*vtbl.add(3));
                    let rel_fn: unsafe extern "system" fn(*mut c_void) -> u32 =
                        std::mem::transmute_copy(&*vtbl.add(2));
                    let w_id = to_wide(aumid);
                    let w_args = to_wide(launch_args);
                    let mut pid = 0u32;
                    let hr = act_fn(
                        mgr_ptr,
                        PCWSTR(w_id.as_ptr()),
                        if launch_args.is_empty() {
                            PCWSTR::null()
                        } else {
                            PCWSTR(w_args.as_ptr())
                        },
                        0,
                        &mut pid,
                    );
                    let _ = rel_fn(mgr_ptr);
                    hr.is_ok()
                } else {
                    false
                }
            } else {
                false
            }
        };
        if activated {
            return true;
        }
    }
    // 2. Fallback: bring an existing window matching the app name to the foreground.
    focus_window_by_name(&friendly_app_name(aumid))
}

pub fn focus_window_by_name(needle: &str) -> bool {
    let target = needle.trim().to_ascii_lowercase();
    if target.len() < 2 {
        return false;
    }
    struct Ctx<'a> {
        target: &'a str,
        found: HWND,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> windows::core::BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx<'_>);
        if !IsWindowVisible(hwnd).as_bool() {
            return true.into();
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let proc_name = process_exe_basename(pid).to_ascii_lowercase();
        let mut title_buf = [0u16; 128];
        let tlen = GetWindowTextW(hwnd, &mut title_buf);
        let title = String::from_utf16_lossy(&title_buf[..tlen.max(0) as usize]).to_ascii_lowercase();
        if proc_name.contains(ctx.target) || title.contains(ctx.target) {
            ctx.found = hwnd;
            return false.into();
        }
        true.into()
    }
    let mut ctx = Ctx {
        target: &target,
        found: HWND::default(),
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM((&mut ctx as *mut Ctx<'_>) as isize));
        if !ctx.found.0.is_null() {
            if IsIconic(ctx.found).as_bool() {
                let _ = ShowWindow(ctx.found, SW_RESTORE);
            }
            let _ = SetForegroundWindow(ctx.found);
            return true;
        }
    }
    false
}

fn process_exe_basename(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(h);
        if !ok || len == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        full.rsplit(['\\', '/']).next().unwrap_or(&full).to_string()
    }
}

// ---------- Zero-Flash Bottom-Right Windows Toast Cloaker ----------

struct CloakState {
    enabled: AtomicBool,
    cloaked: Mutex<HashMap<isize, RECT>>,
    last_poke: Mutex<HashMap<isize, Instant>>,
    stop: AtomicBool,
    thread_id: Mutex<u32>,
    poke_event: AtomicIsize,
    resync_pending: AtomicBool,
    hooked_pids: Mutex<HashSet<u32>>,
}

const WM_RESYNC_TOAST_HOOKS: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 17;

static GLOBAL_CLOAK: OnceLock<Arc<CloakState>> = OnceLock::new();

fn global_cloak() -> &'static Arc<CloakState> {
    GLOBAL_CLOAK.get_or_init(|| {
        Arc::new(CloakState {
            enabled: AtomicBool::new(false),
            cloaked: Mutex::new(HashMap::new()),
            last_poke: Mutex::new(HashMap::new()),
            stop: AtomicBool::new(false),
            thread_id: Mutex::new(0),
            poke_event: AtomicIsize::new(0),
            resync_pending: AtomicBool::new(false),
            hooked_pids: Mutex::new(HashSet::new()),
        })
    })
}

pub fn is_native_toast_banner_window(proc_base: &str, class_name: &str, title: &str) -> bool {
    let p = proc_base.to_ascii_lowercase();
    if p != "shellexperiencehost.exe" && p != "shellhost.exe" {
        return false;
    }
    if class_name != "Windows.UI.Core.CoreWindow" {
        return false;
    }
    let t = title.to_ascii_lowercase();
    // Never touch Win+N Notification Center, Control Center, Calendar, or DesktopWindowXamlSource.
    if t.contains("notification center")
        || t.contains("control center")
        || t.contains("quick settings")
        || t.contains("desktopwindowxamlsource")
        || t.contains("calendar")
    {
        return false;
    }
    t == "new notification" || t.contains("new notification") || t.contains("toast") || t == "notification"
}

pub fn is_native_toast_banner_rect(
    proc_base: &str,
    class_name: &str,
    title: &str,
    rect: RECT,
    work: RECT,
    dpi: u32,
) -> bool {
    if is_native_toast_banner_window(proc_base, class_name, title) {
        return true;
    }
    let p = proc_base.to_ascii_lowercase();
    if p != "shellexperiencehost.exe" && p != "shellhost.exe" {
        return false;
    }
    if class_name != "Windows.UI.Core.CoreWindow" {
        return false;
    }
    let t = title.to_ascii_lowercase();
    if t.contains("notification center")
        || t.contains("control center")
        || t.contains("quick settings")
        || t.contains("desktopwindowxamlsource")
        || t.contains("calendar")
    {
        return false;
    }
    let scale = dpi.max(96) as f32 / 96.0;
    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    let work_h = (work.bottom - work.top).max(1);
    let w_dip = w as f32 / scale;
    let h_dip = h as f32 / scale;
    // Locale-agnostic fallback: single toast banner sits near bottom-right of work area and is
    // strictly shorter than Quick Settings (~380-480 DIP) and Notification Center (>550 DIP).
    (220.0..=560.0).contains(&w_dip)
        && (50.0..=280.0).contains(&h_dip)
        && h * 100 <= work_h * 45
        && rect.right >= work.right - (80.0 * scale) as i32
        && rect.right <= work.right + (40.0 * scale) as i32
        && rect.bottom >= work.bottom - (180.0 * scale) as i32
        && rect.bottom <= work.bottom + (40.0 * scale) as i32
}

fn shell_toast_host_pids() -> HashSet<u32> {
    let mut pids = HashSet::new();
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return pids;
    };
    let mut pe = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut ok = unsafe { Process32FirstW(snap, &mut pe) }.is_ok();
    while ok {
        let len = pe
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(pe.szExeFile.len());
        let name = String::from_utf16_lossy(&pe.szExeFile[..len]).to_ascii_lowercase();
        if name == "shellexperiencehost.exe" || name == "shellhost.exe" {
            pids.insert(pe.th32ProcessID);
        }
        ok = unsafe { Process32NextW(snap, &mut pe) }.is_ok();
    }
    unsafe {
        let _ = CloseHandle(snap);
    }
    pids
}

unsafe fn resync_toast_pid_hooks(pid_hooks: &mut HashMap<u32, HWINEVENTHOOK>) {
    let live = shell_toast_host_pids();
    let stale: Vec<u32> = pid_hooks
        .keys()
        .copied()
        .filter(|pid| !live.contains(pid))
        .collect();
    for pid in stale {
        if let Some(h) = pid_hooks.remove(&pid) {
            if !h.0.is_null() {
                let _ = UnhookWinEvent(h);
            }
        }
    }
    for pid in &live {
        if pid_hooks.contains_key(pid) {
            continue;
        }
        let h = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_NAMECHANGE,
            None,
            Some(toast_win_event_proc),
            *pid,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if !h.0.is_null() {
            pid_hooks.insert(*pid, h);
        }
    }
    if let Ok(mut set) = global_cloak().hooked_pids.lock() {
        *set = pid_hooks.keys().copied().collect();
    }
}

unsafe fn cloak_toast_hwnd(hwnd: HWND) {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == GetCurrentProcessId() {
        return;
    }
    let mut cls_buf = [0u16; 64];
    let clen = GetClassNameW(hwnd, &mut cls_buf);
    if clen <= 0 {
        return;
    }
    const CORE_WINDOW: &[u16] = &[
        b'W' as u16, b'i' as u16, b'n' as u16, b'd' as u16, b'o' as u16, b'w' as u16, b's' as u16,
        b'.' as u16, b'U' as u16, b'I' as u16, b'.' as u16, b'C' as u16, b'o' as u16, b'r' as u16,
        b'e' as u16, b'.' as u16, b'C' as u16, b'o' as u16, b'r' as u16, b'e' as u16, b'W' as u16,
        b'i' as u16, b'n' as u16, b'd' as u16, b'o' as u16, b'w' as u16,
    ];
    if &cls_buf[..clen as usize] != CORE_WINDOW {
        return;
    }
    let cls = "Windows.UI.Core.CoreWindow";
    let mut title_buf = [0u16; 128];
    let tlen = GetWindowTextW(hwnd, &mut title_buf);
    let title = String::from_utf16_lossy(&title_buf[..tlen.max(0) as usize]);
    let proc_base = process_exe_basename(pid);
    let proc_lc = proc_base.to_ascii_lowercase();
    if (proc_lc == "shellexperiencehost.exe" || proc_lc == "shellhost.exe")
        && global_cloak()
            .hooked_pids
            .lock()
            .is_ok_and(|set| !set.contains(&pid))
        && !global_cloak().resync_pending.swap(true, Ordering::AcqRel)
    {
        if let Ok(t) = global_cloak().thread_id.lock() {
            if *t != 0 {
                let _ = PostThreadMessageW(*t, WM_RESYNC_TOAST_HOOKS, WPARAM(0), LPARAM(0));
            }
        }
    }
    let mut orig_rect = RECT::default();
    let _ = GetWindowRect(hwnd, &mut orig_rect);
    let mut work = orig_rect;
    let mon = windows::Win32::Graphics::Gdi::MonitorFromWindow(
        hwnd,
        windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
    );
    let mut mi = windows::Win32::Graphics::Gdi::MONITORINFO {
        cbSize: std::mem::size_of::<windows::Win32::Graphics::Gdi::MONITORINFO>() as u32,
        ..Default::default()
    };
    if windows::Win32::Graphics::Gdi::GetMonitorInfoW(mon, &mut mi).as_bool() {
        work = mi.rcWork;
    }
    let dpi = crate::dpi::dpi_for_window(hwnd).max(96);
    if !is_native_toast_banner_rect(&proc_base, cls, &title, orig_rect, work, dpi) {
        return;
    }
    let mut cloaked_val: u32 = 0;
    let _ = DwmGetWindowAttribute(
        hwnd,
        windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(DWMWA_CLOAKED as i32),
        (&mut cloaked_val as *mut u32).cast(),
        4,
    );
    let onscreen = orig_rect.left > -16000 || orig_rect.top > -16000;
    if cloaked_val != 0 && !onscreen {
        // Already cloaked and parked offscreen; avoid SetWindowPos recursion.
        return;
    }
    if onscreen {
        if let Ok(mut map) = global_cloak().cloaked.lock() {
            map.entry(hwnd.0 as isize).or_insert(orig_rect);
        }
    }
    if cloaked_val == 0 {
        let cloak_on: u32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(DWMWA_CLOAK as i32),
            (&cloak_on as *const u32).cast(),
            4,
        );
    }
    if onscreen {
        let _ = SetWindowPos(
            hwnd,
            None,
            -32000,
            -32000,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    let now = Instant::now();
    let should_poke = global_cloak()
        .last_poke
        .lock()
        .map(|mut m| {
            let key = hwnd.0 as isize;
            if m.get(&key)
                .is_none_or(|prev| now.saturating_duration_since(*prev) >= Duration::from_millis(150))
            {
                m.insert(key, now);
                true
            } else {
                false
            }
        })
        .unwrap_or(false);
    if should_poke {
        let poke = global_cloak().poke_event.load(Ordering::Acquire);
        if poke != 0 {
            let _ = SetEvent(windows::Win32::Foundation::HANDLE(poke as *mut c_void));
        }
    }
}

unsafe fn sweep_existing_toasts() {
    unsafe extern "system" fn cb(hwnd: HWND, _lp: LPARAM) -> windows::core::BOOL {
        if !hwnd.0.is_null() && global_cloak().enabled.load(Ordering::Acquire) {
            cloak_toast_hwnd(hwnd);
        }
        true.into()
    }
    let _ = EnumWindows(Some(cb), LPARAM(0));
}

unsafe fn uncloak_all_toasts() {
    let entries: Vec<(isize, RECT)> = global_cloak()
        .cloaked
        .lock()
        .map(|mut m| m.drain().collect())
        .unwrap_or_default();
    if let Ok(mut lp) = global_cloak().last_poke.lock() {
        lp.clear();
    }
    let cloak_off: u32 = 0;
    for (raw, rect) in entries {
        let hwnd = HWND(raw as *mut c_void);
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(DWMWA_CLOAK as i32),
                (&cloak_off as *const u32).cast(),
                4,
            );
            if rect.left > -16000 && rect.top > -16000 {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    rect.left,
                    rect.top,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

unsafe extern "system" fn toast_win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object != OBJID_WINDOW.0 || hwnd.0.is_null() {
        return;
    }
    if event == EVENT_OBJECT_DESTROY {
        if let Ok(mut m) = global_cloak().cloaked.lock() {
            m.remove(&(hwnd.0 as isize));
        }
        if let Ok(mut lp) = global_cloak().last_poke.lock() {
            lp.remove(&(hwnd.0 as isize));
        }
        return;
    }
    if !global_cloak().enabled.load(Ordering::Acquire) {
        return;
    }
    cloak_toast_hwnd(hwnd);
}

// ---------- Downloads Folder Watcher ----------

fn downloads_dir() -> Option<PathBuf> {
    let prof = std::env::var_os("USERPROFILE")?;
    let p = PathBuf::from(prof).join("Downloads");
    p.is_dir().then_some(p)
}

pub fn is_partial_download_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    [".crdownload", ".part", ".opdownload", ".download", ".partial"]
        .iter()
        .any(|ext| l.ends_with(ext))
}

pub fn clean_download_display_name(name: &str) -> String {
    let mut s = name;
    for ext in [".crdownload", ".part", ".opdownload", ".download", ".partial"] {
        if s.len() > ext.len() && s[s.len() - ext.len()..].eq_ignore_ascii_case(ext) {
            s = &s[..s.len() - ext.len()];
            break;
        }
    }
    s.to_string()
}

fn scan_active_download(
    dir: &Path,
    prev_sizes: &mut HashMap<String, (u64, Instant)>,
) -> Option<DownloadStatus> {
    let now = Instant::now();
    let entries = std::fs::read_dir(dir).ok()?;
    let mut seen = HashSet::new();
    let mut best: Option<DownloadStatus> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_partial_download_name(&name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        // Ignore stale abandoned partial files older than 3 minutes.
        if modified.elapsed().unwrap_or(Duration::MAX) > Duration::from_secs(180) {
            continue;
        }
        let size = meta.len();
        seen.insert(name.clone());
        let speed_bps = match prev_sizes.get(&name) {
            Some(&(prev_sz, prev_t)) => {
                let dt = now.saturating_duration_since(prev_t).as_secs_f64();
                if dt > 0.1 && size >= prev_sz {
                    (size - prev_sz) as f64 / dt
                } else {
                    0.0
                }
            }
            None => 0.0,
        };
        prev_sizes.insert(name.clone(), (size, now));
        let clean = clean_download_display_name(&name);
        let cand = DownloadStatus {
            active: true,
            file_name: clean,
            downloaded_bytes: size,
            total_bytes: None,
            speed_bps,
            updated_at: now,
        };
        if best
            .as_ref()
            .is_none_or(|b| cand.speed_bps > b.speed_bps || cand.downloaded_bytes > b.downloaded_bytes)
        {
            best = Some(cand);
        }
    }
    prev_sizes.retain(|k, _| seen.contains(k));
    best
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct WpnChangeStamp {
    shm_hdr: [u8; 32],
    db_len: u64,
    db_mtime_ns: u128,
    wal_len: u64,
}

fn read_wpn_change_stamp(db_dir: &Path) -> WpnChangeStamp {
    let mut stamp = WpnChangeStamp::default();
    let shm_path = db_dir.join("wpndatabase.db-shm");
    let shm_w = to_wide(&shm_path.to_string_lossy());
    unsafe {
        if let Ok(h) = CreateFileW(
            PCWSTR(shm_w.as_ptr()),
            FILE_GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        ) {
            let mut read = 0u32;
            let _ = ReadFile(h, Some(&mut stamp.shm_hdr), Some(&mut read), None);
            let _ = CloseHandle(h);
        }
    }
    if let Ok(meta) = std::fs::metadata(db_dir.join("wpndatabase.db")) {
        stamp.db_len = meta.len();
        stamp.db_mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
    }
    if let Ok(meta) = std::fs::metadata(db_dir.join("wpndatabase.db-wal")) {
        stamp.wal_len = meta.len();
    }
    stamp
}

// ---------- NotificationMonitor Controller ----------

pub struct NotificationMonitor {
    rx_queue: Arc<Mutex<VecDeque<IslandNotification>>>,
    inbox_seed: Arc<Mutex<Option<Vec<IslandNotification>>>>,
    download_slot: Arc<Mutex<Option<Option<DownloadStatus>>>>,
    stop: Arc<AtomicBool>,
    wake_event: isize,
    poke_event: isize,
    wake_hwnd: Arc<AtomicIsize>,
    wake_msg: Arc<AtomicU32>,
    db_thread: Option<std::thread::JoinHandle<()>>,
    cloak_thread: Option<std::thread::JoinHandle<()>>,
    suppress_active: bool,
}

impl Default for NotificationMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationMonitor {
    pub fn new() -> Self {
        Self {
            rx_queue: Arc::new(Mutex::new(VecDeque::new())),
            inbox_seed: Arc::new(Mutex::new(None)),
            download_slot: Arc::new(Mutex::new(None)),
            stop: Arc::new(AtomicBool::new(false)),
            wake_event: 0,
            poke_event: 0,
            wake_hwnd: Arc::new(AtomicIsize::new(0)),
            wake_msg: Arc::new(AtomicU32::new(0)),
            db_thread: None,
            cloak_thread: None,
            suppress_active: false,
        }
    }

    pub fn set_wake_target(&mut self, hwnd: HWND, msg: u32) {
        self.wake_hwnd.store(hwnd.0 as isize, Ordering::Release);
        self.wake_msg.store(msg, Ordering::Release);
    }

    pub fn sync_enabled(&mut self, enable_monitor: bool, suppress_native_toasts: bool) {
        if enable_monitor && self.db_thread.is_none() {
            self.start_db_watcher();
        } else if !enable_monitor && self.db_thread.is_some() {
            self.stop_all();
            return;
        }
        if suppress_native_toasts != self.suppress_active {
            self.suppress_active = suppress_native_toasts;
            global_cloak()
                .enabled
                .store(suppress_native_toasts, Ordering::Release);
            if suppress_native_toasts {
                if self.cloak_thread.is_none() {
                    self.start_cloak_hook();
                } else {
                    unsafe { sweep_existing_toasts(); }
                }
            } else {
                unsafe { uncloak_all_toasts(); }
            }
        }
    }

    pub fn drain(&self) -> NotificationEvents {
        let new_toasts = self
            .rx_queue
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default();
        let inbox_seed = self.inbox_seed.lock().ok().and_then(|mut s| s.take());
        let download = self
            .download_slot
            .lock()
            .ok()
            .and_then(|mut d| d.take())
            .flatten();
        NotificationEvents {
            new_toasts,
            inbox_seed,
            download,
        }
    }

    fn start_db_watcher(&mut self) {
        self.stop.store(false, Ordering::Release);
        let ev = unsafe { CreateEventW(None, false, false, None) }.ok();
        let ev_raw = ev.map(|h| h.0 as isize).unwrap_or(0);
        self.wake_event = ev_raw;
        let poke_ev = unsafe { CreateEventW(None, false, false, None) }.ok();
        let poke_raw = poke_ev.map(|h| h.0 as isize).unwrap_or(0);
        self.poke_event = poke_raw;
        global_cloak().poke_event.store(poke_raw, Ordering::Release);

        let stop = Arc::clone(&self.stop);
        let rx_queue = Arc::clone(&self.rx_queue);
        let inbox_seed = Arc::clone(&self.inbox_seed);
        let download_slot = Arc::clone(&self.download_slot);
        let whwnd = Arc::clone(&self.wake_hwnd);
        let wmsg = Arc::clone(&self.wake_msg);
        let signal_ui = move || {
            let h = whwnd.load(Ordering::Acquire);
            let m = wmsg.load(Ordering::Acquire);
            if h != 0 && m != 0 {
                unsafe {
                    let _ = PostMessageW(Some(HWND(h as *mut c_void)), m, WPARAM(0), LPARAM(0));
                }
            }
        };

        let handle = std::thread::Builder::new()
            .name("lw-notifs".into())
            .spawn(move || {
                let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
                let mut icon_cache: HashMap<String, Option<Arc<Still>>> = HashMap::new();
                let mut last_id = 0i64;
                let mut prev_dl_sizes: HashMap<String, (u64, Instant)> = HashMap::new();
                let mut had_active_dl = false;
                let mut fast_wpn_until: Option<Instant> = None;

                let db_dir = wpndb_dir();
                let db_path = db_dir.as_ref().map(|d| d.join("wpndatabase.db"));
                if let Some(ref dbp) = db_path {
                    if dbp.is_file() {
                        let initial = query_toast_rows(dbp, -1, MAX_INBOX as i64);
                        let mut seeded = Vec::new();
                        for (id, aumid, payload, unix_secs) in initial {
                            if id > last_id {
                                last_id = id;
                            }
                            if let Some(n) =
                                build_notice(id, aumid, &payload, unix_secs, &mut icon_cache)
                            {
                                seeded.push(n);
                            }
                        }
                        if let Ok(mut s) = inbox_seed.lock() {
                            *s = Some(seeded);
                        }
                        signal_ui();
                    }
                }
                let mut last_wpn_stamp = db_dir.as_ref().map(|d| read_wpn_change_stamp(d));
                let mut pending_poke_retry_at: Option<Instant> = None;

                let watch_wpn = db_dir.as_ref().and_then(|d| {
                    let w = to_wide(&d.to_string_lossy());
                    unsafe {
                        FindFirstChangeNotificationW(
                            PCWSTR(w.as_ptr()),
                            false,
                            FILE_NOTIFY_CHANGE_LAST_WRITE
                                | FILE_NOTIFY_CHANGE_SIZE
                                | FILE_NOTIFY_CHANGE_FILE_NAME,
                        )
                        .ok()
                    }
                });
                let dl_dir = downloads_dir();
                let watch_dl = dl_dir.as_ref().and_then(|d| {
                    let w = to_wide(&d.to_string_lossy());
                    unsafe {
                        FindFirstChangeNotificationW(
                            PCWSTR(w.as_ptr()),
                            false,
                            FILE_NOTIFY_CHANGE_LAST_WRITE
                                | FILE_NOTIFY_CHANGE_SIZE
                                | FILE_NOTIFY_CHANGE_FILE_NAME,
                        )
                        .ok()
                    }
                });

                // Initial check so any in-progress download at startup is picked up immediately.
                if let Some(ref dd) = dl_dir {
                    let status = scan_active_download(dd, &mut prev_dl_sizes);
                    if status.is_some() {
                        had_active_dl = true;
                        if let Ok(mut slot) = download_slot.lock() {
                            *slot = Some(status);
                        }
                        signal_ui();
                    }
                }

                while !stop.load(Ordering::Acquire) {
                    let mut handles = Vec::with_capacity(4);
                    if ev_raw != 0 {
                        handles.push(windows::Win32::Foundation::HANDLE(ev_raw as *mut c_void));
                    }
                    let poke_idx = if poke_raw != 0 {
                        let i = handles.len();
                        handles.push(windows::Win32::Foundation::HANDLE(poke_raw as *mut c_void));
                        Some(i)
                    } else {
                        None
                    };
                    let wpn_idx = watch_wpn.as_ref().map(|h| {
                        let i = handles.len();
                        handles.push(*h);
                        i
                    });
                    let dl_idx = watch_dl.as_ref().map(|h| {
                        let i = handles.len();
                        handles.push(*h);
                        i
                    });

                    let has_dir_watches = wpn_idx.is_some() || dl_idx.is_some();
                    let wait_ms = if let Some(retry_at) = pending_poke_retry_at {
                        retry_at
                            .saturating_duration_since(Instant::now())
                            .as_millis()
                            .clamp(1, 200) as u32
                    } else if fast_wpn_until.is_some_and(|t| Instant::now() < t) {
                        200
                    } else if had_active_dl {
                        750
                    } else {
                        1500
                    };
                    let res = if handles.is_empty() {
                        std::thread::sleep(Duration::from_millis(wait_ms as u64));
                        None
                    } else {
                        let r = unsafe { WaitForMultipleObjects(&handles, false, wait_ms) };
                        if r.0 < WAIT_OBJECT_0.0 + handles.len() as u32 {
                            Some((r.0 - WAIT_OBJECT_0.0) as usize)
                        } else {
                            None
                        }
                    };
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    if res == Some(0) && ev_raw != 0 {
                        break;
                    }
                    let poke_fired = poke_idx.is_some() && res == poke_idx;
                    let wpn_fired = if let (Some(idx), Some(h)) = (wpn_idx, watch_wpn) {
                        if res == Some(idx) {
                            unsafe { let _ = FindNextChangeNotification(h); }
                            std::thread::sleep(Duration::from_millis(35));
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    let dl_fired = if let (Some(idx), Some(h)) = (dl_idx, watch_dl) {
                        if res == Some(idx) {
                            unsafe { let _ = FindNextChangeNotification(h); }
                            true
                        } else {
                            false
                        }
                    } else {
                        !has_dir_watches && res.is_none()
                    };
                    let retry_due = pending_poke_retry_at.is_some_and(|at| Instant::now() >= at);
                    if retry_due {
                        pending_poke_retry_at = None;
                    }
                    if poke_fired {
                        std::thread::sleep(Duration::from_millis(35));
                    }
                    if poke_fired || wpn_fired {
                        fast_wpn_until = Some(Instant::now() + Duration::from_secs(4));
                    }

                    // WPN keeps wpndatabase.db-wal open persistently, so NTFS change notifications
                    // often miss appended rows; compare the tiny 32-byte SHM WAL-index header on
                    // the 500ms timeout to catch silent/uncloaked toasts with near-zero CPU.
                    let mut should_query_wpn = wpn_fired || poke_fired || retry_due;
                    if !should_query_wpn && res.is_none() {
                        if let Some(ref d) = db_dir {
                            let cur_stamp = read_wpn_change_stamp(d);
                            if Some(cur_stamp) != last_wpn_stamp {
                                last_wpn_stamp = Some(cur_stamp);
                                should_query_wpn = true;
                            }
                        }
                    }

                    let mut pushed_any = false;
                    if should_query_wpn {
                        if let Some(ref d) = db_dir {
                            last_wpn_stamp = Some(read_wpn_change_stamp(d));
                        }
                        if let Some(ref dbp) = db_path {
                            if dbp.is_file() {
                                let rows = query_toast_rows(dbp, last_id, 12);
                                let got_rows = !rows.is_empty();
                                for (id, aumid, payload, unix_secs) in rows {
                                    if id > last_id {
                                        last_id = id;
                                    }
                                    if let Some(n) =
                                        build_notice(id, aumid, &payload, unix_secs, &mut icon_cache)
                                    {
                                        if let Ok(mut q) = rx_queue.lock() {
                                            if q.len() >= 16 {
                                                q.pop_front();
                                            }
                                            q.push_back(n);
                                            pushed_any = true;
                                        }
                                    }
                                }
                                if got_rows {
                                    pending_poke_retry_at = None;
                                } else if poke_fired {
                                    pending_poke_retry_at =
                                        Some(Instant::now() + Duration::from_millis(200));
                                }
                            }
                        }
                    }

                    // Check active browser/system downloads on Downloads change or while tracking an active download.
                    if dl_fired || had_active_dl {
                        if let Some(ref dd) = dl_dir {
                            let status = scan_active_download(dd, &mut prev_dl_sizes);
                            let is_active = status.is_some();
                            if is_active || had_active_dl {
                                had_active_dl = is_active;
                                if let Ok(mut slot) = download_slot.lock() {
                                    *slot = Some(status);
                                }
                                pushed_any = true;
                            }
                        }
                    }

                    if pushed_any {
                        signal_ui();
                    }
                }

                if let Some(h) = watch_wpn {
                    unsafe { let _ = FindCloseChangeNotification(h); }
                }
                if let Some(h) = watch_dl {
                    unsafe { let _ = FindCloseChangeNotification(h); }
                }
                if com_ok {
                    unsafe { CoUninitialize(); }
                }
            })
            .ok();
        self.db_thread = handle;
    }

    fn start_cloak_hook(&mut self) {
        let cloak = global_cloak();
        cloak.stop.store(false, Ordering::Release);
        cloak.enabled.store(true, Ordering::Release);
        let handle = std::thread::Builder::new()
            .name("lw-toast-cloak".into())
            .spawn(move || unsafe {
                let tid = windows::Win32::System::Threading::GetCurrentThreadId();
                if let Ok(mut t) = global_cloak().thread_id.lock() {
                    *t = tid;
                }
                let h_create = SetWinEventHook(
                    EVENT_OBJECT_CREATE,
                    EVENT_OBJECT_SHOW,
                    None,
                    Some(toast_win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                let h_uncloak = SetWinEventHook(
                    EVENT_OBJECT_UNCLOAKED,
                    EVENT_OBJECT_UNCLOAKED,
                    None,
                    Some(toast_win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                let mut pid_hooks: HashMap<u32, HWINEVENTHOOK> = HashMap::new();
                resync_toast_pid_hooks(&mut pid_hooks);
                sweep_existing_toasts();
                let mut msg = MSG::default();
                while !global_cloak().stop.load(Ordering::Acquire) {
                    let r = GetMessageW(&mut msg, None, 0, 0);
                    if r.0 <= 0 {
                        break;
                    }
                    if msg.message == WM_RESYNC_TOAST_HOOKS {
                        global_cloak().resync_pending.store(false, Ordering::Release);
                        resync_toast_pid_hooks(&mut pid_hooks);
                        continue;
                    }
                    if global_cloak().resync_pending.swap(false, Ordering::AcqRel) {
                        resync_toast_pid_hooks(&mut pid_hooks);
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                for (_, h) in pid_hooks.drain() {
                    if !h.0.is_null() {
                        let _ = UnhookWinEvent(h);
                    }
                }
                if let Ok(mut set) = global_cloak().hooked_pids.lock() {
                    set.clear();
                }
                for h in [h_create, h_uncloak] {
                    if !h.0.is_null() {
                        let _ = UnhookWinEvent(h);
                    }
                }
                uncloak_all_toasts();
                if let Ok(mut t) = global_cloak().thread_id.lock() {
                    *t = 0;
                }
            })
            .ok();
        self.cloak_thread = handle;
    }

    pub fn stop_all(&mut self) {
        self.stop.store(true, Ordering::Release);
        global_cloak().poke_event.store(0, Ordering::Release);
        if self.wake_event != 0 {
            unsafe {
                let _ = SetEvent(windows::Win32::Foundation::HANDLE(
                    self.wake_event as *mut c_void,
                ));
            }
        }
        if let Some(h) = self.db_thread.take() {
            let _ = h.join();
        }
        if self.wake_event != 0 {
            unsafe {
                let _ = CloseHandle(windows::Win32::Foundation::HANDLE(
                    self.wake_event as *mut c_void,
                ));
            }
            self.wake_event = 0;
        }
        global_cloak().enabled.store(false, Ordering::Release);
        global_cloak().stop.store(true, Ordering::Release);
        if let Ok(tid) = global_cloak().thread_id.lock().map(|g| *g) {
            if tid != 0 {
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
        }
        if let Some(h) = self.cloak_thread.take() {
            let _ = h.join();
        }
        if self.poke_event != 0 {
            unsafe {
                let _ = CloseHandle(windows::Win32::Foundation::HANDLE(
                    self.poke_event as *mut c_void,
                ));
            }
            self.poke_event = 0;
        }
        unsafe { uncloak_all_toasts(); }
        self.suppress_active = false;
    }
}

impl Drop for NotificationMonitor {
    fn drop(&mut self) {
        self.stop_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_whatsapp_t3_autoplay_and_call_toasts() {
        let wa = r#"<?xml version="1.0" encoding="utf-8"?><toast launch="action=Click&amp;key=1"><visual><binding template="ToastGeneric"><text>Kudret</text><text>Hey! Ready to test?</text><image placement="appLogoOverride" src="file:///C:/Users/Test/avatar.png"/></binding></visual></toast>"#;
        let p = parse_toast_xml(wa, "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App");
        assert_eq!(p.title, "Kudret");
        assert_eq!(p.body, "Hey! Ready to test?");
        assert_eq!(p.launch, "action=Click&key=1");
        assert_eq!(p.avatar_path.as_deref(), Some("C:\\Users\\Test\\avatar.png"));
        assert_eq!(p.kind, Some(IslandNoticeKind::Message));
        assert_eq!(friendly_app_name("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"), "WhatsApp");

        let t3 = r#"<toast scenario="reminder"><visual><binding template="ToastGeneric"><text>Thread completed</text><text>Vulkan 1.1 &amp; Fix</text></binding></visual></toast>"#;
        let pt = parse_toast_xml(t3, "com.t3tools.t3code");
        assert_eq!(pt.scenario, "reminder");
        assert_eq!(pt.title, "Thread completed");
        assert_eq!(pt.body, "Vulkan 1.1 & Fix");
        assert_eq!(pt.kind, Some(IslandNoticeKind::Standard));
        assert_eq!(friendly_app_name("com.t3tools.t3code"), "T3 Code");

        let call = r#"<toast scenario="incomingCall"><visual><binding template="ToastGeneric"><text>Alex</text><text>Incoming voice call</text></binding></visual></toast>"#;
        let pc = parse_toast_xml(call, "com.squirrel.Discord.Discord");
        assert_eq!(pc.kind, Some(IslandNoticeKind::IncomingCall));

        let ap = r#"<toast><visual><binding template="ToastText02"><text id="1">OnePlus 15</text><text id="2">Choose what to do with this device.</text></binding></visual></toast>"#;
        let pa = parse_toast_xml(ap, "Windows.SystemToast.AutoPlay");
        assert_eq!(pa.title, "OnePlus 15");
        assert_eq!(pa.kind, Some(IslandNoticeKind::System));
    }

    #[test]
    fn toast_banner_classifier_never_touches_notification_center_or_control_center() {
        assert!(is_native_toast_banner_window(
            "ShellExperienceHost.exe",
            "Windows.UI.Core.CoreWindow",
            "New notification"
        ));
        assert!(is_native_toast_banner_window(
            "ShellExperienceHost.exe",
            "Windows.UI.Core.CoreWindow",
            "Notification"
        ));
        assert!(!is_native_toast_banner_window(
            "ShellExperienceHost.exe",
            "Windows.UI.Core.CoreWindow",
            "Notification Center"
        ));
        assert!(!is_native_toast_banner_window(
            "ShellHost.exe",
            "Windows.UI.Core.CoreWindow",
            "Control Center"
        ));
        assert!(!is_native_toast_banner_window(
            "ShellHost.exe",
            "Windows.UI.Core.CoreWindow",
            "Quick Settings"
        ));
        assert!(!is_native_toast_banner_window(
            "ShellHost.exe",
            "Windows.UI.Core.CoreWindow",
            "DesktopWindowXamlSource"
        ));
        assert!(!is_native_toast_banner_window(
            "ShellExperienceHost.exe",
            "Windows.UI.Core.CoreWindow",
            "Calendar"
        ));
        assert!(!is_native_toast_banner_window(
            "explorer.exe",
            "Windows.UI.Core.CoreWindow",
            "New notification"
        ));
        // Locale-agnostic toast rect fallback (#102)
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
        let toast_rc = RECT { left: 1524, top: 892, right: 1908, bottom: 1020 };
        assert!(is_native_toast_banner_rect(
            "ShellExperienceHost.exe",
            "Windows.UI.Core.CoreWindow",
            "Neue Benachrichtigung",
            toast_rc,
            work,
            96
        ));
        // Rejects Quick Settings / Notification Center heights on non-English locales.
        let qs_rc = RECT { left: 1536, top: 620, right: 1908, bottom: 1020 };
        assert!(!is_native_toast_banner_rect(
            "ShellHost.exe",
            "Windows.UI.Core.CoreWindow",
            "Schnelleinstellungen",
            qs_rc,
            work,
            96
        ));
        let nc_rc = RECT { left: 1520, top: 320, right: 1908, bottom: 1020 };
        assert!(!is_native_toast_banner_rect(
            "ShellExperienceHost.exe",
            "Windows.UI.Core.CoreWindow",
            "Benachrichtigungscenter",
            nc_rc,
            work,
            96
        ));
    }

    #[test]
    fn detects_and_cleans_partial_download_names() {
        assert!(is_partial_download_name("setup.exe.crdownload"));
        assert!(immutable_sqlite_uri(Path::new(r"C:\Users\A\wpndatabase.db")).starts_with("file:///"));
        assert!(is_partial_download_name("video.mp4.part"));
        assert!(!is_partial_download_name("video.mp4"));
        assert_eq!(clean_download_display_name("setup.exe.crdownload"), "setup.exe");
        assert_eq!(clean_download_display_name("movie.mkv.PART"), "movie.mkv");
    }

    #[test]
    fn wpn_change_stamp_detects_shm_header_mutation() {
        let dir = std::env::temp_dir().join(format!(
            "lw-wpn-stamp-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let shm = dir.join("wpndatabase.db-shm");
        let mut buf = [0u8; 64];
        buf[8] = 1;
        std::fs::write(&shm, buf).expect("write shm");
        let s1 = read_wpn_change_stamp(&dir);
        assert_eq!(s1, read_wpn_change_stamp(&dir));
        buf[8] = 2; // SQLite iChange increment
        std::fs::write(&shm, buf).expect("mutate shm");
        let s2 = read_wpn_change_stamp(&dir);
        assert_ne!(s1, s2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
