//! Media-owner-only physical adapter routing. LUIDs are routing keys, never
//! permission to move a surface. Device incarnations live while the lease is live.

use crate::traits::ResourceIdentity;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lease {
    pub physical: u64,
    pub device: ResourceIdentity,
}

#[derive(Debug, Clone)]
struct Slot {
    lease: Lease,
    retiring: bool,
}

#[derive(Debug, Default)]
pub struct AdapterDomains {
    live: BTreeMap<u64, Slot>,
    last: BTreeMap<u64, ResourceIdentity>,
    next: u64,
}

impl AdapterDomains {
    pub const LIMIT: usize = 16; // up to 8 outputs plus retiring overlap

    pub fn new() -> Self {
        Self::default()
    }

    pub fn acquire(&mut self, physical: u64, generation: u64) -> Option<Lease> {
        if physical == 0 || generation == 0 {
            return None;
        }
        if let Some(found) = self.live.get(&physical) {
            if !found.retiring && found.lease.device.generation == generation {
                return Some(found.lease);
            }
            return None; // Finish retirement before replacing a live device.
        }
        if self.live.len() >= Self::LIMIT {
            return None;
        }
        if let Some(last) = self.last.get(&physical) {
            if generation <= last.generation {
                return None;
            }
        }
        self.next += 1;
        let lease = Lease {
            physical,
            device: ResourceIdentity {
                id: self.next,
                generation,
            },
        };
        self.live.insert(
            physical,
            Slot {
                lease,
                retiring: false,
            },
        );
        self.last.insert(physical, lease.device);
        Some(lease)
    }

    pub fn accepts(&self, lease: Lease) -> bool {
        self.live
            .get(&lease.physical)
            .is_some_and(|slot| slot.lease == lease && !slot.retiring)
    }

    pub fn retire(&mut self, lease: Lease) -> bool {
        let Some(slot) = self.live.get_mut(&lease.physical) else {
            return false;
        };
        if slot.lease != lease || slot.retiring {
            return false;
        }
        slot.retiring = true;
        true
    }

    pub fn release(&mut self, lease: Lease) -> bool {
        let Some(slot) = self.live.get(&lease.physical) else {
            return false;
        };
        if slot.lease != lease || !slot.retiring {
            return false;
        }
        self.live.remove(&lease.physical);
        true
    }

    pub fn size(&self) -> usize {
        self.live.len()
    }
}
