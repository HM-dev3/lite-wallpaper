use crate::json::Json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachedMonitorIdentity {
    pub monitor: String,
    pub stable_identity: String,
}

/// Pure journal matching/migration helper for static-restore.json.
/// Backward-compatible with existing 4-field entries while allowing an
/// optional "identity" field so monitor UID churn migrates the existing entry
/// instead of leaking an unattached orphan row.
pub fn journal_row_identity(row: &Json) -> String {
    row.get("identity")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn row_monitor(row: &Json) -> &str {
    row.get("monitor").and_then(Json::as_str).unwrap_or("")
}

/// Finds the index in `rows` matching `monitor`, or if absent and
/// `stable_identity` is non-empty, finds a unique detached entry (not present
/// in `attached_monitors`) with the same identity. Returns None if no match.
pub fn find_restore_journal_entry(
    rows: &Json,
    monitor: &str,
    stable_identity: &str,
    attached_monitors: &[String],
) -> Option<usize> {
    let array = rows.as_array()?;
    for (index, row) in array.iter().enumerate() {
        if row_monitor(row) == monitor {
            return Some(index);
        }
    }
    if stable_identity.is_empty() {
        return None;
    }
    let mut found: Option<usize> = None;
    for (index, row) in array.iter().enumerate() {
        let row_mon = row_monitor(row);
        let still_attached = attached_monitors.iter().any(|attached| attached == row_mon);
        if still_attached {
            continue;
        }
        if journal_row_identity(row) == stable_identity {
            if found.is_some() {
                return None; // Ambiguous identity; never guess.
            }
            found = Some(index);
        }
    }
    found
}

/// Resolves the currently attached monitor ID for a restore journal entry.
pub fn resolve_restore_target_monitor(
    rows: &Json,
    row_index: usize,
    attached_monitors: &[String],
    mapped_identities: &[AttachedMonitorIdentity],
) -> String {
    let Some(array) = rows.as_array() else {
        return String::new();
    };
    let Some(row) = array.get(row_index) else {
        return String::new();
    };
    let stored = row_monitor(row);
    if attached_monitors
        .iter()
        .filter(|attached| attached.as_str() == stored)
        .count()
        == 1
    {
        return stored.to_string();
    }
    let identity = journal_row_identity(row);
    if identity.is_empty() {
        return String::new();
    }
    let mut matched = String::new();
    for candidate in mapped_identities {
        if candidate.stable_identity != identity {
            continue;
        }
        if attached_monitors
            .iter()
            .filter(|attached| **attached == candidate.monitor)
            .count()
            != 1
        {
            continue;
        }
        let claimed_by_other = array
            .iter()
            .enumerate()
            .any(|(index, other)| index != row_index && row_monitor(other) == candidate.monitor);
        if claimed_by_other {
            continue;
        }
        if !matched.is_empty() && matched != candidate.monitor {
            return String::new(); // Ambiguous.
        }
        matched = candidate.monitor.clone();
    }
    matched
}
