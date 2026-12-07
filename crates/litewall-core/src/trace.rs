//! Bounded diagnostic instrumentation. Serialization happens only after trust
//! is inactive; no allocation, I/O, timer or collector runs on renewal paths.

use crate::coverage::Token;
use crate::json::Json;
use crate::now_us;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Messages = 0,
    Events,
    Native,
    Lifecycle,
    Discovery,
    Gates,
    Recovery,
    Ipc,
    Cancel,
    Diagnostics,
    Logging,
    Persistence,
}

pub const PHASE_COUNT: usize = 12;
pub const PHASE_NAMES: [&str; PHASE_COUNT] = [
    "messages",
    "events",
    "native",
    "lifecycle",
    "discovery",
    "gates",
    "recovery",
    "ipc",
    "cancel",
    "diagnostics",
    "logging",
    "persistence",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Success = 0,
    ExpiredEntry = 1,
    ProofFailed = 2,
    BarrierIncomplete = 3,
    IdentityChanged = 4,
    PublicationRejected = 5,
}

/// Calibration margin before lease expiry.
pub const RENEWAL_LEAD_US: i64 = 50_000;

#[derive(Debug, Clone, Default)]
pub struct Row {
    pub id: u64,
    pub serial: u64,
    pub revision: u64,
    pub token: Token,
    pub observation: i64,
    pub expiry: i64,
    pub target: i64,
    pub lead: i64,
    pub wait_entry: i64,
    pub wait_return: i64,
    pub timeout: u32,
    pub wake: u32,
    pub s: i64,
    pub f: i64,
    pub c: i64,
    pub publication_entry: i64,
    pub lock_acquired: i64,
    pub returned: i64,
    pub outcome: u32,
    pub longest_us: i64,
    pub longest_phase: u32,
    pub phase_us: [i64; PHASE_COUNT],
}

pub struct RenewalTrace {
    rows: Vec<Row>,
    capacity: usize,
    count: u64,
    first_miss: Option<Row>,
    totals: [i64; PHASE_COUNT],
    maxima: [i64; PHASE_COUNT],
    pending: [i64; PHASE_COUNT],
    longest: i64,
    longest_phase: Phase,
    wait_entry: i64,
    wait_return: i64,
    timeout: u32,
    wake: u32,
}

impl Default for RenewalTrace {
    fn default() -> Self {
        Self::new()
    }
}

impl RenewalTrace {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            capacity: 1024,
            count: 0,
            first_miss: None,
            totals: [0; PHASE_COUNT],
            maxima: [0; PHASE_COUNT],
            pending: [0; PHASE_COUNT],
            longest: 0,
            longest_phase: Phase::Messages,
            wait_entry: 0,
            wait_return: 0,
            timeout: 0,
            wake: 0,
        }
    }

    pub fn phase(&mut self, phase: Phase, duration: i64) {
        let index = phase as usize;
        self.totals[index] += duration;
        self.pending[index] += duration;
        self.maxima[index] = self.maxima[index].max(duration);
        if duration > self.longest {
            self.longest = duration;
            self.longest_phase = phase;
        }
    }

    pub fn wait(&mut self, entry: i64, timeout: u32, returned: i64, reason: u32) {
        self.wait_entry = entry;
        self.timeout = timeout;
        self.wait_return = returned;
        self.wake = reason;
    }

    pub fn record(&mut self, mut row: Row) {
        self.count += 1;
        row.id = self.count;
        row.wait_entry = self.wait_entry;
        row.wait_return = self.wait_return;
        row.timeout = self.timeout;
        row.wake = self.wake;
        row.phase_us = self.pending;
        row.longest_us = self.longest;
        row.longest_phase = self.longest_phase as u32;
        let cap = self.capacity.max(1);
        let index = ((self.count - 1) % cap as u64) as usize;
        let is_miss = self.first_miss.is_none()
            && row.outcome != Outcome::Success as u32
            && row.c >= row.expiry;
        if index >= self.rows.len() {
            if is_miss {
                self.first_miss = Some(row.clone());
            }
            self.rows.push(row);
        } else {
            if is_miss {
                self.first_miss = Some(row.clone());
            }
            self.rows[index] = row;
        }
        self.pending = [0; PHASE_COUNT];
        self.longest = 0;
    }

    fn row_json(row: &Row) -> Json {
        let mut value = Json::array();
        let numbers: [i64; 28] = [
            row.id as i64,
            row.serial as i64,
            row.revision as i64,
            row.token.output as i64,
            row.token.shell as i64,
            row.token.host as i64,
            row.token.session as i64,
            row.token.event as i64,
            row.observation,
            row.expiry,
            row.target,
            row.lead,
            row.wait_entry,
            row.wait_return,
            i64::from(row.timeout),
            i64::from(row.wake),
            row.s,
            row.f,
            row.c,
            row.publication_entry,
            row.lock_acquired,
            row.returned,
            i64::from(row.outcome),
            (row.s - row.target).max(0),
            row.f - row.s,
            row.c - row.f,
            row.longest_us,
            i64::from(row.longest_phase),
        ];
        for number in numbers {
            value.push(number as f64);
        }
        for number in row.phase_us {
            value.push(number as f64);
        }
        value
    }

    pub fn json(&self) -> Json {
        let mut value = Json::object();
        let mut columns = Json::array();
        for name in [
            "id",
            "serial",
            "revision",
            "output",
            "shell",
            "host",
            "session",
            "event",
            "observation",
            "expiry",
            "target",
            "lead",
            "wait_entry",
            "wait_return",
            "timeout_ms",
            "wake",
            "S",
            "F",
            "C",
            "publication_entry",
            "lock_acquired",
            "returned",
            "outcome",
            "D",
            "V",
            "P",
            "longest_us",
            "longest_phase",
        ] {
            columns.push(name);
        }
        let mut phases = Json::array();
        for name in PHASE_NAMES {
            phases.push(name);
            columns.push(format!("{name}_us"));
        }
        let mut totals = Json::array();
        let mut maxima = Json::array();
        for index in 0..PHASE_COUNT {
            totals.push(self.totals[index] as f64);
            maxima.push(self.maxima[index] as f64);
        }
        let cap = self.capacity.max(1);
        let retained = self.count.min(cap as u64);
        let mut rows = Json::array();
        let start = self.count - retained;
        for sequence in start..self.count {
            let index = (sequence % cap as u64) as usize;
            if let Some(row) = self.rows.get(index) {
                rows.push(Self::row_json(row));
            }
        }
        value
            .set("columns", columns)
            .set("phases", phases)
            .set("phase_totals_us", totals)
            .set("phase_max_us", maxima)
            .set("attempts", self.count as f64)
            .set("overwritten", (self.count - retained) as f64)
            .set("rows", rows)
            .set(
                "first_miss",
                self.first_miss
                    .as_ref()
                    .map(Self::row_json)
                    .unwrap_or(Json::Null),
            )
            .set(
                "outcomes",
                "0 success; 1 expired entry; 2 proof failed; 3 incomplete barrier; 4 identity/generation changed; 5 publication rejected",
            )
            .set(
                "timing",
                "monotonic microseconds; E=D+V+P; C is fresh admission decision under guard; returned includes post-publication signaling; nested phases overlap",
            );
        value
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum OwnerKind {
    Invalidation = 1,
    Publication = 2,
    Validation = 3,
    Renewal = 4,
    Ack = 5,
    Read = 6,
    TimerArm = 7,
    TimerDisarm = 8,
    Present = 9,
    Wake = 10,
}

struct OwnerRow {
    sequence: AtomicU64,
    revision: AtomicU64,
    at: AtomicU64,
    mask: AtomicU64,
    kind: AtomicU64,
}

impl Default for OwnerRow {
    fn default() -> Self {
        Self {
            sequence: AtomicU64::new(0),
            revision: AtomicU64::new(0),
            at: AtomicU64::new(0),
            mask: AtomicU64::new(0),
            kind: AtomicU64::new(0),
        }
    }
}

/// Single owner writes; diagnostics read atomic slots without blocking it.
pub struct OwnerTrace {
    rows: Vec<OwnerRow>,
    count: AtomicU64,
}

impl Default for OwnerTrace {
    fn default() -> Self {
        Self::new()
    }
}

impl OwnerTrace {
    pub fn new() -> Self {
        Self {
            rows: (0..128).map(|_| OwnerRow::default()).collect(),
            count: AtomicU64::new(0),
        }
    }

    pub fn record(&self, kind: OwnerKind, revision: u64, mask: u32) {
        let sequence = self.count.fetch_add(1, Ordering::AcqRel) + 1;
        let row = &self.rows[((sequence - 1) % self.rows.len() as u64) as usize];
        row.sequence.store(0, Ordering::Release);
        row.at.store(now_us() as u64, Ordering::Relaxed);
        row.revision.store(revision, Ordering::Relaxed);
        row.mask.store(u64::from(mask), Ordering::Relaxed);
        row.kind.store(u64::from(kind as u32), Ordering::Relaxed);
        row.sequence.store(sequence, Ordering::Release);
    }

    pub fn json(&self) -> Json {
        let mut result = Json::object();
        let mut rows = Json::array();
        let count = self.count.load(Ordering::Acquire);
        let start = if count > 32 { count - 32 + 1 } else { 1 };
        for sequence in start..=count {
            let row = &self.rows[((sequence - 1) % self.rows.len() as u64) as usize];
            if row.sequence.load(Ordering::Acquire) != sequence {
                continue;
            }
            let at = row.at.load(Ordering::Relaxed);
            let rev = row.revision.load(Ordering::Relaxed);
            let mask = row.mask.load(Ordering::Relaxed);
            let kind = row.kind.load(Ordering::Relaxed);
            if row.sequence.load(Ordering::Acquire) != sequence {
                continue;
            }
            let mut value = Json::array();
            value
                .push(sequence as f64)
                .push(at as f64)
                .push(rev as f64)
                .push(mask as f64)
                .push(kind as f64);
            rows.push(value);
        }
        result
            .set("count", count as f64)
            .set("capacity", self.rows.len() as f64)
            .set("rows", rows);
        result
    }
}
