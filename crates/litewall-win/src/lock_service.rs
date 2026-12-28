//! Client helpers for the optional `LiteWallpaperLockSvc` SYSTEM service that
//! powers native Windows `Win+L` live lock screen video and instant boot launch.

use crate::fileio;
use crate::handles::OwnedHandle;
use crate::imaging;
use crate::strings::to_wide;
use litewall_core::lock_screen::LockScreenSettings;
use litewall_core::sha256::{constant_time_eq_hex, is_valid_sha256_hex, Sha256};
use litewall_core::{Error, Json, Result};
use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_SUCCESS, GENERIC_READ, HLOCAL, WAIT_OBJECT_0,
};
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSidToSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT,
};
use windows::Win32::Security::{
    AclSizeInformation, EqualSid, GetAce, GetAclInformation, ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
    ACL_SIZE_INFORMATION, DACL_SECURITY_INFORMATION, INHERIT_ONLY_ACE,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDriveTypeW, GetFileAttributesW, GetFileSizeEx, GetFileType, ReadFile,
    FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_READ, FILE_TYPE_DISK,
    INVALID_FILE_ATTRIBUTES, OPEN_EXISTING,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceConfigW, QueryServiceStatus,
    QUERY_SERVICE_CONFIGW, SC_MANAGER_CONNECT, SERVICE_AUTO_START, SERVICE_QUERY_CONFIG,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS,
};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE};

pub const LOCK_SERVICE_NAME: &str = "LiteWallpaperLockSvc";
const CACHE_MAGIC: u32 = 0x4C57_4630; // "LWF0"
const MAX_STAGED_VIDEO_BYTES: u64 = 512 * 1024 * 1024;
const DRIVE_FIXED: u32 = 3;
const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
const FILE_ATTRIBUTE_ENCRYPTED: u32 = 0x0000_4000;
const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
const ERROR_CANCELLED: u32 = 1223;
const MAX_LOCK_BINARY_BYTES: u64 = 16 * 1024 * 1024;
const PINNED_LOCK_SVC_SHA256: Option<&str> = option_env!("LITEWALL_LOCK_SVC_SHA256");
const PINNED_LOCK_TAP_SHA256: Option<&str> = option_env!("LITEWALL_LOCK_TAP_SHA256");

fn pinned_hash(opt: Option<&'static str>) -> Option<&'static str> {
    opt.filter(|s| is_valid_sha256_hex(s))
}

fn is_reparse_point(path: &Path) -> bool {
    let wide = to_wide(&path.to_string_lossy());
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

/// Opens a file with `FILE_SHARE_READ` only (no write/delete sharing), blocking any
/// concurrent overwrite, rename, or unlink while the returned `OwnedHandle` stays alive.
fn open_locked_read(path: &Path) -> Result<OwnedHandle> {
    if path_or_ancestors_reparse(path) {
        return Err(Error::new(format!(
            "Refusing to open reparse point: {}",
            path.display()
        )));
    }
    let wide = to_wide(&path.to_string_lossy());
    let raw = unsafe {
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
    .map_err(|e| Error::new(format!("Could not lock helper {}: 0x{:08X}", path.display(), e.code().0 as u32)))?;
    let owned = OwnedHandle::new(raw)
        .ok_or_else(|| Error::new("Invalid helper file handle."))?;
    let ftype = unsafe { GetFileType(owned.get()) };
    if ftype != FILE_TYPE_DISK {
        return Err(Error::new("Helper binary must be a regular disk file."));
    }
    Ok(owned)
}

fn open_and_verify_locked(path: &Path, expected_sha256: &str, max_bytes: u64) -> Result<OwnedHandle> {
    if !is_valid_sha256_hex(expected_sha256) {
        return Err(Error::new("Invalid pinned SHA-256 hash configuration."));
    }
    let handle = open_locked_read(path)?;
    let mut size = 0i64;
    if unsafe { GetFileSizeEx(handle.get(), &mut size) }.is_err()
        || size <= 0
        || (size as u64) > max_bytes
    {
        return Err(Error::new("Lock service helper file size is invalid."));
    }
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let mut read = 0u32;
        if unsafe { ReadFile(handle.get(), Some(&mut buf), Some(&mut read), None) }.is_err() {
            return Err(Error::new("Failed reading lock service helper for verification."));
        }
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read as usize]);
    }
    let actual = hasher.finalize_hex();
    if !constant_time_eq_hex(&actual, expected_sha256) {
        return Err(Error::new(format!(
            "Integrity check failed for {} (expected {}, got {}). Reinstall Lite Wallpaper from the official release.",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("helper"),
            &expected_sha256[..12],
            &actual[..12]
        )));
    }
    Ok(handle)
}

fn dacl_allows_only_admin_write(path: &Path) -> bool {
    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
    const WRITE_MASK: u32 = 0x4000_0000 // GENERIC_WRITE
        | 0x1000_0000 // GENERIC_ALL
        | 0x0001_0000 // DELETE
        | 0x0004_0000 // WRITE_DAC
        | 0x0008_0000 // WRITE_OWNER
        | 0x0000_0002 // FILE_WRITE_DATA / FILE_ADD_FILE
        | 0x0000_0004 // FILE_APPEND_DATA / FILE_ADD_SUBDIRECTORY
        | 0x0000_0010 // FILE_WRITE_EA
        | 0x0000_0040 // FILE_DELETE_CHILD
        | 0x0000_0100; // FILE_WRITE_ATTRIBUTES
    let wide = to_wide(&path.to_string_lossy());
    let allowed_admin_sids_w = [
        to_wide("S-1-5-18"), // NT AUTHORITY\SYSTEM
        to_wide("S-1-5-32-544"), // BUILTIN\Administrators
        to_wide("S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464"), // NT SERVICE\TrustedInstaller
    ];
    let mut sid_ptrs = [PSID::default(); 3];
    unsafe {
        for (i, sw) in allowed_admin_sids_w.iter().enumerate() {
            if ConvertStringSidToSidW(PCWSTR(sw.as_ptr()), &mut sid_ptrs[i]).is_err()
                || sid_ptrs[i].0.is_null()
            {
                for s in sid_ptrs {
                    if !s.0.is_null() {
                        let _ = LocalFree(Some(HLOCAL(s.0)));
                    }
                }
                return false;
            }
        }
        let mut owner_sid = PSID::default();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let err = GetNamedSecurityInfoW(
            PCWSTR(wide.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner_sid),
            None,
            Some(&mut dacl),
            None,
            &mut sd,
        );
        let mut safe = false;
        if err == ERROR_SUCCESS
            && !owner_sid.0.is_null()
            && sid_ptrs.iter().any(|s| EqualSid(owner_sid, *s).is_ok())
            && !dacl.is_null()
        {
            let mut info = ACL_SIZE_INFORMATION::default();
            if GetAclInformation(
                dacl as *const ACL,
                (&mut info as *mut ACL_SIZE_INFORMATION).cast::<c_void>(),
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
            .is_ok()
                && info.AceCount > 0
            {
                safe = true;
                for i in 0..info.AceCount {
                    let mut ace_ptr: *mut c_void = std::ptr::null_mut();
                    if GetAce(dacl as *const ACL, i, &mut ace_ptr).is_err() || ace_ptr.is_null() {
                        safe = false;
                        break;
                    }
                    let hdr = &*(ace_ptr as *const ACE_HEADER);
                    if hdr.AceType != ACCESS_ALLOWED_ACE_TYPE
                        || (hdr.AceFlags & (INHERIT_ONLY_ACE.0 as u8)) != 0
                    {
                        continue;
                    }
                    let ace = &*(ace_ptr as *const ACCESS_ALLOWED_ACE);
                    if (ace.Mask & WRITE_MASK) == 0 {
                        continue;
                    }
                    let ace_sid = PSID((&ace.SidStart as *const u32).cast_mut().cast());
                    if !sid_ptrs.iter().any(|s| EqualSid(ace_sid, *s).is_ok()) {
                        safe = false;
                        break;
                    }
                }
            }
        }
        let _ = PWSTR::null();
        if !sd.0.is_null() {
            let _ = LocalFree(Some(HLOCAL(sd.0)));
        }
        for s in sid_ptrs {
            if !s.0.is_null() {
                let _ = LocalFree(Some(HLOCAL(s.0)));
            }
        }
        safe
    }
}

fn is_admin_protected_binary(path: &Path) -> bool {
    if path_or_ancestors_reparse(path) || !path.is_file() {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    dacl_allows_only_admin_write(path) && dacl_allows_only_admin_write(parent)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NativeLockServiceStatus {
    pub installed: bool,
    pub running: bool,
    pub auto_start: bool,
    pub pending_starts: u64,
    pub crash_guard_tripped: bool,
    pub last_inject_blocked: bool,
    pub service_exe_present: bool,
}

pub fn program_data_root() -> PathBuf {
    std::env::var_os("PROGRAMDATA")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
}

pub fn lock_live_bin_dir() -> PathBuf {
    program_data_root()
        .join("LiteWallpaper")
        .join("lock-live")
        .join("bin")
}

pub fn lock_live_sys_dir() -> PathBuf {
    program_data_root()
        .join("LiteWallpaper")
        .join("lock-live")
        .join("sys")
}

pub fn lock_live_data_dir() -> PathBuf {
    program_data_root()
        .join("LiteWallpaper")
        .join("lock-live")
        .join("data")
}

pub fn find_lock_service_binaries(install_dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let svc = ["LiteWallpaper.LockSvc.exe", "litewall-lock-svc.exe"]
        .into_iter()
        .map(|n| install_dir.join(n))
        .find(|p| p.is_file())?;
    let tap = ["LiteWallpaper.LockTap.dll", "litewall_lock_tap.dll"]
        .into_iter()
        .map(|n| install_dir.join(n))
        .find(|p| p.is_file())?;
    Some((svc, tap))
}

fn read_state_fields() -> (u64, bool) {
    let sys_state = lock_live_sys_dir().join("state.json");
    let state_path = if sys_state.is_file() {
        sys_state
    } else {
        lock_live_data_dir().join("state.json")
    };
    let Ok(val) = fileio::read_json(&state_path, 4096) else {
        return (0, false);
    };
    let pend = val
        .get("pending_starts")
        .and_then(Json::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
        .map(|n| n as u64)
        .unwrap_or(0);
    let blocked = val.bool_field("last_inject_blocked").unwrap_or(false);
    (pend, blocked)
}

fn service_status_cache() -> &'static std::sync::Mutex<Option<(std::time::Instant, NativeLockServiceStatus)>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<Option<(std::time::Instant, NativeLockServiceStatus)>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn invalidate_service_status_cache() {
    if let Ok(mut g) = service_status_cache().lock() {
        *g = None;
    }
}

pub fn query_service_status_cached() -> NativeLockServiceStatus {
    if let Ok(g) = service_status_cache().lock() {
        if let Some((at, ref st)) = *g {
            if at.elapsed() < Duration::from_secs(30) {
                return st.clone();
            }
        }
    }
    let fresh = query_service_status();
    if let Ok(mut g) = service_status_cache().lock() {
        *g = Some((std::time::Instant::now(), fresh.clone()));
    }
    fresh
}

pub fn query_service_status() -> NativeLockServiceStatus {
    let mut status = NativeLockServiceStatus::default();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            status.service_exe_present = find_lock_service_binaries(dir).is_some();
        }
    }
    unsafe {
        if let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT) {
            let name_w = to_wide(LOCK_SERVICE_NAME);
            if let Ok(svc) = OpenServiceW(
                scm,
                PCWSTR(name_w.as_ptr()),
                SERVICE_QUERY_STATUS | SERVICE_QUERY_CONFIG,
            ) {
                status.installed = true;
                let mut st = SERVICE_STATUS::default();
                if QueryServiceStatus(svc, &mut st).is_ok() {
                    status.running = st.dwCurrentState == SERVICE_RUNNING;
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
                        status.auto_start = cfg.dwStartType == SERVICE_AUTO_START;
                    }
                }
                let _ = CloseServiceHandle(svc);
            }
            let _ = CloseServiceHandle(scm);
        }
    }
    let (pend, blocked) = read_state_fields();
    status.pending_starts = pend;
    status.crash_guard_tripped = pend >= 2;
    status.last_inject_blocked = blocked;
    status
}

fn run_elevated_and_wait(exe: &Path, args: &str, timeout: Duration) -> Result<u32> {
    let verb_w = to_wide("runas");
    let exe_w = to_wide(&exe.to_string_lossy());
    let args_w = to_wide(args);
    let cwd_w = exe
        .parent()
        .map(|p| to_wide(&p.to_string_lossy()))
        .unwrap_or_else(|| to_wide(""));
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb_w.as_ptr()),
        lpFile: PCWSTR(exe_w.as_ptr()),
        lpParameters: PCWSTR(args_w.as_ptr()),
        lpDirectory: if cwd_w.len() > 1 {
            PCWSTR(cwd_w.as_ptr())
        } else {
            PCWSTR::null()
        },
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut sei).is_err() {
            let gle = GetLastError().0;
            if gle == ERROR_CANCELLED {
                return Err(Error::new("Admin permission cancelled"));
            }
            return Err(Error::new(format!(
                "Could not launch elevated helper (error {gle})"
            )));
        }
        let hproc = sei.hProcess;
        if hproc.is_invalid() || hproc.0.is_null() {
            return Err(Error::new("Elevated helper process handle unavailable"));
        }
        let wait = WaitForSingleObject(hproc, timeout.as_millis().min(60_000) as u32);
        let mut exit_code = 1u32;
        if wait == WAIT_OBJECT_0 {
            let _ = GetExitCodeProcess(hproc, &mut exit_code);
        } else {
            let _ = CloseHandle(hproc);
            return Err(Error::new("Timed out waiting for service setup"));
        }
        let _ = CloseHandle(hproc);
        Ok(exit_code)
    }
}

pub fn install_service_elevated(
    install_dir: &Path,
    _runtime_exe: &Path,
) -> Result<NativeLockServiceStatus> {
    let Some(expected_svc) = pinned_hash(PINNED_LOCK_SVC_SHA256) else {
        return Err(Error::new(
            "Lock service integrity hash is missing in this build. Use the official release installer.",
        ));
    };
    let Some(expected_tap) = pinned_hash(PINNED_LOCK_TAP_SHA256) else {
        return Err(Error::new(
            "Lock helper DLL integrity hash is missing in this build. Use the official release installer.",
        ));
    };
    let user_sid = crate::ipc::task_user_sid().unwrap_or_default();
    let args = format!("--install-service --user-sid \"{user_sid}\"");

    let Some((local_svc, local_tap)) = find_lock_service_binaries(install_dir) else {
        return Err(Error::new(
            "LiteWallpaper.LockSvc.exe or LiteWallpaper.LockTap.dll is missing.",
        ));
    };
    let _svc_lock = open_and_verify_locked(&local_svc, expected_svc, MAX_LOCK_BINARY_BYTES)?;
    let _tap_lock = open_and_verify_locked(&local_tap, expected_tap, MAX_LOCK_BINARY_BYTES)?;

    // Both FILE_SHARE_READ-only handles stay open across runas launch and execution (zero TOCTOU).
    let exit_code = run_elevated_and_wait(&local_svc, &args, Duration::from_secs(25))?;
    drop((_svc_lock, _tap_lock));
    if exit_code != 0 {
        return Err(Error::new(format!(
            "Lock service install failed (code {exit_code}). Check ProgramData\\LiteWallpaper\\lock-live\\sys\\lock-svc.log."
        )));
    }
    Ok(query_service_status())
}

pub fn uninstall_service_elevated(install_dir: &Path) -> Result<NativeLockServiceStatus> {
    let bin_svc = lock_live_bin_dir().join("LiteWallpaper.LockSvc.exe");
    let (svc_exe, _svc_lock) = if is_admin_protected_binary(&bin_svc) {
        let sl = open_locked_read(&bin_svc)?;
        (bin_svc, sl)
    } else if let Some((local_svc, _)) = find_lock_service_binaries(install_dir) {
        let Some(expected_svc) = pinned_hash(PINNED_LOCK_SVC_SHA256) else {
            return Err(Error::new(
                "Refusing to run unverified lock service uninstaller.",
            ));
        };
        let sl = open_and_verify_locked(&local_svc, expected_svc, MAX_LOCK_BINARY_BYTES)?;
        (local_svc, sl)
    } else {
        return Ok(query_service_status());
    };
    let exit_code =
        run_elevated_and_wait(&svc_exe, "--uninstall-service", Duration::from_secs(15))?;
    drop(_svc_lock);
    if exit_code != 0 {
        return Err(Error::new(format!(
            "Lock service removal failed (code {exit_code})."
        )));
    }
    Ok(query_service_status())
}

pub fn reset_crash_guard() -> Result<()> {
    let bin_svc = lock_live_bin_dir().join("LiteWallpaper.LockSvc.exe");
    if !bin_svc.is_file() {
        return Ok(());
    }
    if !is_admin_protected_binary(&bin_svc) {
        return Err(Error::new(
            "Protected lock service binary permissions are invalid.",
        ));
    }
    let _svc_lock = open_locked_read(&bin_svc)?;
    let exit_code = run_elevated_and_wait(&bin_svc, "--reset-guard", Duration::from_secs(15))?;
    drop(_svc_lock);
    if exit_code != 0 {
        return Err(Error::new(format!(
            "Crash guard reset failed (code {exit_code})."
        )));
    }
    Ok(())
}

fn file_size_and_mtime(path: &Path) -> Option<(u64, u64)> {
    let meta = fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some((meta.len(), mtime))
}

fn needs_system_staging(video_path: &Path) -> bool {
    let raw = video_path.to_string_lossy();
    if raw.starts_with(r"\\") {
        return true;
    }
    let low = raw.to_ascii_lowercase();
    if low.contains(r"\onedrive") {
        return true;
    }
    if raw.len() >= 3 && raw.as_bytes().get(1) == Some(&b':') {
        let root = format!("{}\\", &raw[..2]);
        let root_w = to_wide(&root);
        let dtype = unsafe { GetDriveTypeW(PCWSTR(root_w.as_ptr())) };
        if dtype != DRIVE_FIXED {
            return true;
        }
    }
    let path_w = to_wide(&raw);
    let attrs = unsafe { GetFileAttributesW(PCWSTR(path_w.as_ptr())) };
    if attrs != INVALID_FILE_ATTRIBUTES {
        let risky = FILE_ATTRIBUTE_ENCRYPTED
            | FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
        if (attrs & risky) != 0 {
            return true;
        }
    }
    false
}

fn stage_video_if_needed(data_dir: &Path, video_path: &Path) -> PathBuf {
    if !needs_system_staging(video_path) {
        return video_path.to_path_buf();
    }
    let Some((size, mtime)) = file_size_and_mtime(video_path) else {
        return video_path.to_path_buf();
    };
    if size == 0 || size > MAX_STAGED_VIDEO_BYTES {
        return video_path.to_path_buf();
    }
    let ext = video_path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("mp4");
    let staged = data_dir.join(format!("staged-video.{ext}"));
    let meta_file = data_dir.join("staged-video.meta");
    let expected_meta = format!("{}|{size}|{mtime}", video_path.to_string_lossy());
    if staged.is_file() {
        if let Ok(existing) = fs::read_to_string(&meta_file) {
            if existing.trim() == expected_meta {
                return staged;
            }
        }
    }
    let tmp = data_dir.join(format!("staged-video.{ext}.tmp"));
    if fs::copy(video_path, &tmp).is_ok() && fs::rename(&tmp, &staged).is_ok() {
        let _ = fs::write(&meta_file, expected_meta);
        staged
    } else {
        let _ = fs::remove_file(&tmp);
        video_path.to_path_buf()
    }
}

fn compute_canvas_size(screen_w: i32, screen_h: i32, max_width: u32) -> (u32, u32) {
    let sw = if screen_w > 0 { screen_w as u32 } else { 1920 };
    let sh = if screen_h > 0 { screen_h as u32 } else { 1080 };
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let effective_max = if cores < 4 {
        max_width.min(1280)
    } else {
        max_width
    }
    .max(320);
    let max_dim = sw.max(sh);
    let (mut cw, mut ch) = if max_dim > effective_max {
        let scale = f64::from(effective_max) / f64::from(max_dim);
        (
            (f64::from(sw) * scale).round() as u32,
            (f64::from(sh) * scale).round() as u32,
        )
    } else {
        (sw, sh)
    };
    cw = cw.max(64) & !1;
    ch = ch.max(64) & !1;
    (cw, ch)
}

fn frame0_header_matches(cache_path: &Path, w: u32, h: u32, size: u64, mtime: u64) -> bool {
    use std::io::Read;
    let Ok(mut f) = fs::File::open(cache_path) else {
        return false;
    };
    let mut hdr = [0u8; 28];
    if f.read_exact(&mut hdr).is_err() {
        return false;
    }
    let magic = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
    let cw = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
    let ch = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]);
    let csize = u64::from_le_bytes([
        hdr[12], hdr[13], hdr[14], hdr[15], hdr[16], hdr[17], hdr[18], hdr[19],
    ]);
    let cmtime = u64::from_le_bytes([
        hdr[20], hdr[21], hdr[22], hdr[23], hdr[24], hdr[25], hdr[26], hdr[27],
    ]);
    magic == CACHE_MAGIC && cw == w && ch == h && csize == size && cmtime == mtime
}

fn write_frame0_from_poster(
    poster_path: &Path,
    cache_path: &Path,
    cw: u32,
    ch: u32,
    video_size: u64,
    video_mtime: u64,
) {
    unsafe {
        let co_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let res = (|| -> Option<()> {
            let wic = imaging::factory().ok()?;
            let wide = to_wide(&poster_path.to_string_lossy());
            let decoder = wic
                .CreateDecoderFromFilename(
                    PCWSTR(wide.as_ptr()),
                    None,
                    GENERIC_READ,
                    WICDecodeMetadataCacheOnLoad,
                )
                .ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let conv = wic.CreateFormatConverter().ok()?;
            let src_iface: IWICBitmapSource = frame.cast().ok()?;
            conv.Initialize(
                &src_iface,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
            let mut sw = 0u32;
            let mut sh = 0u32;
            conv.GetSize(&mut sw, &mut sh).ok()?;
            if sw == 0 || sh == 0 || sw > 16_384 || sh > 16_384 {
                return None;
            }
            let src_stride = sw.checked_mul(4)?;
            let src_bytes = src_stride.checked_mul(sh)?;
            let mut src_buf = vec![0u8; src_bytes as usize];
            conv.CopyPixels(std::ptr::null(), src_stride, &mut src_buf)
                .ok()?;

            let dst_w = cw as usize;
            let dst_h = ch as usize;
            let dst_px = dst_w.checked_mul(dst_h)?;
            let dst_bytes = dst_px.checked_mul(4)?;
            let mut out = Vec::with_capacity(28usize.checked_add(dst_bytes)?);
            out.extend_from_slice(&CACHE_MAGIC.to_le_bytes());
            out.extend_from_slice(&cw.to_le_bytes());
            out.extend_from_slice(&ch.to_le_bytes());
            out.extend_from_slice(&video_size.to_le_bytes());
            out.extend_from_slice(&video_mtime.to_le_bytes());
            out.resize(28 + dst_bytes, 0);

            let scale = (dst_w as f64 / sw as f64).max(dst_h as f64 / sh as f64);
            let crop_w = (dst_w as f64 / scale).min(sw as f64);
            let crop_h = (dst_h as f64 / scale).min(sh as f64);
            let off_x = ((sw as f64 - crop_w) * 0.5).max(0.0);
            let off_y = ((sh as f64 - crop_h) * 0.5).max(0.0);
            let xmap: Vec<usize> = (0..dst_w)
                .map(|dx| {
                    ((off_x + (dx as f64 + 0.5) * crop_w / dst_w as f64) as usize)
                        .min(sw as usize - 1)
                })
                .collect();
            let src_u32 = std::slice::from_raw_parts(
                src_buf.as_ptr() as *const u32,
                (sw as usize) * (sh as usize),
            );
            let dst_u32 = std::slice::from_raw_parts_mut(
                out[28..].as_mut_ptr() as *mut u32,
                dst_px,
            );
            for dy in 0..dst_h {
                let sy = ((off_y + (dy as f64 + 0.5) * crop_h / dst_h as f64) as usize)
                    .min(sh as usize - 1);
                let srow = &src_u32[sy * sw as usize..(sy + 1) * sw as usize];
                let drow = &mut dst_u32[dy * dst_w..(dy + 1) * dst_w];
                for (dp, &sx) in drow.iter_mut().zip(xmap.iter()) {
                    *dp = srow[sx] | 0xFF00_0000;
                }
            }
            let tmp = cache_path.with_extension("bgra.tmp");
            if fs::write(&tmp, &out).is_ok() {
                let _ = fs::rename(&tmp, cache_path);
            }
            Some(())
        })();
        let _ = res;
        if co_ok {
            CoUninitialize();
        }
    }
}

pub fn sync_native_lock_config(
    settings: &LockScreenSettings,
    video_path: Option<&Path>,
    poster_path: Option<&Path>,
    _runtime_exe: &Path,
) -> Result<()> {
    let data_dir = lock_live_data_dir();
    if !data_dir.is_dir() {
        return Ok(());
    }
    let effective_video = if settings.native_live_lock_enabled {
        video_path
            .filter(|p| p.is_file())
            .map(|p| stage_video_if_needed(&data_dir, p))
    } else {
        video_path.map(Path::to_path_buf)
    };
    let enabled = settings.native_live_lock_enabled && effective_video.is_some();

    let mut cfg = Json::object();
    cfg.set("enabled", enabled)
        .set(
            "video_path",
            effective_video
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
        )
        .set("max_width", 1920)
        .set("pause_on_password", settings.native_pause_on_pin)
        .set("fast_boot_launch", settings.fast_boot_launch)
        .set("debug_dump", false);
    fileio::write_json(&data_dir.join("config.json"), &cfg)?;

    if enabled {
        if let (Some(vid), Some(poster)) = (effective_video, poster_path.filter(|p| p.is_file())) {
            if let Some((vsize, vmtime)) = file_size_and_mtime(&vid) {
                let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
                let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };
                let (cw, ch) = compute_canvas_size(sw, sh, 1920);
                let cache_path = data_dir.join("frame0.bgra");
                if !frame0_header_matches(&cache_path, cw, ch, vsize, vmtime) {
                    let poster_owned = poster.to_path_buf();
                    let _ = std::thread::Builder::new()
                        .name("lw-frame0-cache".to_string())
                        .spawn(move || {
                            write_frame0_from_poster(
                                &poster_owned,
                                &cache_path,
                                cw,
                                ch,
                                vsize,
                                vmtime,
                            );
                        });
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_size_handles_landscape_portrait_and_ultrawide() {
        let (w1, h1) = compute_canvas_size(2560, 1440, 1920);
        assert!(w1.max(h1) <= 1920 && w1 % 2 == 0 && h1 % 2 == 0);
        let (w2, h2) = compute_canvas_size(1440, 2560, 1920);
        assert!(h2 >= w2 && h2 <= 1920 && w2 % 2 == 0 && h2 % 2 == 0);
        let (w3, h3) = compute_canvas_size(3440, 1440, 1920);
        assert!(w3 <= 1920 && h3 < w3 && w3 % 2 == 0 && h3 % 2 == 0);
        let (w4, h4) = compute_canvas_size(1366, 768, 1920);
        assert!(w4 <= 1366 && h4 <= 768 && w4 % 2 == 0 && h4 % 2 == 0);
    }

    #[test]
    fn status_default_and_paths_resolve() {
        let st = NativeLockServiceStatus::default();
        assert!(!st.installed && !st.running && !st.crash_guard_tripped);
        assert!(lock_live_data_dir().ends_with(r"LiteWallpaper\lock-live\data"));
        assert!(lock_live_bin_dir().ends_with(r"LiteWallpaper\lock-live\bin"));
    }

    #[test]
    fn locked_hash_verification_blocks_tamper_and_concurrent_write() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!(
            "lw-lock-hash-test-{}",
            unsafe { windows::Win32::System::Threading::GetCurrentProcessId() }
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("helper.bin");
        fs::write(&file, b"abc").unwrap();

        let good_hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let bad_hash = "0000000000000000000000000000000000000000000000000000000000000000";
        assert!(open_and_verify_locked(&file, bad_hash, MAX_LOCK_BINARY_BYTES).is_err());

        let locked = open_and_verify_locked(&file, good_hash, MAX_LOCK_BINARY_BYTES)
            .expect("matching SHA-256 opens locked handle");
        // Write and delete must fail while FILE_SHARE_READ-only handle is held.
        assert!(fs::OpenOptions::new().write(true).open(&file).is_err());
        assert!(fs::remove_file(&file).is_err());
        // Concurrent read-only open with read+delete share flags (matching OS loader) succeeds.
        assert!(fs::OpenOptions::new()
            .read(true)
            .share_mode(0x0000_0001 | 0x0000_0004)
            .open(&file)
            .is_ok());
        // Normal user temp files must NOT pass admin-protected DACL allowlist check,
        // while Windows system binaries MUST pass.
        assert!(!is_admin_protected_binary(&file));
        assert!(is_admin_protected_binary(Path::new(
            r"C:\Windows\System32\cmd.exe"
        )));

        drop(locked);
        let _ = fs::remove_dir_all(&dir);
    }
}
