//! Opens files in the Zellij session's nvim.
//!
//! ```text
//! zj-edit FILE...
//! zj-edit FILE:LINE[:COL]
//! ```
//!
//! Sends the caller's folder and the arguments to the session's editor in one
//! msgpack-RPC request over its named pipe (Unix socket elsewhere), and waits
//! for the answer so errors are reported. The editor does the rest
//! (`nvim/lua/config/session_editor.lua`).
//!
//! Compiled, and standard library only, because starting a process is what
//! costs on Windows: measured against clients in cmd, Python, PowerShell and
//! bash, this was the only one that adds little beyond starting a program at
//! all (about 15 ms; Python about 53, cmd and bash 100+, PowerShell 500).

mod editor;
mod msgpack;

use std::env;
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use editor::Editor;

/// How long the editor gets to answer. It answers before opening anything,
/// so only an editor already waiting at a prompt (which handles nothing
/// until someone answers it) takes this long, and the caller (lazygit,
/// yazi) must not hang on it.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(3);

/// Sends `args`, as a caller in `cwd` meant them, to session `session`'s
/// editor.
fn open_in_editor(session: &str, cwd: String, args: Vec<String>) -> Result<(), String> {
    let mut editor = Editor::connect(session).map_err(|e| e.to_string())?;
    editor.open(cwd, args).map_err(|e| e.to_string())
}

fn run() -> Result<(), String> {
    let session = env::var("ZELLIJ_SESSION_NAME")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or("not in a Zellij session")?;
    let cwd = env::current_dir().map_err(|e| format!("no current folder: {e}"))?;
    let cwd = cwd.to_string_lossy().into_owned();
    let args = env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();

    // On a thread, so waiting can stop: a read from a Windows pipe has no
    // timeout of its own. A thread still blocked ends with the process.
    let (answer, answered) = mpsc::channel();
    thread::spawn(move || answer.send(open_in_editor(&session, cwd, args)));
    answered.recv_timeout(ANSWER_TIMEOUT).unwrap_or_else(|_| {
        Err(format!(
            "the editor did not answer in {} s: is it waiting at a prompt?",
            ANSWER_TIMEOUT.as_secs()
        ))
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("zj-edit: {message}");
            ExitCode::FAILURE
        }
    }
}
