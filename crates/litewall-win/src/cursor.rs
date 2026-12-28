//! Native animated custom mouse cursor engine (`CursorController`) backed by
//! the 8 user-supplied cursor packs bundled in `LiteWallpaper.Cursors.pak` (`LWCURPK1`).
//!
//! - Parses `LWCURPK1` safely with strict bounds checks, extracts each selected pack's
//!   `.ani` / `.cur` files into `%LOCALAPPDATA%\LiteWallpaper\cursor-cache\<pack>\`,
//!   and applies ALL roles present in the pack (Arrow, Hand, IBeam, Wait, Resize, No,
//!   AppStarting, Crosshair, UpArrow, NWPen, Help, Pin, Person, etc.).
//! - Loads fresh native `HCURSOR` handles with `LoadImageW(LR_LOADFROMFILE)` and passes
//!   them straight to `SetSystemCursor` (never calling `CopyIcon`, which can flatten
//!   animated `.ani` cursors to frame 0).
//! - Uses global Raw Input (`RegisterRawInputDevices` + `RIDEV_INPUTSINK`) on a hidden
//!   message-only window ONLY when click ripple or motion trail FX are enabled.
//! - Zero forbidden static imports; bulletproof OS restoration via `SPI_SETCURSORS`
//!   in `restore()`, `Drop`, and startup crash recovery (`cursor-active.flag`).

use crate::d2d_shared;
use crate::imaging::save_png_from_bgra;
use crate::paths;
use crate::strings::to_wide;
use litewall_core::cursor::{CursorSettings, CURSOR_PACKS};
use litewall_core::{Error, Json, Result};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_ELLIPSE,
    D2D1_ROUNDED_RECT, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEMOUSE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyCursor, DestroyWindow, DrawIconEx, GetCursorPos,
    GetSystemMetrics, LoadImageW, PostMessageW, RegisterClassExW, SetSystemCursor, ShowWindow,
    SystemParametersInfoW, UpdateLayeredWindow, DI_NORMAL, HCURSOR, HICON, HWND_MESSAGE,
    IMAGE_CURSOR, LR_LOADFROMFILE, OCR_APPSTARTING, OCR_CROSS, OCR_HAND, OCR_HELP, OCR_IBEAM,
    OCR_NO, OCR_NORMAL, OCR_SIZEALL, OCR_SIZENESW, OCR_SIZENS, OCR_SIZENWSE, OCR_SIZEWE, OCR_UP,
    OCR_WAIT, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SPIF_SENDCHANGE, SPI_SETCURSORS, SW_HIDE, SW_SHOWNOACTIVATE, SYSTEM_CURSOR_ID, ULW_ALPHA,
    WM_INPUT, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_numerics::Vector2;

const PAK_MAGIC: &[u8; 8] = b"LWCURPK1";
const PAK_FILENAME: &str = "LiteWallpaper.Cursors.pak";
const CURSOR_INPUT_CLASS: &str = "LiteWallpaper.CursorInput";
const CURSOR_FX_CLASS: &str = "LiteWallpaper.CursorFx";
const RI_MOUSE_LEFT_BUTTON_DOWN: u16 = 0x0001;
const RI_MOUSE_RIGHT_BUTTON_DOWN: u16 = 0x0004;
const RIPPLE_DURATION: Duration = Duration::from_millis(320);
const TRAIL_DURATION: Duration = Duration::from_millis(190);
const MAX_RIPPLES: usize = 6;
const MAX_TRAIL_PTS: usize = 10;

static TRACK_MOTION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const FX_DIB_IDLE_RELEASE: Duration = Duration::from_secs(2);
const PAK_CACHE_STAMP_FILE: &str = ".pak-stamp";

fn compute_fx_dib_size(cur_w: i32, cur_h: i32, req_w: i32, req_h: i32) -> (i32, i32) {
    let rw = req_w.clamp(1, 1400);
    let rh = req_h.clamp(1, 1000);
    let padded_w = (rw + 32).clamp(1, 1400);
    let padded_h = (rh + 32).clamp(1, 1000);
    if cur_w <= 0 || cur_h <= 0 {
        return (padded_w, padded_h);
    }
    let cur_area = i64::from(cur_w) * i64::from(cur_h);
    let req_area = i64::from(rw) * i64::from(rh);
    if rw > cur_w || rh > cur_h {
        let grow_w = rw.max(cur_w).min(1400);
        let grow_h = rh.max(cur_h).min(1000);
        let grow_area = i64::from(grow_w) * i64::from(grow_h);
        if grow_area <= req_area.saturating_mul(2) {
            return (grow_w, grow_h);
        }
        return (padded_w, padded_h);
    }
    if (cur_w > 256 || cur_h > 256) && req_area.saturating_mul(2) < cur_area {
        return (padded_w, padded_h);
    }
    (cur_w, cur_h)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorPakEntry {
    pub pack_id: String,
    pub role_id: u32,
    pub is_ani: bool,
    pub offset: usize,
    pub length: usize,
}

#[derive(Clone, Debug)]
pub struct CursorPakIndex {
    pub entries: Vec<CursorPakEntry>,
}

impl CursorPakIndex {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 12 {
            return Err(Error::new("cursor pak too short"));
        }
        if &bytes[0..8] != PAK_MAGIC {
            return Err(Error::new("invalid cursor pak magic"));
        }
        let count = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        if count == 0 || count > 4096 {
            return Err(Error::new("invalid cursor pak entry count"));
        }
        let mut pos = 12usize;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            if pos >= bytes.len() {
                return Err(Error::new("truncated cursor pak index"));
            }
            let pid_len = bytes[pos] as usize;
            pos += 1;
            if pid_len == 0 || pos + pid_len + 13 > bytes.len() {
                return Err(Error::new("corrupt cursor pak entry"));
            }
            let pack_id = std::str::from_utf8(&bytes[pos..pos + pid_len])
                .map_err(|_| Error::new("invalid cursor pak id"))?
                .to_string();
            pos += pid_len;
            let role_id = u32::from_le_bytes([
                bytes[pos],
                bytes[pos + 1],
                bytes[pos + 2],
                bytes[pos + 3],
            ]);
            pos += 4;
            let is_ani = bytes[pos] != 0;
            pos += 1;
            let offset = u32::from_le_bytes([
                bytes[pos],
                bytes[pos + 1],
                bytes[pos + 2],
                bytes[pos + 3],
            ]) as usize;
            pos += 4;
            let length = u32::from_le_bytes([
                bytes[pos],
                bytes[pos + 1],
                bytes[pos + 2],
                bytes[pos + 3],
            ]) as usize;
            pos += 4;
            let end = offset
                .checked_add(length)
                .ok_or_else(|| Error::new("cursor pak offset overflow"))?;
            if length == 0 || end > bytes.len() {
                return Err(Error::new("cursor pak payload out of bounds"));
            }
            entries.push(CursorPakEntry {
                pack_id,
                role_id,
                is_ani,
                offset,
                length,
            });
        }
        Ok(Self { entries })
    }

    pub fn parse_reader<R: std::io::Read>(reader: &mut R, file_len: u64) -> Result<Self> {
        if file_len < 12 {
            return Err(Error::new("cursor pak too short"));
        }
        let mut hdr = [0u8; 12];
        reader
            .read_exact(&mut hdr)
            .map_err(|e| Error::new(format!("read cursor pak header: {e}")))?;
        if &hdr[0..8] != PAK_MAGIC {
            return Err(Error::new("invalid cursor pak magic"));
        }
        let count = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize;
        if count == 0 || count > 4096 {
            return Err(Error::new("invalid cursor pak entry count"));
        }
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            let mut len_buf = [0u8; 1];
            reader
                .read_exact(&mut len_buf)
                .map_err(|_| Error::new("truncated cursor pak index"))?;
            let pid_len = len_buf[0] as usize;
            if pid_len == 0 {
                return Err(Error::new("corrupt cursor pak entry"));
            }
            let mut id_buf = vec![0u8; pid_len];
            reader
                .read_exact(&mut id_buf)
                .map_err(|_| Error::new("corrupt cursor pak entry"))?;
            let pack_id = std::str::from_utf8(&id_buf)
                .map_err(|_| Error::new("invalid cursor pak id"))?
                .to_string();
            let mut meta = [0u8; 13];
            reader
                .read_exact(&mut meta)
                .map_err(|_| Error::new("corrupt cursor pak entry"))?;
            let role_id = u32::from_le_bytes([meta[0], meta[1], meta[2], meta[3]]);
            let is_ani = meta[4] != 0;
            let offset = u32::from_le_bytes([meta[5], meta[6], meta[7], meta[8]]) as usize;
            let length = u32::from_le_bytes([meta[9], meta[10], meta[11], meta[12]]) as usize;
            let end = (offset as u64)
                .checked_add(length as u64)
                .ok_or_else(|| Error::new("cursor pak offset overflow"))?;
            if length == 0 || end > file_len {
                return Err(Error::new("cursor pak payload out of bounds"));
            }
            entries.push(CursorPakEntry {
                pack_id,
                role_id,
                is_ani,
                offset,
                length,
            });
        }
        Ok(Self { entries })
    }

    pub fn pack_entries(&self, pack_id: &str) -> Vec<&CursorPakEntry> {
        self.entries
            .iter()
            .filter(|e| e.pack_id == pack_id)
            .collect()
    }
}

pub fn locate_cursor_pak() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(PAK_FILENAME);
            if sibling.is_file() {
                return Some(sibling);
            }
            let mut cur = Some(dir);
            for _ in 0..6 {
                if let Some(d) = cur {
                    let cand = d.join("packaging").join("rust").join(PAK_FILENAME);
                    if cand.is_file() {
                        return Some(cand);
                    }
                    cur = d.parent();
                } else {
                    break;
                }
            }
        }
    }
    let dev = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("packaging")
        .join("rust")
        .join(PAK_FILENAME);
    dev.is_file().then_some(dev)
}

#[cfg(test)]
fn load_pak_bytes() -> Result<Vec<u8>> {
    let path = locate_cursor_pak()
        .ok_or_else(|| Error::new("LiteWallpaper.Cursors.pak not found"))?;
    std::fs::read(&path).map_err(|e| Error::new(format!("read cursor pak: {e}")))
}

fn cache_stamp_for_pack(
    pak_size: u64,
    pak_modified: u64,
    entries: &[&CursorPakEntry],
) -> String {
    let payload_sum: u64 = entries.iter().map(|e| e.length as u64).sum();
    format!("{pak_size}:{pak_modified}:{}:{payload_sum}", entries.len())
}

static CURSOR_CACHE_EXTRACT_LOCK: std::sync::OnceLock<std::sync::Mutex<()>> =
    std::sync::OnceLock::new();
static CURSOR_CACHE_TMP_SEQ: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

fn extract_pack_files_streaming_to(
    pak_path: &Path,
    pack_id: &str,
    cache_root: &Path,
) -> Result<Vec<(u32, PathBuf)>> {
    use std::io::{BufReader, Read, Seek, SeekFrom, Write};

    let _extract_guard = CURSOR_CACHE_EXTRACT_LOCK
        .get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    let facts = crate::fileio::file_facts(pak_path)?;
    let file = std::fs::File::open(pak_path)
        .map_err(|e| Error::new(format!("open cursor pak: {e}")))?;
    let mut reader = BufReader::new(file);
    let index = CursorPakIndex::parse_reader(&mut reader, facts.size)?;
    let entries = index.pack_entries(pack_id);
    if entries.is_empty() {
        return Err(Error::new(format!("cursor pack '{pack_id}' missing from pak")));
    }

    let base = cache_root.join(pack_id);
    std::fs::create_dir_all(&base)
        .map_err(|e| Error::new(format!("create cursor cache dir: {e}")))?;

    let expected_stamp = cache_stamp_for_pack(facts.size, facts.modified, &entries);
    let stamp_path = base.join(PAK_CACHE_STAMP_FILE);
    let mut out = Vec::with_capacity(entries.len());
    let stamp_matches = std::fs::read_to_string(&stamp_path)
        .is_ok_and(|s| s.trim() == expected_stamp);
    if stamp_matches {
        let mut all_present = true;
        for entry in &entries {
            let ext = if entry.is_ani { "ani" } else { "cur" };
            let dst = base.join(format!("role_{}.{ext}", entry.role_id));
            if std::fs::metadata(&dst).is_ok_and(|m| m.len() == entry.length as u64) {
                out.push((entry.role_id, dst));
            } else {
                all_present = false;
                break;
            }
        }
        if all_present {
            return Ok(out);
        }
        out.clear();
    }

    let mut copy_buf = vec![0u8; 64 * 1024];
    for entry in &entries {
        let ext = if entry.is_ani { "ani" } else { "cur" };
        let dst = base.join(format!("role_{}.{ext}", entry.role_id));
        let seq = CURSOR_CACHE_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = base.join(format!(
            "role_{}.{ext}.{}.{}.tmp",
            entry.role_id,
            std::process::id(),
            seq,
        ));
        reader
            .seek(SeekFrom::Start(entry.offset as u64))
            .map_err(|e| Error::new(format!("seek cursor pak: {e}")))?;
        let mut dst_file = std::fs::File::create(&tmp)
            .map_err(|e| Error::new(format!("create cursor cache file: {e}")))?;
        let mut remaining = entry.length;
        while remaining > 0 {
            let want = remaining.min(copy_buf.len());
            reader
                .read_exact(&mut copy_buf[..want])
                .map_err(|e| Error::new(format!("read cursor pak payload: {e}")))?;
            dst_file
                .write_all(&copy_buf[..want])
                .map_err(|e| Error::new(format!("write cursor cache file: {e}")))?;
            remaining -= want;
        }
        dst_file
            .flush()
            .map_err(|e| Error::new(format!("flush cursor cache file: {e}")))?;
        drop(dst_file);
        let mut last_err: Option<std::io::Error> = None;
        let mut finalized = false;
        for attempt in 0..6 {
            if dst.exists() {
                let _ = std::fs::remove_file(&dst);
            }
            match std::fs::rename(&tmp, &dst) {
                Ok(()) => {
                    finalized = true;
                    break;
                }
                Err(e) => {
                    last_err = Some(e);
                    if attempt < 5 {
                        std::thread::sleep(Duration::from_millis(15));
                    }
                }
            }
        }
        if !finalized {
            let _ = std::fs::remove_file(&tmp);
            let existing_ok = std::fs::File::open(&dst)
                .and_then(|f| f.metadata())
                .is_ok_and(|m| m.len() == entry.length as u64);
            if !existing_ok {
                let err = last_err
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "unknown error".to_string());
                return Err(Error::new(format!("finalize cursor cache: {err}")));
            }
        }
        out.push((entry.role_id, dst));
    }
    let _ = std::fs::write(&stamp_path, &expected_stamp);
    Ok(out)
}

fn extract_pack_files_streaming(pak_path: &Path, pack_id: &str) -> Result<Vec<(u32, PathBuf)>> {
    let cache_root = paths::data_directory()?.join("cursor-cache");
    extract_pack_files_streaming_to(pak_path, pack_id, &cache_root)
}

fn load_cursor_from_file(path: &Path, size_px: i32) -> Option<HCURSOR> {
    let wpath = to_wide(&path.to_string_lossy());
    unsafe {
        let h = LoadImageW(
            None,
            PCWSTR(wpath.as_ptr()),
            IMAGE_CURSOR,
            size_px,
            size_px,
            LR_LOADFROMFILE,
        )
        .or_else(|_| {
            LoadImageW(
                None,
                PCWSTR(wpath.as_ptr()),
                IMAGE_CURSOR,
                0,
                0,
                LR_LOADFROMFILE,
            )
        })
        .ok()?;
        (!h.0.is_null()).then_some(HCURSOR(h.0))
    }
}

fn cursor_role_size_px(role_id: u32, size_px: u16, text_size_pct: u8) -> i32 {
    if role_id == OCR_IBEAM.0 {
        ((f32::from(size_px.clamp(24, 64)) * f32::from(text_size_pct.clamp(50, 100)) / 100.0)
            .round() as i32)
            .clamp(16, 64)
    } else {
        i32::from(size_px.clamp(24, 64))
    }
}

fn map_custom_cursor_filename(stem: &str) -> Option<u32> {
    let s = stem.to_ascii_lowercase();
    let has = |k: &str| s == k || s.contains(k);
    if has("appstarting") || has("working") || has("background") {
        Some(OCR_APPSTARTING.0)
    } else if has("sizenwse") || has("nwse") || has("dgn1") {
        Some(OCR_SIZENWSE.0)
    } else if has("sizenesw") || has("nesw") || has("dgn2") {
        Some(OCR_SIZENESW.0)
    } else if has("sizens") || has("vert") || s == "ns" || s.ends_with("_ns") || s.ends_with("-ns") {
        Some(OCR_SIZENS.0)
    } else if has("sizewe") || has("horiz") || s == "we" || s.ends_with("_we") || s.ends_with("-we") {
        Some(OCR_SIZEWE.0)
    } else if has("sizeall") || has("move") {
        Some(OCR_SIZEALL.0)
    } else if has("ibeam") || has("beam") || has("text") {
        Some(OCR_IBEAM.0)
    } else if has("hand") || has("link") {
        Some(OCR_HAND.0)
    } else if has("wait") || has("busy") {
        Some(OCR_WAIT.0)
    } else if has("cross") || has("precision") {
        Some(OCR_CROSS.0)
    } else if has("unavailable") || s == "no" || s.ends_with("_no") || s.ends_with("-no") || has("unavail") {
        Some(OCR_NO.0)
    } else if has("alternate") || s == "up" || s.ends_with("_up") || s.ends_with("-up") || has("uparrow") {
        Some(OCR_UP.0)
    } else if has("help") {
        Some(OCR_HELP.0)
    } else if has("normal") || has("arrow") || has("pointer") || has("default") {
        Some(OCR_NORMAL.0)
    } else {
        None
    }
}

fn apply_custom_dir(dir: &Path, size_px: u16, text_size_pct: u8) -> Result<usize> {
    if dir.as_os_str().is_empty() || !dir.is_dir() {
        return Err(Error::new("Choose a valid folder containing .cur or .ani files"));
    }
    let read = std::fs::read_dir(dir)
        .map_err(|e| Error::new(format!("read custom cursor folder: {e}")))?;
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in read.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "cur" || ext == "ani" {
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            files.push((stem, p));
        }
    }
    if files.is_empty() {
        return Err(Error::new("No .cur or .ani files found in selected folder"));
    }
    files.sort_by_key(|a| a.0.to_ascii_lowercase());

    let mut mapped: Vec<(u32, PathBuf)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (stem, p) in &files {
        if let Some(role) = map_custom_cursor_filename(stem) {
            if seen.insert(role) {
                mapped.push((role, p.clone()));
            }
        }
    }
    if mapped.is_empty() {
        mapped.push((OCR_NORMAL.0, files[0].1.clone()));
    }

    unsafe {
        let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, Default::default());
    }
    let mut applied = 0usize;
    for (role_id, path) in mapped {
        let sz = cursor_role_size_px(role_id, size_px, text_size_pct);
        let Some(hcur) = load_cursor_from_file(&path, sz) else {
            continue;
        };
        unsafe {
            if SetSystemCursor(hcur, SYSTEM_CURSOR_ID(role_id)).is_ok() {
                applied += 1;
            } else {
                let _ = DestroyCursor(hcur);
            }
        }
    }
    if applied == 0 {
        return Err(Error::new("failed to load any custom cursor files from folder"));
    }
    Ok(applied)
}

fn apply_pack_from_pak(pack_id: &str, size_px: u16, text_size_pct: u8) -> Result<usize> {
    let pak_path = locate_cursor_pak()
        .ok_or_else(|| Error::new("LiteWallpaper.Cursors.pak not found"))?;
    let files = extract_pack_files_streaming(&pak_path, pack_id)?;

    // Reset OS cursors only for partial packs; full 17-role packs overwrite every role directly.
    if files.len() < 17 {
        unsafe {
            let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, Default::default());
        }
    }

    let mut applied = 0usize;
    for (role_id, path) in files {
        let sz = cursor_role_size_px(role_id, size_px, text_size_pct);
        let Some(hcur) = load_cursor_from_file(&path, sz) else {
            continue;
        };
        unsafe {
            // SetSystemCursor takes ownership of `hcur` on success; destroy only on failure.
            if SetSystemCursor(hcur, SYSTEM_CURSOR_ID(role_id)).is_ok() {
                applied += 1;
            } else {
                let _ = DestroyCursor(hcur);
            }
        }
    }
    if applied == 0 {
        return Err(Error::new(format!(
            "failed to apply any cursor roles for '{pack_id}'"
        )));
    }
    Ok(applied)
}

#[derive(Clone, Copy, Debug)]
enum RawCursorEv {
    LeftDown(i32, i32),
    RightDown(i32, i32),
    Move(i32, i32),
}

struct CursorInputQueue {
    notify_hwnd: isize,
    notify_msg: u32,
    pending: VecDeque<RawCursorEv>,
    track_motion: bool,
    last_move_at: Option<Instant>,
}

thread_local! {
    static CURSOR_INPUT: RefCell<CursorInputQueue> = const {
        RefCell::new(CursorInputQueue {
            notify_hwnd: 0,
            notify_msg: 0,
            pending: VecDeque::new(),
            track_motion: false,
            last_move_at: None,
        })
    };
}

fn push_raw_ev(ev: RawCursorEv) {
    let wake = CURSOR_INPUT.with(|cell| {
        let mut q = cell.borrow_mut();
        if q.pending.len() >= 128 {
            q.pending.pop_front();
        }
        q.pending.push_back(ev);
        (q.notify_hwnd != 0 && q.notify_msg != 0).then_some((q.notify_hwnd, q.notify_msg))
    });
    if let Some((hwnd_raw, msg)) = wake {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd_raw as *mut _)), msg, WPARAM(0), LPARAM(0));
        }
    }
}

struct OwnedDib {
    dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl OwnedDib {
    fn new(width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.0.is_null() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(bitmap) =
            (unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) })
        else {
            unsafe {
                let _ = DeleteDC(dc);
            }
            return None;
        };
        if bits.is_null() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(dc);
            }
            return None;
        }
        let old_obj = unsafe { SelectObject(dc, HGDIOBJ(bitmap.0)) };
        unsafe {
            std::ptr::write_bytes(bits as *mut u8, 0, (width as usize) * (height as usize) * 4);
        }
        Some(Self {
            dc,
            bitmap,
            old_obj,
            bits: bits as *mut u8,
            width,
            height,
        })
    }

    fn clear_rect(&mut self, w: i32, h: i32) {
        let cw = w.clamp(0, self.width) as usize;
        let ch = h.clamp(0, self.height) as usize;
        if cw == 0 || ch == 0 {
            return;
        }
        let stride = (self.width as usize) * 4;
        let row_bytes = cw * 4;
        if cw == self.width as usize {
            unsafe {
                std::ptr::write_bytes(self.bits, 0, ch * stride);
            }
            return;
        }
        for row in 0..ch {
            unsafe {
                std::ptr::write_bytes(self.bits.add(row * stride), 0, row_bytes);
            }
        }
    }

    fn bytes(&self) -> &[u8] {
        unsafe {
            std::slice::from_raw_parts(
                self.bits,
                (self.width as usize) * (self.height as usize) * 4,
            )
        }
    }
}

impl Drop for OwnedDib {
    fn drop(&mut self) {
        unsafe {
            if !self.dc.0.is_null() {
                if !self.old_obj.0.is_null() {
                    let _ = SelectObject(self.dc, self.old_obj);
                }
                if !self.bitmap.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
                }
                let _ = DeleteDC(self.dc);
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Ripple {
    x: i32,
    y: i32,
    is_right: bool,
    started: Instant,
}

#[derive(Clone, Copy, Debug)]
struct TrailPt {
    x: i32,
    y: i32,
    at: Instant,
}

pub struct CursorController {
    settings: CursorSettings,
    scheme_applied: bool,
    applied_pack: String,
    applied_size: u16,
    applied_text_size_pct: u8,
    applied_custom_dir: String,
    applied_roles: usize,
    last_error: String,
    class_registered: bool,
    input_hwnd: HWND,
    fx_hwnd: HWND,
    raw_registered: bool,
    ripples: Vec<Ripple>,
    trail: VecDeque<TrailPt>,
    fx_dib: Option<OwnedDib>,
    fx_visible: bool,
    fx_bounds: RECT,
    fx_idle_since: Option<Instant>,
}

impl Default for CursorController {
    fn default() -> Self {
        Self::new()
    }
}

impl CursorController {
    pub fn new() -> Self {
        Self {
            settings: CursorSettings::default(),
            scheme_applied: false,
            applied_pack: String::new(),
            applied_size: 0,
            applied_text_size_pct: 75,
            applied_custom_dir: String::new(),
            applied_roles: 0,
            last_error: String::new(),
            class_registered: false,
            input_hwnd: HWND::default(),
            fx_hwnd: HWND::default(),
            raw_registered: false,
            ripples: Vec::new(),
            trail: VecDeque::new(),
            fx_dib: None,
            fx_visible: false,
            fx_bounds: RECT::default(),
            fx_idle_since: None,
        }
    }

    pub fn set_notify_target(&self, hwnd: HWND, msg: u32) {
        CURSOR_INPUT.with(|cell| {
            let mut q = cell.borrow_mut();
            q.notify_hwnd = hwnd.0 as isize;
            q.notify_msg = msg;
        });
    }

    /// Cleans up OS cursors on startup if a previous run crashed while custom cursors were active.
    pub fn recover_if_dirty() {
        Self::recover_if_dirty_unless_applying(false);
    }

    /// Variant that skips the redundant `SPI_SETCURSORS` call when `apply_pack_from_pak()`
    /// is about to reset and reapply the cursor scheme immediately afterward.
    pub fn recover_if_dirty_unless_applying(will_apply_pack: bool) {
        if let Ok(dir) = paths::data_directory() {
            let flag = dir.join("cursor-active.flag");
            if flag.is_file() {
                if !will_apply_pack {
                    unsafe {
                        // Flag 0 resets cursors in kernel user32 without a blocking HWND_BROADCAST storm on boot.
                        let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, Default::default());
                    }
                }
                let _ = std::fs::remove_file(&flag);
            }
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.settings.enabled
    }

    pub fn is_animating(&self) -> bool {
        !self.ripples.is_empty() || !self.trail.is_empty()
    }

    pub fn apply(&mut self, settings: &CursorSettings) {
        if !settings.enabled {
            self.restore();
            self.settings = settings.clone();
            return;
        }
        self.settings = settings.clone();
        if self.settings.pack == "native" {
            if self.scheme_applied {
                unsafe {
                    let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, SPIF_SENDCHANGE);
                }
                self.scheme_applied = false;
                self.applied_roles = 0;
                self.set_active_flag(false);
            }
            self.applied_pack = "native".into();
            self.applied_size = self.settings.size_px;
            self.applied_text_size_pct = self.settings.text_size_pct;
            self.applied_custom_dir.clear();
            self.last_error.clear();
        } else {
            let need_scheme = !self.scheme_applied
                || self.applied_pack != self.settings.pack
                || self.applied_size != self.settings.size_px
                || self.applied_text_size_pct != self.settings.text_size_pct
                || (self.settings.pack == "custom"
                    && self.applied_custom_dir != self.settings.custom_dir);
            if need_scheme {
                let res = if self.settings.pack == "custom" {
                    apply_custom_dir(
                        Path::new(&self.settings.custom_dir),
                        self.settings.size_px,
                        self.settings.text_size_pct,
                    )
                } else {
                    apply_pack_from_pak(
                        &self.settings.pack,
                        self.settings.size_px,
                        self.settings.text_size_pct,
                    )
                };
                match res {
                    Ok(roles) => {
                        self.scheme_applied = true;
                        self.applied_pack = self.settings.pack.clone();
                        self.applied_size = self.settings.size_px;
                        self.applied_text_size_pct = self.settings.text_size_pct;
                        self.applied_custom_dir = self.settings.custom_dir.clone();
                        self.applied_roles = roles;
                        self.last_error.clear();
                        self.set_active_flag(true);
                    }
                    Err(err) => {
                        self.last_error = err.to_string();
                        if self.settings.pack != "custom" {
                            self.restore();
                            return;
                        }
                    }
                }
            }
        }
        let need_raw = self.settings.click_ripple || self.settings.cursor_trail;
        TRACK_MOTION.store(
            self.settings.cursor_trail,
            std::sync::atomic::Ordering::Release,
        );
        CURSOR_INPUT.with(|cell| {
            cell.borrow_mut().track_motion = self.settings.cursor_trail;
        });
        if need_raw {
            self.ensure_input_window();
            self.ensure_raw_input(true);
        } else {
            self.ensure_raw_input(false);
        }
        if !need_raw {
            self.hide_fx();
        }
    }

    pub fn restore(&mut self) {
        self.settings.enabled = false;
        self.ensure_raw_input(false);
        self.destroy_windows();
        self.scheme_applied = false;
        self.applied_pack.clear();
        self.applied_size = 0;
        self.applied_text_size_pct = 75;
        self.applied_custom_dir.clear();
        self.applied_roles = 0;
        self.ripples.clear();
        self.trail.clear();
        unsafe {
            let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, SPIF_SENDCHANGE);
        }
        self.set_active_flag(false);
    }

    fn set_active_flag(&self, active: bool) {
        if let Ok(dir) = paths::data_directory() {
            let flag = dir.join("cursor-active.flag");
            if active {
                let _ = std::fs::write(&flag, "1");
            } else {
                let _ = std::fs::remove_file(&flag);
            }
        }
    }

    pub fn release_idle_caches(&mut self) {
        if !self.is_animating() {
            self.fx_dib = None;
            self.fx_idle_since = None;
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        if !self.settings.enabled {
            return None;
        }
        if !self.ripples.is_empty() || !self.trail.is_empty() {
            return Some(Instant::now() + Duration::from_millis(16));
        }
        if self.fx_dib.is_some() {
            return self.fx_idle_since.map(|t| t + FX_DIB_IDLE_RELEASE);
        }
        None
    }

    pub fn tick(&mut self) {
        if !self.settings.enabled {
            return;
        }
        let events: Vec<RawCursorEv> =
            CURSOR_INPUT.with(|cell| cell.borrow_mut().pending.drain(..).collect());
        let now = Instant::now();
        for ev in events {
            match ev {
                RawCursorEv::LeftDown(x, y) => {
                    if self.settings.click_ripple {
                        if self.ripples.len() >= MAX_RIPPLES {
                            self.ripples.remove(0);
                        }
                        self.ripples.push(Ripple {
                            x,
                            y,
                            is_right: false,
                            started: now,
                        });
                    }
                }
                RawCursorEv::RightDown(x, y) => {
                    if self.settings.click_ripple {
                        if self.ripples.len() >= MAX_RIPPLES {
                            self.ripples.remove(0);
                        }
                        self.ripples.push(Ripple {
                            x,
                            y,
                            is_right: true,
                            started: now,
                        });
                    }
                }
                RawCursorEv::Move(x, y) => {
                    if self.settings.cursor_trail {
                        if self.trail.len() >= MAX_TRAIL_PTS {
                            self.trail.pop_front();
                        }
                        self.trail.push_back(TrailPt { x, y, at: now });
                    }
                }
            }
        }
        self.ripples
            .retain(|r| now.saturating_duration_since(r.started) < RIPPLE_DURATION);
        self.trail
            .retain(|p| now.saturating_duration_since(p.at) < TRAIL_DURATION);
        if self.ripples.is_empty() && self.trail.is_empty() {
            self.hide_fx();
            if self.fx_dib.is_some()
                && self
                    .fx_idle_since
                    .is_some_and(|t| now.saturating_duration_since(t) >= FX_DIB_IDLE_RELEASE)
            {
                self.fx_dib = None;
                self.fx_idle_since = None;
            }
        } else {
            self.render_fx(now);
        }
    }

    pub fn status_json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("enabled", self.settings.enabled)
            .set("pack", self.settings.pack.clone())
            .set("size_px", f64::from(self.settings.size_px))
            .set("roles_applied", self.applied_roles as f64)
            .set("ripple", self.settings.click_ripple)
            .set("trail", self.settings.cursor_trail)
            .set(
                "status_note",
                if !self.last_error.is_empty() {
                    format!("Cursor pack error: {}", self.last_error)
                } else if !self.settings.enabled {
                    "Default Windows cursor".to_string()
                } else {
                    format!(
                        "Active · {} · {}px · {} roles",
                        CursorSettings::pack_display_name(&self.settings.pack),
                        self.settings.size_px,
                        self.applied_roles
                    )
                },
            );
        obj
    }

    fn ensure_classes(&mut self) {
        if self.class_registered {
            return;
        }
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }
            .map(Into::into)
            .unwrap_or_default();
        let in_cls = to_wide(CURSOR_INPUT_CLASS);
        let fx_cls = to_wide(CURSOR_FX_CLASS);
        unsafe {
            let _ = RegisterClassExW(&WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(cursor_input_wnd_proc),
                hInstance: hinst,
                lpszClassName: PCWSTR(in_cls.as_ptr()),
                ..Default::default()
            });
            let _ = RegisterClassExW(&WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(cursor_fx_wnd_proc),
                hInstance: hinst,
                lpszClassName: PCWSTR(fx_cls.as_ptr()),
                ..Default::default()
            });
        }
        self.class_registered = true;
    }

    fn ensure_input_window(&mut self) {
        if !self.input_hwnd.0.is_null() {
            return;
        }
        self.ensure_classes();
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }
            .map(Into::into)
            .unwrap_or_default();
        let cls = to_wide(CURSOR_INPUT_CLASS);
        self.input_hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(hinst),
                None,
            )
        }
        .unwrap_or_default();
    }

    fn ensure_raw_input(&mut self, enable: bool) {
        if enable == self.raw_registered {
            return;
        }
        if enable {
            if self.input_hwnd.0.is_null() {
                return;
            }
            let rid = [RAWINPUTDEVICE {
                usUsagePage: 0x01,
                usUsage: 0x02,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: self.input_hwnd,
            }];
            if unsafe {
                RegisterRawInputDevices(&rid, std::mem::size_of::<RAWINPUTDEVICE>() as u32)
            }
            .is_ok()
            {
                self.raw_registered = true;
            }
        } else {
            let rid = [RAWINPUTDEVICE {
                usUsagePage: 0x01,
                usUsage: 0x02,
                dwFlags: RIDEV_REMOVE,
                hwndTarget: HWND::default(),
            }];
            unsafe {
                let _ = RegisterRawInputDevices(&rid, std::mem::size_of::<RAWINPUTDEVICE>() as u32);
            }
            self.raw_registered = false;
        }
    }

    fn hide_fx(&mut self) {
        if self.fx_visible && !self.fx_hwnd.0.is_null() {
            unsafe {
                let _ = ShowWindow(self.fx_hwnd, SW_HIDE);
            }
            self.fx_visible = false;
        }
        if self.fx_dib.is_some() && self.fx_idle_since.is_none() {
            self.fx_idle_since = Some(Instant::now());
        }
    }

    fn render_fx(&mut self, now: Instant) {
        self.fx_idle_since = None;
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        for r in &self.ripples {
            min_x = min_x.min(r.x - 48);
            min_y = min_y.min(r.y - 48);
            max_x = max_x.max(r.x + 48);
            max_y = max_y.max(r.y + 48);
        }
        for p in &self.trail {
            min_x = min_x.min(p.x - 16);
            min_y = min_y.min(p.y - 16);
            max_x = max_x.max(p.x + 16);
            max_y = max_y.max(p.y + 16);
        }
        let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
        let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
        let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(1);
        let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(1);
        min_x = min_x.max(vx);
        min_y = min_y.max(vy);
        max_x = max_x.min(vx + vw);
        max_y = max_y.min(vy + vh);
        let w = (max_x - min_x).clamp(1, 1400);
        let h = (max_y - min_y).clamp(1, 1000);
        if self.fx_hwnd.0.is_null() {
            self.ensure_classes();
            let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }
                .map(Into::into)
                .unwrap_or_default();
            let cls = to_wide(CURSOR_FX_CLASS);
            self.fx_hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST
                        | WS_EX_NOACTIVATE,
                    PCWSTR(cls.as_ptr()),
                    PCWSTR::null(),
                    WS_POPUP,
                    min_x,
                    min_y,
                    w,
                    h,
                    None,
                    None,
                    Some(hinst),
                    None,
                )
            }
            .unwrap_or_default();
            if self.fx_hwnd.0.is_null() {
                return;
            }
        }
        let (cur_w, cur_h) = self
            .fx_dib
            .as_ref()
            .map_or((0, 0), |d| (d.width, d.height));
        let (target_w, target_h) = compute_fx_dib_size(cur_w, cur_h, w, h);
        if self.fx_dib.is_none() || target_w != cur_w || target_h != cur_h {
            self.fx_dib = OwnedDib::new(target_w, target_h);
        }
        let Some(ref mut dib) = self.fx_dib else {
            return;
        };
        dib.clear_rect(w, h);
        let Some((factory, _dw, rt, brush, _gen)) = d2d_shared::acquire() else {
            return;
        };
        let bounds = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        if !d2d_shared::prepare_dc_target(&rt, dib.dc, &bounds, 1.0) {
            return;
        }
        let accent = rgb_color(self.settings.accent_rgb, 1.0);
        let primary = rgb_color(self.settings.primary_rgb, 1.0);
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            for p in &self.trail {
                let age = now.saturating_duration_since(p.at).as_secs_f32()
                    / TRAIL_DURATION.as_secs_f32();
                let life = (1.0 - age).clamp(0.0, 1.0);
                brush.SetColor(&D2D1_COLOR_F {
                    a: life * 0.48,
                    ..accent
                });
                let rad = 1.5 + 3.2 * life;
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2::new((p.x - min_x) as f32, (p.y - min_y) as f32),
                        radiusX: rad,
                        radiusY: rad,
                    },
                    &brush,
                );
            }

            for r in &self.ripples {
                let t = (now.saturating_duration_since(r.started).as_secs_f32()
                    / RIPPLE_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
                let eased = 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t);
                let cx = (r.x - min_x) as f32;
                let cy = (r.y - min_y) as f32;
                let alpha = (1.0 - t).powf(1.4) * 0.90;
                if r.is_right {
                    let rad = 8.0 + 26.0 * eased;
                    brush.SetColor(&D2D1_COLOR_F { a: alpha, ..accent });
                    for side in [-1.0f32, 1.0f32] {
                        if let Ok(geom) = factory.CreatePathGeometry() {
                            if let Ok(sink) = geom.Open() {
                                sink.BeginFigure(
                                    Vector2::new(cx + side * rad * 0.45, cy - rad * 0.88),
                                    D2D1_FIGURE_BEGIN_HOLLOW,
                                );
                                sink.AddArc(&D2D1_ARC_SEGMENT {
                                    point: Vector2::new(cx + side * rad * 0.45, cy + rad * 0.88),
                                    size: D2D_SIZE_F {
                                        width: rad,
                                        height: rad,
                                    },
                                    rotationAngle: 0.0,
                                    sweepDirection: if side < 0.0 {
                                        D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                                    } else {
                                        D2D1_SWEEP_DIRECTION_CLOCKWISE
                                    },
                                    arcSize: D2D1_ARC_SIZE_SMALL,
                                });
                                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                                if sink.Close().is_ok() {
                                    rt.DrawGeometry(&geom, &brush, 2.2 * (1.0 - t * 0.4), None);
                                }
                            }
                        }
                    }
                    brush.SetColor(&D2D1_COLOR_F {
                        a: alpha * 0.55,
                        ..primary
                    });
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2::new(cx, cy),
                            radiusX: 5.0 + 12.0 * eased,
                            radiusY: 5.0 + 12.0 * eased,
                        },
                        &brush,
                        1.4,
                        None,
                    );
                } else {
                    let rad = 6.0 + 24.0 * eased;
                    brush.SetColor(&D2D1_COLOR_F { a: alpha, ..accent });
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2::new(cx, cy),
                            radiusX: rad,
                            radiusY: rad,
                        },
                        &brush,
                        2.1 * (1.0 - t * 0.5),
                        None,
                    );
                    brush.SetColor(&D2D1_COLOR_F {
                        a: alpha * 0.45,
                        ..primary
                    });
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2::new(cx, cy),
                            radiusX: 4.0 * (1.0 - t),
                            radiusY: 4.0 * (1.0 - t),
                        },
                        &brush,
                    );
                }
            }
            let _ = rt.EndDraw(None, None);
        }
        self.fx_bounds = RECT {
            left: min_x,
            top: min_y,
            right: min_x + w,
            bottom: min_y + h,
        };
        unsafe {
            let pt_src = POINT { x: 0, y: 0 };
            let pt_dst = POINT { x: min_x, y: min_y };
            let sz = SIZE { cx: w, cy: h };
            let blend = BLENDFUNCTION {
                BlendOp: 0,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: 1,
            };
            let _ = UpdateLayeredWindow(
                self.fx_hwnd,
                None,
                Some(&pt_dst),
                Some(&sz),
                Some(dib.dc),
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            if !self.fx_visible {
                let _ = ShowWindow(self.fx_hwnd, SW_SHOWNOACTIVATE);
                self.fx_visible = true;
            }
        }
    }

    fn destroy_windows(&mut self) {
        self.fx_dib = None;
        self.fx_visible = false;
        self.fx_idle_since = None;
        unsafe {
            if !self.fx_hwnd.0.is_null() {
                let _ = DestroyWindow(self.fx_hwnd);
                self.fx_hwnd = HWND::default();
            }
            if !self.input_hwnd.0.is_null() {
                let _ = DestroyWindow(self.input_hwnd);
                self.input_hwnd = HWND::default();
            }
        }
    }
}

impl Drop for CursorController {
    fn drop(&mut self) {
        if self.scheme_applied || self.raw_registered || !self.input_hwnd.0.is_null() {
            self.restore();
        }
    }
}

unsafe extern "system" fn cursor_fx_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

unsafe extern "system" fn cursor_input_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    if msg == WM_INPUT {
        let mut size = std::mem::size_of::<RAWINPUT>() as u32;
        let mut raw = RAWINPUT::default();
        let read = GetRawInputData(
            HRAWINPUT(lp.0 as *mut _),
            RID_INPUT,
            Some(&mut raw as *mut RAWINPUT as *mut _),
            &mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        );
        if read != u32::MAX && raw.header.dwType == RIM_TYPEMOUSE.0 {
            let m = raw.data.mouse;
            let flags = m.Anonymous.Anonymous.usButtonFlags;
            if flags != 0 {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                if (flags & RI_MOUSE_LEFT_BUTTON_DOWN) != 0 {
                    push_raw_ev(RawCursorEv::LeftDown(pt.x, pt.y));
                }
                if (flags & RI_MOUSE_RIGHT_BUTTON_DOWN) != 0 {
                    push_raw_ev(RawCursorEv::RightDown(pt.x, pt.y));
                }
            } else if m.lLastX != 0 || m.lLastY != 0 {
                if !TRACK_MOTION.load(std::sync::atomic::Ordering::Relaxed) {
                    return LRESULT(0);
                }
                let should_push = CURSOR_INPUT.with(|cell| {
                    let mut q = cell.borrow_mut();
                    if !q.track_motion {
                        return false;
                    }
                    let now = Instant::now();
                    if q.last_move_at
                        .is_some_and(|prev| now.duration_since(prev) < Duration::from_millis(16))
                    {
                        return false;
                    }
                    q.last_move_at = Some(now);
                    true
                });
                if should_push {
                    let mut pt = POINT::default();
                    if GetCursorPos(&mut pt).is_ok() {
                        push_raw_ev(RawCursorEv::Move(pt.x, pt.y));
                    }
                }
            }
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn rgb_color(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a: alpha.clamp(0.0, 1.0),
    }
}

/// Renders a crisp contact sheet displaying real frames from all 8 packs in
/// `LiteWallpaper.Cursors.pak` across key Windows roles using `LoadImageW` + `DrawIconEx`.
pub fn render_cursor_contact_sheet_png(path: &Path) -> Result<()> {
    let pak_path = locate_cursor_pak()
        .ok_or_else(|| Error::new("LiteWallpaper.Cursors.pak not found"))?;
    let roles: [(&str, u32); 6] = [
        ("Arrow", OCR_NORMAL.0),
        ("Hand", OCR_HAND.0),
        ("Wait", OCR_WAIT.0),
        ("IBeam", OCR_IBEAM.0),
        ("SizeWE", OCR_SIZEWE.0),
        ("No", OCR_NO.0),
    ];
    let w = 960i32;
    let h = 48 + CURSOR_PACKS.len() as i32 * 88 + 16;
    let mut dib = OwnedDib::new(w, h).ok_or_else(|| Error::new("sheet DIB failed"))?;
    let (_factory, dwrite, rt, brush, _gen) =
        d2d_shared::acquire().ok_or_else(|| Error::new("sheet D2D failed"))?;
    let fam = to_wide("Segoe UI");
    let loc = to_wide("en-us");
    let hdr_fmt = unsafe {
        let f = dwrite
            .CreateTextFormat(
                PCWSTR(fam.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                13.0,
                PCWSTR(loc.as_ptr()),
            )
            .ok();
        if let Some(ref fm) = f {
            let _ = fm.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = fm.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        f
    };
    let lbl_fmt = unsafe {
        let f = dwrite
            .CreateTextFormat(
                PCWSTR(fam.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                14.0,
                PCWSTR(loc.as_ptr()),
            )
            .ok();
        if let Some(ref fm) = f {
            let _ = fm.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = fm.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        f
    };
    let bounds = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };
    if !d2d_shared::prepare_dc_target(&rt, dib.dc, &bounds, 1.0) {
        return Err(Error::new("sheet BindDC failed"));
    }
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&rgb_color(0x0B0B0D, 1.0)));
        rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        if let Some(ref hf) = hdr_fmt {
            brush.SetColor(&rgb_color(0xA6A6AE, 1.0));
            for (ci, (name, _)) in roles.iter().enumerate() {
                let cx = 200.0 + ci as f32 * 124.0;
                let wide: Vec<u16> = name.encode_utf16().collect();
                rt.DrawText(
                    &wide,
                    hf,
                    &D2D_RECT_F {
                        left: cx,
                        top: 12.0,
                        right: cx + 108.0,
                        bottom: 38.0,
                    },
                    &brush,
                    Default::default(),
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
        for (ri, &(pack_id, pack_name, _)) in CURSOR_PACKS.iter().enumerate() {
            let ry = 46.0 + ri as f32 * 88.0;
            brush.SetColor(&rgb_color(0x141418, 1.0));
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 16.0,
                        top: ry,
                        right: w as f32 - 16.0,
                        bottom: ry + 78.0,
                    },
                    radiusX: 10.0,
                    radiusY: 10.0,
                },
                &brush,
            );
            brush.SetColor(&rgb_color(0x282830, 1.0));
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 16.0,
                        top: ry,
                        right: w as f32 - 16.0,
                        bottom: ry + 78.0,
                    },
                    radiusX: 10.0,
                    radiusY: 10.0,
                },
                &brush,
                1.0,
                None,
            );
            if let Some(ref lf) = lbl_fmt {
                brush.SetColor(&rgb_color(0xF5F5F7, 1.0));
                let wide: Vec<u16> = pack_name.encode_utf16().collect();
                rt.DrawText(
                    &wide,
                    lf,
                    &D2D_RECT_F {
                        left: 30.0,
                        top: ry,
                        right: 196.0,
                        bottom: ry + 78.0,
                    },
                    &brush,
                    Default::default(),
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            let _ = pack_id;
        }
        rt.EndDraw(None, None)
            .map_err(|_| Error::new("sheet EndDraw failed"))?;
    }
    // Composite real Win32 cursor icons straight onto the DIB DC with DrawIconEx.
    for (ri, &(pack_id, _, _)) in CURSOR_PACKS.iter().enumerate() {
        let files = extract_pack_files_streaming(&pak_path, pack_id)?;
        let ry = 46 + ri as i32 * 88;
        for (ci, &(_, role_id)) in roles.iter().enumerate() {
            let Some((_, ref fpath)) = files.iter().find(|(rid, _)| *rid == role_id) else {
                continue;
            };
            if let Some(hcur) = load_cursor_from_file(fpath, 48) {
                let x = 230 + ci as i32 * 124;
                let y = ry + 15;
                unsafe {
                    let _ = DrawIconEx(dib.dc, x, y, HICON(hcur.0), 48, 48, 0, None, DI_NORMAL);
                    let _ = DestroyCursor(hcur);
                }
            }
        }
    }
    // Ensure background rows remain fully opaque (alpha 255) for PNG viewers.
    let stride = (w as usize) * 4;
    unsafe {
        for y in 0..(h as usize) {
            for x in 0..(w as usize) {
                *dib.bits.add(y * stride + x * 4 + 3) = 255;
            }
        }
    }
    let _ = &mut dib;
    save_png_from_bgra(dib.bytes(), w as u32, h as u32, path, w as u32, h as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pak_parser_rejects_corrupt_header() {
        assert!(CursorPakIndex::parse(b"").is_err());
        assert!(CursorPakIndex::parse(b"BADMAGIC\x01\x00\x00\x00").is_err());
        assert!(CursorPakIndex::parse(b"LWCURPK1\x00\x00\x00\x00").is_err());
    }

    #[test]
    fn all_8_cursor_packs_load_from_pak_without_error() {
        let pak_path = locate_cursor_pak().expect("locate LiteWallpaper.Cursors.pak");
        let bytes = load_pak_bytes().expect("read LiteWallpaper.Cursors.pak");
        let index = CursorPakIndex::parse(&bytes).expect("parse LWCURPK1");
        let mut reader = std::io::Cursor::new(&bytes);
        let streamed_index =
            CursorPakIndex::parse_reader(&mut reader, bytes.len() as u64).expect("stream index");
        assert_eq!(index.entries, streamed_index.entries);
        assert_eq!(CURSOR_PACKS.len(), 8);
        for &(pack_id, _, _) in CURSOR_PACKS {
            let entries = streamed_index.pack_entries(pack_id);
            assert!(
                entries.len() >= 10,
                "{pack_id} expected >= 10 roles, got {}",
                entries.len()
            );
            assert!(
                entries.iter().any(|e| e.role_id == OCR_NORMAL.0),
                "{pack_id} missing Arrow role"
            );
            let files = extract_pack_files_streaming(&pak_path, pack_id)
                .unwrap_or_else(|e| panic!("{pack_id} extract failed: {e}"));
            let (_, arrow_path) = files
                .iter()
                .find(|(rid, _)| *rid == OCR_NORMAL.0)
                .expect("arrow file");
            let hcur = load_cursor_from_file(arrow_path, 48)
                .unwrap_or_else(|| panic!("{pack_id} Arrow LoadImageW failed"));
            unsafe {
                let _ = DestroyCursor(hcur);
            }
        }
    }

    #[test]
    fn streaming_pack_cache_reuses_stamp_without_rewriting() {
        let pak_path = locate_cursor_pak().expect("locate pak");
        let tmp = std::env::temp_dir().join(format!("litewall_cur_cache_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let first = extract_pack_files_streaming_to(&pak_path, "azure_chrome", &tmp)
            .expect("first streaming extract");
        assert!(!first.is_empty());
        let sample = &first[0].1;
        let mtime1 = std::fs::metadata(sample).unwrap().modified().unwrap();
        std::thread::sleep(Duration::from_millis(25));
        let second = extract_pack_files_streaming_to(&pak_path, "azure_chrome", &tmp)
            .expect("second cached lookup");
        assert_eq!(first.len(), second.len());
        let mtime2 = std::fs::metadata(sample).unwrap().modified().unwrap();
        assert_eq!(mtime1, mtime2, "cache hit must not rewrite extracted cursor file");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn concurrent_streaming_pack_extraction_is_race_free() {
        let pak_path = locate_cursor_pak().expect("locate pak");
        let tmp = std::env::temp_dir().join(format!("litewall_cur_race_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
        let mut handles = Vec::new();
        for _ in 0..4 {
            let pak_path = pak_path.clone();
            let tmp = tmp.clone();
            let barrier = std::sync::Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                extract_pack_files_streaming_to(&pak_path, "azure_chrome", &tmp)
            }));
        }
        let mut expected_len = None;
        for handle in handles {
            let files = handle
                .join()
                .expect("worker thread panicked")
                .expect("concurrent extract failed");
            assert!(!files.is_empty());
            for (_, path) in &files {
                assert!(
                    path.is_file() && std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false),
                    "extracted cursor file missing or empty: {path:?}"
                );
            }
            if let Some(len) = expected_len {
                assert_eq!(files.len(), len);
            } else {
                expected_len = Some(files.len());
            }
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn fx_dib_size_stays_tight_and_shrinks() {
        assert_eq!(compute_fx_dib_size(0, 0, 96, 96), (128, 128));
        assert_eq!(compute_fx_dib_size(128, 128, 96, 96), (128, 128));
        // Wide jump allocates exact tight requested rect rather than hoarding extra padding.
        assert_eq!(compute_fx_dib_size(128, 128, 1200, 800), (1200, 800));
        // Returning to a single ripple shrinks back down from huge DIB.
        assert_eq!(compute_fx_dib_size(1200, 800, 96, 96), (128, 128));
        // Moderate growth stays reused within 2x area.
        assert_eq!(compute_fx_dib_size(200, 200, 220, 220), (220, 220));
    }

    #[test]
    fn release_idle_caches_drops_fx_dib_when_not_animating() {
        let mut ctrl = CursorController::new();
        ctrl.fx_dib = OwnedDib::new(128, 128);
        ctrl.fx_idle_since = Some(Instant::now() - FX_DIB_IDLE_RELEASE);
        ctrl.settings.enabled = true;
        ctrl.tick();
        assert!(ctrl.fx_dib.is_none());
        assert!(ctrl.next_deadline().is_none());

        ctrl.fx_dib = OwnedDib::new(128, 128);
        ctrl.fx_idle_since = Some(Instant::now());
        ctrl.release_idle_caches();
        assert!(ctrl.fx_dib.is_none());
    }

    #[test]
    fn restore_disables_status_enabled_and_note() {
        let mut ctrl = CursorController::new();
        ctrl.settings.enabled = true;
        ctrl.settings.pack = "azure_chrome".into();
        ctrl.applied_roles = 17;
        ctrl.restore();
        let st = ctrl.status_json();
        assert_eq!(st.bool_field("enabled"), Some(false));
        assert_eq!(
            st.get("status_note").and_then(Json::as_str),
            Some("Default Windows cursor")
        );
    }

    #[test]
    fn clear_rect_zeroes_only_dirty_region() {
        let mut dib = OwnedDib::new(64, 48).expect("dib");
        unsafe {
            std::ptr::write_bytes(dib.bits, 0xAA, 64 * 48 * 4);
        }
        dib.clear_rect(16, 12);
        let bytes = dib.bytes();
        for y in 0..12usize {
            for x in 0..(16 * 4) {
                assert_eq!(bytes[y * 64 * 4 + x], 0);
            }
        }
        assert_eq!(bytes[20 * 4], 0xAA);
        assert_eq!(bytes[20 * 64 * 4], 0xAA);
    }

    #[test]
    fn contact_sheet_renders_clean_png() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        if let Ok(dir) = std::env::var("LITEWALL_CURSOR_AUDIT") {
            let p = Path::new(&dir);
            let _ = std::fs::create_dir_all(p);
            let out = p.join("cursor-contact-sheet.png");
            render_cursor_contact_sheet_png(&out).expect("render contact sheet");
            assert!(out.is_file() && std::fs::metadata(&out).unwrap().len() > 20_000);
        } else {
            let out = std::env::temp_dir().join("litewall-cursor-sheet-test.png");
            render_cursor_contact_sheet_png(&out).expect("render contact sheet");
            assert!(out.is_file() && std::fs::metadata(&out).unwrap().len() > 20_000);
            let _ = std::fs::remove_file(&out);
        }
    }

    #[test]
    fn cursor_role_size_and_custom_filename_mapping() {
        assert_eq!(cursor_role_size_px(OCR_NORMAL.0, 40, 75), 40);
        assert_eq!(cursor_role_size_px(OCR_IBEAM.0, 40, 75), 30);
        assert_eq!(cursor_role_size_px(OCR_IBEAM.0, 40, 50), 20);
        assert_eq!(cursor_role_size_px(OCR_IBEAM.0, 24, 50), 16);
        assert_eq!(cursor_role_size_px(OCR_IBEAM.0, 48, 100), 48);

        assert_eq!(map_custom_cursor_filename("Normal Select"), Some(OCR_NORMAL.0));
        assert_eq!(map_custom_cursor_filename("Text_Beam"), Some(OCR_IBEAM.0));
        assert_eq!(map_custom_cursor_filename("Link_Select_hand"), Some(OCR_HAND.0));
        assert_eq!(map_custom_cursor_filename("Busy_wait"), Some(OCR_WAIT.0));
        assert_eq!(map_custom_cursor_filename("Working_in_background"), Some(OCR_APPSTARTING.0));
        assert_eq!(map_custom_cursor_filename("vert_resize"), Some(OCR_SIZENS.0));
        assert_eq!(map_custom_cursor_filename("horiz"), Some(OCR_SIZEWE.0));
        assert_eq!(map_custom_cursor_filename("dgn1"), Some(OCR_SIZENWSE.0));
        assert_eq!(map_custom_cursor_filename("dgn2"), Some(OCR_SIZENESW.0));
        assert_eq!(map_custom_cursor_filename("unknown_art"), None);
    }
}
