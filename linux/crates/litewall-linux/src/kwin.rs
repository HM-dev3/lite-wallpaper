//! KWin window state observation (Wayland+X11 KWin D-Bus script + X11 EWMH fallback)
//! and per-screen pause/release policy evaluation.

use litewall_core::coverage::Rect;
use litewall_core::output_policy::{output_policy, OutputPolicyDecision, PolicyObservation};
use litewall_core::settings::{matches_pause_app_linux, BehaviorSettings};
use litewall_core::{Error, Json, Result};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::sync::Mutex;

pub const KWIN_SCRIPT_PLUGIN_NAME: &str = "com.hasib.litewallpaper.watcher";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowStateReport {
    pub screen: String,
    pub fullscreen: bool,
    pub covered: bool,
    pub focused_app: String,
    pub visible_apps: Vec<String>,
    pub any_window_focused: bool,
}

pub fn parse_watcher_report(raw: &str) -> Result<WindowStateReport> {
    let obj = Json::parse(raw)?;
    Ok(WindowStateReport {
        screen: obj.str_field("screen").unwrap_or("*").to_string(),
        fullscreen: obj.bool_field("fullscreen").unwrap_or(false),
        covered: obj.bool_field("covered").unwrap_or(false),
        focused_app: obj.str_field("focused_app").unwrap_or("").to_string(),
        visible_apps: obj
            .array_field("visible_apps")
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
        any_window_focused: obj.bool_field("any_window_focused").unwrap_or(false),
    })
}

pub fn evaluate_screen_policy(
    behavior: &BehaviorSettings,
    report: &WindowStateReport,
    conserving: bool,
) -> (OutputPolicyDecision, bool, bool) {
    let app_rule = (!report.focused_app.is_empty()
        && matches_pause_app_linux(&behavior.pause_apps, &report.focused_app))
        || report
            .visible_apps
            .iter()
            .any(|app| matches_pause_app_linux(&behavior.pause_apps, app));
    let mut dec = output_policy(
        behavior,
        &PolicyObservation {
            fullscreen: report.fullscreen,
            focused: report.any_window_focused && !report.fullscreen,
            conserving,
            app_rule,
        },
    );
    if report.covered && behavior.covered != "keep" {
        dec.local |= litewall_core::policy::DESKTOP_COVERED;
    }
    (dec, app_rule, report.covered && behavior.covered != "keep")
}

struct WatcherInterface {
    tx: Sender<WindowStateReport>,
    last_raw: Arc<Mutex<String>>,
}

#[zbus::interface(name = "com.hasib.LiteWallpaper.Watcher")]
impl WatcherInterface {
    fn report_state(&self, payload: String) {
        {
            let mut guard = self.last_raw.lock().unwrap();
            if *guard == payload {
                return;
            }
            *guard = payload.clone();
        }
        if let Ok(report) = parse_watcher_report(&payload) {
            let _ = self.tx.send(report);
        }
    }
}

pub struct KWinWatcherService {
    _conn: zbus::blocking::Connection,
    loaded_script_id: Option<i32>,
}

impl KWinWatcherService {
    pub fn start(tx: Sender<WindowStateReport>, script_path: Option<&Path>) -> Result<Self> {
        let iface = WatcherInterface {
            tx,
            last_raw: Arc::new(Mutex::new(String::new())),
        };
        let conn = zbus::blocking::connection::Builder::session()
            .map_err(|e| Error::new(format!("D-Bus watcher builder: {e}")))?
            .name("com.hasib.LiteWallpaper")
            .map_err(|e| Error::new(format!("D-Bus name com.hasib.LiteWallpaper: {e}")))?
            .serve_at("/Watcher", iface)
            .map_err(|e| Error::new(format!("D-Bus serve /Watcher: {e}")))?
            .build()
            .map_err(|e| Error::new(format!("D-Bus connection build: {e}")))?;

        let loaded_script_id = script_path.and_then(|p| load_kwin_script(&conn, p).ok());
        Ok(Self {
            _conn: conn,
            loaded_script_id,
        })
    }

    pub fn script_active(&self) -> bool {
        self.loaded_script_id.is_some()
    }
}

impl Drop for KWinWatcherService {
    fn drop(&mut self) {
        if let Some(id) = self.loaded_script_id.take() {
            let _ = unload_kwin_script(id);
        }
    }
}

fn load_kwin_script(conn: &zbus::blocking::Connection, script_file: &Path) -> Result<i32> {
    if !script_file.is_file() {
        return Err(Error::new("KWin watcher script file missing"));
    }
    let scripting = zbus::blocking::Proxy::new(
        conn,
        "org.kde.KWin",
        "/Scripting",
        "org.kde.kwin.Scripting",
    )
    .map_err(|e| Error::new(format!("KWin Scripting proxy: {e}")))?;
    let _ = scripting.call::<_, _, bool>("unloadScript", &(KWIN_SCRIPT_PLUGIN_NAME,));
    let id: i32 = scripting
        .call(
            "loadScript",
            &(
                script_file.to_string_lossy().as_ref(),
                KWIN_SCRIPT_PLUGIN_NAME,
            ),
        )
        .map_err(|e| Error::new(format!("KWin loadScript: {e}")))?;
    if id >= 0 {
        let mut started = false;
        // KWin 6 exposes scripts at /Scripting/Script<id>; KWin 5 used /<id>.
        for obj_path in [format!("/Scripting/Script{id}"), format!("/{id}")] {
            if let Ok(script_proxy) = zbus::blocking::Proxy::new(
                conn,
                "org.kde.KWin",
                obj_path.as_str(),
                "org.kde.kwin.Script",
            ) {
                if script_proxy.call::<_, _, ()>("run", &()).is_ok() {
                    started = true;
                    break;
                }
            }
        }
        if !started {
            return Err(Error::new(format!(
                "KWin script {id} loaded but could not invoke org.kde.kwin.Script.run"
            )));
        }
    }
    Ok(id)
}

fn unload_kwin_script(_id: i32) -> Result<()> {
    let conn = zbus::blocking::Connection::session()
        .map_err(|e| Error::new(format!("D-Bus session: {e}")))?;
    let scripting = zbus::blocking::Proxy::new(
        &conn,
        "org.kde.KWin",
        "/Scripting",
        "org.kde.kwin.Scripting",
    )
    .map_err(|e| Error::new(format!("KWin Scripting proxy: {e}")))?;
    let _ = scripting.call::<_, _, bool>("unloadScript", &(KWIN_SCRIPT_PLUGIN_NAME,));
    Ok(())
}

/// Reads a window's process name from `_NET_WM_PID` or its X11 `WM_CLASS`.
fn read_x11_window_app<C: x11rb::connection::Connection>(
    conn: &C,
    pid_atom: u32,
    win: u32,
) -> Option<String> {
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

    if let Ok(Ok(prop)) = conn
        .get_property(false, win, pid_atom, 0u32, 0, 1)
        .map(|c| c.reply())
    {
        if let Some(pid) = prop.value32().and_then(|mut it| it.next()) {
            if let Ok(comm) = std::fs::read_to_string(format!("/proc/{pid}/comm")) {
                let name = comm.trim();
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
    }
    if let Ok(Ok(prop)) = conn
        .get_property(false, win, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 128)
        .map(|c| c.reply())
    {
        if let Some(first) = prop.value.split(|&b| b == 0).next() {
            if let Ok(cls) = std::str::from_utf8(first) {
                let cls = cls.trim();
                if !cls.is_empty() {
                    return Some(cls.to_string());
                }
            }
        }
    }
    None
}

/// X11 EWMH fallback observer when KWin Scripting is unavailable (e.g. non-KWin X11 WM
/// or standalone integration test harness).
pub fn observe_x11_windows(display_bounds: Rect) -> Result<WindowStateReport> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::ConnectionExt as _;

    let (conn, screen_num) =
        x11rb::connect(None).map_err(|e| Error::new(format!("X11 connect: {e}")))?;
    let root = conn.setup().roots[screen_num].root;

    let atom = |name: &[u8]| -> Result<u32> {
        conn.intern_atom(false, name)
            .map_err(|e| Error::new(format!("X11 atom: {e}")))?
            .reply()
            .map(|r| r.atom)
            .map_err(|e| Error::new(format!("X11 atom reply: {e}")))
    };

    let active_atom = atom(b"_NET_ACTIVE_WINDOW")?;
    let wm_state_atom = atom(b"_NET_WM_STATE")?;
    let fs_atom = atom(b"_NET_WM_STATE_FULLSCREEN")?;
    let max_h_atom = atom(b"_NET_WM_STATE_MAXIMIZED_HORZ")?;
    let max_v_atom = atom(b"_NET_WM_STATE_MAXIMIZED_VERT")?;
    let hidden_atom = atom(b"_NET_WM_STATE_HIDDEN")?;
    let pid_atom = atom(b"_NET_WM_PID")?;
    let client_list_atom = atom(b"_NET_CLIENT_LIST")?;
    let desktop_type_atom = atom(b"_NET_WM_WINDOW_TYPE_DESKTOP")?;
    let dock_type_atom = atom(b"_NET_WM_WINDOW_TYPE_DOCK")?;
    let win_type_atom = atom(b"_NET_WM_WINDOW_TYPE")?;

    let active_win = conn
        .get_property(false, root, active_atom, 0u32, 0, 1)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut it| it.next()))
        .unwrap_or(0);

    let mut report = WindowStateReport {
        screen: "*".into(),
        ..Default::default()
    };

    if active_win != 0 && active_win != root {
        let mut ignored_type = false;
        if let Ok(Ok(prop)) = conn
            .get_property(false, active_win, win_type_atom, 0u32, 0, 8)
            .map(|c| c.reply())
        {
            if let Some(vals) = prop.value32() {
                for v in vals {
                    if v == desktop_type_atom || v == dock_type_atom {
                        ignored_type = true;
                    }
                }
            }
        }
        if !ignored_type {
            report.any_window_focused = true;
            if let Some(app) = read_x11_window_app(&conn, pid_atom, active_win) {
                report.focused_app = app;
            }
        }
    }

    let clients: Vec<u32> = conn
        .get_property(false, root, client_list_atom, 0u32, 0, 128)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().map(|it| it.collect()))
        .unwrap_or_default();

    let display_area = i64::from((display_bounds.right - display_bounds.left).max(1))
        * i64::from((display_bounds.bottom - display_bounds.top).max(1));

    for win in clients {
        if let Ok(attr) = conn.get_window_attributes(win).map(|c| c.reply()) {
            let Ok(attr) = attr else { continue };
            if attr.map_state != x11rb::protocol::xproto::MapState::VIEWABLE {
                continue;
            }
        }
        let types: BTreeSet<u32> = conn
            .get_property(false, win, win_type_atom, 0u32, 0, 8)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|it| it.collect()))
            .unwrap_or_default();
        if types.contains(&desktop_type_atom) || types.contains(&dock_type_atom) {
            continue;
        }
        let states: BTreeSet<u32> = conn
            .get_property(false, win, wm_state_atom, 0u32, 0, 16)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|it| it.collect()))
            .unwrap_or_default();
        if states.contains(&hidden_atom) {
            continue;
        }
        if let Some(app) = read_x11_window_app(&conn, pid_atom, win) {
            if !report.visible_apps.contains(&app) {
                report.visible_apps.push(app);
            }
        }
        if states.contains(&fs_atom) || (states.contains(&max_h_atom) && states.contains(&max_v_atom))
        {
            report.fullscreen = true;
            report.covered = true;
            continue;
        }
        if let Ok(Ok(g)) = conn.get_geometry(win).map(|c| c.reply()) {
            let win_area = i64::from(g.width) * i64::from(g.height);
            if win_area * 100 >= display_area * 85 {
                report.covered = true;
            }
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kwin_report_and_evaluates_policies() {
        let json = r#"{"screen":"DP-1","fullscreen":false,"covered":true,"focused_app":"obs","any_window_focused":true}"#;
        let report = parse_watcher_report(json).unwrap();
        assert_eq!(report.screen, "DP-1");
        assert!(report.covered);
        assert_eq!(report.focused_app, "obs");

        let mut behavior = BehaviorSettings::default();
        behavior.pause_apps = vec!["obs64.exe".into()];
        let (dec, app_rule, covered) = evaluate_screen_policy(&behavior, &report, false);
        assert!(app_rule);
        assert!(covered);
        assert_ne!(dec.local & litewall_core::policy::APP_RULE, 0);
        assert_ne!(dec.local & litewall_core::policy::DESKTOP_COVERED, 0);

        let visible_json = r#"{"screen":"screen","fullscreen":false,"covered":false,"focused_app":"","visible_apps":["xclock"],"any_window_focused":false}"#;
        let visible_report = parse_watcher_report(visible_json).unwrap();
        let mut clock_behavior = BehaviorSettings::default();
        clock_behavior.pause_apps = vec!["xclock.exe".into()];
        let (clock_dec, clock_rule, _) =
            evaluate_screen_policy(&clock_behavior, &visible_report, false);
        assert!(clock_rule);
        assert_ne!(clock_dec.local & litewall_core::policy::APP_RULE, 0);
    }
}
