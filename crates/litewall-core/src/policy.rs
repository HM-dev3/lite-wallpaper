//! Independent runtime gates and the source/wall playback clocks.

use crate::{Error, Result};
use std::collections::BTreeSet;

pub type GateBits = u32;

pub const PAUSED: GateBits = 1;
pub const FULLSCREEN: GateBits = 2;
pub const DISPLAY_OFF: GateBits = 4;
pub const LOCKED: GateBits = 8;
pub const SUSPENDING: GateBits = 16;
pub const SAVER: GateBits = 32;
pub const REMOTE: GateBits = 64;
pub const INVALID_HOST: GateBits = 128;
pub const STOPPING: GateBits = 256;
pub const DESKTOP_COVERED: GateBits = 512;
pub const FOCUSED_APP: GateBits = 1024;
pub const RESOURCE_PRESSURE: GateBits = 2048;
pub const APP_RULE: GateBits = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Generations {
    pub shell: u64,
    pub host: u64,
    pub graphics: u64,
    pub media: u64,
}

impl Default for Generations {
    fn default() -> Self {
        Self::new()
    }
}

impl Generations {
    pub fn new() -> Self {
        Self {
            shell: 1,
            host: 1,
            graphics: 1,
            media: 1,
        }
    }

    pub fn host_lost(&mut self) {
        self.shell += 1;
        self.host += 1;
        self.graphics += 1;
        self.media += 1;
    }

    pub fn device_lost(&mut self) {
        self.graphics += 1;
        self.media += 1;
    }

    pub fn media_changed(&mut self) {
        self.media += 1;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Policy {
    pub gates: GateBits,
}

impl Policy {
    pub fn new(gates: GateBits) -> Self {
        Self { gates }
    }

    pub fn eligible(&self) -> bool {
        self.gates == 0
    }

    pub fn set(&mut self, gate: GateBits, on: bool) {
        if on {
            self.gates |= gate;
        } else {
            self.gates &= !gate;
        }
    }

    pub fn has(&self, gate: GateBits) -> bool {
        self.gates & gate != 0
    }
}

/// Source and wall clocks are separate. All values use signed 100 ns units.
#[derive(Debug, Clone)]
pub struct Timeline {
    pub source_origin_pts: i64,
    pub wall_epoch: i64,
    pub active_relative_anchor: i64,
    pub end_relative: i64,
    pub last_pts: i64,
    pub source_known: bool,
    pub wall_known: bool,
    pub resume_pending: bool,
    pub loop_boundary: Option<i64>,
    pub underruns: u64,
    pub rate_milli: i32,
}

impl Default for Timeline {
    fn default() -> Self {
        Self::new()
    }
}

impl Timeline {
    pub fn new() -> Self {
        Self {
            source_origin_pts: 0,
            wall_epoch: 0,
            active_relative_anchor: 0,
            end_relative: 0,
            last_pts: 0,
            source_known: false,
            wall_known: false,
            resume_pending: false,
            loop_boundary: None,
            underruns: 0,
            rate_milli: 1000,
        }
    }

    pub fn scale(&self, ticks: i64) -> Result<i64> {
        if ticks < 0 || self.rate_milli < 50 || self.rate_milli > 4000 || ticks > i64::MAX / 1000 {
            return Err(Error::new("invalid playback rate timing"));
        }
        if self.rate_milli == 1000 {
            Ok(ticks)
        } else {
            Ok(ticks * 1000 / i64::from(self.rate_milli))
        }
    }

    pub fn rate(&mut self, value: i32, now: Option<i64>) -> Result<()> {
        if !(50..=4000).contains(&value) {
            return Err(Error::new("invalid playback rate"));
        }
        if self.rate_milli == value {
            return Ok(());
        }
        if let Some(now) = now.filter(|now| *now >= 0) {
            if self.wall_known && self.source_known && !self.resume_pending {
                if self.rate_milli < 50 || self.rate_milli > 4000 {
                    return Err(Error::new("invalid playback rate timing"));
                }
                if now < self.wall_epoch {
                    let remaining = self.wall_epoch - now;
                    if remaining > i64::MAX / i64::from(self.rate_milli) {
                        return Err(Error::new("rate boundary overflow"));
                    }
                    self.wall_epoch = Self::add(
                        now,
                        remaining * i64::from(self.rate_milli) / i64::from(value),
                    )?;
                } else {
                    let elapsed = now - self.wall_epoch;
                    if elapsed > i64::MAX / i64::from(self.rate_milli) {
                        return Err(Error::new("rate anchor overflow"));
                    }
                    self.active_relative_anchor = Self::add(
                        self.active_relative_anchor,
                        elapsed * i64::from(self.rate_milli) / 1000,
                    )?;
                    self.wall_epoch = now;
                }
            } else {
                self.resume();
            }
        } else {
            self.resume();
        }
        self.rate_milli = value;
        Ok(())
    }

    pub fn difference(value: i64, origin: i64) -> Result<i64> {
        if value < origin {
            return Err(Error::new("invalid media timestamp difference"));
        }
        let delta = (value as u64).wrapping_sub(origin as u64);
        if delta > i64::MAX as u64 {
            return Err(Error::new("invalid media timestamp difference"));
        }
        Ok(delta as i64)
    }

    pub fn add(value: i64, offset: i64) -> Result<i64> {
        if value < 0 || offset < 0 || value > i64::MAX - offset {
            return Err(Error::new("invalid timeline endpoint"));
        }
        Ok(value + offset)
    }

    pub fn observe(&mut self, pts: i64, duration: i64) -> Result<()> {
        if duration <= 0 {
            return Err(Error::new("invalid sample duration"));
        }
        if self.source_known && pts <= self.last_pts {
            return Err(Error::new("unordered presentation timestamps"));
        }
        let origin = if self.source_known {
            self.source_origin_pts
        } else {
            pts
        };
        let end = Self::add(Self::difference(pts, origin)?, duration)?;
        self.source_origin_pts = origin;
        self.source_known = true;
        self.last_pts = pts;
        if end > self.end_relative {
            self.end_relative = end;
        }
        Ok(())
    }

    /// Resume changes only the wall mapping of the next useful sample.
    pub fn resume(&mut self) {
        self.resume_pending = true;
    }

    pub fn deadline(&mut self, pts: i64, now: i64) -> Result<i64> {
        if now < 0 {
            return Err(Error::new("invalid monotonic epoch"));
        }
        if !self.source_known || pts != self.last_pts {
            return Err(Error::new("unobserved presentation sample"));
        }
        let relative = Self::difference(pts, self.source_origin_pts)?;
        let (next_epoch, next_anchor, next_underruns, update_wall) =
            if !self.wall_known || self.resume_pending {
                let mut epoch = now;
                let mut underruns = self.underruns;
                if !self.resume_pending {
                    if let Some(boundary) = self.loop_boundary {
                        if now > boundary {
                            underruns += 1;
                        } else {
                            epoch = boundary;
                        }
                    }
                }
                (epoch, relative, underruns, true)
            } else {
                (self.wall_epoch, self.active_relative_anchor, self.underruns, false)
            };
        let due = if relative >= next_anchor {
            Self::add(next_epoch, self.scale(relative - next_anchor)?)?
        } else {
            let earlier = self.scale(next_anchor - relative)?;
            if earlier > next_epoch {
                0
            } else {
                next_epoch - earlier
            }
        };
        if update_wall {
            self.wall_epoch = next_epoch;
            self.active_relative_anchor = next_anchor;
            self.underruns = next_underruns;
            self.wall_known = true;
            self.resume_pending = false;
            self.loop_boundary = None;
        }
        Ok(due)
    }

    pub fn loop_clockwise(&mut self) -> Result<()> {
        if !self.source_known || !self.wall_known {
            return Err(Error::new("empty playback epoch"));
        }
        self.loop_boundary = Some(if self.end_relative >= self.active_relative_anchor {
            Self::add(
                self.wall_epoch,
                self.scale(self.end_relative - self.active_relative_anchor)?,
            )?
        } else {
            std::cmp::max(
                0,
                self.wall_epoch - self.scale(self.active_relative_anchor - self.end_relative)?,
            )
        });
        self.source_known = false;
        self.wall_known = false;
        self.end_relative = 0;
        Ok(())
    }

    /// Compatibility name for the previous API.
    pub fn loop_(&mut self) -> Result<()> {
        self.loop_clockwise()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Demand {
    pub due: Option<i64>,
    pub token: Generations,
}

impl Demand {
    pub fn ready(&self, policy: &Policy, current: &Generations, now: i64, capacity: bool) -> bool {
        policy.eligible()
            && self.token == *current
            && self.due.is_some_and(|due| due <= now)
            && capacity
    }

    pub fn cancel(&mut self) {
        self.due = None;
    }
}

#[derive(Debug, Clone, Default)]
pub struct RecoveryBudget {
    used: bool,
}

impl RecoveryBudget {
    pub fn take(&mut self) -> bool {
        if self.used {
            return false;
        }
        self.used = true;
        true
    }
}

pub fn clear_gate(gates: &mut BTreeSet<GateBits>, gate: GateBits) {
    gates.remove(&gate);
}
