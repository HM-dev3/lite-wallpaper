use crate::error::hr;
use litewall_core::Result;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

/// Owns a Win32 kernel handle. Event and process handles are process-wide and
/// safe to use from multiple threads; this wrapper only owns the close right.
#[derive(Debug)]
pub struct OwnedHandle(HANDLE);

unsafe impl Send for OwnedHandle {}
unsafe impl Sync for OwnedHandle {}

impl OwnedHandle {
    pub fn new(handle: HANDLE) -> Option<Self> {
        let raw = handle.0 as isize;
        if handle.0.is_null() || raw == -1 {
            None
        } else {
            Some(Self(handle))
        }
    }

    pub fn get(&self) -> HANDLE {
        self.0
    }

    pub fn is_valid(&self) -> bool {
        let raw = self.0 .0 as isize;
        !self.0 .0.is_null() && raw != -1
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if self.is_valid() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

#[derive(Debug)]
pub struct Event(OwnedHandle);

impl Event {
    pub fn new(manual_reset: bool, initial: bool) -> Result<Self> {
        let handle = hr(
            unsafe { CreateEventW(None, manual_reset, initial, None) },
            "event",
        )?;
        Ok(Self(
            OwnedHandle::new(handle).expect("CreateEventW returned an invalid handle"),
        ))
    }

    pub fn get(&self) -> HANDLE {
        self.0.get()
    }

    pub fn set(&self) {
        unsafe {
            let _ = SetEvent(self.0.get());
        }
    }

    pub fn wait(&self, milliseconds: u32) -> windows::Win32::Foundation::WAIT_EVENT {
        unsafe { WaitForSingleObject(self.0.get(), milliseconds) }
    }

    pub fn reset(&self) {
        unsafe {
            let _ = windows::Win32::System::Threading::ResetEvent(self.0.get());
        }
    }
}
