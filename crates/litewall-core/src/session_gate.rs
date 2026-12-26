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
    locked_since_us: i64,
}

impl SessionGate {
    pub const RECHECK_US: i64 = 250_000;
    pub const FAST_LOGON_RECHECK_US: i64 = 500_000;
    pub const FAST_LOGON_WINDOW_US: i64 = 10_000_000;
    pub const IDLE_RECHECK_US: i64 = 2_000_000;

    pub fn locked(&self) -> bool {
        self.locked
    }

    /// Returns true when the lock state changed.
    pub fn observe(&mut self, observation: &SessionObservation, now_us: i64) -> bool {
        self.last_us = now_us;
        let next = session_locked(observation);
        let changed = next != self.locked;
        if next && !self.locked {
            self.locked_since_us = now_us;
        } else if !next {
            self.locked_since_us = 0;
        }
        self.locked = next;
        changed
    }

    pub fn next_check_us(&self) -> i64 {
        if self.locked {
            let interval = if self.last_us.saturating_sub(self.locked_since_us)
                < Self::FAST_LOGON_WINDOW_US
            {
                Self::FAST_LOGON_RECHECK_US
            } else {
                Self::IDLE_RECHECK_US
            };
            self.last_us + interval
        } else {
            i64::MAX
        }
    }

    pub fn due(&self, now_us: i64) -> bool {
        self.locked && now_us - self.last_us >= Self::RECHECK_US
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_gate_rechecks_quickly_after_lock_transition() {
        let mut gate = SessionGate::default();
        assert_eq!(gate.next_check_us(), i64::MAX);

        let locked_obs = SessionObservation {
            info_valid: true,
            active: true,
            flags_unlock: false,
            desktop_accessible: false,
            lock_screen_foreground: true,
        };
        let unlocked_obs = SessionObservation {
            info_valid: true,
            active: true,
            flags_unlock: true,
            desktop_accessible: true,
            lock_screen_foreground: false,
        };

        assert!(gate.observe(&locked_obs, 1_000_000));
        assert!(gate.locked());
        assert_eq!(gate.next_check_us(), 1_500_000);

        // Still inside the 10s fast logon window -> 500ms recheck
        assert!(!gate.observe(&locked_obs, 5_000_000));
        assert_eq!(gate.next_check_us(), 5_500_000);

        // Past the 10s fast logon window -> 2s steady-state recheck
        assert!(!gate.observe(&locked_obs, 12_000_000));
        assert_eq!(gate.next_check_us(), 14_000_000);

        // Unlocked -> no periodic timer
        assert!(gate.observe(&unlocked_obs, 14_000_000));
        assert!(!gate.locked());
        assert_eq!(gate.next_check_us(), i64::MAX);
    }
}
