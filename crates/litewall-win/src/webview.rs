//! Pure-Rust, zero-extra-DLL dynamic Edge WebView2 COM host for Browser / URL wallpapers.
//!
//! Discovers the installed Microsoft Edge WebView2 Runtime (or Edge Stable fallback)
//! and dynamically loads `EmbeddedBrowserWebView.dll` via `LoadLibraryW` +
//! `GetProcAddress("CreateWebViewEnvironmentWithOptionsInternal")`. Never links or
//! ships `WebView2Loader.dll`.
//!
//! For YouTube & local HTML wallpapers, maps an HTTPS virtual origin via
//! `ICoreWebView2_3::SetVirtualHostNameToFolderMapping` (eliminating Error 153 null-origin
//! failures and CORS blocks) and injects a document-created fullscreen cover script via
//! `ICoreWebView2::AddScriptToExecuteOnDocumentCreated` so restricted embeds fall back
//! cleanly to borderless chromeless `youtube.com/watch`.

use crate::paths;
use crate::strings::to_wide;
use litewall_core::web_wallpaper::{
    generic_web_injector_js, youtube_host_page_html_with_poster, youtube_watch_injector_js,
    WebWallpaperSource,
};
use litewall_core::{Error, Result};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::{BOOL, GUID, HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::{E_NOINTERFACE, HMODULE, HWND, RECT, S_OK};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
};

const WEBVIEW2_CLIENT_ID: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
const EDGE_STABLE_CLIENT_ID: &str = "{56EB18F8-B008-4CBD-B6D2-8C97FE7E9062}";
const WEBVIEW2_DOWNLOAD_URL: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_C000_000000000046);
const IID_ENV_COMPLETED: GUID = GUID::from_u128(0x4E8A3389_C9D8_4BD2_B6B5_124FEE6CC14D);
const IID_CTRL_COMPLETED: GUID = GUID::from_u128(0x6C4819F3_C9B7_4260_8127_C9F5BDE7F68C);
const IID_ICOREWEBVIEW2_3: GUID = GUID::from_u128(0xA0D6DF20_3B92_416D_AA0C_437A9C727857);
const IID_ICOREWEBVIEW2_8: GUID = GUID::from_u128(0xE9632730_6E1E_43AB_B7B8_7B2C9E62E094);
const IID_ICOREWEBVIEW2_CTRL2: GUID = GUID::from_u128(0xC979903E_D4CA_4228_92EB_47EE3FA96EAB);

const VIRTUAL_HOST_YT: &str = "litewall.local";
const VIRTUAL_HOST_FILE: &str = "litewall-file.local";
const COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW: i32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct CoreWebView2Color {
    a: u8,
    r: u8,
    g: u8,
    b: u8,
}

type CreateEnvInternalFn = unsafe extern "system" fn(
    check_running_browser: i32,
    runtime_type: i32,
    user_data_folder: PCWSTR,
    env_options: *mut c_void,
    handler: *mut c_void,
) -> HRESULT;

fn reg_read_string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let sub_w = to_wide(subkey);
    let val_w = to_wide(value);
    let mut buf = [0u16; 260];
    let mut size = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(sub_w.as_ptr()),
            PCWSTR(val_w.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    if status.0 != 0 || size < 2 {
        return None;
    }
    let len = (size as usize / 2).min(buf.len());
    let end = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn webview_dll_under(app_root: &Path, pv: &str, arch_dir: &str) -> Option<PathBuf> {
    let candidate = app_root
        .join(pv)
        .join("EBWebView")
        .join(arch_dir)
        .join("EmbeddedBrowserWebView.dll");
    candidate.is_file().then_some(candidate)
}

/// Discovers the installed Edge WebView2 `EmbeddedBrowserWebView.dll` without bundling
/// any loader DLL. Checks HKLM WOW6432Node, HKLM native, HKCU (including `location`),
/// Edge Stable client key, then directory scan fallback.
pub fn detect_webview2_runtime_dll() -> Option<PathBuf> {
    #[cfg(target_arch = "x86_64")]
    let arch_dir = "x64";
    #[cfg(target_arch = "aarch64")]
    let arch_dir = "arm64";
    #[cfg(target_arch = "x86")]
    let arch_dir = "x86";

    let pf86 = std::env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"));
    let pf = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);

    let keys: Vec<(HKEY, String, Vec<PathBuf>)> = vec![
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT_ID}"),
            vec![
                pf86.join("Microsoft").join("EdgeWebView").join("Application"),
                pf.join("Microsoft").join("EdgeWebView").join("Application"),
            ],
        ),
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT_ID}"),
            vec![
                pf.join("Microsoft").join("EdgeWebView").join("Application"),
                pf86.join("Microsoft").join("EdgeWebView").join("Application"),
            ],
        ),
        (
            HKEY_CURRENT_USER,
            format!(r"Software\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT_ID}"),
            local
                .iter()
                .map(|l| l.join("Microsoft").join("EdgeWebView").join("Application"))
                .collect(),
        ),
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{EDGE_STABLE_CLIENT_ID}"),
            vec![
                pf86.join("Microsoft").join("EdgeWebView").join("Application"),
                pf86.join("Microsoft").join("Edge").join("Application"),
                pf.join("Microsoft").join("Edge").join("Application"),
            ],
        ),
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{EDGE_STABLE_CLIENT_ID}"),
            vec![
                pf.join("Microsoft").join("EdgeWebView").join("Application"),
                pf.join("Microsoft").join("Edge").join("Application"),
            ],
        ),
    ];

    for (root, key, roots) in keys {
        if let Some(pv) = reg_read_string(root, &key, "pv") {
            if pv != "0.0.0.0" {
                if let Some(loc) = reg_read_string(root, &key, "location") {
                    if let Some(dll) = webview_dll_under(Path::new(&loc), &pv, arch_dir) {
                        return Some(dll);
                    }
                }
                for app_root in roots {
                    if let Some(dll) = webview_dll_under(&app_root, &pv, arch_dir) {
                        return Some(dll);
                    }
                }
            }
        }
    }

    // Fallback: scan EdgeWebView Application and Edge Stable directories.
    for app_dir in [
        pf86.join("Microsoft").join("EdgeWebView").join("Application"),
        pf.join("Microsoft").join("EdgeWebView").join("Application"),
        pf86.join("Microsoft").join("Edge").join("Application"),
        pf.join("Microsoft").join("Edge").join("Application"),
    ] {
        if let Ok(entries) = std::fs::read_dir(&app_dir) {
            let mut vers: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|x| x.path()))
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.bytes().next().is_some_and(|b| b.is_ascii_digit()))
                })
                .collect();
            vers.sort();
            for ver_dir in vers.into_iter().rev() {
                let dll = ver_dir
                    .join("EBWebView")
                    .join(arch_dir)
                    .join("EmbeddedBrowserWebView.dll");
                if dll.is_file() {
                    return Some(dll);
                }
            }
        }
    }
    None
}

fn ensure_browser_autoplay_args() {
    const REQUIRED: &[&str] = &[
        "--autoplay-policy=no-user-gesture-required",
        "--disable-background-timer-throttling",
        "--disable-renderer-backgrounding",
        "--disable-features=CalculateNativeWinOcclusion,msSmartScreenProtection,Translate",
    ];
    let existing = std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").unwrap_or_default();
    let mut next = existing.trim().to_string();
    let mut changed = false;
    for flag in REQUIRED {
        if !next.contains(flag) {
            if !next.is_empty() {
                next.push(' ');
            }
            next.push_str(flag);
            changed = true;
        }
    }
    if changed {
        unsafe {
            std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", next);
        }
    }
}

unsafe fn vtable_fn<T: Copy>(obj: *mut c_void, slot: usize) -> T {
    let vtbl = *(obj as *const *const usize);
    std::mem::transmute_copy(&*vtbl.add(slot))
}

unsafe fn com_release(obj: *mut c_void) {
    if !obj.is_null() {
        type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
        let f: ReleaseFn = vtable_fn(obj, 2);
        let _ = f(obj);
    }
}

unsafe fn com_add_ref(obj: *mut c_void) {
    if !obj.is_null() {
        type AddRefFn = unsafe extern "system" fn(*mut c_void) -> u32;
        let f: AddRefFn = vtable_fn(obj, 1);
        let _ = f(obj);
    }
}

unsafe fn com_qi(obj: *mut c_void, iid: &GUID) -> *mut c_void {
    if obj.is_null() {
        return std::ptr::null_mut();
    }
    type QiFn = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
    let f: QiFn = vtable_fn(obj, 0);
    let mut out = std::ptr::null_mut();
    if f(obj, iid, &mut out).is_ok() {
        out
    } else {
        std::ptr::null_mut()
    }
}

#[repr(C)]
struct HandlerVtbl {
    qi: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    invoke: unsafe extern "system" fn(*mut c_void, HRESULT, *mut c_void) -> HRESULT,
}

#[repr(C)]
struct ComCallback {
    vtbl: *const HandlerVtbl,
    refs: AtomicU32,
    iid: GUID,
    state: Rc<SharedWebViewState>,
    is_env_cb: bool,
}

static ENV_CB_VTBL: HandlerVtbl = HandlerVtbl {
    qi: cb_qi,
    add_ref: cb_add_ref,
    release: cb_release,
    invoke: cb_invoke,
};

unsafe extern "system" fn cb_qi(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if out.is_null() || iid.is_null() {
        return E_NOINTERFACE;
    }
    let me = &*(this as *const ComCallback);
    if *iid == IID_IUNKNOWN || *iid == me.iid {
        *out = this;
        me.refs.fetch_add(1, Ordering::Relaxed);
        S_OK
    } else {
        *out = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn cb_add_ref(this: *mut c_void) -> u32 {
    let me = &*(this as *const ComCallback);
    me.refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn cb_release(this: *mut c_void) -> u32 {
    let me = &*(this as *const ComCallback);
    let prev = me.refs.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        drop(Box::from_raw(this as *mut ComCallback));
    }
    prev.saturating_sub(1)
}

unsafe extern "system" fn cb_invoke(
    this: *mut c_void,
    hr: HRESULT,
    obj: *mut c_void,
) -> HRESULT {
    let me = &*(this as *const ComCallback);
    if me.is_env_cb {
        if hr.is_err() || obj.is_null() {
            me.state.init_hr.set(Some(hr.0));
            return S_OK;
        }
        com_add_ref(obj);
        let prev = me.state.env.replace(obj);
        com_release(prev);
        // Kick off CreateCoreWebView2Controller(parent_hwnd, ctrl_handler).
        type CreateCtrlFn =
            unsafe extern "system" fn(*mut c_void, HWND, *mut c_void) -> HRESULT;
        let create_ctrl: CreateCtrlFn = vtable_fn(obj, 3);
        let ctrl_cb = alloc_callback(me.state.clone(), IID_CTRL_COMPLETED, false);
        let call_hr = create_ctrl(obj, me.state.parent_hwnd.get(), ctrl_cb);
        com_release(ctrl_cb);
        if call_hr.is_err() {
            me.state.init_hr.set(Some(call_hr.0));
        }
    } else {
        if hr.is_err() || obj.is_null() {
            me.state.init_hr.set(Some(hr.0));
            return S_OK;
        }
        com_add_ref(obj);
        let prev_ctrl = me.state.controller.replace(obj);
        com_release(prev_ctrl);

        // Set transparent (custom widgets) or black (wallpaper) default background via ICoreWebView2Controller2.
        let ctrl2 = com_qi(obj, &IID_ICOREWEBVIEW2_CTRL2);
        if !ctrl2.is_null() {
            type PutBgColorFn =
                unsafe extern "system" fn(*mut c_void, CoreWebView2Color) -> HRESULT;
            // IUnknown(3) + ICoreWebView2Controller(23) + get_DefaultBackgroundColor(1) = slot 27.
            let put_bg: PutBgColorFn = vtable_fn(ctrl2, 27);
            let bg = if me.state.transparent_bg.get() {
                CoreWebView2Color {
                    a: 0,
                    r: 0,
                    g: 0,
                    b: 0,
                }
            } else {
                CoreWebView2Color {
                    a: 255,
                    r: 0,
                    g: 0,
                    b: 0,
                }
            };
            let _ = put_bg(ctrl2, bg);
            com_release(ctrl2);
        }

        type GetWvFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let get_wv: GetWvFn = vtable_fn(obj, 25);
        let mut wv = std::ptr::null_mut();
        if get_wv(obj, &mut wv).is_ok() && !wv.is_null() {
            let prev_wv = me.state.webview.replace(wv);
            com_release(prev_wv);
            let wv3 = com_qi(wv, &IID_ICOREWEBVIEW2_3);
            let prev3 = me.state.webview3.replace(wv3);
            com_release(prev3);
            let wv8 = com_qi(wv, &IID_ICOREWEBVIEW2_8);
            let prev8 = me.state.webview8.replace(wv8);
            com_release(prev8);

            // Disable status bar, dev tools, context menus, and zoom.
            type GetSettingsFn =
                unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
            let get_settings: GetSettingsFn = vtable_fn(wv, 3);
            let mut settings = std::ptr::null_mut();
            if get_settings(wv, &mut settings).is_ok() && !settings.is_null() {
                type PutBoolFn = unsafe extern "system" fn(*mut c_void, BOOL) -> HRESULT;
                let put_status: PutBoolFn = vtable_fn(settings, 10);
                let put_dev: PutBoolFn = vtable_fn(settings, 12);
                let put_ctx: PutBoolFn = vtable_fn(settings, 14);
                let put_zoom: PutBoolFn = vtable_fn(settings, 18);
                let _ = put_status(settings, BOOL(0));
                let _ = put_dev(settings, BOOL(0));
                let _ = put_ctx(settings, BOOL(0));
                let _ = put_zoom(settings, BOOL(0));
                com_release(settings);
            }
        }
        me.state.init_hr.set(Some(S_OK.0));
        me.state.ready.set(true);
    }
    S_OK
}

fn alloc_callback(state: Rc<SharedWebViewState>, iid: GUID, is_env_cb: bool) -> *mut c_void {
    let boxed = Box::new(ComCallback {
        vtbl: &ENV_CB_VTBL,
        refs: AtomicU32::new(1),
        iid,
        state,
        is_env_cb,
    });
    Box::into_raw(boxed) as *mut c_void
}

struct SharedWebViewState {
    parent_hwnd: Cell<HWND>,
    env: Cell<*mut c_void>,
    controller: Cell<*mut c_void>,
    webview: Cell<*mut c_void>,
    webview3: Cell<*mut c_void>,
    webview8: Cell<*mut c_void>,
    ready: Cell<bool>,
    transparent_bg: Cell<bool>,
    init_hr: Cell<Option<i32>>,
    last_error: RefCell<Option<String>>,
}

impl Drop for SharedWebViewState {
    fn drop(&mut self) {
        unsafe {
            let wv8 = self.webview8.replace(std::ptr::null_mut());
            com_release(wv8);
            let wv3 = self.webview3.replace(std::ptr::null_mut());
            com_release(wv3);
            let wv = self.webview.replace(std::ptr::null_mut());
            com_release(wv);
            let ctrl = self.controller.replace(std::ptr::null_mut());
            if !ctrl.is_null() {
                type CloseFn = unsafe extern "system" fn(*mut c_void) -> HRESULT;
                let close: CloseFn = vtable_fn(ctrl, 24);
                let _ = close(ctrl);
                com_release(ctrl);
            }
            let env = self.env.replace(std::ptr::null_mut());
            com_release(env);
        }
    }
}

pub struct WebViewHost {
    _module: HMODULE,
    state: Rc<SharedWebViewState>,
    pending_source: Option<WebWallpaperSource>,
    pending_bounds: RECT,
    current_raw_url: String,
    poster_path: String,
    muted: bool,
    paused: bool,
    deep_suspended: bool,
    applied_once: bool,
    script_injected: bool,
    virtual_host_mapped: bool,
}

impl WebViewHost {
    pub fn create(parent_hwnd: HWND, bounds: RECT, source: WebWallpaperSource) -> Result<Self> {
        Self::create_with_poster(parent_hwnd, bounds, source, "")
    }

    pub fn create_with_poster(
        parent_hwnd: HWND,
        bounds: RECT,
        source: WebWallpaperSource,
        poster_path: &str,
    ) -> Result<Self> {
        let Some(dll_path) = detect_webview2_runtime_dll() else {
            return Err(Error::new(format!(
                "Microsoft Edge WebView2 Runtime is required for URL/Browser wallpapers. Install it from {WEBVIEW2_DOWNLOAD_URL}"
            )));
        };
        ensure_browser_autoplay_args();
        let dll_w = to_wide(&dll_path.to_string_lossy());
        let module = unsafe { LoadLibraryW(PCWSTR(dll_w.as_ptr())) }.map_err(|e| {
            Error::new(format!(
                "Load Edge WebView2 Runtime failed ({e}). Install from {WEBVIEW2_DOWNLOAD_URL}"
            ))
        })?;
        let proc = unsafe {
            GetProcAddress(
                module,
                PCSTR(c"CreateWebViewEnvironmentWithOptionsInternal".as_ptr().cast()),
            )
        };
        let Some(proc_ptr) = proc else {
            return Err(Error::new(format!(
                "Edge WebView2 Runtime missing expected entry point. Update from {WEBVIEW2_DOWNLOAD_URL}"
            )));
        };
        let create_env: CreateEnvInternalFn =
            unsafe { std::mem::transmute::<usize, CreateEnvInternalFn>(proc_ptr as usize) };

        let udf = paths::data_directory()
            .unwrap_or_else(|_| std::env::temp_dir().join("LiteWallpaper"))
            .join("WebView2Data");
        let _ = std::fs::create_dir_all(&udf);
        let udf_w = to_wide(&udf.to_string_lossy());

        let state = Rc::new(SharedWebViewState {
            parent_hwnd: Cell::new(parent_hwnd),
            env: Cell::new(std::ptr::null_mut()),
            controller: Cell::new(std::ptr::null_mut()),
            webview: Cell::new(std::ptr::null_mut()),
            webview3: Cell::new(std::ptr::null_mut()),
            webview8: Cell::new(std::ptr::null_mut()),
            ready: Cell::new(false),
            transparent_bg: Cell::new(false),
            init_hr: Cell::new(None),
            last_error: RefCell::new(None),
        });
        let env_cb = alloc_callback(state.clone(), IID_ENV_COMPLETED, true);
        let hr = unsafe {
            create_env(
                1,
                0,
                PCWSTR(udf_w.as_ptr()),
                std::ptr::null_mut(),
                env_cb,
            )
        };
        unsafe {
            com_release(env_cb);
        }
        if hr.is_err() {
            return Err(Error::new(format!(
                "WebView2 environment init failed (HRESULT=0x{:08X})",
                hr.0 as u32
            )));
        }

        Ok(Self {
            _module: module,
            state,
            pending_source: Some(source),
            pending_bounds: bounds,
            current_raw_url: String::new(),
            poster_path: poster_path.to_string(),
            muted: true,
            paused: false,
            deep_suspended: false,
            applied_once: false,
            script_injected: false,
            virtual_host_mapped: false,
        })
    }

    pub fn is_ready(&self) -> bool {
        self.state.ready.get()
    }

    pub fn init_error(&self) -> Option<String> {
        if let Some(err) = self.state.last_error.borrow().clone() {
            return Some(err);
        }
        self.state
            .init_hr
            .get()
            .filter(|&code| code < 0)
            .map(|code| format!("WebView2 init failed (HRESULT=0x{:08X})", code as u32))
    }

    /// Completes deferred bounds/mute/script/navigation once async COM callbacks fire.
    pub fn poll_init(&mut self) {
        if !self.state.ready.get() || self.applied_once {
            return;
        }
        self.applied_once = true;
        let b = self.pending_bounds;
        self.resize(b);
        self.set_muted(self.muted);
        if let Some(src) = self.pending_source.take() {
            let poster = self.poster_path.clone();
            self.navigate_with_poster(&src, &poster);
        }
        if self.deep_suspended {
            self.set_deep_suspended(true);
        } else {
            self.set_visible(true);
            if self.paused {
                let p = self.paused;
                self.paused = !p;
                self.set_playback_paused(p);
            }
        }
    }

    fn inject_document_script(&mut self, is_youtube: bool) {
        if self.script_injected {
            return;
        }
        let wv = self.state.webview.get();
        if wv.is_null() {
            return;
        }
        let js = if is_youtube {
            youtube_watch_injector_js()
        } else {
            generic_web_injector_js()
        };
        let js_w = to_wide(js);
        unsafe {
            // ICoreWebView2::AddScriptToExecuteOnDocumentCreated is vtable slot 27.
            type AddScriptFn =
                unsafe extern "system" fn(*mut c_void, PCWSTR, *mut c_void) -> HRESULT;
            let add_script: AddScriptFn = vtable_fn(wv, 27);
            let hr = add_script(wv, PCWSTR(js_w.as_ptr()), std::ptr::null_mut());
            if hr.is_ok() {
                self.script_injected = true;
            }
        }
    }

    fn map_virtual_host(&mut self, host_name: &str, folder: &Path) -> bool {
        let wv3 = self.state.webview3.get();
        if wv3.is_null() {
            return false;
        }
        let host_w = to_wide(host_name);
        let dir_w = to_wide(&folder.to_string_lossy());
        unsafe {
            // ICoreWebView2_3::SetVirtualHostNameToFolderMapping is vtable slot 71.
            type MapHostFn =
                unsafe extern "system" fn(*mut c_void, PCWSTR, PCWSTR, i32) -> HRESULT;
            let map_host: MapHostFn = vtable_fn(wv3, 71);
            let hr = map_host(
                wv3,
                PCWSTR(host_w.as_ptr()),
                PCWSTR(dir_w.as_ptr()),
                COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
            );
            hr.is_ok()
        }
    }

    fn execute_script(&self, js: &str) {
        let wv = self.state.webview.get();
        if wv.is_null() {
            return;
        }
        let js_w = to_wide(js);
        unsafe {
            // ICoreWebView2::ExecuteScript is vtable slot 29.
            type ExecFn = unsafe extern "system" fn(*mut c_void, PCWSTR, *mut c_void) -> HRESULT;
            let exec: ExecFn = vtable_fn(wv, 29);
            let _ = exec(wv, PCWSTR(js_w.as_ptr()), std::ptr::null_mut());
        }
    }

    pub fn navigate(&mut self, source: &WebWallpaperSource) {
        let poster = self.poster_path.clone();
        self.navigate_with_poster(source, &poster);
    }

    pub fn navigate_with_poster(&mut self, source: &WebWallpaperSource, poster_path: &str) {
        if self.applied_once
            && self.state.ready.get()
            && self.current_raw_url == source.raw_url
            && self.poster_path == poster_path
        {
            return;
        }
        let wv = self.state.webview.get();
        if wv.is_null() {
            self.pending_source = Some(source.clone());
            self.poster_path = poster_path.to_string();
            return;
        }
        self.current_raw_url = source.raw_url.clone();
        self.poster_path = poster_path.to_string();
        self.inject_document_script(source.is_youtube);
        self.execute_script(&format!(
            "window.__litewallMuted={};window.__litewallPaused={};",
            if self.muted { "true" } else { "false" },
            if self.paused { "true" } else { "false" }
        ));

        unsafe {
            type NavFn = unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT;
            let nav: NavFn = vtable_fn(wv, 5);

            if source.is_youtube {
                let host_dir = paths::data_directory()
                    .unwrap_or_else(|_| std::env::temp_dir().join("LiteWallpaper"))
                    .join("WebHost");
                let dir_ok = std::fs::create_dir_all(&host_dir).is_ok();
                let has_poster = if dir_ok && !poster_path.is_empty() && Path::new(poster_path).is_file() {
                    std::fs::copy(poster_path, host_dir.join("poster.png")).is_ok()
                } else {
                    false
                };
                let vid = source.youtube_id.as_deref().unwrap_or("");
                let yt_html = youtube_host_page_html_with_poster(vid, source.start_secs, has_poster);
                let html_ok = dir_ok && std::fs::write(host_dir.join("yt.html"), yt_html).is_ok();
                if html_ok
                    && (self.virtual_host_mapped
                        || self.map_virtual_host(VIRTUAL_HOST_YT, &host_dir))
                {
                    self.virtual_host_mapped = true;
                    let ts = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0);
                    let url_w =
                        to_wide(&format!("https://{VIRTUAL_HOST_YT}/yt.html?v={vid}&t={ts}"));
                    let hr = nav(wv, PCWSTR(url_w.as_ptr()));
                    if hr.is_err() {
                        *self.state.last_error.borrow_mut() = Some(format!(
                            "WebView2 navigate failed (HRESULT=0x{:08X})",
                            hr.0 as u32
                        ));
                    }
                    return;
                }
                // Direct watch fallback (fullscreen cover CSS injected by AddScriptToExecuteOnDocumentCreated).
                if let Some(vid) = source.youtube_id.as_deref() {
                    let start_q = source
                        .start_secs
                        .map(|s| format!("&t={s}s"))
                        .unwrap_or_default();
                    let watch_w = to_wide(&format!(
                        "https://www.youtube.com/watch?v={vid}&autoplay=1{start_q}"
                    ));
                    let hr = nav(wv, PCWSTR(watch_w.as_ptr()));
                    if hr.is_err() {
                        *self.state.last_error.borrow_mut() = Some(format!(
                            "YouTube navigation failed (HRESULT=0x{:08X})",
                            hr.0 as u32
                        ));
                    }
                    return;
                }
            }

            // Local HTML wallpapers mapped via virtual HTTPS host so ES modules / WebGL / CORS work.
            if source.resolved_url.starts_with("file://") {
                let p = Path::new(&source.raw_url);
                if let (Some(parent), Some(fname)) = (p.parent(), p.file_name().and_then(|n| n.to_str())) {
                    if parent.is_dir() && self.map_virtual_host(VIRTUAL_HOST_FILE, parent) {
                        let url_w = to_wide(&format!("https://{VIRTUAL_HOST_FILE}/{fname}"));
                        let hr = nav(wv, PCWSTR(url_w.as_ptr()));
                        if hr.is_ok() {
                            return;
                        }
                    }
                }
            }

            let url_w = to_wide(&source.resolved_url);
            let hr = nav(wv, PCWSTR(url_w.as_ptr()));
            if hr.is_err() {
                *self.state.last_error.borrow_mut() = Some(format!(
                    "WebView2 navigate failed (HRESULT=0x{:08X})",
                    hr.0 as u32
                ));
            }
        }
    }

    pub fn resize(&mut self, bounds: RECT) {
        self.pending_bounds = bounds;
        let ctrl = self.state.controller.get();
        if ctrl.is_null() {
            return;
        }
        unsafe {
            type PutBoundsFn = unsafe extern "system" fn(*mut c_void, RECT) -> HRESULT;
            let put_bounds: PutBoundsFn = vtable_fn(ctrl, 6);
            let _ = put_bounds(ctrl, bounds);
        }
    }

    pub fn set_visible(&self, visible: bool) {
        let ctrl = self.state.controller.get();
        if ctrl.is_null() {
            return;
        }
        unsafe {
            type PutVisFn = unsafe extern "system" fn(*mut c_void, BOOL) -> HRESULT;
            let put_vis: PutVisFn = vtable_fn(ctrl, 4);
            let _ = put_vis(ctrl, BOOL(i32::from(visible)));
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        let changed = self.muted != muted;
        self.muted = muted;
        let wv8 = self.state.webview8.get();
        if !wv8.is_null() {
            unsafe {
                type PutMutedFn = unsafe extern "system" fn(*mut c_void, BOOL) -> HRESULT;
                let put_muted: PutMutedFn = vtable_fn(wv8, 84);
                let _ = put_muted(wv8, BOOL(i32::from(muted)));
            }
        }
        if changed && self.state.ready.get() {
            self.execute_script(&format!(
                "window.__litewallMuted={};var v=document.querySelector('video');if(v)v.muted={};",
                if muted { "true" } else { "false" },
                if muted { "true" } else { "false" }
            ));
        }
    }

    pub fn ensure_visible(&self) {
        if self.state.ready.get() && !self.deep_suspended {
            self.set_visible(true);
        }
    }

    /// Soft-pauses or resumes video playback via JS without hiding WebView2 or calling TrySuspend.
    /// Keeps the rendered frame intact behind app windows so resuming is instant (0 ms, no reload).
    pub fn set_playback_paused(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        self.paused = paused;
        if !self.state.ready.get() || self.deep_suspended {
            return;
        }
        let flag = if paused { "true" } else { "false" };
        let action = if paused {
            "try{v.pause();}catch(_){}"
        } else {
            "try{if(v.paused)v.play().catch(function(){});}catch(_){}"
        };
        self.execute_script(&format!(
            "window.__litewallPaused={flag};var vs=document.querySelectorAll('video');for(var i=0;i<vs.length;i++){{var v=vs[i];{action}}}"
        ));
    }

    /// Deep-suspends WebView2 ONLY for session lock / sleep / display-off / screensaver.
    pub fn set_deep_suspended(&mut self, suspended: bool) {
        if self.deep_suspended == suspended && self.applied_once {
            return;
        }
        self.deep_suspended = suspended;
        if !self.state.ready.get() {
            return;
        }
        let wv3 = self.state.webview3.get();
        if suspended {
            self.set_visible(false);
            if !wv3.is_null() {
                unsafe {
                    type TrySuspendFn =
                        unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;
                    let try_suspend: TrySuspendFn = vtable_fn(wv3, 68);
                    let _ = try_suspend(wv3, std::ptr::null_mut());
                }
            }
        } else {
            if !wv3.is_null() {
                unsafe {
                    type ResumeFn = unsafe extern "system" fn(*mut c_void) -> HRESULT;
                    let resume: ResumeFn = vtable_fn(wv3, 69);
                    let _ = resume(wv3);
                }
            }
            self.set_visible(true);
            let muted = self.muted;
            let paused = self.paused;
            let mf = if muted { "true" } else { "false" };
            let pf = if paused { "true" } else { "false" };
            let pa = if paused {
                "try{v.pause();}catch(_){}"
            } else {
                "try{if(v.paused)v.play().catch(function(){});}catch(_){}"
            };
            self.execute_script(&format!(
                "window.__litewallMuted={mf};window.__litewallPaused={pf};var vs=document.querySelectorAll('video');for(var i=0;i<vs.length;i++){{var v=vs[i];v.muted={mf};{pa}}}"
            ));
        }
    }

    pub fn close(&mut self) {
        unsafe {
            let wv8 = self.state.webview8.replace(std::ptr::null_mut());
            com_release(wv8);
            let wv3 = self.state.webview3.replace(std::ptr::null_mut());
            com_release(wv3);
            let wv = self.state.webview.replace(std::ptr::null_mut());
            com_release(wv);
            let ctrl = self.state.controller.replace(std::ptr::null_mut());
            if !ctrl.is_null() {
                type CloseFn = unsafe extern "system" fn(*mut c_void) -> HRESULT;
                let close: CloseFn = vtable_fn(ctrl, 24);
                let _ = close(ctrl);
                com_release(ctrl);
            }
            let env = self.state.env.replace(std::ptr::null_mut());
            com_release(env);
            self.state.ready.set(false);
        }
    }
}

impl Drop for WebViewHost {
    fn drop(&mut self) {
        self.close();
    }
}

/// Transparent, lazy WebView2 host for custom local HTML/CSS/JS desktop widgets (#107).
/// Reuses the dynamic `EmbeddedBrowserWebView.dll` loader with zero static imports and
/// stays completely unloaded unless a `custom_web` widget is active.
pub struct WebWidgetHost {
    _module: HMODULE,
    state: Rc<SharedWebViewState>,
    host_name: String,
    folder: PathBuf,
    entry_rel: String,
    pending_bounds: RECT,
    navigated: bool,
}

impl WebWidgetHost {
    pub fn create(
        parent_hwnd: HWND,
        bounds: RECT,
        uid: &str,
        folder: &Path,
        entry_rel: &str,
    ) -> Result<Self> {
        let Some(dll_path) = detect_webview2_runtime_dll() else {
            return Err(Error::new(format!(
                "Microsoft Edge WebView2 Runtime is required for custom HTML widgets. Install from {WEBVIEW2_DOWNLOAD_URL}"
            )));
        };
        let dll_w = to_wide(&dll_path.to_string_lossy());
        let module = unsafe { LoadLibraryW(PCWSTR(dll_w.as_ptr())) }.map_err(|e| {
            Error::new(format!("Load Edge WebView2 Runtime failed ({e})"))
        })?;
        let proc = unsafe {
            GetProcAddress(
                module,
                PCSTR(c"CreateWebViewEnvironmentWithOptionsInternal".as_ptr().cast()),
            )
        };
        let Some(proc_ptr) = proc else {
            return Err(Error::new(
                "Edge WebView2 Runtime missing expected entry point",
            ));
        };
        let create_env: CreateEnvInternalFn =
            unsafe { std::mem::transmute::<usize, CreateEnvInternalFn>(proc_ptr as usize) };
        let udf = paths::data_directory()
            .unwrap_or_else(|_| std::env::temp_dir().join("LiteWallpaper"))
            .join("WebView2WidgetsData");
        let _ = std::fs::create_dir_all(&udf);
        let udf_w = to_wide(&udf.to_string_lossy());
        let state = Rc::new(SharedWebViewState {
            parent_hwnd: Cell::new(parent_hwnd),
            env: Cell::new(std::ptr::null_mut()),
            controller: Cell::new(std::ptr::null_mut()),
            webview: Cell::new(std::ptr::null_mut()),
            webview3: Cell::new(std::ptr::null_mut()),
            webview8: Cell::new(std::ptr::null_mut()),
            ready: Cell::new(false),
            transparent_bg: Cell::new(true),
            init_hr: Cell::new(None),
            last_error: RefCell::new(None),
        });
        let env_cb = alloc_callback(state.clone(), IID_ENV_COMPLETED, true);
        let hr = unsafe {
            create_env(1, 0, PCWSTR(udf_w.as_ptr()), std::ptr::null_mut(), env_cb)
        };
        unsafe {
            com_release(env_cb);
        }
        if hr.is_err() {
            return Err(Error::new(format!(
                "WebView2 widget env init failed (HRESULT=0x{:08X})",
                hr.0 as u32
            )));
        }
        let safe_id: String = uid
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(32)
            .collect::<String>()
            .to_ascii_lowercase();
        let safe_id = if safe_id.is_empty() {
            "w".into()
        } else {
            safe_id
        };
        Ok(Self {
            _module: module,
            state,
            host_name: format!("litewall-widget-{safe_id}.local"),
            folder: folder.to_path_buf(),
            entry_rel: entry_rel.trim_start_matches('/').to_string(),
            pending_bounds: bounds,
            navigated: false,
        })
    }

    pub fn poll_init(&mut self) {
        if !self.state.ready.get() || self.navigated {
            return;
        }
        self.resize(self.pending_bounds);
        let wv3 = self.state.webview3.get();
        let wv = self.state.webview.get();
        if wv3.is_null() || wv.is_null() {
            return;
        }
        let host_w = to_wide(&self.host_name);
        let dir_w = to_wide(&self.folder.to_string_lossy());
        let url_w = to_wide(&format!("https://{}/{}", self.host_name, self.entry_rel));
        unsafe {
            type MapHostFn =
                unsafe extern "system" fn(*mut c_void, PCWSTR, PCWSTR, i32) -> HRESULT;
            let map_host: MapHostFn = vtable_fn(wv3, 71);
            let _ = map_host(
                wv3,
                PCWSTR(host_w.as_ptr()),
                PCWSTR(dir_w.as_ptr()),
                COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
            );
            type PutVisFn = unsafe extern "system" fn(*mut c_void, BOOL) -> HRESULT;
            let ctrl = self.state.controller.get();
            if !ctrl.is_null() {
                let put_vis: PutVisFn = vtable_fn(ctrl, 4);
                let _ = put_vis(ctrl, BOOL(1));
            }
            type NavFn = unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT;
            let nav: NavFn = vtable_fn(wv, 5);
            let _ = nav(wv, PCWSTR(url_w.as_ptr()));
        }
        self.navigated = true;
    }

    pub fn resize(&mut self, bounds: RECT) {
        self.pending_bounds = bounds;
        let ctrl = self.state.controller.get();
        if ctrl.is_null() {
            return;
        }
        unsafe {
            type PutBoundsFn = unsafe extern "system" fn(*mut c_void, RECT) -> HRESULT;
            let put_bounds: PutBoundsFn = vtable_fn(ctrl, 6);
            let _ = put_bounds(ctrl, bounds);
        }
    }

    pub fn set_visible(&self, visible: bool) {
        let ctrl = self.state.controller.get();
        if ctrl.is_null() {
            return;
        }
        unsafe {
            type PutVisFn = unsafe extern "system" fn(*mut c_void, BOOL) -> HRESULT;
            let put_vis: PutVisFn = vtable_fn(ctrl, 4);
            let _ = put_vis(ctrl, BOOL(i32::from(visible)));
        }
    }

    pub fn push_bridge_json(&self, json_obj: &str) {
        if !self.state.ready.get() || !self.navigated {
            return;
        }
        let wv = self.state.webview.get();
        if wv.is_null() {
            return;
        }
        let js = format!(
            "window.liteWallpaper={json_obj};window.dispatchEvent(new CustomEvent('litewallpaper:update',{{detail:window.liteWallpaper}}));"
        );
        let js_w = to_wide(&js);
        unsafe {
            type ExecFn = unsafe extern "system" fn(*mut c_void, PCWSTR, *mut c_void) -> HRESULT;
            let exec: ExecFn = vtable_fn(wv, 29);
            let _ = exec(wv, PCWSTR(js_w.as_ptr()), std::ptr::null_mut());
        }
    }

    pub fn close(&mut self) {
        unsafe {
            let wv8 = self.state.webview8.replace(std::ptr::null_mut());
            com_release(wv8);
            let wv3 = self.state.webview3.replace(std::ptr::null_mut());
            com_release(wv3);
            let wv = self.state.webview.replace(std::ptr::null_mut());
            com_release(wv);
            let ctrl = self.state.controller.replace(std::ptr::null_mut());
            if !ctrl.is_null() {
                type CloseFn = unsafe extern "system" fn(*mut c_void) -> HRESULT;
                let close: CloseFn = vtable_fn(ctrl, 24);
                let _ = close(ctrl);
                com_release(ctrl);
            }
            let env = self.state.env.replace(std::ptr::null_mut());
            com_release(env);
            self.state.ready.set(false);
        }
        self.navigated = false;
    }
}

impl Drop for WebWidgetHost {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_webview2_runtime_when_installed() {
        let found = detect_webview2_runtime_dll();
        if let Some(ref p) = found {
            assert!(p.is_file());
            assert!(p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("EmbeddedBrowserWebView.dll")));
        }
    }
}
