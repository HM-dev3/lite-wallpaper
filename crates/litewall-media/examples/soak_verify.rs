//! Real Direct3D 11 + Media Foundation + WASAPI + WIC soak, occlusion, fanout,
//! and rapid format-switch verification harness runnable inside isolated Win32 desktops.

use litewall_core::config::Config;
use litewall_core::coverage::{Certificate, Token};
use litewall_core::output_policy::{output_policy, PolicyObservation};
use litewall_core::policy::{Generations, APP_RULE, DESKTOP_COVERED, INVALID_HOST};
use litewall_core::presenters::{OutputIdentity, OutputRecord};
use litewall_core::settings::{
    evaluate_auto_switch, matches_pause_app, parse_pause_apps_csv, BehaviorSettings,
    PlaybackSettings,
};
use litewall_core::{now_us, Error, Json, Result};
use litewall_media::session::{Binding, VideoSession};
use litewall_win::hotkeys::GlobalHotkeys;
use litewall_win::process::sample_current;
use litewall_win::strings::to_wide;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetWindow, GetWindowRect,
    IsWindowVisible, PeekMessageW, RegisterClassW, SetWindowPos, ShowWindow, TranslateMessage,
    GW_HWNDNEXT, HWND_TOPMOST, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE,
    SW_SHOW, SW_SHOWNOACTIVATE, WINDOW_EX_STYLE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

struct ComGuard {
    uninit: bool,
}

impl ComGuard {
    fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self { uninit: hr.is_ok() }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.uninit {
            unsafe { CoUninitialize() };
        }
    }
}

struct OwnedWindow(HWND);

impl Drop for OwnedWindow {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn register_class(name: &str) -> Result<()> {
    let wide = to_wide(name);
    let instance = unsafe { GetModuleHandleW(None) }
        .map_err(|e| Error::new(format!("module handle: {e}")))?;
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: instance.into(),
        lpszClassName: PCWSTR(wide.as_ptr()),
        ..Default::default()
    };
    let atom = unsafe { RegisterClassW(&wc) };
    if atom == 0 {
        let err = litewall_win::error::last_error();
        if err != 1410 {
            return Err(litewall_win::error::win32_error("RegisterClassW", err));
        }
    }
    Ok(())
}

fn create_popup(
    class_name: &str,
    title: &str,
    rect: (i32, i32, i32, i32),
    topmost: bool,
    visible: bool,
) -> Result<OwnedWindow> {
    let (x, y, w, h) = rect;
    register_class(class_name)?;
    let cls = to_wide(class_name);
    let ttl = to_wide(title);
    let instance = unsafe { GetModuleHandleW(None) }
        .map_err(|e| Error::new(format!("module handle: {e}")))?;
    let mut ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    if topmost {
        ex |= WS_EX_TOPMOST;
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(ex.0),
            PCWSTR(cls.as_ptr()),
            PCWSTR(ttl.as_ptr()),
            WS_POPUP,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
    .map_err(|e| Error::new(format!("CreateWindowExW({title}): {e}")))?;
    if visible {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
    Ok(OwnedWindow(hwnd))
}

fn pump_messages() {
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn sleep_pumping(duration: Duration) {
    let end = Instant::now() + duration;
    while Instant::now() < end {
        pump_messages();
        let remaining = end.saturating_duration_since(Instant::now());
        std::thread::sleep(remaining.min(Duration::from_millis(25)));
    }
    pump_messages();
}

struct LiveOutput {
    record: Arc<OutputRecord>,
    proof: Token,
    cert: Certificate,
}

fn build_output(id: u64, media_epoch: u64) -> LiveOutput {
    let gens = Generations {
        shell: 1,
        host: id,
        graphics: 1,
        media: media_epoch,
    };
    let identity = OutputIdentity {
        id,
        incarnation: media_epoch * 10 + id,
    };
    let record = OutputRecord::new(identity, gens, INVALID_HOST, Certificate::default());
    let proof = Token {
        output: identity.incarnation,
        shell: gens.shell,
        host: gens.host,
        session: media_epoch,
        event: 1,
        output_id: id,
        topology: 1,
    };
    record.admission.scope(proof);
    LiveOutput {
        record: Arc::new(record),
        proof,
        cert: Certificate::default(),
    }
}

fn make_config(kind: &str, path: &Path, fit: &str, settings: PlaybackSettings) -> Config {
    Config {
        kind: kind.into(),
        path: path.to_string_lossy().to_string(),
        poster: String::new(),
        output: "\\\\.\\DISPLAY1".into(),
        fit: fit.into(),
        rotation: 0,
        monitor_mode: "per-monitor".into(),
        settings,
        active: true,
        assignments: Vec::new(),
    }
}

fn admit_all(session: &VideoSession, outputs: &mut [LiveOutput]) -> Result<()> {
    for out in outputs.iter_mut() {
        out.cert.revoke();
        let _ = out.record.admission.revoke_coverage(None);
        let rec = out.record.admission.set_policy_gates(0, None);
        session.set_output_gates(out.record.identity, rec.gates, false)?;
    }
    Ok(())
}

fn occlude_output(session: &VideoSession, out: &mut LiveOutput, ack: bool) -> Result<()> {
    let t = now_us();
    out.cert.issue(out.proof, out.proof, t, t, 1, true);
    let _ = session.issue_output_coverage(out.record.identity, &out.cert)?;
    session.set_output_gates(out.record.identity, DESKTOP_COVERED, ack)?;
    Ok(())
}

fn uncover_output(session: &VideoSession, out: &mut LiveOutput) -> Result<()> {
    out.cert.revoke();
    let _ = out.record.admission.revoke_coverage(None);
    let rec = out.record.admission.set_policy_gates(0, None);
    session.set_output_gates(out.record.identity, rec.gates, false)?;
    Ok(())
}

fn renew_all(session: &VideoSession, outputs: &mut [LiveOutput]) {
    for out in outputs.iter_mut() {
        let t = now_us();
        if session
            .renew_output_coverage(out.record.identity, &out.cert, t, out.proof, None)
            .unwrap_or(false)
        {
            out.cert.observed_at = t;
            out.cert.expires_at = t + 2_000_000;
        }
    }
}

fn snap_counter(snap: &Json, key: &str) -> u64 {
    snap.get("counters")
        .and_then(|c| c.num_field(key))
        .unwrap_or(0.0) as u64
}

fn snap_gpu_local_mb(snap: &Json) -> f64 {
    snap.get("gpu_memory")
        .and_then(|g| g.num_field("local_bytes"))
        .unwrap_or(0.0)
        / 1_048_576.0
}

fn start_single(
    control: HWND,
    host: HWND,
    epoch: u64,
    kind: &str,
    path: &Path,
    fit: &str,
    settings: PlaybackSettings,
) -> Result<(VideoSession, Vec<LiveOutput>)> {
    let live = build_output(1, epoch);
    let config = make_config(kind, path, fit, settings.clone());
    let binding = Binding {
        window: host,
        output: live.record.clone(),
        fit: fit.into(),
        expected_adapter: 0,
        assignment: config.clone(),
        effective_rate: settings.effective_rate(false),
        initial_transition_poster: None,
    };
    let session = VideoSession::new(control, config, vec![binding])?;
    session.set_ignore_dxgi_occlusion_for_harness(true);
    let mut outputs = vec![live];
    admit_all(&session, &mut outputs)?;
    Ok((session, outputs))
}

#[derive(Clone, Debug)]
struct SampleRow {
    loops: u64,
    presents: u64,
    commit_mb: f64,
    ws_mb: f64,
    gpu_local_mb: f64,
    handles: u32,
    gdi: u32,
    user: u32,
    cpu_100ns: u64,
    snap_dump: String,
}

fn collect_sample(session: &VideoSession) -> Result<SampleRow> {
    let snap = session.snapshot(true);
    let proc_mem = sample_current().ok_or_else(|| Error::new("sample_current failed"))?;
    Ok(SampleRow {
        loops: snap_counter(&snap, "loops"),
        presents: snap_counter(&snap, "presents"),
        commit_mb: proc_mem.private_bytes as f64 / 1_048_576.0,
        ws_mb: proc_mem.private_working_set_bytes as f64 / 1_048_576.0,
        gpu_local_mb: snap_gpu_local_mb(&snap),
        handles: proc_mem.handle_count,
        gdi: proc_mem.gdi_objects,
        user: proc_mem.user_objects,
        cpu_100ns: proc_mem.cpu_100ns,
        snap_dump: snap.dump(),
    })
}

fn windows_occluded(occluder: HWND, host: HWND) -> bool {
    if !unsafe { IsWindowVisible(occluder) }.as_bool() {
        return false;
    }
    let mut occ_rect = RECT::default();
    let mut host_rect = RECT::default();
    if unsafe { GetWindowRect(occluder, &mut occ_rect) }.is_err()
        || unsafe { GetWindowRect(host, &mut host_rect) }.is_err()
    {
        return false;
    }
    let covers = occ_rect.left <= host_rect.left
        && occ_rect.top <= host_rect.top
        && occ_rect.right >= host_rect.right
        && occ_rect.bottom >= host_rect.bottom;
    if !covers {
        return false;
    }
    let mut cur = Some(occluder);
    while let Some(w) = cur.filter(|h| !h.0.is_null()) {
        cur = unsafe { GetWindow(w, GW_HWNDNEXT) }.ok();
        if cur == Some(host) {
            return true;
        }
    }
    false
}

fn parse_args() -> Result<(PathBuf, Option<PathBuf>, u64, u64)> {
    let args: Vec<String> = std::env::args().collect();
    let mut assets = None;
    let mut real_video = None;
    let mut soak1a_secs = 180u64;
    let mut soak1b_secs = 120u64;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--assets" => {
                i += 1;
                assets = args.get(i).map(PathBuf::from);
            }
            "--real-video" => {
                i += 1;
                real_video = args.get(i).map(PathBuf::from);
            }
            "--soak1a" => {
                i += 1;
                soak1a_secs = args
                    .get(i)
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| Error::new("bad --soak1a"))?;
            }
            "--soak1b" => {
                i += 1;
                soak1b_secs = args
                    .get(i)
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| Error::new("bad --soak1b"))?;
            }
            _ => {}
        }
        i += 1;
    }
    let assets = assets.ok_or_else(|| Error::new("--assets <dir> required"))?;
    Ok((assets, real_video, soak1a_secs, soak1b_secs))
}

fn run_soak_phase(
    label: &str,
    secs: u64,
    control: HWND,
    host: HWND,
    epoch: u64,
    path: &Path,
) -> Result<Vec<SampleRow>> {
    println!("--- Phase {label} ({secs}s): {} ---", path.display());
    let (mut session, _outputs) =
        start_single(control, host, epoch, "video", path, "fill", PlaybackSettings::default())?;
    let started = Instant::now();
    let mut last_sample = Instant::now();
    let mut rows = Vec::new();
    while started.elapsed() < Duration::from_secs(secs) {
        sleep_pumping(Duration::from_millis(250));
        let err = session.error();
        if !err.is_empty() {
            return Err(Error::new(format!("Phase {label} media error: {err}")));
        }
        if session.finished() {
            return Err(Error::new(format!("Phase {label} stopped unexpectedly")));
        }
        if last_sample.elapsed() >= Duration::from_secs(5) {
            last_sample = Instant::now();
            let row = collect_sample(&session)?;
            if rows.len() % 6 == 0 || started.elapsed() + Duration::from_secs(6) >= Duration::from_secs(secs) {
                println!(
                    "[{label}] t={:>3}s loops={:<3} presents={:<5} commit={:.2}MB ws={:.2}MB gpu={:.2}MB h={} gdi={} usr={}",
                    started.elapsed().as_secs(),
                    row.loops,
                    row.presents,
                    row.commit_mb,
                    row.ws_mb,
                    row.gpu_local_mb,
                    row.handles,
                    row.gdi,
                    row.user
                );
            }
            rows.push(row);
        }
    }
    let final_row = collect_sample(&session)?;
    println!(
        "[{label}] END loops={:<3} presents={:<5} commit={:.2}MB ws={:.2}MB gpu={:.2}MB h={} gdi={} usr={}",
        final_row.loops,
        final_row.presents,
        final_row.commit_mb,
        final_row.ws_mb,
        final_row.gpu_local_mb,
        final_row.handles,
        final_row.gdi,
        final_row.user
    );
    rows.push(final_row);
    session.stop();
    drop(session);
    sleep_pumping(Duration::from_millis(200));
    Ok(rows)
}

fn assert_drift(label: &str, rows: &[SampleRow]) -> Result<()> {
    if rows.len() < 7 {
        return Ok(());
    }
    let warm = &rows[5];
    let last = &rows[rows.len() - 1];
    let commit_drift = last.commit_mb - warm.commit_mb;
    let gpu_drift = last.gpu_local_mb - warm.gpu_local_mb;
    let h_drift = last.handles as i64 - warm.handles as i64;
    let gdi_drift = last.gdi as i64 - warm.gdi as i64;
    let usr_drift = last.user as i64 - warm.user as i64;
    println!(
        "[{label} DRIFT vs t=30s] commit={:+.2}MB gpu={:+.2}MB handles={:+} gdi={:+} usr={:+}",
        commit_drift, gpu_drift, h_drift, gdi_drift, usr_drift
    );
    if commit_drift > 15.0 {
        return Err(Error::new(format!(
            "{label} commit drift {commit_drift:.2}MB > 15MB"
        )));
    }
    if gpu_drift > 15.0 {
        return Err(Error::new(format!(
            "{label} gpu VRAM drift {gpu_drift:.2}MB > 15MB"
        )));
    }
    if h_drift > 40 || gdi_drift > 5 || usr_drift > 5 {
        return Err(Error::new(format!(
            "{label} handle/GDI/USER drift too high: h={h_drift} gdi={gdi_drift} usr={usr_drift}"
        )));
    }
    Ok(())
}

fn find_unicode_mp4(assets: &Path) -> Result<PathBuf> {
    for entry in std::fs::read_dir(assets).map_err(|e| Error::new(format!("read assets: {e}")))? {
        let path = entry.map_err(|e| Error::new(format!("dir entry: {e}")))?.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if name.starts_with("test-") && name.ends_with(".mp4") {
                return Ok(path);
            }
        }
    }
    Err(Error::new("Unicode test-*.mp4 not found in assets"))
}

fn main() -> Result<()> {
    let _com = ComGuard::new();
    let (assets, real_video, soak1a_secs, soak1b_secs) = parse_args()?;
    let loop2s = assets.join("loop2s.mp4");
    let audio3s = assets.join("audio3s.mp4");
    let vp9 = assets.join("vp9.webm");
    let anim_gif = assets.join("anim.gif");
    let static4k = assets.join("static4k.png");
    let unicode_mp4 = find_unicode_mp4(&assets)?;
    let corrupt_mp4 = assets.join("corrupt.mp4");
    let missing_mp4 = assets.join("does-not-exist.mp4");

    let control = create_popup("LiteWallpaperSoakCtrl", "Ctrl", (0, 0, 16, 16), false, false)?;
    let host1 = create_popup("LiteWallpaperSoakHost", "Host1", (0, 0, 1920, 1080), false, true)?;
    let mut epoch = 10u64;

    println!("=== TEST 1: REAL GPU CONTINUOUS SOAK ===");
    let rows1a = run_soak_phase("1A-loop2s", soak1a_secs, control.0, host1.0, epoch, &loop2s)?;
    epoch += 1;
    let last1a = rows1a.last().ok_or_else(|| Error::new("No 1A samples"))?;
    let min_loops_1a = (soak1a_secs / 3).max(1);
    if last1a.loops < min_loops_1a {
        return Err(Error::new(format!(
            "Phase 1A expected >= {min_loops_1a} loops, got {} snap={}",
            last1a.loops,
            last1a.snap_dump
        )));
    }
    assert_drift("1A", &rows1a)?;

    if let Some(real_path) = &real_video {
        if real_path.is_file() {
            let rows1b =
                run_soak_phase("1B-real-mp4", soak1b_secs, control.0, host1.0, epoch, real_path)?;
            epoch += 1;
            let last1b = rows1b.last().ok_or_else(|| Error::new("No 1B samples"))?;
            let min_loops_1b = if soak1b_secs >= 60 { 4 } else { 0 };
            if last1b.loops < min_loops_1b || last1b.presents < 20 {
                return Err(Error::new(format!(
                    "Phase 1B expected >= {min_loops_1b} loops and >= 20 presents, got loops={} presents={}",
                    last1b.loops,
                    last1b.presents
                )));
            }
            assert_drift("1B", &rows1b)?;
        }
    }

    println!("=== TEST 2: 52 REAL OCCLUSION PAUSE / RESUME CYCLES ===");
    let (mut occ_session, mut occ_outputs) = start_single(
        control.0,
        host1.0,
        epoch,
        "video",
        &loop2s,
        "fill",
        PlaybackSettings::default(),
    )?;
    epoch += 1;
    sleep_pumping(Duration::from_millis(800));
    let occluder = create_popup(
        "LiteWallpaperSoakOcc",
        "Occluder",
        (0, 0, 1920, 1080),
        true,
        false,
    )?;
    for cycle in 1..=52 {
        unsafe {
            let _ = ShowWindow(occluder.0, SW_SHOW);
            let _ = SetWindowPos(
                occluder.0,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        sleep_pumping(Duration::from_millis(30));
        if cycle == 1 && !windows_occluded(occluder.0, host1.0) {
            return Err(Error::new("Expected topmost occluder above host1"));
        }
        occlude_output(&occ_session, &mut occ_outputs[0], false)?;
        sleep_pumping(Duration::from_millis(30));
        unsafe {
            let _ = ShowWindow(occluder.0, SW_HIDE);
        }
        uncover_output(&occ_session, &mut occ_outputs[0])?;
        sleep_pumping(Duration::from_millis(40));
    }
    // Sustained 3s occlusion CPU & zero-present check
    unsafe {
        let _ = ShowWindow(occluder.0, SW_SHOW);
        let _ = SetWindowPos(
            occluder.0,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
    occlude_output(&occ_session, &mut occ_outputs[0], true)?;
    sleep_pumping(Duration::from_millis(250));
    let s_occ0 = collect_sample(&occ_session)?;
    let t_occ0 = Instant::now();
    for _ in 0..6 {
        sleep_pumping(Duration::from_millis(500));
        renew_all(&occ_session, &mut occ_outputs);
    }
    let s_occ1 = collect_sample(&occ_session)?;
    let dt = t_occ0.elapsed().as_secs_f64();
    let occ_presents = s_occ1.presents.saturating_sub(s_occ0.presents);
    let occ_cpu_pct = ((s_occ1.cpu_100ns.saturating_sub(s_occ0.cpu_100ns)) as f64 / 10_000_000.0)
        / dt
        * 100.0
        / std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
    unsafe {
        let _ = ShowWindow(occluder.0, SW_HIDE);
    }
    uncover_output(&occ_session, &mut occ_outputs[0])?;
    renew_all(&occ_session, &mut occ_outputs);
    sleep_pumping(Duration::from_millis(1200));
    let s_res = collect_sample(&occ_session)?;
    let resumed_presents = s_res.presents.saturating_sub(s_occ1.presents);
    println!(
        "[OCCLUSION] 52 cycles ok; sustained 3s presents_delta={} occ_cpu={:.3}% occ_ws={:.2}MB resumed_1.2s_presents={}",
        occ_presents, occ_cpu_pct, s_occ1.ws_mb, resumed_presents
    );
    if occ_presents > 2 || resumed_presents < 15 {
        return Err(Error::new(format!(
            "Occlusion pause/resume failed: occ_presents={occ_presents} resumed_presents={resumed_presents}"
        )));
    }
    occ_session.stop();
    drop(occ_session);
    drop(occluder);

    println!("=== TEST 3: 56 RAPID MEDIA / FORMAT / CORRUPT / MISSING SWITCHES ===");
    let baseline = sample_current().ok_or_else(|| Error::new("baseline sample"))?;
    let playlist: [(&str, &Path, bool); 8] = [
        ("video", &loop2s, true),
        ("video", &audio3s, true),
        ("video", &vp9, false),
        ("gif", &anim_gif, true),
        ("image", &static4k, true),
        ("video", &unicode_mp4, true),
        ("video", &corrupt_mp4, false),
        ("video", &missing_mp4, false),
    ];
    let mut vp9_presented = false;
    let mut total_switches = 0u32;
    for round in 0..7 {
        for &(kind, path, must_succeed) in &playlist {
            epoch += 1;
            total_switches += 1;
            let (mut s, _outs) = start_single(
                control.0,
                host1.0,
                epoch,
                kind,
                path,
                "fill",
                PlaybackSettings::default(),
            )?;
            let deadline = Instant::now() + Duration::from_millis(1200);
            let mut ok_presents = 0u64;
            while Instant::now() < deadline {
                sleep_pumping(Duration::from_millis(80));
                ok_presents = snap_counter(&s.snapshot(false), "presents");
                if !s.error().is_empty() || s.finished() || (kind == "image" && ok_presents >= 1) || ok_presents >= 3 {
                    break;
                }
            }
            if path == vp9 && ok_presents > 0 {
                vp9_presented = true;
            }
            if must_succeed && ok_presents == 0 {
                return Err(Error::new(format!(
                    "Switch round={round} failed for {}: err='{}'",
                    path.display(),
                    s.error()
                )));
            }
            s.stop();
            drop(s);
        }
    }
    epoch += 1;
    let (mut rec_sess, _rec_outs) = start_single(
        control.0,
        host1.0,
        epoch,
        "video",
        &loop2s,
        "fill",
        PlaybackSettings::default(),
    )?;
    sleep_pumping(Duration::from_millis(1000));
    let rec_row = collect_sample(&rec_sess)?;
    let rec_presents = rec_row.presents;
    if rec_presents < 10 {
        return Err(Error::new("Failed to recover clean playback after 56 switches"));
    }
    rec_sess.stop();
    drop(rec_sess);
    sleep_pumping(Duration::from_millis(150));
    let post_idle = sample_current().ok_or_else(|| Error::new("post_idle sample"))?;
    let handle_delta = post_idle.handle_count as i64 - baseline.handle_count as i64;
    let commit_delta =
        (post_idle.private_bytes as f64 - baseline.private_bytes as f64) / (1024.0 * 1024.0);
    println!(
        "[SWITCHES] {} switches completed (vp9_decoded={}) recovery presents={} active_h={} idle_handles={:+} idle_commit={:+.2}MB",
        total_switches, vp9_presented, rec_presents, rec_row.handles, handle_delta, commit_delta
    );

    println!("=== TEST 4: DUAL-OUTPUT FANOUT + LIVE FIT/SPAN/FPS/SPEED/AUDIO ===");
    let host2 = create_popup("LiteWallpaperSoakHost", "Host2", (1920, 0, 1280, 720), false, true)?;
    epoch += 1;
    let settings = PlaybackSettings::default();
    let cfg = make_config("video", &audio3s, "fill", settings.clone());
    let out1 = build_output(1, epoch);
    let out2 = build_output(2, epoch);
    let b1 = Binding {
        window: host1.0,
        output: out1.record.clone(),
        fit: "fill".into(),
        expected_adapter: 0,
        assignment: cfg.clone(),
        effective_rate: 1000,
        initial_transition_poster: None,
    };
    let b2 = Binding {
        window: host2.0,
        output: out2.record.clone(),
        fit: "fill".into(),
        expected_adapter: 0,
        assignment: cfg.clone(),
        effective_rate: 1000,
        initial_transition_poster: None,
    };
    let mut dual = vec![out1, out2];
    let mut fan_sess = VideoSession::new(control.0, cfg, vec![b1, b2])?;
    fan_sess.set_ignore_dxgi_occlusion_for_harness(true);
    admit_all(&fan_sess, &mut dual)?;
    sleep_pumping(Duration::from_millis(1000));
    for fit in ["fit", "stretch", "center", "fill"] {
        fan_sess.set_fit(None, fit);
        sleep_pumping(Duration::from_millis(120));
    }
    fan_sess.set_span_crops(vec![
        (
            dual[0].record.identity,
            Some(RECT {
                left: 0,
                top: 0,
                right: 5000,
                bottom: 10000,
            }),
        ),
        (
            dual[1].record.identity,
            Some(RECT {
                left: 5000,
                top: 0,
                right: 10000,
                bottom: 10000,
            }),
        ),
    ]);
    fan_sess.resize_output(dual[1].record.identity, 800, 600);
    for cap in [30u32, 60, 120, 0] {
        let mut s = settings.clone();
        s.fps_cap = cap;
        fan_sess.settings(&s, 1500);
        sleep_pumping(Duration::from_millis(150));
    }
    // WASAPI audio & fullscreen auto-mute verification
    let mut aud_s = settings.clone();
    aud_s.audio.muted = false;
    aud_s.audio.volume = 25;
    aud_s.audio.auto_mute_fullscreen = true;
    aud_s.audio.auto_mute_other_audio = false;
    fan_sess.settings(&aud_s, 1000);
    sleep_pumping(Duration::from_millis(300));
    let unmuted_ok = !fan_sess.audio_muted_effective();
    fan_sess.set_fullscreen_active(true);
    let mut fs_muted_ok = false;
    for _ in 0..10 {
        sleep_pumping(Duration::from_millis(50));
        if fan_sess.audio_muted_effective() {
            fs_muted_ok = true;
            break;
        }
    }
    fan_sess.set_fullscreen_active(false);
    aud_s.audio.muted = true;
    fan_sess.settings(&aud_s, 1000);
    let final_snap = fan_sess.snapshot(true);
    let err = fan_sess.error();
    fan_sess.stop();
    drop(fan_sess);
    println!(
        "[FANOUT+LIVE] dual_presents={} unmuted_ok={} fs_automute_ok={} err='{}'",
        snap_counter(&final_snap, "presents"),
        unmuted_ok,
        fs_muted_ok,
        err
    );
    if !err.is_empty() || snap_counter(&final_snap, "presents") < 10 || !fs_muted_ok {
        return Err(Error::new("Dual-output/live features check failed"));
    }

    println!("=== TEST 5: V2 ROTATED VIDEO / STATIC 4K ECO+REBLIT / FPS CAP / CORRUPT / UNICODE / AUTOMATION ===");
    let rotated90 = assets.join("rotated90.mp4");
    if rotated90.is_file() {
        epoch += 1;
        let rot_out = build_output(1, epoch);
        let rot_cfg = make_config("video", &rotated90, "fill", PlaybackSettings::default());
        let rot_b = Binding {
            window: host1.0,
            output: rot_out.record.clone(),
            fit: "fill".into(),
            expected_adapter: 0,
            assignment: rot_cfg.clone(),
            effective_rate: 1000,
        initial_transition_poster: None,
        };
        let mut rot_vec = vec![rot_out];
        let mut rot_sess = VideoSession::new(control.0, rot_cfg, vec![rot_b])?;
        rot_sess.set_ignore_dxgi_occlusion_for_harness(true);
        admit_all(&rot_sess, &mut rot_vec)?;
        sleep_pumping(Duration::from_millis(1200));
        let rot_snap = rot_sess.snapshot(true);
        let rot_err = rot_sess.error();
        let rot_pres = snap_counter(&rot_snap, "presents");
        let rot_deg = rot_snap
            .get("format")
            .and_then(|f| f.num_field("rotation"))
            .unwrap_or(-1.0);
        rot_sess.stop();
        drop(rot_sess);
        println!("[ROTATED90] presents={rot_pres} rotation={rot_deg} err='{rot_err}'");
        if !rot_err.is_empty() || rot_pres < 15 || (rot_deg - 90.0).abs() > 0.1 {
            return Err(Error::new("Rotated 90 video verification failed"));
        }
    }

    // Static 4K image: settle to EcoQoS, free CPU pixels, and re-blit visual filters/fit
    if static4k.is_file() {
        sleep_pumping(Duration::from_millis(150));
        let before_static = sample_current().ok_or_else(|| Error::new("before_static"))?;
        epoch += 1;
        let st_out = build_output(1, epoch);
        let st_cfg = make_config("image", &static4k, "fill", PlaybackSettings::default());
        let st_b = Binding {
            window: host1.0,
            output: st_out.record.clone(),
            fit: "fill".into(),
            expected_adapter: 0,
            assignment: st_cfg.clone(),
            effective_rate: 1000,
        initial_transition_poster: None,
        };
        let mut st_vec = vec![st_out];
        let mut st_sess = VideoSession::new(control.0, st_cfg, vec![st_b])?;
        st_sess.set_ignore_dxgi_occlusion_for_harness(true);
        admit_all(&st_sess, &mut st_vec)?;
        sleep_pumping(Duration::from_millis(700));
        let mut vis_s = PlaybackSettings::default();
        vis_s.visual.values = [20, 15, 25, 0, 15];
        st_sess.settings(&vis_s, 1000);
        st_sess.set_fit(None, "center");
        sleep_pumping(Duration::from_millis(300));
        let st_snap = st_sess.snapshot(true);
        let after_static = sample_current().ok_or_else(|| Error::new("after_static"))?;
        let st_qos = st_snap
            .get("qos")
            .and_then(|q| q.str_field("applied"))
            .unwrap_or("unknown");
        let st_ws_mb =
            (after_static.private_working_set_bytes as f64) / (1024.0 * 1024.0);
        let st_delta_commit_mb =
            (after_static.private_bytes as f64 - before_static.private_bytes as f64)
                / (1024.0 * 1024.0);
        let st_err = st_sess.error();
        let st_pres = snap_counter(&st_snap, "presents");
        st_sess.stop();
        drop(st_sess);
        println!(
            "[STATIC4K] presents={st_pres} qos={st_qos} ws={st_ws_mb:.2}MB delta_commit={st_delta_commit_mb:+.2}MB err='{st_err}'"
        );
        if !st_err.is_empty() || st_pres < 2 || st_qos != "EcoQoS" {
            return Err(Error::new(format!(
                "Static 4K verification failed: err='{st_err}' presents={st_pres} qos={st_qos}"
            )));
        }
    }

    // fps_cap = 30 verification
    {
        epoch += 1;
        let cap_out = build_output(1, epoch);
        let mut cap_s = PlaybackSettings::default();
        cap_s.fps_cap = 30;
        let cap_cfg = make_config("video", &loop2s, "fill", cap_s);
        let cap_b = Binding {
            window: host1.0,
            output: cap_out.record.clone(),
            fit: "fill".into(),
            expected_adapter: 0,
            assignment: cap_cfg.clone(),
            effective_rate: 1000,
        initial_transition_poster: None,
        };
        let mut cap_vec = vec![cap_out];
        let mut cap_sess = VideoSession::new(control.0, cap_cfg, vec![cap_b])?;
        cap_sess.set_ignore_dxgi_occlusion_for_harness(true);
        admit_all(&cap_sess, &mut cap_vec)?;
        sleep_pumping(Duration::from_millis(400));
        let p0 = snap_counter(&cap_sess.snapshot(false), "presents");
        sleep_pumping(Duration::from_millis(2000));
        let p1 = snap_counter(&cap_sess.snapshot(false), "presents");
        let cap_err = cap_sess.error();
        cap_sess.stop();
        drop(cap_sess);
        let cap_delta = p1.saturating_sub(p0);
        println!("[FPS_CAP_30] 2s_presents={cap_delta} err='{cap_err}'");
        if !cap_err.is_empty() || !(45..=72).contains(&cap_delta) {
            return Err(Error::new(format!(
                "fps_cap=30 verification failed: 2s_presents={cap_delta} err='{cap_err}'"
            )));
        }
    }

    // Corrupt rejection & Unicode playback verification
    {
        epoch += 1;
        let bad_out = build_output(1, epoch);
        let bad_cfg = make_config("video", &corrupt_mp4, "fill", PlaybackSettings::default());
        let bad_b = Binding {
            window: host1.0,
            output: bad_out.record.clone(),
            fit: "fill".into(),
            expected_adapter: 0,
            assignment: bad_cfg.clone(),
            effective_rate: 1000,
        initial_transition_poster: None,
        };
        let mut bad_vec = vec![bad_out];
        let mut bad_sess = VideoSession::new(control.0, bad_cfg, vec![bad_b])?;
        bad_sess.set_ignore_dxgi_occlusion_for_harness(true);
        admit_all(&bad_sess, &mut bad_vec)?;
        sleep_pumping(Duration::from_millis(600));
        let bad_err = bad_sess.error();
        bad_sess.stop();
        drop(bad_sess);
        if bad_err.is_empty() {
            return Err(Error::new("Corrupt media should report non-empty error"));
        }

        epoch += 1;
        let uni_out = build_output(1, epoch);
        let uni_cfg = make_config("video", &unicode_mp4, "fill", PlaybackSettings::default());
        let uni_b = Binding {
            window: host1.0,
            output: uni_out.record.clone(),
            fit: "fill".into(),
            expected_adapter: 0,
            assignment: uni_cfg.clone(),
            effective_rate: 1000,
        initial_transition_poster: None,
        };
        let mut uni_vec = vec![uni_out];
        let mut uni_sess = VideoSession::new(control.0, uni_cfg, vec![uni_b])?;
        uni_sess.set_ignore_dxgi_occlusion_for_harness(true);
        admit_all(&uni_sess, &mut uni_vec)?;
        sleep_pumping(Duration::from_millis(800));
        let uni_snap = uni_sess.snapshot(false);
        let uni_err = uni_sess.error();
        let uni_pres = snap_counter(&uni_snap, "presents");
        uni_sess.stop();
        drop(uni_sess);
        println!("[CORRUPT+UNICODE] corrupt_rejected=true unicode_presents={uni_pres} err='{uni_err}'");
        if !uni_err.is_empty() || uni_pres < 10 {
            return Err(Error::new("Unicode asset verification failed"));
        }
    }

    // Software decode RGB32 fallback verification
    {
        epoch += 1;
        let sw_out = build_output(1, epoch);
        let sw_cfg = make_config("video", &loop2s, "fill", PlaybackSettings::default());
        let sw_b = Binding {
            window: host1.0,
            output: sw_out.record.clone(),
            fit: "fill".into(),
            expected_adapter: 0,
            assignment: sw_cfg.clone(),
            effective_rate: 1000,
        initial_transition_poster: None,
        };
        let mut sw_vec = vec![sw_out];
        let mut sw_sess = VideoSession::new(control.0, sw_cfg, vec![sw_b])?;
        sw_sess.set_ignore_dxgi_occlusion_for_harness(true);
        sw_sess.set_force_software_decode_for_harness(true);
        admit_all(&sw_sess, &mut sw_vec)?;
        sleep_pumping(Duration::from_millis(800));
        let sw_snap = sw_sess.snapshot(false);
        let sw_err = sw_sess.error();
        let sw_pres = snap_counter(&sw_snap, "presents");
        sw_sess.stop();
        drop(sw_sess);
        println!("[SW_FALLBACK] presents={sw_pres} err='{sw_err}'");
        if !sw_err.is_empty() || sw_pres < 10 {
            return Err(Error::new(format!(
                "Software decode RGB32 fallback verification failed: presents={sw_pres} err='{sw_err}'"
            )));
        }
    }

    // Feature checks: GlobalHotkeys, APP_RULE, Auto-Switch
    {
        let mut hk = GlobalHotkeys::new();
        let mut specs = ["", "", "", ""];
        hk.register_bindings(control.0, specs);
        if hk.active_count() == 0 {
            // Live runtime already owns default hotkeys on this desktop; test isolated bindings.
            specs = [
                "Ctrl+Alt+Shift+F9",
                "Ctrl+Alt+Shift+F10",
                "Ctrl+Alt+Shift+F11",
                "Ctrl+Alt+Shift+F12",
            ];
            hk.register_bindings(control.0, specs);
        }
        let registered = hk.active_count();
        let hk_json = hk.json().dump();
        assert!(
            registered >= 1,
            "expected at least 1 global hotkey registered, got {registered} ({hk_json})"
        );

        let mut hk_conflict = GlobalHotkeys::new();
        hk_conflict.register_bindings(host1.0, specs);
        assert_eq!(
            hk_conflict.active_count(),
            0,
            "already-registered global hotkeys must not double-register"
        );

        hk.unregister();
        assert_eq!(hk.active_count(), 0);

        hk_conflict.register_bindings(host1.0, specs);
        assert_eq!(
            hk_conflict.active_count(),
            registered,
            "unregistering must release every OS hotkey slot cleanly"
        );
        hk_conflict.unregister();
        assert_eq!(hk_conflict.active_count(), 0);

        let rules = parse_pause_apps_csv("obs64.exe, blender.exe");
        assert!(matches_pause_app(&rules, "obs64.exe"));
        assert!(!matches_pause_app(&rules, "notepad.exe"));
        let dec = output_policy(
            &BehaviorSettings::default(),
            &PolicyObservation {
                app_rule: true,
                ..Default::default()
            },
        );
        assert_eq!(dec.local & APP_RULE, APP_RULE);

        let mut beh = BehaviorSettings::default();
        beh.auto_switch_mode = "theme".into();
        beh.day_path = "C:\\day.mp4".into();
        beh.night_path = "C:\\night.mp4".into();
        assert_eq!(evaluate_auto_switch(&beh, true, 12).unwrap().0, "C:\\day.mp4");
        assert_eq!(evaluate_auto_switch(&beh, false, 12).unwrap().0, "C:\\night.mp4");
        beh.auto_switch_mode = "schedule".into();
        beh.day_hour = 7;
        beh.night_hour = 19;
        assert_eq!(evaluate_auto_switch(&beh, false, 12).unwrap().0, "C:\\day.mp4");
        assert_eq!(evaluate_auto_switch(&beh, true, 22).unwrap().0, "C:\\night.mp4");
        println!(
            "[AUTOMATION] hotkeys_count={registered} hotkeys={hk_json} app_rule_gate=ok auto_switch_ok=true"
        );
    }

    println!("=== TEST 6: MICRO-BENCHMARKS (AFTER) ===");
    {
        let mut s = String::from("{\"big\":\"");
        for i in 0..64000 {
            s.push((b'a' + (i % 26) as u8) as char);
        }
        s.push_str("\",\"arr\":[1,2,3,4,5]}");
        let t0 = Instant::now();
        for _ in 0..5 {
            let j = Json::parse(&s)?;
            std::hint::black_box(j);
        }
        let json_64kb_ms = t0.elapsed().as_secs_f64() * 1000.0 / 5.0;

        let out_dir = std::env::temp_dir().join("litewall-after-poster");
        let _ = std::fs::remove_dir_all(&out_dir);
        let mapping = litewall_core::output_topology::OutputMapping {
            monitor: "m1".into(),
            bounds: litewall_core::coverage::Rect::new(0, 0, 1920, 1080),
            refresh_numerator: 60,
            refresh_denominator: 1,
            ..Default::default()
        };
        let _ = litewall_win::imaging::compose_output_poster(
            &static4k,
            &mapping,
            "fill",
            Some(&out_dir),
        )?;
        let t1 = Instant::now();
        for _ in 0..5 {
            let _ = litewall_win::imaging::compose_output_poster(
                &static4k,
                &mapping,
                "fill",
                Some(&out_dir),
            )?;
        }
        let poster_repeat_ms = t1.elapsed().as_secs_f64() * 1000.0 / 5.0;
        let _ = std::fs::remove_dir_all(&out_dir);

        let t2 = Instant::now();
        let gif_summary = litewall_win::imaging::inspect_gif_first_frame(&anim_gif)?;
        let gif_preview_ms = t2.elapsed().as_secs_f64() * 1000.0;
        let gif_alloc_mb = gif_summary.still.pixels.len() as f64 / 1_048_576.0;

        let t3 = Instant::now();
        let img_preview =
            litewall_win::imaging::read_image_metadata_and_preview(&static4k, 1280, 720)?;
        let img_preview_ms = t3.elapsed().as_secs_f64() * 1000.0;
        let img_alloc_mb = img_preview.still.pixels.len() as f64 / 1_048_576.0;

        println!(
            "[AFTER_MICRO] json_64kb_ms={json_64kb_ms:.3} poster_repeat_ms={poster_repeat_ms:.3} gif_preview_ms={gif_preview_ms:.3} gif_alloc_mb={gif_alloc_mb:.2} img_preview_ms={img_preview_ms:.3} img_alloc_mb={img_alloc_mb:.2}"
        );
    }

    println!("ALL_SOAK_VERIFY_PASSED");
    Ok(())
}
