use crate::config::{Config, OutputAssignment};
use crate::output_topology::OutputMapping;
use std::collections::BTreeMap;

pub const PRIMARY_TARGET: &str = "primary";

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
        return None; // A primary flag is authoritative.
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
        if source.path != active.path || source.poster != active.poster || source.fit != active.fit
        {
            source.path = active.path.clone();
            source.poster = active.poster.clone();
            source.fit = active.fit.clone();
            changed = true;
        }
    }
    changed
}
