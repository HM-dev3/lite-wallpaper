//! Low-overhead `/proc` RAM, CPU, context-switch, and memory-pressure telemetry.

use litewall_core::Json;
use std::fs;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProcessSample {
    pub vm_rss_bytes: u64,
    pub rss_anon_bytes: u64,
    pub threads: u32,
    pub voluntary_ctxt_switches: u64,
    pub nonvoluntary_ctxt_switches: u64,
    pub cpu_utime_ticks: u64,
    pub cpu_stime_ticks: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SystemMemoryInfo {
    pub mem_total_bytes: u64,
    pub mem_available_bytes: u64,
    pub query_ok: bool,
}

impl SystemMemoryInfo {
    pub fn memory_load_pct(&self) -> u32 {
        if !self.query_ok || self.mem_total_bytes == 0 {
            return 0;
        }
        let used = self.mem_total_bytes.saturating_sub(self.mem_available_bytes);
        ((used.saturating_mul(100)) / self.mem_total_bytes).min(100) as u32
    }

    pub fn is_critical(&self) -> bool {
        if !self.query_ok {
            return false;
        }
        self.mem_available_bytes < 256 * 1024 * 1024 || self.memory_load_pct() >= 97
    }
}

pub fn parse_proc_status(raw: &str) -> ProcessSample {
    let mut sample = ProcessSample::default();
    let parse_kb = |val: &str| -> u64 {
        val.split_whitespace()
            .next()
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or(0)
            .saturating_mul(1024)
    };
    for line in raw.lines() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let val = val.trim();
        match key.trim() {
            "VmRSS" => sample.vm_rss_bytes = parse_kb(val),
            "RssAnon" => sample.rss_anon_bytes = parse_kb(val),
            "Threads" => sample.threads = val.parse::<u32>().unwrap_or(0),
            "voluntary_ctxt_switches" => {
                sample.voluntary_ctxt_switches = val.parse::<u64>().unwrap_or(0);
            }
            "nonvoluntary_ctxt_switches" => {
                sample.nonvoluntary_ctxt_switches = val.parse::<u64>().unwrap_or(0);
            }
            _ => {}
        }
    }
    sample
}

pub fn parse_proc_stat_ticks(raw: &str) -> (u64, u64) {
    let Some(rparen) = raw.rfind(')') else {
        return (0, 0);
    };
    let rest = raw[rparen + 1..].trim();
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // Fields after ')': 0=state, ..., 11=utime, 12=stime
    let utime = fields
        .get(11)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let stime = fields
        .get(12)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    (utime, stime)
}

pub fn parse_meminfo(raw: &str) -> SystemMemoryInfo {
    let mut total_kb = None;
    let mut avail_kb = None;
    for line in raw.lines() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let num = val
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<u64>().ok());
        match key.trim() {
            "MemTotal" => total_kb = num,
            "MemAvailable" => avail_kb = num,
            _ => {}
        }
    }
    match (total_kb, avail_kb) {
        (Some(t), Some(a)) => SystemMemoryInfo {
            mem_total_bytes: t.saturating_mul(1024),
            mem_available_bytes: a.saturating_mul(1024),
            query_ok: true,
        },
        _ => SystemMemoryInfo::default(),
    }
}

pub fn sample_process(pid: Option<u32>) -> ProcessSample {
    let prefix = match pid {
        Some(p) => format!("/proc/{p}"),
        None => "/proc/self".to_string(),
    };
    let mut sample = fs::read_to_string(format!("{prefix}/status"))
        .map(|s| parse_proc_status(&s))
        .unwrap_or_default();
    if let Ok(stat) = fs::read_to_string(format!("{prefix}/stat")) {
        let (u, s) = parse_proc_stat_ticks(&stat);
        sample.cpu_utime_ticks = u;
        sample.cpu_stime_ticks = s;
    }
    sample
}

pub fn sample_system_memory() -> SystemMemoryInfo {
    fs::read_to_string("/proc/meminfo")
        .map(|s| parse_meminfo(&s))
        .unwrap_or_default()
}

pub fn process_sample_json(sample: &ProcessSample) -> Json {
    let mut obj = Json::object();
    let priv_bytes = if sample.rss_anon_bytes > 0 {
        sample.rss_anon_bytes
    } else {
        sample.vm_rss_bytes
    };
    obj.set("working_set_bytes", sample.vm_rss_bytes as f64)
        .set("private_working_set_bytes", priv_bytes as f64)
        .set("rss_anon_bytes", sample.rss_anon_bytes as f64)
        .set("threads", f64::from(sample.threads))
        .set(
            "voluntary_ctxt_switches",
            sample.voluntary_ctxt_switches as f64,
        )
        .set(
            "nonvoluntary_ctxt_switches",
            sample.nonvoluntary_ctxt_switches as f64,
        )
        .set("cpu_utime_ticks", sample.cpu_utime_ticks as f64)
        .set("cpu_stime_ticks", sample.cpu_stime_ticks as f64);
    obj
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_status_stat_and_meminfo_parsers_extract_exact_counters() {
        let status_raw = "\
Name:\tlitewall-runtime
Threads:\t4
VmRSS:\t   42180 kB
RssAnon:\t   18432 kB
voluntary_ctxt_switches:\t120
nonvoluntary_ctxt_switches:\t3
";
        let s = parse_proc_status(status_raw);
        assert_eq!(s.vm_rss_bytes, 42_180 * 1024);
        assert_eq!(s.rss_anon_bytes, 18_432 * 1024);
        assert_eq!(s.threads, 4);
        assert_eq!(s.voluntary_ctxt_switches, 120);
        assert_eq!(s.nonvoluntary_ctxt_switches, 3);

        let stat_raw = "1234 (litewall (1)) S 1 1234 1234 0 -1 4194304 100 0 0 0 150 45 0 0 20 0 4";
        assert_eq!(parse_proc_stat_ticks(stat_raw), (150, 45));

        let mem_raw = "\
MemTotal:       16384000 kB
MemFree:         2000000 kB
MemAvailable:    8192000 kB
";
        let mem = parse_meminfo(mem_raw);
        assert!(mem.query_ok);
        assert_eq!(mem.memory_load_pct(), 50);
        assert!(!mem.is_critical());
    }
}
