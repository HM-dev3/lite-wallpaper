//! Event-driven Linux D-Bus monitor for sleep/wake, screen lock, battery/AC,
//! power profiles, and KDE Light/Dark color-scheme changes (zero polling timers).

use litewall_core::{Error, Result};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use zbus::blocking::fdo::DBusProxy;
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::MatchRule;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemEvent {
    PrepareForSleep(bool),
    ScreenLocked(bool),
    OnBattery(bool),
    PowerSaverActive(bool),
    ColorSchemeLight(bool),
}

pub fn parse_kdeglobals_is_light(contents: &str) -> bool {
    let mut in_general = false;
    for raw in contents.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_general = line.eq_ignore_ascii_case("[General]")
                || line.eq_ignore_ascii_case("[KDE]");
            continue;
        }
        if !in_general {
            continue;
        }
        if let Some((key, val)) = line.split_once('=') {
            if key.trim().eq_ignore_ascii_case("ColorScheme") {
                return !val.to_ascii_lowercase().contains("dark");
            }
        }
    }
    true
}

pub fn system_uses_light_theme() -> bool {
    if let Ok(conn) = Connection::session() {
        if let Ok(proxy) = Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        ) {
            if let Ok(val) = proxy.call::<_, _, zbus::zvariant::OwnedValue>(
                "ReadOne",
                &("org.freedesktop.appearance", "color-scheme"),
            ) {
                if let Ok(code) = u32::try_from(val) {
                    // Portal color-scheme: 1 = Prefer Dark, 2 = Prefer Light, 0 = No preference
                    if code == 1 {
                        return false;
                    }
                    if code == 2 {
                        return true;
                    }
                }
            }
        }
    }
    let kdeglobals: Option<PathBuf> = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs_next::config_dir)
        .map(|d| d.join("kdeglobals"));
    if let Some(path) = kdeglobals {
        if let Ok(contents) = std::fs::read_to_string(path) {
            return parse_kdeglobals_is_light(&contents);
        }
    }
    true
}

pub fn parse_sysfs_battery_status(entries: &[(&str, &str)]) -> bool {
    entries.iter().any(|(supply_type, status)| {
        supply_type.trim().eq_ignore_ascii_case("Battery")
            && status.trim().eq_ignore_ascii_case("Discharging")
    })
}

pub fn query_sysfs_on_battery(base_dir: &std::path::Path) -> Option<bool> {
    let entries = std::fs::read_dir(base_dir).ok()?;
    let mut found_battery = false;
    let mut discharging = false;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = std::fs::read_to_string(path.join("type")) else {
            continue;
        };
        let status = std::fs::read_to_string(path.join("status")).unwrap_or_default();
        if kind.trim().eq_ignore_ascii_case("Battery") {
            found_battery = true;
            if parse_sysfs_battery_status(&[(&kind, &status)]) {
                discharging = true;
            }
        }
    }
    found_battery.then_some(discharging)
}

pub fn query_initial_power() -> (bool, bool) {
    let mut on_battery: Option<bool> = None;
    let mut saver = false;
    if let Ok(conn) = Connection::system() {
        if let Ok(upower) = Proxy::new(
            &conn,
            "org.freedesktop.UPower",
            "/org/freedesktop/UPower",
            "org.freedesktop.UPower",
        ) {
            if let Ok(val) = upower.get_property::<bool>("OnBattery") {
                on_battery = Some(val);
            }
        }
        if let Ok(pp) = Proxy::new(
            &conn,
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
            "org.freedesktop.UPower.PowerProfiles",
        ) {
            if let Ok(profile) = pp.get_property::<String>("ActiveProfile") {
                saver = profile == "power-saver";
            }
        }
    }
    let bat = on_battery
        .or_else(|| query_sysfs_on_battery(std::path::Path::new("/sys/class/power_supply")))
        .unwrap_or(false);
    (bat, saver)
}

pub fn query_screen_locked() -> bool {
    if let Ok(conn) = Connection::session() {
        if let Ok(proxy) = Proxy::new(
            &conn,
            "org.freedesktop.ScreenSaver",
            "/ScreenSaver",
            "org.freedesktop.ScreenSaver",
        ) {
            if let Ok(active) = proxy.call::<_, _, bool>("GetActive", &()) {
                return active;
            }
        }
    }
    false
}

pub fn spawn_dbus_monitors(tx: Sender<SystemEvent>) -> Result<()> {
    let tx_sys = tx.clone();
    std::thread::Builder::new()
        .name("lw-system-dbus".into())
        .spawn(move || {
            let _ = run_system_bus_loop(tx_sys);
        })
        .map_err(|e| Error::new(format!("Spawn system D-Bus monitor: {e}")))?;

    std::thread::Builder::new()
        .name("lw-session-dbus".into())
        .spawn(move || {
            let _ = run_session_bus_loop(tx);
        })
        .map_err(|e| Error::new(format!("Spawn session D-Bus monitor: {e}")))?;

    Ok(())
}

fn run_system_bus_loop(tx: Sender<SystemEvent>) -> Result<()> {
    let conn = Connection::system().map_err(|e| Error::new(format!("System D-Bus: {e}")))?;
    let dbus = DBusProxy::new(&conn).map_err(|e| Error::new(format!("DBusProxy: {e}")))?;
    for rule_str in [
        "type='signal',interface='org.freedesktop.login1.Manager',member='PrepareForSleep'",
        "type='signal',interface='org.freedesktop.login1.Session',member='Lock'",
        "type='signal',interface='org.freedesktop.login1.Session',member='Unlock'",
        "type='signal',sender='org.freedesktop.UPower',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'",
        "type='signal',sender='org.freedesktop.UPower.PowerProfiles',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'",
    ] {
        if let Ok(rule) = MatchRule::try_from(rule_str) {
            let _ = dbus.add_match_rule(rule);
        }
    }
    for msg in MessageIterator::from(&conn) {
        let Ok(msg) = msg else { continue };
        let header = msg.header();
        let member = header.member().map(|m| m.as_str()).unwrap_or("");
        let iface = header.interface().map(|i| i.as_str()).unwrap_or("");
        match (iface, member) {
            ("org.freedesktop.login1.Manager", "PrepareForSleep") => {
                if let Ok(going_to_sleep) = msg.body().deserialize::<bool>() {
                    if tx.send(SystemEvent::PrepareForSleep(going_to_sleep)).is_err() {
                        break;
                    }
                }
            }
            ("org.freedesktop.login1.Session", "Lock") => {
                if tx.send(SystemEvent::ScreenLocked(true)).is_err() {
                    break;
                }
            }
            ("org.freedesktop.login1.Session", "Unlock") => {
                if tx.send(SystemEvent::ScreenLocked(false)).is_err() {
                    break;
                }
            }
            ("org.freedesktop.DBus.Properties", "PropertiesChanged") => {
                let (on_bat, saver) = query_initial_power();
                if tx.send(SystemEvent::OnBattery(on_bat)).is_err()
                    || tx.send(SystemEvent::PowerSaverActive(saver)).is_err()
                {
                    break;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn run_session_bus_loop(tx: Sender<SystemEvent>) -> Result<()> {
    let conn = Connection::session().map_err(|e| Error::new(format!("Session D-Bus: {e}")))?;
    let dbus = DBusProxy::new(&conn).map_err(|e| Error::new(format!("DBusProxy: {e}")))?;
    for rule_str in [
        "type='signal',interface='org.freedesktop.ScreenSaver',member='ActiveChanged'",
        "type='signal',interface='org.freedesktop.portal.Settings',member='SettingChanged'",
    ] {
        if let Ok(rule) = MatchRule::try_from(rule_str) {
            let _ = dbus.add_match_rule(rule);
        }
    }
    for msg in MessageIterator::from(&conn) {
        let Ok(msg) = msg else { continue };
        let header = msg.header();
        let member = header.member().map(|m| m.as_str()).unwrap_or("");
        let iface = header.interface().map(|i| i.as_str()).unwrap_or("");
        match (iface, member) {
            ("org.freedesktop.ScreenSaver", "ActiveChanged") => {
                if let Ok(locked) = msg.body().deserialize::<bool>() {
                    if tx.send(SystemEvent::ScreenLocked(locked)).is_err() {
                        break;
                    }
                }
            }
            ("org.freedesktop.portal.Settings", "SettingChanged") => {
                let is_light = system_uses_light_theme();
                if tx.send(SystemEvent::ColorSchemeLight(is_light)).is_err() {
                    break;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kdeglobals_color_scheme_light_and_dark() {
        assert!(!parse_kdeglobals_is_light(
            "[General]\nColorScheme=BreezeDark\n"
        ));
        assert!(parse_kdeglobals_is_light(
            "[General]\nColorScheme=BreezeLight\n"
        ));
        assert!(parse_kdeglobals_is_light(""));
    }

    #[test]
    fn sysfs_battery_parser_detects_discharging_and_ac() {
        assert!(!parse_sysfs_battery_status(&[
            ("Mains", "1"),
            ("Battery", "Full"),
        ]));
        assert!(!parse_sysfs_battery_status(&[
            ("Mains", "1"),
            ("Battery", "Charging"),
        ]));
        assert!(parse_sysfs_battery_status(&[
            ("Mains", "0"),
            ("Battery", "Discharging\n"),
        ]));
        assert!(!parse_sysfs_battery_status(&[("USB", "Discharging")]));
    }
}
