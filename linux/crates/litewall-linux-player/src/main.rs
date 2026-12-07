//! X11 desktop-window fallback wallpaper player backed by `mpv --wid`.
//! Used on non-Plasma X11 sessions or Plasma setups without QML plugin access.

use litewall_core::{Error, Json, Result};
use litewall_linux::{fileio, paths, topology};
use std::fs;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt, CreateWindowAux,
    EventMask, PropMode, StackMode, WindowClass,
};
use x11rb::COPY_DEPTH_FROM_PARENT;

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_signal(_sig: libc::c_int) {
    STOP_REQUESTED.store(true, Ordering::Release);
}

fn install_signal_handlers() {
    unsafe {
        libc::signal(libc::SIGINT, handle_signal as *const () as libc::sighandler_t);
        libc::signal(
            libc::SIGTERM,
            handle_signal as *const () as libc::sighandler_t,
        );
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliArgs {
    state_file: PathBuf,
    monitor: Option<String>,
    windowed: bool,
    run_for: Option<u32>,
    help: bool,
}

fn parse_args(args: &[String]) -> Result<CliArgs> {
    let mut parsed = CliArgs {
        state_file: paths::state_file().unwrap_or_else(|_| PathBuf::from("/tmp/wallpaper-state.json")),
        monitor: None,
        windowed: false,
        run_for: None,
        help: false,
    };
    let mut idx = 0usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--help" | "-h" => parsed.help = true,
            "--windowed" => parsed.windowed = true,
            "--state-file" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| Error::new("missing value for --state-file"))?;
                parsed.state_file = PathBuf::from(val);
            }
            "--monitor" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| Error::new("missing value for --monitor"))?;
                parsed.monitor = Some(val.clone());
            }
            "--run-for" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| Error::new("missing value for --run-for"))?;
                let secs: u32 = val
                    .parse()
                    .map_err(|_| Error::new("invalid --run-for seconds"))?;
                parsed.run_for = Some(secs.min(86400));
            }
            other => {
                return Err(Error::new(format!("unknown argument: {other}")));
            }
        }
        idx += 1;
    }
    Ok(parsed)
}

#[derive(Debug, Clone, PartialEq)]
struct PlayerOutput {
    monitor: String,
    primary: bool,
    kind: String,
    path: String,
    fit: String,
    paused: bool,
    released: bool,
    speed: f64,
    brightness: i32,
    contrast: i32,
    saturation: i32,
    hue: i32,
    sharpness: i32,
    muted: bool,
    volume: i32,
    span_x: f64,
    span_y: f64,
    span_w: f64,
    span_h: f64,
}

impl Default for PlayerOutput {
    fn default() -> Self {
        Self {
            monitor: String::new(),
            primary: false,
            kind: "image".into(),
            path: String::new(),
            fit: "fill".into(),
            paused: false,
            released: false,
            speed: 1.0,
            brightness: 0,
            contrast: 0,
            saturation: 0,
            hue: 0,
            sharpness: 0,
            muted: true,
            volume: 50,
            span_x: 0.0,
            span_y: 0.0,
            span_w: 1.0,
            span_h: 1.0,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct PlayerState {
    active: bool,
    monitor_mode: String,
    outputs: Vec<PlayerOutput>,
}

fn parse_player_state(doc: &Json) -> PlayerState {
    let active = doc.bool_field("active").unwrap_or(false);
    let monitor_mode = doc
        .str_field("monitor_mode")
        .unwrap_or("per-monitor")
        .to_string();
    let mut outputs = Vec::new();
    if let Some(arr) = doc.get("outputs").and_then(Json::as_array) {
        for item in arr {
            let span = item.get("span");
            let mut out = PlayerOutput {
                monitor: item.str_field("monitor").unwrap_or("").to_string(),
                primary: item.bool_field("primary").unwrap_or(false),
                kind: item.str_field("kind").unwrap_or("image").to_string(),
                path: item.str_field("path").unwrap_or("").to_string(),
                fit: item.str_field("fit").unwrap_or("fill").to_string(),
                paused: item.bool_field("paused").unwrap_or(false),
                released: item.bool_field("released").unwrap_or(false),
                speed: item
                    .get("speed")
                    .and_then(Json::as_f64)
                    .unwrap_or(1.0)
                    .clamp(0.25, 4.0),
                brightness: item.get("brightness").and_then(Json::as_f64).unwrap_or(0.0) as i32,
                contrast: item.get("contrast").and_then(Json::as_f64).unwrap_or(0.0) as i32,
                saturation: item.get("saturation").and_then(Json::as_f64).unwrap_or(0.0) as i32,
                hue: item.get("hue").and_then(Json::as_f64).unwrap_or(0.0) as i32,
                sharpness: item.get("sharpness").and_then(Json::as_f64).unwrap_or(0.0) as i32,
                muted: item.bool_field("muted").unwrap_or(true),
                volume: item.get("volume").and_then(Json::as_f64).unwrap_or(50.0) as i32,
                span_x: span
                    .and_then(|s| s.get("x"))
                    .and_then(Json::as_f64)
                    .unwrap_or(0.0),
                span_y: span
                    .and_then(|s| s.get("y"))
                    .and_then(Json::as_f64)
                    .unwrap_or(0.0),
                span_w: span
                    .and_then(|s| s.get("w"))
                    .and_then(Json::as_f64)
                    .unwrap_or(1.0),
                span_h: span
                    .and_then(|s| s.get("h"))
                    .and_then(Json::as_f64)
                    .unwrap_or(1.0),
            };
            if out.kind == "image" {
                out.paused = true;
            }
            outputs.push(out);
        }
    }
    PlayerState {
        active,
        monitor_mode,
        outputs,
    }
}

fn select_output_entry<'a>(
    state: &'a PlayerState,
    target_monitor: Option<&str>,
) -> Option<&'a PlayerOutput> {
    if !state.active || state.outputs.is_empty() {
        return None;
    }
    if let Some(needle) = target_monitor {
        if let Some(found) = state
            .outputs
            .iter()
            .find(|o| o.monitor.eq_ignore_ascii_case(needle))
        {
            return Some(found);
        }
        if matches!(
            state.monitor_mode.as_str(),
            "duplicate" | "same" | "span"
        ) {
            return state.outputs.first();
        }
    }
    state
        .outputs
        .iter()
        .find(|o| o.primary)
        .or_else(|| state.outputs.first())
}

fn is_full_span(out: &PlayerOutput) -> bool {
    (out.span_x - 0.0).abs() < 0.0005
        && (out.span_y - 0.0).abs() < 0.0005
        && (out.span_w - 1.0).abs() < 0.0005
        && (out.span_h - 1.0).abs() < 0.0005
}

fn crop_filter_string(out: &PlayerOutput) -> String {
    if is_full_span(out) {
        return String::new();
    }
    let x = out.span_x.clamp(0.0, 0.99);
    let y = out.span_y.clamp(0.0, 0.99);
    let w = out.span_w.clamp(0.01, 1.0 - x);
    let h = out.span_h.clamp(0.01, 1.0 - y);
    format!("crop=iw*{w:.6}:ih*{h:.6}:iw*{x:.6}:ih*{y:.6}")
}

fn fit_mpv_flags(fit: &str) -> (&'static str, &'static str, &'static str) {
    match fit {
        "stretch" => ("no", "0.0", "no"),
        "fit" => ("yes", "0.0", "no"),
        "center" => ("yes", "0.0", "yes"),
        _ => ("yes", "1.0", "no"),
    }
}

fn build_mpv_args(wid: u32, ipc_sock: &Path, out: &PlayerOutput, gpu_mode: bool) -> Vec<String> {
    let (keepaspect, panscan, unscaled) = fit_mpv_flags(&out.fit);
    let mut args = vec![
        format!("--wid={wid}"),
        format!("--input-ipc-server={}", ipc_sock.display()),
        "--no-config".into(),
        "--load-scripts=no".into(),
        "--no-osc".into(),
        "--no-osd-bar".into(),
        "--osd-level=0".into(),
        "--no-input-default-bindings".into(),
        "--input-vo-keyboard=no".into(),
        "--terminal=no".into(),
        "--ytdl=no".into(),
        "--idle=yes".into(),
        "--loop-file=inf".into(),
        "--image-display-duration=inf".into(),
        "--cache=no".into(),
        "--demuxer-max-bytes=33554432".into(),
        "--msg-level=all=warn".into(),
    ];
    if gpu_mode {
        args.push("--vo=gpu".into());
        args.push("--gpu-context=x11egl".into());
        args.push("--hwdec=auto-safe".into());
    } else {
        args.push("--vo=x11".into());
        args.push("--hwdec=no".into());
    }
    args.push(format!("--keepaspect={keepaspect}"));
    args.push(format!("--panscan={panscan}"));
    args.push(format!("--video-unscaled={unscaled}"));
    args.push(format!(
        "--pause={}",
        if out.paused { "yes" } else { "no" }
    ));
    args.push(format!("--mute={}", if out.muted { "yes" } else { "no" }));
    args.push(format!("--volume={}", out.volume.clamp(0, 100)));
    args.push(format!("--speed={:.3}", out.speed));
    args.push(format!(
        "--brightness={}",
        out.brightness.clamp(-100, 100)
    ));
    args.push(format!("--contrast={}", out.contrast.clamp(-100, 100)));
    args.push(format!(
        "--saturation={}",
        out.saturation.clamp(-100, 100)
    ));
    args.push(format!("--hue={}", out.hue.clamp(-100, 100)));
    args.push(format!(
        "--sharpen={:.2}",
        f64::from(out.sharpness.clamp(0, 100)) / 25.0
    ));
    let vf = crop_filter_string(out);
    if !vf.is_empty() {
        args.push(format!("--vf={vf}"));
    }
    if !out.path.is_empty() {
        args.push(out.path.clone());
    }
    args
}

fn mpv_set_prop_cmd(name: &str, value: Json) -> String {
    let mut cmd = Json::array();
    cmd.push("set_property").push(name).push(value);
    let mut root = Json::object();
    root.set("command", cmd);
    let mut s = root.dump();
    s.push('\n');
    s
}

fn build_ipc_diff_commands(prev: &PlayerOutput, next: &PlayerOutput) -> Vec<String> {
    let mut cmds = Vec::new();
    if prev.path != next.path && !next.path.is_empty() {
        let mut cmd = Json::array();
        cmd.push("loadfile")
            .push(next.path.as_str())
            .push("replace");
        let mut root = Json::object();
        root.set("command", cmd);
        let mut s = root.dump();
        s.push('\n');
        cmds.push(s);
    }
    if prev.paused != next.paused {
        cmds.push(mpv_set_prop_cmd("pause", Json::Bool(next.paused)));
    }
    if prev.muted != next.muted {
        cmds.push(mpv_set_prop_cmd("mute", Json::Bool(next.muted)));
    }
    if prev.volume != next.volume {
        cmds.push(mpv_set_prop_cmd(
            "volume",
            Json::Number(f64::from(next.volume.clamp(0, 100))),
        ));
    }
    if (prev.speed - next.speed).abs() > 0.001 {
        cmds.push(mpv_set_prop_cmd("speed", Json::Number(next.speed)));
    }
    if prev.brightness != next.brightness {
        cmds.push(mpv_set_prop_cmd(
            "brightness",
            Json::Number(f64::from(next.brightness)),
        ));
    }
    if prev.contrast != next.contrast {
        cmds.push(mpv_set_prop_cmd(
            "contrast",
            Json::Number(f64::from(next.contrast)),
        ));
    }
    if prev.saturation != next.saturation {
        cmds.push(mpv_set_prop_cmd(
            "saturation",
            Json::Number(f64::from(next.saturation)),
        ));
    }
    if prev.hue != next.hue {
        cmds.push(mpv_set_prop_cmd("hue", Json::Number(f64::from(next.hue))));
    }
    if prev.sharpness != next.sharpness {
        cmds.push(mpv_set_prop_cmd(
            "sharpen",
            Json::Number(f64::from(next.sharpness.clamp(0, 100)) / 25.0),
        ));
    }
    if prev.fit != next.fit {
        let (keepaspect, panscan, unscaled) = fit_mpv_flags(&next.fit);
        cmds.push(mpv_set_prop_cmd("keepaspect", Json::from(keepaspect)));
        cmds.push(mpv_set_prop_cmd("panscan", Json::from(panscan)));
        cmds.push(mpv_set_prop_cmd("video-unscaled", Json::from(unscaled)));
    }
    let prev_vf = crop_filter_string(prev);
    let next_vf = crop_filter_string(next);
    if prev_vf != next_vf {
        cmds.push(mpv_set_prop_cmd("vf", Json::from(next_vf.as_str())));
    }
    cmds
}

struct X11DesktopWindow<C: Connection> {
    conn: C,
    win: u32,
}

impl<C: Connection> X11DesktopWindow<C> {
    fn open(conn: C, screen_num: usize, monitor: Option<&str>, windowed: bool) -> Result<Self> {
        let setup = conn.setup();
        let screen = setup
            .roots
            .get(screen_num)
            .ok_or_else(|| Error::new("Missing X11 screen"))?;

        let mut x = 0i32;
        let mut y = 0i32;
        let mut w = i32::from(screen.width_in_pixels).max(640);
        let mut h = i32::from(screen.height_in_pixels).max(360);

        if let Ok(outputs) = topology::inspect_x11_randr() {
            let chosen = monitor
                .and_then(|m| {
                    outputs
                        .iter()
                        .find(|o| o.monitor.eq_ignore_ascii_case(m))
                })
                .or_else(|| outputs.iter().find(|o| o.primary))
                .or_else(|| outputs.first());
            if let Some(o) = chosen {
                x = o.bounds.left;
                y = o.bounds.top;
                w = (o.bounds.right - o.bounds.left).max(320);
                h = (o.bounds.bottom - o.bounds.top).max(200);
            }
        }
        if windowed {
            x = 80;
            y = 80;
            w = w.min(960);
            h = h.min(540);
        }

        let win = conn
            .generate_id()
            .map_err(|e| Error::new(format!("X11 generate_id: {e}")))?;

        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            win,
            screen.root,
            x.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
            y.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
            w.clamp(1, i32::from(u16::MAX)) as u16,
            h.clamp(1, i32::from(u16::MAX)) as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &CreateWindowAux::new()
                .background_pixel(screen.black_pixel)
                .event_mask(EventMask::EXPOSURE | EventMask::STRUCTURE_NOTIFY),
        )
        .map_err(|e| Error::new(format!("X11 create_window: {e}")))?;

        let title = b"Lite Wallpaper Player";
        let _ = conn.change_property(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            8,
            title.len() as u32,
            title,
        );

        if !windowed {
            let intern = |name: &[u8]| -> Option<u32> {
                conn.intern_atom(false, name)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .map(|r| r.atom)
            };
            if let (Some(wm_type), Some(desktop)) = (
                intern(b"_NET_WM_WINDOW_TYPE"),
                intern(b"_NET_WM_WINDOW_TYPE_DESKTOP"),
            ) {
                let bytes = desktop.to_ne_bytes();
                let _ = conn.change_property(
                    PropMode::REPLACE,
                    win,
                    wm_type,
                    AtomEnum::ATOM,
                    32,
                    1,
                    &bytes,
                );
            }
            if let Some(wm_state) = intern(b"_NET_WM_STATE") {
                let mut atoms = Vec::new();
                for name in [
                    b"_NET_WM_STATE_BELOW".as_slice(),
                    b"_NET_WM_STATE_STICKY".as_slice(),
                    b"_NET_WM_STATE_SKIP_TASKBAR".as_slice(),
                    b"_NET_WM_STATE_SKIP_PAGER".as_slice(),
                ] {
                    if let Some(a) = intern(name) {
                        atoms.push(a);
                    }
                }
                if !atoms.is_empty() {
                    let mut raw = Vec::with_capacity(atoms.len() * 4);
                    for a in &atoms {
                        raw.extend_from_slice(&a.to_ne_bytes());
                    }
                    let _ = conn.change_property(
                        PropMode::REPLACE,
                        win,
                        wm_state,
                        AtomEnum::ATOM,
                        32,
                        atoms.len() as u32,
                        &raw,
                    );
                }
            }
            let _ = conn.change_window_attributes(
                win,
                &ChangeWindowAttributesAux::new().override_redirect(0),
            );
        }

        conn.map_window(win)
            .map_err(|e| Error::new(format!("X11 map_window: {e}")))?;
        if !windowed {
            let _ = conn.configure_window(
                win,
                &ConfigureWindowAux::new().stack_mode(StackMode::BELOW),
            );
        }
        conn.flush()
            .map_err(|e| Error::new(format!("X11 flush: {e}")))?;

        Ok(Self { conn, win })
    }

    fn pump(&self) {
        while let Ok(Some(_ev)) = self.conn.poll_for_event() {}
    }
}

struct MpvChildController {
    wid: u32,
    ipc_sock: PathBuf,
    child: Option<Child>,
    spawned_at: Option<Instant>,
    gpu_mode: bool,
    last_output: Option<PlayerOutput>,
}

impl MpvChildController {
    fn new(wid: u32) -> Result<Self> {
        let rt_dir = paths::runtime_dir()?;
        fileio::ensure_private_dir(&rt_dir)?;
        let ipc_sock = rt_dir.join(format!("player-{}.sock", std::process::id()));
        let _ = fs::remove_file(&ipc_sock);
        Ok(Self {
            wid,
            ipc_sock,
            child: None,
            spawned_at: None,
            gpu_mode: true,
            last_output: None,
        })
    }

    fn stop_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_file(&self.ipc_sock);
        self.spawned_at = None;
        self.last_output = None;
    }

    fn check_child_exit(&mut self) {
        let Some(child) = self.child.as_mut() else {
            return;
        };
        if let Ok(Some(_status)) = child.try_wait() {
            let quick_fail = self
                .spawned_at
                .is_some_and(|t| t.elapsed() < Duration::from_millis(1200));
            if quick_fail && self.gpu_mode {
                self.gpu_mode = false;
            }
            self.child = None;
            self.last_output = None;
        }
    }

    fn sync(&mut self, next: Option<&PlayerOutput>) {
        self.check_child_exit();
        let Some(entry) = next else {
            self.stop_child();
            return;
        };
        if entry.released || entry.path.is_empty() {
            self.stop_child();
            return;
        }

        if self.child.is_none() {
            self.spawn(entry);
            return;
        }

        if let Some(prev) = &self.last_output {
            if prev == entry {
                return;
            }
            let cmds = build_ipc_diff_commands(prev, entry);
            if !cmds.is_empty() {
                if let Ok(mut stream) = UnixStream::connect(&self.ipc_sock) {
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
                    for cmd in cmds {
                        let _ = stream.write_all(cmd.as_bytes());
                    }
                    let _ = stream.flush();
                }
            }
            self.last_output = Some(entry.clone());
        }
    }

    fn spawn(&mut self, entry: &PlayerOutput) {
        let _ = fs::remove_file(&self.ipc_sock);
        let args = build_mpv_args(self.wid, &self.ipc_sock, entry, self.gpu_mode);
        if let Ok(child) = Command::new("mpv")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            self.child = Some(child);
            self.spawned_at = Some(Instant::now());
            self.last_output = Some(entry.clone());
        }
    }
}

impl Drop for MpvChildController {
    fn drop(&mut self) {
        self.stop_child();
    }
}

fn read_player_state(path: &Path) -> Option<PlayerState> {
    let doc = fileio::read_json(path, fileio::MESSAGE_LIMIT).ok()?;
    Some(parse_player_state(&doc))
}

fn run(args: CliArgs) -> Result<i32> {
    if args.help {
        println!(
            "Lite Wallpaper X11 Player\nUsage: litewallpaper-player [--state-file PATH] [--monitor NAME] [--windowed] [--run-for SECS]"
        );
        return Ok(0);
    }

    install_signal_handlers();
    let (conn, screen_num) =
        x11rb::connect(None).map_err(|e| Error::new(format!("X11 display connect: {e}")))?;
    let window = X11DesktopWindow::open(conn, screen_num, args.monitor.as_deref(), args.windowed)?;
    let mut mpv = MpvChildController::new(window.win)?;

    let started = Instant::now();
    let mut last_raw = Vec::new();
    let mut cached_state: Option<PlayerState> = None;

    while !STOP_REQUESTED.load(Ordering::Acquire) {
        if let Some(secs) = args.run_for {
            if started.elapsed() >= Duration::from_secs(u64::from(secs)) {
                break;
            }
        }

        window.pump();

        if let Ok(raw) = fs::read(&args.state_file) {
            if raw != last_raw {
                last_raw = raw;
                cached_state = read_player_state(&args.state_file);
            }
        }

        let target = cached_state
            .as_ref()
            .and_then(|s| select_output_entry(s, args.monitor.as_deref()));
        mpv.sync(target);

        std::thread::sleep(Duration::from_millis(150));
    }

    Ok(0)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args).and_then(run) {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("litewallpaper-player: {err}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        build_ipc_diff_commands, build_mpv_args, parse_args, parse_player_state,
        select_output_entry, PlayerOutput,
    };
    use litewall_core::Json;
    use std::path::Path;

    #[test]
    fn cli_parses_flags_cleanly() {
        let parsed = parse_args(&[
            "--state-file".into(),
            "/tmp/s.json".into(),
            "--monitor".into(),
            "DP-1".into(),
            "--windowed".into(),
            "--run-for".into(),
            "12".into(),
        ])
        .expect("parse cli");
        assert_eq!(parsed.state_file, Path::new("/tmp/s.json"));
        assert_eq!(parsed.monitor.as_deref(), Some("DP-1"));
        assert!(parsed.windowed);
        assert_eq!(parsed.run_for, Some(12));
        assert!(!parsed.help);
    }

    #[test]
    fn select_output_prefers_exact_monitor_then_primary_then_first() {
        let doc = Json::parse(
            r#"{
                "schema": 1,
                "active": true,
                "monitor_mode": "per-monitor",
                "outputs": [
                    {"monitor": "HDMI-A-1", "primary": false, "kind": "video", "path": "/a.mp4"},
                    {"monitor": "DP-1", "primary": true, "kind": "video", "path": "/b.mp4"}
                ]
            }"#,
        )
        .unwrap();
        let st = parse_player_state(&doc);
        assert_eq!(select_output_entry(&st, Some("hdmi-a-1")).unwrap().path, "/a.mp4");
        assert_eq!(select_output_entry(&st, None).unwrap().path, "/b.mp4");
    }

    #[test]
    fn mpv_args_include_filters_crop_and_fallback_vo() {
        let out = PlayerOutput {
            monitor: "DP-1".into(),
            primary: true,
            kind: "video".into(),
            path: "/tmp/demo.mp4".into(),
            fit: "fit".into(),
            paused: false,
            released: false,
            speed: 1.25,
            brightness: 10,
            contrast: -5,
            saturation: 15,
            hue: 0,
            sharpness: 50,
            muted: false,
            volume: 80,
            span_x: 0.5,
            span_y: 0.0,
            span_w: 0.5,
            span_h: 1.0,
        };
        let gpu_args = build_mpv_args(12345, Path::new("/tmp/p.sock"), &out, true);
        assert!(gpu_args.contains(&"--vo=gpu".to_string()));
        assert!(gpu_args.contains(&"--panscan=0.0".to_string()));
        assert!(gpu_args.iter().any(|a| a.starts_with("--vf=crop=iw*0.500000")));

        let sw_args = build_mpv_args(12345, Path::new("/tmp/p.sock"), &out, false);
        assert!(sw_args.contains(&"--vo=x11".to_string()));
        assert!(sw_args.contains(&"--hwdec=no".to_string()));
    }

    #[test]
    fn ipc_diff_emits_only_changed_properties() {
        let a = PlayerOutput {
            path: "/a.mp4".into(),
            paused: false,
            muted: true,
            ..Default::default()
        };
        let mut b = a.clone();
        b.paused = true;
        b.volume = 70;
        let cmds = build_ipc_diff_commands(&a, &b);
        assert_eq!(cmds.len(), 2);
        assert!(cmds[0].contains("\"pause\""));
        assert!(cmds[1].contains("\"volume\""));
    }
}
