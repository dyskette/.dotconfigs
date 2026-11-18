//! The session's editor: the nvim that listens on the session's address
//! (`nvim/lua/config/session_editor.lua`), reached over msgpack-RPC.

use std::fmt;
use std::io::{self, Read, Write};

use crate::msgpack::{self, DecodeError, Value};

/// The editor's handler for opening files; it takes the caller's folder and
/// the arguments.
const OPEN: &str = "return require('config.session_editor').open(...)";

/// msgpack-RPC message types.
const REQUEST: i64 = 0;
const RESPONSE: i64 = 1;
/// One request per connection, so one id is enough.
const MSGID: i64 = 1;

/// What can go wrong talking to the editor.
#[derive(Debug)]
pub enum Error {
    /// Nothing listens on the session's address.
    NotRunning { session: String, source: io::Error },
    /// The connection failed after it was made.
    Io(io::Error),
    /// The editor answered with something that is not a reply to us.
    Protocol(String),
    /// The editor ran the call and it failed; its own message.
    Remote(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotRunning { session, source } => {
                write!(f, "no editor for session {session}: {source}")
            }
            Error::Io(e) => write!(f, "lost the editor: {e}"),
            Error::Protocol(what) => write!(f, "unexpected answer from the editor: {what}"),
            Error::Remote(message) => f.write_str(message),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

/// Where session `session`'s editor listens. Same rule as
/// `session_editor.address`: keep the two in step.
pub fn address(session: &str) -> String {
    let name = format!("nvim-zellij-{}", session.replace(['\\', '/'], "_"));
    if cfg!(windows) {
        format!(r"\\.\pipe\{name}")
    } else {
        let base = std::env::var("XDG_RUNTIME_DIR")
            .or_else(|_| std::env::var("TMPDIR"))
            .unwrap_or_else(|_| "/tmp".into());
        format!("{base}/{name}.sock")
    }
}

/// Both directions of a connection, over one handle.
trait Channel: Read + Write {}
impl<T: Read + Write> Channel for T {}

/// A connection to a session's editor.
pub struct Editor {
    channel: Box<dyn Channel>,
}

impl Editor {
    /// Connects to session `session`'s editor.
    pub fn connect(session: &str) -> Result<Self, Error> {
        let channel = open_channel(&address(session)).map_err(|source| Error::NotRunning {
            session: session.to_owned(),
            source,
        })?;
        Ok(Editor { channel })
    }

    /// Opens `args` (files, or one FILE:LINE[:COL]) as a caller in `cwd`
    /// meant them, and brings the editor's tab forward.
    pub fn open(&mut self, cwd: String, args: Vec<String>) -> Result<(), Error> {
        let params = Value::from(vec![
            Value::from(OPEN),
            Value::from(vec![Value::from(cwd), Value::from(args)]),
        ]);
        self.call("nvim_exec_lua", params).map(drop)
    }

    /// Calls `method` with `params` and waits for its result.
    fn call(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        let request = Value::from(vec![
            Value::Int(REQUEST),
            Value::Int(MSGID),
            Value::from(method),
            params,
        ]);
        let mut bytes = Vec::new();
        msgpack::encode(&request, &mut bytes);
        self.channel.write_all(&bytes)?;
        parse_response(self.read_message()?)
    }

    /// Reads until one whole message is in. Never reads past it: the editor
    /// keeps the connection open, so a read after the reply would wait for
    /// good.
    fn read_message(&mut self) -> Result<Value, Error> {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = self.channel.read(&mut chunk)?;
            if n == 0 {
                return Err(Error::Protocol(
                    "the connection closed before the reply".into(),
                ));
            }
            buffer.extend_from_slice(&chunk[..n]);
            match msgpack::decode(&buffer) {
                Ok((value, _)) => return Ok(value),
                Err(DecodeError::Incomplete) => continue,
                Err(e) => return Err(Error::Protocol(e.to_string())),
            }
        }
    }
}

/// The result of `[1, msgid, error, result]`, or the error it carries
/// (nvim's `[type, message]`).
fn parse_response(message: Value) -> Result<Value, Error> {
    let Value::Array(fields) = message else {
        return Err(Error::Protocol(format!("{message:?}")));
    };
    match <[Value; 4]>::try_from(fields) {
        Ok([Value::Int(RESPONSE), Value::Int(MSGID), Value::Nil, result]) => Ok(result),
        Ok([Value::Int(RESPONSE), Value::Int(MSGID), error, _]) => {
            Err(Error::Remote(remote_message(error)))
        }
        Ok(other) => Err(Error::Protocol(format!("{other:?}"))),
        Err(fields) => Err(Error::Protocol(format!("{fields:?}"))),
    }
}

fn remote_message(error: Value) -> String {
    match error {
        Value::Array(fields) => match fields.as_slice() {
            [_, Value::Str(message)] => message.clone(),
            _ => format!("{fields:?}"),
        },
        other => format!("{other:?}"),
    }
}

#[cfg(windows)]
fn open_channel(address: &str) -> io::Result<Box<dyn Channel>> {
    use std::fs::OpenOptions;
    use std::thread::sleep;
    use std::time::Duration;

    /// Every instance of the pipe is taken for a moment: nvim opens the next
    /// one as it accepts a connection.
    const ERROR_PIPE_BUSY: i32 = 231;
    const RETRIES: u32 = 50;
    const RETRY_DELAY: Duration = Duration::from_millis(10);

    let mut retries = 0;
    loop {
        match OpenOptions::new().read(true).write(true).open(address) {
            Ok(pipe) => return Ok(Box::new(pipe)),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && retries < RETRIES => {
                retries += 1;
                sleep(RETRY_DELAY);
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(unix)]
fn open_channel(address: &str) -> io::Result<Box<dyn Channel>> {
    Ok(Box::new(std::os::unix::net::UnixStream::connect(address)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(error: Value, result: Value) -> Value {
        Value::from(vec![Value::Int(RESPONSE), Value::Int(MSGID), error, result])
    }

    #[test]
    fn address_replaces_only_path_separators() {
        let address = address(r"a/b\c d:e");
        assert!(address.contains(r"nvim-zellij-a_b_c d:e"), "{address}");
    }

    #[test]
    fn a_response_without_error_gives_its_result() {
        assert_eq!(
            parse_response(response(Value::Nil, Value::Int(7))).unwrap(),
            Value::Int(7)
        );
    }

    #[test]
    fn a_response_with_error_gives_nvims_message() {
        let error = Value::from(vec![Value::Int(1), Value::from("Lua: boom")]);
        match parse_response(response(error, Value::Nil)) {
            Err(Error::Remote(message)) => assert_eq!(message, "Lua: boom"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn anything_else_is_a_protocol_error() {
        let wrong_id = Value::from(vec![
            Value::Int(RESPONSE),
            Value::Int(2),
            Value::Nil,
            Value::Nil,
        ]);
        for message in [Value::Nil, Value::from(vec![1i64, 1]), wrong_id] {
            assert!(matches!(parse_response(message), Err(Error::Protocol(_))));
        }
    }
}
