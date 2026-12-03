/// Bounded, event-anchored recovery for an output mapping that is not ready at
/// startup. Every fresh event re-arms the ladder and the whole recovery ends by
/// itself: nothing here polls.
#[derive(Debug, Clone, Default)]
pub struct StartupMappingRecovery {
    attempts: usize,
    tail: usize,
    armed: bool,
    exhausted: bool,
}

impl StartupMappingRecovery {
    pub const LADDER_MS: [u32; 5] = [250, 1000, 3000, 8000, 15000];
    pub const TAIL_MS: u32 = 60_000;
    pub const MAXIMUM_TAIL_ATTEMPTS: usize = 5;

    pub fn arm(&mut self) {
        self.armed = true;
        self.exhausted = false;
        self.attempts = 0;
        self.tail = 0;
    }

    pub fn resolved(&mut self) {
        self.armed = false;
        self.exhausted = false;
        self.attempts = 0;
        self.tail = 0;
    }

    pub fn next(&mut self, mapped: bool, desktop_pending: bool) -> Option<u32> {
        if mapped {
            self.resolved();
            return None;
        }
        if !self.armed || desktop_pending {
            return None;
        }
        if self.attempts < Self::LADDER_MS.len() {
            let value = Self::LADDER_MS[self.attempts];
            self.attempts += 1;
            return Some(value);
        }
        if self.tail < Self::MAXIMUM_TAIL_ATTEMPTS {
            self.tail += 1;
            return Some(Self::TAIL_MS);
        }
        self.armed = false;
        self.exhausted = true;
        None
    }

    pub fn pending(&self) -> bool {
        self.armed
    }

    pub fn exhausted(&self) -> bool {
        self.exhausted
    }

    pub fn total_attempts(&self) -> usize {
        self.attempts + self.tail
    }
}
