//! One reading of the interactive session and the event-driven lock gate.

#[derive(Debug, Clone, Copy, Default)]
pub struct SessionObservation {
    pub info_valid: bool,
    pub active: bool,
    pub flags_unlock: bool,
    pub desktop_accessible: bool,
    /// The foreground window belongs to LockApp.exe.
    pub lock_screen_foreground: bool,
}

/// The WTS flag alone is stale during logon. A reachable desktop with no lock
/// screen in front clears it; an UNLOCK flag is never overridden.
pub fn session_locked(observation: &SessionObservation) -> bool {
    if !observation.info_valid {
        return !observation.desktop_accessible || observation.lock_screen_foreground;
    }
    if !observation.active {
        return true;
    }
    if observation.flags_unlock {
        return false;
    }
    !observation.desktop_accessible || observation.lock_screen_foreground
}

/// Event-driven reconciliation with no timer.
#[derive(Debug, Clone, Default)]
pub struct SessionGate {
    locked: bool,
    last_us: i64,
}

impl SessionGate {
    pub const RECHECK_US: i64 = 250_000;
    pub const IDLE_RECHECK_US: i64 = 15_000_000;

    pub fn locked(&self) -> bool {
        self.locked
    }

    /// Returns true when the lock state changed.
    pub fn observe(&mut self, observation: &SessionObservation, now_us: i64) -> bool {
        self.last_us = now_us;
        let next = session_locked(observation);
        let changed = next != self.locked;
        self.locked = next;
        changed
    }

    pub fn next_check_us(&self) -> i64 {
        if self.locked {
            self.last_us + Self::IDLE_RECHECK_US
        } else {
            i64::MAX
        }
    }

    pub fn due(&self, now_us: i64) -> bool {
        self.locked && now_us - self.last_us >= Self::RECHECK_US
    }
}
