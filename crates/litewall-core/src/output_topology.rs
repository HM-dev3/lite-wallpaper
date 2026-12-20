//! Control-owner topology reconciliation. Admission is the sole shared
//! control/media contract; no new owner, timer or periodic discovery is needed.

use crate::coverage::{area, clip, Certificate, Coalescer, Rect, State, Token, RECTANGLE_LIMIT};
use crate::policy::{Generations, DESKTOP_COVERED, INVALID_HOST};
use crate::presenters::{OutputIdentity, OutputRecord};
use crate::{Error, Result};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutputMapping {
    pub monitor: String,
    pub adapter: u64,
    pub source: u32,
    pub target: u32,
    pub bounds: Rect,
    pub dpi: u32,
    pub refresh_numerator: u32,
    pub refresh_denominator: u32,
    pub anchor: u64,
    pub parent_anchor: u64,
    pub shell_birth: u64,
    pub supported: bool,
    pub primary: bool,
    pub stable_identity: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OutputCallback {
    pub output: OutputIdentity,
    pub topology: u64,
    pub host: u64,
}

#[derive(Debug)]
pub struct MappedOutput {
    pub mapping: OutputMapping,
    pub media: Arc<OutputRecord>,
    pub topology: u64,
    pub host_handle: u64,
    pub local_mask: u32,
    pub dynamic: bool,
    pub poster_verified: bool,
    pub retired: bool,
    pub rebuild_host: bool,
    pub proof: Token,
    pub certificate: Certificate,
    pub coverage_work: Coalescer,
}

impl MappedOutput {
    pub fn callback(&self) -> OutputCallback {
        OutputCallback {
            output: self.media.identity,
            topology: self.topology,
            host: self.media.generations.host,
        }
    }
}

pub type MappedCell = Rc<RefCell<MappedOutput>>;

/// Immutable operation view passed to native hosts. Retaining this view
/// instead of a mutable borrow allows a native operation to re-enter the
/// topology transaction safely.
#[derive(Debug, Clone)]
pub struct OutputView {
    pub mapping: OutputMapping,
    pub identity: OutputIdentity,
    pub media: Arc<OutputRecord>,
    pub topology: u64,
    pub host_handle: u64,
}

pub trait OutputOperations {
    fn retire(&mut self, output: &OutputView);
    fn build(&mut self, output: &OutputView) -> u64;
    fn poster(&mut self, mapping: &OutputMapping) -> bool;
}

struct TopologyState {
    ids: BTreeMap<String, u64>,
    next_id: u64,
    next_incarnation: u64,
    next_host: u64,
    revision: u64,
    global: u32,
    committing: bool,
    outputs: Vec<MappedCell>,
}

#[derive(Clone)]
pub struct OutputTopology {
    state: Rc<RefCell<TopologyState>>,
}

impl Default for OutputTopology {
    fn default() -> Self {
        Self::new()
    }
}

impl OutputTopology {
    pub const MAXIMUM_OUTPUTS: usize = 16;

    pub fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(TopologyState {
                ids: BTreeMap::new(),
                next_id: 0,
                next_incarnation: 0,
                next_host: 0,
                revision: 0,
                global: 0,
                committing: false,
                outputs: Vec::new(),
            })),
        }
    }

    pub fn outputs(&self) -> Vec<MappedCell> {
        self.state.borrow().outputs.clone()
    }

    pub fn revision(&self) -> u64 {
        self.state.borrow().revision
    }

    pub fn find(&self, id: u64) -> Option<MappedCell> {
        self.state
            .borrow()
            .outputs
            .iter()
            .find(|output| output.borrow().media.identity.id == id)
            .cloned()
    }

    pub fn accepts(&self, key: OutputCallback) -> bool {
        let Some(output) = self.find(key.output.id) else {
            return false;
        };
        let output = output.borrow();
        !output.retired
            && output.dynamic
            && output.local_mask & INVALID_HOST == 0
            && output.callback() == key
    }

    fn masks(&self, output: &MappedCell, now: Option<i64>) {
        let global = self.state.borrow().global;
        let (local_mask, media) = {
            let output = output.borrow();
            (output.local_mask, output.media.clone())
        };
        media.admission.set_policy_gates(global | local_mask, now);
    }

    fn revoke(&self, output: &MappedCell, now: Option<i64>) {
        let media = {
            let mut output = output.borrow_mut();
            output.certificate.revoke();
            output.proof.session += 1;
            output.proof.event += 1;
            output.local_mask |= INVALID_HOST;
            output.media.clone()
        };
        let proof = output.borrow().proof;
        media.admission.scope(proof);
        self.masks(output, now);
    }

    /// An unknown affected set revokes all possible dependents before querying.
    pub fn begin(&self, affected: &[u64], unknown: bool, now: Option<i64>) -> u64 {
        let revision;
        let targets;
        {
            let mut state = self.state.borrow_mut();
            state.revision += 1;
            revision = state.revision;
            targets = state
                .outputs
                .iter()
                .filter(|output| unknown || affected.contains(&output.borrow().media.identity.id))
                .cloned()
                .collect::<Vec<_>>();
            for output in &targets {
                let mut output = output.borrow_mut();
                output.topology = revision;
                output.proof.topology = revision;
            }
        }
        for output in &targets {
            self.revoke(output, now);
        }
        revision
    }

    pub fn host_lost(&self, key: OutputCallback, now: Option<i64>) -> bool {
        let Some(output) = self.find(key.output.id) else {
            return false;
        };
        {
            let output = output.borrow();
            if output.retired || !output.dynamic || output.callback() != key {
                return false;
            }
        }
        self.begin(&[key.output.id], false, now);
        output.borrow_mut().rebuild_host = true;
        true
    }

    pub fn global(&self, bits: u32, now: Option<i64>) -> Result<()> {
        if bits & (INVALID_HOST | DESKTOP_COVERED) != 0 {
            return Err(Error::new("output-only global mask"));
        }
        let outputs;
        {
            let mut state = self.state.borrow_mut();
            state.global = bits;
            outputs = state.outputs.clone();
        }
        for output in &outputs {
            self.masks(output, now);
        }
        Ok(())
    }

    pub fn policy(
        &self,
        global_bits: u32,
        target: OutputCallback,
        local_bits: u32,
        now: Option<i64>,
    ) -> Result<()> {
        if global_bits & (INVALID_HOST | DESKTOP_COVERED) != 0 || local_bits & DESKTOP_COVERED != 0
        {
            return Err(Error::new("invalid scoped policy"));
        }
        let outputs;
        {
            let mut state = self.state.borrow_mut();
            state.global = global_bits;
            outputs = state.outputs.clone();
        }
        if let Some(output) = self.find(target.output.id) {
            let mut output = output.borrow_mut();
            if !output.retired && output.dynamic && output.callback() == target {
                output.local_mask = local_bits;
            }
        }
        for output in &outputs {
            self.masks(output, now);
        }
        Ok(())
    }

    pub fn local(&self, key: OutputCallback, bits: u32, now: Option<i64>) -> bool {
        if bits & DESKTOP_COVERED != 0 {
            return false;
        }
        let Some(output) = self.find(key.output.id) else {
            return false;
        };
        {
            let mut output = output.borrow_mut();
            if output.retired || !output.dynamic || output.callback() != key {
                return false;
            }
            output.local_mask = bits;
        }
        self.masks(&output, now);
        true
    }

    pub fn issue(&self, key: OutputCallback, lease: &Certificate, now: Option<i64>) -> bool {
        if !self.accepts(key) {
            return false;
        }
        let Some(output) = self.find(key.output.id) else {
            return false;
        };
        let proof = output.borrow().proof;
        if lease.token != proof || lease.witnesses == 0 || lease.witnesses > RECTANGLE_LIMIT {
            return false;
        }
        let media = output.borrow().media.clone();
        if !media.admission.issue(lease, now) {
            return false;
        }
        output.borrow_mut().certificate = *lease;
        true
    }

    pub fn renew(
        &self,
        key: OutputCallback,
        captured: &Certificate,
        observed: i64,
        now: Option<i64>,
    ) -> bool {
        if !self.accepts(key) {
            return false;
        }
        let Some(output) = self.find(key.output.id) else {
            return false;
        };
        let (proof, media) = {
            let output = output.borrow();
            (output.proof, output.media.clone())
        };
        if !media.admission.renew(captured, observed, proof, now, None) {
            return false;
        }
        let mut output = output.borrow_mut();
        output.certificate = *captured;
        output.certificate.observed_at = observed;
        output.certificate.expires_at = observed + crate::coverage::CERTIFICATE_AGE_US;
        true
    }

    pub fn invalidate(&self, key: OutputCallback, _now: Option<i64>) -> bool {
        if !self.accepts(key) {
            return false;
        }
        let Some(output) = self.find(key.output.id) else {
            return false;
        };
        let (proof, media) = {
            let mut output = output.borrow_mut();
            output.certificate.revoke();
            output.proof.event += 1;
            (output.proof, output.media.clone())
        };
        media.admission.scope(proof);
        true
    }

    pub fn fallback(
        &self,
        key: OutputCallback,
        ops: &mut dyn OutputOperations,
        now: Option<i64>,
    ) -> bool {
        let Some(output) = self.find(key.output.id) else {
            return false;
        };
        {
            let output = output.borrow();
            if output.retired || !output.dynamic || output.callback() != key {
                return false;
            }
        }
        self.revoke(&output, now);
        {
            let mut output = output.borrow_mut();
            output.dynamic = false;
        }
        let view = view_for(&output);
        ops.retire(&view);
        output.borrow_mut().host_handle = 0;
        let poster_verified = {
            let mapping = output.borrow().mapping.clone();
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ops.poster(&mapping)))
                .unwrap_or(false)
        };
        {
            let mut output = output.borrow_mut();
            output.poster_verified = poster_verified;
            if output.callback() != key {
                output.poster_verified = false;
                return false;
            }
        }
        true
    }

    pub fn commit(
        &self,
        ticket: u64,
        supplied: &[OutputMapping],
        ops: &mut dyn OutputOperations,
        now: Option<i64>,
    ) -> bool {
        {
            let state = self.state.borrow();
            if ticket != state.revision || state.committing {
                return false;
            }
        }
        let mut snapshot = supplied.to_vec();
        let invalid = snapshot.len() > Self::MAXIMUM_OUTPUTS || {
            let mut monitors = std::collections::BTreeSet::new();
            snapshot.iter().any(|mapping| {
                mapping.monitor.is_empty()
                    || area(mapping.bounds) == 0
                    || mapping.refresh_denominator == 0
                    || !monitors.insert(mapping.monitor.clone())
            })
        };
        if invalid {
            self.begin(&[], true, now);
            return false;
        }
        for index in 0..snapshot.len() {
            let current = snapshot[index].clone();
            let mut supported = current.supported;
            if current.adapter == 0
                || current.anchor == 0
                || current.shell_birth == 0
                || current.dpi == 0
                || current.refresh_numerator == 0
            {
                supported = false;
            }
            for prior in snapshot.iter_mut().take(index) {
                if (prior.adapter == current.adapter && prior.source == current.source)
                    || area(clip(current.bounds, prior.bounds)) != 0
                {
                    supported = false;
                    prior.supported = false;
                }
            }
            snapshot[index].supported = supported;
        }
        {
            let mut state = self.state.borrow_mut();
            state.committing = true;
        }
        let _guard = CommitGuard {
            topology: self.clone(),
        };
        let existing = self.state.borrow().outputs.clone();
        // Revoke ALL changed/removed dependencies before the first native rebuild.
        for output in &existing {
            let (mapping, rebuild) = {
                let output = output.borrow();
                (output.mapping.clone(), output.rebuild_host)
            };
            let matches = snapshot.iter().find(|candidate| **candidate == mapping);
            if matches.is_none() || rebuild {
                self.revoke(output, now);
            }
        }
        let mut next: Vec<MappedCell> = Vec::new();
        for output in &existing {
            let (mapping, rebuild, already_retired) = {
                let output = output.borrow();
                (output.mapping.clone(), output.rebuild_host, output.retired)
            };
            let exact = snapshot.iter().any(|candidate| candidate == &mapping);
            if !already_retired && (!exact || rebuild) {
                {
                    let mut record = output.borrow_mut();
                    record.retired = true;
                    record.dynamic = false;
                }
                let view = view_for(output);
                ops.retire(&view);
                output.borrow_mut().host_handle = 0;
            }
        }
        for mapping in &snapshot {
            if ticket != self.revision() {
                return self.abort(&next, &existing, ops, now);
            }
            let existing_match = {
                let state = self.state.borrow();
                state
                    .outputs
                    .iter()
                    .find(|output| {
                        let output = output.borrow();
                        !output.retired && &output.mapping == mapping
                    })
                    .cloned()
            };
            if let Some(output) = existing_match {
                let mut record = output.borrow_mut();
                if record.dynamic {
                    record.local_mask &= !INVALID_HOST;
                }
                drop(record);
                self.masks(&output, now);
                next.push(output);
                continue;
            }
            let (id, incarnation, host_generation, global) = {
                let mut state = self.state.borrow_mut();
                let id = if let Some(id) = state.ids.get(&mapping.monitor) {
                    *id
                } else {
                    state.next_id += 1;
                    let id = state.next_id;
                    state.ids.insert(mapping.monitor.clone(), id);
                    id
                };
                state.next_incarnation += 1;
                state.next_host += 1;
                (id, state.next_incarnation, state.next_host, state.global)
            };
            let generations = Generations {
                host: host_generation,
                ..Generations::new()
            };
            let mut record = OutputRecord::new(
                OutputIdentity { id, incarnation },
                generations,
                global | INVALID_HOST,
                Certificate::default(),
            );
            record.topology_generation = ticket;
            let media = Arc::new(record);
            let proof = Token {
                output: incarnation,
                shell: generations.shell,
                host: generations.host,
                session: 1,
                event: 1,
                output_id: id,
                topology: ticket,
            };
            media.admission.scope(proof);
            let output = Rc::new(RefCell::new(MappedOutput {
                mapping: mapping.clone(),
                media,
                topology: ticket,
                host_handle: 0,
                local_mask: INVALID_HOST,
                dynamic: false,
                poster_verified: false,
                retired: false,
                rebuild_host: false,
                proof,
                certificate: Certificate::default(),
                coverage_work: Coalescer::default(),
            }));
            next.push(output.clone());
            let poster_verified =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ops.poster(mapping)))
                    .unwrap_or(false);
            output.borrow_mut().poster_verified = poster_verified;
            if ticket != self.revision() {
                return self.abort(&next, &existing, ops, now);
            }
            if mapping.supported && poster_verified {
                let view = view_for(&output);
                let built =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ops.build(&view)))
                        .unwrap_or(0);
                if built != 0 {
                    let mut record = output.borrow_mut();
                    record.host_handle = built;
                    record.dynamic = true;
                } else {
                    let view = view_for(&output);
                    ops.retire(&view);
                }
            }
            if ticket != self.revision() {
                return self.abort(&next, &existing, ops, now);
            }
            if output.borrow().dynamic {
                output.borrow_mut().local_mask = 0;
            }
            self.masks(&output, now);
        }
        if ticket != self.revision() {
            return self.abort(&next, &existing, ops, now);
        }
        {
            let mut state = self.state.borrow_mut();
            state.outputs = next;
            state.committing = false;
        }
        true
    }

    fn abort(
        &self,
        next: &[MappedCell],
        existing: &[MappedCell],
        ops: &mut dyn OutputOperations,
        now: Option<i64>,
    ) -> bool {
        for output in next {
            if existing.iter().any(|old| Rc::ptr_eq(old, output)) {
                continue;
            }
            self.revoke(output, now);
            {
                let mut record = output.borrow_mut();
                record.retired = true;
                record.dynamic = false;
            }
            let view = view_for(output);
            ops.retire(&view);
            output.borrow_mut().host_handle = 0;
        }
        self.state.borrow_mut().committing = false;
        false
    }
}

fn view_for(output: &MappedCell) -> OutputView {
    let output = output.borrow();
    OutputView {
        mapping: output.mapping.clone(),
        identity: output.media.identity,
        media: output.media.clone(),
        topology: output.topology,
        host_handle: output.host_handle,
    }
}

struct CommitGuard {
    topology: OutputTopology,
}

impl Drop for CommitGuard {
    fn drop(&mut self) {
        let mut state = self.topology.state.borrow_mut();
        state.committing = false;
    }
}

/// The coverage work snapshot used by the controller's status output.
#[derive(Debug, Clone, Default)]
pub struct OutputCoverageStatus {
    pub state: State,
    pub certificate_positive: bool,
}

pub trait PosterApi {
    fn targets(&mut self) -> crate::Result<Vec<OutputMapping>>;
    fn set(&mut self, monitor: &str, image: &str) -> crate::Result<bool>;
    fn get(&mut self, monitor: &str) -> crate::Result<String>;
}

fn normalize_poster_path(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_verbatim = if let Some(rest) = trimmed.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = trimmed.strip_prefix(r"\\?\") {
        rest.to_string()
    } else if let Some(rest) = trimmed.strip_prefix("//?/UNC/") {
        format!(r"\\{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("//?/") {
        rest.to_string()
    } else {
        trimmed.to_string()
    };
    without_verbatim.replace('/', r"\").to_lowercase()
}

pub fn poster_paths_match(observed: &str, expected: &str) -> bool {
    let a = observed.trim();
    let b = expected.trim();
    if a.is_empty() && b.is_empty() {
        return true;
    }
    if a.is_empty() || b.is_empty() {
        return false;
    }
    normalize_poster_path(a) == normalize_poster_path(b)
}

/// Adapter deliberately has no all-output setter or global position operation.
pub fn targeted_poster(
    api: &mut dyn PosterApi,
    mapping: &OutputMapping,
    image: &str,
) -> crate::Result<bool> {
    if mapping.monitor.is_empty() || image.is_empty() {
        return Ok(false);
    }
    let targets = api.targets()?;
    let exact_matches = targets
        .iter()
        .filter(|target| target.monitor == mapping.monitor && target.bounds == mapping.bounds)
        .count();
    let matches = if exact_matches == 1 {
        1
    } else if exact_matches > 1 {
        exact_matches
    } else {
        targets
            .iter()
            .filter(|target| target.monitor == mapping.monitor)
            .count()
    };
    if matches != 1 {
        return Ok(false);
    }
    if !api.set(&mapping.monitor, image)? {
        return Ok(false);
    }
    Ok(poster_paths_match(&api.get(&mapping.monitor)?, image))
}

#[cfg(test)]
mod tests {
    use super::poster_paths_match;

    #[test]
    fn poster_paths_match_normalizes_prefixes_slashes_and_case() {
        assert!(poster_paths_match("", ""));
        assert!(poster_paths_match("   ", ""));
        assert!(!poster_paths_match("", r"C:\a.png"));
        assert!(!poster_paths_match(r"C:\a.png", ""));
        assert!(poster_paths_match(
            r"\\?\C:\Users\Test\AppData\Local\LiteWallpaper\posters\beta-1.png",
            r"c:/users/test/appdata/local/litewallpaper/posters/BETA-1.PNG"
        ));
        assert!(poster_paths_match(
            r"\\?\UNC\server\share\posters\beta-1.png",
            r"\\server\share\posters\beta-1.png"
        ));
        assert!(poster_paths_match(
            r"//?/UNC/server/share/posters/beta-1.png",
            r"\\server\share\posters\beta-1.png"
        ));
        assert!(poster_paths_match(
            r"C:\Users\Über\posters\beta-1.png",
            r"c:\users\über\posters\beta-1.png"
        ));
        assert!(!poster_paths_match(
            r"C:\Users\Test\posters\beta-1.png",
            r"C:\Users\Test\posters\beta-2.png"
        ));
    }
}
