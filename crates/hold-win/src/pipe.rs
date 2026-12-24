//! The named pipe Hold's agents reach it through, server and client, kept to the user.
//!
//! The name holds the user's SID, the access list names that SID alone, and Windows refuses the
//! network's clients. The bytes go both ways as a stream, without messages.
//!
//! Every input and output is overlapped and waited for by the call that started it, beside an
//! event that stops it: so a read that waits holds no write, and [`PipeServer::close`] and
//! [`PipeStream::shutdown`] end what is under way.

use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_OPERATION_ABORTED, ERROR_PIPE_BUSY,
    ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED, ERROR_SEM_TIMEOUT, GENERIC_READ, GENERIC_WRITE,
    HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0, WIN32_ERROR,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE,
    OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    WaitNamedPipeW,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows::core::{HSTRING, PCWSTR};

use crate::ops::fastrecycle::{current_sid, sid_string};

/// What a pipe holds each way before a write waits for the reader, and the most one read or
/// write asks for.
const PIPE_BYTES: usize = 64 * 1024;

/// The name of the pipe of the Hold running under `identifier`, for the signed-in user:
/// `\\.\pipe\<identifier>-agents-<SID>`.
///
/// Empty when the user's SID cannot be read: no pipe can have that name, so
/// [`PipeServer::bind`] fails and [`PipeStream::connect`] finds nothing.
pub fn pipe_name(identifier: &str) -> String {
    current_sid().map_or_else(String::new, |sid| {
        format!(r"\\.\pipe\{identifier}-agents-{sid}")
    })
}

/// The server's end of a named pipe: it takes one client after the other, each with its own
/// [`PipeStream`].
pub struct PipeServer {
    name: HSTRING,
    /// The owner and the access list of every instance, in SDDL.
    access: HSTRING,
    /// Set by `close`.
    stop: OwnedHandle,
    /// The instance the next client connects to; `None` once closed. One always waits, so that
    /// clients connect between two `accept` calls and the name is never let go.
    waiting: Mutex<Option<OwnedHandle>>,
}

impl PipeServer {
    /// Opens the pipe `name` ([`pipe_name`]) to the signed-in user alone. Clients can connect
    /// from then on.
    ///
    /// # Errors
    /// `PermissionDenied` when the pipe exists already: another server has it, or a session of
    /// a closed one goes on. Fails too when the user's SID cannot be read.
    pub fn bind(name: &str) -> io::Result<Self> {
        let sid = current_sid().ok_or_else(|| io::Error::other("the user's SID is unknown"))?;
        let name = HSTRING::from(name);
        // the user owns it and has full access; protected (P): nothing is inherited. The owner
        // is named because an elevated process would give Administrators, and an owner may
        // change the access list; and `connect` looks for this owner
        let access = HSTRING::from(format!("O:{sid}D:P(A;;FA;;;{sid})"));
        let first = instance(&name, &access, true)?;
        Ok(PipeServer {
            name,
            access,
            stop: new_event()?,
            waiting: Mutex::new(Some(first)),
        })
    }

    /// Waits for the next client. One that wrote and left before this call is given too: what
    /// it wrote can be read.
    ///
    /// # Errors
    /// `NotConnected` once [`close`](Self::close) is called, and only then: no client comes any
    /// more. Any other kind when Windows refuses what the session or the next one needs: the
    /// client is then turned away, and `accept` may be called again.
    pub fn accept(&self) -> io::Result<PipeStream> {
        let mut waiting = lock(&self.waiting);
        let pipe = handle(waiting.as_ref().ok_or_else(closed)?);
        let (done, stop) = (new_event()?, new_event()?);
        // SAFETY: `pipe` is an overlapped instance, kept open by `waiting`, locked here;
        // `overlapped` keeps the OVERLAPPED alive until the wait for a client has ended, and
        // nothing else is handed to Windows.
        // https://learn.microsoft.com/windows/win32/api/namedpipeapi/nf-namedpipeapi-connectnamedpipe
        let connected = unsafe {
            overlapped(pipe, &done, &self.stop, None, |ov| {
                ConnectNamedPipe(pipe, Some(ov))
            })
        };
        match connected {
            Ok(_) => {}
            // it connected before this call, and may have left since
            Err(e) if is(&e, &[ERROR_PIPE_CONNECTED, ERROR_NO_DATA]) => {}
            Err(e) if is(&e, &[ERROR_OPERATION_ABORTED]) => return Err(closed()),
            Err(e) => return Err(os_error(&e)),
        }
        let next = instance(&self.name, &self.access, false).inspect_err(|_| {
            // this instance goes back to waiting, rather than leave the name to others
            // SAFETY: `pipe` is a server's instance, still open, with nothing under way.
            // https://learn.microsoft.com/windows/win32/api/namedpipeapi/nf-namedpipeapi-disconnectnamedpipe
            let _ = unsafe { DisconnectNamedPipe(pipe) };
        })?;
        let pipe = waiting.replace(next).ok_or_else(closed)?;
        Ok(PipeStream::new(pipe, done, stop))
    }

    /// Ends the `accept` under way and every later one with an error. Nobody can connect once
    /// it returns; a client not accepted yet reads the end. The sessions already accepted go
    /// on. Safe to repeat.
    pub fn close(&self) {
        set(&self.stop);
        // (the `accept` under way lets go of the lock now)
        *lock(&self.waiting) = None;
    }
}

/// One end of a connected pipe. Its clones share it: one may read while another writes. The
/// pipe closes with the last of them, or by [`shutdown`](Self::shutdown); what was written
/// until then stays readable by the other end.
///
/// A write returns once the pipe holds the bytes or the other end read them; one of more than
/// 64 KiB takes several, so clones that write at once must take turns around `write_all`.
pub struct PipeStream {
    shared: Arc<Shared>,
    /// Set by Windows when this clone's input or output has ended.
    done: OwnedHandle,
    /// Until when this clone's reads wait.
    read_until: Option<Instant>,
}

/// What the clones of a stream share.
struct Shared {
    /// `None` once shut. Whoever reads or writes holds it meanwhile, so the handle closes after
    /// the last input or output has ended.
    pipe: Mutex<Option<Arc<OwnedHandle>>>,
    /// Set by `shutdown`.
    stop: OwnedHandle,
}

impl Shared {
    fn pipe(&self) -> Option<Arc<OwnedHandle>> {
        lock(&self.pipe).clone()
    }
}

impl PipeStream {
    fn new(pipe: OwnedHandle, done: OwnedHandle, stop: OwnedHandle) -> Self {
        PipeStream {
            shared: Arc::new(Shared {
                pipe: Mutex::new(Some(Arc::new(pipe))),
                stop,
            }),
            done,
            read_until: None,
        }
    }

    /// Connects to the pipe `name`, which must be the signed-in user's own: this is checked
    /// before anything is read or written. The server may learn who connects, not act in their
    /// name.
    ///
    /// # Errors
    /// `NotFound` at once when no server has that pipe; `TimedOut` when its server took no new
    /// client within `limit`; `PermissionDenied` when the pipe is another account's.
    pub fn connect(name: &str, limit: Duration) -> io::Result<Self> {
        Self::connect_as(name, limit, current_sid().as_deref())
    }

    /// [`connect`](Self::connect) to the pipe of the account whose SID is `user`; `None`, not
    /// known, refuses every pipe.
    fn connect_as(name: &str, limit: Duration, user: Option<&str>) -> io::Result<Self> {
        let name = HSTRING::from(name);
        let start = Instant::now();
        loop {
            // SAFETY: the name is a valid, NUL-terminated HSTRING; no security attributes, no
            // template.
            // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew
            let opened = unsafe {
                CreateFileW(
                    &name,
                    (GENERIC_READ | GENERIC_WRITE).0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    None,
                )
            };
            match opened {
                Ok(pipe) => {
                    // SAFETY: just opened above, and held nowhere else.
                    let pipe = unsafe { owned(pipe) };
                    // another account may have made a pipe of this name while no Hold ran
                    check_owner(&pipe, user)?;
                    return Ok(Self::new(pipe, new_event()?, new_event()?));
                }
                Err(e) if is(&e, &[ERROR_PIPE_BUSY]) => {}
                Err(e) => return Err(os_error(&e)),
            }
            let left = limit.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            // (0 would mean the server's default, and `u32::MAX` for ever)
            let ms = left.as_millis().clamp(1, u128::from(u32::MAX - 1)) as u32;
            // SAFETY: the name is a valid, NUL-terminated HSTRING.
            // https://learn.microsoft.com/windows/win32/api/namedpipeapi/nf-namedpipeapi-waitnamedpipew
            if let Err(e) = unsafe { WaitNamedPipeW(&name, ms) }.ok()
                && !is(&e, &[ERROR_SEM_TIMEOUT])
            {
                return Err(os_error(&e));
            }
        }
    }

    /// Until when the reads of this handle wait, `None` for ever: one that has nothing to give
    /// by then fails with `TimedOut`. Its clones are not concerned.
    pub fn read_until(&mut self, until: Option<Instant>) {
        self.read_until = until;
    }

    /// Another handle on the same end, for another thread.
    ///
    /// # Errors
    /// Fails when Windows has no event left to give.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(PipeStream {
            shared: self.shared.clone(),
            done: new_event()?,
            read_until: None,
        })
    }

    /// Closes this end, for every clone: the reads under way and later ones find the end of the
    /// stream, the writes fail with `BrokenPipe`. The other end still reads what was written,
    /// then the end; nothing waits for it to. Safe to repeat.
    pub fn shutdown(&self) {
        // (closed here, or by the last read or write the event ends)
        let pipe = lock(&self.shared.pipe).take();
        set(&self.shared.stop);
        drop(pipe);
    }
}

impl Read for PipeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let Some(pipe) = self.shared.pipe() else {
            return Ok(0);
        };
        let pipe = handle(&pipe);
        let most = buf.len().min(PIPE_BYTES);
        loop {
            // SAFETY: `pipe` is an overlapped pipe, kept open by the Arc above; `overlapped`
            // returns once the read has ended, so the OVERLAPPED and `buf`, borrowed by this
            // call and touched by nothing else, outlive it.
            // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-readfile
            let read = unsafe {
                overlapped(pipe, &self.done, &self.shared.stop, self.read_until, |ov| {
                    ReadFile(pipe, Some(&mut buf[..most]), None, Some(ov))
                })
            };
            match read {
                // the other end wrote nothing, literally: not the end
                Ok(0) => {}
                Ok(got) => return Ok(got),
                // (cancelled, and not by `shutdown`: it waited long enough)
                Err(e) if is(&e, &[ERROR_OPERATION_ABORTED]) && self.shared.pipe().is_some() => {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                Err(e) if ended(&e) => return Ok(0),
                Err(e) => return Err(os_error(&e)),
            }
        }
    }
}

impl Write for PipeStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // (a write of nothing would wake the reader with nothing)
        if buf.is_empty() {
            return Ok(0);
        }
        let Some(pipe) = self.shared.pipe() else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let pipe = handle(&pipe);
        let most = buf.len().min(PIPE_BYTES);
        // SAFETY: as for the read: the pipe, the OVERLAPPED and `buf` outlive the write, which
        // has ended when `overlapped` returns.
        // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-writefile
        let written = unsafe {
            overlapped(pipe, &self.done, &self.shared.stop, None, |ov| {
                WriteFile(pipe, Some(&buf[..most]), None, Some(ov))
            })
        };
        written.map_err(|e| {
            if ended(&e) {
                io::ErrorKind::BrokenPipe.into()
            } else {
                os_error(&e)
            }
        })
    }

    /// Does nothing: a write that returned is in the pipe already.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A new instance of the pipe `name`, which a client can connect to at once. As the `first`, it
/// is refused when the pipe exists.
fn instance(name: &HSTRING, access: &HSTRING, first: bool) -> io::Result<OwnedHandle> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `access` is a valid, NUL-terminated HSTRING; `descriptor` receives memory freed
    // below.
    // https://learn.microsoft.com/windows/win32/api/sddl/nf-sddl-convertstringsecuritydescriptortosecuritydescriptorw
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            access,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    }
    .map_err(|e| os_error(&e))?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    let mut open = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
    if first {
        open |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    // SAFETY: the name is a valid, NUL-terminated HSTRING; `attributes` and the descriptor it
    // points to outlive the call.
    // https://learn.microsoft.com/windows/win32/api/namedpipeapi/nf-namedpipeapi-createnamedpipew
    let pipe = unsafe {
        CreateNamedPipeW(
            name,
            open,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            PIPE_BYTES as u32,
            PIPE_BYTES as u32,
            0,
            Some(&attributes),
        )
    };
    // (read before anything else changes it)
    let error = io::Error::last_os_error();
    // SAFETY: allocated by the conversion above, freed once, used by nothing any more.
    // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-localfree
    let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    if pipe.is_invalid() {
        return Err(error);
    }
    // SAFETY: just made above, valid, and held nowhere else.
    Ok(unsafe { owned(pipe) })
}

/// Refuses (`PermissionDenied`) a pipe whose owner is not `user`, or cannot be told.
fn check_owner(pipe: &OwnedHandle, user: Option<&str>) -> io::Result<()> {
    let mut owner = PSID::default();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the handle is open; `owner` points into `descriptor`, which Windows allocates and
    // which is freed once, after the owner's text is made.
    // https://learn.microsoft.com/windows/win32/api/aclapi/nf-aclapi-getsecurityinfo
    let owner = unsafe {
        let read = GetSecurityInfo(
            handle(pipe),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut descriptor),
        );
        if read.is_err() {
            None
        } else {
            let text = (!owner.is_invalid()).then(|| sid_string(owner)).flatten();
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
            text
        }
    };
    if owner.is_some() && owner.as_deref() == user {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "the pipe is not the user's own",
    ))
}

/// Starts an input or output on `pipe` and waits for its end, cancelling it when `stop` is set or
/// `until` is past (`ERROR_OPERATION_ABORTED` then, unless it ended first). Gives the bytes moved.
///
/// Whatever happens, nothing is under way any more when it returns: what `start` handed to
/// Windows has to live until then, no longer.
///
/// # Safety
/// `pipe` is open for overlapped input and output, and stays open for the length of the call.
/// `start` starts at most one input or output, on `pipe` and with the OVERLAPPED it is given, and
/// the buffer it hands to Windows is touched by nothing else and outlives the call.
unsafe fn overlapped(
    pipe: HANDLE,
    done: &OwnedHandle,
    stop: &OwnedHandle,
    until: Option<Instant>,
    start: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>,
) -> windows::core::Result<usize> {
    let mut ov = OVERLAPPED {
        hEvent: handle(done),
        ..Default::default()
    };
    // (only used through this pointer from here on: Windows writes there meanwhile)
    let ov = &raw mut ov;
    match start(ov) {
        Err(e) if !is(&e, &[ERROR_IO_PENDING]) => return Err(e),
        _ => {}
    }
    // (a ms more, so that it is past; `INFINITE` is `u32::MAX`)
    let wait = until.map_or(INFINITE, |until| {
        let left = until.saturating_duration_since(Instant::now()).as_millis();
        (left + 1).min(u128::from(INFINITE - 1)) as u32
    });
    // SAFETY: both are live events.
    // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-waitformultipleobjects
    let woke = unsafe { WaitForMultipleObjects(&[handle(done), handle(stop)], false, wait) };
    if woke != WAIT_OBJECT_0 {
        // SAFETY: `ov` names what was started on `pipe`; it may have ended already.
        // https://learn.microsoft.com/windows/win32/fileio/cancelioex-func
        let _ = unsafe { CancelIoEx(pipe, Some(ov)) };
    }
    let mut moved = 0;
    // SAFETY: `ov` names what was started on `pipe`, and its event is live. This waits for the
    // end, a cancelled one included, before `ov` goes away.
    // https://learn.microsoft.com/windows/win32/api/ioapiset/nf-ioapiset-getoverlappedresult
    unsafe { GetOverlappedResult(pipe, ov, &mut moved, true) }?;
    Ok(moved as usize)
}

/// Whether an error means the stream is over: the other end closed, or its process ended, or
/// this one was shut.
fn ended(e: &windows::core::Error) -> bool {
    is(
        e,
        &[
            ERROR_BROKEN_PIPE,
            ERROR_NO_DATA,
            ERROR_PIPE_NOT_CONNECTED,
            ERROR_OPERATION_ABORTED,
        ],
    )
}

fn is(e: &windows::core::Error, any_of: &[WIN32_ERROR]) -> bool {
    any_of.iter().any(|c| e.code() == c.to_hresult())
}

/// `e` with its Win32 code, from which `io::Error` knows its kind.
fn os_error(e: &windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(e.code().0 & 0xFFFF)
}

fn closed() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "the pipe's server is closed")
}

/// A manual-reset event, not set.
fn new_event() -> io::Result<OwnedHandle> {
    // SAFETY: no security attributes, no name.
    // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-createeventw
    let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) };
    // SAFETY: just made above, valid, and held nowhere else.
    event
        .map(|event| unsafe { owned(event) })
        .map_err(|e| os_error(&e))
}

fn set(event: &OwnedHandle) {
    // SAFETY: a live event.
    // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-setevent
    let _ = unsafe { SetEvent(handle(event)) };
}

/// Takes charge of `new`, to close it.
///
/// # Safety
/// `new` is an open handle that nothing else closes.
unsafe fn owned(new: HANDLE) -> OwnedHandle {
    // SAFETY: open, and closed by nobody else (the caller's promise).
    unsafe { OwnedHandle::from_raw_handle(new.0) }
}

fn handle(of: &OwnedHandle) -> HANDLE {
    HANDLE(of.as_raw_handle())
}

/// (a panic elsewhere leaves nothing half done under these locks)
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, ErrorKind};
    use std::sync::{Arc, mpsc};
    use std::thread;

    use windows::Win32::Foundation::ERROR_INVALID_OWNER;
    use windows::Win32::Security::{
        ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, GetAce, GetSecurityDescriptorControl,
        SE_DACL_PROTECTED,
    };

    use super::*;

    /// The longest a test waits for something that must come.
    const LONG: Duration = Duration::from_secs(10);
    /// How long a test looks at something that must not come.
    const SHORT: Duration = Duration::from_millis(150);

    /// A pipe's name of the test `tag` alone.
    fn name(tag: &str) -> String {
        pipe_name(&format!("hold-test-{tag}-{}", std::process::id()))
    }

    /// Runs `work` on a thread; its result comes on the receiver.
    fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(work());
        });
        rx
    }

    /// Runs `work`, which must end within [`LONG`].
    fn soon<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        aside(work).recv_timeout(LONG).expect("ends in time")
    }

    /// A server of the name `tag` gives, with one client: the server's end, then the client's.
    fn pair(tag: &str) -> (PipeServer, PipeStream, PipeStream) {
        let name = name(tag);
        let server = PipeServer::bind(&name).expect("bound");
        let client = PipeStream::connect(&name, LONG).expect("connected");
        let (server, session) = soon(move || {
            let session = server.accept();
            (server, session)
        });
        (server, session.expect("accepted"), client)
    }

    fn read_all(mut stream: PipeStream) -> io::Result<Vec<u8>> {
        soon(move || {
            let mut all = Vec::new();
            stream.read_to_end(&mut all).map(|_| all)
        })
    }

    #[test]
    fn two_clients_talk_at_once() {
        let name = name("two");
        let server = Arc::new(PipeServer::bind(&name).expect("bound"));
        let accepting = server.clone();
        thread::spawn(move || {
            while let Ok(session) = accepting.accept() {
                thread::spawn(move || {
                    let mut write = session.try_clone().expect("cloned");
                    for line in BufReader::new(session).lines() {
                        let line = line.expect("read");
                        writeln!(write, "answer to {line}").expect("written");
                    }
                });
            }
        });
        let mut clients: Vec<_> = (0..2)
            .map(|_| {
                let write = PipeStream::connect(&name, LONG).expect("connected");
                let read = BufReader::new(write.try_clone().expect("cloned"));
                (write, read)
            })
            .collect();
        for turn in 0..20 {
            // both ask before either answer is read
            for (n, (write, _)) in clients.iter_mut().enumerate() {
                writeln!(write, "{n}-{turn}").expect("written");
            }
            for n in [1, 0] {
                let (write, mut read) = clients.remove(n);
                let (line, read) = soon(move || {
                    let mut line = String::new();
                    read.read_line(&mut line).expect("read");
                    (line, read)
                });
                assert_eq!(line, format!("answer to {n}-{turn}\n"));
                clients.insert(n, (write, read));
            }
        }
        server.close();
    }

    #[test]
    fn a_read_waits_while_a_write_goes() {
        let (_server, mut session, mut client) = pair("duplex");
        let mut reading = session.try_clone().expect("cloned");
        let read = aside(move || {
            let mut buf = [0; 16];
            reading.read(&mut buf).map(|n| buf[..n].to_vec())
        });
        assert!(read.recv_timeout(SHORT).is_err(), "nothing to read yet");

        let session = soon(move || session.write_all(b"out").map(|()| session)).expect("written");
        let (mut client, got) = soon(move || {
            let mut got = [0; 3];
            client.read_exact(&mut got).expect("read");
            (client, got)
        });
        assert_eq!(&got, b"out");
        assert!(read.try_recv().is_err(), "the read still waits");

        client.write_all(b"in").expect("written");
        assert_eq!(read.recv_timeout(LONG).expect("ends").expect("read"), b"in");
        drop(session);
    }

    #[test]
    fn more_than_the_pipe_holds_goes_through() {
        let (_server, mut session, client) = pair("large");
        let sent: Vec<u8> = (0..1_000_000u32).map(|n| (n % 251) as u8).collect();
        let expected = sent.clone();
        let written = aside(move || session.write_all(&sent));
        assert!(read_all(client).expect("read") == expected);
        written.recv_timeout(LONG).expect("ends").expect("written");
    }

    #[test]
    fn a_read_gives_up_at_its_time() {
        let (_server, session, mut client) = pair("late");
        let mut waiting = session.try_clone().expect("cloned");
        let start = Instant::now();
        waiting.read_until(Some(start + SHORT));
        let (late, mut waiting) = soon(move || (waiting.read(&mut [0; 16]), waiting));
        assert_eq!(late.expect_err("too late").kind(), ErrorKind::TimedOut);
        // (it waited; Windows may end a wait up to a clock tick early)
        assert!(start.elapsed() >= SHORT / 2);

        // nothing is lost, and what is there already is given though the time is past
        client.write_all(b"at last").expect("written");
        let mut got = [0; 7];
        waiting.read_until(None);
        waiting.read_exact(&mut got[..3]).expect("read");
        waiting.read_until(Some(start));
        waiting.read_exact(&mut got[3..]).expect("read");
        assert_eq!(&got, b"at last");
    }

    #[test]
    fn close_ends_accept() {
        let name = name("close");
        let server = Arc::new(PipeServer::bind(&name).expect("bound"));
        let client = PipeStream::connect(&name, LONG).expect("connected");
        let accepting = server.clone();
        let mut session = soon(move || accepting.accept()).expect("accepted");

        let accepting = server.clone();
        let under_way = aside(move || accepting.accept().map(|_| ()));
        assert!(under_way.recv_timeout(SHORT).is_err(), "nobody connects");
        let closing = server.clone();
        soon(move || closing.close());
        let ended = under_way.recv_timeout(LONG).expect("ends");
        assert_eq!(ended.expect_err("closed").kind(), ErrorKind::NotConnected);

        let accepting = server.clone();
        let after = soon(move || accepting.accept().map(|_| ()));
        assert_eq!(after.expect_err("closed").kind(), ErrorKind::NotConnected);
        assert!(
            PipeStream::connect(&name, Duration::ZERO).is_err(),
            "nobody can connect any more"
        );

        // the session goes on
        session.write_all(b"still here").expect("written");
        drop(session);
        assert_eq!(read_all(client).expect("read"), b"still here");
    }

    #[test]
    fn shutdown_ends_a_read() {
        let (_server, session, client) = pair("shutdown");
        let mut reading = session.try_clone().expect("cloned");
        let read = aside(move || (reading.read(&mut [0; 16]), reading));
        assert!(read.recv_timeout(SHORT).is_err(), "nothing to read");
        session.shutdown();
        let (ended, mut other) = read.recv_timeout(LONG).expect("ends");
        assert_eq!(ended.expect("the end of the stream"), 0);

        // every clone is shut, and stays so
        assert_eq!(other.read(&mut [0; 16]).expect("the end"), 0);
        assert_eq!(
            other.write(b"x").expect_err("shut").kind(),
            ErrorKind::BrokenPipe
        );
        let mut late = session.try_clone().expect("cloned");
        assert_eq!(late.read(&mut [0; 16]).expect("the end"), 0);
        session.shutdown();
        // and so is the other end, though the clones live
        assert!(read_all(client).expect("the end").is_empty());
    }

    #[test]
    fn shutdown_ends_a_write_nobody_reads() {
        let (_server, session, _client) = pair("stuck");
        let mut writing = session.try_clone().expect("cloned");
        let write = aside(move || writing.write_all(&vec![7; 1_000_000]));
        assert!(write.recv_timeout(SHORT).is_err(), "the pipe is full");
        soon(move || session.shutdown());
        let ended = write.recv_timeout(LONG).expect("ends");
        assert_eq!(ended.expect_err("shut").kind(), ErrorKind::BrokenPipe);
    }

    #[test]
    fn what_was_written_is_read_after_the_end() {
        let (_server, mut session, mut client) = pair("last-words");
        session.write_all(b"from the server").expect("written");
        client.write_all(b"from the client").expect("written");
        // (the server's end closes by `shutdown`; below, the client's by its drop)
        let mut reading = session.try_clone().expect("cloned");
        let from_client = soon(move || {
            let mut got = [0; 15];
            reading.read_exact(&mut got).map(|()| got)
        });
        assert_eq!(&from_client.expect("read"), b"from the client");
        soon(move || session.shutdown());
        thread::sleep(SHORT);
        assert_eq!(read_all(client).expect("read"), b"from the server");

        let (_server, session, mut client) = pair("last-words-client");
        client.write_all(b"goodbye").expect("written");
        drop(client);
        thread::sleep(SHORT);
        assert_eq!(read_all(session).expect("read"), b"goodbye");
    }

    #[test]
    fn a_client_gone_before_accept_is_still_read() {
        let name = name("early");
        let server = PipeServer::bind(&name).expect("bound");
        let mut client = PipeStream::connect(&name, LONG).expect("connected");
        client.write_all(b"in passing").expect("written");
        drop(client);
        let session = soon(move || server.accept()).expect("accepted");
        assert_eq!(read_all(session).expect("read"), b"in passing");
    }

    #[test]
    fn a_client_waits_for_its_turn() {
        let name = name("busy");
        let server = PipeServer::bind(&name).expect("bound");
        let _first = PipeStream::connect(&name, LONG).expect("connected");
        // the one waiting instance is taken until the server accepts
        let asked = name.clone();
        let start = Instant::now();
        let busy = soon(move || PipeStream::connect(&asked, SHORT).map(|_| ()));
        assert_eq!(busy.expect_err("busy").kind(), ErrorKind::TimedOut);
        assert!(start.elapsed() >= SHORT);

        let second = aside(move || PipeStream::connect(&name, LONG).map(|_| ()));
        assert!(second.recv_timeout(SHORT).is_err(), "still busy");
        let start = Instant::now();
        let (_server, _session) = soon(move || {
            let session = server.accept().expect("accepted");
            (server, session)
        });
        // (between two `accept` calls: nothing accepts it yet)
        second.recv_timeout(LONG).expect("ends").expect("connected");
        assert!(start.elapsed() < LONG / 2, "woken, not timed out");
    }

    #[test]
    fn a_second_server_is_refused() {
        let name = name("second");
        let first = PipeServer::bind(&name).expect("bound");
        let refused = PipeServer::bind(&name).map(|_| ());
        assert_eq!(
            refused.expect_err("refused").kind(),
            ErrorKind::PermissionDenied
        );
        drop(first);
        PipeServer::bind(&name).expect("free again");
    }

    #[test]
    fn the_pipe_is_the_user_s_alone() {
        let user = current_sid().expect("the user's SID");
        let (server, session, _client) = pair("access");
        // the first instance, and the one made after it
        let waiting = lock(&server.waiting);
        let next = waiting.as_ref().expect("an instance waits");
        for pipe in [&session.shared.pipe().expect("open"), next] {
            let mut owner = PSID::default();
            let mut dacl: *mut ACL = std::ptr::null_mut();
            let mut sd = PSECURITY_DESCRIPTOR::default();
            // SAFETY: the handle is open; `owner` and `dacl` point into `sd`, which Windows
            // allocates and which is freed below, after the last use.
            // https://learn.microsoft.com/windows/win32/api/aclapi/nf-aclapi-getsecurityinfo
            let read = unsafe {
                GetSecurityInfo(
                    handle(pipe),
                    SE_KERNEL_OBJECT,
                    OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                    Some(&mut owner),
                    None,
                    Some(&mut dacl),
                    None,
                    Some(&mut sd),
                )
            };
            assert_eq!(read.0, 0);
            assert!(!dacl.is_null(), "an access list, not everyone");
            // SAFETY: `sd`, `dacl` and `owner` are what the call above gave; the one entry is
            // an ACCESS_ALLOWED_ACE (its type is checked first), whose SID starts at
            // `SidStart`; `sd` is freed once.
            unsafe {
                let (mut control, mut revision) = (0, 0);
                GetSecurityDescriptorControl(sd, &mut control, &mut revision).expect("control");
                assert_ne!(control & SE_DACL_PROTECTED.0, 0, "nothing inherited");
                assert_eq!((*dacl).AceCount, 1);
                let mut ace = std::ptr::null_mut();
                GetAce(dacl, 0, &mut ace).expect("the entry");
                let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
                assert_eq!((*ace).Header.AceType, 0, "an entry that allows");
                let sid = PSID((&raw mut (*ace).SidStart).cast());
                assert_eq!(sid_string(sid).as_deref(), Some(user.as_str()));
                assert_eq!(sid_string(owner).as_deref(), Some(user.as_str()));
                let _ = LocalFree(Some(HLOCAL(sd.0)));
            }
        }
    }

    #[test]
    fn a_pipe_of_another_owner_is_refused() {
        let user = current_sid().expect("the user's SID");
        let (_server, _session, client) = pair("owner");
        let pipe = client.shared.pipe().expect("open");
        check_owner(&pipe, Some(&user)).expect("the user's own");
        // (the system's SID, then a user's that could not be read)
        for other in [Some("S-1-5-18"), None] {
            let refused = check_owner(&pipe, other).expect_err("not theirs");
            assert_eq!(refused.kind(), ErrorKind::PermissionDenied);
        }
    }

    /// The whole way, without elevation: the pipe is the user's, and another's is expected.
    #[test]
    fn connect_refuses_a_pipe_of_another_account() {
        let name = name("another");
        let _server = PipeServer::bind(&name).expect("bound");
        let system = soon(move || {
            let refused = PipeStream::connect_as(&name, LONG, Some("S-1-5-18"));
            refused.map(|_| ())
        });
        assert_eq!(
            system.expect_err("not the system's").kind(),
            ErrorKind::PermissionDenied
        );
    }

    /// The whole way, where the token may name another owner: an elevated one, as on the CI
    /// runner, may name Administrators. Elsewhere Windows refuses to make such a pipe.
    #[test]
    fn connect_refuses_a_pipe_of_the_administrators() {
        let user = current_sid().expect("the user's SID");
        let name = name("administrators");
        let access = HSTRING::from(format!("O:BAD:P(A;;FA;;;{user})"));
        let _pipe = match instance(&HSTRING::from(&name), &access, true) {
            Ok(pipe) => pipe,
            Err(e) => {
                assert_eq!(e.raw_os_error(), Some(ERROR_INVALID_OWNER.0 as i32));
                return;
            }
        };
        let refused = soon(move || PipeStream::connect(&name, LONG).map(|_| ()));
        assert_eq!(
            refused.expect_err("not the user's").kind(),
            ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn no_server_is_not_found() {
        let name = name("nobody");
        let start = Instant::now();
        let missing = soon(move || PipeStream::connect(&name, LONG).map(|_| ()));
        assert_eq!(missing.expect_err("no server").kind(), ErrorKind::NotFound);
        assert!(start.elapsed() < LONG / 2, "said at once");
    }

    #[test]
    fn the_name_is_the_user_s() {
        let user = current_sid().expect("the user's SID");
        assert_eq!(
            pipe_name("com.example.app"),
            format!(r"\\.\pipe\com.example.app-agents-{user}")
        );
        // (what `pipe_name` gives without a SID leads nowhere)
        assert!(PipeServer::bind("").is_err());
        let nowhere = PipeStream::connect("", Duration::ZERO).map(|_| ());
        assert_eq!(nowhere.expect_err("no pipe").kind(), ErrorKind::NotFound);
    }
}
