use litewall_core::{Error, Result};

pub fn hr<T>(result: windows::core::Result<T>, action: &str) -> Result<T> {
    result.map_err(|error| Error::new(format!("{action} HRESULT={}", error.code().0 as u32)))
}

pub fn check_hr(status: i32, action: &str) -> Result<()> {
    if status < 0 {
        Err(Error::new(format!("{action} HRESULT={}", status as u32)))
    } else {
        Ok(())
    }
}

pub fn last_error() -> u32 {
    unsafe { windows::Win32::Foundation::GetLastError().0 }
}

pub fn win32_error(action: &str, code: u32) -> Error {
    Error::new(format!("{action} Win32={code}"))
}

pub fn require(value: bool, action: &str) -> Result<()> {
    if value {
        Ok(())
    } else {
        Err(win32_error(action, last_error()))
    }
}

/// Extract the Win32 code carried by a `windows` API error when available.
pub fn error_win32(error: &windows::core::Error) -> u32 {
    let last = last_error();
    if last != 0 {
        return last;
    }
    (error.code().0 as u32) & 0xFFFF
}
