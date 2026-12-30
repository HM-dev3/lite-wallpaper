//! Single local named-pipe channel. The runtime owns one instance; clients
//! send one bounded JSON command and receive one bounded JSON reply.

use crate::error::{error_win32, hr, require, win32_error};
use crate::handles::{Event, OwnedHandle};
use crate::strings::to_wide;
use litewall_core::config::{Command, MESSAGE_LIMIT};
use litewall_core::{Error, Json, Result};
use std::time::{Duration, Instant};
use windows::core::PWSTR;
use windows::Win32::Foundation::LocalFree;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE,
    FILE_FLAG_OVERLAPPED, FILE_SHARE_MODE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, SECURITY_ANONYMOUS,
    SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    SetNamedPipeHandleState, WaitNamedPipeW, NAMED_PIPE_MODE, PIPE_READMODE_MESSAGE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcessToken};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

#[derive(Debug, Clone)]
pub struct Identity {
    pub mutex: Vec<u16>,
    pub pipe: Vec<u16>,
    pub sddl: Vec<u16>,
}

pub fn task_user_sid() -> Result<String> {
    sid_string()
}

fn sid_string() -> Result<String> {
    let mut token = HANDLE::default();
    hr(
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) },
        "user token",
    )?;
    let token = OwnedHandle::new(token).ok_or_else(|| Error::new("user token"))?;
    let mut bytes = 0u32;
    let _ = unsafe { GetTokenInformation(token.get(), TokenUser, None, 0, &mut bytes) };
    require(bytes != 0 && bytes < 4096, "SID size")?;
    let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
    hr(
        unsafe {
            GetTokenInformation(
                token.get(),
                TokenUser,
                Some(buffer.as_mut_ptr() as *mut core::ffi::c_void),
                bytes,
                &mut bytes,
            )
        },
        "user SID",
    )?;
    let token_user = unsafe { &*(buffer.as_ptr() as *const TOKEN_USER) };
    let mut raw = PWSTR::null();
    hr(
        unsafe { ConvertSidToStringSidW(token_user.User.Sid, &mut raw) },
        "SID text",
    )?;
    if raw.0.is_null() {
        return Err(Error::new("SID text"));
    }
    let mut length = 0usize;
    while unsafe { *raw.0.add(length) } != 0 {
        length += 1;
    }
    let value = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(raw.0, length) });
    unsafe {
        LocalFree(Some(windows::Win32::Foundation::HLOCAL(raw.0 as *mut _)));
    }
    Ok(value)
}

pub fn local_identity() -> Result<Identity> {
    let sid = sid_string()?;
    let mut session = 0u32;
    hr(
        unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) },
        "session",
    )?;
    let suffix = format!("{sid}-{session}");
    Ok(Identity {
        mutex: to_wide(&format!("Local\\QuietWall-{suffix}")),
        pipe: to_wide(&format!("\\\\.\\pipe\\QuietWall-{suffix}")),
        sddl: to_wide(&format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)")),
    })
}

fn reset_overlapped(overlapped: &mut OVERLAPPED, event: HANDLE) {
    *overlapped = OVERLAPPED {
        hEvent: event,
        ..Default::default()
    };
}
fn finish_overlapped(
    pipe: HANDLE,
    event: HANDLE,
    overlapped: &mut OVERLAPPED,
    action: &str,
    timeout_ms: u32,
) -> Result<u32> {
    if unsafe { windows::Win32::System::Threading::WaitForSingleObject(event, timeout_ms) }
        != WAIT_OBJECT_0
    {
        unsafe {
            let _ = CancelIoEx(pipe, Some(overlapped));
        }
        let mut bytes = 0u32;
        unsafe {
            let _ = GetOverlappedResult(pipe, overlapped, &mut bytes, true);
        }
        return Err(Error::new("IPC operation timeout"));
    }
    let mut bytes = 0u32;
    hr(
        unsafe { GetOverlappedResult(pipe, overlapped, &mut bytes, true) },
        action,
    )?;
    Ok(bytes)
}

fn finish_io(
    pipe: HANDLE,
    event: HANDLE,
    overlapped: &mut OVERLAPPED,
    issued: windows::core::Result<()>,
    action: &str,
    timeout_ms: u32,
) -> Result<u32> {
    match issued {
        Ok(()) => {
            let mut bytes = 0u32;
            hr(
                unsafe { GetOverlappedResult(pipe, overlapped, &mut bytes, true) },
                action,
            )?;
            Ok(bytes)
        }
        Err(error) if error_win32(&error) == 997 => {
            finish_overlapped(pipe, event, overlapped, action, timeout_ms)
        }
        Err(error) => Err(win32_error("IPC I/O", error_win32(&error))),
    }
}

pub fn send_command_timeout(
    identity: &Identity,
    command: &Command,
    timeout: Duration,
) -> Result<Json> {
    let payload = command.json().dump();
    require(payload.len() <= MESSAGE_LIMIT, "IPC size")?;
    let timeout_ms = timeout.as_millis().clamp(50, u32::MAX as u128) as u32;
    let availability_end = Instant::now() + timeout;
    let pipe = loop {
        if unsafe {
            WaitNamedPipeW(
                windows::core::PCWSTR(identity.pipe.as_ptr()),
                timeout_ms.min(100),
            )
        }
        .as_bool()
        {
            let opened = unsafe {
                CreateFileW(
                    windows::core::PCWSTR(identity.pipe.as_ptr()),
                    0x8000_0000 | 0x4000_0000,
                    FILE_SHARE_MODE(0),
                    None,
                    OPEN_EXISTING,
                    FILE_FLAGS_AND_ATTRIBUTES(
                        FILE_FLAG_OVERLAPPED.0 | SECURITY_SQOS_PRESENT.0 | SECURITY_ANONYMOUS.0,
                    ),
                    None,
                )
            };
            match opened {
                Ok(handle) => {
                    if let Some(pipe) = OwnedHandle::new(handle) {
                        break pipe;
                    }
                }
                Err(error) => {
                    let code = error_win32(&error);
                    require(
                        code == 231 && Instant::now() < availability_end,
                        "IPC client",
                    )?;
                    std::thread::sleep(Duration::from_millis(15));
                    continue;
                }
            }
        }
        let code = crate::error::last_error();
        let transient = matches!(code, 2 | 121 | 231);
        require(
            transient && Instant::now() < availability_end,
            "IPC availability",
        )?;
        // Only the bounded startup/client path retries while the owner's pipe
        // is being created. There is no runtime IPC polling thread.
        if code == 2 || code == 231 {
            std::thread::sleep(Duration::from_millis(15));
        }
    };
    let mode = PIPE_READMODE_MESSAGE;
    hr(
        unsafe { SetNamedPipeHandleState(pipe.get(), Some(&mode), None, None) },
        "IPC message mode",
    )?;
    let event = Event::new(true, false)?;
    let mut overlapped = OVERLAPPED {
        hEvent: event.get(),
        ..Default::default()
    };
    let write = unsafe {
        WriteFile(
            pipe.get(),
            Some(payload.as_bytes()),
            None,
            Some(&mut overlapped),
        )
    };
    finish_io(
        pipe.get(),
        event.get(),
        &mut overlapped,
        write,
        "IPC completion",
        timeout_ms,
    )?;
    event.reset();
    reset_overlapped(&mut overlapped, event.get());
    let mut response = vec![0u8; MESSAGE_LIMIT];
    let read = unsafe { ReadFile(pipe.get(), Some(&mut response), None, Some(&mut overlapped)) };
    let size = finish_io(
        pipe.get(),
        event.get(),
        &mut overlapped,
        read,
        "IPC completion",
        timeout_ms,
    )?;
    let text = String::from_utf8_lossy(&response[..size as usize]).to_string();
    Json::parse(&text).map_err(|_| Error::new("invalid IPC reply"))
}

pub fn send_command(identity: &Identity, command: &Command) -> Result<Json> {
    send_command_timeout(identity, command, Duration::from_secs(5))
}

fn absent_status() -> Json {
    let mut value = Json::object();
    value.set("state", "not-running");
    if let Ok(directory) = crate::paths::data_directory() {
        let file = directory.join("static-restore.json");
        if file.is_file() {
            match crate::fileio::read_json(&file, MESSAGE_LIMIT) {
                Ok(rows) => {
                    if let Some(array) = rows.as_array() {
                        if !array.is_empty() {
                            let mut restore = Json::object();
                            restore.set("pending", array.len() as f64);
                            value.set("static_restore", restore);
                        }
                    }
                }
                Err(_) => {
                    let mut restore = Json::object();
                    restore.set("pending", 1).set("corrupt", true);
                    value.set("static_restore", restore);
                }
            }
        }
    }
    value
}

pub fn pipe_present(identity: &Identity) -> bool {
    unsafe { WaitNamedPipeW(windows::core::PCWSTR(identity.pipe.as_ptr()), 1) }.as_bool()
        || crate::error::last_error() != 2
}

pub fn status_timeout(identity: &Identity, timeout: Duration) -> Result<Json> {
    let available =
        unsafe { WaitNamedPipeW(windows::core::PCWSTR(identity.pipe.as_ptr()), 1) }.as_bool();
    if !available && crate::error::last_error() == 2 {
        return Ok(absent_status());
    }
    match send_command_timeout(identity, &Command::default(), timeout) {
        Ok(value) => Ok(value),
        Err(error) => {
            let available =
                unsafe { WaitNamedPipeW(windows::core::PCWSTR(identity.pipe.as_ptr()), 1) }
                    .as_bool();
            if !available && crate::error::last_error() == 2 {
                Ok(absent_status())
            } else {
                Err(error)
            }
        }
    }
}

pub fn status(identity: &Identity) -> Result<Json> {
    status_timeout(identity, Duration::from_secs(5))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Connect,
    Read,
    Write,
    Drain,
}

pub struct PipeServer {
    pipe: OwnedHandle,
    event: Event,
    overlapped: Box<OVERLAPPED>,
    step: Step,
    pending: bool,
    input: Vec<u8>,
    output: Vec<u8>,
    deadline: Option<Instant>,
}

impl PipeServer {
    pub fn new(identity: &Identity) -> Result<Self> {
        let event = Event::new(true, false)?;
        let mut descriptor = windows::Win32::Security::PSECURITY_DESCRIPTOR::default();
        hr(
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    windows::core::PCWSTR(identity.sddl.as_ptr()),
                    1,
                    &mut descriptor,
                    None,
                )
            },
            "IPC ACL",
        )?;
        let security = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let handle = unsafe {
            CreateNamedPipeW(
                windows::core::PCWSTR(identity.pipe.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(
                    PIPE_ACCESS_DUPLEX.0 | FILE_FLAG_OVERLAPPED.0 | FILE_FLAG_FIRST_PIPE_INSTANCE.0,
                ),
                NAMED_PIPE_MODE(
                    PIPE_TYPE_MESSAGE.0
                        | PIPE_READMODE_MESSAGE.0
                        | PIPE_WAIT.0
                        | PIPE_REJECT_REMOTE_CLIENTS.0,
                ),
                1,
                MESSAGE_LIMIT as u32,
                MESSAGE_LIMIT as u32,
                5000,
                Some(&security),
            )
        };
        let create_err = crate::error::last_error();
        unsafe {
            LocalFree(Some(windows::Win32::Foundation::HLOCAL(descriptor.0)));
        }
        let pipe = OwnedHandle::new(handle)
            .ok_or_else(|| win32_error("single local pipe", create_err))?;
        let mut overlapped = Box::new(OVERLAPPED {
            hEvent: event.get(),
            ..Default::default()
        });
        let _ = &mut overlapped;
        let mut server = Self {
            pipe,
            event,
            overlapped,
            step: Step::Connect,
            pending: false,
            input: vec![0u8; MESSAGE_LIMIT],
            output: Vec::new(),
            deadline: None,
        };
        server.connect();
        Ok(server)
    }

    pub fn event(&self) -> HANDLE {
        self.event.get()
    }

    pub fn writing(&self) -> bool {
        self.step == Step::Write || self.step == Step::Drain
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    fn connect(&mut self) {
        self.deadline = None;
        self.event.reset();
        reset_overlapped(&mut self.overlapped, self.event.get());
        self.step = Step::Connect;
        self.pending = false;
        match unsafe { ConnectNamedPipe(self.pipe.get(), Some(&mut *self.overlapped)) } {
            Ok(()) => self.event.set(),
            Err(error) => {
                let code = error_win32(&error);
                if code == 997 {
                    self.pending = true;
                } else if code == 535 {
                    self.event.set();
                } else {
                    let _ = unsafe { DisconnectNamedPipe(self.pipe.get()) };
                    reset_overlapped(&mut self.overlapped, self.event.get());
                    if matches!(
                        unsafe { ConnectNamedPipe(self.pipe.get(), Some(&mut *self.overlapped)) },
                        Err(e) if error_win32(&e) == 997
                    ) {
                        self.pending = true;
                    } else {
                        self.event.set();
                    }
                }
            }
        }
    }

    fn read(&mut self, drain: bool) {
        self.deadline = Some(Instant::now() + Duration::from_secs(5));
        self.event.reset();
        reset_overlapped(&mut self.overlapped, self.event.get());
        self.step = if drain { Step::Drain } else { Step::Read };
        self.pending = true;
        match unsafe {
            ReadFile(
                self.pipe.get(),
                Some(&mut self.input),
                None,
                Some(&mut *self.overlapped),
            )
        } {
            Ok(()) => self.event.set(),
            Err(error) => {
                if error_win32(&error) != 997 {
                    unsafe {
                        let _ = CancelIoEx(self.pipe.get(), Some(&*self.overlapped));
                    }
                    self.pending = false;
                    let _ = unsafe { DisconnectNamedPipe(self.pipe.get()) };
                    self.connect();
                }
            }
        }
    }

    pub fn service(&mut self) -> Option<String> {
        let mut bytes = 0u32;
        let mut success = true;
        if self.pending {
            if let Err(error) = unsafe {
                GetOverlappedResult(self.pipe.get(), &*self.overlapped, &mut bytes, false)
            } {
                if error_win32(&error) == 996 {
                    return None;
                }
                success = false;
            }
        }
        self.pending = false;
        if !success {
            let _ = unsafe { DisconnectNamedPipe(self.pipe.get()) };
            self.connect();
            return None;
        }
        if self.step == Step::Connect {
            let mut client = 0u32;
            let mut client_session = 0u32;
            let mut own_session = 0u32;
            let same = unsafe { GetNamedPipeClientProcessId(self.pipe.get(), &mut client) }.is_ok()
                && unsafe { ProcessIdToSessionId(client, &mut client_session) }.is_ok()
                && unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut own_session) }.is_ok()
                && client_session == own_session;
            if !same {
                let _ = unsafe { DisconnectNamedPipe(self.pipe.get()) };
                self.connect();
                return None;
            }
            self.read(false);
            return None;
        }
        if self.step == Step::Write {
            // Write completion can mean only that the reply is buffered.
            // Observe client close with overlapped read or the deadline.
            self.read(true);
            return None;
        }
        if self.step == Step::Drain {
            let _ = unsafe { DisconnectNamedPipe(self.pipe.get()) };
            self.connect();
            return None;
        }
        self.event.reset();
        let size = bytes as usize;
        let text = self
            .input
            .get(..size)
            .and_then(|slice| String::from_utf8(slice.to_vec()).ok());
        if text.is_none() {
            let mut reply = Json::object();
            reply
                .set("ok", false)
                .set("error", "invalid or oversized IPC command");
            self.respond(&reply);
        }
        text
    }

    pub fn respond(&mut self, response: &Json) {
        self.deadline = Some(Instant::now() + Duration::from_secs(5));
        let text = response.dump();
        if text.len() > MESSAGE_LIMIT {
            let mut fallback = Json::object();
            fallback
                .set("ok", false)
                .set("error", "response exceeded IPC message limit");
            self.output = fallback.dump().into_bytes();
        } else {
            self.output = text.into_bytes();
        }
        self.event.reset();
        reset_overlapped(&mut self.overlapped, self.event.get());
        self.step = Step::Write;
        self.pending = true;
        match unsafe {
            WriteFile(
                self.pipe.get(),
                Some(&self.output),
                None,
                Some(&mut *self.overlapped),
            )
        } {
            Ok(()) => self.event.set(),
            Err(error) => {
                if error_win32(&error) != 997 {
                    self.pending = false;
                    let _ = unsafe { DisconnectNamedPipe(self.pipe.get()) };
                    self.connect();
                }
            }
        }
    }

    pub fn expire(&mut self) {
        let Some(deadline) = self.deadline else {
            return;
        };
        if Instant::now() < deadline {
            return;
        }
        if self.pending {
            unsafe {
                let _ = CancelIoEx(self.pipe.get(), Some(&*self.overlapped));
            }
            let mut bytes = 0u32;
            unsafe {
                let _ = GetOverlappedResult(self.pipe.get(), &*self.overlapped, &mut bytes, true);
            }
            self.pending = false;
        }
        let _ = unsafe { DisconnectNamedPipe(self.pipe.get()) };
        self.connect();
    }
}

impl Drop for PipeServer {
    fn drop(&mut self) {
        if self.pipe.is_valid() {
            unsafe {
                let _ = CancelIoEx(self.pipe.get(), Some(&*self.overlapped));
            }
            if self.pending {
                let mut bytes = 0u32;
                unsafe {
                    let _ =
                        GetOverlappedResult(self.pipe.get(), &*self.overlapped, &mut bytes, true);
                }
            }
            let _ = unsafe { DisconnectNamedPipe(self.pipe.get()) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_command_timeout_fails_promptly_when_pipe_absent() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let identity = Identity {
            mutex: to_wide(&format!("Local\\QuietWall-test-{nanos}")),
            pipe: to_wide(&format!(
                "\\\\.\\pipe\\QuietWall-timeout-test-{}-{nanos}",
                std::process::id()
            )),
            sddl: Vec::new(),
        };
        let started = Instant::now();
        let result = send_command_timeout(
            &identity,
            &Command::default(),
            Duration::from_millis(150),
        );
        assert!(result.is_err());
        assert!(
            started.elapsed() < Duration::from_millis(600),
            "expected prompt timeout, took {:?}",
            started.elapsed()
        );
    }
}
