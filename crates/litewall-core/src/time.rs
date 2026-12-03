/// Convert a Windows FILETIME (100 ns since 1601) to Unix milliseconds, keeping
/// the conversion in one place for metadata and recent-item timestamps.
pub fn filetime_to_unix_ms(filetime: u64) -> u64 {
    const WINDOWS_TO_UNIX_EPOCH_100NS: u64 = 116_444_736_000_000_000;
    if filetime <= WINDOWS_TO_UNIX_EPOCH_100NS {
        0
    } else {
        (filetime - WINDOWS_TO_UNIX_EPOCH_100NS) / 10_000
    }
}

/// Convert Unix milliseconds to a FILETIME value.
pub fn unix_ms_to_filetime(ms: u64) -> u64 {
    ms.saturating_mul(10_000) + 116_444_736_000_000_000
}

/// Windows FILETIME clock value for the current system time.
pub fn now_filetime() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    now.as_nanos() as u64 / 100 + 116_444_736_000_000_000
}
