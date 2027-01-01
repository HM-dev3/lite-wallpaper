//! In-process Windows 11 `LogonUI.exe` XAML Lock Screen Live Wallpaper helper DLL.
//!
//! Replaces `LockLogonImage` and `SwapLockLogonImage` with a Media Foundation
//! decoded `WriteableBitmap` behind the native Windows 11 Clock, Date, Weather,
//! Notifications, and PIN/Hello sign-in controls.
//!
//! Safety architecture (workspace release profile uses `panic = "abort"`):
//! - Zero `.unwrap()`, `.expect()`, or unchecked slice indexing anywhere.
//! - Persistent 2-session crash guard (`state.json`: `pending_starts >= 2` skips).
//! - Instant fail-safe restore on decoder error, missing elements, timeout, or 3 UI errors.
//! - Automatic stock image restore during `DisplayMessageUserControl` / `SM_SHUTTINGDOWN`.

#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};

use windows::core::{GUID, HRESULT, HSTRING, Interface, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, FALSE, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, TRUE, WPARAM,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, ID3D11Device,
    ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8X8_UNORM,
};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaType, IMFSample,
    IMFSourceReader, MFCreateAttributes, MFCreateDXGIDeviceManager, MFCreateMediaType,
    MFCreateSourceReaderFromURL, MFMediaType_Video, MFShutdown, MFStartup, MFVideoArea,
    MFVideoFormat_ARGB32, MFVideoFormat_RGB32, MFSTARTUP_NOSOCKET, MF_MT_DEFAULT_STRIDE,
    MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_D3D_MANAGER, MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_VERSION,
};
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0, PropVariantClear,
};
use windows::Win32::Storage::FileSystem::{
    GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT, INVALID_FILE_ATTRIBUTES,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::DisableThreadLibraryCalls;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::Win32::System::Threading::{
    CreateThread, GetCurrentProcessId, GetCurrentThreadId, LPTHREAD_START_ROUTINE,
};
use windows::Win32::System::Variant::VT_I8;
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, EnumWindows, GetClassNameW, GetSystemMetrics, GetWindowThreadProcessId,
    IsWindow, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, SM_CXSCREEN,
    SM_CYSCREEN, SM_SHUTTINGDOWN, WH_GETMESSAGE, WM_NULL,
};

const MAX_LOG_BYTES: u64 = 512 * 1024;
const CACHE_MAGIC: u32 = 0x4C57_4630; // "LWF0"
const FAIL_SAFE_MS: u64 = 30_000;
const MIN_MISS_TRIES: u32 = 20;
const MAX_ERRORS: u32 = 3;
const ERR_WINDOW_MS: u64 = 30_000;
const ERR_THROTTLE_MS: u64 = 500;
const STRETCH_UNIFORM_TO_FILL: i32 = 3;
const VISIBILITY_VISIBLE: i32 = 0;

// SDK-verified GUIDs (Windows Kits 10.0.26100.0)
const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_C000_000000000046);
const IID_IINSPECTABLE: GUID = GUID::from_u128(0xAF86E2E0_B12D_4C6A_9C5A_D7AA65101E90);
const IID_IWINDOW_STATICS: GUID = GUID::from_u128(0x93328409_4ea1_4afa_83dc_0c4e73e88bb1);
const IID_IWINDOW: GUID = GUID::from_u128(0x3276167d_c9f6_462d_9de2_ae4c1fd8c2e5);
const IID_IDEPENDENCY_OBJECT: GUID = GUID::from_u128(0x5c526665_f60e_4912_af59_5fe0680f089d);
const IID_IUI_ELEMENT: GUID = GUID::from_u128(0x676d0be9_b65c_41c6_ba40_58cf87f201c1);
const IID_IFRAMEWORK_ELEMENT: GUID = GUID::from_u128(0xa391d09b_4a99_4b7c_9d8d_6fa5d01f6fbf);
const IID_IVISUAL_TREE_HELPER_STATICS: GUID =
    GUID::from_u128(0xe75758c4_d25d_4b1d_971f_596f17f12baa);
const IID_IIMAGE: GUID = GUID::from_u128(0x495b7402_9af3_4e50_aa90_03388f3086d2);
const IID_IIMAGE_SOURCE: GUID = GUID::from_u128(0x737ef309_ea41_4d96_a71c_98e98efcab07);
const IID_IWRITEABLE_BITMAP_FACTORY: GUID =
    GUID::from_u128(0x5563ebb1_3ef2_42c5_9c6d_1cf5dcc041ff);
const IID_IWRITEABLE_BITMAP: GUID = GUID::from_u128(0xbf0b7e6f_df7c_4a85_8413_a1216285835c);
const IID_IBUFFER_BYTE_ACCESS: GUID = GUID::from_u128(0x905a0fef_bc53_11df_8c49_001e4fc686da);

// ---------- Globals ----------

static STARTED: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
static TEARDOWN: AtomicBool = AtomicBool::new(false);
static TORN_DOWN: AtomicBool = AtomicBool::new(false);
static DECODE_DEAD: AtomicBool = AtomicBool::new(false);
static PUBLISHED_LIVE: AtomicBool = AtomicBool::new(false);
static GPU_ACTIVE: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
static BATTERY_SAVER: AtomicBool = AtomicBool::new(false);
static LOGON_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);
static FRAME_SEQ: AtomicU64 = AtomicU64::new(0);
static CANVAS_W: AtomicU32 = AtomicU32::new(1920);
static CANVAS_H: AtomicU32 = AtomicU32::new(1080);

static INIT_TIME: OnceLock<Instant> = OnceLock::new();
static LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static CONFIG: OnceLock<LockConfig> = OnceLock::new();
static FRAME_BUF: OnceLock<Mutex<Vec<u8>>> = OnceLock::new();
static VIDEO_META: OnceLock<(u64, u64)> = OnceLock::new();
static ROOT_DIR_CACHE: OnceLock<PathBuf> = OnceLock::new();

fn lock_live_root() -> &'static Path {
    ROOT_DIR_CACHE
        .get_or_init(|| {
            let base = std::env::var_os("PROGRAMDATA")
                .map(PathBuf::from)
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
            base.join("LiteWallpaper").join("lock-live")
        })
        .as_path()
}

fn data_dir() -> PathBuf {
    lock_live_root().join("data")
}

fn sys_dir() -> PathBuf {
    lock_live_root().join("sys")
}

fn config_file() -> PathBuf {
    data_dir().join("config.json")
}

fn state_file() -> PathBuf {
    sys_dir().join("state.json")
}

fn cache_file() -> PathBuf {
    data_dir().join("frame0.bgra")
}

fn log_file() -> PathBuf {
    sys_dir().join("lock-tap.log")
}

const MAX_CONFIG_BYTES: u64 = 16 * 1024;
const MAX_FRAME0_BYTES: u64 = 64 * 1024 * 1024;
const MAX_VIDEO_BYTES: u64 = 2 * 1024 * 1024 * 1024;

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

fn is_safe_video_path_syntax(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 1024 {
        return false;
    }
    if raw.chars().any(|c| c.is_control() || c == '\0') {
        return false;
    }
    if raw.starts_with(r"\\") || raw.contains("://") {
        return false;
    }
    let bytes = raw.as_bytes();
    if bytes.len() < 7
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || bytes[2] != b'\\'
    {
        return false;
    }
    let path = Path::new(raw);
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return false;
    }
    let ext_ok = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "mp4" | "m4v" | "mov" | "mkv" | "webm" | "wmv" | "avi"
            )
        })
        .unwrap_or(false);
    if !ext_ok {
        return false;
    }
    let low = raw.to_ascii_lowercase();
    let sys_root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| r"c:\windows".to_string());
    let sys_prefix = format!("{}\\", sys_root.trim_end_matches('\\'));
    if low.starts_with(&sys_prefix) {
        return false;
    }
    let locked_bin = lock_live_root()
        .join("bin")
        .to_string_lossy()
        .to_ascii_lowercase();
    let locked_sys = lock_live_root()
        .join("sys")
        .to_string_lossy()
        .to_ascii_lowercase();
    !(low.starts_with(&locked_bin) || low.starts_with(&locked_sys))
}

fn is_safe_local_video_path(raw: &str) -> bool {
    if !is_safe_video_path_syntax(raw) {
        return false;
    }
    let path = Path::new(raw);
    if path_or_ancestors_reparse(path) {
        return false;
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    meta.file_type().is_file() && meta.len() > 0 && meta.len() <= MAX_VIDEO_BYTES
}

#[derive(Clone, Debug)]
struct LockConfig {
    enabled: bool,
    video_path: String,
    max_width: u32,
    pause_on_password: bool,
    debug_dump: bool,
}

// ---------- Logging ----------

fn elapsed_ms() -> u64 {
    INIT_TIME
        .get()
        .map(|t| t.elapsed().as_millis() as u64)
        .unwrap_or(0)
}

fn log_line(msg: &str) {
    let lock = LOG_LOCK.get_or_init(|| Mutex::new(()));
    let Ok(_g) = lock.lock() else {
        return;
    };
    let sdir = sys_dir();
    if path_or_ancestors_reparse(&sdir) {
        return;
    }
    let _ = fs::create_dir_all(&sdir);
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
        let pid = unsafe { GetCurrentProcessId() };
        let tid = unsafe { GetCurrentThreadId() };
        let _ = writeln!(f, "[{:>6}ms {pid}:{tid}] {msg}", elapsed_ms());
        let _ = f.flush();
    }
}

// ---------- Minimal Zero-Panic JSON Helpers ----------

fn json_find_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\"");
    let mut search = text;
    while let Some(pos) = search.find(&pat) {
        let after_key = search.get(pos + pat.len()..)?;
        let trimmed = after_key.trim_start();
        if let Some(rest) = trimmed.strip_prefix(':') {
            return Some(rest.trim_start());
        }
        search = after_key;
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

fn read_config() -> Option<LockConfig> {
    let ddir = data_dir();
    if path_or_ancestors_reparse(&ddir) {
        return None;
    }
    let cfg_path = config_file();
    if is_reparse_point(&cfg_path) {
        return None;
    }
    let meta = fs::symlink_metadata(&cfg_path).ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let text = fs::read_to_string(&cfg_path).ok()?;
    let video_path = json_get_string(&text, "video_path")?;
    Some(LockConfig {
        enabled: json_get_bool(&text, "enabled").unwrap_or(false),
        video_path,
        max_width: json_get_u64(&text, "max_width")
            .unwrap_or(1920)
            .clamp(320, 3840) as u32,
        pause_on_password: json_get_bool(&text, "pause_on_password").unwrap_or(false),
        debug_dump: json_get_bool(&text, "debug_dump").unwrap_or(false),
    })
}

fn read_pending_starts() -> u64 {
    let st_path = state_file();
    if path_or_ancestors_reparse(&st_path) {
        return 0;
    }
    let Ok(meta) = fs::symlink_metadata(&st_path) else {
        return 0;
    };
    if !meta.file_type().is_file() || meta.len() > MAX_CONFIG_BYTES {
        return 0;
    }
    fs::read_to_string(&st_path)
        .ok()
        .and_then(|s| json_get_u64(&s, "pending_starts"))
        .unwrap_or(0)
}

fn write_pending_starts(val: u64) {
    let sdir = sys_dir();
    if path_or_ancestors_reparse(&sdir) {
        return;
    }
    let _ = fs::create_dir_all(&sdir);
    let dest = state_file();
    let tmp = dest.with_extension("json.tmp");
    if is_reparse_point(&dest) || is_reparse_point(&tmp) {
        return;
    }
    let content = format!("{{\"pending_starts\":{val},\"last_inject_blocked\":false}}\n");
    if fs::write(&tmp, content.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &dest);
    }
}

fn video_file_meta(path: &str) -> Option<(u64, u64)> {
    let meta = fs::metadata(path).ok()?;
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some((size, mtime))
}

fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    let slice = data.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64_le(data: &[u8], off: usize) -> Option<u64> {
    let slice = data.get(off..off.checked_add(8)?)?;
    Some(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

fn load_cached_frame0(w: u32, h: u32, file_size: u64, mtime: u64) -> Option<Vec<u8>> {
    let ddir = data_dir();
    if path_or_ancestors_reparse(&ddir) {
        return None;
    }
    let path = cache_file();
    if is_reparse_point(&path) {
        return None;
    }
    let meta = fs::symlink_metadata(&path).ok()?;
    let expected_px = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    let expected_len = expected_px.checked_add(28)?;
    if !meta.file_type().is_file()
        || meta.len() > MAX_FRAME0_BYTES
        || meta.len() != expected_len as u64
    {
        return None;
    }
    let data = fs::read(&path).ok()?;
    if data.len() != expected_len {
        return None;
    }
    let magic = read_u32_le(&data, 0)?;
    let cw = read_u32_le(&data, 4)?;
    let ch = read_u32_le(&data, 8)?;
    let csize = u64::from_le_bytes(data.get(12..20)?.try_into().ok()?);
    let cmtime = read_u64_le(&data, 20)?;
    if magic != CACHE_MAGIC || cw != w || ch != h || csize != file_size || cmtime != mtime {
        return None;
    }
    Some(data.get(28..)?.to_vec())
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

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ---------- RAII Raw COM Helpers ----------

#[repr(C)]
struct IUnknownVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IInspectableVtbl {
    base: IUnknownVtbl,
    get_iids: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut GUID) -> HRESULT,
    get_runtime_class_name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_trust_level: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

#[repr(C)]
struct IWindowStaticsVtbl {
    base: IInspectableVtbl,
    get_current: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IWindowVtbl {
    base: IInspectableVtbl,
    get_bounds: *const c_void,
    get_visible: *const c_void,
    get_content: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IUIElementVtbl {
    base: IInspectableVtbl,
    slots: [*const c_void; 15],
    get_visibility: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

#[repr(C)]
struct IFrameworkElementVtbl {
    base: IInspectableVtbl,
    slots_0_6: [*const c_void; 7],
    get_actual_width: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
    get_actual_height: unsafe extern "system" fn(*mut c_void, *mut f64) -> HRESULT,
    slots_9_26: [*const c_void; 18],
    get_name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IVisualTreeHelperStaticsVtbl {
    base: IInspectableVtbl,
    slots_0_3: [*const c_void; 4],
    get_child: unsafe extern "system" fn(*mut c_void, *mut c_void, i32, *mut *mut c_void) -> HRESULT,
    get_children_count: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i32) -> HRESULT,
}

#[repr(C)]
struct IImageVtbl {
    base: IInspectableVtbl,
    get_source: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    put_source: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    get_stretch: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    put_stretch: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
}

#[repr(C)]
struct IWriteableBitmapFactoryVtbl {
    base: IInspectableVtbl,
    create_instance_with_dimensions:
        unsafe extern "system" fn(*mut c_void, i32, i32, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IWriteableBitmapVtbl {
    base: IInspectableVtbl,
    get_pixel_buffer: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    invalidate: unsafe extern "system" fn(*mut c_void) -> HRESULT,
}

#[repr(C)]
struct IBufferByteAccessVtbl {
    base: IUnknownVtbl,
    buffer: unsafe extern "system" fn(*mut c_void, *mut *mut u8) -> HRESULT,
}

#[link(name = "runtimeobject")]
extern "system" {
    fn WindowsGetStringRawBuffer(string: *mut c_void, length: *mut u32) -> *const u16;
    fn WindowsDeleteString(string: *mut c_void) -> HRESULT;
}

struct ComPtr(*mut c_void);

impl ComPtr {
    unsafe fn from_raw(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(Self(ptr))
        }
    }

    fn as_ptr(&self) -> *mut c_void {
        self.0
    }

    fn qi(&self, iid: &GUID) -> Option<ComPtr> {
        if self.0.is_null() {
            return None;
        }
        unsafe {
            let vtbl = &**(self.0 as *const *const IUnknownVtbl);
            let mut out: *mut c_void = std::ptr::null_mut();
            let hr = (vtbl.query_interface)(self.0, iid, &mut out);
            if hr.is_ok() && !out.is_null() {
                Some(ComPtr(out))
            } else {
                None
            }
        }
    }

    fn canonical_unk(&self) -> usize {
        self.qi(&IID_IUNKNOWN).map(|p| p.0 as usize).unwrap_or(0)
    }

    fn runtime_class_name(&self) -> String {
        let Some(insp) = self.qi(&IID_IINSPECTABLE) else {
            return String::new();
        };
        unsafe {
            let vtbl = &**(insp.0 as *const *const IInspectableVtbl);
            let mut hstr: *mut c_void = std::ptr::null_mut();
            if (vtbl.get_runtime_class_name)(insp.0, &mut hstr).is_ok() && !hstr.is_null() {
                let s = hstr_to_string(hstr);
                let _ = WindowsDeleteString(hstr);
                s
            } else {
                String::new()
            }
        }
    }
}

impl Clone for ComPtr {
    fn clone(&self) -> Self {
        if !self.0.is_null() {
            unsafe {
                let vtbl = &**(self.0 as *const *const IUnknownVtbl);
                (vtbl.add_ref)(self.0);
            }
        }
        Self(self.0)
    }
}

impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let vtbl = &**(self.0 as *const *const IUnknownVtbl);
                (vtbl.release)(self.0);
            }
            self.0 = std::ptr::null_mut();
        }
    }
}

unsafe fn hstr_to_string(hstr: *mut c_void) -> String {
    if hstr.is_null() {
        return String::new();
    }
    let mut len = 0u32;
    let ptr = WindowsGetStringRawBuffer(hstr, &mut len);
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len as usize))
}

fn get_activation_factory(class_name: &str, iid: &GUID) -> Result<ComPtr, HRESULT> {
    let h = HSTRING::from(class_name);
    unsafe {
        let factory: windows_core::IUnknown = RoGetActivationFactory(&h)?;
        let raw = factory.as_raw();
        if raw.is_null() {
            return Err(HRESULT(-1));
        }
        let vtbl = &**(raw as *const *const IUnknownVtbl);
        let mut out: *mut c_void = std::ptr::null_mut();
        let hr = (vtbl.query_interface)(raw, iid, &mut out);
        if hr.is_ok() && !out.is_null() {
            Ok(ComPtr(out))
        } else {
            Err(if hr.is_ok() { HRESULT(-1) } else { hr })
        }
    }
}

fn get_current_window_content(win_statics: &ComPtr) -> Option<ComPtr> {
    if win_statics.0.is_null() {
        return None;
    }
    unsafe {
        let vtbl = &**(win_statics.0 as *const *const IWindowStaticsVtbl);
        let mut wnd_raw: *mut c_void = std::ptr::null_mut();
        if (vtbl.get_current)(win_statics.0, &mut wnd_raw).is_err() || wnd_raw.is_null() {
            return None;
        }
        let wnd = ComPtr::from_raw(wnd_raw)?;
        let wnd_iface = wnd.qi(&IID_IWINDOW)?;
        let wvtbl = &**(wnd_iface.0 as *const *const IWindowVtbl);
        let mut content_raw: *mut c_void = std::ptr::null_mut();
        if (wvtbl.get_content)(wnd_iface.0, &mut content_raw).is_err() || content_raw.is_null() {
            return None;
        }
        ComPtr::from_raw(content_raw)
    }
}

fn vth_children_count(vth: &ComPtr, dep_obj: &ComPtr) -> i32 {
    if vth.0.is_null() || dep_obj.0.is_null() {
        return 0;
    }
    unsafe {
        let vtbl = &**(vth.0 as *const *const IVisualTreeHelperStaticsVtbl);
        let mut count = 0i32;
        if (vtbl.get_children_count)(vth.0, dep_obj.0, &mut count).is_ok() {
            count.max(0)
        } else {
            0
        }
    }
}

fn vth_get_child(vth: &ComPtr, dep_obj: &ComPtr, idx: i32) -> Option<ComPtr> {
    if vth.0.is_null() || dep_obj.0.is_null() || idx < 0 {
        return None;
    }
    unsafe {
        let vtbl = &**(vth.0 as *const *const IVisualTreeHelperStaticsVtbl);
        let mut out: *mut c_void = std::ptr::null_mut();
        if (vtbl.get_child)(vth.0, dep_obj.0, idx, &mut out).is_ok() {
            ComPtr::from_raw(out)
        } else {
            None
        }
    }
}

fn fe_name(obj: &ComPtr) -> Option<String> {
    let fe = obj.qi(&IID_IFRAMEWORK_ELEMENT)?;
    unsafe {
        let vtbl = &**(fe.0 as *const *const IFrameworkElementVtbl);
        let mut hstr: *mut c_void = std::ptr::null_mut();
        if (vtbl.get_name)(fe.0, &mut hstr).is_ok() && !hstr.is_null() {
            let s = hstr_to_string(hstr);
            let _ = WindowsDeleteString(hstr);
            Some(s)
        } else {
            Some(String::new())
        }
    }
}

fn fe_actual_size(obj: &ComPtr) -> (f64, f64) {
    let Some(fe) = obj.qi(&IID_IFRAMEWORK_ELEMENT) else {
        return (0.0, 0.0);
    };
    unsafe {
        let vtbl = &**(fe.0 as *const *const IFrameworkElementVtbl);
        let mut w = 0.0f64;
        let mut h = 0.0f64;
        let _ = (vtbl.get_actual_width)(fe.0, &mut w);
        let _ = (vtbl.get_actual_height)(fe.0, &mut h);
        (w, h)
    }
}

fn ui_visibility(obj: &ComPtr) -> i32 {
    let Some(ui) = obj.qi(&IID_IUI_ELEMENT) else {
        return -1;
    };
    unsafe {
        let vtbl = &**(ui.0 as *const *const IUIElementVtbl);
        let mut vis = -1i32;
        let _ = (vtbl.get_visibility)(ui.0, &mut vis);
        vis
    }
}

fn img_get_source(img: &ComPtr) -> Option<ComPtr> {
    if img.0.is_null() {
        return None;
    }
    unsafe {
        let vtbl = &**(img.0 as *const *const IImageVtbl);
        let mut out: *mut c_void = std::ptr::null_mut();
        if (vtbl.get_source)(img.0, &mut out).is_ok() {
            ComPtr::from_raw(out)
        } else {
            None
        }
    }
}

fn img_put_source(img: &ComPtr, src: Option<&ComPtr>) -> HRESULT {
    if img.0.is_null() {
        return HRESULT(-1);
    }
    unsafe {
        let vtbl = &**(img.0 as *const *const IImageVtbl);
        let raw = src.map(|p| p.as_ptr()).unwrap_or(std::ptr::null_mut());
        (vtbl.put_source)(img.0, raw)
    }
}

fn img_get_stretch(img: &ComPtr) -> i32 {
    if img.0.is_null() {
        return 2;
    }
    unsafe {
        let vtbl = &**(img.0 as *const *const IImageVtbl);
        let mut val = 2i32;
        let _ = (vtbl.get_stretch)(img.0, &mut val);
        val
    }
}

fn img_put_stretch(img: &ComPtr, val: i32) -> HRESULT {
    if img.0.is_null() {
        return HRESULT(-1);
    }
    unsafe {
        let vtbl = &**(img.0 as *const *const IImageVtbl);
        (vtbl.put_stretch)(img.0, val)
    }
}

// ---------- Pixel Scaling (Cover, Force Alpha=0xFF) ----------

#[allow(clippy::too_many_arguments)]
fn render_frame_cover(
    src: *const u8,
    src_stride: usize,
    flip_y: bool,
    src_w: usize,
    src_h: usize,
    dst: &mut [u8],
    dst_w: usize,
    dst_h: usize,
    xmap: &mut [usize],
) -> bool {
    if src.is_null() || src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return false;
    }
    let Some(dst_px_count) = dst_w.checked_mul(dst_h) else {
        return false;
    };
    let Some(dst_bytes) = dst_px_count.checked_mul(4) else {
        return false;
    };
    if dst.len() < dst_bytes || xmap.len() < dst_w || src_stride < src_w.saturating_mul(4) {
        return false;
    }
    let scale = (dst_w as f64 / src_w as f64).max(dst_h as f64 / src_h as f64);
    let crop_w = (dst_w as f64 / scale).min(src_w as f64);
    let crop_h = (dst_h as f64 / scale).min(src_h as f64);
    let off_x = ((src_w as f64 - crop_w) * 0.5).max(0.0);
    let off_y = ((src_h as f64 - crop_h) * 0.5).max(0.0);

    for (dx, slot) in xmap.iter_mut().take(dst_w).enumerate() {
        let sx = (off_x + (dx as f64 + 0.5) * crop_w / dst_w as f64) as usize;
        *slot = sx.min(src_w - 1);
    }

    let dst_u32 = unsafe {
        std::slice::from_raw_parts_mut(dst.as_mut_ptr() as *mut u32, dst_px_count)
    };
    for dy in 0..dst_h {
        let sy_raw = (off_y + (dy as f64 + 0.5) * crop_h / dst_h as f64) as usize;
        let sy = sy_raw.min(src_h - 1);
        let row_idx = if flip_y { src_h - 1 - sy } else { sy };
        let Some(row_off) = row_idx.checked_mul(src_stride) else {
            return false;
        };
        let row_ptr = unsafe { src.add(row_off) as *const u32 };
        let row_start = dy * dst_w;
        let Some(out_row) = dst_u32.get_mut(row_start..row_start + dst_w) else {
            return false;
        };
        for (dst_px, &sx) in out_row.iter_mut().zip(xmap.iter().take(dst_w)) {
            let px = unsafe { *row_ptr.add(sx) };
            // Force alpha = 0xFF (MF RGB32 leaves alpha 0x00; XAML WriteableBitmap uses premultiplied BGRA).
            *dst_px = px | 0xFF00_0000;
        }
    }
    true
}

// ---------- Media Foundation Decoder Thread ----------

struct GpuState {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    mgr: IMFDXGIDeviceManager,
    staging: Option<ID3D11Texture2D>,
    st_w: u32,
    st_h: u32,
    st_fmt: DXGI_FORMAT,
}

fn is_supported_gpu_bgra_format(fmt: DXGI_FORMAT) -> bool {
    fmt == DXGI_FORMAT_B8G8R8A8_UNORM || fmt == DXGI_FORMAT_B8G8R8X8_UNORM
}

fn is_supported_mf_rgb_subtype(subtype: &GUID) -> bool {
    *subtype == MFVideoFormat_ARGB32 || *subtype == MFVideoFormat_RGB32
}

fn validate_mapped_gpu_frame(
    fmt: DXGI_FORMAT,
    tex_w: u32,
    tex_h: u32,
    row_pitch: u32,
    src_w: u32,
    src_h: u32,
    vis_h: u32,
) -> Option<(usize, usize)> {
    if !is_supported_gpu_bgra_format(fmt) || tex_w < 2 || tex_h < 2 || src_w == 0 || src_h == 0 {
        return None;
    }
    let eff_w = src_w.min(tex_w);
    let min_pitch = eff_w.checked_mul(4)?;
    if row_pitch < min_pitch {
        return None;
    }
    let eff_h = vis_h.max(1).min(src_h).min(tex_h);
    Some((eff_w as usize, eff_h as usize))
}

impl GpuState {
    fn init() -> Option<Self> {
        unsafe {
            let mut dev: Option<ID3D11Device> = None;
            let mut ctx: Option<ID3D11DeviceContext> = None;
            let flags = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                flags,
                None,
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )
            .ok()?;
            let dev = dev?;
            let ctx = ctx?;
            if let Ok(mt) = dev.cast::<ID3D10Multithread>() {
                let _ = mt.SetMultithreadProtected(true);
            }
            let mut token = 0u32;
            let mut mgr: Option<IMFDXGIDeviceManager> = None;
            MFCreateDXGIDeviceManager(&mut token, &mut mgr).ok()?;
            let mgr = mgr?;
            mgr.ResetDevice(&dev, token).ok()?;
            Some(Self {
                dev,
                ctx,
                mgr,
                staging: None,
                st_w: 0,
                st_h: 0,
                st_fmt: DXGI_FORMAT(0),
            })
        }
    }

    fn map_sample(&mut self, sample: &IMFSample) -> Option<(D3D11_MAPPED_SUBRESOURCE, u32, u32, DXGI_FORMAT)> {
        unsafe {
            let buf: IMFMediaBuffer = sample.GetBufferByIndex(0).ok()?;
            let dxgi_buf: IMFDXGIBuffer = buf.cast().ok()?;
            let mut tex_raw: *mut c_void = std::ptr::null_mut();
            dxgi_buf
                .GetResource(&ID3D11Texture2D::IID, &mut tex_raw)
                .ok()?;
            if tex_raw.is_null() {
                return None;
            }
            let tex = ID3D11Texture2D::from_raw(tex_raw);
            let sub = dxgi_buf.GetSubresourceIndex().ok()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut desc);
            if !is_supported_gpu_bgra_format(desc.Format) || desc.Width < 2 || desc.Height < 2 {
                log_line(&format!(
                    "GPU texture format unsupported (fmt={}, {}x{}); rejecting frame",
                    desc.Format.0, desc.Width, desc.Height
                ));
                return None;
            }
            let need_new = self.staging.is_none()
                || self.st_w != desc.Width
                || self.st_h != desc.Height
                || self.st_fmt != desc.Format;
            if need_new {
                self.staging = None;
                let mut sd = desc;
                sd.Usage = D3D11_USAGE_STAGING;
                sd.BindFlags = 0;
                sd.MiscFlags = 0;
                sd.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                sd.ArraySize = 1;
                sd.MipLevels = 1;
                let mut created: Option<ID3D11Texture2D> = None;
                if self
                    .dev
                    .CreateTexture2D(&sd, None, Some(&mut created))
                    .is_ok()
                {
                    self.staging = created;
                    self.st_w = desc.Width;
                    self.st_h = desc.Height;
                    self.st_fmt = desc.Format;
                }
            }
            let staging = self.staging.as_ref()?;
            self.ctx
                .CopySubresourceRegion(staging, 0, 0, 0, 0, &tex, sub, None);
            // Flush before CPU readback so hybrid AMD/NVIDIA cold-boot drivers finish VideoProcessor blits.
            self.ctx.Flush();
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .ok()?;
            Some((mapped, desc.Width, desc.Height, desc.Format))
        }
    }

    fn unmap(&self) {
        if let Some(staging) = self.staging.as_ref() {
            unsafe { self.ctx.Unmap(staging, 0) };
        }
    }
}

fn mf_set_size(mt: &IMFMediaType, w: u32, h: u32) {
    let packed = (u64::from(w) << 32) | u64::from(h);
    unsafe {
        let _ = mt.SetUINT64(&MF_MT_FRAME_SIZE, packed);
    }
}

fn mf_get_size(mt: &IMFMediaType) -> (u32, u32) {
    unsafe {
        if let Ok(packed) = mt.GetUINT64(&MF_MT_FRAME_SIZE) {
            ((packed >> 32) as u32, (packed & 0xFFFF_FFFF) as u32)
        } else {
            (0, 0)
        }
    }
}

fn mf_read_format(
    reader: &IMFSourceReader,
    stream_idx: u32,
    nat_w: u32,
    nat_h: u32,
) -> (u32, u32, i32, u32) {
    unsafe {
        let Ok(cur) = reader.GetCurrentMediaType(stream_idx) else {
            return (0, 0, 0, 0);
        };
        if let Ok(sub) = cur.GetGUID(&MF_MT_SUBTYPE) {
            if !is_supported_mf_rgb_subtype(&sub) {
                log_line(&format!(
                    "Unexpected MF subtype {:?}; refusing non-RGB/BGRA frame",
                    sub
                ));
                return (0, 0, 0, 0);
            }
        }
        let (sw, sh) = mf_get_size(&cur);
        let stride_u32 = cur
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .unwrap_or(sw.saturating_mul(4));
        let stride = stride_u32 as i32;
        let mut vis_h = sh;
        let mut area = MFVideoArea::default();
        let bytes = std::slice::from_raw_parts_mut(
            (&mut area as *mut MFVideoArea) as *mut u8,
            std::mem::size_of::<MFVideoArea>(),
        );
        if cur
            .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None)
            .is_ok()
            && area.Area.cy > 0
            && (area.Area.cy as u32) <= sh
            && area.OffsetY.value == 0
        {
            vis_h = area.Area.cy as u32;
        }
        if nat_w == sw && nat_h > 0 && nat_h < vis_h {
            vis_h = nat_h;
        }
        (sw, sh, stride, vis_h)
    }
}

fn rewind_reader(reader: &IMFSourceReader) {
    let inner = PROPVARIANT_0_0 {
        vt: VT_I8,
        wReserved1: 0,
        wReserved2: 0,
        wReserved3: 0,
        Anonymous: PROPVARIANT_0_0_0 { hVal: 0 },
    };
    let mut prop = PROPVARIANT::default();
    prop.Anonymous = PROPVARIANT_0 {
        Anonymous: std::mem::ManuallyDrop::new(inner),
    };
    unsafe {
        let _ = reader.SetCurrentPosition(&GUID::zeroed(), &prop);
        let _ = PropVariantClear(&mut prop);
    }
}

fn decode_run(video_path: &str, use_gpu: bool) -> bool {
    let cw = CANVAS_W.load(Ordering::Acquire) as usize;
    let ch = CANVAS_H.load(Ordering::Acquire) as usize;
    let Some(frame_bytes) = cw.checked_mul(ch).and_then(|n| n.checked_mul(4)) else {
        return false;
    };
    let t_init = Instant::now();

    unsafe {
        let co_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let _ = timeBeginPeriod(1);
        if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) {
            log_line(&format!("MFStartup failed hr=0x{:08X}", e.code().0 as u32));
            let _ = timeEndPeriod(1);
            if co_ok {
                CoUninitialize();
            }
            return false;
        }

        let mut attrs: Option<IMFAttributes> = None;
        let _ = MFCreateAttributes(&mut attrs, 3);
        if let Some(ref at) = attrs {
            let _ = at.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1);
        }

        let mut gpu_state = None;
        let mut active_gpu = false;
        if use_gpu {
            if let (Some(at), Some(gs)) = (attrs.as_ref(), GpuState::init()) {
                let _ = at.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &gs.mgr);
                let _ = at.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
                gpu_state = Some(gs);
                active_gpu = true;
            } else {
                log_line("GPU decode init unavailable; falling back to software");
            }
        }
        GPU_ACTIVE.store(active_gpu, Ordering::Release);

        let wide = to_wide_null(video_path);
        let reader = match MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), attrs.as_ref()) {
            Ok(r) => r,
            Err(e) => {
                log_line(&format!(
                    "MFCreateSourceReaderFromURL failed (gpu={active_gpu}) hr=0x{:08X}: {video_path}",
                    e.code().0 as u32
                ));
                let _ = MFShutdown();
                let _ = timeEndPeriod(1);
                if co_ok {
                    CoUninitialize();
                }
                return false;
            }
        };

        let vs = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
        let _ = reader.SetStreamSelection(vs, true);

        let (nat_w, nat_h) = reader
            .GetNativeMediaType(vs, 0)
            .map(|t| mf_get_size(&t))
            .unwrap_or((0, 0));

        let mt = match MFCreateMediaType() {
            Ok(m) => m,
            Err(e) => {
                log_line(&format!(
                    "MFCreateMediaType failed hr=0x{:08X}",
                    e.code().0 as u32
                ));
                let _ = MFShutdown();
                let _ = timeEndPeriod(1);
                if co_ok {
                    CoUninitialize();
                }
                return false;
            }
        };
        let _ = mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
        let subtype = if active_gpu {
            MFVideoFormat_ARGB32
        } else {
            MFVideoFormat_RGB32
        };
        let _ = mt.SetGUID(&MF_MT_SUBTYPE, &subtype);
        // Only ask MF to downscale when the source exceeds the target canvas.
        if nat_w > cw as u32 || nat_h > ch as u32 {
            let sc = (cw as f64 / f64::from(nat_w)).max(ch as f64 / f64::from(nat_h));
            if sc < 0.98 {
                let tw = ((f64::from(nat_w) * sc).round() as u32 + 1) & !1;
                let th = ((f64::from(nat_h) * sc).round() as u32 + 1) & !1;
                if tw >= 2 && th >= 2 {
                    mf_set_size(&mt, tw, th);
                    log_line(&format!(
                        "MF scaling native {nat_w}x{nat_h} -> {tw}x{th} (gpu={active_gpu})"
                    ));
                }
            }
        }
        if let Err(e) = reader.SetCurrentMediaType(vs, None, &mt) {
            log_line(&format!(
                "Scaled media type rejected hr=0x{:08X}, retrying native size",
                e.code().0 as u32
            ));
            let _ = mt.DeleteItem(&MF_MT_FRAME_SIZE);
            if let Err(e2) = reader.SetCurrentMediaType(vs, None, &mt) {
                log_line(&format!(
                    "SetCurrentMediaType failed (gpu={active_gpu}) hr=0x{:08X}",
                    e2.code().0 as u32
                ));
                let _ = MFShutdown();
                let _ = timeEndPeriod(1);
                if co_ok {
                    CoUninitialize();
                }
                return false;
            }
        }

        let (mut sw, mut sh, mut stride, mut vis_h) = mf_read_format(&reader, vs, nat_w, nat_h);
        log_line(&format!(
            "Decoder ready (gpu={active_gpu}): {sw}x{sh} vis_h={vis_h} stride={stride} in {}ms",
            t_init.elapsed().as_millis()
        ));
        if sw == 0 || sh == 0 {
            let _ = MFShutdown();
            let _ = timeEndPeriod(1);
            if co_ok {
                CoUninitialize();
            }
            return false;
        }

        let mut tmp = vec![0u8; frame_bytes];
        let mut xmap = vec![0usize; cw];
        let mut t0 = Instant::now();
        let mut published_live = false;
        let mut gpu_miss = 0u32;
        let mut seq_at_rewind = u64::MAX;
        let mut last_kept_ts = -1i64;

        while !STOP.load(Ordering::Acquire) {
            if PAUSED.load(Ordering::Acquire) && published_live {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }

            let mut actual = 0u32;
            let mut flags = 0u32;
            let mut ts = 0i64;
            let mut sample: Option<IMFSample> = None;
            let hr = reader.ReadSample(
                vs,
                0,
                Some(&mut actual),
                Some(&mut flags),
                Some(&mut ts),
                Some(&mut sample),
            );
            if hr.is_err() || (flags & (MF_SOURCE_READERF_ERROR.0 as u32)) != 0 {
                log_line(&format!(
                    "ReadSample error (gpu={active_gpu}) hr=0x{:08X} flags=0x{flags:X}",
                    hr.err().map(|e| e.code().0 as u32).unwrap_or(0)
                ));
                break;
            }
            if (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
                rewind_reader(&reader);
                t0 = Instant::now();
                last_kept_ts = -1;
                let cur_seq = FRAME_SEQ.load(Ordering::Acquire);
                if cur_seq == seq_at_rewind {
                    std::thread::sleep(Duration::from_millis(500));
                }
                seq_at_rewind = cur_seq;
                continue;
            }
            if (flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32)) != 0 {
                (sw, sh, stride, vis_h) = mf_read_format(&reader, vs, nat_w, nat_h);
            }
            let Some(s) = sample else {
                continue;
            };

            // Throttle to ~15 FPS on Battery Saver, or ~30 FPS on software decode fallback.
            if published_live && ts >= 0 {
                let min_gap = if BATTERY_SAVER.load(Ordering::Acquire) {
                    660_000i64
                } else if !active_gpu {
                    330_000i64
                } else {
                    0
                };
                if min_gap > 0
                    && last_kept_ts >= 0
                    && ts >= last_kept_ts
                    && ts - last_kept_ts < min_gap
                {
                    continue;
                }
            }
            last_kept_ts = ts;

            let mut have = false;
            if active_gpu {
                if let Some(gs) = gpu_state.as_mut() {
                    if let Some((mapped, tw, th, fmt)) = gs.map_sample(&s) {
                        if !mapped.pData.is_null() {
                            if let Some((eff_w, vh)) = validate_mapped_gpu_frame(
                                fmt,
                                tw,
                                th,
                                mapped.RowPitch,
                                sw,
                                sh,
                                vis_h,
                            ) {
                                have = render_frame_cover(
                                    mapped.pData as *const u8,
                                    mapped.RowPitch as usize,
                                    false,
                                    eff_w,
                                    vh,
                                    &mut tmp,
                                    cw,
                                    ch,
                                    &mut xmap,
                                );
                            }
                        }
                        gs.unmap();
                    }
                }
            } else if let Ok(buf) = s.ConvertToContiguousBuffer() {
                let mut data: *mut u8 = std::ptr::null_mut();
                let mut max_len = 0u32;
                let mut cur_len = 0u32;
                if buf
                    .Lock(&mut data, Some(&mut max_len), Some(&mut cur_len))
                    .is_ok()
                    && !data.is_null()
                {
                    let flip = stride < 0;
                    let abs_stride = stride.unsigned_abs() as usize;
                    if abs_stride >= (sw as usize).saturating_mul(4)
                        && abs_stride.saturating_mul(sh as usize) <= cur_len as usize
                    {
                        let vh = if vis_h > 0 && vis_h < sh { vis_h } else { sh } as usize;
                        have = render_frame_cover(
                            data as *const u8,
                            abs_stride,
                            flip,
                            sw as usize,
                            vh,
                            &mut tmp,
                            cw,
                            ch,
                            &mut xmap,
                        );
                    }
                    let _ = buf.Unlock();
                }
            }

            if !have {
                if active_gpu && !published_live {
                    gpu_miss += 1;
                    if gpu_miss >= 5 {
                        log_line("GPU decode produced no valid BGRA frame after 5 samples; falling back to software");
                        break;
                    }
                }
                continue;
            }

            if ts > 0 {
                let due = t0 + Duration::from_nanos((ts as u64).saturating_mul(100));
                loop {
                    if STOP.load(Ordering::Acquire) {
                        break;
                    }
                    let now = Instant::now();
                    if now >= due {
                        if now.duration_since(due) > Duration::from_millis(250) {
                            t0 += now.duration_since(due);
                        }
                        break;
                    }
                    let rem = due.duration_since(now).min(Duration::from_millis(4));
                    std::thread::sleep(rem);
                }
                if STOP.load(Ordering::Acquire) {
                    break;
                }
            }

            if let Some(m) = FRAME_BUF.get() {
                if let Ok(mut fb) = m.lock() {
                    if fb.len() == tmp.len() {
                        fb.copy_from_slice(&tmp);
                        FRAME_SEQ.fetch_add(1, Ordering::Release);
                    }
                }
            }
            let hwnd_raw = LOGON_HWND.load(Ordering::Acquire);
            if hwnd_raw != 0 {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut c_void)),
                    WM_NULL,
                    WPARAM(0),
                    LPARAM(0),
                );
            }

            if !published_live {
                published_live = true;
                PUBLISHED_LIVE.store(true, Ordering::Release);
                log_line(&format!(
                    "First live frame decoded (gpu={active_gpu}, {sw}x{sh} -> {cw}x{ch}) at +{}ms",
                    t_init.elapsed().as_millis()
                ));
            }
        }

        drop(gpu_state);
        drop(reader);
        let _ = MFShutdown();
        let _ = timeEndPeriod(1);
        if co_ok {
            CoUninitialize();
        }
        published_live
    }
}

fn decode_thread_main() {
    let Some(cfg) = CONFIG.get() else {
        DECODE_DEAD.store(true, Ordering::Release);
        return;
    };
    let ok = decode_run(&cfg.video_path, true);
    if !ok && !PUBLISHED_LIVE.load(Ordering::Acquire) && !STOP.load(Ordering::Acquire) {
        log_line("Retrying decoder with software path...");
        GPU_ACTIVE.store(false, Ordering::Release);
        let sw_ok = decode_run(&cfg.video_path, false);
        if !sw_ok && !PUBLISHED_LIVE.load(Ordering::Acquire) && !STOP.load(Ordering::Acquire) {
            DECODE_DEAD.store(true, Ordering::Release);
            log_line("Decoder exited without producing any live frame");
        }
    }
}

// ---------- UI Thread State & XAML Logic ----------

struct SceneNodes {
    msg: Option<ComPtr>,
    lock: Option<ComPtr>,
    cred: Option<ComPtr>,
    img_a: Option<ComPtr>,
    img_b: Option<ComPtr>,
}

impl SceneNodes {
    fn empty() -> Self {
        Self {
            msg: None,
            lock: None,
            cred: None,
            img_a: None,
            img_b: None,
        }
    }
}

struct UiState {
    win_statics: Option<ComPtr>,
    vth_statics: Option<ComPtr>,
    wb_obj: Option<ComPtr>,
    wb_img_src: Option<ComPtr>,
    wb_unk: usize,
    wb_buffer: Option<ComPtr>,
    wb_bba: Option<ComPtr>,
    pixels_ptr: *mut u8,
    pixels_len: usize,

    img_a: Option<ComPtr>,
    img_b: Option<ComPtr>,
    orig_src_a: Option<ComPtr>,
    orig_src_b: Option<ComPtr>,
    orig_str_a: i32,
    orig_str_b: i32,
    saved_a: bool,
    saved_b: bool,

    last_seq: u64,
    frames_presented: u64,
    last_find: Instant,
    last_power_check: Instant,
    dumped_tree: bool,
    ever_found: bool,
    miss_since: Option<Instant>,
    miss_tries: u32,
    err_count: u32,
    err_window_start: Instant,
    last_err_tick: Option<Instant>,
    pw_scene: bool,
    pw_shown_at: Option<Instant>,
    pw_gone_at: Option<Instant>,
    msg_scene_up: bool,
    cleared_guard: bool,
    attached_a: bool,
    attached_b: bool,
}

impl UiState {
    fn new() -> Self {
        let now = Instant::now();
        let past = now.checked_sub(Duration::from_secs(10)).unwrap_or(now);
        Self {
            win_statics: None,
            vth_statics: None,
            wb_obj: None,
            wb_img_src: None,
            wb_unk: 0,
            wb_buffer: None,
            wb_bba: None,
            pixels_ptr: std::ptr::null_mut(),
            pixels_len: 0,
            img_a: None,
            img_b: None,
            orig_src_a: None,
            orig_src_b: None,
            orig_str_a: 2,
            orig_str_b: 2,
            saved_a: false,
            saved_b: false,
            last_seq: 0,
            frames_presented: 0,
            last_find: past,
            last_power_check: past,
            dumped_tree: false,
            ever_found: false,
            miss_since: None,
            miss_tries: 0,
            err_count: 0,
            err_window_start: now,
            last_err_tick: None,
            pw_scene: false,
            pw_shown_at: None,
            pw_gone_at: None,
            msg_scene_up: false,
            cleared_guard: false,
            attached_a: false,
            attached_b: false,
        }
    }

    fn ensure_statics(&mut self) -> bool {
        if self.win_statics.is_none() {
            match get_activation_factory("Windows.UI.Xaml.Window", &IID_IWINDOW_STATICS) {
                Ok(f) => self.win_statics = Some(f),
                Err(hr) => {
                    log_line(&format!(
                        "IWindowStatics activation failed hr=0x{:08X}",
                        hr.0 as u32
                    ));
                    return false;
                }
            }
        }
        if self.vth_statics.is_none() {
            match get_activation_factory(
                "Windows.UI.Xaml.Media.VisualTreeHelper",
                &IID_IVISUAL_TREE_HELPER_STATICS,
            ) {
                Ok(f) => self.vth_statics = Some(f),
                Err(hr) => {
                    log_line(&format!(
                        "IVisualTreeHelperStatics activation failed hr=0x{:08X}",
                        hr.0 as u32
                    ));
                    return false;
                }
            }
        }
        true
    }

    fn ensure_bitmap(&mut self) -> bool {
        if self.wb_obj.is_some() && !self.pixels_ptr.is_null() {
            return true;
        }
        let cw = CANVAS_W.load(Ordering::Acquire) as i32;
        let ch = CANVAS_H.load(Ordering::Acquire) as i32;
        let Some(total_px) = (cw as usize).checked_mul(ch as usize) else {
            return false;
        };
        let Some(total_bytes) = total_px.checked_mul(4) else {
            return false;
        };
        let factory = match get_activation_factory(
            "Windows.UI.Xaml.Media.Imaging.WriteableBitmap",
            &IID_IWRITEABLE_BITMAP_FACTORY,
        ) {
            Ok(f) => f,
            Err(hr) => {
                log_line(&format!(
                    "IWriteableBitmapFactory failed hr=0x{:08X}",
                    hr.0 as u32
                ));
                return false;
            }
        };
        unsafe {
            let fvtbl = &**(factory.as_ptr() as *const *const IWriteableBitmapFactoryVtbl);
            let mut wb_raw: *mut c_void = std::ptr::null_mut();
            let hr = (fvtbl.create_instance_with_dimensions)(factory.as_ptr(), cw, ch, &mut wb_raw);
            if hr.is_err() || wb_raw.is_null() {
                log_line(&format!(
                    "CreateInstanceWithDimensions failed hr=0x{:08X}",
                    hr.0 as u32
                ));
                return false;
            }
            let Some(wb_obj) = ComPtr::from_raw(wb_raw) else {
                return false;
            };
            let Some(wb_img_src) = wb_obj.qi(&IID_IIMAGE_SOURCE) else {
                return false;
            };
            let wb_vtbl = &**(wb_obj.as_ptr() as *const *const IWriteableBitmapVtbl);
            let mut buf_raw: *mut c_void = std::ptr::null_mut();
            if (wb_vtbl.get_pixel_buffer)(wb_obj.as_ptr(), &mut buf_raw).is_err()
                || buf_raw.is_null()
            {
                return false;
            }
            let Some(wb_buffer) = ComPtr::from_raw(buf_raw) else {
                return false;
            };
            let Some(wb_bba) = wb_buffer.qi(&IID_IBUFFER_BYTE_ACCESS) else {
                return false;
            };
            let bba_vtbl = &**(wb_bba.as_ptr() as *const *const IBufferByteAccessVtbl);
            let mut px_ptr: *mut u8 = std::ptr::null_mut();
            if (bba_vtbl.buffer)(wb_bba.as_ptr(), &mut px_ptr).is_err() || px_ptr.is_null() {
                return false;
            }
            let u32_slice = std::slice::from_raw_parts_mut(px_ptr as *mut u32, total_px);
            u32_slice.fill(0xFF00_0000);
            let _ = (wb_vtbl.invalidate)(wb_obj.as_ptr());

            self.wb_unk = wb_obj.canonical_unk();
            self.wb_obj = Some(wb_obj);
            self.wb_img_src = Some(wb_img_src);
            self.wb_buffer = Some(wb_buffer);
            self.wb_bba = Some(wb_bba);
            self.pixels_ptr = px_ptr;
            self.pixels_len = total_bytes;
            log_line(&format!("WriteableBitmap {cw}x{ch} created"));
            true
        }
    }

    fn invalidate_wb(&self) {
        if let Some(wb) = self.wb_obj.as_ref() {
            unsafe {
                let vtbl = &**(wb.as_ptr() as *const *const IWriteableBitmapVtbl);
                let _ = (vtbl.invalidate)(wb.as_ptr());
            }
        }
    }

    fn restore_images(&mut self) {
        if let Some(img) = self.img_a.as_ref() {
            if self.saved_a {
                let cur_unk = img_get_source(img).map(|s| s.canonical_unk()).unwrap_or(0);
                if cur_unk != 0 && cur_unk == self.wb_unk {
                    let _ = img_put_source(img, self.orig_src_a.as_ref());
                    let _ = img_put_stretch(img, self.orig_str_a);
                    self.attached_a = false;
                }
            }
        }
        if let Some(img) = self.img_b.as_ref() {
            if self.saved_b {
                let cur_unk = img_get_source(img).map(|s| s.canonical_unk()).unwrap_or(0);
                if cur_unk != 0 && cur_unk == self.wb_unk {
                    let _ = img_put_source(img, self.orig_src_b.as_ref());
                    let _ = img_put_stretch(img, self.orig_str_b);
                    self.attached_b = false;
                }
            }
        }
    }

    fn attach_image(&mut self, img: &ComPtr, is_a: bool) -> bool {
        let cur = img_get_source(img);
        let cur_unk = cur.as_ref().map(|s| s.canonical_unk()).unwrap_or(0);
        if cur_unk != 0 && cur_unk == self.wb_unk {
            if is_a {
                self.attached_a = true;
            } else {
                self.attached_b = true;
            }
            return true;
        }
        if is_a {
            self.orig_src_a = cur;
            self.orig_str_a = img_get_stretch(img);
            self.saved_a = true;
        } else {
            self.orig_src_b = cur;
            self.orig_str_b = img_get_stretch(img);
            self.saved_b = true;
        }
        let Some(wb_src) = self.wb_img_src.as_ref() else {
            return false;
        };
        let _ = img_put_source(img, Some(wb_src));
        let _ = img_put_stretch(img, STRETCH_UNIFORM_TO_FILL);
        let after_unk = img_get_source(img).map(|s| s.canonical_unk()).unwrap_or(0);
        if after_unk != 0 && after_unk == self.wb_unk {
            if is_a {
                self.attached_a = true;
            } else {
                self.attached_b = true;
            }
            true
        } else {
            false
        }
    }

    fn teardown(&mut self) {
        log_line("UI Teardown");
        self.restore_images();
        self.img_a = None;
        self.img_b = None;
        self.orig_src_a = None;
        self.orig_src_b = None;
        self.wb_img_src = None;
        self.wb_buffer = None;
        self.wb_bba = None;
        self.wb_obj = None;
        self.pixels_ptr = std::ptr::null_mut();
        self.pixels_len = 0;
        self.wb_unk = 0;
        TORN_DOWN.store(true, Ordering::Release);
    }

    fn trip_fail_safe(&mut self, reason: &str) {
        if FAILED.swap(true, Ordering::AcqRel) {
            return;
        }
        log_line(&format!(
            "FAIL-SAFE TRIPPED: {reason} -> restoring stock lock screen"
        ));
        if !TORN_DOWN.load(Ordering::Acquire) {
            self.teardown();
        }
        STOP.store(true, Ordering::Release);
    }

    fn on_step_error(&mut self, what: &str) {
        let now = Instant::now();
        if let Some(gone) = self.pw_gone_at {
            if now.duration_since(gone) < Duration::from_secs(10) {
                return;
            }
        }
        if let Some(last) = self.last_err_tick {
            if now.duration_since(last) < Duration::from_millis(ERR_THROTTLE_MS) {
                return;
            }
        }
        self.last_err_tick = Some(now);
        if self.err_count == 0
            || now.duration_since(self.err_window_start) > Duration::from_millis(ERR_WINDOW_MS)
        {
            self.err_window_start = now;
            self.err_count = 0;
        }
        self.err_count += 1;
        log_line(&format!("UI ERROR #{}: {what}", self.err_count));
        if self.err_count >= MAX_ERRORS {
            self.trip_fail_safe("too many UI errors");
        }
    }
}

fn collect_nodes(vth: &ComPtr, obj: &ComPtr, depth: usize, out: &mut SceneNodes) {
    if depth > 60 {
        return;
    }
    if let Some(name) = fe_name(obj) {
        if !name.is_empty() {
            match name.as_str() {
                "DisplayMessageUserControl" if out.msg.is_none() => out.msg = Some(obj.clone()),
                "LockScreenUserControl" if out.lock.is_none() => out.lock = Some(obj.clone()),
                "RequestCredentialUserControl" if out.cred.is_none() => {
                    out.cred = Some(obj.clone())
                }
                "LockLogonImage" if out.img_a.is_none() => out.img_a = Some(obj.clone()),
                "SwapLockLogonImage" if out.img_b.is_none() => out.img_b = Some(obj.clone()),
                _ => {}
            }
        }
    }
    let Some(dep) = obj.qi(&IID_IDEPENDENCY_OBJECT) else {
        return;
    };
    let cnt = vth_children_count(vth, &dep);
    for i in 0..cnt {
        if let Some(child) = vth_get_child(vth, &dep, i) {
            collect_nodes(vth, &child, depth + 1, out);
        }
    }
}

fn dump_tree(vth: &ComPtr, obj: &ComPtr, depth: usize, count: &mut usize) {
    if *count >= 250 || depth > 40 {
        return;
    }
    *count += 1;
    let indent = " ".repeat((depth * 2).min(48));
    let cls = obj.runtime_class_name();
    let name = fe_name(obj).unwrap_or_default();
    let (w, h) = fe_actual_size(obj);
    let vis = ui_visibility(obj);
    log_line(&format!(
        "TREE {indent}{cls} [{name}] {w:.0}x{h:.0} vis={vis}"
    ));
    let Some(dep) = obj.qi(&IID_IDEPENDENCY_OBJECT) else {
        return;
    };
    let cnt = vth_children_count(vth, &dep);
    for i in 0..cnt {
        if let Some(child) = vth_get_child(vth, &dep, i) {
            dump_tree(vth, &child, depth + 1, count);
            if *count >= 250 {
                return;
            }
        }
    }
}

thread_local! {
    static IN_STEP: Cell<bool> = const { Cell::new(false) };
    static UI_STATE: RefCell<Option<UiState>> = const { RefCell::new(None) };
}

fn ui_step(st: &mut UiState) {
    if FAILED.load(Ordering::Acquire) {
        return;
    }
    let Some(cfg) = CONFIG.get() else {
        return;
    };
    if !st.ensure_statics() {
        st.on_step_error("WinRT XAML statics unavailable");
        return;
    }
    if !st.ensure_bitmap() {
        st.on_step_error("WriteableBitmap creation failed");
        return;
    }

    let seq = FRAME_SEQ.load(Ordering::Acquire);
    if seq == 0 {
        if DECODE_DEAD.load(Ordering::Acquire) {
            st.trip_fail_safe("decoder failed, no frame produced");
        } else if elapsed_ms() >= FAIL_SAFE_MS {
            st.trip_fail_safe("no video frame before timeout");
        }
        return;
    }

    if seq != st.last_seq {
        if let Some(m) = FRAME_BUF.get() {
            if let Ok(fb) = m.try_lock() {
                if fb.len() == st.pixels_len && !st.pixels_ptr.is_null() {
                    unsafe {
                        std::ptr::copy_nonoverlapping(fb.as_ptr(), st.pixels_ptr, st.pixels_len);
                    }
                    st.invalidate_wb();
                    st.last_seq = seq;
                    st.frames_presented = st.frames_presented.saturating_add(1);
                }
            }
        }
    }

    let now = Instant::now();
    if now.duration_since(st.last_power_check) >= Duration::from_secs(5) {
        st.last_power_check = now;
        let mut sps = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut sps) }.is_ok() {
            let saver = sps.ACLineStatus == 0 && sps.SystemStatusFlag != 0;
            BATTERY_SAVER.store(saver, Ordering::Release);
        }
    }

    let attached_any = st.img_a.is_some() || st.img_b.is_some();
    let scan_interval = if attached_any && st.img_b.is_some() {
        Duration::from_millis(500)
    } else if attached_any {
        Duration::from_millis(250)
    } else {
        Duration::from_millis(16)
    };

    if now.duration_since(st.last_find) >= scan_interval {
        st.last_find = now;
        if let (Some(win_statics), Some(vth)) =
            (st.win_statics.as_ref(), st.vth_statics.as_ref())
        {
            if let Some(content) = get_current_window_content(win_statics) {
                let mut sn = SceneNodes::empty();
                collect_nodes(vth, &content, 0, &mut sn);
                if cfg.debug_dump
                    && !st.dumped_tree
                    && (sn.img_a.is_some() || sn.lock.is_some() || sn.cred.is_some())
                {
                    st.dumped_tree = true;
                    let mut count = 0usize;
                    dump_tree(vth, &content, 0, &mut count);
                }

                let msg_up = sn
                    .msg
                    .as_ref()
                    .map(|m| ui_visibility(m) == VISIBILITY_VISIBLE && fe_actual_size(m).0 > 0.0)
                    .unwrap_or(false);
                if msg_up != st.msg_scene_up {
                    st.msg_scene_up = msg_up;
                }

                let cred_vis = sn
                    .cred
                    .as_ref()
                    .map(|c| ui_visibility(c) == VISIBILITY_VISIBLE && fe_actual_size(c).0 > 0.0)
                    .unwrap_or(false);
                let lock_vis = sn
                    .lock
                    .as_ref()
                    .map(|l| ui_visibility(l) == VISIBILITY_VISIBLE)
                    .unwrap_or(false);
                let pw = cred_vis && !lock_vis;
                if pw != st.pw_scene {
                    if pw {
                        st.pw_shown_at = Some(now);
                    } else {
                        st.pw_gone_at = Some(now);
                        if let Some(shown) = st.pw_shown_at {
                            if now.duration_since(shown) >= Duration::from_secs(1)
                                && !st.cleared_guard
                            {
                                st.cleared_guard = true;
                                write_pending_starts(0);
                                log_line("CRASH GUARD CLEARED (PIN scene lasted >= 1s)");
                            }
                        }
                    }
                    st.pw_scene = pw;
                }

                st.img_a = sn.img_a.and_then(|o| o.qi(&IID_IIMAGE));
                st.img_b = sn.img_b.and_then(|o| o.qi(&IID_IIMAGE));
            } else {
                st.img_a = None;
                st.img_b = None;
            }
        }

        if st.img_a.is_some() || st.img_b.is_some() || st.msg_scene_up {
            st.ever_found = true;
            st.miss_since = None;
            st.miss_tries = 0;
        } else {
            let since = *st.miss_since.get_or_insert(now);
            st.miss_tries = st.miss_tries.saturating_add(1);
            if !st.ever_found
                && st.miss_tries >= MIN_MISS_TRIES
                && now.duration_since(since) >= Duration::from_millis(FAIL_SAFE_MS)
            {
                st.trip_fail_safe("LockLogonImage / SwapLockLogonImage not found in XAML tree");
                return;
            }
        }
    }

    let shutting_down = unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 };
    let hide_now = st.msg_scene_up || shutting_down;
    if hide_now {
        st.restore_images();
    }

    let hold = hide_now || (cfg.pause_on_password && st.pw_scene);
    if hold != PAUSED.load(Ordering::Acquire) {
        PAUSED.store(hold, Ordering::Release);
    }

    let mut ok = true;
    if !hide_now {
        if let Some(img_a) = st.img_a.clone() {
            ok = st.attach_image(&img_a, true) && ok;
        }
        if let Some(img_b) = st.img_b.clone() {
            ok = st.attach_image(&img_b, false) && ok;
        }
    }
    if !ok {
        st.on_step_error("Attach failed: Source did not match WriteableBitmap");
    }

    let att_count = u32::from(st.attached_a) + u32::from(st.attached_b);
    if st.frames_presented >= 1 && att_count >= 1 && !st.cleared_guard {
        st.cleared_guard = true;
        write_pending_starts(0);
        log_line(&format!(
            "Attached frame 1 (A={} B={}) at +{}ms; crash guard cleared",
            u8::from(st.attached_a),
            u8::from(st.attached_b),
            elapsed_ms()
        ));
    }
}

unsafe extern "system" fn get_msg_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let hhook = HHOOK(HOOK_HANDLE.load(Ordering::Acquire) as *mut c_void);
    if code >= 0 {
        let already = IN_STEP.with(|c| {
            let v = c.get();
            if !v {
                c.set(true);
            }
            v
        });
        if !already {
            UI_STATE.with(|cell| {
                if let Ok(mut borrow) = cell.try_borrow_mut() {
                    let st = borrow.get_or_insert_with(UiState::new);
                    if TEARDOWN.load(Ordering::Acquire) {
                        if !TORN_DOWN.load(Ordering::Acquire) {
                            st.teardown();
                        }
                    } else if !STOP.load(Ordering::Acquire) && !FAILED.load(Ordering::Acquire) {
                        ui_step(st);
                    }
                }
            });
            IN_STEP.with(|c| c.set(false));
        }
    }
    CallNextHookEx(Some(hhook), code, wparam, lparam)
}

// ---------- Worker Thread (Finds LogonUI Window & Installs Hook) ----------

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> windows_core::BOOL {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != GetCurrentProcessId() {
        return TRUE;
    }
    let mut cls = [0u16; 128];
    let len = GetClassNameW(hwnd, &mut cls);
    if len > 0 {
        if let Some(slice) = cls.get(..len as usize) {
            if String::from_utf16_lossy(slice) == "LogonUI Logon Window" {
                let out = lparam.0 as *mut HWND;
                if !out.is_null() {
                    *out = hwnd;
                }
                return FALSE;
            }
        }
    }
    TRUE
}

fn unhook_once() {
    let raw = HOOK_HANDLE.swap(0, Ordering::AcqRel);
    if raw != 0 {
        unsafe {
            let _ = UnhookWindowsHookEx(HHOOK(raw as *mut c_void));
        }
    }
}

fn worker_thread_main() {
    let mut found = HWND::default();
    for _ in 0..6000 {
        if STOP.load(Ordering::Acquire) {
            return;
        }
        unsafe {
            let mut hwnd_out = HWND::default();
            let _ = EnumWindows(
                Some(enum_windows_proc),
                LPARAM((&mut hwnd_out as *mut HWND) as isize),
            );
            if !hwnd_out.0.is_null() {
                found = hwnd_out;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    if found.0.is_null() {
        log_line("LogonUI Logon Window not found after 30s");
        return;
    }
    LOGON_HWND.store(found.0 as isize, Ordering::Release);
    let ui_tid = unsafe { GetWindowThreadProcessId(found, None) };
    let hk = match unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(get_msg_proc), None, ui_tid) } {
        Ok(h) if !h.0.is_null() => h,
        Ok(_) => {
            log_line("SetWindowsHookExW returned null");
            STOP.store(true, Ordering::Release);
            LOGON_HWND.store(0, Ordering::Release);
            return;
        }
        Err(e) => {
            log_line(&format!(
                "SetWindowsHookExW failed err=0x{:08X}",
                e.code().0 as u32
            ));
            STOP.store(true, Ordering::Release);
            LOGON_HWND.store(0, Ordering::Release);
            return;
        }
    };
    HOOK_HANDLE.store(hk.0 as isize, Ordering::Release);
    log_line(&format!("Hook installed (ui_tid={ui_tid}) at +{}ms", elapsed_ms()));

    while !STOP.load(Ordering::Acquire) && unsafe { IsWindow(Some(found)).as_bool() } {
        unsafe {
            let _ = PostMessageW(Some(found), WM_NULL, WPARAM(0), LPARAM(0));
        }
        let sleep_ms = if PAUSED.load(Ordering::Acquire) {
            500
        } else if elapsed_ms() < 5000 {
            16
        } else {
            100
        };
        std::thread::sleep(Duration::from_millis(sleep_ms));
    }

    unhook_once();
    LOGON_HWND.store(0, Ordering::Release);
}

// ---------- Bootstrap & DllMain ----------

unsafe extern "system" fn bootstrap_thread(_param: *mut c_void) -> u32 {
    let _ = INIT_TIME.set(Instant::now());
    let sw = GetSystemMetrics(SM_CXSCREEN);
    let sh = GetSystemMetrics(SM_CYSCREEN);
    log_line(&format!("=== LiteWallpaper.LockTap loaded screen={sw}x{sh} ==="));

    let Some(cfg) = read_config() else {
        log_line("config.json missing or invalid; leaving stock lock screen untouched");
        return 0;
    };
    if !cfg.enabled {
        return 0;
    }
    if !is_safe_local_video_path(&cfg.video_path) {
        log_line(&format!(
            "Rejected unsafe or missing video path: {}",
            cfg.video_path
        ));
        return 0;
    }

    let prev_pending = read_pending_starts();
    if prev_pending >= 2 {
        log_line(&format!(
            "CRASH GUARD ACTIVE (pending_starts={prev_pending} >= 2) - skipping"
        ));
        return 0;
    }
    write_pending_starts(prev_pending + 1);

    let (cw, ch) = compute_canvas_size(sw, sh, cfg.max_width);
    CANVAS_W.store(cw, Ordering::Release);
    CANVAS_H.store(ch, Ordering::Release);

    let Some(buf_len) = (cw as usize)
        .checked_mul(ch as usize)
        .and_then(|n| n.checked_mul(4))
    else {
        return 0;
    };
    let mut initial_buf = vec![0u8; buf_len];
    if let Some((fsize, mtime)) = video_file_meta(&cfg.video_path) {
        let _ = VIDEO_META.set((fsize, mtime));
        if let Some(cached) = load_cached_frame0(cw, ch, fsize, mtime) {
            initial_buf = cached;
            FRAME_SEQ.store(1, Ordering::Release);
            log_line(&format!("Loaded pre-cached frame0.bgra ({cw}x{ch})"));
        }
    }
    let _ = FRAME_BUF.set(Mutex::new(initial_buf));
    let _ = CONFIG.set(cfg);

    let _ = std::thread::Builder::new()
        .name("lw-lock-dec".to_string())
        .spawn(decode_thread_main);
    let _ = std::thread::Builder::new()
        .name("lw-lock-wrk".to_string())
        .spawn(worker_thread_main);
    0
}

/// DLL entry point invoked by Windows loader inside `LogonUI.exe`.
///
/// # Safety
/// Must only be called by the Windows loader with a valid `hinst`.
#[no_mangle]
pub unsafe extern "system" fn DllMain(
    hinst: HINSTANCE,
    reason: u32,
    _reserved: *mut c_void,
) -> windows_core::BOOL {
    if reason == DLL_PROCESS_ATTACH {
        let _ = DisableThreadLibraryCalls(hinst.into());
        if STARTED
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let proc: LPTHREAD_START_ROUTINE = Some(bootstrap_thread);
            if let Ok(th) = CreateThread(None, 0, proc, None, Default::default(), None) {
                let _ = CloseHandle(th);
            }
        }
    }
    TRUE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_path_syntax_allows_local_media_and_blocks_remote_or_system_paths() {
        assert!(is_safe_video_path_syntax(
            r"C:\Users\alice\Videos\wallpaper.mp4"
        ));
        assert!(is_safe_video_path_syntax(r"D:\Media\clip.webm"));
        assert!(!is_safe_video_path_syntax("http://example.com/v.mp4"));
        assert!(!is_safe_video_path_syntax("https://example.com/v.mp4"));
        assert!(!is_safe_video_path_syntax("file:///C:/v.mp4"));
        assert!(!is_safe_video_path_syntax(r"\\server\share\v.mp4"));
        assert!(!is_safe_video_path_syntax(r"\\?\UNC\server\share\v.mp4"));
        assert!(!is_safe_video_path_syntax(r"C:\Users\alice\..\v.mp4"));
        assert!(!is_safe_video_path_syntax(r"C:\Windows\System32\v.mp4"));
        assert!(!is_safe_video_path_syntax(r"C:\Users\alice\evil.exe"));
        assert!(!is_safe_video_path_syntax(r"C:\Users\alice\evil.dll"));
        assert!(!is_safe_video_path_syntax(""));
    }

    #[test]
    fn gpu_frame_validation_rejects_non_bgra_and_short_pitch() {
        assert!(is_supported_gpu_bgra_format(DXGI_FORMAT_B8G8R8A8_UNORM));
        assert!(is_supported_gpu_bgra_format(DXGI_FORMAT_B8G8R8X8_UNORM));
        assert!(!is_supported_gpu_bgra_format(DXGI_FORMAT(28))); // R8G8B8A8_UNORM
        assert!(!is_supported_gpu_bgra_format(DXGI_FORMAT(24))); // R10G10B10A2_UNORM
        assert!(!is_supported_gpu_bgra_format(DXGI_FORMAT(103))); // NV12

        assert!(is_supported_mf_rgb_subtype(&MFVideoFormat_ARGB32));
        assert!(is_supported_mf_rgb_subtype(&MFVideoFormat_RGB32));
        assert!(!is_supported_mf_rgb_subtype(&MFMediaType_Video));

        assert_eq!(
            validate_mapped_gpu_frame(DXGI_FORMAT_B8G8R8A8_UNORM, 1920, 1088, 1920 * 4, 1920, 1088, 1080),
            Some((1920, 1080))
        );
        assert_eq!(
            validate_mapped_gpu_frame(DXGI_FORMAT_B8G8R8A8_UNORM, 1280, 720, 1920 * 4, 1920, 1080, 1080),
            Some((1280, 720))
        );
        assert_eq!(
            validate_mapped_gpu_frame(DXGI_FORMAT(28), 1920, 1080, 1920 * 4, 1920, 1080, 1080),
            None
        );
        assert_eq!(
            validate_mapped_gpu_frame(DXGI_FORMAT_B8G8R8A8_UNORM, 1920, 1080, 1000, 1920, 1080, 1080),
            None
        );
    }
}
