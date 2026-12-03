use litewall_core::{Error, Result};

/// NUL-terminated UTF-16 for Win32 APIs.
pub fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// UTF-16 without the trailing terminator, e.g. for `PCWSTR` arguments that
/// already carry their own length.
pub fn to_wide_unterminated(value: &str) -> Vec<u16> {
    value.encode_utf16().collect()
}

pub fn to_utf8(value: &[u16]) -> Result<String> {
    let trimmed = match value.iter().position(|unit| *unit == 0) {
        Some(position) => &value[..position],
        None => value,
    };
    String::from_utf16(trimmed).map_err(|_| Error::new("UTF16"))
}

pub fn to_utf8_lossy(value: &[u16]) -> String {
    let trimmed = match value.iter().position(|unit| *unit == 0) {
        Some(position) => &value[..position],
        None => value,
    };
    String::from_utf16_lossy(trimmed)
}

pub fn from_buffer(value: &[u16]) -> String {
    to_utf8_lossy(value)
}

pub fn wide_slice(value: &[u16]) -> &[u16] {
    match value.iter().position(|unit| *unit == 0) {
        Some(position) => &value[..position],
        None => value,
    }
}

/// Case-insensitive ordinal comparison matching the previous path checks.
pub fn eq_ignore_case(a: &str, b: &str) -> bool {
    let a = to_wide_unterminated(a);
    let b = to_wide_unterminated(b);
    unsafe {
        windows::Win32::Globalization::CompareStringOrdinal(&a, &b, true).0 == 2
        /* CSTR_EQUAL */
    }
}

pub fn basename_ignore_case(path: &str, name: &str) -> bool {
    let file = std::path::Path::new(path)
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    eq_ignore_case(&file, name)
}

pub fn uppercase_lower(value: &str) -> String {
    value.to_lowercase()
}
