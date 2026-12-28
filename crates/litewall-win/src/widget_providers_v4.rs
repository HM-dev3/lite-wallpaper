//! Lazy on-demand data providers & OS action handlers for the 20 v4.0 Desktop Widgets
//! (`#50..=#69`). Every worker stays completely dormant (0% CPU, 0 threads, 0 timers)
//! until an active desktop widget enables it.

use crate::paths;
use crate::shell_icons::shell_open;
use crate::strings::to_wide;
use litewall_core::widgets::{
    parse_fx_rates, parse_github_contribution_levels, parse_lrc_lines,
};
use litewall_core::Json;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use windows::core::{GUID, HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, PROPERTYKEY};
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioClient, IAudioRenderClient, IAudioSessionControl2,
    IAudioSessionEnumerator, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
    MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, DEVICE_STATE_ACTIVE, WAVEFORMATEX,
};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::Foundation::HWND;

const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

// ---------- Persistent Widget State (`#50, #51, #52, #54, #62, #68`) ----------

#[derive(Clone, Debug)]
pub struct WidgetPersistentState {
    pub todo_items: Vec<(bool, String)>,
    pub sticky_text: String,
    pub habit_masks: Vec<(String, u8)>,
    pub habit_last_day: u32,
    pub quote_index: usize,
    pub pomo_remaining_s: u32,
    pub pomo_running: bool,
    pub pomo_is_break: bool,
    pub ambient_rain: u8,
    pub ambient_brown: u8,
    pub ambient_wind: u8,
}

impl Default for WidgetPersistentState {
    fn default() -> Self {
        Self {
            todo_items: vec![
                (false, "Ship v4.0".into()),
                (false, "Test multi-mon".into()),
                (true, "Clean desk".into()),
            ],
            sticky_text: "Notes · Double-click to paste from clipboard".into(),
            habit_masks: vec![
                ("Deep Work".into(), 0b0111011),
                ("Walk".into(), 0b0011101),
                ("Read".into(), 0b0101110),
            ],
            habit_last_day: 0,
            quote_index: 0,
            pomo_remaining_s: 25 * 60,
            pomo_running: false,
            pomo_is_break: false,
            ambient_rain: 0,
            ambient_brown: 0,
            ambient_wind: 0,
        }
    }
}

impl WidgetPersistentState {
    fn file_path() -> Option<PathBuf> {
        paths::data_directory()
            .ok()
            .map(|d| d.join("widget-state.json"))
    }

    pub fn load() -> Self {
        let Some(p) = Self::file_path() else {
            return Self::default();
        };
        let Ok(raw) = std::fs::read_to_string(p) else {
            return Self::default();
        };
        let Ok(v) = Json::parse(&raw) else {
            return Self::default();
        };
        let mut s = Self::default();
        if let Some(arr) = v.get("todos").and_then(Json::as_array) {
            let mut items = Vec::new();
            for it in arr.iter().take(6) {
                if let Some(t) = it.str_field("text") {
                    let done = it.bool_field("done").unwrap_or(false);
                    items.push((done, t.to_string()));
                }
            }
            if !items.is_empty() {
                s.todo_items = items;
            }
        }
        if let Some(note) = v.str_field("sticky") {
            s.sticky_text = note.to_string();
        }
        if let Some(arr) = v.get("habits").and_then(Json::as_array) {
            let mut items = Vec::new();
            for it in arr.iter().take(3) {
                if let Some(name) = it.str_field("name") {
                    let mask = it.num_field("mask").unwrap_or(0.0) as u8;
                    items.push((name.to_string(), mask & 0x7F));
                }
            }
            if !items.is_empty() {
                s.habit_masks = items;
            }
        }
        s.habit_last_day = v.num_field("habit_day").unwrap_or(0.0) as u32;
        s.quote_index = v.num_field("quote_idx").unwrap_or(0.0) as usize;
        s.ambient_rain = (v.num_field("rain").unwrap_or(0.0) as u8).min(100);
        s.ambient_brown = (v.num_field("brown").unwrap_or(0.0) as u8).min(100);
        s.ambient_wind = (v.num_field("wind").unwrap_or(0.0) as u8).min(100);
        s
    }

    pub fn save(&self) {
        let Some(p) = Self::file_path() else {
            return;
        };
        let mut root = Json::object();
        let mut todos = Json::array();
        for (done, text) in self.todo_items.iter().take(6) {
            let mut item = Json::object();
            item.set("done", *done).set("text", text.clone());
            todos.push(item);
        }
        let mut habits = Json::array();
        for (name, mask) in self.habit_masks.iter().take(3) {
            let mut item = Json::object();
            item.set("name", name.clone()).set("mask", f64::from(*mask));
            habits.push(item);
        }
        root.set("todos", todos)
            .set("sticky", self.sticky_text.clone())
            .set("habits", habits)
            .set("habit_day", f64::from(self.habit_last_day))
            .set("quote_idx", self.quote_index as f64)
            .set("rain", f64::from(self.ambient_rain))
            .set("brown", f64::from(self.ambient_brown))
            .set("wind", f64::from(self.ambient_wind));
        let _ = std::fs::write(p, root.dump());
    }

    pub fn sync_todos_from_param(&mut self, param: &str) {
        let labels: Vec<String> = param
            .split('|')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .take(5)
            .map(ToString::to_string)
            .collect();
        if labels.is_empty() {
            return;
        }
        let existing_same = self.todo_items.len() == labels.len()
            && self
                .todo_items
                .iter()
                .zip(&labels)
                .all(|((_, a), b)| a == b);
        if !existing_same {
            self.todo_items = labels.into_iter().map(|t| (false, t)).collect();
            self.save();
        }
    }

    pub fn sync_habits_from_param(&mut self, param: &str) {
        let labels: Vec<String> = param
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .take(3)
            .map(ToString::to_string)
            .collect();
        if labels.is_empty() {
            return;
        }
        let same = self.habit_masks.len() == labels.len()
            && self
                .habit_masks
                .iter()
                .zip(&labels)
                .all(|((a, _), b)| a == b);
        if !same {
            self.habit_masks = labels
                .into_iter()
                .enumerate()
                .map(|(i, n)| (n, if i == 0 { 0b0111011 } else { 0b0011010 }))
                .collect();
            self.save();
        }
    }

    pub fn toggle_habit_today(&mut self, idx: usize, today_key: u32) {
        if self.habit_last_day != 0 && self.habit_last_day != today_key {
            for (_, m) in &mut self.habit_masks {
                *m = (*m << 1) & 0x7F;
            }
        }
        self.habit_last_day = today_key;
        if let Some((_, mask)) = self.habit_masks.get_mut(idx) {
            *mask ^= 1;
            self.save();
        }
    }
}

// ---------- Per-App WASAPI Mixer (`#57`) ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppAudioEntry {
    pub pid: u32,
    pub name: String,
    pub volume_pct: u8,
    pub muted: bool,
}

fn process_name_for_pid(pid: u32) -> String {
    if pid == 0 {
        return "System".into();
    }
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return format!("App {pid}");
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut name = format!("App {pid}");
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                if entry.th32ProcessID == pid {
                    let end = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let raw = String::from_utf16_lossy(&entry.szExeFile[..end]);
                    name = raw.strip_suffix(".exe").unwrap_or(&raw).to_string();
                    break;
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        name
    }
}

pub fn list_audio_sessions(max_apps: usize) -> Vec<AppAudioEntry> {
    let mut out = Vec::new();
    let Ok(enum_obj) =
        (unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) })
    else {
        return out;
    };
    let Ok(device) = (unsafe { enum_obj.GetDefaultAudioEndpoint(eRender, eConsole) }) else {
        return out;
    };
    let Ok(mgr) = (unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) }) else {
        return out;
    };
    let Ok(sess_enum): Result<IAudioSessionEnumerator, _> = (unsafe { mgr.GetSessionEnumerator() })
    else {
        return out;
    };
    let count = unsafe { sess_enum.GetCount() }.unwrap_or(0);
    for i in 0..count {
        let Ok(ctrl) = (unsafe { sess_enum.GetSession(i) }) else {
            continue;
        };
        let Ok(ctrl2): Result<IAudioSessionControl2, _> = windows::core::Interface::cast(&ctrl)
        else {
            continue;
        };
        let pid = unsafe { ctrl2.GetProcessId() }.unwrap_or(0);
        if pid == 0 || out.iter().any(|e: &AppAudioEntry| e.pid == pid) {
            continue;
        }
        let Ok(vol): Result<ISimpleAudioVolume, _> = windows::core::Interface::cast(&ctrl) else {
            continue;
        };
        let scalar = unsafe { vol.GetMasterVolume() }.unwrap_or(1.0);
        let muted = unsafe { vol.GetMute() }.map(|b| b.as_bool()).unwrap_or(false);
        out.push(AppAudioEntry {
            pid,
            name: process_name_for_pid(pid),
            volume_pct: (scalar * 100.0).round().clamp(0.0, 100.0) as u8,
            muted,
        });
        if out.len() >= max_apps {
            break;
        }
    }
    out
}

pub fn set_app_session_volume(pid: u32, pct: u8, toggle_mute: bool) {
    let Ok(enum_obj) =
        (unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) })
    else {
        return;
    };
    let Ok(device) = (unsafe { enum_obj.GetDefaultAudioEndpoint(eRender, eConsole) }) else {
        return;
    };
    let Ok(mgr) = (unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) }) else {
        return;
    };
    let Ok(sess_enum) = (unsafe { mgr.GetSessionEnumerator() }) else {
        return;
    };
    let count = unsafe { sess_enum.GetCount() }.unwrap_or(0);
    for i in 0..count {
        let Ok(ctrl) = (unsafe { sess_enum.GetSession(i) }) else {
            continue;
        };
        let Ok(ctrl2): Result<IAudioSessionControl2, _> = windows::core::Interface::cast(&ctrl)
        else {
            continue;
        };
        if unsafe { ctrl2.GetProcessId() }.unwrap_or(0) == pid {
            if let Ok(vol) = windows::core::Interface::cast::<ISimpleAudioVolume>(&ctrl) {
                unsafe {
                    if toggle_mute {
                        let cur = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                        let _ = vol.SetMute(!cur, std::ptr::null());
                    } else {
                        let _ = vol.SetMasterVolume(f32::from(pct.min(100)) / 100.0, std::ptr::null());
                        if pct > 0 {
                            let _ = vol.SetMute(false, std::ptr::null());
                        }
                    }
                }
            }
            break;
        }
    }
}

// ---------- Audio Output Switcher (`#58`) ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

pub fn list_audio_outputs(max_devices: usize) -> Vec<AudioOutputDevice> {
    let mut out = Vec::new();
    let Ok(enum_obj) =
        (unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) })
    else {
        return out;
    };
    let default_id = unsafe { enum_obj.GetDefaultAudioEndpoint(eRender, eConsole) }
        .ok()
        .and_then(|d| unsafe { d.GetId() }.ok())
        .map(|p| {
            let s = unsafe { p.to_string() }.unwrap_or_default();
            unsafe {
                CoTaskMemFree(Some(p.0 as *const c_void));
            }
            s
        })
        .unwrap_or_default();

    let Ok(coll) = (unsafe { enum_obj.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }) else {
        return out;
    };
    let count = unsafe { coll.GetCount() }.unwrap_or(0);
    for i in 0..count {
        let Ok(dev) = (unsafe { coll.Item(i) }) else {
            continue;
        };
        let Ok(id_pw) = (unsafe { dev.GetId() }) else {
            continue;
        };
        let id = unsafe { id_pw.to_string() }.unwrap_or_default();
        unsafe {
            CoTaskMemFree(Some(id_pw.0 as *const c_void));
        }
        let mut friendly = "Output".to_string();
        if let Ok(store) = unsafe { dev.OpenPropertyStore(STGM_READ) } {
            let store: IPropertyStore = store;
            if let Ok(mut prop) = unsafe { store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) } {
                unsafe {
                    let inner = &prop.Anonymous.Anonymous;
                    if inner.vt == VT_LPWSTR && !inner.Anonymous.pwszVal.is_null() {
                        if let Ok(s) = inner.Anonymous.pwszVal.to_string() {
                            friendly = s.split('(').next().unwrap_or(&s).trim().to_string();
                        }
                    }
                    let _ = PropVariantClear(&mut prop);
                }
            }
        }
        out.push(AudioOutputDevice {
            is_default: id == default_id,
            id,
            name: friendly,
        });
        if out.len() >= max_devices {
            break;
        }
    }
    out
}

pub fn set_default_audio_output(device_id: &str) -> bool {
    let id_w = to_wide(device_id);
    // Use classic CoCreateInstance for desktop win32 IPolicyConfig.
    let mut iface: *mut c_void = std::ptr::null_mut();
    let create_hr = unsafe {
        windows::Win32::System::Com::CoCreateInstance::<_, windows::core::IUnknown>(
            &CLSID_POLICY_CONFIG_CLIENT,
            None,
            CLSCTX_ALL,
        )
    };
    let Ok(unk) = create_hr else {
        return false;
    };
    unsafe {
        let qi_hr = (windows::core::Interface::vtable(&unk).QueryInterface)(
            windows::core::Interface::as_raw(&unk),
            &IID_IPOLICY_CONFIG,
            &mut iface,
        );
        if qi_hr.is_err() || iface.is_null() {
            return false;
        }
        let raw = iface;
        let vtbl = *(raw as *const *const usize);
        // SetDefaultEndpoint(PCWSTR wszDeviceId, ERole eRole) at slot 13.
        type SetDefFn = unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT;
        let set_def: SetDefFn = std::mem::transmute_copy(&*vtbl.add(13));
        let ok = set_def(raw, PCWSTR(id_w.as_ptr()), 0).is_ok()
            && set_def(raw, PCWSTR(id_w.as_ptr()), 1).is_ok()
            && set_def(raw, PCWSTR(id_w.as_ptr()), 2).is_ok();
        type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
        let rel: ReleaseFn = std::mem::transmute_copy(&*vtbl.add(2));
        let _ = rel(raw);
        ok
    }
}

// ---------- Clipboard Vault (`#63`, dynamic user32 — zero extra Cargo dep) ----------

const CF_UNICODETEXT_ID: u32 = 13;
const GMEM_MOVEABLE_FLAG: u32 = 0x0002;

pub const CLIP_MASK: &str = "••••••••";

pub struct ClipboardVault {
    pub clips: VecDeque<String>,
    pub copied_flash_until: Option<Instant>,
    pub masked: bool,
    pub paused: bool,
}

impl Default for ClipboardVault {
    fn default() -> Self {
        Self {
            clips: VecDeque::new(),
            copied_flash_until: None,
            masked: true,
            paused: false,
        }
    }
}

impl ClipboardVault {
    pub fn push_text(&mut self, raw: &str) {
        let clean: String = raw
            .replace(['\r', '\n', '\t'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if clean.is_empty() {
            return;
        }
        let clipped: String = clean.chars().take(120).collect();
        self.clips.retain(|c| c != &clipped);
        self.clips.push_front(clipped);
        while self.clips.len() > 6 {
            self.clips.pop_back();
        }
    }

    pub fn capture_from_os(&mut self) {
        if self.paused {
            return;
        }
        if let Some(txt) = read_clipboard_unicode() {
            self.push_text(&txt);
        }
    }

    pub fn toggle_mask(&mut self) {
        self.masked = !self.masked;
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
    }

    pub fn clear_and_mask(&mut self) {
        self.clips.clear();
        self.copied_flash_until = None;
        self.masked = true;
    }

    pub fn copy_back(&mut self, idx: usize) -> bool {
        if let Some(s) = self.clips.get(idx).cloned() {
            if write_clipboard_unicode(&s) {
                self.copied_flash_until = Some(Instant::now() + Duration::from_millis(900));
                return true;
            }
        }
        false
    }
}

fn user32_proc(name: &std::ffi::CStr) -> Option<usize> {
    let mod_w = to_wide("user32.dll");
    let hmod = unsafe { GetModuleHandleW(PCWSTR(mod_w.as_ptr())) }.ok()?;
    let p = unsafe { GetProcAddress(hmod, PCSTR(name.as_ptr().cast())) }?;
    Some(p as usize)
}

pub fn register_clipboard_listener(hwnd: HWND) -> bool {
    type FnType = unsafe extern "system" fn(HWND) -> i32;
    let Some(p) = user32_proc(c"AddClipboardFormatListener") else {
        return false;
    };
    let f: FnType = unsafe { std::mem::transmute::<usize, FnType>(p) };
    unsafe { f(hwnd) != 0 }
}

pub fn read_clipboard_unicode() -> Option<String> {
    type OpenFn = unsafe extern "system" fn(HWND) -> i32;
    type CloseFn = unsafe extern "system" fn() -> i32;
    type GetDataFn = unsafe extern "system" fn(u32) -> *mut c_void;
    type LockFn = unsafe extern "system" fn(*mut c_void) -> *const u16;
    type UnlockFn = unsafe extern "system" fn(*mut c_void) -> i32;

    let open: OpenFn = unsafe { std::mem::transmute(user32_proc(c"OpenClipboard")?) };
    let close: CloseFn = unsafe { std::mem::transmute(user32_proc(c"CloseClipboard")?) };
    let get: GetDataFn = unsafe { std::mem::transmute(user32_proc(c"GetClipboardData")?) };
    let k32_w = to_wide("kernel32.dll");
    let k32 = unsafe { GetModuleHandleW(PCWSTR(k32_w.as_ptr())) }.ok()?;
    let lock: LockFn = unsafe {
        std::mem::transmute(GetProcAddress(k32, PCSTR(c"GlobalLock".as_ptr().cast()))? as usize)
    };
    let unlock: UnlockFn = unsafe {
        std::mem::transmute(GetProcAddress(k32, PCSTR(c"GlobalUnlock".as_ptr().cast()))? as usize)
    };

    unsafe {
        if open(HWND::default()) == 0 {
            return None;
        }
        let h = get(CF_UNICODETEXT_ID);
        let out = if !h.is_null() {
            let ptr = lock(h);
            let res = if !ptr.is_null() {
                let mut len = 0usize;
                while len < 512 && *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                Some(String::from_utf16_lossy(slice))
            } else {
                None
            };
            let _ = unlock(h);
            res
        } else {
            None
        };
        let _ = close();
        out
    }
}

pub fn write_clipboard_unicode(text: &str) -> bool {
    type OpenFn = unsafe extern "system" fn(HWND) -> i32;
    type CloseFn = unsafe extern "system" fn() -> i32;
    type EmptyFn = unsafe extern "system" fn() -> i32;
    type SetDataFn = unsafe extern "system" fn(u32, *mut c_void) -> *mut c_void;
    type AllocFn = unsafe extern "system" fn(u32, usize) -> *mut c_void;
    type LockFn = unsafe extern "system" fn(*mut c_void) -> *mut u16;
    type UnlockFn = unsafe extern "system" fn(*mut c_void) -> i32;

    let (Some(op), Some(cl), Some(em), Some(sd)) = (
        user32_proc(c"OpenClipboard"),
        user32_proc(c"CloseClipboard"),
        user32_proc(c"EmptyClipboard"),
        user32_proc(c"SetClipboardData"),
    ) else {
        return false;
    };
    let k32_w = to_wide("kernel32.dll");
    let Ok(k32) = (unsafe { GetModuleHandleW(PCWSTR(k32_w.as_ptr())) }) else {
        return false;
    };
    let (Some(ga), Some(gl), Some(gu)) = (
        unsafe { GetProcAddress(k32, PCSTR(c"GlobalAlloc".as_ptr().cast())) },
        unsafe { GetProcAddress(k32, PCSTR(c"GlobalLock".as_ptr().cast())) },
        unsafe { GetProcAddress(k32, PCSTR(c"GlobalUnlock".as_ptr().cast())) },
    ) else {
        return false;
    };
    let open: OpenFn = unsafe { std::mem::transmute(op) };
    let close: CloseFn = unsafe { std::mem::transmute(cl) };
    let empty: EmptyFn = unsafe { std::mem::transmute(em) };
    let set: SetDataFn = unsafe { std::mem::transmute(sd) };
    let alloc: AllocFn = unsafe { std::mem::transmute(ga as usize) };
    let lock: LockFn = unsafe { std::mem::transmute(gl as usize) };
    let unlock: UnlockFn = unsafe { std::mem::transmute(gu as usize) };

    let wide = to_wide(text);
    let bytes = wide.len() * 2;
    unsafe {
        if open(HWND::default()) == 0 {
            return false;
        }
        let _ = empty();
        let mem = alloc(GMEM_MOVEABLE_FLAG, bytes);
        if mem.is_null() {
            let _ = close();
            return false;
        }
        let dst = lock(mem);
        if !dst.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            let _ = unlock(mem);
        }
        let ok = !set(CF_UNICODETEXT_ID, mem).is_null();
        let _ = close();
        ok
    }
}

// ---------- Top Processes Monitor (`#64`) ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessEntry {
    pub pid: u32,
    pub name: String,
    pub cpu_pct: f32,
    pub ram_mb: u32,
}

#[derive(Default)]
pub struct ProcessMonitor {
    prev_times: HashMap<u32, u64>,
    last_sample: Option<Instant>,
    pub entries: Vec<ProcessEntry>,
}

impl ProcessMonitor {
    pub fn sample(&mut self, sort_by_ram: bool) -> &[ProcessEntry] {
        let now = Instant::now();
        let dt_ms = self
            .last_sample
            .map(|t| now.saturating_duration_since(t).as_millis() as f64)
            .unwrap_or(0.0);
        if self.last_sample.is_some() && dt_ms < 1800.0 {
            return &self.entries;
        }
        self.last_sample = Some(now);
        let cores = std::thread::available_parallelism()
            .map(|n| n.get() as f64)
            .unwrap_or(4.0);
        let mut next_times = HashMap::new();
        let mut rows = Vec::new();
        unsafe {
            if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
                let mut pe = PROCESSENTRY32W {
                    dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                    ..Default::default()
                };
                if Process32FirstW(snap, &mut pe).is_ok() {
                    loop {
                        let pid = pe.th32ProcessID;
                        if pid > 4 {
                            if let Ok(hp) =
                                OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
                            {
                                let mut pmc = PROCESS_MEMORY_COUNTERS {
                                    cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                                    ..Default::default()
                                };
                                let ram_mb = if GetProcessMemoryInfo(hp, &mut pmc, pmc.cb).is_ok() {
                                    (pmc.WorkingSetSize / (1024 * 1024)) as u32
                                } else {
                                    0
                                };
                                let (mut cr, mut ex, mut kt, mut ut) = Default::default();
                                let mut cpu_pct = 0.0f32;
                                if GetProcessTimes(hp, &mut cr, &mut ex, &mut kt, &mut ut).is_ok() {
                                    let tot = ((u64::from(kt.dwHighDateTime) << 32)
                                        | u64::from(kt.dwLowDateTime))
                                        + ((u64::from(ut.dwHighDateTime) << 32)
                                            | u64::from(ut.dwLowDateTime));
                                    if let Some(prev) = self.prev_times.get(&pid) {
                                        if dt_ms > 200.0 && tot >= *prev {
                                            let delta_ms = (tot - prev) as f64 / 10_000.0;
                                            cpu_pct =
                                                ((delta_ms / (dt_ms * cores)) * 100.0)
                                                    .clamp(0.0, 100.0) as f32;
                                        }
                                    }
                                    next_times.insert(pid, tot);
                                }
                                let _ = CloseHandle(hp);
                                let end = pe
                                    .szExeFile
                                    .iter()
                                    .position(|&c| c == 0)
                                    .unwrap_or(pe.szExeFile.len());
                                let raw = String::from_utf16_lossy(&pe.szExeFile[..end]);
                                let name = raw.strip_suffix(".exe").unwrap_or(&raw).to_string();
                                rows.push(ProcessEntry {
                                    pid,
                                    name,
                                    cpu_pct,
                                    ram_mb,
                                });
                            }
                        }
                        if Process32NextW(snap, &mut pe).is_err() {
                            break;
                        }
                    }
                }
                let _ = CloseHandle(snap);
            }
        }
        self.prev_times = next_times;
        if sort_by_ram {
            rows.sort_by_key(|a| std::cmp::Reverse(a.ram_mb));
        } else {
            rows.sort_by(|a, b| {
                b.cpu_pct
                    .total_cmp(&a.cpu_pct)
                    .then_with(|| b.ram_mb.cmp(&a.ram_mb))
            });
        }
        rows.truncate(4);
        self.entries = rows;
        &self.entries
    }
}

// ---------- Per-Core CPU Grid via Dynamic ntdll.dll (`#66`) ----------

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SysProcPerfInfo {
    idle_time: i64,
    kernel_time: i64,
    user_time: i64,
    dpc_time: i64,
    interrupt_time: i64,
    interrupt_count: u32,
}

#[derive(Default)]
pub struct CpuCoreGridProvider {
    prev: Vec<SysProcPerfInfo>,
    last_sample: Option<Instant>,
    pub cores_pct: Vec<f32>,
}

impl CpuCoreGridProvider {
    pub fn sample(&mut self) -> &[f32] {
        if self
            .last_sample
            .is_some_and(|t| t.elapsed() < Duration::from_millis(900))
        {
            return &self.cores_pct;
        }
        self.last_sample = Some(Instant::now());
        type NtQueryFn = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;
        static NT_QUERY: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
        let Some(fn_addr) = *NT_QUERY.get_or_init(|| {
            let nt_w = to_wide("ntdll.dll");
            let ntdll = unsafe { GetModuleHandleW(PCWSTR(nt_w.as_ptr())) }.ok()?;
            let proc = unsafe {
                GetProcAddress(ntdll, PCSTR(c"NtQuerySystemInformation".as_ptr().cast()))
            }?;
            Some(proc as usize)
        }) else {
            return &self.cores_pct;
        };
        let nt_query: NtQueryFn = unsafe { std::mem::transmute::<usize, NtQueryFn>(fn_addr) };
        let max_cores = std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 64))
            .unwrap_or(8);
        let mut buf = vec![SysProcPerfInfo::default(); max_cores];
        let mut ret_len = 0u32;
        let byte_len = (buf.len() * std::mem::size_of::<SysProcPerfInfo>()) as u32;
        // SystemProcessorPerformanceInformation = 8
        let status = unsafe { nt_query(8, buf.as_mut_ptr() as *mut c_void, byte_len, &mut ret_len) };
        if status != 0 || ret_len == 0 {
            return &self.cores_pct;
        }
        let n = (ret_len as usize / std::mem::size_of::<SysProcPerfInfo>()).min(buf.len());
        buf.truncate(n);
        if self.prev.len() == n {
            self.cores_pct.clear();
            for i in 0..n.min(32) {
                let di = (buf[i].idle_time - self.prev[i].idle_time).max(0) as f64;
                let dk = (buf[i].kernel_time - self.prev[i].kernel_time).max(0) as f64;
                let du = (buf[i].user_time - self.prev[i].user_time).max(0) as f64;
                let total = (dk + du).max(1.0);
                let busy = ((total - di).max(0.0) / total * 100.0).clamp(0.0, 100.0) as f32;
                self.cores_pct.push(busy);
            }
        }
        self.prev = buf;
        &self.cores_pct
    }
}

// ---------- Folder Quick Drawer (`#67`) ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderItem {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

pub fn resolve_drawer_folder(param: &str) -> PathBuf {
    let p = param.trim();
    if p.eq_ignore_ascii_case("desktop") {
        if let Some(u) = std::env::var_os("USERPROFILE") {
            return PathBuf::from(u).join("Desktop");
        }
    } else if p.eq_ignore_ascii_case("documents") {
        if let Some(u) = std::env::var_os("USERPROFILE") {
            return PathBuf::from(u).join("Documents");
        }
    } else if !p.is_empty() && !p.eq_ignore_ascii_case("downloads") {
        let candidate = PathBuf::from(p);
        if candidate.is_dir() {
            return candidate;
        }
    }
    std::env::var_os("USERPROFILE")
        .map(|u| PathBuf::from(u).join("Downloads"))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn scan_drawer_folder(param: &str, max_items: usize) -> (PathBuf, Vec<FolderItem>) {
    let dir = resolve_drawer_folder(param);
    let mut entries = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for item in rd.flatten() {
            let path = item.path();
            let name = item.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let meta = item.metadata().ok();
            let mtime = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .unwrap_or(UNIX_EPOCH);
            let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
            entries.push((mtime, FolderItem { name, path, is_dir }));
        }
    }
    entries.sort_by_key(|a| std::cmp::Reverse(a.0));
    entries.truncate(max_items.clamp(1, 6));
    (dir, entries.into_iter().map(|(_, x)| x).collect())
}

pub fn open_drawer_path(path: &Path, owner: HWND) {
    let _ = shell_open(owner, "open", &path.to_string_lossy(), "");
}

// ---------- Procedural Ambient Soundscape Synth (`#68`) ----------

struct AmbientShared {
    rain: u8,
    brown: u8,
    wind: u8,
    stop: bool,
}

pub struct AmbientSynthWorker {
    shared: Arc<(Mutex<AmbientShared>, Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Default for AmbientSynthWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl AmbientSynthWorker {
    pub fn new() -> Self {
        Self {
            shared: Arc::new((
                Mutex::new(AmbientShared {
                    rain: 0,
                    brown: 0,
                    wind: 0,
                    stop: false,
                }),
                Condvar::new(),
            )),
            thread: None,
        }
    }

    pub fn set_levels(&mut self, active: bool, rain: u8, brown: u8, wind: u8) {
        let want = active && (rain > 0 || brown > 0 || wind > 0);
        {
            let mut g = self.shared.0.lock().unwrap();
            g.rain = if want { rain.min(100) } else { 0 };
            g.brown = if want { brown.min(100) } else { 0 };
            g.wind = if want { wind.min(100) } else { 0 };
            g.stop = !want;
            self.shared.1.notify_one();
        }
        if want && self.thread.is_none() {
            let sh = self.shared.clone();
            self.thread = std::thread::Builder::new()
                .name("litewall-ambient".into())
                .spawn(move || ambient_audio_loop(sh))
                .ok();
        } else if !want {
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for AmbientSynthWorker {
    fn drop(&mut self) {
        self.set_levels(false, 0, 0, 0);
    }
}

fn ambient_audio_loop(shared: Arc<(Mutex<AmbientShared>, Condvar)>) {
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let Ok(enum_obj) =
        (unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) })
    else {
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
        return;
    };
    let Ok(dev) = (unsafe { enum_obj.GetDefaultAudioEndpoint(eRender, eConsole) }) else {
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
        return;
    };
    let Ok(client) = (unsafe { dev.Activate::<IAudioClient>(CLSCTX_ALL, None) }) else {
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
        return;
    };
    let Ok(fmt_ptr) = (unsafe { client.GetMixFormat() }) else {
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
        return;
    };
    let fmt: WAVEFORMATEX = unsafe { *fmt_ptr };
    let sr = fmt.nSamplesPerSec.max(44100) as f32;
    let ch = fmt.nChannels.max(1) as usize;
    let is_float = fmt.wBitsPerSample == 32;
    let init_ok = unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            0,
            2_000_000, // 200ms buffer
            0,
            fmt_ptr,
            None,
        )
    }
    .is_ok();
    unsafe { CoTaskMemFree(Some(fmt_ptr as *const c_void)) };
    if !init_ok {
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
        return;
    }
    let buf_frames = unsafe { client.GetBufferSize() }.unwrap_or(0);
    let Ok(render) = (unsafe { client.GetService::<IAudioRenderClient>() }) else {
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
        return;
    };
    if unsafe { client.Start() }.is_err() {
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
        return;
    }

    let mut rng_state = 0x1234_5678_9ABC_DEF0u64;
    let mut next_white = || -> f32 {
        rng_state = rng_state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let bits = (rng_state >> 33) as u32;
        (bits as f32 / (u32::MAX as f32 / 2.0)) * 2.0 - 1.0
    };
    let mut brown_acc = 0.0f32;
    let mut wind_acc = 0.0f32;
    let mut phase = 0.0f32;
    let mut rain_lp = 0.0f32;

    loop {
        let (rain, brown, wind, stop) = {
            let g = shared.0.lock().unwrap();
            (g.rain, g.brown, g.wind, g.stop)
        };
        if stop || (rain == 0 && brown == 0 && wind == 0) {
            break;
        }
        let pad = unsafe { client.GetCurrentPadding() }.unwrap_or(buf_frames);
        let avail = buf_frames.saturating_sub(pad);
        if avail > 0 {
            if let Ok(data) = unsafe { render.GetBuffer(avail) } {
                let g_rain = (f32::from(rain) / 100.0) * 0.20;
                let g_brown = (f32::from(brown) / 100.0) * 0.32;
                let g_wind = (f32::from(wind) / 100.0) * 0.24;
                for frame in 0..avail as usize {
                    let w = next_white();
                    rain_lp = rain_lp * 0.58 + w * 0.42;
                    let rain_s = (w - rain_lp) * g_rain;
                    brown_acc = (brown_acc + 0.02 * w).clamp(-1.0, 1.0);
                    let brown_s = brown_acc * g_brown;
                    phase = (phase + 0.08 / sr) % 1.0;
                    let lfo = 0.5 + 0.5 * (phase * std::f32::consts::TAU).sin();
                    wind_acc = wind_acc * 0.94 + w * 0.06;
                    let wind_s = wind_acc * g_wind * (0.45 + 0.55 * lfo);
                    let sample = (rain_s + brown_s + wind_s).clamp(-0.9, 0.9);
                    if is_float {
                        let ptr = data as *mut f32;
                        for c in 0..ch {
                            unsafe { *ptr.add(frame * ch + c) = sample };
                        }
                    } else {
                        let ptr = data as *mut i16;
                        let s16 = (sample * 32000.0) as i16;
                        for c in 0..ch {
                            unsafe { *ptr.add(frame * ch + c) = s16 };
                        }
                    }
                }
                unsafe {
                    let _ = render.ReleaseBuffer(avail, 0);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(45));
    }
    unsafe {
        let _ = client.Stop();
        if hr.is_ok() {
            CoUninitialize();
        }
    }
}

// ---------- Extended Lazy WinHTTP Worker (`#56 Lyrics`, `#65 GitHub`, `#69 FX`) ----------

#[derive(Default)]
struct ExtNetShared {
    need_lyrics: bool,
    lyrics_track: String,
    lyrics_artist: String,
    lyrics_lines: Vec<(f32, String)>,
    lyrics_fetched_key: String,
    need_github: bool,
    github_user: String,
    github_cells: Vec<u8>,
    github_fetched_at: Option<Instant>,
    github_fetched_user: String,
    force_github: bool,
    need_fx: bool,
    fx_base: String,
    fx_pairs: Vec<String>,
    fx_rates: Vec<(String, f64)>,
    fx_fetched_at: Option<Instant>,
    fx_fetched_key: String,
    force_fx: bool,
    stop: bool,
}

pub struct ExtendedNetWorker {
    shared: Arc<(Mutex<ExtNetShared>, Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Default for ExtendedNetWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtendedNetWorker {
    pub fn new() -> Self {
        Self {
            shared: Arc::new((Mutex::new(ExtNetShared::default()), Condvar::new())),
            thread: None,
        }
    }

    pub fn configure(
        &mut self,
        lyrics_track: Option<(&str, &str)>,
        github_user: Option<&str>,
        fx_param: Option<&str>,
    ) {
        let any = lyrics_track.is_some() || github_user.is_some() || fx_param.is_some();
        {
            let mut g = self.shared.0.lock().unwrap();
            let mut changed = false;
            if let Some((t, a)) = lyrics_track {
                g.need_lyrics = true;
                if g.lyrics_track != t || g.lyrics_artist != a {
                    g.lyrics_track = t.to_string();
                    g.lyrics_artist = a.to_string();
                    changed = true;
                }
            } else {
                g.need_lyrics = false;
            }
            if let Some(u) = github_user {
                g.need_github = true;
                let u_clean = u.trim();
                if !u_clean.is_empty() && g.github_user != u_clean {
                    g.github_user = u_clean.to_string();
                    changed = true;
                }
            } else {
                g.need_github = false;
            }
            if let Some(p) = fx_param {
                g.need_fx = true;
                let (base, syms) = parse_fx_param(p);
                if g.fx_base != base || g.fx_pairs != syms {
                    g.fx_base = base;
                    g.fx_pairs = syms;
                    changed = true;
                }
            } else {
                g.need_fx = false;
            }
            g.stop = false;
            if changed {
                self.shared.1.notify_one();
            }
        }
        if any && self.thread.is_none() {
            let sh = self.shared.clone();
            self.thread = std::thread::Builder::new()
                .name("litewall-ext-net".into())
                .spawn(move || ext_net_loop(sh))
                .ok();
        }
    }

    pub fn force_refresh_github(&self) {
        let mut g = self.shared.0.lock().unwrap();
        g.force_github = true;
        self.shared.1.notify_one();
    }

    pub fn force_refresh_fx(&self) {
        let mut g = self.shared.0.lock().unwrap();
        g.force_fx = true;
        self.shared.1.notify_one();
    }

    pub fn lyrics_lines(&self) -> Vec<(f32, String)> {
        self.shared.0.lock().unwrap().lyrics_lines.clone()
    }

    pub fn github_cells(&self) -> Vec<u8> {
        self.shared.0.lock().unwrap().github_cells.clone()
    }

    pub fn fx_rates(&self) -> Vec<(String, f64)> {
        self.shared.0.lock().unwrap().fx_rates.clone()
    }
}

impl Drop for ExtendedNetWorker {
    fn drop(&mut self) {
        {
            let mut g = self.shared.0.lock().unwrap();
            g.stop = true;
            self.shared.1.notify_one();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn parse_fx_param(param: &str) -> (String, Vec<String>) {
    let (base_raw, list_raw) = param.split_once(':').unwrap_or(("USD", "EUR,GBP,JPY,BTC"));
    let base = base_raw.trim().to_ascii_uppercase();
    let pairs: Vec<String> = list_raw
        .split(',')
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .take(4)
        .collect();
    (
        if base.is_empty() { "USD".into() } else { base },
        if pairs.is_empty() {
            vec!["EUR".into(), "GBP".into(), "JPY".into(), "BTC".into()]
        } else {
            pairs
        },
    )
}

fn url_encode_simple(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn https_get_text(host: &str, path: &str, max_bytes: usize) -> Option<String> {
    let agent = to_wide("LiteWallpaper/4.0");
    let host_w = to_wide(host);
    let path_w = to_wide(path);
    let get_w = to_wide("GET");
    unsafe {
        let session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(session, 4000, 4000, 5000, 5000);
        let conn = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), 443, 0);
        if conn.is_null() {
            let _ = WinHttpCloseHandle(session);
            return None;
        }
        let req = WinHttpOpenRequest(
            conn,
            PCWSTR(get_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            return None;
        }
        let ok = WinHttpSendRequest(req, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok();
        let mut body = Vec::new();
        if ok {
            let mut status = 0u32;
            let mut slen = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut c_void),
                &mut slen,
                std::ptr::null_mut(),
            );
            if status == 200 {
                let mut chunk = [0u8; 4096];
                while body.len() < max_bytes {
                    let mut read = 0u32;
                    if WinHttpReadData(
                        req,
                        chunk.as_mut_ptr() as *mut c_void,
                        chunk.len() as u32,
                        &mut read,
                    )
                    .is_err()
                        || read == 0
                    {
                        break;
                    }
                    body.extend_from_slice(&chunk[..read as usize]);
                }
            }
        }
        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(conn);
        let _ = WinHttpCloseHandle(session);
        if body.is_empty() {
            None
        } else {
            Some(String::from_utf8_lossy(&body).to_string())
        }
    }
}

fn ext_net_loop(shared: Arc<(Mutex<ExtNetShared>, Condvar)>) {
    loop {
        let (lyrics_job, gh_job, fx_job, stop) = {
            let mut g = shared.0.lock().unwrap();
            if g.stop {
                break;
            }
            let l_key = format!("{}|{}", g.lyrics_artist, g.lyrics_track);
            let lyrics_job = if g.need_lyrics
                && !g.lyrics_track.is_empty()
                && g.lyrics_fetched_key != l_key
            {
                Some((g.lyrics_artist.clone(), g.lyrics_track.clone(), l_key))
            } else {
                None
            };
            let gh_stale = g.force_github
                || g.github_fetched_user != g.github_user
                || g.github_fetched_at
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(1800));
            let gh_job = if g.need_github && !g.github_user.is_empty() && gh_stale {
                g.force_github = false;
                Some(g.github_user.clone())
            } else {
                None
            };
            let fx_key = format!("{}:{}", g.fx_base, g.fx_pairs.join(","));
            let fx_stale = g.force_fx
                || g.fx_fetched_key != fx_key
                || g.fx_fetched_at
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(900));
            let fx_job = if g.need_fx && fx_stale {
                g.force_fx = false;
                Some((g.fx_base.clone(), g.fx_pairs.clone(), fx_key))
            } else {
                None
            };
            if lyrics_job.is_none() && gh_job.is_none() && fx_job.is_none() {
                let _ = shared.1.wait_timeout(g, Duration::from_secs(15));
                continue;
            }
            (lyrics_job, gh_job, fx_job, g.stop)
        };
        if stop {
            break;
        }
        if let Some((artist, track, key)) = lyrics_job {
            let path = format!(
                "/api/get?artist_name={}&track_name={}",
                url_encode_simple(&artist),
                url_encode_simple(&track)
            );
            let lines = https_get_text("lrclib.net", &path, 128 * 1024)
                .and_then(|raw| Json::parse(&raw).ok())
                .and_then(|v| v.str_field("syncedLyrics").map(parse_lrc_lines))
                .unwrap_or_default();
            let mut g = shared.0.lock().unwrap();
            g.lyrics_lines = lines;
            g.lyrics_fetched_key = key;
        }
        if let Some(user) = gh_job {
            let path = format!("/users/{}/contributions", url_encode_simple(&user));
            let cells = https_get_text("github.com", &path, 256 * 1024)
                .map(|html| parse_github_contribution_levels(&html))
                .unwrap_or_default();
            let mut g = shared.0.lock().unwrap();
            if !cells.is_empty() {
                g.github_cells = cells;
            }
            g.github_fetched_user = user;
            g.github_fetched_at = Some(Instant::now());
        }
        if let Some((base, pairs, key)) = fx_job {
            let path = format!("/v6/latest/{}", url_encode_simple(&base));
            let pair_refs: Vec<&str> = pairs.iter().map(String::as_str).collect();
            let mut rates = https_get_text("open.er-api.com", &path, 128 * 1024)
                .map(|body| parse_fx_rates(&body, &pair_refs))
                .unwrap_or_default();
            if pairs.iter().any(|p| p == "BTC") && !rates.iter().any(|(s, _)| s == "BTC") {
                if let Some(raw) = https_get_text(
                    "api.coinbase.com",
                    "/v2/exchange-rates?currency=BTC",
                    64 * 1024,
                ) {
                    if let Some((_, val)) =
                        parse_fx_rates(&raw, &[base.as_str()]).into_iter().next()
                    {
                        rates.push(("BTC".into(), val));
                    }
                }
            }
            let mut g = shared.0.lock().unwrap();
            if !rates.is_empty() {
                g.fx_rates = rates;
            }
            g.fx_fetched_key = key;
            g.fx_fetched_at = Some(Instant::now());
        }
    }
}

pub fn today_day_key(year: i32, month: u32, day: u32) -> u32 {
    (year.max(0) as u32) * 10000 + month * 100 + day
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_vault_masked_by_default_pauses_and_clears_on_lock() {
        let mut vault = ClipboardVault::default();
        assert!(vault.masked);
        assert!(!vault.paused);
        vault.push_text("  secret otp 123456 \n ");
        assert_eq!(vault.clips.len(), 1);
        assert_eq!(vault.clips[0], "secret otp 123456");
        vault.toggle_mask();
        assert!(!vault.masked);
        vault.toggle_pause();
        assert!(vault.paused);
        vault.capture_from_os();
        assert_eq!(vault.clips.len(), 1);
        vault.clear_and_mask();
        assert!(vault.clips.is_empty());
        assert!(vault.masked);
    }
}
