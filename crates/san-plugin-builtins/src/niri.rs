use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::Duration,
};

use thiserror::Error;

const NIRI_SOCKET_ENV: &str = "NIRI_SOCKET";
const IPC_TIMEOUT: Duration = Duration::from_millis(100);
const MAX_REPLY_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Error)]
pub(crate) enum NiriError {
    #[error("niri IPC socket is not available")]
    Unavailable,
    #[error("niri IPC I/O error: {0}")]
    Io(#[from] io::Error),
}

pub(crate) fn is_available() -> bool {
    socket_path().is_ok()
}

pub(crate) fn send_request(request: &str) -> Result<String, NiriError> {
    let mut stream = connect()?;
    stream.write_all(request.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;

    let mut line = String::new();
    let bytes = BufReader::new(stream)
        .take(MAX_REPLY_BYTES)
        .read_line(&mut line)?;
    if bytes == 0 {
        return Err(NiriError::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "niri IPC closed the connection",
        )));
    }
    Ok(line)
}

fn socket_path() -> Result<PathBuf, NiriError> {
    let path = env::var_os(NIRI_SOCKET_ENV).ok_or(NiriError::Unavailable)?;
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err(NiriError::Unavailable);
    }
    Ok(path)
}

fn connect() -> Result<UnixStream, NiriError> {
    let stream = UnixStream::connect(socket_path()?)?;
    stream.set_read_timeout(Some(IPC_TIMEOUT))?;
    stream.set_write_timeout(Some(IPC_TIMEOUT))?;
    Ok(stream)
}
