mod app;
mod canvas;
mod ffi;
mod layout;
mod render;
mod social_links;

use app::App;
use canvas::Canvas;
use ffi::{
    lw_ui_host_quit, lw_ui_host_request_redraw, lw_ui_host_run, LwUiEvent, LW_UI_EV_CLOSE,
    LW_UI_EV_FILE_DROP, LW_UI_EV_FOCUS, LW_UI_EV_KEY_DOWN, LW_UI_EV_MOUSE_DOWN,
    LW_UI_EV_MOUSE_MOVE, LW_UI_EV_MOUSE_UP, LW_UI_EV_RENDER, LW_UI_EV_SCROLL, LW_UI_EV_TEXT_INPUT,
    LW_UI_EV_TICK,
};
use layout::{PAGE_DESKTOP, PAGE_PLAYLISTS, PAGE_PREFERENCES, PAGE_WALLPAPER, PAGE_WIDGETS};
use litewall_core::config::Command;
use litewall_macos::{autostart, ipc, paths, sys};
use std::ffi::{c_void, CStr, CString};
use std::path::PathBuf;

struct CliOptions {
    page: i32,
    render_preview: Option<PathBuf>,
    width: u32,
    height: u32,
    run_for: u32,
    uninstall: bool,
    help: bool,
}

fn parse_cli(args: &[String]) -> CliOptions {
    let mut opts = CliOptions {
        page: PAGE_WALLPAPER,
        render_preview: None,
        width: 1280,
        height: 800,
        run_for: 0,
        uninstall: false,
        help: false,
    };
    let mut idx = 0usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--help" | "-h" => opts.help = true,
            "--uninstall" => opts.uninstall = true,
            "--page" => {
                idx += 1;
                if let Some(val) = args.get(idx) {
                    opts.page = match val.to_ascii_lowercase().as_str() {
                        "playlists" | "1" => PAGE_PLAYLISTS,
                        "preferences" | "settings" | "2" => PAGE_PREFERENCES,
                        "desktop" | "3" => PAGE_DESKTOP,
                        "widgets" | "4" => PAGE_WIDGETS,
                        _ => PAGE_WALLPAPER,
                    };
                }
            }
            "--render-preview" => {
                idx += 1;
                if let Some(val) = args.get(idx) {
                    opts.render_preview = Some(PathBuf::from(val));
                }
            }
            "--width" => {
                idx += 1;
                if let Some(w) = args.get(idx).and_then(|v| v.parse::<u32>().ok()) {
                    opts.width = w.clamp(1020, 3840);
                }
            }
            "--height" => {
                idx += 1;
                if let Some(h) = args.get(idx).and_then(|v| v.parse::<u32>().ok()) {
                    opts.height = h.clamp(620, 2160);
                }
            }
            "--run-for" => {
                idx += 1;
                if let Some(s) = args.get(idx).and_then(|v| v.parse::<u32>().ok()) {
                    opts.run_for = s.min(3600);
                }
            }
            _ => {}
        }
        idx += 1;
    }
    opts
}

struct HostState {
    app: App,
}

extern "C" fn on_ui_event(ctx: *mut c_void, ev_ptr: *const LwUiEvent) {
    if ctx.is_null() || ev_ptr.is_null() {
        return;
    }
    let state = unsafe { &mut *(ctx as *mut HostState) };
    let ev = unsafe { &*ev_ptr };

    let text = if ev.text.is_null() {
        ""
    } else {
        unsafe { CStr::from_ptr(ev.text) }
            .to_str()
            .unwrap_or("")
    };

    match ev.kind {
        LW_UI_EV_RENDER => {
            if !ev.canvas.is_null() {
                let mut canvas =
                    unsafe { Canvas::from_borrowed(ev.canvas, ev.width, ev.height, ev.scale) };
                state.app.render(&mut canvas);
            }
        }
        LW_UI_EV_TICK => {
            if state.app.tick() || state.app.dirty {
                unsafe { lw_ui_host_request_redraw() };
            }
        }
        LW_UI_EV_MOUSE_MOVE => {
            if state.app.on_mouse_move(ev.x, ev.y) {
                unsafe { lw_ui_host_request_redraw() };
            }
        }
        LW_UI_EV_MOUSE_DOWN => {
            if state.app.on_mouse_down(ev.x, ev.y) {
                unsafe { lw_ui_host_request_redraw() };
            }
        }
        LW_UI_EV_MOUSE_UP => {
            if state.app.on_mouse_up(ev.x, ev.y) {
                unsafe { lw_ui_host_request_redraw() };
            }
        }
        LW_UI_EV_SCROLL => {
            if state.app.on_scroll(ev.x, ev.y, ev.delta_y) {
                unsafe { lw_ui_host_request_redraw() };
            }
        }
        LW_UI_EV_KEY_DOWN => {
            if state.app.on_key_down(ev.key_code, ev.modifiers, text) {
                unsafe { lw_ui_host_request_redraw() };
            }
        }
        LW_UI_EV_TEXT_INPUT => {
            if state.app.on_text_input(text) {
                unsafe { lw_ui_host_request_redraw() };
            }
        }
        LW_UI_EV_FILE_DROP => {
            if state.app.on_file_drop(text) {
                unsafe { lw_ui_host_request_redraw() };
            }
        }
        LW_UI_EV_FOCUS => {
            state.app.set_window_focused(ev.focused);
        }
        LW_UI_EV_CLOSE => {
            unsafe { lw_ui_host_quit() };
        }
        _ => {}
    }
}

fn run_uninstall() {
    if ipc::socket_present() {
        let mut cmd = Command::default();
        cmd.verb = "restore".into();
        let _ = ipc::send_command(&cmd);
    }
    let _ = autostart::set_autostart_enabled(false);
    let _ = sys::restore_static_wallpapers();
    if let Ok(rdir) = paths::runtime_dir() {
        let _ = std::fs::remove_dir_all(rdir);
    }
    println!("Lite Wallpaper macOS runtime restored and unregistered.");
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().to_string())
        .collect();
    let opts = parse_cli(&args);

    if opts.help {
        println!(
            "Lite Wallpaper macOS Studio\n\
            Usage: LiteWallpaper [--page wallpaper|playlists|preferences|desktop|widgets] \
            [--render-preview OUT.png] [--width W] [--height H] [--run-for SECS] [--uninstall]"
        );
        return std::process::ExitCode::SUCCESS;
    }

    if opts.uninstall {
        run_uninstall();
        return std::process::ExitCode::SUCCESS;
    }

    if let Some(preview_path) = opts.render_preview {
        let mut app = App::new(opts.page, false);
        let mut canvas = Canvas::new(opts.width, opts.height, 2.0);
        app.render(&mut canvas);
        if canvas.save_png(&preview_path) {
            return std::process::ExitCode::SUCCESS;
        }
        eprintln!("Failed to save preview PNG to {}", preview_path.display());
        return std::process::ExitCode::from(1);
    }

    sys::ensure_space_efficient_malloc();

    let mut host = Box::new(HostState {
        app: App::new(opts.page, true),
    });
    let ctx_ptr = (&mut *host as *mut HostState) as *mut c_void;
    let title = CString::new("Lite Wallpaper").unwrap();
    unsafe {
        lw_ui_host_run(
            title.as_ptr(),
            opts.width,
            opts.height,
            opts.run_for,
            on_ui_event,
            ctx_ptr,
        );
    }
    std::process::ExitCode::SUCCESS
}
