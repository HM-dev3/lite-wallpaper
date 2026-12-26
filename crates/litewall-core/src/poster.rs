/// Poster-cache retention rule, shared by the output controller and the tests.
///
/// The controller keeps composed per-display poster images in a bounded cache.
/// Removing the wrong entry either deletes a file a live target still needs or
/// forgets a file Windows is still showing.
pub fn removable_poster_index(keys: &[String], referenced: &[String]) -> Option<usize> {
    keys.iter()
        .position(|key| !referenced.iter().any(|live| live == key))
}

/// Stable identity for a composed per-display poster. The composed PNG is a
/// pure function of the source poster revision, geometry and fit, so the same
/// inputs reuse one file instead of a fresh GUID per launch.
pub fn composed_poster_id(
    source: &str,
    bytes: u64,
    modified: u64,
    width: i32,
    height: i32,
    fit: &str,
) -> String {
    composed_poster_id_rotated(source, bytes, modified, width, height, fit, 0)
}

pub fn composed_poster_id_rotated(
    source: &str,
    bytes: u64,
    modified: u64,
    width: i32,
    height: i32,
    fit: &str,
    rotation: u16,
) -> String {
    if source.is_empty()
        || bytes == 0
        || width <= 0
        || height <= 0
        || !matches!(fit, "fill" | "fit" | "stretch" | "center")
    {
        return String::new();
    }
    let mut hash: u64 = 1_469_598_103_934_665_603;
    let mut mix = |data: &[u8]| {
        for byte in data {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(1_099_511_628_211);
        }
    };
    mix(source.as_bytes());
    for field in [bytes, modified, width as u32 as u64, height as u32 as u64] {
        mix(&field.to_le_bytes());
    }
    mix(fit.as_bytes());
    let norm_rot = match rotation % 360 {
        90 | 180 | 270 => rotation % 360,
        _ => 0,
    };
    if norm_rot != 0 {
        mix(&norm_rot.to_le_bytes());
    }
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(16);
    let mut value = hash;
    for _ in 0..16 {
        result.push(DIGITS[(value & 15) as usize] as char);
        value >>= 4;
    }
    result.chars().rev().collect()
}
