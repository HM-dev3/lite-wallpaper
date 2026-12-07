//! Local Unix domain socket IPC and single-instance advisory flock lock.

use crate::{fileio, paths};
use litewall_core::config::{Command, MESSAGE_LIMIT};
use litewall_core::ipc::bounded_reply;
use litewall_core::{Error, Json, Result};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct InstanceLock {
    _file: File,
    path: PathBuf,
}

impl InstanceLock {
    pub fn try_acquire_at(path: &Path) -> Result<Option<Self>> {
        if let Some(parent) = path.parent() {
            fileio::ensure_private_dir(parent)?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(path)
            .map_err(|e| Error::new(format!("Lock file {}: {e}", path.display())))?;
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::WouldBlock {
                return Ok(None);
            }
            return Err(Error::new(format!("Acquire instance lock: {err}")));
        }
        Ok(Some(Self {
            _file: file,
            path: path.to_path_buf(),
        }))
    }

    pub fn try_acquire() -> Result<Option<Self>> {
        Self::try_acquire_at(&paths::runtime_lock_path()?)
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub struct UnixIpcServer {
    listener: UnixListener,
    path: PathBuf,
}

impl UnixIpcServer {
    pub fn bind() -> Result<Self> {
        Self::bind_at(&paths::socket_path()?)
    }

    pub fn bind_at(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fileio::ensure_private_dir(parent)?;
        }
        if path.exists() {
            // Only remove stale socket if nothing accepts connections on it.
            if UnixStream::connect(path).is_ok() {
                return Err(Error::new("Runtime IPC socket is already active"));
            }
            let _ = fs::remove_file(path);
        }
        let listener = UnixListener::bind(path)
            .map_err(|e| Error::new(format!("Bind IPC socket {}: {e}", path.display())))?;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        listener
            .set_nonblocking(true)
            .map_err(|e| Error::new(format!("Configure IPC socket: {e}")))?;
        Ok(Self {
            listener,
            path: path.to_path_buf(),
        })
    }

    pub fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.listener.as_raw_fd()
    }

    /// Accepts one queued request if ready without blocking. Returns `(stream, parsed_command)`
    /// or writes an error reply immediately if parsing fails.
    pub fn try_accept(&self) -> Option<(UnixStream, Result<Command>)> {
        match self.listener.accept() {
            Ok((stream, _addr)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let parsed = read_command_from_stream(&stream);
                Some((stream, parsed))
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => None,
            Err(_) => None,
        }
    }
}

impl Drop for UnixIpcServer {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn read_command_from_stream(stream: &UnixStream) -> Result<Command> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let mut total = 0usize;
    loop {
        let chunk = reader
            .fill_buf()
            .map_err(|e| Error::new(format!("Read IPC command: {e}")))?;
        if chunk.is_empty() {
            break;
        }
        if let Some(nl) = chunk.iter().position(|&b| b == b'\n') {
            total += nl;
            if total > MESSAGE_LIMIT {
                return Err(Error::new("IPC command exceeds message limit"));
            }
            line.push_str(&String::from_utf8_lossy(&chunk[..nl]));
            reader.consume(nl + 1);
            break;
        }
        total += chunk.len();
        if total > MESSAGE_LIMIT {
            return Err(Error::new("IPC command exceeds message limit"));
        }
        line.push_str(&String::from_utf8_lossy(chunk));
        let len = chunk.len();
        reader.consume(len);
    }
    if line.trim().is_empty() {
        return Err(Error::new("Empty IPC request"));
    }
    Command::parse(&line)
}

pub fn respond_on_stream(mut stream: UnixStream, response: Json) {
    let mut payload = bounded_reply(response).dump();
    payload.push('\n');
    let _ = stream.write_all(payload.as_bytes());
    let _ = stream.flush();
}

pub fn socket_present() -> bool {
    let Ok(path) = paths::socket_path() else {
        return false;
    };
    path.exists() && UnixStream::connect(&path).is_ok()
}

pub fn send_command_at(path: &Path, command: &Command) -> Result<Json> {
    let mut stream = UnixStream::connect(path)
        .map_err(|e| Error::new(format!("Connect runtime IPC {}: {e}", path.display())))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut payload = command.json().dump();
    if payload.len() > MESSAGE_LIMIT {
        return Err(Error::new("IPC command exceeds size limit"));
    }
    payload.push('\n');
    stream
        .write_all(payload.as_bytes())
        .map_err(|e| Error::new(format!("Send IPC command: {e}")))?;
    let _ = stream.flush();

    let mut reader = BufReader::new(stream);
    let mut reply = String::new();
    let bytes = reader
        .read_line(&mut reply)
        .map_err(|e| Error::new(format!("Read IPC reply: {e}")))?;
    if bytes == 0 {
        return Err(Error::new("Runtime closed IPC connection"));
    }
    if reply.len() > MESSAGE_LIMIT + 1 {
        return Err(Error::new("IPC reply exceeds message limit"));
    }
    Ok(Json::parse(reply.trim_end_matches(['\r', '\n']))?)
}

pub fn send_command(command: &Command) -> Result<Json> {
    send_command_at(&paths::socket_path()?, command)
}

pub fn query_status() -> Result<Json> {
    let mut cmd = Command::default();
    cmd.verb = "status".into();
    send_command(&cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_socket_ipc_roundtrip_and_instance_lock() {
        let dir = std::env::temp_dir().join(format!("lw-ipc-test-{}", std::process::id()));
        fileio::ensure_private_dir(&dir).unwrap();
        let lock_path = dir.join("runtime.lock");
        let sock_path = dir.join("control.sock");

        let lock1 = InstanceLock::try_acquire_at(&lock_path).unwrap();
        assert!(lock1.is_some());
        let lock2 = InstanceLock::try_acquire_at(&lock_path).unwrap();
        assert!(lock2.is_none());

        let server = UnixIpcServer::bind_at(&sock_path).unwrap();
        let sock_client = sock_path.clone();
        let handle = std::thread::spawn(move || {
            let mut cmd = Command::default();
            cmd.verb = "status".into();
            send_command_at(&sock_client, &cmd).unwrap()
        });

        let mut accepted = None;
        for _ in 0..200 {
            if let Some(pair) = server.try_accept() {
                accepted = Some(pair);
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let (stream, parsed) = accepted.expect("accepted connection");
        let cmd = parsed.unwrap();
        assert_eq!(cmd.verb, "status");
        let mut rep = Json::object();
        rep.set("ok", true).set("state", "video");
        respond_on_stream(stream, rep);

        let client_reply = handle.join().unwrap();
        assert_eq!(client_reply.bool_field("ok"), Some(true));
        assert_eq!(client_reply.str_field("state"), Some("video"));

        drop(server);
        drop(lock1);
        let _ = fs::remove_dir_all(&dir);
    }
}
