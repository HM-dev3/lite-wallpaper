/// System low-memory protection. Entering is immediate. Leaving needs a current
/// "not low" reading AND a minimum dwell so a reading that flaps at the OS
/// threshold cannot churn the decoder.
#[derive(Debug, Clone, Default)]
pub struct ResourceGate {
    active: bool,
    entered_us: i64,
    last_us: i64,
}

impl ResourceGate {
    pub const DWELL_US: i64 = 3_000_000;
    pub const RECHECK_US: i64 = 500_000;
    pub const IDLE_RECHECK_US: i64 = 3_000_000;

    pub fn active(&self) -> bool {
        self.active
    }

    /// `force` is an explicit user action (Apply/Resume): it skips the dwell but
    /// never overrides a genuine low reading or an unknown (failed) query.
    pub fn observe(&mut self, query_ok: bool, low: bool, now_us: i64, force: bool) -> bool {
        self.last_us = now_us;
        let pressure = !query_ok || low;
        if pressure {
            self.entered_us = now_us;
            if self.active {
                return false;
            }
            self.active = true;
            return true;
        }
        if !self.active {
            return false;
        }
        if !force && now_us.saturating_sub(self.entered_us) < Self::DWELL_US {
            return false;
        }
        self.active = false;
        true
    }

    pub fn next_check_us(&self) -> i64 {
        if self.active {
            self.entered_us
                .saturating_add(Self::DWELL_US)
                .min(self.last_us.saturating_add(Self::IDLE_RECHECK_US))
        } else {
            i64::MAX
        }
    }

    pub fn due(&self, now_us: i64) -> bool {
        self.active && now_us.saturating_sub(self.last_us) >= Self::RECHECK_US
    }
}
