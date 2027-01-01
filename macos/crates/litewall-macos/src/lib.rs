pub mod autostart;
pub mod desktop_tools;
pub mod engine;
pub mod ffi;
pub mod fileio;
pub mod ipc;
pub mod library;
pub mod media;
pub mod paths;
pub mod sys;
pub mod topology;

use litewall_core::config::Config;
use litewall_core::settings::{performance_preset, PlaybackSettings};

/// macOS default playback settings: pause & drop to native static wallpaper when
/// another app is active on the desktop, and release players on fullscreen.
pub fn macos_default_playback_settings() -> PlaybackSettings {
    let mut s = PlaybackSettings::default();
    s.behavior.focus = "pause".into();
    s.behavior.fullscreen = "release".into();
    s
}

/// macOS default wallpaper configuration.
pub fn macos_default_config() -> Config {
    let mut cfg = Config::default();
    cfg.settings = macos_default_playback_settings();
    cfg
}

/// Migrates legacy macOS defaults/presets once without overriding later user choices.
fn migrate_macos_config_in_dir(cfg: &mut Config, path: &std::path::Path, data_dir: &std::path::Path) {
    let mut changed = false;
    let marker = data_dir.join(".macos-focus-v2");
    if !marker.is_file() {
        if cfg.settings.behavior.focus == "keep"
            && cfg.settings.behavior.covered == "pause"
            && cfg.settings.behavior.fullscreen == "pause"
            && cfg.settings.behavior.power == "reduce"
        {
            cfg.settings.behavior.focus = "pause".into();
            cfg.settings.behavior.fullscreen = "release".into();
            changed = true;
        }
        let _ = std::fs::create_dir_all(data_dir);
        let _ = std::fs::write(&marker, b"1\n");
    }

    let power_marker = data_dir.join(".macos-power-v3");
    if !power_marker.is_file() {
        if cfg.settings.behavior.power == "pause" {
            cfg.settings.behavior.power = "reduce".into();
            changed = true;
        }
        for assign in &mut cfg.assignments {
            if assign.settings.behavior.power == "pause" {
                assign.settings.behavior.power = "reduce".into();
                changed = true;
            }
        }
        let _ = std::fs::create_dir_all(data_dir);
        let _ = std::fs::write(&power_marker, b"1\n");
    }

    if changed {
        let _ = fileio::write_json(path, &cfg.json());
    }
}

/// Loads macOS `config.json`, migrating unmodified legacy presets once so
/// focus-to-static pause works on desktop without freezing live desktop playback on battery.
pub fn load_macos_config(path: &std::path::Path) -> Option<Config> {
    let v = fileio::read_json(path, fileio::MESSAGE_LIMIT).ok()?;
    let mut cfg = Config::parse(&v).ok()?;
    if let Ok(data_dir) = paths::data_dir() {
        migrate_macos_config_in_dir(&mut cfg, path, &data_dir);
    }
    Some(cfg)
}

/// macOS performance presets (preserves focus-pause unless "always" is chosen, and keeps
/// desktop playback active under Efficiency using reduced battery cadence).
pub fn macos_performance_preset(name: &str) -> litewall_core::Result<PlaybackSettings> {
    let mut s = performance_preset(name)?;
    if name != "always" {
        s.behavior.focus = "pause".into();
        if name == "efficiency" {
            s.behavior.power = "reduce".into();
        } else if name == "balanced" {
            s.behavior.fullscreen = "release".into();
        }
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use litewall_core::config::Command;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_tmp_dir(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("lw-mac-test-{tag}-{nanos}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn probe_displays_and_telemetry_work_on_host() {
        let displays = topology::probe_outputs();
        assert!(!displays.is_empty());
        for d in &displays {
            assert!(d.bounds.right > d.bounds.left);
            assert!(d.bounds.bottom > d.bounds.top);
            assert!(d.refresh_numerator >= 30);
        }
        let telem = sys::sample_telemetry(std::process::id());
        assert!(telem.total_ram_bytes > 0);
        assert!(telem.logical_cpus >= 1);
    }

    #[test]
    fn macos_pause_app_matching_normalizes_bundles_and_cross_platform_names() {
        let rules = vec![
            "code.exe".to_string(),
            "devenv.exe".to_string(),
            "obs64.exe".to_string(),
            "Final Cut Pro.app".to_string(),
        ];
        assert!(sys::matches_pause_app_macos(&rules, "Visual Studio Code"));
        assert!(sys::matches_pause_app_macos(&rules, "Xcode"));
        assert!(sys::matches_pause_app_macos(&rules, "OBS"));
        assert!(sys::matches_pause_app_macos(&rules, "Final Cut Pro"));
        assert!(!sys::matches_pause_app_macos(&rules, "Safari"));
    }

    #[test]
    fn unix_ipc_and_flock_roundtrip() {
        let tmp = unique_tmp_dir("ipc");
        let lock_path = tmp.join("runtime.lock");
        let sock_path = tmp.join("control.sock");

        let lock1 = ipc::InstanceLock::try_acquire_at(&lock_path).unwrap();
        assert!(lock1.is_some());
        let lock2 = ipc::InstanceLock::try_acquire_at(&lock_path).unwrap();
        assert!(lock2.is_none());

        let server = ipc::UnixIpcServer::bind_at(&sock_path).unwrap();
        let sock_clone = sock_path.clone();
        let client_handle = std::thread::spawn(move || {
            let mut cmd = Command::default();
            cmd.verb = "status".into();
            ipc::send_command_at(&sock_clone, &cmd).unwrap()
        });

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut handled = false;
        while std::time::Instant::now() < deadline {
            if let Some((stream, parsed)) = server.try_accept() {
                let cmd = parsed.unwrap();
                assert_eq!(cmd.verb, "status");
                let mut reply = litewall_core::Json::object();
                reply.set("ok", true).set("state", "running");
                ipc::respond_on_stream(stream, reply);
                handled = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(handled);
        let resp = client_handle.join().unwrap();
        assert_eq!(resp.bool_field("ok"), Some(true));
        assert_eq!(resp.str_field("state"), Some("running"));

        drop(server);
        drop(lock1);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn launch_agent_plist_escapes_paths_safely() {
        let plist = autostart::build_launch_agent_plist(Path::new(
            "/Applications/Lite & Wallpaper.app/Contents/Helpers/LiteWallpaperRuntime",
        ));
        assert!(plist.contains("<string>com.hasib.LiteWallpaper.runtime</string>"));
        assert!(plist.contains("Lite &amp; Wallpaper.app"));
        assert!(plist.contains("<string>--autostart</string>"));
    }

    #[test]
    fn desktop_tools_config_roundtrips_all_sections() {
        let mut cfg = desktop_tools::DesktopToolsConfig::default();
        cfg.hud.enabled = true;
        cfg.hud.show_ssd = true;
        cfg.top_bar.enabled = true;
        cfg.top_bar.mode = "notch".into();
        cfg.radial.enabled = true;
        cfg.widgets.enabled = true;
        cfg.lock_screen.clock_style = "mono".into();

        let parsed = desktop_tools::DesktopToolsConfig::parse(&cfg.json());
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn imageio_probes_and_extracts_poster_from_branding_png() {
        let tmp = unique_tmp_dir("media");
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(3)
            .unwrap()
            .join("assets")
            .join("branding.png");
        let poster = tmp.join("poster.png");
        let info = media::make_preview(&src, &poster).unwrap();
        assert_eq!(info.str_field("kind"), Some("image"));
        assert!(info.num_field("width").unwrap_or(0.0) > 0.0);
        assert!(poster.is_file());
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn macos_defaults_enable_focus_static_pause() {
        let cfg = macos_default_config();
        assert_eq!(cfg.settings.behavior.focus, "pause");
        assert_eq!(cfg.settings.behavior.covered, "pause");
        assert_eq!(cfg.settings.behavior.fullscreen, "release");
        let eff = macos_performance_preset("efficiency").unwrap();
        assert_eq!(eff.behavior.focus, "pause");
        assert_eq!(eff.behavior.power, "reduce");
        assert_eq!(eff.behavior.fullscreen, "release");
        let always = macos_performance_preset("always").unwrap();
        assert_eq!(always.behavior.focus, "keep");
    }

    #[test]
    fn macos_power_migration_upgrades_battery_pause_once() {
        let tmp = unique_tmp_dir("migrate-v3");
        let cfg_path = tmp.join("config.json");
        let mut cfg = macos_default_config();
        cfg.settings.behavior.power = "pause".into();
        cfg.assignments.push(litewall_core::config::OutputAssignment {
            monitor: "display-1".into(),
            path: "/tmp/a.mp4".into(),
            poster: "/tmp/a.png".into(),
            fit: "fill".into(),
            rotation: 0,
            playlist: String::new(),
            identity: String::new(),
            settings: cfg.settings.clone(),
            playlist_index: 0,
        });
        fileio::write_json(&cfg_path, &cfg.json()).unwrap();

        migrate_macos_config_in_dir(&mut cfg, &cfg_path, &tmp);
        assert_eq!(cfg.settings.behavior.power, "reduce");
        assert_eq!(cfg.assignments[0].settings.behavior.power, "reduce");
        assert!(tmp.join(".macos-power-v3").is_file());

        // Subsequent explicit user choice to "pause" must remain preserved
        cfg.settings.behavior.power = "pause".into();
        migrate_macos_config_in_dir(&mut cfg, &cfg_path, &tmp);
        assert_eq!(cfg.settings.behavior.power, "pause");

        let _ = std::fs::remove_dir_all(tmp);
    }
}
