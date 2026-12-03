#![windows_subsystem = "windows"]

mod controller;
mod playlists;

use litewall_core::build;
use litewall_core::config::{command_from_args, Config};
use litewall_core::json::Json;
use litewall_core::{Error, Result};
use litewall_win::error::{hr, require};
use litewall_win::fileio::{clear_fatal_exit, read_fatal_exit, read_json, write_json};
use litewall_win::ipc::{local_identity, send_command, PipeServer};
use litewall_win::{paths, session};
use windows::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcessId, ReleaseMutex, WaitForSingleObject,
};

struct Apartment {
    initialized: bool,
}

impl Apartment {
    fn new() -> Result<Self> {
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if result.is_err() {
            return Err(Error::new(format!("control COM: {result:?}")));
        }
        Ok(Self {
            initialized: result.is_ok(),
        })
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { CoUninitialize() };
        }
    }
}

fn print_json(value: &Json) {
    println!("{}", value.dump());
}

fn record_autostart(stage: &str, error: &str) {
    let _ = (|| -> Result<()> {
        let mut value = Json::object();
        value
            .set("stage", stage)
            .set("error", error)
            .set("pid", f64::from(unsafe { GetCurrentProcessId() }))
            .set("build", build::metadata())
            .set(
                "startup",
                litewall_core::startup_trace::startup_trace().json(),
            )
            .set("utc_filetime", session::now_filetime().to_string());
        if let Ok(path) = paths::executable() {
            value.set("executable", path.to_string_lossy().to_string());
        }
        write_json(
            &paths::data_directory()?.join("last-autostart.json"),
            &value,
        )
    })();
}

fn not_running_status() -> Json {
    let mut value = Json::object();
    value
        .set("state", "not-running")
        .set("own_host_count", 0)
        .set("decoder_count", 0)
        .set("version", build::VERSION)
        .set("build", build::metadata())
        .set("product", "Lite Wallpaper")
        .set("control_protocol", 3)
        .set("windows_build", f64::from(session::windows_build()));
    if let Ok(directory) = paths::data_directory() {
        if directory.join("config.json").is_file() {
            let _ = read_json(
                &directory.join("config.json"),
                litewall_win::fileio::MESSAGE_LIMIT,
            )
            .and_then(|value| Config::parse(&value))
            .map(|config| {
                value.set("configuration", config.json());
            });
        }
        if directory.join("last-status.json").is_file() {
            if let Ok(last) = read_json(
                &directory.join("last-status.json"),
                litewall_win::fileio::MESSAGE_LIMIT,
            ) {
                if last
                    .get("build")
                    .and_then(|build| build.str_field("commit"))
                    == Some(build::COMMIT)
                {
                    value.set("last_run", last);
                }
            }
        }
    }
    let exit = read_fatal_exit();
    if exit.is_object() {
        value
            .set("last_exit", exit)
            .set(
                "last_exit_guidance",
                "Lite Wallpaper stopped after a terminal media failure. Open Lite Wallpaper and press Apply, or run LiteWallpaper.Runtime --start, to relaunch playback.",
            );
    }
    value
}

fn load_json_file(path: &str) -> Result<Json> {
    read_json(
        std::path::Path::new(path),
        litewall_win::fileio::MESSAGE_LIMIT,
    )
}

fn run_cli(args: Vec<String>) -> Result<i32> {
    let command = command_from_args(&args, load_json_file)?;
    if command.verb == "help" {
        println!("Lite Wallpaper beta: --set-video LOCAL.mp4 --poster FRAME.png [--fit fill|fit|stretch] [--run-for 1..3600]\n--set-image IMAGE | --start | --pause | --resume | --stop | --restore | --status | --diagnostics | --fix-fit\n--fix-fit sets the Windows wallpaper fit to Fill when a global Span fit blocks motion (it changes the fit for all displays).");
        return Ok(0);
    }
    let identity = local_identity()?;
    let mut descriptor = windows::Win32::Security::PSECURITY_DESCRIPTOR::default();
    hr(
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                windows::core::PCWSTR(identity.sddl.as_ptr()),
                1,
                &mut descriptor,
                None,
            )
        },
        "instance ACL",
    )?;
    let security = windows::Win32::Security::SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<windows::Win32::Security::SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    let mutex = unsafe {
        CreateMutexW(
            Some(&security),
            false,
            windows::core::PCWSTR(identity.mutex.as_ptr()),
        )
    };
    unsafe {
        windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            descriptor.0,
        )));
    }
    let mutex =
        litewall_win::OwnedHandle::new(litewall_win::error::hr(mutex, "single instance mutex")?)
            .ok_or_else(|| Error::new("single instance mutex"))?;
    let ownership = unsafe {
        WaitForSingleObject(
            mutex.get(),
            if command.verb == "autostart" { 5000 } else { 0 },
        )
    };
    require(
        ownership == WAIT_OBJECT_0 || ownership == WAIT_ABANDONED || ownership == WAIT_TIMEOUT,
        "instance ownership",
    )?;
    let mut owned = ownership != WAIT_TIMEOUT;
    if !owned {
        if !litewall_win::ipc::pipe_present(&identity) {
            let retry = unsafe { WaitForSingleObject(mutex.get(), 2000) };
            if retry != WAIT_OBJECT_0 && retry != WAIT_ABANDONED {
                return Err(Error::new("IPC availability"));
            }
            owned = true;
        } else {
            let fallback = (|| -> Result<i32> {
                if command.verb == "autostart" {
                    record_autostart("existing-owner", "");
                    return Ok(0);
                }
                let response = send_command(&identity, &command)?;
                print_json(&response);
                Ok(if response.bool_field("ok") == Some(false) {
                    1
                } else {
                    0
                })
            })();
            match fallback {
                Ok(code) => return Ok(code),
                Err(_) => {
                    let retry = unsafe { WaitForSingleObject(mutex.get(), 2000) };
                    if retry != WAIT_OBJECT_0 && retry != WAIT_ABANDONED {
                        return Err(Error::new("IPC availability"));
                    }
                    owned = true;
                }
            }
        }
    }
    struct Lease<'a> {
        handle: &'a litewall_win::OwnedHandle,
        owned: bool,
    }
    impl Drop for Lease<'_> {
        fn drop(&mut self) {
            if self.owned {
                unsafe {
                    let _ = ReleaseMutex(self.handle.get());
                }
            }
        }
    }
    let _lease = Lease {
        handle: &mutex,
        owned,
    };
    if matches!(
        command.verb.as_str(),
        "status" | "diagnostics" | "restore" | "stop" | "pause" | "resume"
    ) {
        let mut value = not_running_status();
        if command.verb == "restore" {
            let _apartment = Apartment::new()?;
            if let Ok(directory) = paths::data_directory() {
                let file = directory.join("config.json");
                if file.is_file() {
                    if let Ok(saved) = read_json(&file, litewall_win::fileio::MESSAGE_LIMIT)
                        .and_then(|value| Config::parse(&value))
                    {
                        let mut saved = saved;
                        saved.active = false;
                        let _ = write_json(&file, &saved.json());
                    }
                }
            }
            value.set(
                "static_restore",
                litewall_win::wallpaper::restore_managed_wallpapers("", false),
            );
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
    let _apartment = Apartment::new()?;
    if command.verb == "fix-fit" {
        litewall_win::wallpaper::set_wallpaper_fit_fill()?;
        let mut value = Json::object();
        value
            .set("ok", true)
            .set("state", "fit-changed")
            .set(
                "guidance",
                "Windows wallpaper fit is now Fill. Open Lite Wallpaper and press Apply to start motion.",
            );
        print_json(&value);
        return Ok(0);
    }
    if matches!(
        command.verb.as_str(),
        "settings" | "fit" | "monitor-mode" | "next" | "previous" | "playlist"
    ) {
        return Err(Error::new("No active runtime for this command"));
    }
    let mut restored: Option<Config> = None;
    if command.verb == "autostart" || command.verb == "start" {
        let file = paths::data_directory()?.join("config.json");
        if command.verb == "autostart" && !file.is_file() {
            record_autostart("inactive:no-assignment", "");
            return Ok(0);
        }
        litewall_core::startup_trace::startup_trace()
            .mark(litewall_core::startup_trace::Stage::ConfigBegin);
        let config = Config::parse(&read_json(&file, litewall_win::fileio::MESSAGE_LIMIT)?)?;
        litewall_core::startup_trace::startup_trace()
            .mark(litewall_core::startup_trace::Stage::ConfigLoaded);
        if command.verb == "autostart"
            && (!config.active || !matches!(config.kind.as_str(), "video" | "gif" | "image"))
        {
            record_autostart("inactive", "");
            return Ok(0);
        }
        if read_fatal_exit().is_object() {
            eprintln!(
                "previous run ended: {}",
                read_fatal_exit()
                    .str_field("reason")
                    .unwrap_or("unspecified")
            );
            clear_fatal_exit();
        }
        restored = Some(config);
    }
    if matches!(
        command.verb.as_str(),
        "set-video" | "set-image" | "set-gif"
    ) {
        let source = paths::absolute(std::path::Path::new(&command.path))?;
        if source.to_string_lossy().starts_with(r"\\") || !source.is_file() {
            return Err(Error::new("Choose an existing local media file"));
        }
        if command.verb == "set-video" {
            let poster = paths::absolute(std::path::Path::new(&command.poster))?;
            if poster.to_string_lossy().starts_with(r"\\") || !poster.is_file() {
                return Err(Error::new("Choose an existing local poster image"));
            }
        }
    }
    let mut controller = controller::Controller::create()?;
    let mut pipe = PipeServer::new(&identity)?;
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
    controller.run(&mut pipe)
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

#[cfg(test)]
mod tests {
    use super::Apartment;

    #[test]
    fn runtime_initializes_control_com_apartment() {
        let apartment = Apartment::new().expect("control COM apartment");
        drop(apartment);
    }
}
