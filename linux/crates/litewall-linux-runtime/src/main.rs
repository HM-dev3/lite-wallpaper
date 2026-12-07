mod controller;
mod playlists;

use litewall_core::build;
use litewall_core::config::{command_from_args, Config};
use litewall_core::json::Json;
use litewall_core::{Error, Result};
use litewall_linux::fileio::{read_json, write_json, MESSAGE_LIMIT};
use litewall_linux::ipc::{send_command, socket_present, InstanceLock, UnixIpcServer};
use litewall_linux::{paths, plasma};
use std::path::Path;

fn print_json(value: &Json) {
    println!("{}", value.dump());
}

fn load_json_file(path: &str) -> Result<Json> {
    read_json(Path::new(path), MESSAGE_LIMIT)
}

fn record_autostart(stage: &str, error: &str) {
    let _ = (|| -> Result<()> {
        let mut value = Json::object();
        value
            .set("stage", stage)
            .set("error", error)
            .set("pid", f64::from(std::process::id()))
            .set("build", build::metadata())
            .set(
                "startup",
                litewall_core::startup_trace::startup_trace().json(),
            );
        write_json(&paths::data_dir()?.join("last-autostart.json"), &value)
    })();
}

fn not_running_status() -> Json {
    let mut value = Json::object();
    value
        .set("ok", true)
        .set("state", "not-running")
        .set("platform", "linux")
        .set("own_host_count", 0)
        .set("decoder_count", 0)
        .set("version", build::VERSION)
        .set("build", build::metadata())
        .set("product", "Lite Wallpaper")
        .set("control_protocol", 3);
    if let Ok(cfg_path) = paths::config_file() {
        if cfg_path.is_file() {
            if let Ok(cfg) = read_json(&cfg_path, MESSAGE_LIMIT).and_then(|v| Config::parse(&v)) {
                value.set("configuration", cfg.json());
            }
        }
    }
    if let Ok(last_path) = paths::last_status_file() {
        if last_path.is_file() {
            if let Ok(last) = read_json(&last_path, MESSAGE_LIMIT) {
                value.set("last_run", last);
            }
        }
    }
    value
}

fn run_cli(args: Vec<String>) -> Result<i32> {
    let command = command_from_args(&args, load_json_file)?;
    if command.verb == "help" {
        println!(
            "Lite Wallpaper Linux Runtime\nUsage: litewallpaper-runtime --set-video LOCAL.mp4 --poster FRAME.png [--fit fill|fit|stretch|center] [--run-for 1..3600]\n--set-image IMAGE | --set-gif GIF | --start | --autostart | --pause | --resume | --stop | --restore | --status | --diagnostics"
        );
        return Ok(0);
    }

    let lock = InstanceLock::try_acquire()?;
    if lock.is_none() {
        if socket_present() {
            if command.verb == "autostart" {
                record_autostart("existing-owner", "");
                return Ok(0);
            }
            let response = send_command(&command)?;
            print_json(&response);
            return Ok(if response.bool_field("ok") == Some(false) {
                1
            } else {
                0
            });
        }
        return Err(Error::new("Another runtime instance holds the lock"));
    }

    if matches!(
        command.verb.as_str(),
        "status" | "diagnostics" | "restore" | "stop" | "pause" | "resume"
    ) {
        let mut value = not_running_status();
        if command.verb == "restore" {
            if let Ok(cfg_path) = paths::config_file() {
                if cfg_path.is_file() {
                    if let Ok(mut saved) =
                        read_json(&cfg_path, MESSAGE_LIMIT).and_then(|v| Config::parse(&v))
                    {
                        saved.active = false;
                        let _ = write_json(&cfg_path, &saved.json());
                    }
                }
            }
            if let Ok(st_path) = paths::state_file() {
                let _ = std::fs::remove_file(st_path);
            }
            if let Ok(boot_path) = paths::boot_state_file() {
                let _ = std::fs::remove_file(boot_path);
            }
            let restore_res =
                plasma::restore_original_wallpapers().unwrap_or_else(|_| Json::object());
            value.set("static_restore", restore_res).set("state", "restored");
            print_json(&value);
            return Ok(0);
        }
        print_json(&value);
        return Ok(if command.verb == "pause" || command.verb == "resume" {
            1
        } else {
            0
        });
    }

    if matches!(
        command.verb.as_str(),
        "settings" | "fit" | "monitor-mode" | "next" | "previous" | "playlist"
    ) {
        return Err(Error::new("No active runtime for this command"));
    }

    let mut restored: Option<Config> = None;
    if command.verb == "autostart" || command.verb == "start" {
        let file = paths::config_file()?;
        if command.verb == "autostart" && !file.is_file() {
            record_autostart("inactive:no-assignment", "");
            return Ok(0);
        }
        litewall_core::startup_trace::startup_trace()
            .mark(litewall_core::startup_trace::Stage::ConfigBegin);
        let config = Config::parse(&read_json(&file, MESSAGE_LIMIT)?)?;
        litewall_core::startup_trace::startup_trace()
            .mark(litewall_core::startup_trace::Stage::ConfigLoaded);
        if command.verb == "autostart"
            && (!config.active || !matches!(config.kind.as_str(), "video" | "gif" | "image"))
        {
            record_autostart("inactive", "");
            return Ok(0);
        }
        restored = Some(config);
    }

    if matches!(
        command.verb.as_str(),
        "set-video" | "set-image" | "set-gif"
    ) {
        let source = paths::absolute(Path::new(&command.path))?;
        if !source.is_file() {
            return Err(Error::new("Choose an existing local media file"));
        }
        if command.verb == "set-video" {
            let poster = paths::absolute(Path::new(&command.poster))?;
            if !poster.is_file() {
                return Err(Error::new("Choose an existing local poster image"));
            }
        }
    }

    let mut controller = controller::Controller::create()?;
    let mut ipc = UnixIpcServer::bind()?;
    let response = controller.execute(command.clone(), restored.as_ref());
    if command.verb == "autostart" {
        record_autostart(
            &format!(
                "restored:{}",
                response.str_field("state").unwrap_or("unknown")
            ),
            "",
        );
    }
    print_json(&response);
    use std::io::Write;
    let _ = std::io::stdout().flush();
    if response.bool_field("ok") == Some(false) {
        return Ok(1);
    }
    controller.run(&mut ipc)
}

fn main() {
    let _ = litewall_core::startup_trace::startup_trace();
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|value| value.to_string_lossy().to_string())
        .collect();
    let autostart = std::env::args_os().any(|value| value == "--autostart");
    match run_cli(args) {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            if autostart {
                record_autostart("error", error.message());
            }
            eprintln!("Lite Wallpaper: {error}");
            std::process::exit(2);
        }
    }
}
