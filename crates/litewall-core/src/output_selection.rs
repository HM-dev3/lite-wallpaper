use crate::config::{Config, OutputAssignment};
use crate::output_topology::OutputMapping;
use std::collections::BTreeMap;

pub const PRIMARY_TARGET: &str = "primary";

/// Extracts the non-zero `<mfg>:<prod>` EDID panel key from a `stable_identity` formatted
/// as `<adapter_path>:<mfg>:<prod>:<connector>`. Used to match the same physical panel
/// across Hybrid GPU / Advanced Optimus MUX switches when the PCI adapter prefix changes.
pub fn edid_panel_key(identity: &str) -> Option<&str> {
    let mut parts = identity.rsplitn(4, ':');
    let _connector = parts.next()?;
    let prod = parts.next()?;
    let mfg = parts.next()?;
    let valid_nonzero =
        |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && s.bytes().any(|b| b != b'0');
    if !valid_nonzero(mfg) || !valid_nonzero(prod) {
        return None;
    }
    let start = identity.len() - _connector.len() - 1 - prod.len() - 1 - mfg.len();
    let end = identity.len() - _connector.len() - 1;
    Some(&identity[start..end])
}

pub fn resolve_target<'a>(
    target: &str,
    identity: &str,
    outputs: &'a [OutputMapping],
    sole: bool,
) -> Option<&'a OutputMapping> {
    let mut matched: Option<&OutputMapping> = None;
    let mut count = 0usize;
    for mapping in outputs {
        if if target == PRIMARY_TARGET {
            mapping.primary
        } else {
            mapping.monitor == target
        } {
            matched = Some(mapping);
            count += 1;
        }
    }
    if count == 1 {
        return matched;
    }
    if count != 0 {
        return None;
    }
    if target == PRIMARY_TARGET {
        return if sole && outputs.len() == 1 {
            outputs.first()
        } else {
            None
        };
    }
    if !identity.is_empty() {
        count = 0;
        for mapping in outputs {
            if mapping.stable_identity == identity {
                matched = Some(mapping);
                count += 1;
            }
        }
        if count == 1 {
            return matched;
        }
        if count != 0 {
            return None;
        }
        if let Some(key) = edid_panel_key(identity) {
            count = 0;
            for mapping in outputs {
                if edid_panel_key(&mapping.stable_identity) == Some(key) {
                    matched = Some(mapping);
                    count += 1;
                }
            }
            if count == 1 {
                return matched;
            }
            if count != 0 {
                return None;
            }
        }
    }
    if sole && outputs.len() == 1 {
        outputs.first()
    } else {
        None
    }
}

/// Replace the saved assignment for the same display. A changed monitor path is
/// matched through its stable identity so a stale entry is migrated.
pub fn merge_assignment(list: &mut Vec<OutputAssignment>, next: OutputAssignment) {
    let mut same = list.iter().position(|old| old.monitor == next.monitor);
    if same.is_none() && !next.identity.is_empty() {
        same = list
            .iter()
            .position(|old| !old.identity.is_empty() && old.identity == next.identity);
    }
    if let Some(index) = same {
        list[index] = next;
    } else {
        list.push(next);
    }
}

/// Canonicalize `next` against live `outputs` and replace all existing entries in
/// `list` that resolve to the same physical monitor (eliminating `"primary"` vs
/// concrete monitor path duplicates).
pub fn merge_assignment_resolved(
    list: &mut Vec<OutputAssignment>,
    mut next: OutputAssignment,
    outputs: &[OutputMapping],
) {
    if !outputs.is_empty() {
        let sole = next.monitor == PRIMARY_TARGET;
        if let Some(mapping) = resolve_target(&next.monitor, &next.identity, outputs, sole) {
            next.monitor = mapping.monitor.clone();
            next.identity = mapping.stable_identity.clone();
        }
    }
    let matches_next = |old: &OutputAssignment| -> bool {
        if old.monitor == next.monitor {
            return true;
        }
        if !next.identity.is_empty() && !old.identity.is_empty() && old.identity == next.identity {
            return true;
        }
        if !outputs.is_empty() {
            let old_sole = old.monitor == PRIMARY_TARGET;
            if let Some(mapping) = resolve_target(&old.monitor, &old.identity, outputs, old_sole) {
                return mapping.monitor == next.monitor;
            }
        }
        false
    };
    let mut out = Vec::with_capacity(list.len() + 1);
    let mut replaced = false;
    for old in list.drain(..) {
        if matches_next(&old) {
            if !replaced {
                out.push(next.clone());
                replaced = true;
            }
        } else {
            out.push(old);
        }
    }
    if !replaced {
        out.push(next);
    }
    *list = out;
}

/// Canonicalize and deduplicate `config.assignments` against currently attached `outputs`.
/// When multiple entries (e.g. a stale concrete path and `"primary"`) resolve to the
/// same physical monitor, keeps the latest entry while leaving unresolved disconnected
/// multi-monitor assignments untouched.
pub fn heal_config_assignments(config: &mut Config, outputs: &[OutputMapping]) -> bool {
    if config.assignments.is_empty() || outputs.is_empty() {
        return false;
    }
    let before = config.clone();
    let mut deduped: Vec<OutputAssignment> = Vec::with_capacity(config.assignments.len());
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for mut assignment in config.assignments.drain(..) {
        let is_primary_alias = assignment.monitor == PRIMARY_TARGET;
        if let Some(mapping) = resolve_target(
            &assignment.monitor,
            &assignment.identity,
            outputs,
            is_primary_alias,
        ) {
            assignment.monitor = mapping.monitor.clone();
            assignment.identity = mapping.stable_identity.clone();
        }
        let key = assignment.monitor.clone();
        if let Some(&idx) = seen.get(&key) {
            deduped[idx] = assignment;
        } else {
            let idx = deduped.len();
            seen.insert(key, idx);
            deduped.push(assignment);
        }
    }
    config.assignments = deduped;
    if config.assignments.len() == 1 {
        let only = config.assignments[0].clone();
        config.kind = crate::config::infer_media_kind(&only.path).into();
        config.path = only.path;
        config.poster = only.poster;
        config.fit = only.fit;
        config.rotation = only.rotation;
        config.settings = only.settings;
        config.output.clear();
    }
    *config != before
}

#[derive(Debug, Clone, Default)]
pub struct OutputResolution {
    pub concrete: Config,
    pub intent: BTreeMap<String, String>,
    pub unresolved: Vec<String>,
}

pub fn resolve_outputs(source: &Config, outputs: &[OutputMapping]) -> OutputResolution {
    let mut result = OutputResolution {
        concrete: source.clone(),
        ..Default::default()
    };
    result.concrete.assignments.clear();
    result.concrete.output.clear();
    let mut bound: BTreeMap<String, OutputAssignment> = BTreeMap::new();

    let bind = |assignment: OutputAssignment,
                mapping: &OutputMapping,
                bound: &mut BTreeMap<String, OutputAssignment>,
                intent: &mut BTreeMap<String, String>| {
        let logical = assignment.monitor.clone();
        let mut concrete = assignment;
        concrete.monitor = mapping.monitor.clone();
        concrete.identity = mapping.stable_identity.clone();
        bound.insert(mapping.monitor.clone(), concrete);
        intent.insert(mapping.monitor.clone(), logical);
    };

    if source.assignments.is_empty() {
        if source.output.is_empty() {
            for mapping in outputs {
                bind(
                    source.assignment(&mapping.monitor),
                    mapping,
                    &mut bound,
                    &mut result.intent,
                );
            }
        } else {
            let assignment = source.assignment(&source.output);
            if let Some(mapping) =
                resolve_target(&assignment.monitor, &assignment.identity, outputs, true)
            {
                bind(assignment, mapping, &mut bound, &mut result.intent);
            } else {
                result.unresolved.push(assignment.monitor);
            }
        }
    } else {
        // Exact identities take priority over aliases and obsolete saved outputs.
        for assignment in &source.assignments {
            if assignment.monitor != PRIMARY_TARGET {
                if let Some(mapping) = resolve_target(&assignment.monitor, "", outputs, false) {
                    bind(assignment.clone(), mapping, &mut bound, &mut result.intent);
                }
            }
        }
        for assignment in &source.assignments {
            if assignment.monitor != PRIMARY_TARGET
                && resolve_target(&assignment.monitor, "", outputs, false).is_none()
            {
                if let Some(mapping) =
                    resolve_target(&assignment.monitor, &assignment.identity, outputs, false)
                {
                    let competing = source
                        .assignments
                        .iter()
                        .filter(|other| {
                            other.monitor != PRIMARY_TARGET
                                && resolve_target(&other.monitor, &other.identity, outputs, false)
                                    == Some(mapping)
                        })
                        .count();
                    if !bound.contains_key(&mapping.monitor) && competing == 1 {
                        bind(assignment.clone(), mapping, &mut bound, &mut result.intent);
                    } else {
                        result.unresolved.push(assignment.monitor.clone());
                    }
                }
            }
        }
        for assignment in &source.assignments {
            if assignment.monitor == PRIMARY_TARGET {
                if let Some(mapping) = resolve_target(&assignment.monitor, "", outputs, true) {
                    if !bound.contains_key(&mapping.monitor) {
                        bind(assignment.clone(), mapping, &mut bound, &mut result.intent);
                    } else {
                        result.unresolved.push(assignment.monitor.clone());
                    }
                } else {
                    result.unresolved.push(assignment.monitor.clone());
                }
            }
        }
        for assignment in &source.assignments {
            if assignment.monitor != PRIMARY_TARGET
                && resolve_target(&assignment.monitor, &assignment.identity, outputs, false)
                    .is_none()
            {
                // A legacy single-display remap must not replace a currently
                // resolved neighbor.
                let preferred = source
                    .assignments
                    .iter()
                    .filter(|other| other.path == source.path)
                    .count();
                if outputs.len() == 1
                    && bound.is_empty()
                    && (source.assignments.len() == 1
                        || (assignment.path == source.path && preferred == 1))
                {
                    bind(
                        assignment.clone(),
                        &outputs[0],
                        &mut bound,
                        &mut result.intent,
                    );
                } else {
                    result.unresolved.push(assignment.monitor.clone());
                }
            }
        }
    }
    result.concrete.assignments = bound.into_values().collect();
    result
}

pub fn enrich_output_identity(source: &mut Config, resolution: &OutputResolution) -> bool {
    let mut changed = false;
    for actual in &resolution.concrete.assignments {
        let Some(logical) = resolution.intent.get(&actual.monitor) else {
            continue;
        };
        let target_unused = !source
            .assignments
            .iter()
            .any(|other| other.monitor == actual.monitor);
        let found = source
            .assignments
            .iter_mut()
            .find(|item| &item.monitor == logical);
        if let Some(assignment) = found {
            let same_identity =
                !actual.identity.is_empty() && assignment.identity == actual.identity;
            if same_identity
                && logical != PRIMARY_TARGET
                && actual.monitor != *logical
                && target_unused
            {
                assignment.monitor = actual.monitor.clone();
                changed = true;
            } else if !actual.identity.is_empty() && assignment.identity != actual.identity {
                assignment.identity = actual.identity.clone();
                changed = true;
            }
        } else if source.assignments.is_empty() && !source.output.is_empty() {
            let mut saved = actual.clone();
            saved.monitor = logical.clone();
            source.assignments.push(saved);
            changed = true;
        }
    }
    if resolution.concrete.assignments.len() == 1 && source.assignments.len() > 1 {
        // Legacy single-panel history can contain obsolete per-monitor entries.
        let active = &resolution.concrete.assignments[0];
        if source.path != active.path
            || source.poster != active.poster
            || source.fit != active.fit
            || source.rotation != active.rotation
        {
            source.path = active.path.clone();
            source.poster = active.poster.clone();
            source.fit = active.fit.clone();
            source.rotation = active.rotation;
            changed = true;
        }
    }
    changed
}
