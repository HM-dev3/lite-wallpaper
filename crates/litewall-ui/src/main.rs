#![windows_subsystem = "windows"]
#![deny(unreachable_patterns)]

mod app;
mod canvas;
mod layout;
mod library;
mod media_jobs;
mod render;
mod snow;
mod social_links;

use litewall_core::{Error, Result};
use litewall_win::fileio::{read_json, write_json};
use litewall_win::ipc::{local_identity, status};
use std::path::Path;

fn optimize_invocation(len: usize) -> bool {
    len == 6 || len == 7 || len == 8
}

fn run_media_command(args: &[String]) -> Option<Result<i32>> {
    if optimize_invocation(args.len()) && args[1] == "--optimize" {
        let result = (|| -> Result<()> {
            let identity = local_identity()?;
            let state = status(&identity)?;
            if state.str_field("state") != Some("not-running") {
                return Err(Error::new(
                    "Stop wallpaper playback before offline conversion",
                ));
            }
            let plan = read_json(Path::new(&args[4]), litewall_win::fileio::MESSAGE_LIMIT)?;
            let result = media_jobs::optimize_copy(
                Path::new(&args[2]),
                Path::new(&args[3]),
                &plan,
                |_| {},
                &std::sync::atomic::AtomicBool::new(false),
            )?;
            write_json(Path::new(&args[5]), &result)
        })();
        return Some(result.map(|_| 0).or_else(|error| {
            let mut value = litewall_core::Json::object();
            value.set("error", litewall_media::capability::describe(&error));
            let _ = write_json(Path::new(&args[5]), &value);
            Ok(2)
        }));
    }
    if (args.len() == 5 || args.len() == 8 || args.len() == 10) && args[1] == "--analyze" {
        let result = (|| -> Result<()> {
            let plan = media_jobs::optimization_plan(
                Path::new(&args[2]),
                if args.len() >= 8 {
                    args[5].parse().map_err(|_| Error::new("bad width"))?
                } else {
                    1920
                },
                if args.len() >= 8 {
                    args[6].parse().map_err(|_| Error::new("bad height"))?
                } else {
                    1080
                },
                if args.len() >= 8 {
                    &args[7]
                } else {
                    "efficient"
                },
                if args.len() == 10 {
                    args[8].parse().unwrap_or(0)
                } else {
                    0
                },
                if args.len() == 10 {
                    args[9].parse().unwrap_or(60.0)
                } else {
                    60.0
                },
                "fill",
                "",
                0,
            )?;
            write_json(Path::new(&args[4]), &plan)
        })();
        return Some(result.map(|_| 0).or_else(|error| {
            let mut value = litewall_core::Json::object();
            value.set("error", error.to_string());
            let _ = write_json(Path::new(&args[4]), &value);
            Ok(2)
        }));
    }
    if args.len() == 5 && args[1] == "--preview" {
        let result = media_jobs::make_preview(Path::new(&args[2]), Path::new(&args[3]))
            .and_then(|preview| write_json(Path::new(&args[4]), &preview));
        return Some(result.map(|_| 0).or_else(|error| {
            let mut value = litewall_core::Json::object();
            value.set("error", error.to_string());
            let _ = write_json(Path::new(&args[4]), &value);
            Ok(2)
        }));
    }
    None
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args_os()
        .map(|value| value.to_string_lossy().to_string())
        .collect();
    if args.iter().skip(1).any(|a| a == "--uninstall") {
        let quiet = args.iter().skip(1).any(|a| a == "--quiet");
        return match litewall_win::uninstall::run_uninstall(quiet) {
            Ok(code) => std::process::ExitCode::from(code as u8),
            Err(error) => {
                eprintln!("Lite Wallpaper: {error}");
                std::process::ExitCode::from(2)
            }
        };
    }
    let media_command = matches!(
        args.get(1).map(String::as_str),
        Some("--optimize" | "--analyze" | "--preview")
    );
    if let Some(result) = run_media_command(&args) {
        return match result {
            Ok(code) => std::process::ExitCode::from(code as u8),
            Err(_) => std::process::ExitCode::from(2),
        };
    }
    if media_command {
        eprintln!("Lite Wallpaper: invalid offline media command arguments");
        return std::process::ExitCode::from(2);
    }
    match app::run(&args) {
        Ok(code) => std::process::ExitCode::from(code as u8),
        Err(error) => {
            eprintln!("Lite Wallpaper: {error}");
            std::process::ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::optimize_invocation;

    #[test]
    fn optimizer_requires_input_output_plan_and_result() {
        assert!(!optimize_invocation(5));
        assert!(optimize_invocation(6));
        assert!(optimize_invocation(7));
        assert!(optimize_invocation(8));
    }
}
