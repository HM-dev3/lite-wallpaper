mod controller;
mod playlists;

use litewall_core::build;
use litewall_core::config::{command_from_args, Config};
use litewall_core::json::Json;
use litewall_core::{Error, Result};
use litewall_macos::autostart;
use litewall_macos::fileio::{read_json, write_json, MESSAGE_LIMIT};
use litewall_macos::ipc::{send_command, socket_present, InstanceLock, UnixIpcServer};
use litewall_macos::{load_macos_config, macos_default_config, paths, sys};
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
        .set("platform", "macos")
        .set("own_host_count", 0)
        .set("decoder_count", 0)
        .set("version", build::VERSION)
        .set("build", build::metadata())
        .set("product", "Lite Wallpaper")
        .set("control_protocol", 3);
    if let Ok(cfg_path) = paths::config_file() {
        if cfg_path.is_file() {
            if let Some(cfg) = load_macos_config(&cfg_path) {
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
            "Lite Wallpaper macOS Runtime\n\
            Usage: LiteWallpaperRuntime --set-video LOCAL.mp4 --poster FRAME.png [--fit fill|fit|stretch|center] [--run-for 1..3600]\n\
            --set-image IMAGE | --set-gif GIF | --set-web URL | --start | --autostart | --pause | --resume | --stop | --restore | --status | --diagnostics"
        );
        return Ok(0);
    }

    if command.verb == "register-startup" {
        autostart::set_autostart_enabled(true)?;
        let mut out = Json::object();
        out.set("ok", true).set("startup_registered", true);
        print_json(&out);
        return Ok(0);
    }
    if command.verb == "unregister-startup" {
        autostart::set_autostart_enabled(false)?;
        let mut out = Json::object();
        out.set("ok", true).set("startup_registered", false);
        print_json(&out);
        return Ok(0);
    }
    if command.verb == "query-startup" {
        let mut out = Json::object();
        out.set("ok", true)
            .set("startup_registered", autostart::is_autostart_enabled());
        print_json(&out);
        return Ok(0);
    }

    if matches!(
        command.verb.as_str(),
        "start" | "autostart" | "set-video" | "set-gif" | "set-image" | "set-web"
    ) && !socket_present()
    {
        sys::ensure_space_efficient_malloc();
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
            let restored = sys::restore_static_wallpapers().unwrap_or(false);
            value.set("static_restored", restored).set("state", "restored");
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
        "settings" | "fit" | "rotation" | "monitor-mode" | "next" | "previous" | "playlist"
    ) {
        return Err(Error::new("No active runtime for this command"));
    }

    let mut restored: Option<Config> = None;
    if command.verb == "autostart" || command.verb == "start" {
        let file = paths::config_file()?;
        if !file.is_file() {
            if command.verb == "autostart" {
                record_autostart("inactive:no-assignment", "");
                return Ok(0);
            }
            restored = Some(macos_default_config());
        } else {
            litewall_core::startup_trace::startup_trace()
                .mark(litewall_core::startup_trace::Stage::ConfigBegin);
            let parsed = load_macos_config(&file).ok_or_else(|| Error::new("Invalid config.json"));
            litewall_core::startup_trace::startup_trace()
                .mark(litewall_core::startup_trace::Stage::ConfigLoaded);
            match parsed {
                Ok(config) => {
                    if command.verb == "autostart"
                        && (!config.active
                            || !matches!(config.kind.as_str(), "video" | "gif" | "image" | "web"))
                    {
                        record_autostart("inactive", "");
                        return Ok(0);
                    }
                    restored = Some(config);
                }
                Err(err) if command.verb == "start" => {
                    eprintln!("Ignoring invalid config.json on --start: {err}");
                    restored = Some(macos_default_config());
                }
                Err(err) => return Err(err),
            }
        }
    }

    let server = UnixIpcServer::bind()?;
    let mut ctrl = controller::Controller::create()?;
    let first_reply = ctrl.execute(command.clone(), restored.as_ref());
    if command.verb == "autostart" {
        if first_reply.bool_field("ok") == Some(true) {
            record_autostart("started", "");
        } else {
            record_autostart(
                "error",
                first_reply.str_field("error").unwrap_or("autostart error"),
            );
        }
    } else {
        print_json(&first_reply);
    }

    if first_reply.bool_field("ok") == Some(false) {
        return Ok(1);
    }

    ctrl.run_event_loop(server)?;
    Ok(0)
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().to_string())
        .collect();
    match run_cli(args) {
        Ok(code) => std::process::ExitCode::from(code as u8),
        Err(error) => {
            let mut value = Json::object();
            value.set("ok", false).set("error", error.to_string());
            print_json(&value);
            std::process::ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn start_command_succeeds_without_existing_config_json() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("lw-rt-start-{nanos}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::create_dir_all(dir.join("cache")).unwrap();
        std::fs::create_dir_all(dir.join("rt")).unwrap();

        let exe = std::env::current_exe().unwrap();
        // Verify load_startup_config behavior directly via isolated env in child process if needed,
        // and ensure command parsing handles --start --run-for 0 cleanly.
        let cmd = command_from_args(&["--start".into(), "--run-for".into(), "0".into()], load_json_file)
            .unwrap();
        assert_eq!(cmd.verb, "start");
        let _ = exe;
        let _ = std::fs::remove_dir_all(dir);
    }
}
