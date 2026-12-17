//! Bounded coverage-lease publication shared by the control and media owners.
//! Only copies and monotonic-clock checks happen under the guard.

use crate::coverage::{Certificate, Token};
use crate::now_us;
use crate::policy::{DESKTOP_COVERED, INVALID_HOST};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq)]
pub struct AdmissionRecord {
    pub revision: u64,
    pub gates: u32,
    pub lease: Certificate,
}

impl AdmissionRecord {
    pub fn effective(&self, now: i64) -> u32 {
        if self.lease.positive && now < self.lease.expires_at {
            self.gates
        } else {
            self.gates & !DESKTOP_COVERED
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RenewalTiming {
    pub entered: i64,
    pub locked: i64,
    pub decision: i64,
    pub revision: u64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Expiry {
    pub serial: u64,
    pub revision: u64,
    pub deadline: i64,
    pub at: i64,
    pub gates: u32,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub requested: AdmissionRecord,
    pub applied: AdmissionRecord,
    pub misses: u64,
    pub last_expiry: Expiry,
}

struct Inner {
    current: AdmissionRecord,
    ack: AdmissionRecord,
    misses: u64,
    scope: Option<Token>,
    accepting: bool,
    last_expiry: Expiry,
}

pub struct Admission {
    inner: Mutex<Inner>,
}

impl Admission {
    pub fn new(mask: u32, lease: Certificate) -> Self {
        let mut gates = mask;
        if !lease.positive {
            gates &= !DESKTOP_COVERED;
        }
        Self {
            inner: Mutex::new(Inner {
                current: AdmissionRecord {
                    revision: 0,
                    gates,
                    lease,
                },
                ack: AdmissionRecord {
                    revision: 0,
                    gates: 0,
                    lease: Certificate::default(),
                },
                misses: 0,
                scope: None,
                accepting: true,
                last_expiry: Expiry::default(),
            }),
        }
    }

    fn time(supplied: Option<i64>) -> i64 {
        match supplied {
            Some(value) if value >= 0 => value,
            _ => now_us(),
        }
    }

    fn expire(inner: &mut Inner, now: i64) {
        if inner.current.lease.positive && now >= inner.current.lease.expires_at {
            inner.current.lease.positive = false;
            inner.current.gates &= !DESKTOP_COVERED;
            inner.current.revision += 1;
            inner.misses += 1;
            inner.last_expiry = Expiry {
                serial: inner.current.lease.serial,
                revision: inner.current.revision,
                deadline: inner.current.lease.expires_at,
                at: now,
                gates: inner.current.gates,
            };
        }
    }

    pub fn close(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.accepting = false;
        inner.current.lease.positive = false;
        inner.current.gates = (inner.current.gates & !DESKTOP_COVERED) | INVALID_HOST;
        inner.current.revision += 1;
    }

    /// Control-owner invalidation and publication use the same guard.
    pub fn scope(&self, token: Token) {
        let mut inner = self.inner.lock().unwrap();
        if inner.scope.is_some_and(|scope| scope == token) {
            return;
        }
        inner.scope = Some(token);
        inner.current.lease.positive = false;
        inner.current.gates &= !DESKTOP_COVERED;
        inner.current.revision += 1;
    }

    pub fn accepts(&self, token: Token) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.accepting && inner.scope.is_none_or(|scope| scope == token)
    }

    pub fn read(&self, retire: bool, now: Option<i64>) -> AdmissionRecord {
        let mut inner = self.inner.lock().unwrap();
        if retire {
            Self::expire(&mut inner, Self::time(now));
        }
        inner.current.clone()
    }

    pub fn set_policy_gates(&self, policy_gates: u32, now: Option<i64>) -> AdmissionRecord {
        let mut inner = self.inner.lock().unwrap();
        let before_gates = inner.current.gates;
        Self::expire(&mut inner, Self::time(now));
        let next = (policy_gates & !DESKTOP_COVERED)
            | if inner.current.lease.positive {
                DESKTOP_COVERED
            } else {
                0
            }
            | if inner.accepting { 0 } else { INVALID_HOST };
        if inner.current.gates != next || before_gates != inner.current.gates {
            inner.current.gates = next;
            inner.current.revision += 1;
        }
        inner.current.clone()
    }

    pub fn revoke_coverage(&self, now: Option<i64>) -> AdmissionRecord {
        let mut inner = self.inner.lock().unwrap();
        Self::expire(&mut inner, Self::time(now));
        let before_positive = inner.current.lease.positive;
        let before_gates = inner.current.gates;
        inner.current.lease.positive = false;
        inner.current.gates &= !DESKTOP_COVERED;
        if !inner.accepting {
            inner.current.gates |= INVALID_HOST;
        }
        if before_positive || inner.current.gates != before_gates {
            inner.current.revision += 1;
        }
        inner.current.clone()
    }

    pub fn mask(&self, gates: u32, now: Option<i64>) -> AdmissionRecord {
        let mut inner = self.inner.lock().unwrap();
        Self::expire(&mut inner, Self::time(now));
        if gates & DESKTOP_COVERED == 0 {
            inner.current.lease.positive = false;
        }
        inner.current.gates = (gates & !DESKTOP_COVERED)
            | if inner.current.lease.positive {
                DESKTOP_COVERED
            } else {
                0
            }
            | if inner.accepting { 0 } else { INVALID_HOST };
        inner.current.revision += 1;
        inner.current.clone()
    }

    pub fn issue(&self, lease: &Certificate, now: Option<i64>) -> bool {
        let mut inner = self.inner.lock().unwrap();
        let at = Self::time(now);
        Self::expire(&mut inner, at);
        if !inner.accepting
            || inner.scope.is_some_and(|scope| scope != lease.token)
            || !lease.positive
            || lease.serial <= inner.current.lease.serial
            || at < lease.observed_at
            || at >= lease.expires_at
            || lease.expires_at - lease.observed_at != crate::coverage::CERTIFICATE_AGE_US
        {
            return false;
        }
        inner.current.lease = *lease;
        inner.current.gates |= DESKTOP_COVERED;
        inner.current.revision += 1;
        true
    }

    pub fn renew(
        &self,
        captured: &Certificate,
        observed: i64,
        token: Token,
        now: Option<i64>,
        mut timing: Option<&mut RenewalTiming>,
    ) -> bool {
        if let Some(timing) = timing.as_deref_mut() {
            timing.entered = Self::time(now);
        }
        let mut inner = self.inner.lock().unwrap();
        let mut at = Self::time(now);
        Self::expire(&mut inner, at);
        if let Some(timing) = timing.as_deref_mut() {
            timing.locked = at;
            timing.decision = at;
            timing.revision = inner.current.revision;
        }
        let lease = &inner.current.lease;
        if !inner.accepting
            || inner.scope.is_some_and(|scope| scope != token)
            || !lease.positive
            || !captured.positive
            || lease.serial != captured.serial
            || lease.token != captured.token
            || token != lease.token
            || lease.expires_at != captured.expires_at
            || observed < lease.observed_at
            || at < observed
            || observed > i64::MAX - crate::coverage::CERTIFICATE_AGE_US
            || observed + crate::coverage::CERTIFICATE_AGE_US <= lease.expires_at
            || at - observed >= crate::coverage::CERTIFICATE_AGE_US
        {
            return false;
        }
        at = Self::time(now);
        if let Some(timing) = timing.as_deref_mut() {
            timing.decision = at;
        }
        if at >= lease.expires_at || at - observed >= crate::coverage::CERTIFICATE_AGE_US {
            Self::expire(&mut inner, at);
            return false;
        }
        inner.current.lease.observed_at = observed;
        inner.current.lease.expires_at = observed + crate::coverage::CERTIFICATE_AGE_US;
        inner.current.revision += 1;
        if let Some(timing) = timing {
            timing.revision = inner.current.revision;
        }
        true
    }

    pub fn acknowledge(&self, record: AdmissionRecord) {
        let mut inner = self.inner.lock().unwrap();
        inner.ack = record;
    }

    pub fn snapshot(&self) -> Snapshot {
        let inner = self.inner.lock().unwrap();
        Snapshot {
            requested: inner.current.clone(),
            applied: inner.ack.clone(),
            misses: inner.misses,
            last_expiry: inner.last_expiry,
        }
    }

    pub fn acknowledged(&self, revision: u64) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.ack.revision >= revision
    }

    pub fn current_ack(&self, now: Option<i64>) -> bool {
        let inner = self.inner.lock().unwrap();
        let at = Self::time(now);
        inner.ack.revision == inner.current.revision
            && inner.ack.lease.serial == inner.current.lease.serial
            && inner.ack.lease.token == inner.current.lease.token
            && inner.ack.lease.expires_at == inner.current.lease.expires_at
            && inner.ack.effective(at) == inner.current.effective(at)
    }
}
