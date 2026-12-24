//! The connection to Hold: one for all the calls, opened at the first and again after a cut.
//!
//! Each connection has two threads: one alone writes, so frames stay whole and no call waits on a
//! pipe that Hold no longer reads; the other reads the replies, which come in any order, and hands
//! each to the call that waits for its number. Every wait is bounded. A request is never sent
//! twice: after a cut, whether Hold carried it out is not known.

use std::collections::HashMap;
use std::io::{self, BufReader, ErrorKind, Read, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use hold_core::agents::protocol::{
    Frame, Hello, PROTOCOL, Reply, Request, Welcome, read_frame, write_frame,
};

/// How long Hold has to take the connection, then to greet back.
pub const GREETING: Duration = Duration::from_secs(5);

/// How long a call waits for its reply. A search of files lasts 60 s at most, and may wait for
/// another one to end first; a folder may be on a share that answers slowly.
pub const ANSWER: Duration = Duration::from_secs(150);

/// How long a Hold that runs without its pipe has to open it: one that starts opens it once its
/// window is made.
#[cfg(any(windows, test))]
const STARTING: Duration = Duration::from_secs(2);

const CUT: &str = "The connection to Hold was cut before it answered: whether it carried out the request is not known. The next call connects again.";
const SILENT: &str = "Hold took the connection but does not answer. Try again in a moment.";

/// The way to Hold.
pub trait Link: Send + Sync {
    /// Hold's answer to `request`. Blocks, for a bounded time.
    ///
    /// # Errors
    /// Says, for the agent, why there is no answer.
    fn call(&self, request: Request) -> Result<Reply, String>;
}

/// The name of the MCP client, known from its first call on; Hold shows it.
pub type ClientName = Arc<OnceLock<String>>;

/// A connected stream.
pub struct Wire {
    /// What Hold writes.
    pub reader: Box<dyn Read + Send>,
    /// What Hold reads.
    pub writer: Box<dyn Write + Send>,
    /// Closes both ends: a read or a write under way returns.
    pub shut: Box<dyn Fn() + Send + Sync>,
}

/// Opens a connection.
pub type Connect = Box<dyn Fn() -> io::Result<Wire> + Send + Sync>;

/// The [`Link`] over a stream.
pub struct WireLink {
    connect: Connect,
    client: ClientName,
    greeting: Duration,
    answer: Duration,
    /// Held while connecting: the calls that come meanwhile wait for the same connection.
    current: Mutex<Current>,
}

#[derive(Default)]
struct Current {
    session: Option<Arc<Session>>,
    /// The last attempt that failed: when, and why.
    failed: Option<(Instant, String)>,
}

impl WireLink {
    /// A link that opens its connections with `connect`, under the name in `client`.
    pub fn new(connect: Connect, client: ClientName) -> Self {
        Self {
            connect,
            client,
            greeting: GREETING,
            answer: ANSWER,
            current: Mutex::default(),
        }
    }

    /// The connection under way, or a new one.
    fn session(&self) -> Result<Arc<Session>, String> {
        let asked = Instant::now();
        let mut current = lock(&self.current);
        if let Some(session) = current.session.as_ref().filter(|s| !s.is_cut()) {
            return Ok(session.clone());
        }
        // (an attempt that failed while this call waited for it is this call's too: many calls
        // at once do not wait for as many attempts)
        if let Some((_, why)) = current.failed.as_ref().filter(|(when, _)| *when >= asked) {
            return Err(why.clone());
        }
        current.session = None;
        match self.open() {
            Ok(session) => {
                current.session = Some(session.clone());
                Ok(session)
            }
            Err(why) => {
                current.failed = Some((Instant::now(), why.clone()));
                Err(why)
            }
        }
    }

    fn open(&self) -> Result<Arc<Session>, String> {
        let wire = (self.connect)().map_err(|e| unreachable(&e))?;
        let name = self.client.get().map_or("", |name| name.trim());
        let hello = Hello {
            protocol: PROTOCOL,
            client: if name.is_empty() { "agent" } else { name }.into(),
        };
        let (queue, queued) = mpsc::channel();
        let session = Arc::new(Session {
            open: Mutex::new(Some(Open {
                last: 0,
                calls: HashMap::new(),
                queue,
            })),
            shut: wire.shut,
        });
        let (greet, greeted) = mpsc::channel();
        let (reading, writing) = (session.clone(), session.clone());
        let (reader, writer) = (wire.reader, wire.writer);
        let started = thread::Builder::new()
            .name("hold-mcp-read".into())
            .spawn(move || reading.read(reader, &greet))
            .and_then(|_| {
                thread::Builder::new()
                    .name("hold-mcp-write".into())
                    .spawn(move || writing.write(writer, &hello, &queued))
            });
        if let Err(e) = started {
            session.cut();
            return Err(unreachable(&e));
        }
        let why = match greeted.recv_timeout(self.greeting) {
            Ok(Welcome::Ready { .. }) => return Ok(session),
            Ok(Welcome::Refused { message, .. }) => {
                format!("Hold refused the connection: {message}")
            }
            Err(RecvTimeoutError::Timeout) => SILENT.into(),
            Err(RecvTimeoutError::Disconnected) => {
                "Hold closed the connection at once. It may be closing: try again in a moment."
                    .into()
            }
        };
        session.cut();
        Err(why)
    }
}

impl Link for WireLink {
    fn call(&self, request: Request) -> Result<Reply, String> {
        let session = self.session()?;
        let (id, answer) = session.ask(request)?;
        match answer.recv_timeout(self.answer) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) => {
                session.forget(id);
                Err(format!(
                    "Hold did not answer within {} s. The disk or the network may be slow, or Hold busy.",
                    self.answer.as_secs()
                ))
            }
            Err(RecvTimeoutError::Disconnected) => Err(CUT.into()),
        }
    }
}

impl Drop for WireLink {
    fn drop(&mut self) {
        if let Some(session) = lock(&self.current).session.take() {
            session.cut();
        }
    }
}

type Answer = Result<Reply, String>;

/// One connection.
struct Session {
    /// `None` once the connection is cut.
    open: Mutex<Option<Open>>,
    shut: Box<dyn Fn() + Send + Sync>,
}

struct Open {
    /// The last request's number.
    last: u64,
    /// The calls that wait, by their request's number.
    calls: HashMap<u64, Sender<Answer>>,
    /// To the thread that writes, which ends when this goes.
    queue: Sender<Frame<Request>>,
}

impl Session {
    fn is_cut(&self) -> bool {
        lock(&self.open).is_none()
    }

    /// Queues `request`, and gives its number and where its answer comes.
    fn ask(&self, request: Request) -> Result<(u64, Receiver<Answer>), String> {
        let (tell, answer) = mpsc::channel();
        let mut open = lock(&self.open);
        let open = open.as_mut().ok_or(CUT)?;
        open.last += 1;
        let id = open.last;
        open.calls.insert(id, tell);
        // (if the thread that writes ended, the connection is being cut, and this call told)
        let _ = open.queue.send(Frame { id, body: request });
        Ok((id, answer))
    }

    fn forget(&self, id: u64) -> Option<Sender<Answer>> {
        lock(&self.open).as_mut()?.calls.remove(&id)
    }

    fn awaited(&self, id: u64) -> bool {
        let open = lock(&self.open);
        open.as_ref().is_some_and(|o| o.calls.contains_key(&id))
    }

    /// Ends the connection: every call that waits is told. Safe to repeat.
    fn cut(&self) {
        // (their senders go: each call finds it out)
        drop(lock(&self.open).take());
        (self.shut)();
    }

    /// Reads Hold's greeting, then its replies, to the end or the first line that is none.
    fn read(&self, reader: Box<dyn Read + Send>, greet: &Sender<Welcome>) {
        let mut reader = BufReader::new(reader);
        if let Ok(Some(welcome)) = read_frame(&mut reader) {
            let _ = greet.send(welcome);
            while let Ok(Some(Frame { id, body })) = read_frame(&mut reader) {
                // (a reply nobody waits for any more is dropped)
                if let Some(call) = self.forget(id) {
                    let _ = call.send(Ok(body));
                }
            }
        }
        self.cut();
    }

    /// Writes the greeting, then the requests in turn, until the connection is cut.
    fn write(
        &self,
        mut writer: Box<dyn Write + Send>,
        hello: &Hello,
        queued: &Receiver<Frame<Request>>,
    ) {
        if write_frame(&mut writer, hello).is_err() {
            return self.cut();
        }
        for frame in queued {
            // (its call gave up while it was queued: it must not be carried out later)
            if !self.awaited(frame.id) {
                continue;
            }
            match write_frame(&mut writer, &frame) {
                Ok(()) => {}
                // (longer than a frame: nothing of it was written)
                Err(e) if e.kind() == ErrorKind::InvalidData => {
                    if let Some(call) = self.forget(frame.id) {
                        let _ = call.send(Err("The request is too long for Hold.".into()));
                    }
                }
                Err(_) => return self.cut(),
            }
        }
    }
}

/// What to tell the agent of a connection that could not be opened.
fn unreachable(error: &io::Error) -> String {
    match error.kind() {
        ErrorKind::NotFound => "Hold is not running. Start Hold, then try again.".into(),
        ErrorKind::PermissionDenied => {
            "Hold runs under another Windows account, or refuses this one: run the agent under the account of the person who uses Hold.".into()
        }
        ErrorKind::ConnectionRefused => {
            "Hold does not accept agents: \"agents\" is false in its settings.json, or this Hold is too old.".into()
        }
        ErrorKind::ConnectionAborted => {
            "Hold is closing. Start it again once it is closed, then try again.".into()
        }
        ErrorKind::TimedOut => {
            "Hold is busy and took no new connection. Try again in a moment.".into()
        }
        _ => format!("Hold cannot be reached: {error}"),
    }
}

/// Connects with `connect`. When there is no pipe, `why` says what the caller is told: the error
/// is of its kind. `ConnectionRefused`, a Hold without its pipe, is believed after `limit` only.
#[cfg(any(windows, test))]
fn reach<T>(
    connect: impl Fn() -> io::Result<T>,
    why: impl Fn() -> ErrorKind,
    limit: Duration,
) -> io::Result<T> {
    let start = Instant::now();
    loop {
        let missing = match connect() {
            Err(e) if e.kind() == ErrorKind::NotFound => why(),
            connected => return connected,
        };
        if missing != ErrorKind::ConnectionRefused || start.elapsed() >= limit {
            return Err(missing.into());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The link to the Hold that runs under the application identifier `identifier`.
#[cfg(windows)]
pub fn to_hold(identifier: &str, client: ClientName) -> WireLink {
    use hold_win::instance::{Presence, presence};
    use hold_win::pipe::{PipeStream, pipe_name};

    let name = pipe_name(identifier);
    let identifier = identifier.to_owned();
    let why = move || match presence(&identifier) {
        Presence::Absent => ErrorKind::NotFound,
        Presence::Running => ErrorKind::ConnectionRefused,
        Presence::Closing => ErrorKind::ConnectionAborted,
    };
    let connect = move || {
        let reader = reach(|| PipeStream::connect(&name, GREETING), &why, STARTING)?;
        let (writer, whole) = (reader.try_clone()?, reader.try_clone()?);
        Ok(Wire {
            reader: Box::new(reader),
            writer: Box::new(writer),
            shut: Box::new(move || whole.shutdown()),
        })
    };
    WireLink::new(Box::new(connect), client)
}

/// Hold runs on Windows only: every call fails.
#[cfg(not(windows))]
pub fn to_hold(_identifier: &str, client: ClientName) -> WireLink {
    let connect = || -> io::Result<Wire> { Err(io::Error::other("it runs on Windows only")) };
    WireLink::new(Box::new(connect), client)
}

/// A Hold that is not there, for `tests/stdio.rs`: every folder holds `a.txt` and `sub`.
#[cfg(debug_assertions)]
pub struct Fake;

#[cfg(debug_assertions)]
impl Link for Fake {
    fn call(&self, request: Request) -> Result<Reply, String> {
        use hold_core::agents::protocol::{FolderReply, Item};

        let Request::ListFolder { path, .. } = request else {
            return Err("the fake Hold only lists folders".into());
        };
        let item = |name: &str, is_dir: bool| Item {
            path: format!(r"{}\{name}", path.trim_end_matches('\\')),
            name: name.into(),
            is_dir,
            size: (!is_dir).then_some(5),
            modified_ms: Some(0),
        };
        Ok(Reply::Folder(FolderReply {
            items: vec![item("sub", true), item("a.txt", false)],
            total: 2,
        }))
    }
}

#[cfg(test)]
mod tests;
