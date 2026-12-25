//! GPU driver crash protection and persisted Safe GPU Mode.
//!
//! When Windows reports a display-driver reset/hang/TDR (`DXGI_ERROR_DEVICE_REMOVED`,
//! `DEVICE_HUNG`, `DEVICE_RESET`, or `DRIVER_INTERNAL_ERROR`), retrying the exact same
//! hardware DirectComposition + DXVA pipeline immediately can crash the driver in a loop
//! (including across PC restarts). This module records crashes persistently, switches
//! playback into Safe GPU Mode (D3D11 shader/VP path + software decode), and trips a
//! circuit breaker after repeated resets inside a short window.

use crate::json::Json;

/// Window inside which repeated GPU resets trip the static-wallpaper circuit breaker.
pub const GPU_CRASH_WINDOW_SECS: u64 = 180;

/// Sustained healthy playback time required before clearing recent crash timestamps.
pub const GPU_STABLE_CLEAR_SECS: u64 = 60;

/// Returns `true` when `reason` indicates a WDDM display-driver crash, reset, hang, or TDR.
pub fn is_gpu_driver_crash_reason(reason: &str) -> bool {
    let lower = reason.to_ascii_lowercase();
    const CODES: &[&str] = &[
        "0x887a0005",
        "0x887a0006",
        "0x887a0007",
        "0x887a0020",
        "2289696773",
        "2289696774",
        "2289696775",
        "2289696800",
    ];
    if CODES.iter().any(|code| lower.contains(code)) {
        return true;
    }
    const KEYWORDS: &[&str] = &[
        "device removed",
        "device hung",
        "device reset",
        "driver was reset",
        "driver stopped responding",
        "driver internal error",
        "graphics driver",
        "adapter reset",
        "device invalidated",
    ];
    KEYWORDS.iter().any(|kw| lower.contains(kw))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuCrashDecision {
    RecoverInSafeMode { delay_secs: u64 },
    TripCircuitBreaker { message: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GpuCrashGuardState {
    pub safe_gpu_mode: bool,
    pub recent_crash_unix: Vec<u64>,
    pub last_reason: String,
}

impl GpuCrashGuardState {
    pub fn record_crash(&mut self, now_unix: u64, reason: &str) -> GpuCrashDecision {
        self.recent_crash_unix
            .retain(|&ts| now_unix.saturating_sub(ts) <= GPU_CRASH_WINDOW_SECS);
        self.recent_crash_unix.push(now_unix);
        if self.recent_crash_unix.len() > 8 {
            let drain = self.recent_crash_unix.len() - 8;
            self.recent_crash_unix.drain(..drain);
        }
        self.safe_gpu_mode = true;
        self.last_reason = reason.trim().to_string();
        if self.recent_crash_unix.len() == 1 {
            GpuCrashDecision::RecoverInSafeMode { delay_secs: 3 }
        } else {
            GpuCrashDecision::TripCircuitBreaker {
                message: "Graphics driver reset repeatedly; paused in static wallpaper mode to protect your display driver. Update your GPU driver or press Apply to retry.".into(),
            }
        }
    }

    pub fn mark_stable(&mut self) {
        self.recent_crash_unix.clear();
    }

    pub fn reset_for_manual_apply(&mut self) {
        self.recent_crash_unix.clear();
        self.last_reason.clear();
    }

    pub fn to_json(&self) -> Json {
        let mut root = Json::object();
        root.set("schema", 1)
            .set("safe_gpu_mode", self.safe_gpu_mode)
            .set("last_reason", self.last_reason.as_str());
        let mut arr = Json::array();
        for &ts in &self.recent_crash_unix {
            arr.push(Json::from(ts as f64));
        }
        root.set("recent_crash_unix", arr);
        root
    }

    pub fn from_json(doc: &Json) -> Self {
        if !doc.is_object() {
            return Self::default();
        }
        let safe_gpu_mode = doc.bool_field("safe_gpu_mode").unwrap_or(false);
        let last_reason = doc
            .str_field("last_reason")
            .unwrap_or("")
            .trim()
            .to_string();
        let recent_crash_unix = doc
            .get("recent_crash_unix")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| match v {
                        Json::Number(n) if n.is_finite() && *n >= 0.0 => Some(*n as u64),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Self {
            safe_gpu_mode,
            recent_crash_unix,
            last_reason,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_all_dxgi_driver_crash_codes_and_keywords() {
        for sample in [
            "content Present1 HRESULT=2289696773",
            "content Present1 HRESULT=2289696774",
            "content Present1 HRESULT=2289696775",
            "content Present1 HRESULT=2289696800",
            "DXGI error 0x887A0005",
            "DXGI error 0x887a0006",
            "DXGI error 0x887A0007",
            "DXGI error 0x887A0020",
            "The graphics driver stopped responding.",
            "Device removed while presenting",
            "Device hung in swapchain",
            "Device reset during frame",
            "The display adapter reset while rendering.",
            "driver internal error",
            "device invalidated",
        ] {
            assert!(is_gpu_driver_crash_reason(sample), "missed: {sample}");
        }
        for benign in [
            "",
            "file not found",
            "unsupported codec",
            "low-memory state",
            "HDR display unsupported",
        ] {
            assert!(!is_gpu_driver_crash_reason(benign), "false positive: {benign}");
        }
    }

    #[test]
    fn first_crash_recovers_in_safe_mode_second_within_window_trips_breaker() {
        let mut guard = GpuCrashGuardState::default();
        let first = guard.record_crash(1_000, "device removed 0x887A0005");
        assert_eq!(first, GpuCrashDecision::RecoverInSafeMode { delay_secs: 3 });
        assert!(guard.safe_gpu_mode);
        assert_eq!(guard.recent_crash_unix, vec![1_000]);

        let second = guard.record_crash(1_045, "device hung 0x887A0006");
        assert!(matches!(second, GpuCrashDecision::TripCircuitBreaker { .. }));
        assert!(guard.safe_gpu_mode);
        assert_eq!(guard.recent_crash_unix, vec![1_000, 1_045]);
    }

    #[test]
    fn crash_window_expires_after_180_seconds() {
        let mut guard = GpuCrashGuardState::default();
        let _ = guard.record_crash(1_000, "device reset");
        let later = guard.record_crash(1_000 + GPU_CRASH_WINDOW_SECS + 1, "device reset");
        assert_eq!(later, GpuCrashDecision::RecoverInSafeMode { delay_secs: 3 });
        assert_eq!(guard.recent_crash_unix.len(), 1);
    }

    #[test]
    fn stable_and_manual_apply_preserve_safe_mode_and_clear_recent_crashes() {
        let mut guard = GpuCrashGuardState::default();
        let _ = guard.record_crash(500, "device removed");
        guard.mark_stable();
        assert!(guard.safe_gpu_mode);
        assert!(guard.recent_crash_unix.is_empty());

        let _ = guard.record_crash(600, "device removed");
        let _ = guard.record_crash(610, "device removed");
        guard.reset_for_manual_apply();
        assert!(guard.safe_gpu_mode);
        assert!(guard.recent_crash_unix.is_empty());
        assert!(guard.last_reason.is_empty());
    }

    #[test]
    fn json_round_trips_cleanly() {
        let mut guard = GpuCrashGuardState::default();
        let _ = guard.record_crash(1_700_000_000, "HRESULT=2289696773");
        let json = guard.to_json();
        let parsed = GpuCrashGuardState::from_json(&json);
        assert_eq!(parsed, guard);
        assert_eq!(GpuCrashGuardState::from_json(&Json::Null), GpuCrashGuardState::default());
    }
}
