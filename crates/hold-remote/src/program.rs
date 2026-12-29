//! The program of a `ProxyCommand` (spec `2026-12-29-hold-proxycommand-design.md`): what it reads
//! and writes is the connection to the server. Started as `ssh` does, but without a shell nor a
//! window, and given no secret. What it says on its error output is dropped: it may name a
//! proxy's password.
//!
//! It is killed with the [`Running`] kept beside the session, not with its stream: russh's task
//! holds the stream, and one begun with a server that went silent never ends by itself. If Hold
//! itself is killed, the program's input ends, on which such programs end. A program that it
//! started itself is not killed with it.

use std::io;
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

use hold_core::remote::{ProxyCommand, Refusal};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

/// Whether anything came from a program, known once its stream was handed over.
#[derive(Clone)]
pub(crate) struct Heard {
    program: String,
    anything: Arc<AtomicBool>,
}

impl Heard {
    /// Its file name (`connect.exe`).
    pub(crate) fn program(&self) -> &str {
        &self.program
    }

    /// Whether a byte came.
    pub(crate) fn anything(&self) -> bool {
        self.anything.load(Ordering::Acquire)
    }
}

/// What a program reads and writes, as a stream.
pub(crate) struct Program {
    input: ChildStdin,
    output: ChildStdout,
    anything: Arc<AtomicBool>,
}

/// A program at work, killed when dropped: its streams end with it.
pub(crate) struct Running {
    _child: Child,
}

/// Starts `command`, inside the runtime.
///
/// # Errors
///
/// [`Refusal::ProxyCommandMissing`], or [`Refusal::ProxyCommandEnded`] when it is there and does
/// not start.
pub(crate) fn start(command: &ProxyCommand) -> Result<(Program, Heard, Running), Refusal> {
    let program = command.name().to_string();
    let mut starting = Command::new(&command.program);
    starting
        .args(&command.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    // CREATE_NO_WINDOW: a console program, never a console shown
    #[cfg(windows)]
    starting.creation_flags(0x0800_0000);
    let mut child = match starting.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(Refusal::ProxyCommandMissing { program });
        }
        Err(_) => return Err(Refusal::ProxyCommandEnded { program }),
    };
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(Refusal::ProxyCommandEnded { program });
    };
    let anything = Arc::new(AtomicBool::new(false));
    let heard = Heard {
        program,
        anything: anything.clone(),
    };
    let stream = Program {
        input,
        output,
        anything,
    };
    Ok((stream, heard, Running { _child: child }))
}

impl AsyncRead for Program {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let read = Pin::new(&mut self.output).poll_read(cx, buf);
        if buf.filled().len() > before {
            self.anything.store(true, Ordering::Release);
        }
        read
    }
}

impl AsyncWrite for Program {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.input).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.input).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.input).poll_shutdown(cx)
    }
}
