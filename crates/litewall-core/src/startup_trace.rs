//! Fixed first-occurrence startup timestamps. Media marks initialization
//! boundaries; serialization and disk writes stay on the control thread.

use crate::json::Json;
use crate::now_us;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Process = 0,
    Entry,
    ConfigBegin,
    ConfigLoaded,
    Shell,
    Mapping,
    Topology,
    Host,
    MediaFoundation,
    Device,
    Decoder,
    Sample,
    Present,
}

pub const STAGE_NAMES: [&str; 13] = [
    "process_start_us",
    "runtime_entry_us",
    "config_load_started_us",
    "active_assignment_loaded_us",
    "shell_detected_us",
    "output_mapping_started_us",
    "topology_ready_us",
    "host_ready_us",
    "media_foundation_ready_us",
    "device_ready_us",
    "decoder_ready_us",
    "first_decoded_sample_us",
    "first_successful_present_us",
];

const PHASES: [&str; 6] = [
    "Starting",
    "WaitingForShell",
    "MappingDisplay",
    "PreparingPlayback",
    "FirstPresent",
    "DesktopTools",
];

pub struct StartupTrace {
    entry_us: i64,
    process_age_us: i64,
    times: [AtomicI64; 13],
    entry_utc: u64,
    process_utc: u64,
    entry_boot_us: u64,
    boot_source: &'static str,
    explorer_utc: AtomicU64,
    logon_utc: AtomicU64,
    phase: AtomicU64,
}

impl Default for StartupTrace {
    fn default() -> Self {
        Self::new()
    }
}

impl StartupTrace {
    pub fn new() -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let entry_utc = now.as_nanos() as u64 / 100 + 116_444_736_000_000_000;
        let process_utc = entry_utc;
        let entry_us = now_us();
        let times: [AtomicI64; 13] = Default::default();
        times[Stage::Process as usize].store(1, Ordering::Relaxed);
        times[Stage::Entry as usize].store(1, Ordering::Relaxed);
        Self {
            entry_us,
            process_age_us: 0,
            times,
            entry_utc,
            process_utc,
            entry_boot_us: 0,
            boot_source: "monotonic fallback",
            explorer_utc: AtomicU64::new(0),
            logon_utc: AtomicU64::new(0),
            phase: AtomicU64::new(0),
        }
    }

    /// Re-anchor the boot clock from the native process and system timers.
    pub fn set_boot(
        &mut self,
        entry_utc_filetime: u64,
        process_utc_filetime: u64,
        entry_boot_us: u64,
        boot_source: &'static str,
    ) {
        self.entry_utc = entry_utc_filetime;
        self.process_utc = process_utc_filetime;
        self.entry_boot_us = entry_boot_us;
        self.boot_source = boot_source;
        self.process_age_us =
            ((entry_utc_filetime as i64 - process_utc_filetime as i64) / 10).max(0);
        self.times[Stage::Process as usize].store(1, Ordering::Relaxed);
        self.times[Stage::Entry as usize].store(self.process_age_us.max(1), Ordering::Relaxed);
    }

    pub fn presented(&self) -> bool {
        self.times[Stage::Present as usize].load(Ordering::Relaxed) != 0
    }

    pub fn logon_time(&self, filetime: u64) {
        if filetime != 0 {
            let _ =
                self.logon_utc
                    .compare_exchange(0, filetime, Ordering::Relaxed, Ordering::Relaxed);
        }
    }

    pub fn explorer_created(&self, filetime: u64) {
        if filetime != 0 {
            let _ = self.explorer_utc.compare_exchange(
                0,
                filetime,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }
    }

    pub fn waiting_for_shell(&self) {
        if !self.presented() {
            self.phase.store(1, Ordering::Relaxed);
        }
    }

    pub fn mark_desktop_tools_ready(&self) {
        if !self.presented() && self.times[Stage::Shell as usize].load(Ordering::Relaxed) == 0 {
            self.phase.store(5, Ordering::Relaxed);
        }
    }

    pub fn mark(&self, stage: Stage) {
        if self.times[stage as usize].load(Ordering::Relaxed) != 0 {
            return;
        }
        let elapsed = (now_us() - self.entry_us) + self.process_age_us;
        if self.times[stage as usize]
            .compare_exchange(0, elapsed.max(1), Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
            && !self.presented()
        {
            match stage {
                Stage::ConfigLoaded => self.phase.store(1, Ordering::Relaxed),
                Stage::Mapping => self.phase.store(2, Ordering::Relaxed),
                Stage::Topology | Stage::Host => self.phase.store(3, Ordering::Relaxed),
                _ => {}
            }
        }
        if stage == Stage::Present {
            self.phase.store(4, Ordering::Relaxed);
        }
    }

    pub fn json(&self) -> Json {
        let mut value = Json::object();
        let mut boot = Json::object();
        for (index, name) in STAGE_NAMES.iter().enumerate() {
            let at = self.times[index].load(Ordering::Relaxed);
            let relative = if index == Stage::Process as usize {
                0
            } else {
                at
            };
            value.set(
                *name,
                if at != 0 {
                    Json::Number(relative as f64)
                } else {
                    Json::Null
                },
            );
            boot.set(
                *name,
                if at != 0 {
                    Json::Number(
                        (self.entry_boot_us as i64 + relative - self.process_age_us) as f64,
                    )
                } else {
                    Json::Null
                },
            );
        }
        value.set("boot_monotonic_us", boot);
        value.set("boot_clock_source", self.boot_source);
        let explorer = self.explorer_utc.load(Ordering::Relaxed);
        value.set(
            "explorer_created_utc_filetime",
            if explorer != 0 {
                Json::String(explorer.to_string())
            } else {
                Json::Null
            },
        );
        value
            .set("runtime_entry_utc_filetime", self.entry_utc.to_string())
            .set("process_created_utc_filetime", self.process_utc.to_string());
        let login = self.logon_utc.load(Ordering::Relaxed);
        value.set(
            "user_logon_utc_filetime",
            if login != 0 {
                Json::String(login.to_string())
            } else {
                Json::Null
            },
        );
        value
            .set("user_logon_source", "WTS session LogonTime; not Task Scheduler dispatch")
            .set("phase", PHASES[self.phase.load(Ordering::Relaxed) as usize])
            .set(
                "scope",
                "first occurrence since process creation; monotonic microseconds; boot clock anchored at runtime entry",
            );
        value
    }
}

pub fn startup_trace() -> &'static StartupTrace {
    static TRACE: OnceLock<StartupTrace> = OnceLock::new();
    TRACE.get_or_init(StartupTrace::new)
}
