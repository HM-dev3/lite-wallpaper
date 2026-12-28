//! Offline optimizer sizing, interrupted-copy retention and action gating.
//! Every decision here is explicit and evidence-based; nothing is a promise of
//! measured savings.

use crate::adaptive::{optimizer_caps_for_tier, HardwareTier};
use crate::json::Json;
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptimizerTarget {
    pub width: u32,
    pub height: u32,
    pub numerator: u32,
    pub denominator: u32,
    pub bitrate: u32,
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let next = a % b;
        a = b;
        b = next;
    }
    a
}

#[derive(Clone, Copy)]
struct Ratio {
    numerator: u64,
    denominator: u64,
}

fn ratio_less(a: Ratio, b: Ratio) -> bool {
    a.numerator * b.denominator < b.numerator * a.denominator
}

fn ratio_min(a: Ratio, b: Ratio) -> Ratio {
    if ratio_less(a, b) {
        a
    } else {
        b
    }
}

fn ratio_max(a: Ratio, b: Ratio) -> Ratio {
    if ratio_less(a, b) {
        b
    } else {
        a
    }
}

/// Largest ratio, never above 1, that maps `source` onto `target`.
fn display_ratio(source: u32, target: u32) -> Ratio {
    if source == 0 {
        return Ratio {
            numerator: 1,
            denominator: 1,
        };
    }
    let fitted = target.min(source).max(2);
    Ratio {
        numerator: u64::from(fitted),
        denominator: u64::from(source),
    }
}

/// Sizing follows the selected Windows wallpaper fit, because the fit decides
/// which part of the frame reaches the display. No fit or preset ever upscales
/// above the source resolution.
#[allow(clippy::too_many_arguments)]
pub fn optimizer_target(
    w: u32,
    h: u32,
    n: u32,
    d: u32,
    source_bitrate: u32,
    mw: u32,
    mh: u32,
    refresh: f64,
    preset: &str,
    fit: &str,
) -> OptimizerTarget {
    optimizer_target_for_tier(
        w,
        h,
        n,
        d,
        source_bitrate,
        mw,
        mh,
        refresh,
        preset,
        fit,
        HardwareTier::Modern,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn optimizer_target_for_tier(
    w: u32,
    h: u32,
    mut n: u32,
    mut d: u32,
    source_bitrate: u32,
    mw: u32,
    mh: u32,
    refresh: f64,
    preset: &str,
    fit: &str,
    tier: HardwareTier,
) -> OptimizerTarget {
    if n == 0 || d == 0 {
        n = 30;
        d = 1;
    }
    let divisor = gcd(n, d).max(1);
    n /= divisor;
    d /= divisor;
    let quality = preset == "quality";
    let efficient = preset == "efficient";
    let (tier_cap_w, tier_cap_h, tier_fps, tier_factor) = optimizer_caps_for_tier(tier);
    let known = mw > 0 && mh > 0;
    let mut horizontal = Ratio {
        numerator: 1,
        denominator: 1,
    };
    let mut vertical = horizontal;
    if !quality {
        if known && fit == "stretch" {
            horizontal = display_ratio(w, mw);
            vertical = display_ratio(h, mh);
        } else if known && fit != "center" {
            let across = display_ratio(w, mw);
            let down = display_ratio(h, mh);
            let uniform = if fit == "fit" {
                ratio_min(across, down)
            } else {
                ratio_max(across, down)
            };
            horizontal = uniform;
            vertical = uniform;
        }
        if efficient {
            let (cap_w, cap_h) = if h > w {
                (tier_cap_h, tier_cap_w)
            } else {
                (tier_cap_w, tier_cap_h)
            };
            let source_cap = ratio_min(display_ratio(w, cap_w), display_ratio(h, cap_h));
            horizontal = ratio_min(horizontal, source_cap);
            vertical = ratio_min(vertical, source_cap);
        }
    }
    let covering = fit == "fill" && !quality;
    let axis = |value: u32, ratio: Ratio| -> u32 {
        let scaled = u64::from(value) * ratio.numerator / ratio.denominator;
        let mut even = scaled & !1;
        if covering && scaled < u64::from(value) {
            even = (scaled + 1) & !1;
        }
        even.max(2) as u32
    };
    let tw = axis(w, horizontal);
    let th = axis(h, vertical);
    let ceiling = 60.0_f64.min(if refresh > 0.0 { refresh } else { 60.0 });
    let limit = if efficient {
        tier_fps.min(ceiling)
    } else {
        ceiling
    };
    if f64::from(n) / f64::from(d) > limit * 1.002 {
        let drop = (f64::from(n) / f64::from(d) / (limit * 1.002)).ceil() as u32;
        let near_budget = (f64::from(n) / f64::from(d)) / f64::from(drop) >= limit * 0.8;
        if near_budget && u64::from(d) * u64::from(drop) <= u64::from(u32::MAX) {
            d *= drop;
        } else {
            n = (limit * 1000.0).round() as u32;
            d = 1000;
        }
    }
    let rate = f64::from(n) / f64::from(d);
    let factor = if efficient {
        tier_factor
    } else if quality {
        0.16
    } else {
        0.10
    };
    let mut bitrate =
        (f64::from(tw) * f64::from(th) * rate * factor).clamp(1_000_000.0, 50_000_000.0) as u32;
    if source_bitrate >= 1_000_000 {
        bitrate = bitrate.min(source_bitrate);
    }
    OptimizerTarget {
        width: tw,
        height: th,
        numerator: n,
        denominator: d,
        bitrate,
    }
}

pub fn partial_copy_name(destination_stem: &str, process_id: u32, serial: i64) -> String {
    format!("{destination_stem}-{process_id}-{serial}.partial.mp4")
}

pub fn is_partial_copy_for(name: &str, destination_stem: &str) -> bool {
    let prefix = format!("{destination_stem}-");
    const SUFFIX: &str = ".partial.mp4";
    name.starts_with(&prefix) && name.ends_with(SUFFIX) && name.len() > prefix.len() + SUFFIX.len()
}

/// True only for a stale partial copy of this destination: same stem, the
/// partial suffix, and written more than one hour ago.
pub fn stale_partial_copy(
    name: &str,
    destination_stem: &str,
    written: SystemTime,
    now: SystemTime,
) -> bool {
    if !is_partial_copy_for(name, destination_stem) {
        return false;
    }
    written + Duration::from_secs(3600) <= now
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AssetEvidence {
    pub exists: bool,
    pub readable: bool,
    pub fresh: bool,
    pub playable: bool,
    pub managed: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct OptimizerActions {
    pub original: i64,
    pub prepared: i64,
    pub play_original: bool,
    pub play_prepared: bool,
    pub relink: bool,
    pub remove: bool,
    pub analyze: bool,
    pub convert: bool,
    pub cancel: bool,
}

fn text(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

/// Library entry key recording that the user chose "Use original".
pub const KEEP_ORIGINAL: &str = "keep_original";

/// `Some(true)` after "Use original", `Some(false)` after "Use copy" or Convert,
/// `None` while the app is free to decide.
fn playback_choice(entries: &[Json], path: &str) -> Option<bool> {
    entries
        .iter()
        .find(|item| text(item, "path") == path)
        .and_then(|item| item.get(KEEP_ORIGINAL))
        .and_then(Json::as_bool)
}

/// True when Apply must play this entry as is instead of an optimized copy.
pub fn keeps_original(entries: &[Json], path: &str) -> bool {
    playback_choice(entries, path) == Some(true)
}

/// The automatic copy is capped at 1080p30, so the quality presets never make one.
pub fn auto_optimizes_on_apply(entries: &[Json], path: &str, adaptive_mode: &str) -> bool {
    adaptive_mode != "quality" && !keeps_original(entries, path)
}

/// Respects the global "Automatic wallpaper optimization" preference from setup/Preferences.
pub fn auto_optimizes_on_apply_with_pref(
    entries: &[Json],
    path: &str,
    adaptive_mode: &str,
    auto_optimize_enabled: bool,
) -> bool {
    auto_optimize_enabled && auto_optimizes_on_apply(entries, path, adaptive_mode)
}

/// The original to return to when a quality preset is chosen while an automatic
/// copy is selected. A copy the user asked for is left alone.
pub fn original_of_automatic_copy(entries: &[Json], path: &str) -> Option<usize> {
    let copy = entries.iter().find(|item| text(item, "path") == path)?;
    let original = text(copy, "original_path");
    if original.is_empty() || playback_choice(entries, &original) == Some(false) {
        return None;
    }
    entries.iter().position(|item| text(item, "path") == original)
}

/// Clears an original's link to its prepared copy. Returns the original's index.
pub fn unlink_prepared_copy(entries: &mut [Json], original: &str) -> Option<usize> {
    let index = entries
        .iter()
        .position(|item| text(item, "path") == original)?;
    entries[index]
        .set("prepared_path", "")
        .set("prepared_revision", "");
    Some(index)
}

pub fn optimizer_actions(
    entries: &[Json],
    selected: &str,
    mut probe: impl FnMut(&Json) -> AssetEvidence,
    available: bool,
    running: bool,
    converting: bool,
    proposal: &Json,
) -> OptimizerActions {
    let mut actions = OptimizerActions {
        original: -1,
        prepared: -1,
        ..Default::default()
    };
    let find = |path: &str| -> i64 {
        entries
            .iter()
            .position(|item| text(item, "path") == path)
            .map(|index| index as i64)
            .unwrap_or(-1)
    };
    let selected_index = find(selected);
    actions.cancel = converting;
    if selected_index < 0 {
        return actions;
    }
    let selected_item = &entries[selected_index as usize];
    let origin = text(selected_item, "original_path");
    actions.original = find(if origin.is_empty() { selected } else { &origin });
    if actions.original < 0 {
        return actions;
    }
    let original = &entries[actions.original as usize];
    let source = probe(original);
    actions.play_original = available && source.readable && source.fresh && source.playable;
    actions.relink = available && !source.readable;
    actions.analyze = available && source.readable;
    let copy = text(original, "prepared_path");
    actions.prepared = if copy.is_empty() { -1 } else { find(&copy) };
    if actions.prepared >= 0 {
        let prepared = &entries[actions.prepared as usize];
        let evidence = probe(prepared);
        let linked = text(prepared, "original_path") == text(original, "path")
            && !text(original, "prepared_revision").is_empty()
            && text(original, "prepared_revision") == text(prepared, "revision");
        actions.play_prepared = available
            && linked
            && evidence.readable
            && evidence.fresh
            && evidence.playable
            && (!source.exists || source.fresh);
        actions.remove = available && !running && evidence.managed;
    } else if !copy.is_empty() {
        let mut tracked = Json::object();
        tracked.set("path", copy);
        actions.remove = available && !running && probe(&tracked).managed;
    }
    let useful = proposal.get("conversion_useful").and_then(Json::as_bool);
    actions.convert = available
        && !running
        && selected == text(original, "path")
        && source.readable
        && source.fresh
        && text(proposal, "source") == selected
        && text(proposal, "revision") == text(original, "revision")
        && useful == Some(true);
    actions
}

/// Removes duplicate uncompressed library entries whenever an optimized copy references
/// them via `original_path`. Transfers `favorite` / `pinned` flags onto the optimized copy
/// and clears its `original_path` link so it stands on its own. Original files on disk
/// are never deleted. Returns the number of duplicate entries removed.
pub fn deduplicate_optimized_entries(entries: &mut Vec<Json>) -> usize {
    let mut to_remove = vec![false; entries.len()];
    let mut flag_transfers: Vec<(usize, bool, bool)> = Vec::new();
    let mut unlink_indices: Vec<usize> = Vec::new();

    for (copy_idx, copy) in entries.iter().enumerate() {
        let copy_path = text(copy, "path");
        let orig_path = text(copy, "original_path");
        if copy_path.is_empty() || orig_path.is_empty() || copy_path == orig_path {
            continue;
        }
        let Some(orig_idx) = entries
            .iter()
            .position(|e| text(e, "path") == orig_path)
        else {
            continue;
        };
        if orig_idx == copy_idx || to_remove[orig_idx] {
            continue;
        }
        let fav = entries[orig_idx]
            .get("favorite")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        let pin = entries[orig_idx]
            .get("pinned")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        to_remove[orig_idx] = true;
        flag_transfers.push((copy_idx, fav, pin));
        unlink_indices.push(copy_idx);
    }

    for (copy_idx, fav, pin) in flag_transfers {
        if fav {
            entries[copy_idx].set("favorite", true);
        }
        if pin {
            entries[copy_idx].set("pinned", true);
        }
    }
    for copy_idx in unlink_indices {
        entries[copy_idx].set("original_path", "");
    }

    let mut removed = 0usize;
    let mut idx = 0usize;
    entries.retain(|_| {
        let drop = to_remove[idx];
        idx += 1;
        if drop {
            removed += 1;
        }
        !drop
    });
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_optimize_pref_overrides_mode_and_entry() {
        let mut entry = Json::object();
        entry.set("path", r"C:\wall\test.mp4");
        let entries = vec![entry];
        assert!(auto_optimizes_on_apply_with_pref(
            &entries,
            r"C:\wall\test.mp4",
            "auto",
            true
        ));
        assert!(!auto_optimizes_on_apply_with_pref(
            &entries,
            r"C:\wall\test.mp4",
            "auto",
            false
        ));
        assert!(!auto_optimizes_on_apply_with_pref(
            &entries,
            r"C:\wall\test.mp4",
            "eco",
            false
        ));
        assert!(!auto_optimizes_on_apply_with_pref(
            &entries,
            r"C:\wall\test.mp4",
            "quality",
            true
        ));
    }

    #[test]
    fn deduplicate_optimized_entries_removes_originals_and_preserves_flags() {
        let mut orig = Json::object();
        orig.set("path", r"C:\Walls\4k.mp4")
            .set("favorite", true)
            .set("pinned", true)
            .set("prepared_path", r"C:\Cache\4k-opt.mp4");
        let mut copy = Json::object();
        copy.set("path", r"C:\Cache\4k-opt.mp4")
            .set("original_path", r"C:\Walls\4k.mp4");
        let mut standalone = Json::object();
        standalone.set("path", r"C:\Walls\solo.mp4");

        let mut entries = vec![orig, copy, standalone];
        let removed = deduplicate_optimized_entries(&mut entries);
        assert_eq!(removed, 1);
        assert_eq!(entries.len(), 2);
        assert_eq!(text(&entries[0], "path"), r"C:\Cache\4k-opt.mp4");
        assert_eq!(text(&entries[0], "original_path"), "");
        assert_eq!(entries[0].get("favorite").and_then(Json::as_bool), Some(true));
        assert_eq!(entries[0].get("pinned").and_then(Json::as_bool), Some(true));
        assert_eq!(text(&entries[1], "path"), r"C:\Walls\solo.mp4");

        // Second pass is idempotent.
        assert_eq!(deduplicate_optimized_entries(&mut entries), 0);
    }
}
