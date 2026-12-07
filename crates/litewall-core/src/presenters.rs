//! Output records and the media-owner presenter schedule. Native objects and
//! samples live in the associated presenter record, never in this dispatcher.

use crate::admission::Admission;
use crate::coverage::{Certificate, Token};
use crate::policy::Generations;
use crate::traits::ResourceIdentity;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct OutputIdentity {
    pub id: u64,
    pub incarnation: u64,
}

pub struct OutputRecord {
    pub identity: OutputIdentity,
    pub generations: Generations,
    pub topology_generation: u64,
    pub admission: Admission,
    last_useful_present_us: AtomicI64,
    presentation_period_us: AtomicI64,
    presentation_blocked: AtomicBool,
    pub device_invalidated: AtomicBool,
}

impl std::fmt::Debug for OutputRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutputRecord")
            .field("identity", &self.identity)
            .field("generations", &self.generations)
            .field("topology_generation", &self.topology_generation)
            .finish_non_exhaustive()
    }
}

impl OutputRecord {
    pub fn new(
        identity: OutputIdentity,
        generations: Generations,
        gates: u32,
        lease: Certificate,
    ) -> Self {
        Self {
            identity,
            generations,
            topology_generation: 0,
            admission: Admission::new(gates, lease),
            last_useful_present_us: AtomicI64::new(0),
            presentation_period_us: AtomicI64::new(33_333),
            presentation_blocked: AtomicBool::new(false),
            device_invalidated: AtomicBool::new(false),
        }
    }

    pub fn last_useful_present_us(&self) -> i64 {
        self.last_useful_present_us.load(Ordering::Relaxed)
    }

    pub fn set_last_useful_present_us(&self, value: i64) {
        self.last_useful_present_us.store(value, Ordering::Relaxed);
    }

    pub fn presentation_period_us(&self) -> i64 {
        self.presentation_period_us.load(Ordering::Relaxed)
    }

    pub fn set_presentation_period_us(&self, value: i64) {
        self.presentation_period_us.store(value, Ordering::Relaxed);
    }

    pub fn presentation_blocked(&self) -> bool {
        self.presentation_blocked.load(Ordering::Relaxed)
    }

    pub fn set_presentation_blocked(&self, value: bool) {
        self.presentation_blocked.store(value, Ordering::Relaxed);
    }

    pub fn device_invalidated(&self) -> bool {
        self.device_invalidated.load(Ordering::Relaxed)
    }

    pub fn set_device_invalidated(&self, value: bool) {
        self.device_invalidated.store(value, Ordering::Relaxed);
    }

    pub fn presentation_recent(&self, now: i64) -> bool {
        let last = self.last_useful_present_us();
        last > 0
            && now >= last
            && now - last <= std::cmp::max(1_000_000, self.presentation_period_us() * 3)
            && !self.presentation_blocked()
    }

    pub fn accepts(&self, token: Token) -> bool {
        token.output == self.identity.incarnation
            && token.shell == self.generations.shell
            && token.host == self.generations.host
            && (token.output_id == 0 || token.output_id == self.identity.id)
            && self.admission.accepts(token)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct PresenterIdentity {
    pub output: OutputIdentity,
    pub presenter: u64,
    pub adapter: ResourceIdentity,
    pub producer: ResourceIdentity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenterState {
    pub identity: PresenterIdentity,
    pub eligible: bool,
    pub pending: bool,
    pub capacity_ready: bool,
    pub capacity_waiting: bool,
    pub retiring: bool,
    pub gpu_pending: bool,
    pub flush_pending: bool,
    pub busy_returned: bool,
    pub due: Option<i64>,
    pub retry_at: Option<i64>,
}

impl PresenterState {
    fn new(identity: PresenterIdentity) -> Self {
        Self {
            identity,
            eligible: false,
            pending: false,
            capacity_ready: false,
            capacity_waiting: false,
            retiring: false,
            gpu_pending: false,
            flush_pending: false,
            busy_returned: false,
            due: None,
            retry_at: None,
        }
    }

    pub fn ready(&self, now: i64) -> bool {
        !self.retiring
            && self.eligible
            && self.pending
            && self.capacity_ready
            && self.due.is_some_and(|due| due <= now)
            && self.retry_at.is_none_or(|retry| retry <= now)
    }
}

pub struct PresenterDispatcher {
    records: Vec<PresenterState>,
    cursor: usize,
    last: HashMap<u64, PresenterIdentity>,
}

impl Default for PresenterDispatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl PresenterDispatcher {
    pub fn new() -> Self {
        Self {
            records: Vec::new(),
            cursor: 0,
            last: HashMap::new(),
        }
    }

    pub fn add(&mut self, identity: PresenterIdentity) -> &mut PresenterState {
        assert!(
            identity.output.id != 0
                && identity.output.incarnation != 0
                && identity.presenter != 0
                && identity.adapter.id != 0
                && identity.adapter.generation != 0
                && identity.producer.id != 0
                && identity.producer.generation != 0,
            "invalid presenter identity"
        );
        assert!(
            !self
                .records
                .iter()
                .any(|record| record.identity.output.id == identity.output.id),
            "duplicate output record"
        );
        if let Some(last) = self.last.get(&identity.output.id) {
            assert!(
                identity.output.incarnation > last.output.incarnation
                    || (identity.output.incarnation == last.output.incarnation
                        && identity.presenter > last.presenter),
                "reused presenter generation"
            );
        }
        self.last.insert(identity.output.id, identity);
        self.records.push(PresenterState::new(identity));
        self.records.last_mut().unwrap()
    }

    pub fn find(&self, identity: PresenterIdentity) -> Option<&PresenterState> {
        self.records
            .iter()
            .find(|record| record.identity == identity)
    }

    pub fn find_mut(&mut self, identity: PresenterIdentity) -> Option<&mut PresenterState> {
        self.records
            .iter_mut()
            .find(|record| record.identity == identity)
    }

    pub fn capacity(&mut self, identity: PresenterIdentity) -> bool {
        let Some(record) = self.find_mut(identity) else {
            return false;
        };
        if record.retiring || !record.pending {
            return false;
        }
        record.capacity_ready = true;
        record.capacity_waiting = false;
        true
    }

    pub fn available(&mut self, identity: PresenterIdentity) -> bool {
        let Some(record) = self.find_mut(identity) else {
            return false;
        };
        if record.retiring {
            return false;
        }
        if !record.eligible {
            record.capacity_waiting = false;
            return false;
        }
        if !record.capacity_waiting {
            return false;
        }
        record.capacity_ready = true;
        record.capacity_waiting = false;
        true
    }

    pub fn probe_due(&mut self, now: i64, mut probe: impl FnMut(&PresenterIdentity) -> bool) {
        let identities: Vec<PresenterIdentity> = self.records.iter().map(|r| r.identity).collect();
        for identity in identities {
            let due = {
                let Some(record) = self.find(identity) else {
                    continue;
                };
                !record.retiring
                    && record.eligible
                    && record.pending
                    && !record.capacity_ready
                    && !record.capacity_waiting
                    && record.due.is_some_and(|due| due <= now)
                    && record.retry_at.is_none_or(|retry| retry <= now)
            };
            if !due {
                continue;
            }
            if probe(&identity) {
                let _ = self.capacity(identity);
            } else if let Some(record) = self.find_mut(identity) {
                record.capacity_waiting = true;
            }
        }
    }

    pub fn busy(&mut self, identity: PresenterIdentity) -> Busy {
        let Some(record) = self.find_mut(identity) else {
            return Busy::Rejected;
        };
        if record.retiring || !record.pending {
            return Busy::Rejected;
        }
        if record.busy_returned {
            self.retire(identity, false);
            return Busy::Unsupported;
        }
        record.busy_returned = true;
        record.capacity_ready = false;
        record.capacity_waiting = true;
        record.due = None;
        record.retry_at = None;
        Busy::Waiting
    }

    pub fn next(&mut self, now: i64) -> Option<&mut PresenterState> {
        let count = self.records.len();
        if count == 0 {
            return None;
        }
        for offset in 0..count {
            let index = (self.cursor + offset) % count;
            if self.records[index].ready(now) {
                self.cursor = (index + 1) % count;
                return Some(&mut self.records[index]);
            }
        }
        None
    }

    pub fn retire(&mut self, identity: PresenterIdentity, flush_pending: bool) -> bool {
        let Some(record) = self.find_mut(identity) else {
            return false;
        };
        if record.retiring {
            return false;
        }
        record.retiring = true;
        record.eligible = false;
        record.pending = false;
        record.flush_pending = flush_pending;
        record.capacity_ready = false;
        record.capacity_waiting = false;
        record.due = None;
        record.retry_at = None;
        true
    }

    pub fn completed(&mut self, identity: PresenterIdentity) -> bool {
        let Some(record) = self.find_mut(identity) else {
            return false;
        };
        record.gpu_pending = false;
        record.busy_returned = false;
        true
    }

    pub fn flushed(&mut self, identity: PresenterIdentity) -> bool {
        let Some(record) = self.find_mut(identity) else {
            return false;
        };
        if !record.retiring || !record.flush_pending {
            return false;
        }
        record.flush_pending = false;
        true
    }

    /// The caller must remove wait handles and finish GPU retention first.
    pub fn erase(&mut self, identity: PresenterIdentity) -> bool {
        let Some(index) = self.records.iter().position(|record| {
            record.identity == identity
                && record.retiring
                && !record.gpu_pending
                && !record.flush_pending
        }) else {
            return false;
        };
        self.records.remove(index);
        if index < self.cursor && self.cursor > 0 {
            self.cursor -= 1;
        }
        if self.records.is_empty() {
            self.cursor = 0;
        } else {
            self.cursor %= self.records.len();
        }
        true
    }

    pub fn records(&self) -> &[PresenterState] {
        &self.records
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    Waiting,
    Unsupported,
    Rejected,
}
