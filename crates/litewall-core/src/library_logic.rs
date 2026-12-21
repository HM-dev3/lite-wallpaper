use crate::json::Json;

fn text(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn identity(a: &Json, b: &Json) -> bool {
    let revision_a = text(a, "revision");
    if revision_a.is_empty() || revision_a != text(b, "revision") {
        return false;
    }
    match (a.get("bytes"), b.get("bytes")) {
        (Some(Json::Number(a)), Some(Json::Number(b))) => a == b,
        _ => false,
    }
}

fn set_string(value: &mut Json, key: &str, text_value: &str) {
    value.set(key, text_value.to_string());
}

/// Relinking changes a cached path, not the identity of a prepared video. Keep
/// reversible links only when the existing size/revision evidence still agrees.
pub fn relink_library_entries(entries: &mut Json, missing: &str, replacement: &mut Json) -> bool {
    let Some(array) = entries.as_array_mut() else {
        return false;
    };
    if !replacement.is_object() {
        return false;
    }
    let destination = text(replacement, "path");
    let mut old = array.len();
    let mut duplicate = array.len();
    for (index, item) in array.iter().enumerate() {
        let path = text(item, "path");
        if path.eq_ignore_ascii_case(missing) {
            old = index;
        }
        if path.eq_ignore_ascii_case(&destination) {
            duplicate = index;
        }
    }
    if old == array.len() || destination.is_empty() {
        return false;
    }
    let prior = array[old].clone();
    let same = identity(&prior, replacement);
    for key in ["favorite", "pinned", "recent", crate::optimizer::KEEP_ORIGINAL] {
        if let Some(value) = prior.get(key) {
            replacement.set(key, value.clone());
        }
    }
    let links = if same {
        Some(prior.clone())
    } else if duplicate < array.len() && identity(&array[duplicate], replacement) {
        Some(array[duplicate].clone())
    } else {
        None
    };
    for key in ["prepared_path", "prepared_revision", "original_path"] {
        let value = links
            .as_ref()
            .and_then(|source| source.get(key))
            .cloned()
            .unwrap_or(Json::String(String::new()));
        replacement.set(key, value);
    }
    for item in array.iter_mut() {
        if !item.is_object() {
            continue;
        }
        for key in ["prepared_path", "original_path"] {
            if text(item, key).eq_ignore_ascii_case(missing) {
                set_string(item, key, if same { &destination } else { "" });
                if !same && key == "prepared_path" {
                    set_string(item, "prepared_revision", "");
                }
            }
        }
    }
    array[old] = replacement.clone();
    if duplicate < array.len() && duplicate != old {
        array.remove(duplicate);
    }
    true
}
