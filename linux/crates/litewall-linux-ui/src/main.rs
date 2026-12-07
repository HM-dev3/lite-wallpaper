mod app;
mod canvas;
mod layout;
mod render;
mod social_links;

use app::App;
use canvas::Canvas;
use layout::{PAGE_PLAYLISTS, PAGE_PREFERENCES, PAGE_WALLPAPER};
use softbuffer::{Context, Surface};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Icon, Window, WindowAttributes, WindowId};

const BRAND_PNG: &[u8] = include_bytes!("../../../../assets/branding.png");

struct CliOptions {
    page: i32,
    render_preview: Option<PathBuf>,
    width: u32,
    height: u32,
    run_for: Option<u32>,
    help: bool,
}

fn parse_cli(args: &[String]) -> CliOptions {
    let mut opts = CliOptions {
        page: PAGE_WALLPAPER,
        render_preview: None,
        width: 1280,
        height: 800,
        run_for: None,
        help: false,
    };
    let mut idx = 0usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--help" | "-h" => opts.help = true,
            "--page" => {
                idx += 1;
                if let Some(val) = args.get(idx) {
                    opts.page = match val.to_ascii_lowercase().as_str() {
                        "playlists" | "1" => PAGE_PLAYLISTS,
                        "preferences" | "settings" | "2" => PAGE_PREFERENCES,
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
                    opts.width = w.clamp(640, 3840);
                }
            }
            "--height" => {
                idx += 1;
                if let Some(h) = args.get(idx).and_then(|v| v.parse::<u32>().ok()) {
                    opts.height = h.clamp(480, 2160);
                }
            }
            "--run-for" => {
                idx += 1;
                if let Some(s) = args.get(idx).and_then(|v| v.parse::<u32>().ok()) {
                    opts.run_for = Some(s.min(3600));
                }
            }
            _ => {}
        }
        idx += 1;
    }
    opts
}

fn load_window_icon() -> Option<Icon> {
    let img = image::load_from_memory(BRAND_PNG).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

fn build_hotkey_string(mods: ModifiersState, event: &KeyEvent) -> Option<String> {
    let key_name = match &event.logical_key {
        Key::Named(NamedKey::Space) => "Space".to_string(),
        Key::Named(NamedKey::ArrowLeft) => "Left".to_string(),
        Key::Named(NamedKey::ArrowRight) => "Right".to_string(),
        Key::Named(NamedKey::ArrowUp) => "Up".to_string(),
        Key::Named(NamedKey::ArrowDown) => "Down".to_string(),
        Key::Named(NamedKey::Home) => "Home".to_string(),
        Key::Named(NamedKey::End) => "End".to_string(),
        Key::Named(NamedKey::PageUp) => "PageUp".to_string(),
        Key::Named(NamedKey::PageDown) => "PageDown".to_string(),
        Key::Named(NamedKey::F1) => "F1".to_string(),
        Key::Named(NamedKey::F2) => "F2".to_string(),
        Key::Named(NamedKey::F3) => "F3".to_string(),
        Key::Named(NamedKey::F4) => "F4".to_string(),
        Key::Named(NamedKey::F5) => "F5".to_string(),
        Key::Named(NamedKey::F6) => "F6".to_string(),
        Key::Named(NamedKey::F7) => "F7".to_string(),
        Key::Named(NamedKey::F8) => "F8".to_string(),
        Key::Named(NamedKey::F9) => "F9".to_string(),
        Key::Named(NamedKey::F10) => "F10".to_string(),
        Key::Named(NamedKey::F11) => "F11".to_string(),
        Key::Named(NamedKey::F12) => "F12".to_string(),
        Key::Character(c) => {
            let up = c.trim().to_ascii_uppercase();
            if up.len() == 1 && up.as_bytes()[0].is_ascii_alphanumeric() {
                up
            } else {
                return None;
            }
        }
        _ => return None,
    };

    if !mods.control_key() && !mods.alt_key() && !mods.super_key() && !key_name.starts_with('F') {
        return None;
    }
    let mut parts = Vec::new();
    if mods.super_key() {
        parts.push("Win");
    }
    if mods.control_key() {
        parts.push("Ctrl");
    }
    if mods.alt_key() {
        parts.push("Alt");
    }
    if mods.shift_key() {
        parts.push("Shift");
    }
    parts.push(&key_name);
    Some(parts.join("+"))
}

struct WindowHost {
    started_at: Instant,
    opts: CliOptions,
    app: App,
    window: Option<Arc<Window>>,
    _context: Option<Context<Arc<Window>>>,
    surface: Option<Surface<Arc<Window>, Arc<Window>>>,
    canvas: Canvas,
    cursor_x: f32,
    cursor_y: f32,
    modifiers: ModifiersState,
    first_frame_logged: bool,
}

impl WindowHost {
    fn new(opts: CliOptions) -> Self {
        let app = App::new(opts.page, true);
        let canvas = Canvas::new(opts.width, opts.height, 1.0);
        Self {
            started_at: Instant::now(),
            opts,
            app,
            window: None,
            _context: None,
            surface: None,
            canvas,
            cursor_x: 0.0,
            cursor_y: 0.0,
            modifiers: ModifiersState::empty(),
            first_frame_logged: false,
        }
    }

    fn present_frame(&mut self) {
        let Some(win) = self.window.as_ref() else {
            return;
        };
        let scale = win.scale_factor().clamp(1.0, 3.0) as f32;
        let phys = win.inner_size();
        if phys.width == 0 || phys.height == 0 {
            return;
        }
        let logical_w = ((phys.width as f32) / scale).round().max(1.0) as u32;
        let logical_h = ((phys.height as f32) / scale).round().max(1.0) as u32;
        self.canvas.resize(logical_w, logical_h, scale);
        self.app.render(&mut self.canvas);

        let (pw, ph) = self.canvas.physical_size();
        if let Some(surface) = self.surface.as_mut() {
            if let (Some(nw), Some(nh)) = (NonZeroU32::new(pw), NonZeroU32::new(ph)) {
                if surface.resize(nw, nh).is_ok() {
                    if let Ok(mut buf) = surface.buffer_mut() {
                        self.canvas.write_softbuffer_u32(&mut buf);
                        let _ = buf.present();
                        if !self.first_frame_logged {
                            self.first_frame_logged = true;
                            let ms = self.started_at.elapsed().as_secs_f64() * 1000.0;
                            eprintln!("litewallpaper first_frame_ms={ms:.1}");
                        }
                    }
                }
            }
        }
    }
}

impl ApplicationHandler for WindowHost {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut attrs = WindowAttributes::default()
            .with_title("Lite Wallpaper")
            .with_inner_size(LogicalSize::new(
                f64::from(self.opts.width),
                f64::from(self.opts.height),
            ))
            .with_min_inner_size(LogicalSize::new(920.0, 600.0));
        if let Some(icon) = load_window_icon() {
            attrs = attrs.with_window_icon(Some(icon));
        }
        match event_loop.create_window(attrs) {
            Ok(win) => {
                let arc = Arc::new(win);
                let ctx = Context::new(arc.clone()).ok();
                let surf = ctx
                    .as_ref()
                    .and_then(|c| Surface::new(c, arc.clone()).ok());
                arc.request_redraw();
                self.window = Some(arc);
                self._context = ctx;
                self.surface = surf;
            }
            Err(e) => {
                eprintln!("litewallpaper window creation failed: {e}");
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Focused(f) => self.app.set_window_focused(f),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => self.present_frame(),
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self
                    .window
                    .as_ref()
                    .map(|w| w.scale_factor() as f32)
                    .unwrap_or(1.0);
                self.cursor_x = position.x as f32 / scale;
                self.cursor_y = position.y as f32 / scale;
                if self.app.on_cursor_moved(self.cursor_x, self.cursor_y) {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let redraw = match state {
                    ElementState::Pressed => {
                        self.app.on_mouse_down(self.cursor_x, self.cursor_y)
                    }
                    ElementState::Released => self.app.on_mouse_up(self.cursor_x, self.cursor_y),
                };
                if redraw {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 24.0) as f32,
                };
                if self.app.on_scroll(dy) {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    let bs = matches!(event.logical_key, Key::Named(NamedKey::Backspace));
                    let enter = matches!(event.logical_key, Key::Named(NamedKey::Enter));
                    let esc = matches!(event.logical_key, Key::Named(NamedKey::Escape));
                    let txt = event.text.as_deref();
                    let hk = build_hotkey_string(self.modifiers, &event);
                    if self.app.on_key_event(txt, bs, enter, esc, hk) {
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                }
            }
            WindowEvent::DroppedFile(path) => {
                self.app.on_drop_files(vec![path]);
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(secs) = self.opts.run_for {
            if self.started_at.elapsed() >= Duration::from_secs(u64::from(secs)) {
                event_loop.exit();
                return;
            }
        }
        if self.app.tick() {
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(250),
        ));
    }
}

fn wayland_socket_available() -> bool {
    let Ok(wl) = std::env::var("WAYLAND_DISPLAY") else {
        return false;
    };
    let trimmed = wl.trim();
    if trimmed.is_empty() {
        return false;
    }
    let path = PathBuf::from(trimmed);
    if path.is_absolute() {
        return path.exists();
    }
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .map(|d| d.join(trimmed).exists())
        .unwrap_or(false)
}

fn create_resilient_event_loop() -> EventLoop<()> {
    use winit::platform::x11::EventLoopBuilderExtX11;
    let force_x11 = std::env::var("WINIT_UNIX_BACKEND")
        .ok()
        .is_some_and(|v| v.eq_ignore_ascii_case("x11"))
        || !wayland_socket_available();
    if force_x11 {
        if let Ok(el) = EventLoop::builder().with_x11().build() {
            return el;
        }
    }
    if let Ok(el) = EventLoop::new() {
        return el;
    }
    EventLoop::builder()
        .with_x11()
        .build()
        .expect("create winit event loop")
}

fn main() {
    let started = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = parse_cli(&args);
    if opts.help {
        println!(
            "Lite Wallpaper Linux Studio\nUsage: litewallpaper [--page wallpaper|playlists|preferences] [--render-preview OUT.png] [--width W] [--height H] [--run-for SECS]"
        );
        return;
    }

    if let Some(out_path) = opts.render_preview {
        let mut app = App::new(opts.page, false);
        let mut canvas = Canvas::new(opts.width, opts.height, 1.0);
        app.render(&mut canvas);
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        if let Err(err) = canvas.save_png(&out_path) {
            eprintln!("litewallpaper: {err}");
            std::process::exit(1);
        }
        println!("preview_rendered_ms={ms:.1} path={}", out_path.display());
        return;
    }

    let event_loop = create_resilient_event_loop();
    let mut host = WindowHost::new(opts);
    event_loop.run_app(&mut host).expect("run event loop");
}
