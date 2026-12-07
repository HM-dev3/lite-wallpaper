//! Event-driven PipeWire / PulseAudio sink-input monitor via `pactl subscribe`
//! (zero polling when silent) with PID filtering for own wallpaper players.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

pub fn other_app_audio_active_from_pactl(output: &str, own_pids: &[u32]) -> bool {
    let mut current_corked = false;
    let mut current_pid: Option<u32> = None;

    let check_block = |corked: bool, pid: Option<u32>| -> bool {
        if corked {
            return false;
        }
        match pid {
            Some(p) => !own_pids.contains(&p),
            None => true,
        }
    };

    let mut in_block = false;
    for raw in output.lines() {
        let line = raw.trim();
        if line.starts_with("Sink Input #") {
            if in_block && check_block(current_corked, current_pid) {
                return true;
            }
            in_block = true;
            current_corked = false;
            current_pid = None;
            continue;
        }
        if !in_block {
            continue;
        }
        if let Some(rest) = line.strip_prefix("Corked:") {
            current_corked = rest.trim().eq_ignore_ascii_case("yes");
        } else if let Some(rest) = line.strip_prefix("application.process.id =") {
            let trimmed = rest.trim().trim_matches('"');
            current_pid = trimmed.parse::<u32>().ok();
        }
    }
    in_block && check_block(current_corked, current_pid)
}

pub fn query_other_app_audio_active(own_pids: &[u32]) -> bool {
    let Ok(out) = Command::new("pactl").args(["list", "sink-inputs"]).output() else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    other_app_audio_active_from_pactl(&String::from_utf8_lossy(&out.stdout), own_pids)
}

pub fn spawn_audio_monitor(
    own_pids: Arc<Mutex<Vec<u32>>>,
    stop: Arc<AtomicBool>,
    tx: Sender<bool>,
) {
    let _ = std::thread::Builder::new()
        .name("lw-audio-mon".into())
        .spawn(move || {
            let pids = own_pids.lock().unwrap().clone();
            let init = query_other_app_audio_active(&pids);
            let mut last_state = init;
            let _ = tx.send(init);

            let Ok(mut child) = Command::new("pactl")
                .arg("subscribe")
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            else {
                return;
            };
            if let Some(stdout) = child.stdout.take() {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(std::result::Result::ok) {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    if line.contains("sink-input") {
                        let pids = own_pids.lock().unwrap().clone();
                        let active = query_other_app_audio_active(&pids);
                        if active != last_state {
                            last_state = active;
                            if tx.send(active).is_err() {
                                break;
                            }
                        }
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pactl_parser_ignores_own_and_corked_streams_and_detects_other_apps() {
        let own = "\
Sink Input #42
\tState: RUNNING
\tCorked: no
\tProperties:
\t\tapplication.process.id = \"1001\"
";
        assert!(!other_app_audio_active_from_pactl(own, &[1001]));

        let corked_other = "\
Sink Input #43
\tState: CORKED
\tCorked: yes
\tProperties:
\t\tapplication.process.id = \"2002\"
";
        assert!(!other_app_audio_active_from_pactl(corked_other, &[1001]));

        let active_other = "\
Sink Input #42
\tCorked: no
\tProperties:
\t\tapplication.process.id = \"1001\"
Sink Input #44
\tCorked: no
\tProperties:
\t\tapplication.process.id = \"3003\"
";
        assert!(other_app_audio_active_from_pactl(active_other, &[1001]));
    }
}
