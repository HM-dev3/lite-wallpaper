#![windows_subsystem = "windows"]
#![allow(non_snake_case)]

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, GENERIC_READ, HANDLE, HLOCAL, LUID, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    SetNamedSecurityInfoW, SE_FILE_OBJECT,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, DuplicateTokenEx, GetSecurityDescriptorDacl, GetTokenInformation,
    LookupPrivilegeValueW, SecurityIdentification, TokenElevationType, TokenLinkedToken,
    TokenPrimary, TokenUser, ACL, DACL_SECURITY_INFORMATION, LUID_AND_ATTRIBUTES,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_IMPERSONATE,
    TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetFileAttributesW, GetFileSizeEx, GetFileType, MoveFileExW, ReadFile,
    FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_READ, FILE_TYPE_DISK,
    INVALID_FILE_ATTRIBUTES, MOVEFILE_DELAY_UNTIL_REBOOT, OPEN_EXISTING,
};
use windows::Win32::System::Diagnostics::Debug::WriteProcessMemory;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
    MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{
    VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
};
use windows::Win32::System::RemoteDesktop::{
    WTSFreeMemory, WTSQueryUserToken, WTSEnumerateSessionsW, WTSActive, WTS_SESSION_INFOW,
};
use windows::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService,
    CreateServiceW, DeleteService, OpenSCManagerW, OpenServiceW, QueryServiceConfigW,
    QueryServiceStatus, RegisterServiceCtrlHandlerExW, SetServiceStatus,
    StartServiceCtrlDispatcherW, StartServiceW, QUERY_SERVICE_CONFIGW, SC_ACTION,
    SC_ACTION_RESTART, SC_HANDLE, SC_MANAGER_ALL_ACCESS, SC_MANAGER_CONNECT,
    SERVICE_ACCEPT_SESSIONCHANGE, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP,
    SERVICE_AUTO_START, SERVICE_CONFIG_DESCRIPTION, SERVICE_CONFIG_FAILURE_ACTIONS,
    SERVICE_CONTROL_SESSIONCHANGE, SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP,
    SERVICE_DESCRIPTIONW, SERVICE_ERROR_NORMAL, SERVICE_FAILURE_ACTIONSW,
    SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START,
    SERVICE_START_PENDING, SERVICE_STATUS, SERVICE_STATUS_CURRENT_STATE, SERVICE_STATUS_HANDLE,
    SERVICE_STOP, SERVICE_STOPPED, SERVICE_STOP_PENDING, SERVICE_TABLE_ENTRYW,
    SERVICE_WIN32_OWN_PROCESS,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateProcessAsUserW, CreateRemoteThread, GetCurrentProcess,
    GetCurrentProcessId, GetExitCodeThread, GetProcessMitigationPolicy, OpenProcess,
    OpenProcessToken, ProcessDynamicCodePolicy, ProcessSignaturePolicy,
    QueryFullProcessImageNameW, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
    CREATE_UNICODE_ENVIRONMENT, HIGH_PRIORITY_CLASS, PROCESS_CREATE_THREAD, PROCESS_INFORMATION,
    PROCESS_NAME_WIN32, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE, STARTUPINFOW,
};

#[repr(C)]
#[derive(Default)]
struct MitigationPolicyFlags {
    flags: u32,
}

const MAXIMUM_ALLOWED: u32 = 0x0200_0000;

const SERVICE_NAME: &str = "LiteWallpaperLockSvc";
const DISPLAY_NAME: &str = "Lite Wallpaper Lock & Fast-Boot Service";
const SERVICE_DESC: &str =
    "Runs native Windows Win+L live lock screen video and accelerates desktop startup for Lite Wallpaper.";
const LEGACY_POC_SERVICE: &str = "LiteWallLockPocSvc";

const MAX_LOG_BYTES: u64 = 512 * 1024;

fn program_data_root() -> PathBuf {
    std::env::var_os("PROGRAMDATA")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
}

fn litewall_program_data() -> PathBuf {
    program_data_root().join("LiteWallpaper")
}

fn lock_live_root() -> PathBuf {
    litewall_program_data().join("lock-live")
}

fn bin_dir() -> PathBuf {
    lock_live_root().join("bin")
}

fn sys_dir() -> PathBuf {
    lock_live_root().join("sys")
}

fn data_dir() -> PathBuf {
    lock_live_root().join("data")
}

fn legacy_poc_dir() -> PathBuf {
    litewall_program_data().join("lock-poc")
}

fn dll_dest() -> PathBuf {
    bin_dir().join("LiteWallpaper.LockTap.dll")
}

fn svc_dest() -> PathBuf {
    bin_dir().join("LiteWallpaper.LockSvc.exe")
}

fn config_file() -> PathBuf {
    data_dir().join("config.json")
}

fn policy_file() -> PathBuf {
    sys_dir().join("policy.json")
}

fn state_file() -> PathBuf {
    sys_dir().join("state.json")
}

fn log_file() -> PathBuf {
    sys_dir().join("lock-svc.log")
}

// DACLs:
// ADMIN_RX: SYSTEM Full, Administrators Full, Users Read+Execute only (tamper-proof bin/sys/root).
const SDDL_ADMIN_RX: &str = "D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";
const MAX_JSON_BYTES: u64 = 16 * 1024;
const MAX_LOCK_TAP_BYTES: u64 = 16 * 1024 * 1024;
const SYSTEM_SID: &str = "S-1-5-18";
const PINNED_LOCK_TAP_SHA256: Option<&str> = option_env!("LITEWALL_LOCK_TAP_SHA256");

// Self-contained FIPS 180-4 SHA-256 so litewall-lock-svc stays dependency-free.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let off = i * 4;
            *word = u32::from_be_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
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
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for word in state {
        for b in word.to_be_bytes() {
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn constant_time_eq_hex(a: &str, b: &str) -> bool {
    if !is_valid_sha256_hex(a) || !is_valid_sha256_hex(b) {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x.to_ascii_lowercase() ^ y.to_ascii_lowercase();
    }
    diff == 0
}

fn read_locked_and_verify_tap(src: &Path, expected_sha256: Option<&str>) -> Result<Vec<u8>, String> {
    if path_or_ancestors_reparse(src) {
        return Err("Refusing to read LockTap DLL from a reparse point".to_string());
    }
    let wide = to_wide_null(&src.to_string_lossy());
    let h = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .map_err(|e| format!("open LockTap locked failed hr=0x{:08X}", e.code().0 as u32))?;
    let ftype = unsafe { GetFileType(h) };
    if ftype != FILE_TYPE_DISK {
        unsafe {
            let _ = CloseHandle(h);
        }
        return Err("LockTap DLL must be a regular disk file".to_string());
    }
    let mut size = 0i64;
    if unsafe { GetFileSizeEx(h, &mut size) }.is_err()
        || size <= 0
        || (size as u64) > MAX_LOCK_TAP_BYTES
    {
        unsafe {
            let _ = CloseHandle(h);
        }
        return Err("LockTap DLL size is invalid".to_string());
    }
    let mut data = Vec::with_capacity(size as usize);
    let mut buf = [0u8; 65_536];
    loop {
        let mut read = 0u32;
        if unsafe { ReadFile(h, Some(&mut buf), Some(&mut read), None) }.is_err() {
            unsafe {
                let _ = CloseHandle(h);
            }
            return Err("Failed reading LockTap DLL".to_string());
        }
        if read == 0 {
            break;
        }
        data.extend_from_slice(&buf[..read as usize]);
        if (data.len() as u64) > MAX_LOCK_TAP_BYTES {
            unsafe {
                let _ = CloseHandle(h);
            }
            return Err("LockTap DLL exceeded maximum allowed size".to_string());
        }
    }
    unsafe {
        let _ = CloseHandle(h);
    }
    if let Some(exp) = expected_sha256 {
        let actual = sha256_hex(&data);
        if !constant_time_eq_hex(&actual, exp) {
            return Err(format!(
                "LockTap DLL integrity check failed (expected {}, got {})",
                &exp[..12],
                &actual[..12]
            ));
        }
    }
    Ok(data)
}

fn write_replace_bytes(bytes: &[u8], dst: &Path) -> Result<(), String> {
    if is_reparse_point(dst) {
        return Err(format!("Refusing to overwrite reparse point: {}", dst.display()));
    }
    let tmp = dst.with_extension(format!("tmp-{}", now_ms()));
    fs::write(&tmp, bytes).map_err(|e| format!("write temp {} failed: {e}", tmp.display()))?;
    match fs::rename(&tmp, dst) {
        Ok(()) => Ok(()),
        Err(_) if dst.is_file() => {
            let old = dst.with_extension(format!("old-{}", now_ms()));
            let _ = fs::rename(dst, &old);
            let res = fs::rename(&tmp, dst).map_err(|e| format!("replace {} failed: {e}", dst.display()));
            if res.is_ok() {
                let old_w = to_wide_null(&old.to_string_lossy());
                unsafe {
                    let _ = MoveFileExW(PCWSTR(old_w.as_ptr()), None, MOVEFILE_DELAY_UNTIL_REBOOT);
                }
            } else {
                let _ = fs::remove_file(&tmp);
            }
            res
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(format!("rename {} -> {} failed: {e}", tmp.display(), dst.display()))
        }
    }
}

fn is_valid_user_sid(sid: &str) -> bool {
    if sid.is_empty() || sid.len() > 96 || !sid.starts_with("S-1-5-21-") {
        return false;
    }
    let parts: Vec<&str> = sid["S-1-5-21-".len()..].split('-').collect();
    parts.len() >= 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn sddl_owner_data_dir(owner_sid: &str) -> Option<String> {
    if !is_valid_user_sid(owner_sid) {
        return None;
    }
    Some(format!(
        "D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1301bf;;;{owner_sid})"
    ))
}

fn is_reparse_point(path: &Path) -> bool {
    let wide = to_wide_null(&path.to_string_lossy());
    let attrs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0
}

fn path_or_ancestors_reparse(path: &Path) -> bool {
    let mut cur = Some(path);
    while let Some(p) = cur {
        if p.as_os_str().is_empty() {
            break;
        }
        if is_reparse_point(p) {
            return true;
        }
        cur = p.parent();
    }
    false
}

fn read_safe_text(path: &Path, max_bytes: u64) -> Option<String> {
    if path_or_ancestors_reparse(path) {
        return None;
    }
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() > max_bytes {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn is_expected_logonui_path(image_path: &str, system_root: &str) -> bool {
    let expected = format!(
        "{}\\System32\\LogonUI.exe",
        system_root.trim_end_matches('\\')
    );
    image_path.eq_ignore_ascii_case(&expected)
}

const WTS_CONSOLE_CONNECT: u32 = 0x1;
const WTS_SESSION_LOGON: u32 = 0x5;
const WTS_SESSION_LOCK: u32 = 0x7;
const WTS_SESSION_UNLOCK: u32 = 0x8;
const TOKEN_ELEVATION_TYPE_FULL: u32 = 2;
const NO_SESSION: u32 = u32::MAX;

#[link(name = "kernel32")]
extern "system" {
    fn ProcessIdToSessionId(dwProcessId: u32, pSessionId: *mut u32) -> i32;
    fn GetTickCount64() -> u64;
}

#[repr(C)]
struct WTSSESSION_NOTIFICATION {
    cbSize: u32,
    dwSessionId: u32,
}

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
static STOP_EVENT: AtomicUsize = AtomicUsize::new(0);
static WAKE_EVENT: AtomicUsize = AtomicUsize::new(0);
static SVC_STATUS_HANDLE: AtomicUsize = AtomicUsize::new(0);
static BURST_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static PENDING_LAUNCH_SESSION: AtomicU32 = AtomicU32::new(NO_SESSION);
static LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static LAUNCH_DEBOUNCE: OnceLock<Mutex<HashMap<u32, Instant>>> = OnceLock::new();
static LAUNCH_IN_FLIGHT: OnceLock<Mutex<HashSet<u32>>> = OnceLock::new();

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_slice_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn now_ms() -> u64 {
    unsafe { GetTickCount64() }
}

fn extend_burst(duration_ms: u64) {
    let target = now_ms().saturating_add(duration_ms);
    let mut cur = BURST_UNTIL_MS.load(Ordering::Acquire);
    while target > cur {
        match BURST_UNTIL_MS.compare_exchange_weak(cur, target, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => break,
            Err(next) => cur = next,
        }
    }
}

fn signal_wake() {
    let ev = WAKE_EVENT.load(Ordering::Acquire);
    if ev != 0 {
        unsafe {
            let _ = SetEvent(HANDLE(ev as *mut c_void));
        }
    }
}

fn log_line(msg: &str) {
    let lock = LOG_LOCK.get_or_init(|| Mutex::new(()));
    let Ok(_g) = lock.lock() else {
        return;
    };
    let dir = sys_dir();
    if path_or_ancestors_reparse(&dir) {
        return;
    }
    let _ = fs::create_dir_all(&dir);
    let path = log_file();
    if is_reparse_point(&path) {
        return;
    }
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > MAX_LOG_BYTES {
            let _ = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&path);
        }
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let pid = unsafe { GetCurrentProcessId() };
        let _ = writeln!(f, "[{secs} pid={pid}] {msg}");
        let _ = f.flush();
    }
}

// ---------- Minimal JSON Helpers ----------

fn json_find_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\"");
    let mut search = text;
    while let Some(pos) = search.find(&pat) {
        let after = search.get(pos + pat.len()..)?;
        let trimmed = after.trim_start();
        if let Some(rest) = trimmed.strip_prefix(':') {
            return Some(rest.trim_start());
        }
        search = after;
    }
    None
}

fn json_get_bool(text: &str, key: &str) -> Option<bool> {
    let v = json_find_value(text, key)?;
    if v.starts_with("true") {
        Some(true)
    } else if v.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn json_get_u64(text: &str, key: &str) -> Option<u64> {
    let v = json_find_value(text, key)?;
    let digits: String = v.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn json_get_string(text: &str, key: &str) -> Option<String> {
    let v = json_find_value(text, key)?;
    let rest = v.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let mut hex = String::with_capacity(4);
                    for _ in 0..4 {
                        hex.push(chars.next()?);
                    }
                    if let Ok(code) = u32::from_str_radix(&hex, 16) {
                        if let Some(c) = char::from_u32(code) {
                            out.push(c);
                        }
                    }
                }
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    None
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

#[derive(Default, Clone)]
struct SvcPolicy {
    runtime_exe: String,
    user_sid: String,
}

fn read_policy() -> SvcPolicy {
    let Some(text) = read_safe_text(&policy_file(), MAX_JSON_BYTES) else {
        return SvcPolicy::default();
    };
    let user_sid = json_get_string(&text, "user_sid")
        .filter(|s| is_valid_user_sid(s))
        .unwrap_or_default();
    SvcPolicy {
        runtime_exe: json_get_string(&text, "runtime_exe").unwrap_or_default(),
        user_sid,
    }
}

fn write_policy(pol: &SvcPolicy) -> Result<(), String> {
    if !is_valid_user_sid(&pol.user_sid) {
        return Err("Invalid user SID for lock service policy".to_string());
    }
    let dir = sys_dir();
    if path_or_ancestors_reparse(&dir) {
        return Err("Refusing to write policy under a reparse point".to_string());
    }
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir sys_dir: {e}"))?;
    let body = format!(
        "{{\n  \"runtime_exe\": \"{}\",\n  \"user_sid\": \"{}\"\n}}\n",
        json_escape(&pol.runtime_exe),
        json_escape(&pol.user_sid)
    );
    let dest = policy_file();
    let tmp = dest.with_extension("json.tmp");
    if is_reparse_point(&dest) || is_reparse_point(&tmp) {
        return Err("Refusing to overwrite policy reparse point".to_string());
    }
    fs::write(&tmp, body.as_bytes()).map_err(|e| format!("write policy tmp: {e}"))?;
    fs::rename(&tmp, &dest).map_err(|e| format!("rename policy: {e}"))
}

fn read_fast_boot_enabled() -> bool {
    let Some(text) = read_safe_text(&config_file(), MAX_JSON_BYTES) else {
        return true;
    };
    json_get_bool(&text, "fast_boot_launch").unwrap_or(true)
}

fn read_lock_enabled() -> bool {
    let Some(text) = read_safe_text(&config_file(), MAX_JSON_BYTES) else {
        return false;
    };
    json_get_bool(&text, "enabled").unwrap_or(false)
}

fn read_state_fields() -> (u64, bool) {
    let Some(text) = read_safe_text(&state_file(), MAX_JSON_BYTES) else {
        return (0, false);
    };
    let pend = json_get_u64(&text, "pending_starts").unwrap_or(0);
    let blocked = json_get_bool(&text, "last_inject_blocked").unwrap_or(false);
    (pend, blocked)
}

fn pending_starts() -> u64 {
    read_state_fields().0
}

fn set_last_inject_blocked(blocked: bool) {
    let dir = sys_dir();
    if path_or_ancestors_reparse(&dir) {
        return;
    }
    let _ = fs::create_dir_all(&dir);
    let pend = pending_starts();
    let dest = state_file();
    let tmp = dest.with_extension("json.tmp");
    if is_reparse_point(&dest) || is_reparse_point(&tmp) {
        return;
    }
    let body = format!("{{\"pending_starts\":{pend},\"last_inject_blocked\":{blocked}}}\n");
    if fs::write(&tmp, body.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &dest);
    }
}

fn ensure_state_file() {
    let dir = sys_dir();
    if path_or_ancestors_reparse(&dir) {
        return;
    }
    let dest = state_file();
    if !dest.is_file() && !is_reparse_point(&dest) {
        let _ = fs::create_dir_all(&dir);
        let _ = fs::write(dest, "{\"pending_starts\":0,\"last_inject_blocked\":false}\n");
    }
}

fn reset_crash_guard_privileged() -> Result<(), String> {
    let dir = sys_dir();
    if path_or_ancestors_reparse(&dir) {
        return Err("Refusing to reset state under a reparse point".to_string());
    }
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir sys_dir: {e}"))?;
    let dest = state_file();
    let tmp = dest.with_extension("json.tmp");
    if is_reparse_point(&dest) || is_reparse_point(&tmp) {
        return Err("Refusing to overwrite state reparse point".to_string());
    }
    fs::write(&tmp, "{\"pending_starts\":0,\"last_inject_blocked\":false}\n")
        .map_err(|e| format!("write state tmp: {e}"))?;
    fs::rename(&tmp, &dest).map_err(|e| format!("rename state: {e}"))
}

// ---------- Privileges & ACLs ----------

fn enable_privilege(name: PCWSTR, label: &str) {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .is_err()
        {
            return;
        }
        let mut luid = LUID::default();
        if LookupPrivilegeValueW(None, name, &mut luid).is_ok() {
            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            let ok = AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None);
            let gle = GetLastError();
            if ok.is_ok() && gle.0 == 0 {
                log_line(&format!("{label} enabled"));
            }
        }
        let _ = CloseHandle(token);
    }
}

fn apply_protected_dacl(path: &str, sddl: &str) -> Result<(), String> {
    let sddl_w = to_wide_null(sddl);
    let mut path_w = to_wide_null(path);
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl_w.as_ptr()),
            1,
            &mut sd,
            None,
        )
        .map_err(|e| format!("ConvertSD failed for {path}: 0x{:08X}", e.code().0 as u32))?;
        let mut present = false.into();
        let mut defaulted = false.into();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let get_res = GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted);
        if get_res.is_err() || !present.as_bool() {
            let _ = LocalFree(Some(HLOCAL(sd.0)));
            return Err(format!("GetSecurityDescriptorDacl failed for {path}"));
        }
        let res = SetNamedSecurityInfoW(
            PWSTR(path_w.as_mut_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(dacl),
            None,
        );
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        if res.0 != 0 {
            return Err(format!("SetNamedSecurityInfoW failed for {path}: err={}", res.0));
        }
    }
    Ok(())
}

// ---------- Process Enumeration & Injection ----------

fn list_processes() -> (HashSet<u32>, Vec<u32>) {
    let mut all_pids = HashSet::new();
    let mut logon_pids = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return (all_pids, logon_pids);
        };
        let mut pe = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                all_pids.insert(pe.th32ProcessID);
                if wide_slice_to_string(&pe.szExeFile).eq_ignore_ascii_case("LogonUI.exe") {
                    logon_pids.push(pe.th32ProcessID);
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    (all_pids, logon_pids)
}

fn process_exists_in_session(exe_name: &str, session_id: u32) -> bool {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut pe = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = false;
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                if wide_slice_to_string(&pe.szExeFile).eq_ignore_ascii_case(exe_name) {
                    let mut sess = u32::MAX;
                    if ProcessIdToSessionId(pe.th32ProcessID, &mut sess) != 0 && sess == session_id
                    {
                        found = true;
                        break;
                    }
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

fn process_has_ready_module(pid: u32) -> Option<bool> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid).ok()?;
        let mut me = MODULEENTRY32W {
            dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = false;
        if Module32FirstW(snap, &mut me).is_ok() {
            loop {
                let name = wide_slice_to_string(&me.szModule);
                if name.eq_ignore_ascii_case("combase.dll")
                    || name.eq_ignore_ascii_case("Windows.UI.Logon.dll")
                {
                    found = true;
                    break;
                }
                if Module32NextW(snap, &mut me).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        Some(found)
    }
}

fn wait_for_logon_early_init(pid: u32) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(80) && !STOP_REQUESTED.load(Ordering::Acquire) {
        if matches!(process_has_ready_module(pid), Some(true)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn log_mitigation_policies(hproc: HANDLE, pid: u32) {
    unsafe {
        let mut sig = MitigationPolicyFlags::default();
        if GetProcessMitigationPolicy(
            hproc,
            ProcessSignaturePolicy,
            (&mut sig as *mut _) as *mut c_void,
            std::mem::size_of::<MitigationPolicyFlags>(),
        )
        .is_ok()
        {
            log_line(&format!("PID {pid}: SignaturePolicy flags=0x{:X}", sig.flags));
        }
        let mut dyn_pol = MitigationPolicyFlags::default();
        if GetProcessMitigationPolicy(
            hproc,
            ProcessDynamicCodePolicy,
            (&mut dyn_pol as *mut _) as *mut c_void,
            std::mem::size_of::<MitigationPolicyFlags>(),
        )
        .is_ok()
        {
            log_line(&format!("PID {pid}: DynamicCodePolicy flags=0x{:X}", dyn_pol.flags));
        }
    }
}

fn verify_real_logonui(pid: u32) -> bool {
    let system_root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| r"C:\Windows".to_string());
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut buf = vec![0u16; 512];
        let mut len = buf.len() as u32;
        let path_ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .is_ok();
        let img = if path_ok {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        };
        let mut tok = HANDLE::default();
        let is_system = if OpenProcessToken(h, TOKEN_QUERY, &mut tok).is_ok() {
            let sid = token_user_sid(tok);
            let _ = CloseHandle(tok);
            sid.as_deref() == Some(SYSTEM_SID)
        } else {
            false
        };
        let _ = CloseHandle(h);
        path_ok && is_system && is_expected_logonui_path(&img, &system_root)
    }
}

fn inject_dll(pid: u32, dll_path: &Path) {
    if path_or_ancestors_reparse(&bin_dir()) || is_reparse_point(dll_path) || !dll_path.is_file() {
        log_line(&format!("LockTap DLL missing or unsafe: {}", dll_path.display()));
        set_last_inject_blocked(true);
        return;
    }
    let pend = pending_starts();
    if pend >= 2 {
        log_line(&format!(
            "CRASH GUARD ACTIVE (pending_starts={pend} >= 2) - skipping LogonUI PID={pid}"
        ));
        return;
    }
    if !read_lock_enabled() {
        return;
    }

    if !verify_real_logonui(pid) {
        log_line(&format!(
            "Skipping non-SYSTEM or unexpected LogonUI image PID={pid}"
        ));
        return;
    }

    wait_for_logon_early_init(pid);

    unsafe {
        let access = PROCESS_CREATE_THREAD
            | PROCESS_QUERY_INFORMATION
            | PROCESS_VM_OPERATION
            | PROCESS_VM_WRITE
            | PROCESS_VM_READ;
        let hproc = match OpenProcess(access, false, pid) {
            Ok(h) => h,
            Err(e) => {
                log_line(&format!(
                    "OpenProcess(PID={pid}) FAILED hr=0x{:08X}",
                    e.code().0 as u32
                ));
                set_last_inject_blocked(true);
                return;
            }
        };
        let wide = to_wide_null(&dll_path.to_string_lossy());
        let byte_len = wide.len() * std::mem::size_of::<u16>();
        let remote_mem =
            VirtualAllocEx(hproc, None, byte_len, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if remote_mem.is_null() {
            log_line(&format!(
                "VirtualAllocEx(PID={pid}) FAILED gle={}",
                GetLastError().0
            ));
            log_mitigation_policies(hproc, pid);
            set_last_inject_blocked(true);
            let _ = CloseHandle(hproc);
            return;
        }
        let mut written = 0usize;
        if WriteProcessMemory(
            hproc,
            remote_mem,
            wide.as_ptr() as *const c_void,
            byte_len,
            Some(&mut written),
        )
        .is_err()
        {
            log_line(&format!(
                "WriteProcessMemory(PID={pid}) FAILED gle={}",
                GetLastError().0
            ));
            log_mitigation_policies(hproc, pid);
            set_last_inject_blocked(true);
            let _ = VirtualFreeEx(hproc, remote_mem, 0, MEM_RELEASE);
            let _ = CloseHandle(hproc);
            return;
        }
        if let Ok(k32) = GetModuleHandleW(windows::core::w!("kernel32.dll")) {
            if let Some(load_lib) = GetProcAddress(k32, PCSTR(c"LoadLibraryW".as_ptr().cast())) {
                let start_fn: unsafe extern "system" fn(*mut c_void) -> u32 =
                    std::mem::transmute(load_lib);
                match CreateRemoteThread(hproc, None, 0, Some(start_fn), Some(remote_mem), 0, None)
                {
                    Ok(th) => {
                        let wait = WaitForSingleObject(th, 5000);
                        if wait == WAIT_OBJECT_0 {
                            let mut exit_code = 0u32;
                            let _ = GetExitCodeThread(th, &mut exit_code);
                            log_line(&format!(
                                "Injected LogonUI PID={pid}: HMODULE=0x{exit_code:08X}"
                            ));
                            if exit_code == 0 {
                                log_mitigation_policies(hproc, pid);
                                set_last_inject_blocked(true);
                            } else {
                                set_last_inject_blocked(false);
                            }
                        } else if wait == WAIT_TIMEOUT {
                            log_line(&format!("Injected LogonUI PID={pid}: wait timeout"));
                        }
                        let _ = CloseHandle(th);
                    }
                    Err(e) => {
                        log_line(&format!(
                            "CreateRemoteThread(PID={pid}) FAILED hr=0x{:08X}",
                            e.code().0 as u32
                        ));
                        log_mitigation_policies(hproc, pid);
                        set_last_inject_blocked(true);
                    }
                }
            }
        }
        let _ = VirtualFreeEx(hproc, remote_mem, 0, MEM_RELEASE);
        let _ = CloseHandle(hproc);
    }
}

// ---------- Instant Pre-Desktop / Logon Runtime Launcher ----------

fn token_user_sid(token: HANDLE) -> Option<String> {
    unsafe {
        let mut needed = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
        if needed == 0 || needed > 4096 {
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut c_void),
            needed,
            &mut needed,
        )
        .ok()?;
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut str_sid = PWSTR::null();
        ConvertSidToStringSidW(tu.User.Sid, &mut str_sid).ok()?;
        if str_sid.0.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *str_sid.0.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(str_sid.0, len));
        let _ = LocalFree(Some(HLOCAL(str_sid.0 as *mut c_void)));
        Some(s)
    }
}

fn current_process_user_sid() -> Option<String> {
    unsafe {
        let mut tok = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).ok()?;
        let sid = token_user_sid(tok);
        let _ = CloseHandle(tok);
        sid
    }
}

fn non_elevated_token(token: HANDLE) -> Option<(HANDLE, bool)> {
    unsafe {
        let mut elev_type = 0u32;
        let mut ret = 0u32;
        let got_elev = GetTokenInformation(
            token,
            TokenElevationType,
            Some((&mut elev_type as *mut u32) as *mut c_void),
            std::mem::size_of::<u32>() as u32,
            &mut ret,
        )
        .is_ok();
        if !got_elev {
            return None;
        }
        if elev_type == TOKEN_ELEVATION_TYPE_FULL {
            let mut linked = HANDLE::default();
            if GetTokenInformation(
                token,
                TokenLinkedToken,
                Some((&mut linked as *mut HANDLE) as *mut c_void),
                std::mem::size_of::<HANDLE>() as u32,
                &mut ret,
            )
            .is_ok()
                && !linked.is_invalid()
                && !linked.0.is_null()
            {
                let mut primary = HANDLE::default();
                let dup_ok = DuplicateTokenEx(
                    linked,
                    windows::Win32::Security::TOKEN_ACCESS_MASK(MAXIMUM_ALLOWED),
                    None,
                    SecurityIdentification,
                    TokenPrimary,
                    &mut primary,
                )
                .is_ok();
                let _ = CloseHandle(linked);
                if dup_ok && !primary.is_invalid() && !primary.0.is_null() {
                    return Some((primary, true));
                }
            }
            // Fail closed: never launch the user runtime with an elevated admin token.
            return None;
        }
    }
    Some((token, false))
}

struct InFlightGuard(u32);
impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if let Some(m) = LAUNCH_IN_FLIGHT.get() {
            if let Ok(mut set) = m.lock() {
                set.remove(&self.0);
            }
        }
    }
}

fn runtime_running_in_session(session_id: u32) -> bool {
    process_exists_in_session("LiteWallpaper.Runtime.exe", session_id)
        || process_exists_in_session("LiteWallpaperRuntime.exe", session_id)
}

fn try_launch_runtime_in_session(session_id: u32) {
    if session_id == 0 || session_id == NO_SESSION {
        return;
    }
    let map = LAUNCH_DEBOUNCE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = map.lock() {
        if let Some(last) = guard.get(&session_id) {
            if last.elapsed() < Duration::from_secs(30) {
                return;
            }
        }
    }
    let in_flight = LAUNCH_IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(mut set) = in_flight.lock() {
        if !set.insert(session_id) {
            return;
        }
    } else {
        return;
    }

    let _ = std::thread::Builder::new()
        .name("lw-fast-launch".to_string())
        .spawn(move || {
            let _guard = InFlightGuard(session_id);
            let pol = read_policy();
            if !read_fast_boot_enabled() || pol.runtime_exe.is_empty() || pol.user_sid.is_empty() {
                return;
            }
            let rt_path = PathBuf::from(&pol.runtime_exe);
            if path_or_ancestors_reparse(&rt_path)
                || !rt_path.is_file()
                || runtime_running_in_session(session_id)
            {
                return;
            }
            // Wait up to 15s for Explorer in this session (exits <200ms on SSDs; safe on slow HDDs).
            let wait_start = Instant::now();
            while wait_start.elapsed() < Duration::from_millis(15_000)
                && !STOP_REQUESTED.load(Ordering::Acquire)
            {
                if process_exists_in_session("explorer.exe", session_id) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if STOP_REQUESTED.load(Ordering::Acquire) || runtime_running_in_session(session_id) {
                return;
            }

            unsafe {
                let mut user_token = HANDLE::default();
                let mut got_token = false;
                for attempt in 0..5 {
                    match WTSQueryUserToken(session_id, &mut user_token) {
                        Ok(()) => {
                            got_token = true;
                            break;
                        }
                        Err(e) => {
                            if attempt == 4 {
                                log_line(&format!(
                                    "WTSQueryUserToken(session={session_id}) failed hr=0x{:08X}",
                                    e.code().0 as u32
                                ));
                            } else {
                                std::thread::sleep(Duration::from_millis(200));
                            }
                        }
                    }
                }
                if !got_token {
                    return;
                }
                let Some(sid) = token_user_sid(user_token) else {
                    let _ = CloseHandle(user_token);
                    return;
                };
                if !sid.eq_ignore_ascii_case(&pol.user_sid) {
                    let _ = CloseHandle(user_token);
                    return;
                }

                let Some((launch_tok, close_linked)) = non_elevated_token(user_token) else {
                    log_line(&format!(
                        "Aborting fast-boot launch in session {session_id}: could not obtain non-elevated linked token"
                    ));
                    let _ = CloseHandle(user_token);
                    return;
                };
                let _ = TOKEN_ASSIGN_PRIMARY;
                let _ = TOKEN_DUPLICATE;
                let _ = TOKEN_IMPERSONATE;

                let mut env_block: *mut c_void = std::ptr::null_mut();
                let env_ok = CreateEnvironmentBlock(&mut env_block, Some(launch_tok), false).is_ok();
                let mut desktop_w = to_wide_null(r"winsta0\default");
                let app_w = to_wide_null(&pol.runtime_exe);
                let mut cmd_w = to_wide_null(&format!("\"{}\" --autostart", pol.runtime_exe));
                let cwd_str = rt_path
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default();
                let cwd_w = to_wide_null(&cwd_str);
                let si = STARTUPINFOW {
                    cb: std::mem::size_of::<STARTUPINFOW>() as u32,
                    lpDesktop: PWSTR(desktop_w.as_mut_ptr()),
                    ..Default::default()
                };
                let mut pi = PROCESS_INFORMATION::default();
                let flags = CREATE_UNICODE_ENVIRONMENT | HIGH_PRIORITY_CLASS;
                let created = CreateProcessAsUserW(
                    Some(launch_tok),
                    PCWSTR(app_w.as_ptr()),
                    Some(PWSTR(cmd_w.as_mut_ptr())),
                    None,
                    None,
                    false,
                    flags,
                    if env_ok { Some(env_block) } else { None },
                    if !cwd_str.is_empty() {
                        PCWSTR(cwd_w.as_ptr())
                    } else {
                        PCWSTR::null()
                    },
                    &si,
                    &mut pi,
                );
                if env_ok && !env_block.is_null() {
                    let _ = DestroyEnvironmentBlock(env_block);
                }
                if close_linked {
                    let _ = CloseHandle(launch_tok);
                }
                let _ = CloseHandle(user_token);
                match created {
                    Ok(()) => {
                        if let Some(m) = LAUNCH_DEBOUNCE.get() {
                            if let Ok(mut guard) = m.lock() {
                                guard.insert(session_id, Instant::now());
                            }
                        }
                        log_line(&format!(
                            "Fast-boot launched LiteWallpaper.Runtime.exe (pid={}) in session {session_id}",
                            pi.dwProcessId
                        ));
                        let _ = CloseHandle(pi.hThread);
                        let _ = CloseHandle(pi.hProcess);
                    }
                    Err(e) => {
                        log_line(&format!(
                            "CreateProcessAsUserW failed in session {session_id}: hr=0x{:08X}",
                            e.code().0 as u32
                        ));
                    }
                }
            }
        });
}

fn check_active_sessions_on_boot() {
    let pol = read_policy();
    if !read_fast_boot_enabled() || pol.runtime_exe.is_empty() || pol.user_sid.is_empty() {
        return;
    }
    unsafe {
        let mut sessions_ptr: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
        let mut count = 0u32;
        if WTSEnumerateSessionsW(None, 0, 1, &mut sessions_ptr, &mut count).is_ok()
            && !sessions_ptr.is_null()
        {
            let slice = std::slice::from_raw_parts(sessions_ptr, count as usize);
            for s in slice {
                if s.State == WTSActive && s.SessionId != 0 && !runtime_running_in_session(s.SessionId) {
                    try_launch_runtime_in_session(s.SessionId);
                }
            }
            WTSFreeMemory(sessions_ptr as *mut c_void);
        }
    }
}

// ---------- Service Watch Loop ----------

fn run_watch_loop() {
    log_line("=== LiteWallpaperLockSvc started ===");
    enable_privilege(
        windows::Win32::Security::SE_DEBUG_NAME,
        "SeDebugPrivilege",
    );
    enable_privilege(
        windows::Win32::Security::SE_ASSIGNPRIMARYTOKEN_NAME,
        "SeAssignPrimaryTokenPrivilege",
    );
    enable_privilege(
        windows::Win32::Security::SE_INCREASE_QUOTA_NAME,
        "SeIncreaseQuotaPrivilege",
    );

    // Arm initial 45s cold-boot burst for instant LogonUI capture.
    extend_burst(45_000);
    check_active_sessions_on_boot();

    let mut seen_pids: HashSet<u32> = HashSet::new();
    let stop_raw = STOP_EVENT.load(Ordering::Acquire);
    let wake_raw = WAKE_EVENT.load(Ordering::Acquire);

    while !STOP_REQUESTED.load(Ordering::Acquire) {
        let launch_sess = PENDING_LAUNCH_SESSION.swap(NO_SESSION, Ordering::AcqRel);
        if launch_sess != NO_SESSION {
            try_launch_runtime_in_session(launch_sess);
        }

        let (all_pids, logon_pids) = list_processes();
        seen_pids.retain(|pid| all_pids.contains(pid));
        for pid in logon_pids {
            if seen_pids.insert(pid) {
                log_line(&format!("Detected LogonUI.exe PID={pid}"));
                let dll = dll_dest();
                inject_dll(pid, &dll);
            }
        }

        let in_burst = now_ms() < BURST_UNTIL_MS.load(Ordering::Acquire);
        let timeout_ms = if in_burst { 10 } else { 250 };
        if stop_raw != 0 && wake_raw != 0 {
            let handles = [
                HANDLE(stop_raw as *mut c_void),
                HANDLE(wake_raw as *mut c_void),
            ];
            let wait = unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) };
            if wait == WAIT_OBJECT_0 {
                break;
            }
        } else {
            std::thread::sleep(Duration::from_millis(timeout_ms as u64));
        }
    }
    log_line("Watch loop exiting cleanly");
}

// ---------- SCM Service Glue ----------

fn set_status(state: u32, accept: u32, win32_exit: u32, wait_hint: u32) {
    let raw = SVC_STATUS_HANDLE.load(Ordering::Acquire);
    if raw == 0 {
        return;
    }
    let st = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: SERVICE_STATUS_CURRENT_STATE(state),
        dwControlsAccepted: accept,
        dwWin32ExitCode: win32_exit,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: wait_hint,
    };
    unsafe {
        let _ = SetServiceStatus(SERVICE_STATUS_HANDLE(raw as *mut c_void), &st);
    }
}

unsafe extern "system" fn service_ctrl_handler_ex(
    control: u32,
    event_type: u32,
    event_data: *mut c_void,
    _context: *mut c_void,
) -> u32 {
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            STOP_REQUESTED.store(true, Ordering::Release);
            set_status(SERVICE_STOP_PENDING.0, 0, 0, 3000);
            let ev = STOP_EVENT.load(Ordering::Acquire);
            if ev != 0 {
                let _ = SetEvent(HANDLE(ev as *mut c_void));
            }
            0
        }
        SERVICE_CONTROL_SESSIONCHANGE => {
            let sess = if !event_data.is_null() {
                let notif = &*(event_data as *const WTSSESSION_NOTIFICATION);
                notif.dwSessionId
            } else {
                NO_SESSION
            };
            match event_type {
                WTS_SESSION_LOCK | WTS_CONSOLE_CONNECT => {
                    extend_burst(4000);
                    signal_wake();
                }
                WTS_SESSION_LOGON | WTS_SESSION_UNLOCK => {
                    if sess != NO_SESSION && sess != 0 {
                        PENDING_LAUNCH_SESSION.store(sess, Ordering::Release);
                    }
                    signal_wake();
                }
                _ => {}
            }
            0
        }
        _ => 0,
    }
}

unsafe extern "system" fn service_main(_argc: u32, _argv: *mut PWSTR) {
    let name_w = to_wide_null(SERVICE_NAME);
    let Ok(handle) =
        RegisterServiceCtrlHandlerExW(PCWSTR(name_w.as_ptr()), Some(service_ctrl_handler_ex), None)
    else {
        log_line("RegisterServiceCtrlHandlerExW failed");
        return;
    };
    SVC_STATUS_HANDLE.store(handle.0 as usize, Ordering::Release);
    set_status(SERVICE_START_PENDING.0, 0, 0, 3000);

    if let Ok(ev) = CreateEventW(None, true, false, None) {
        STOP_EVENT.store(ev.0 as usize, Ordering::Release);
    }
    if let Ok(ev) = CreateEventW(None, false, false, None) {
        WAKE_EVENT.store(ev.0 as usize, Ordering::Release);
    }

    set_status(
        SERVICE_RUNNING.0,
        SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN | SERVICE_ACCEPT_SESSIONCHANGE,
        0,
        0,
    );
    run_watch_loop();

    let stop_ev = STOP_EVENT.swap(0, Ordering::AcqRel);
    if stop_ev != 0 {
        let _ = CloseHandle(HANDLE(stop_ev as *mut c_void));
    }
    let wake_ev = WAKE_EVENT.swap(0, Ordering::AcqRel);
    if wake_ev != 0 {
        let _ = CloseHandle(HANDLE(wake_ev as *mut c_void));
    }
    set_status(SERVICE_STOPPED.0, 0, 0, 0);
}

// ---------- Self-Installer / Uninstaller / Status ----------

fn stop_and_delete_service(scm: SC_HANDLE, name: &str) {
    let name_w = to_wide_null(name);
    unsafe {
        let Ok(svc) = OpenServiceW(
            scm,
            PCWSTR(name_w.as_ptr()),
            SERVICE_STOP | SERVICE_QUERY_STATUS | 0x0001_0000, // DELETE
        ) else {
            return;
        };
        let mut st = SERVICE_STATUS::default();
        if QueryServiceStatus(svc, &mut st).is_ok() && st.dwCurrentState != SERVICE_STOPPED {
            let _ = ControlService(svc, SERVICE_CONTROL_STOP, &mut st);
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if QueryServiceStatus(svc, &mut st).is_ok() && st.dwCurrentState == SERVICE_STOPPED
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        let _ = DeleteService(svc);
        let _ = CloseServiceHandle(svc);
    }
}

fn copy_replace(src: &Path, dst: &Path) -> Result<(), String> {
    if src.eq_ignore_ascii_case_path(dst) {
        return Ok(());
    }
    match fs::copy(src, dst) {
        Ok(_) => Ok(()),
        Err(_) if dst.is_file() => {
            let old = dst.with_extension(format!("old-{}", now_ms()));
            let _ = fs::rename(dst, &old);
            fs::copy(src, dst).map(|_| ()).map_err(|e| format!("copy failed: {e}"))?;
            let old_w = to_wide_null(&old.to_string_lossy());
            unsafe {
                let _ = MoveFileExW(PCWSTR(old_w.as_ptr()), None, MOVEFILE_DELAY_UNTIL_REBOOT);
            }
            Ok(())
        }
        Err(e) => Err(format!("copy {} -> {} failed: {e}", src.display(), dst.display())),
    }
}

trait PathCmp {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool;
}

impl PathCmp for Path {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool {
        let a = self.to_string_lossy().to_ascii_lowercase();
        let b = other.to_string_lossy().to_ascii_lowercase();
        a == b
    }
}

fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let idx = args.iter().position(|a| a == flag)?;
    args.get(idx + 1).map(|s| s.as_str())
}

fn install_service(args: &[String]) -> Result<(), String> {
    // Derive install_dir strictly from our own elevated executable location; never trust --install-dir / --runtime overrides.
    let self_exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let install_dir = self_exe
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "Missing executable parent directory".to_string())?;
    let user_sid = arg_value(args, "--user-sid")
        .filter(|s| is_valid_user_sid(s))
        .map(str::to_string)
        .or_else(|| current_process_user_sid().filter(|s| is_valid_user_sid(s)))
        .ok_or_else(|| "A valid Windows user SID is required to install LockSvc".to_string())?;
    let data_sddl = sddl_owner_data_dir(&user_sid)
        .ok_or_else(|| "Failed to build owner DACL for lock data directory".to_string())?;

    let src_svc = if install_dir.join("LiteWallpaper.LockSvc.exe").is_file() {
        install_dir.join("LiteWallpaper.LockSvc.exe")
    } else {
        install_dir.join("litewall-lock-svc.exe")
    };
    let src_tap = if install_dir.join("LiteWallpaper.LockTap.dll").is_file() {
        install_dir.join("LiteWallpaper.LockTap.dll")
    } else {
        install_dir.join("litewall_lock_tap.dll")
    };
    let src_runtime = if install_dir.join("LiteWallpaper.Runtime.exe").is_file() {
        install_dir.join("LiteWallpaper.Runtime.exe")
    } else {
        install_dir.join("LiteWallpaperRuntime.exe")
    };
    if !src_svc.is_file() || !src_tap.is_file() {
        return Err(format!(
            "Service binaries missing in {}",
            install_dir.display()
        ));
    }
    if path_or_ancestors_reparse(&self_exe)
        || path_or_ancestors_reparse(&src_svc)
        || path_or_ancestors_reparse(&src_tap)
    {
        return Err("Refusing to install service binaries from a reparse point".to_string());
    }
    let pinned_tap = PINNED_LOCK_TAP_SHA256.filter(|s| is_valid_sha256_hex(s));
    #[cfg(not(debug_assertions))]
    if pinned_tap.is_none() {
        return Err("LockTap pinned SHA-256 hash is missing in release build".to_string());
    }
    // Read & verify LockTap DLL once through a FILE_SHARE_READ-only locked handle (zero TOCTOU).
    let verified_tap_bytes = read_locked_and_verify_tap(&src_tap, pinned_tap)?;
    let runtime_exe = if src_runtime.is_file() && !path_or_ancestors_reparse(&src_runtime) {
        fs::canonicalize(&src_runtime)
            .map(|p| {
                let s = p.to_string_lossy().to_string();
                s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s)
            })
            .unwrap_or_else(|_| src_runtime.to_string_lossy().to_string())
    } else {
        let existing = read_policy().runtime_exe;
        if !existing.is_empty() && !path_or_ancestors_reparse(Path::new(&existing)) {
            existing
        } else {
            String::new()
        }
    };

    let lw_root = litewall_program_data();
    let root = lock_live_root();
    let bin = bin_dir();
    let sys = sys_dir();
    let data = data_dir();
    for p in [&lw_root, &root, &bin, &sys, &data] {
        if path_or_ancestors_reparse(p) {
            return Err(format!(
                "Refusing to use reparse point path: {}",
                p.display()
            ));
        }
    }
    let svc_dst = svc_dest();
    let dll_dst = dll_dest();
    let root_str = root.to_string_lossy().to_string();
    let bin_str = bin.to_string_lossy().to_string();
    let sys_str = sys.to_string_lossy().to_string();
    let data_str = data.to_string_lossy().to_string();
    let svc_dst_str = svc_dst.to_string_lossy().to_string();
    let dll_dst_str = dll_dst.to_string_lossy().to_string();

    fs::create_dir_all(&bin).map_err(|e| format!("mkdir bin_dir: {e}"))?;
    fs::create_dir_all(&sys).map_err(|e| format!("mkdir sys_dir: {e}"))?;
    fs::create_dir_all(&data).map_err(|e| format!("mkdir data_dir: {e}"))?;
    apply_protected_dacl(&root_str, SDDL_ADMIN_RX)?;
    apply_protected_dacl(&bin_str, SDDL_ADMIN_RX)?;
    apply_protected_dacl(&sys_str, SDDL_ADMIN_RX)?;
    apply_protected_dacl(&data_str, &data_sddl)?;
    ensure_state_file();

    unsafe {
        let scm = OpenSCManagerW(None, None, SC_MANAGER_ALL_ACCESS)
            .map_err(|e| format!("OpenSCManagerW failed hr=0x{:08X}", e.code().0 as u32))?;
        stop_and_delete_service(scm, LEGACY_POC_SERVICE);

        // Stop existing service before replacing binaries.
        let svc_name_w = to_wide_null(SERVICE_NAME);
        if let Ok(existing) = OpenServiceW(
            scm,
            PCWSTR(svc_name_w.as_ptr()),
            SERVICE_STOP | SERVICE_QUERY_STATUS,
        ) {
            let mut st = SERVICE_STATUS::default();
            if QueryServiceStatus(existing, &mut st).is_ok() && st.dwCurrentState != SERVICE_STOPPED
            {
                let _ = ControlService(existing, SERVICE_CONTROL_STOP, &mut st);
                let deadline = Instant::now() + Duration::from_secs(5);
                while Instant::now() < deadline {
                    if QueryServiceStatus(existing, &mut st).is_ok()
                        && st.dwCurrentState == SERVICE_STOPPED
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            let _ = CloseServiceHandle(existing);
        }

        if !self_exe.eq_ignore_ascii_case_path(&svc_dst) {
            if let Err(e) = copy_replace(&self_exe, &svc_dst) {
                let _ = CloseServiceHandle(scm);
                return Err(e);
            }
        }
        if !src_tap.eq_ignore_ascii_case_path(&dll_dst) {
            if let Err(e) = write_replace_bytes(&verified_tap_bytes, &dll_dst) {
                let _ = CloseServiceHandle(scm);
                return Err(e);
            }
        }
        let _ = apply_protected_dacl(&svc_dst_str, SDDL_ADMIN_RX);
        let _ = apply_protected_dacl(&dll_dst_str, SDDL_ADMIN_RX);

        let bin_cmd_w = to_wide_null(&format!("\"{svc_dst_str}\""));
        let disp_w = to_wide_null(DISPLAY_NAME);
        let svc = match OpenServiceW(scm, PCWSTR(svc_name_w.as_ptr()), SC_MANAGER_ALL_ACCESS) {
            Ok(existing) => {
                ChangeServiceConfigW(
                    existing,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    PCWSTR(bin_cmd_w.as_ptr()),
                    PCWSTR::null(),
                    None,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    PCWSTR(disp_w.as_ptr()),
                )
                .map_err(|e| {
                    let _ = CloseServiceHandle(existing);
                    let _ = CloseServiceHandle(scm);
                    format!("ChangeServiceConfigW failed hr=0x{:08X}", e.code().0 as u32)
                })?;
                existing
            }
            Err(_) => CreateServiceW(
                scm,
                PCWSTR(svc_name_w.as_ptr()),
                PCWSTR(disp_w.as_ptr()),
                SC_MANAGER_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                PCWSTR(bin_cmd_w.as_ptr()),
                PCWSTR::null(),
                None,
                PCWSTR::null(),
                PCWSTR::null(),
                PCWSTR::null(),
            )
            .map_err(|e| {
                let _ = CloseServiceHandle(scm);
                format!("CreateServiceW failed hr=0x{:08X}", e.code().0 as u32)
            })?,
        };

        let mut desc_w = to_wide_null(SERVICE_DESC);
        let desc = SERVICE_DESCRIPTIONW {
            lpDescription: PWSTR(desc_w.as_mut_ptr()),
        };
        let _ = ChangeServiceConfig2W(
            svc,
            SERVICE_CONFIG_DESCRIPTION,
            Some((&desc as *const SERVICE_DESCRIPTIONW) as *const c_void),
        );

        let mut actions = [
            SC_ACTION {
                Type: SC_ACTION_RESTART,
                Delay: 2000,
            },
            SC_ACTION {
                Type: SC_ACTION_RESTART,
                Delay: 2000,
            },
            SC_ACTION {
                Type: SC_ACTION_RESTART,
                Delay: 2000,
            },
        ];
        let fa = SERVICE_FAILURE_ACTIONSW {
            dwResetPeriod: 86_400,
            lpRebootMsg: PWSTR::null(),
            lpCommand: PWSTR::null(),
            cActions: actions.len() as u32,
            lpsaActions: actions.as_mut_ptr(),
        };
        let _ = ChangeServiceConfig2W(
            svc,
            SERVICE_CONFIG_FAILURE_ACTIONS,
            Some((&fa as *const SERVICE_FAILURE_ACTIONSW) as *const c_void),
        );

        // Persist trusted runtime_exe / user_sid exclusively in admin-only sys\policy.json.
        write_policy(&SvcPolicy {
            runtime_exe,
            user_sid,
        })?;

        // Start service and wait briefly for SERVICE_RUNNING.
        let _ = StartServiceW(svc, None);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut running = false;
        while Instant::now() < deadline {
            let mut st = SERVICE_STATUS::default();
            if QueryServiceStatus(svc, &mut st).is_ok() && st.dwCurrentState == SERVICE_RUNNING {
                running = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = CloseServiceHandle(svc);
        let _ = CloseServiceHandle(scm);

        // Remove legacy PoC directory cleanly if present.
        let poc = legacy_poc_dir();
        if poc.is_dir() {
            let _ = fs::remove_dir_all(&poc);
        }

        if running {
            log_line("Service installed (AUTO_START) and running");
            Ok(())
        } else {
            Err("Service created but did not reach SERVICE_RUNNING within 5s".to_string())
        }
    }
}

fn uninstall_service() -> Result<(), String> {
    unsafe {
        let scm = OpenSCManagerW(None, None, SC_MANAGER_ALL_ACCESS)
            .map_err(|e| format!("OpenSCManagerW failed hr=0x{:08X}", e.code().0 as u32))?;
        stop_and_delete_service(scm, SERVICE_NAME);
        stop_and_delete_service(scm, LEGACY_POC_SERVICE);
        let _ = CloseServiceHandle(scm);
    }
    let _ = fs::remove_file(dll_dest());
    let svc_dst = svc_dest();
    if fs::remove_file(&svc_dst).is_err() && svc_dst.is_file() {
        let w = to_wide_null(&svc_dst.to_string_lossy());
        unsafe {
            let _ = MoveFileExW(PCWSTR(w.as_ptr()), None, MOVEFILE_DELAY_UNTIL_REBOOT);
        }
    }
    let _ = fs::remove_dir(bin_dir());
    let sys = sys_dir();
    for f in ["state.json", "policy.json", "lock-svc.log", "lock-tap.log"] {
        let _ = fs::remove_file(sys.join(f));
    }
    let _ = fs::remove_dir(&sys);
    let poc = legacy_poc_dir();
    if poc.is_dir() {
        let _ = fs::remove_dir_all(&poc);
    }
    log_line("Service uninstalled cleanly");
    Ok(())
}

fn print_status_json() {
    let mut installed = false;
    let mut running = false;
    let mut auto_start = false;
    unsafe {
        if let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT) {
            let name_w = to_wide_null(SERVICE_NAME);
            if let Ok(svc) = OpenServiceW(
                scm,
                PCWSTR(name_w.as_ptr()),
                SERVICE_QUERY_STATUS | SERVICE_QUERY_CONFIG,
            ) {
                installed = true;
                let mut st = SERVICE_STATUS::default();
                if QueryServiceStatus(svc, &mut st).is_ok() {
                    running = st.dwCurrentState == SERVICE_RUNNING;
                }
                let mut needed = 0u32;
                let _ = QueryServiceConfigW(svc, None, 0, &mut needed);
                if needed > 0 && needed <= 16_384 {
                    let mut buf = vec![0u8; needed as usize];
                    if QueryServiceConfigW(
                        svc,
                        Some(buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW),
                        needed,
                        &mut needed,
                    )
                    .is_ok()
                    {
                        let cfg = &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW);
                        auto_start = cfg.dwStartType == SERVICE_AUTO_START;
                    }
                }
                let _ = CloseServiceHandle(svc);
            }
            let _ = CloseServiceHandle(scm);
        }
    }
    let (pend, blocked) = read_state_fields();
    let tripped = pend >= 2;
    let _ = SERVICE_START;
    println!(
        "{{\"installed\":{installed},\"running\":{running},\"auto_start\":{auto_start},\"pending_starts\":{pend},\"crash_guard_tripped\":{tripped},\"last_inject_blocked\":{blocked}}}"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--install-service") {
        match install_service(&args) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                log_line(&format!("install-service failed: {e}"));
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|a| a == "--uninstall-service") {
        match uninstall_service() {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                log_line(&format!("uninstall-service failed: {e}"));
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|a| a == "--reset-guard") {
        match reset_crash_guard_privileged() {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                log_line(&format!("reset-guard failed: {e}"));
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|a| a == "--status") {
        print_status_json();
        std::process::exit(0);
    }
    if args.iter().any(|a| a == "--console") {
        run_watch_loop();
        return;
    }

    let mut name_w = to_wide_null(SERVICE_NAME);
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(name_w.as_mut_ptr()),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR::null(),
            lpServiceProc: None,
        },
    ];
    if let Err(e) = unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } {
        log_line(&format!(
            "StartServiceCtrlDispatcherW failed hr=0x{:08X}",
            e.code().0 as u32
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_user_sid_and_owner_sddl_reject_injection_and_broad_groups() {
        let ok_sid = "S-1-5-21-123456789-234567890-345678901-1001";
        assert!(is_valid_user_sid(ok_sid));
        let sddl = sddl_owner_data_dir(ok_sid).unwrap();
        assert!(sddl.contains(ok_sid));
        assert!(!sddl.contains(";;;BU)"));
        assert!(!is_valid_user_sid(""));
        assert!(!is_valid_user_sid("S-1-5-18"));
        assert!(!is_valid_user_sid("BU"));
        assert!(!is_valid_user_sid("S-1-5-21-1-2-3-4)(A;;FA;;;WD"));
        assert!(sddl_owner_data_dir("S-1-5-21-1-2-3").is_none());
    }

    #[test]
    fn expected_logonui_path_matches_exact_system32_binary() {
        assert!(is_expected_logonui_path(
            r"C:\Windows\System32\LogonUI.exe",
            r"C:\Windows"
        ));
        assert!(is_expected_logonui_path(
            r"c:\windows\system32\logonui.exe",
            r"C:\WINDOWS\"
        ));
        assert!(!is_expected_logonui_path(
            r"C:\Users\alice\LogonUI.exe",
            r"C:\Windows"
        ));
        assert!(!is_expected_logonui_path(
            r"C:\Windows\Temp\LogonUI.exe",
            r"C:\Windows"
        ));
    }

    #[test]
    fn sha256_and_locked_tap_verification_reject_tamper() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let dir = std::env::temp_dir().join(format!(
            "lw-svc-tap-hash-{}",
            unsafe { GetCurrentProcessId() }
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("tap.dll");
        fs::write(&p, b"abc").unwrap();
        let good = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let bad = "1111111111111111111111111111111111111111111111111111111111111111";
        assert_eq!(read_locked_and_verify_tap(&p, Some(good)).unwrap(), b"abc");
        assert!(read_locked_and_verify_tap(&p, Some(bad)).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
