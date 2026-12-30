use crate::ffi::lw_macos_flock_nb;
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
        let rc = unsafe { lw_macos_flock_nb(file.as_raw_fd()) };
        if rc == 1 {
            return Ok(None);
        }
        if rc < 0 {
            return Err(Error::new("Failed to acquire runtime instance flock"));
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

    pub fn try_accept(&self) -> Option<(UnixStream, Result<Command>)> {
        match self.listener.accept() {
            Ok((stream, _addr)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let parsed = read_command_from_stream(&stream);
                Some((stream, parsed))
            }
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
        .map_err(|e| Error::new(format!("Connect runtime IPC: {e}")))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut payload = command.json().dump();
    payload.push('\n');
    if payload.len() > MESSAGE_LIMIT {
        return Err(Error::new("Command exceeds IPC size limit"));
    }
    stream
        .write_all(payload.as_bytes())
        .map_err(|e| Error::new(format!("Write IPC command: {e}")))?;
    stream
        .flush()
        .map_err(|e| Error::new(format!("Flush IPC command: {e}")))?;

    let mut reader = BufReader::new(stream);
    let mut reply = String::new();
    let mut total = 0usize;
    loop {
        let chunk = reader
            .fill_buf()
            .map_err(|e| Error::new(format!("Read IPC reply: {e}")))?;
        if chunk.is_empty() {
            break;
        }
        if let Some(nl) = chunk.iter().position(|&b| b == b'\n') {
            total += nl;
            if total > MESSAGE_LIMIT {
                return Err(Error::new("IPC reply exceeds message limit"));
            }
            reply.push_str(&String::from_utf8_lossy(&chunk[..nl]));
            reader.consume(nl + 1);
            break;
        }
        total += chunk.len();
        if total > MESSAGE_LIMIT {
            return Err(Error::new("IPC reply exceeds message limit"));
        }
        reply.push_str(&String::from_utf8_lossy(chunk));
        let len = chunk.len();
        reader.consume(len);
    }
    if reply.trim().is_empty() {
        return Err(Error::new("Empty IPC reply"));
    }
    Ok(Json::parse(&reply)?)
}

pub fn send_command(command: &Command) -> Result<Json> {
    send_command_at(&paths::socket_path()?, command)
}
