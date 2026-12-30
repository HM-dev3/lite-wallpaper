//! Explorer desktop topology, the wallpaper host window and foreground
//! geometry. One finite inspection per native event; no polling.

use crate::error::{hr, require};
use crate::strings::{eq_ignore_case, to_utf8_lossy, to_wide};
use litewall_core::coverage::Rect;
use litewall_core::host::foreground_geometry as geometry;
use litewall_core::host::{choose_host_backend, host_qualified, HostBackend, HostSignals};
use litewall_core::output_topology::{OutputCallback, OutputMapping};
use litewall_core::startup_trace::{startup_trace, Stage};
use litewall_core::{Error, Json, Result};
use std::sync::atomic::{AtomicIsize, AtomicU32, AtomicU64, Ordering};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    SetLastError, COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WIN32_ERROR, WPARAM,
};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONULL,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use crate::dpi::{
    dpi_for_window, physical_to_logical_point_for_per_monitor_dpi,
    set_thread_dpi_awareness_context, window_dpi_awareness_context,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowExW, GetClassNameW,
    GetClientRect, GetParent, GetPropW, GetSystemMetrics, GetWindow, GetWindowLongPtrW,
    GetWindowPlacement, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, IsZoomed, RegisterClassW, SendMessageTimeoutW,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, GWLP_USERDATA, GWL_EXSTYLE, GW_CHILD, GW_HWNDNEXT, GW_HWNDPREV,
    HTTRANSPARENT, HWND_BOTTOM, LWA_ALPHA, MA_NOACTIVATE, SMTO_ABORTIFHUNG, SMTO_NORMAL,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_REMOTESESSION, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SPI_GETCLIENTAREAANIMATION, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WINDOW_EX_STYLE,
    WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST, WNDCLASSW, WS_CHILD,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

pub const HOST_DESTROYED_MESSAGE: u32 = 0x8000 + 4;
pub const WM_APP_BASE: u32 = 0x8000;

const HOST_CLASS: &str = "QuietWallProductionHost";

#[derive(Debug, Clone, Default)]
pub struct Topology {
    pub progman: HWND,
    pub defview: HWND,
    pub icon_owner: HWND,
    pub host_parent: HWND,
    pub wallpaper_window: HWND,
    pub backend: HostBackend,
    pub shell_pending: bool,
    pub pid: u32,
    pub birth: u64,
    pub build: u32,
    pub monitors: u32,
    pub raised: bool,
    pub sdr: bool,
    pub bounds: Rect,
    pub kind: String,
    pub reason: String,
    pub outputs: Vec<OutputMapping>,
}

impl Topology {
    pub fn qualified(&self) -> bool {
        host_qualified(
            self.backend != HostBackend::Unsupported,
            self.monitors,
            true,
            true,
        )
    }

    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("classification", self.kind.clone())
            .set("reason", self.reason.clone())
            .set("qualified", self.qualified())
            .set(
                "backend",
                match self.backend {
                    HostBackend::RaisedProgman => "raised-progman",
                    HostBackend::ClassicWorkerW => "classic-workerw",
                    HostBackend::Unsupported => "unsupported",
                },
            )
            .set("shell_pending", self.shell_pending)
            .set("host_parent", (self.host_parent.0 as isize).to_string())
            .set(
                "wallpaper_window",
                (self.wallpaper_window.0 as isize).to_string(),
            )
            .set("windows_build", f64::from(self.build))
            .set("monitor_count", f64::from(self.monitors))
            .set("sdr", self.sdr)
            .set("shell_pid", f64::from(self.pid))
            .set("shell_birth_100ns", self.birth.to_string())
            .set("progman", self.progman.0 as isize as f64)
            .set("defview", self.defview.0 as isize as f64)
            .set("width", f64::from(self.bounds.right - self.bounds.left))
            .set("height", f64::from(self.bounds.bottom - self.bounds.top));
        value
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 128];
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
    if length <= 0 {
        String::new()
    } else {
        to_utf8_lossy(&buffer[..length as usize])
    }
}

fn window_title(hwnd: HWND) -> String {
    let mut buffer = [0u16; 128];
    let length = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    if length <= 0 {
        String::new()
    } else {
        to_utf8_lossy(&buffer[..length as usize])
    }
}

struct Inventory {
    progs: Vec<HWND>,
    workers: Vec<HWND>,
}

unsafe extern "system" fn collect_shells(hwnd: HWND, opaque: LPARAM) -> windows::core::BOOL {
    let inventory = &mut *(opaque.0 as *mut Inventory);
    let class = class_name(hwnd);
    if class == "Progman" {
        inventory.progs.push(hwnd);
    } else if class == "WorkerW" {
        inventory.workers.push(hwnd);
    }
    windows::core::BOOL(1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ProgmanCandidate {
    shell_kind: Option<&'static str>,
    visible: bool,
    covers: bool,
    is_rs_desktop: bool,
}

fn select_desktop_progman(candidates: &[ProgmanCandidate]) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }
    if candidates.len() == 1 {
        return candidates[0].shell_kind.map(|_| 0);
    }
    let active_winrust: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            c.shell_kind == Some("rust-explorer.exe")
                && c.is_rs_desktop
                && c.visible
                && c.covers
        })
        .map(|(i, _)| i)
        .collect();
    if active_winrust.len() == 1 {
        return Some(active_winrust[0]);
    }
    if active_winrust.len() > 1 {
        return None;
    }
    let fallback_supported: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| c.shell_kind.is_some() && !(c.is_rs_desktop && (!c.visible || !c.covers)))
        .map(|(i, _)| i)
        .collect();
    if fallback_supported.len() == 1 {
        return Some(fallback_supported[0]);
    }
    None
}

fn find_direct_defview_for_pid(parent: HWND, pid: u32) -> Option<HWND> {
    let mut child = unsafe { GetWindow(parent, GW_CHILD) }.ok();
    while let Some(window) = child.filter(|value| !value.0.is_null()) {
        if class_name(window) == "SHELLDLL_DefView" {
            let mut view_pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(window, Some(&mut view_pid));
            }
            if view_pid == pid {
                return Some(window);
            }
        }
        child = unsafe { GetWindow(window, GW_HWNDNEXT) }.ok();
    }
    None
}

unsafe extern "system" fn count_monitors(
    _monitor: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    opaque: LPARAM,
) -> windows::core::BOOL {
    let count = &mut *(opaque.0 as *mut u32);
    *count += 1;
    windows::core::BOOL(1)
}

fn cover(bounds: Rect, window: RECT) -> bool {
    const TOL: i32 = 8;
    window.left <= bounds.left + TOL
        && window.top <= bounds.top + TOL
        && window.right >= bounds.right - TOL
        && window.bottom >= bounds.bottom - TOL
}

fn client_area_animations_enabled() -> bool {
    let mut enabled: u32 = 1;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut enabled as *mut u32 as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok()
        && enabled != 0
}

fn valid_rect(rect: RECT) -> bool {
    rect.right > rect.left && rect.bottom > rect.top
}

fn shell_birth(pid: u32) -> Option<u64> {
    let process = unsafe {
        OpenProcess(
            windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS(
                PROCESS_QUERY_LIMITED_INFORMATION.0,
            ),
            false,
            pid,
        )
    }
    .ok()?;
    let process = crate::handles::OwnedHandle::new(process)?;
    let mut created = windows::Win32::Foundation::FILETIME::default();
    let mut exited = windows::Win32::Foundation::FILETIME::default();
    let mut kernel = windows::Win32::Foundation::FILETIME::default();
    let mut user = windows::Win32::Foundation::FILETIME::default();
    if unsafe {
        GetProcessTimes(
            process.get(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    }
    .is_err()
    {
        return None;
    }
    Some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

struct DpiContextGuard(DPI_AWARENESS_CONTEXT);

impl DpiContextGuard {
    fn push(ctx: DPI_AWARENESS_CONTEXT) -> Self {
        Self(set_thread_dpi_awareness_context(ctx))
    }
}

impl Drop for DpiContextGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            let _ = set_thread_dpi_awareness_context(self.0);
        }
    }
}

fn executable_name(pid: u32) -> Option<String> {
    let process = unsafe {
        OpenProcess(
            windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS(
                PROCESS_QUERY_LIMITED_INFORMATION.0,
            ),
            false,
            pid,
        )
    }
    .ok()?;
    let process = crate::handles::OwnedHandle::new(process)?;
    let mut stack = [0u16; 512];
    let mut chars = stack.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(
            process.get(),
            PROCESS_NAME_WIN32,
            PWSTR(stack.as_mut_ptr()),
            &mut chars,
        )
    }
    .is_ok()
    {
        return Some(String::from_utf16_lossy(&stack[..chars as usize]));
    }
    if crate::error::last_error() != 122 {
        return None;
    }
    let mut heap = vec![0u16; 32768];
    let mut chars = heap.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(
            process.get(),
            PROCESS_NAME_WIN32,
            PWSTR(heap.as_mut_ptr()),
            &mut chars,
        )
    }
    .is_err()
    {
        return None;
    }
    Some(String::from_utf16_lossy(&heap[..chars as usize]))
}

pub(crate) fn process_basename(pid: u32) -> Option<String> {
    let full = executable_name(pid)?;
    std::path::Path::new(&full)
        .file_name()
        .and_then(|v| v.to_str())
        .map(|s| s.to_ascii_lowercase())
}

/// Returns the lowercase executable basename (e.g. "valorant.exe") of a visible window.
pub fn foreground_process_name(window: HWND) -> Option<String> {
    if window.0.is_null() || !unsafe { IsWindow(Some(window)) }.as_bool() {
        return None;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
    }
    if pid == 0 {
        return None;
    }
    process_basename(pid)
}

/// True when Windows reports an exclusive D3D fullscreen app (e.g. non-native game res).
pub fn exclusive_d3d_fullscreen_active() -> bool {
    matches!(
        unsafe { windows::Win32::UI::Shell::SHQueryUserNotificationState() },
        Ok(windows::Win32::UI::Shell::QUNS_RUNNING_D3D_FULL_SCREEN)
    )
}

/// True when Windows reports any fullscreen/presentation notification state (`QUNS_BUSY`,
/// `QUNS_RUNNING_D3D_FULL_SCREEN`, or `QUNS_PRESENTATION_MODE`).
pub fn fullscreen_notification_state_active() -> bool {
    matches!(
        unsafe { windows::Win32::UI::Shell::SHQueryUserNotificationState() },
        Ok(
            windows::Win32::UI::Shell::QUNS_BUSY
                | windows::Win32::UI::Shell::QUNS_RUNNING_D3D_FULL_SCREEN
                | windows::Win32::UI::Shell::QUNS_PRESENTATION_MODE
        )
    )
}

fn is_wallpaper_worker(window: HWND, shell: &Topology) -> (bool, bool) {
    let mut owner = 0u32;
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut owner));
    }
    let mut rect = RECT::default();
    let matched = class_name(window) == "WorkerW"
        && owner == shell.pid
        && unsafe {
            FindWindowExW(
                Some(window),
                None,
                windows::core::w!("SHELLDLL_DefView"),
                None,
            )
        }
        .is_err()
        && unsafe { GetWindowRect(window, &mut rect) }.is_ok()
        && cover(shell.bounds, rect);
    let visible = matched && unsafe { IsWindowVisible(window) }.as_bool();
    (matched, visible)
}

fn find_worker(
    shell: &Topology,
    raised_style: bool,
    icon_owner: HWND,
    prepare_host: bool,
) -> Option<(HWND, u32, u32)> {
    let mut worker = HWND::default();
    let mut hidden_worker = HWND::default();
    let mut raised_workers = 0u32;
    let mut classic_workers = 0u32;
    if raised_style {
        let mut below_icons = false;
        let mut current = unsafe { GetWindow(shell.progman, GW_CHILD) }.ok();
        while let Some(window) = current.filter(|value| !value.0.is_null()) {
            if window == shell.defview {
                below_icons = true;
                current = unsafe { GetWindow(window, GW_HWNDNEXT) }.ok();
                continue;
            }
            let (matched, visible) = is_wallpaper_worker(window, shell);
            if matched {
                raised_workers += 1;
                if below_icons {
                    if visible && worker.0.is_null() {
                        worker = window;
                    } else if !visible && hidden_worker.0.is_null() {
                        hidden_worker = window;
                    }
                }
            }
            current = unsafe { GetWindow(window, GW_HWNDNEXT) }.ok();
        }
    }
    if worker.0.is_null() && !hidden_worker.0.is_null() && prepare_host {
        unsafe {
            let _ = ShowWindow(hidden_worker, SW_SHOWNOACTIVATE);
        }
        if unsafe { IsWindowVisible(hidden_worker) }.as_bool() {
            worker = hidden_worker;
        }
    }
    if !raised_style {
        let mut child_hidden = HWND::default();
        let mut current = unsafe { GetWindow(shell.progman, GW_CHILD) }.ok();
        while let Some(window) = current.filter(|value| !value.0.is_null()) {
            let (matched, visible) = is_wallpaper_worker(window, shell);
            if matched {
                classic_workers += 1;
                if visible && worker.0.is_null() {
                    worker = window;
                } else if !visible && child_hidden.0.is_null() {
                    child_hidden = window;
                }
            }
            current = unsafe { GetWindow(window, GW_HWNDNEXT) }.ok();
        }
        if worker.0.is_null() && !child_hidden.0.is_null() && prepare_host {
            unsafe {
                let _ = ShowWindow(child_hidden, SW_SHOWNOACTIVATE);
            }
            if unsafe { IsWindowVisible(child_hidden) }.as_bool() {
                worker = child_hidden;
            }
        }
    }
    if worker.0.is_null() {
        let mut classic_hidden = HWND::default();
        let mut current = unsafe { GetWindow(icon_owner, GW_HWNDNEXT) }.ok();
        while let Some(window) = current.filter(|value| !value.0.is_null()) {
            let (matched, visible) = is_wallpaper_worker(window, shell);
            if matched {
                classic_workers += 1;
                if visible && worker.0.is_null() {
                    worker = window;
                } else if !visible && classic_hidden.0.is_null() {
                    classic_hidden = window;
                }
            }
            current = unsafe { GetWindow(window, GW_HWNDNEXT) }.ok();
        }
        if worker.0.is_null() && !classic_hidden.0.is_null() && prepare_host {
            unsafe {
                let _ = ShowWindow(classic_hidden, SW_SHOWNOACTIVATE);
            }
            if unsafe { IsWindowVisible(classic_hidden) }.as_bool() {
                worker = classic_hidden;
            }
        }
        if classic_workers == 0 && raised_workers == 0 {
            worker = HWND::default();
        }
    }
    Some((worker, raised_workers, classic_workers))
}

static PREPARED_HWND: AtomicIsize = AtomicIsize::new(0);
static PREPARED_BIRTH: AtomicU64 = AtomicU64::new(0);
static PREPARED_ATTEMPTS: AtomicU32 = AtomicU32::new(0);

pub fn inspect_topology(prepare_host: bool) -> Topology {
    let mut topology = Topology {
        kind: "UnknownDesktop".into(),
        shell_pending: true,
        ..Default::default()
    };
    let _dpi_guard = DpiContextGuard::push(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let mut monitors = 0u32;
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(count_monitors),
            LPARAM(&mut monitors as *mut u32 as isize),
        );
    }
    topology.monitors = monitors;
    let x = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let y = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let width = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
    let height = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
    topology.bounds = Rect::new(x, y, x.saturating_add(width), y.saturating_add(height));
    topology.build = crate::session::windows_build();
    topology.sdr = crate::mapping::all_active_sdr();
    let mut inventory = Inventory {
        progs: Vec::new(),
        workers: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(collect_shells),
            LPARAM(&mut inventory as *mut Inventory as isize),
        );
    }
    let mut prog_pids = Vec::with_capacity(inventory.progs.len());
    let mut candidates = Vec::with_capacity(inventory.progs.len());
    for &prog in &inventory.progs {
        let mut prog_pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(prog, Some(&mut prog_pid));
        }
        let image = if prog_pid != 0 {
            executable_name(prog_pid)
        } else {
            None
        };
        let shell_kind = image.as_deref().and_then(supported_shell_process);
        let mut prog_rect = RECT::default();
        let covers = unsafe { GetWindowRect(prog, &mut prog_rect) }.is_ok()
            && cover(topology.bounds, prog_rect);
        let visible = unsafe { IsWindowVisible(prog) }.as_bool();
        let is_rs_desktop = eq_ignore_case(&window_title(prog), "rs-desktop");
        prog_pids.push(prog_pid);
        candidates.push(ProgmanCandidate {
            shell_kind,
            visible,
            covers,
            is_rs_desktop,
        });
    }
    let Some(selected) = select_desktop_progman(&candidates) else {
        topology.shell_pending = inventory.progs.len() <= 2;
        topology.reason = "missing or ambiguous shell".into();
        if !topology.shell_pending {
            topology.outputs = crate::mapping::inspect_output_mapping(&topology);
        }
        return topology;
    };
    topology.progman = inventory.progs[selected];
    let pid = prog_pids[selected];
    let shell_kind = candidates[selected].shell_kind;
    topology.pid = pid;
    let birth = shell_birth(pid);
    if birth.is_none() || shell_kind.is_none() {
        topology.shell_pending = birth.is_none();
        topology.kind = "ThirdPartyModifiedDesktop".into();
        topology.reason = "shell identity mismatch or unavailable".into();
        return topology;
    }
    let mut icon_owner = HWND::default();
    if let Some(defview) = find_direct_defview_for_pid(topology.progman, pid) {
        topology.defview = defview;
        icon_owner = topology.progman;
    } else {
        for &worker in &inventory.workers {
            let mut worker_pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(worker, Some(&mut worker_pid));
            }
            if worker_pid != pid {
                continue;
            }
            if let Some(defview) = find_direct_defview_for_pid(worker, pid) {
                topology.defview = defview;
                icon_owner = worker;
                break;
            }
        }
    }
    if topology.defview.0.is_null() {
        topology.shell_pending = true;
        topology.reason = "missing or ambiguous shell".into();
        return topology;
    }
    let is_rustyfiles_shell = shell_kind == Some("rustyfiles.exe");
    let is_winrust_shell = shell_kind == Some("rust-explorer.exe");
    topology.birth = birth.unwrap_or(0);
    startup_trace().explorer_created(topology.birth);
    startup_trace().mark(Stage::Shell);
    startup_trace().mark(Stage::Mapping);
    let mut view = RECT::default();
    unsafe {
        let _ = GetWindowRect(topology.defview, &mut view);
    }
    let progman_noredir = unsafe { GetWindowLongPtrW(topology.progman, GWL_EXSTYLE) }
        & (WS_EX_NOREDIRECTIONBITMAP.0 as isize)
        != 0;
    let defview_layered = unsafe { GetWindowLongPtrW(topology.defview, GWL_EXSTYLE) }
        & (WS_EX_LAYERED.0 as isize)
        != 0;
    let covers = cover(topology.bounds, view)
        || ((is_rustyfiles_shell || is_winrust_shell) && {
            let mut prog_rect = RECT::default();
            unsafe { GetWindowRect(topology.progman, &mut prog_rect) }.is_ok()
                && cover(topology.bounds, prog_rect)
        });
    topology.raised = icon_owner == topology.progman
        && progman_noredir
        && defview_layered
        && covers
        && !is_winrust_shell;
    topology.icon_owner = icon_owner;
    let worker_raised_style = progman_noredir && !is_winrust_shell;
    let (mut worker, _, _) =
        find_worker(&topology, worker_raised_style, icon_owner, prepare_host)
            .unwrap_or((HWND::default(), 0, 0));
    // Bounded Explorer preparation, once per observed absence in a shell
    // incarnation, only in a host transaction.
    if !worker.0.is_null() {
        PREPARED_HWND.store(0, Ordering::Relaxed);
        PREPARED_BIRTH.store(0, Ordering::Relaxed);
        PREPARED_ATTEMPTS.store(0, Ordering::Relaxed);
    }
    let can_prepare = worker.0.is_null();
    let same_incarnation = PREPARED_HWND.load(Ordering::Relaxed) == topology.progman.0 as isize
        && PREPARED_BIRTH.load(Ordering::Relaxed) == topology.birth;
    let attempts = if same_incarnation {
        PREPARED_ATTEMPTS.load(Ordering::Relaxed)
    } else {
        0
    };
    if worker.0.is_null() && can_prepare && prepare_host && attempts < 3 {
        PREPARED_HWND.store(topology.progman.0 as isize, Ordering::Relaxed);
        PREPARED_BIRTH.store(topology.birth, Ordering::Relaxed);
        PREPARED_ATTEMPTS.store(attempts + 1, Ordering::Relaxed);
        unsafe {
            let _ = SendMessageTimeoutW(
                topology.progman,
                0x052C,
                WPARAM(0xD),
                LPARAM(1),
                SMTO_NORMAL | SMTO_ABORTIFHUNG,
                500,
                None,
            );
        }
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            let (found, _, _) =
                find_worker(&topology, worker_raised_style, icon_owner, true)
                    .unwrap_or((HWND::default(), 0, 0));
            if !found.0.is_null() {
                worker = found;
                break;
            }
        }
        if worker.0.is_null() {
            unsafe {
                let _ = SendMessageTimeoutW(
                    topology.progman,
                    0x052C,
                    WPARAM(0),
                    LPARAM(0),
                    SMTO_NORMAL | SMTO_ABORTIFHUNG,
                    500,
                    None,
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        return inspect_topology(false);
    }
    topology.wallpaper_window = worker;
    topology.backend = choose_host_backend(HostSignals {
        identity: true,
        unique: true,
        icons_visible: unsafe { IsWindowVisible(topology.defview) }.as_bool(),
        icons_cover: covers,
        direct_icons: icon_owner == topology.progman,
        raised: progman_noredir && (!is_rustyfiles_shell || defview_layered) && !is_winrust_shell,
        layered_icons: defview_layered,
        worker_behind: !worker.0.is_null(),
    });
    topology.host_parent = if topology.backend == HostBackend::RaisedProgman {
        topology.progman
    } else {
        worker
    };
    topology.shell_pending =
        topology.backend == HostBackend::Unsupported && (!covers || worker.0.is_null());
    topology.kind = match topology.backend {
        HostBackend::RaisedProgman => "RaisedDesktop",
        HostBackend::ClassicWorkerW => "ClassicDesktop",
        HostBackend::Unsupported => "UnknownDesktop",
    }
    .into();
    topology.reason = if topology.qualified() {
        "detected Explorer host structure"
    } else if worker.0.is_null() && !client_area_animations_enabled() {
        "Windows desktop animations are disabled; enable 'Animate controls and elements inside windows' in Performance Options (sysdm.cpl)"
    } else if !covers {
        "desktop icon layer does not cover virtual screen bounds"
    } else {
        "desktop host structure is not ready or unsupported"
    }
    .into();
    if !topology.shell_pending {
        topology.outputs = crate::mapping::inspect_output_mapping(&topology);
    }
    topology
}

#[derive(Clone, Copy)]
struct HostTag {
    controller: HWND,
    identity: OutputCallback,
}

unsafe extern "system" fn host_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let create = &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        // The identity is supplied by DesktopHost through a boxed tag.
        if !create.lpCreateParams.is_null() {
            let tag = &*(create.lpCreateParams as *const HostTag);
            let boxed = Box::into_raw(Box::new(*tag));
            SetWindowLongPtrW(window, GWLP_USERDATA, boxed as isize);
        }
    }
    if message == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    if message == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if message == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    if message == WM_NCDESTROY {
        let pointer = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut HostTag;
        if !pointer.is_null() {
            let tag = Box::from_raw(pointer);
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                Some(tag.controller),
                HOST_DESTROYED_MESSAGE,
                WPARAM(tag.identity.host as usize),
                LPARAM(tag.identity.topology as isize),
            );
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        }
    }
    DefWindowProcW(window, message, wparam, lparam)
}

#[derive(Default)]
pub struct DesktopHost {
    hwnd: HWND,
    identity: OutputCallback,
}

impl Drop for DesktopHost {
    fn drop(&mut self) {
        self.release();
    }
}

impl DesktopHost {
    pub fn window(&self) -> HWND {
        self.hwnd
    }

    pub fn identity(&self) -> OutputCallback {
        self.identity
    }

    pub fn reposition(&mut self, bounds: Rect) -> bool {
        if self.hwnd.0.is_null() || !unsafe { IsWindow(Some(self.hwnd)) }.as_bool() {
            return false;
        }
        let parent = match unsafe { GetParent(self.hwnd) } {
            Ok(p) if !p.0.is_null() => p,
            _ => return false,
        };
        let _dpi_guard = DpiContextGuard::push(window_dpi_awareness_context(parent));
        let physical = [
            POINT {
                x: bounds.left,
                y: bounds.top,
            },
            POINT {
                x: bounds.right - 1,
                y: bounds.bottom - 1,
            },
        ];
        let mut points = physical;
        let converted = physical_to_logical_point_for_per_monitor_dpi(Some(parent), &mut points[0])
            && physical_to_logical_point_for_per_monitor_dpi(Some(parent), &mut points[1])
            && {
            unsafe { SetLastError(WIN32_ERROR(0)) };
            let result = unsafe {
                windows::Win32::Graphics::Gdi::MapWindowPoints(None, Some(parent), &mut points)
            };
            result != 0 || crate::error::last_error() == 0
        };
        let (x, y, width, height) = if converted {
            (
                points[0].x,
                points[0].y,
                (points[1].x - points[0].x + 1).max(1),
                (points[1].y - points[0].y + 1).max(1),
            )
        } else {
            (
                bounds.left,
                bounds.top,
                (bounds.right - bounds.left).max(1),
                (bounds.bottom - bounds.top).max(1),
            )
        };
        unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
        .is_ok()
    }

    pub fn release(&mut self) {
        if !self.hwnd.0.is_null() && unsafe { IsWindow(Some(self.hwnd)) }.as_bool() {
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
        self.hwnd = HWND::default();
        self.identity = OutputCallback::default();
    }

    pub fn create(
        &mut self,
        topology: &Topology,
        controller: HWND,
        identity: OutputCallback,
    ) -> Result<()> {
        require(topology.outputs.len() == 1, "qualified single host mapping")?;
        self.create_output(topology, &topology.outputs[0], controller, identity)
    }

    pub fn create_output(
        &mut self,
        topology: &Topology,
        output: &OutputMapping,
        controller: HWND,
        identity: OutputCallback,
    ) -> Result<()> {
        require(
            self.hwnd.0.is_null() && topology.qualified() && output.supported,
            "qualified beta output host",
        )?;
        require(
            topology.outputs.iter().any(|item| item == output),
            "current output mapping",
        )?;
        let class = to_wide(HOST_CLASS);
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(host_proc),
            hInstance: unsafe {
                let module = GetModuleHandleW(None).map_err(|_| Error::new("host class"))?;
                HINSTANCE(module.0)
            },
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        let atom = unsafe { RegisterClassW(&window_class) };
        if atom == 0 && crate::error::last_error() != 1410 {
            return Err(crate::error::win32_error(
                "host class",
                crate::error::last_error(),
            ));
        }
        let window = {
            let _dpi_guard = DpiContextGuard::push(window_dpi_awareness_context(topology.host_parent));
            let physical = [
                POINT {
                    x: output.bounds.left,
                    y: output.bounds.top,
                },
                POINT {
                    x: output.bounds.right - 1,
                    y: output.bounds.bottom - 1,
                },
            ];
            let mut points = physical;
            let converted = physical_to_logical_point_for_per_monitor_dpi(
                Some(topology.host_parent),
                &mut points[0],
            ) && physical_to_logical_point_for_per_monitor_dpi(
                Some(topology.host_parent),
                &mut points[1],
            );
            let mapped = if converted {
                unsafe { SetLastError(WIN32_ERROR(0)) };
                let result = unsafe {
                    windows::Win32::Graphics::Gdi::MapWindowPoints(
                        None,
                        Some(topology.host_parent),
                        &mut points,
                    )
                };
                result != 0 || crate::error::last_error() == 0
            } else {
                false
            };
            let (wx, wy, ww, wh) = if mapped {
                (
                    points[0].x,
                    points[0].y,
                    (points[1].x - points[0].x + 1).max(1),
                    (points[1].y - points[0].y + 1).max(1),
                )
            } else {
                (
                    output.bounds.left,
                    output.bounds.top,
                    (output.bounds.right - output.bounds.left).max(1),
                    (output.bounds.bottom - output.bounds.top).max(1),
                )
            };
            let tag = HostTag {
                controller,
                identity,
            };
            let title = to_wide("Lite Wallpaper wallpaper");
            let module = unsafe { GetModuleHandleW(None).map_err(|_| Error::new("host class"))? };
            unsafe { SetLastError(WIN32_ERROR(0)) };
            unsafe {
                CreateWindowExW(
                    WS_EX_NOACTIVATE_TAG,
                    PCWSTR(class.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    WS_CHILD,
                    wx,
                    wy,
                    ww,
                    wh,
                    Some(topology.host_parent),
                    None,
                    Some(HINSTANCE(module.0)),
                    Some(&tag as *const HostTag as *const core::ffi::c_void),
                )
            }
            .unwrap_or_default()
        };
        if window.0.is_null() {
            return Err(crate::error::win32_error(
                "create mapped output host",
                crate::error::last_error(),
            ));
        }
        let destroy_failed = |hwnd: HWND| unsafe {
            let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut HostTag;
            if !ptr.is_null() {
                drop(Box::from_raw(ptr));
            }
            let _ = DestroyWindow(hwnd);
        };
        let geometry = {
            let _pmv2 = DpiContextGuard::push(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut actual = RECT::default();
            let mut client = RECT::default();
            let expected_w = (output.bounds.right - output.bounds.left).max(0);
            let expected_h = (output.bounds.bottom - output.bounds.top).max(0);
            unsafe { GetWindowRect(window, &mut actual) }.is_ok()
                && unsafe { GetClientRect(window, &mut client) }.is_ok()
                && (actual.left - output.bounds.left).abs() <= 4
                && (actual.top - output.bounds.top).abs() <= 4
                && ((actual.right - actual.left) - expected_w).abs() <= 4
                && ((actual.bottom - actual.top) - expected_h).abs() <= 4
                && ((client.right - client.left) - expected_w).abs() <= 4
                && ((client.bottom - client.top) - expected_h).abs() <= 4
        };
        if !geometry {
            destroy_failed(window);
            return Err(Error::new("unqualified output DPI/pixel conversion"));
        }
        if let Err(err) = hr(
            unsafe { SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA) },
            "host alpha",
        ) {
            destroy_failed(window);
            return Err(err);
        }
        let fresh = inspect_topology(false);
        let mapping_valid = fresh.qualified()
            && fresh.pid == topology.pid
            && fresh.birth == topology.birth
            && fresh.progman == topology.progman
            && fresh.defview == topology.defview
            && fresh.host_parent == topology.host_parent
            && fresh.wallpaper_window == topology.wallpaper_window
            && fresh.backend == topology.backend
            && fresh.outputs.iter().any(|item| item == output);
        if !mapping_valid {
            destroy_failed(window);
            return Err(Error::new("host output mapping before attach"));
        }
        let insert_after = if topology.backend == HostBackend::RaisedProgman {
            Some(topology.defview)
        } else {
            Some(HWND_BOTTOM)
        };
        let position = unsafe {
            SetWindowPos(
                window,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
            )
        };
        if position.is_err() {
            destroy_failed(window);
            return Err(crate::error::win32_error(
                "host z order",
                crate::error::last_error(),
            ));
        }
        let parent = unsafe { GetParent(window) }.ok();
        let z_behind_defview = topology.backend != HostBackend::RaisedProgman
            || is_behind_defview(window, topology.defview);
        let z_ok = parent == Some(topology.host_parent) && z_behind_defview;
        if !z_ok {
            destroy_failed(window);
            return Err(Error::new("mapped host behind icons"));
        }
        self.identity = identity;
        self.hwnd = window;
        Ok(())
    }

    pub fn ensure_attached(&self, topology: &Topology, expect_visible: bool) -> bool {
        if self.hwnd.0.is_null() || !unsafe { IsWindow(Some(self.hwnd)) }.as_bool() {
            return false;
        }
        if unsafe { GetParent(self.hwnd) }.ok() != Some(topology.host_parent) {
            return false;
        }
        if topology.backend == HostBackend::RaisedProgman
            && !is_behind_defview(self.hwnd, topology.defview)
            && (unsafe {
                SetWindowPos(
                    self.hwnd,
                    Some(topology.defview),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
                )
            }
            .is_err()
                || !is_behind_defview(self.hwnd, topology.defview))
        {
            return false;
        }
        if expect_visible && !unsafe { IsWindowVisible(self.hwnd) }.as_bool() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        true
    }
}

fn is_behind_defview(window: HWND, defview: HWND) -> bool {
    let mut cursor = unsafe { GetWindow(window, GW_HWNDPREV) }.ok();
    let mut hops = 0usize;
    while let Some(prev) = cursor.filter(|h| !h.0.is_null()) {
        if prev == defview {
            return true;
        }
        if class_name(prev) != HOST_CLASS || hops >= 16 {
            break;
        }
        hops += 1;
        cursor = unsafe { GetWindow(prev, GW_HWNDPREV) }.ok();
    }
    false
}

const WS_EX_NOACTIVATE_TAG: WINDOW_EX_STYLE = WINDOW_EX_STYLE(
    windows::Win32::UI::WindowsAndMessaging::WS_EX_NOACTIVATE.0
        | WS_EX_LAYERED.0
        | WS_EX_TRANSPARENT.0,
);

#[derive(Debug, Clone, Copy, Default)]
pub struct ForegroundObservation {
    pub valid: bool,
    pub fullscreen: bool,
    pub maximized: bool,
    pub zoomed: bool,
    pub placement_maximized: bool,
    pub frame: RECT,
    pub monitor: RECT,
    pub work: RECT,
}

impl ForegroundObservation {
    pub fn inhibits(&self) -> bool {
        self.valid && (self.fullscreen || self.maximized)
    }
}

/// Identifies non-interactive or third-party desktop shell overlays (such as
/// RustyFiles Desktop Mode cover windows and corner patches) that sit directly
/// above the wallpaper and must never count as foreground/covering user apps.
pub fn is_desktop_shell_overlay(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let prop = unsafe { GetPropW(hwnd, windows::core::w!("rustyfiles.DesktopCover")) };
    if !prop.0.is_null() {
        return true;
    }
    let mut buffer = [0u16; 64];
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
    if length <= 0 {
        return false;
    }
    let slice = &buffer[..length as usize];
    const CORNER_PATCH: &[u8] = b"rustyfiles.CornerPatch";
    slice.len() == CORNER_PATCH.len()
        && slice
            .iter()
            .zip(CORNER_PATCH)
            .all(|(&w, &b)| w == u16::from(b))
}

pub(crate) fn is_non_app_toolwindow(extended: isize) -> bool {
    extended & (WS_EX_TOOLWINDOW.0 as isize) != 0 && extended & (WS_EX_APPWINDOW.0 as isize) == 0
}

fn supported_shell_process(image_path: &str) -> Option<&'static str> {
    let file = std::path::Path::new(image_path)
        .file_name()
        .map(|value| value.to_string_lossy())
        .unwrap_or_default();
    if eq_ignore_case(file.as_ref(), "explorer.exe") {
        Some("explorer.exe")
    } else if eq_ignore_case(file.as_ref(), "rustyfiles.exe") {
        Some("rustyfiles.exe")
    } else if eq_ignore_case(file.as_ref(), "rust-explorer.exe") {
        Some("rust-explorer.exe")
    } else {
        None
    }
}

pub fn observe_foreground(window: HWND, bounds: RECT, runtime_pid: u32) -> ForegroundObservation {
    let mut result = ForegroundObservation::default();
    if window.0.is_null()
        || !unsafe { IsWindow(Some(window)) }.as_bool()
        || !unsafe { IsWindowVisible(window) }.as_bool()
        || unsafe { IsIconic(window) }.as_bool()
    {
        return result;
    }
    let mut pid = 0u32;
    let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    if thread == 0 || pid == 0 || pid == runtime_pid {
        return result;
    }
    if is_desktop_shell_overlay(window) {
        return result;
    }
    let class = class_name(window);
    const EXCLUDED: [&str; 15] = [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "SHELLDLL_DefView",
        "LiteWallpaperControl",
        "QuietWallProductionHost",
        "QuietWallRuntimeController",
        "#32768",
        "tooltips_class32",
        "Windows.UI.Core.CoreWindow",
        "XamlExplorerHostIslandWindow",
        "MultitaskingViewFrame",
        "Shell_LightDismissOverlay",
        "topbar",
    ];
    if EXCLUDED.contains(&class.as_str()) {
        return result;
    }
    let extended = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) };
    if extended & (WS_EX_TRANSPARENT.0 as isize) != 0 || is_non_app_toolwindow(extended) {
        return result;
    }
    let mut cloaked = 0u32;
    if unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        )
    }
    .is_err()
        || cloaked != 0
    {
        return result;
    }
    let dpi_context = set_thread_dpi_awareness_context(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let mut frame = RECT::default();
    let frame_ok = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut frame as *mut _ as *mut core::ffi::c_void,
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .is_ok()
        && valid_rect(frame);
    if !frame_ok && unsafe { GetWindowRect(window, &mut frame) }.is_err() {
        if !dpi_context.0.is_null() {
            let _ = set_thread_dpi_awareness_context(dpi_context);
        }
        return result;
    }
    let monitor_handle = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONULL) };
    let mut monitor = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if monitor_handle.0.is_null()
        || !unsafe { GetMonitorInfoW(monitor_handle, &mut monitor) }.as_bool()
    {
        if !dpi_context.0.is_null() {
            let _ = set_thread_dpi_awareness_context(dpi_context);
        }
        return result;
    }
    let mut placement = windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT {
        length: std::mem::size_of::<windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT>()
            as u32,
        ..Default::default()
    };
    let placement_ok = unsafe { GetWindowPlacement(window, &mut placement) }.is_ok()
        && placement.showCmd == SW_SHOWMAXIMIZED.0 as u32;
    let zoomed = unsafe { IsZoomed(window) }.as_bool();
    let mut final_pid = 0u32;
    let final_thread = unsafe { GetWindowThreadProcessId(window, Some(&mut final_pid)) };
    result.valid = final_thread == thread
        && final_pid == pid
        && unsafe { IsWindowVisible(window) }.as_bool()
        && !unsafe { IsIconic(window) }.as_bool();
    result.placement_maximized = placement_ok;
    result.zoomed = zoomed;
    result.frame = frame;
    result.monitor = monitor.rcMonitor;
    result.work = monitor.rcWork;
    let to_rect = |value: RECT| Rect::new(value.left, value.top, value.right, value.bottom);
    let dpi = dpi_for_window(window);
    let tolerance = std::cmp::max(2, (4 * dpi as i32 + 48) / 96);
    let geometry = geometry(
        to_rect(frame),
        to_rect(bounds),
        to_rect(monitor.rcMonitor),
        to_rect(monitor.rcWork),
        zoomed || placement_ok,
        tolerance,
    );
    result.fullscreen = geometry.fullscreen;
    result.maximized = geometry.maximized;
    if !dpi_context.0.is_null() {
        let _ = set_thread_dpi_awareness_context(dpi_context);
    }
    result
}

pub fn foreground_fullscreen(window: HWND, bounds: RECT, runtime_pid: u32) -> bool {
    observe_foreground(window, bounds, runtime_pid).inhibits()
}

pub fn is_remote_session() -> bool {
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

/// The class/proc used by the UI process, exported so the runtime's foreground
/// filter and the control app cannot drift.
pub const CONTROL_CLASS: &str = "LiteWallpaperControl";
pub const CONTROLLER_CLASS: &str = "QuietWallRuntimeController";

#[cfg(test)]
mod tests {
    use super::{
        cover, is_desktop_shell_overlay, is_non_app_toolwindow, select_desktop_progman,
        supported_shell_process, ProgmanCandidate,
    };
    use litewall_core::coverage::Rect;
    use windows::Win32::Foundation::{HANDLE, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, RemovePropW, SetPropW, HWND_MESSAGE, WINDOW_EX_STYLE,
        WINDOW_STYLE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };

    #[test]
    fn cover_tolerance_handles_mixed_dpi_rounding() {
        let bounds = Rect::new(0, 0, 3840, 2160);
        assert!(cover(
            bounds,
            RECT {
                left: 8,
                top: 8,
                right: 3832,
                bottom: 2152,
            }
        ));
        assert!(!cover(
            bounds,
            RECT {
                left: 9,
                top: 0,
                right: 3840,
                bottom: 2160,
            }
        ));
        assert!(!cover(
            bounds,
            RECT {
                left: 0,
                top: 0,
                right: 3831,
                bottom: 2160,
            }
        ));
    }

    #[test]
    fn supported_shell_process_accepts_explorer_rustyfiles_and_winrust() {
        assert_eq!(
            supported_shell_process(r"C:\Windows\explorer.exe"),
            Some("explorer.exe")
        );
        assert_eq!(
            supported_shell_process(r"C:\Program Files\RustyFiles\RustyFiles.EXE"),
            Some("rustyfiles.exe")
        );
        assert_eq!(
            supported_shell_process(r"C:\Users\dev\WinRust\rust-explorer.exe"),
            Some("rust-explorer.exe")
        );
        assert_eq!(supported_shell_process(r"C:\Windows\System32\cmd.exe"), None);
        assert_eq!(supported_shell_process(""), None);
    }

    #[test]
    fn select_desktop_progman_handles_single_overlay_hidden_and_ambiguous_shells() {
        let explorer = ProgmanCandidate {
            shell_kind: Some("explorer.exe"),
            visible: true,
            covers: true,
            is_rs_desktop: false,
        };
        let winrust_active = ProgmanCandidate {
            shell_kind: Some("rust-explorer.exe"),
            visible: true,
            covers: true,
            is_rs_desktop: true,
        };
        let winrust_hidden = ProgmanCandidate {
            shell_kind: Some("rust-explorer.exe"),
            visible: false,
            covers: true,
            is_rs_desktop: true,
        };
        let unknown = ProgmanCandidate {
            shell_kind: None,
            visible: true,
            covers: true,
            is_rs_desktop: false,
        };

        assert_eq!(select_desktop_progman(&[]), None);
        assert_eq!(select_desktop_progman(&[explorer]), Some(0));
        assert_eq!(select_desktop_progman(&[winrust_active]), Some(0));
        assert_eq!(select_desktop_progman(&[unknown]), None);
        // WinRust --overlay running alongside explorer.exe selects rs-desktop.
        assert_eq!(select_desktop_progman(&[explorer, winrust_active]), Some(1));
        // Hidden rs-desktop falls back to explorer.exe.
        assert_eq!(select_desktop_progman(&[explorer, winrust_hidden]), Some(0));
        // Ambiguous duplicate shells return None.
        assert_eq!(select_desktop_progman(&[explorer, explorer]), None);
        assert_eq!(
            select_desktop_progman(&[winrust_active, winrust_active]),
            None
        );
    }

    #[test]
    fn is_non_app_toolwindow_filters_unowned_toolwindows_only() {
        assert!(is_non_app_toolwindow(WS_EX_TOOLWINDOW.0 as isize));
        assert!(!is_non_app_toolwindow(
            (WS_EX_TOOLWINDOW.0 | WS_EX_APPWINDOW.0) as isize
        ));
        assert!(!is_non_app_toolwindow(0));
    }

    #[test]
    fn is_desktop_shell_overlay_detects_rustyfiles_desktop_cover_prop() {
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                windows::core::w!("STATIC"),
                windows::core::w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .expect("message-only test window");
        assert!(!is_desktop_shell_overlay(hwnd));
        unsafe {
            SetPropW(
                hwnd,
                windows::core::w!("rustyfiles.DesktopCover"),
                Some(HANDLE(std::ptr::dangling_mut::<core::ffi::c_void>())),
            )
        }
        .expect("set desktop cover property");
        assert!(is_desktop_shell_overlay(hwnd));
        let _ = unsafe { RemovePropW(hwnd, windows::core::w!("rustyfiles.DesktopCover")) };
        let _ = unsafe { DestroyWindow(hwnd) };
    }
}
