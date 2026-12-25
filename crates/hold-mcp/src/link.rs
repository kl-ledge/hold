//! The connection to Hold: one for all the calls, opened at the first and again after a cut.
//!
//! Each connection has two threads: one alone writes, so frames stay whole and no call waits on a
//! pipe that Hold no longer reads; the other reads the replies, which come in any order, and hands
//! each to the call that waits for its number. Every wait is bounded. A request is never sent
//! twice: after a cut, whether Hold carried it out is not known, unless it had not left.
//!
//! A connection on which a call waited in vain takes no new one: it closes once the calls that
//! still wait on it are over, and the next call opens another.
//!
//! When no Hold runs, connecting starts the `hold.exe` beside this program, without its window; one
//! that closes is waited for first. The calls that come meanwhile wait with it.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::io::{self, BufReader, ErrorKind, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use hold_core::agents::protocol::{
    Frame, Hello, PROTOCOL, Reply, Request, Welcome, read_frame, write_frame,
};
#[cfg(any(windows, test))]
use hold_core::agents::{EXIT_AGENTS_OFF, EXIT_SETTINGS_UNUSABLE};

/// How long Hold has to take the connection, then to greet back.
pub const GREETING: Duration = Duration::from_secs(5);

/// How long a call waits for its reply. A search of files lasts 60 s at most, and may wait for
/// another one to end first; a folder may be on a share that answers slowly.
pub const ANSWER: Duration = Duration::from_secs(150);

/// How long a Hold that runs without its pipe has to open it, before it is asked why: one that
/// starts opens it once its window is made.
#[cfg(windows)]
const STARTING: Duration = Duration::from_secs(2);

/// How long a Hold started for a call has to open its pipe.
const STARTED: Duration = Duration::from_secs(20);

/// How long a Hold that closes is waited for, as a Hold that starts waits for it: its operations
/// have a minute to stop.
#[cfg(windows)]
const CLOSING: Duration = Duration::from_secs(75);

const CUT: &str = "The connection to Hold was cut before it answered: whether it carried out the request is not known. The next call connects again.";
const NOT_SENT: &str = "The connection to Hold was cut before the request was sent: it was not carried out. Try again.";
const TURNED_AWAY: &str =
    "Hold closed the connection at once. It may be closing: try again in a moment.";
#[cfg(windows)]
const ABSENT: &str = "Hold is not running. Start Hold, then try again.";
#[cfg(any(windows, test))]
const NO_PIPE: &str = "Hold does not accept agents: \"agents\" is false in its settings.json, or this Hold is too old. It may also be starting, or its pipe could not be opened: try again in a moment.";
#[cfg(any(windows, test))]
const AGENTS_OFF: &str = "Hold does not accept agents: \"agents\" is false in its settings.json. Only the person can change it, in Hold: « Accès des agents », in Paramètres › Général.";
#[cfg(any(windows, test))]
const UNUSABLE: &str = "Hold was not started: its settings.json cannot be used, so whether it accepts agents is not known. The person can start Hold, which says what is wrong, and turn on « Accès des agents » there, in Paramètres › Général.";
#[cfg(any(windows, test))]
const STILL_CLOSING: &str =
    "Hold is closing, and still waits for an operation to stop. Try again in a moment.";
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

/// Opens a connection; blocks, for a bounded time. The error is for the agent.
pub type Connect = Box<dyn Fn() -> Result<Wire, String> + Send + Sync>;

/// The [`Link`] over a stream.
pub struct WireLink {
    connect: Connect,
    client: ClientName,
    greeting: Duration,
    answer: Duration,
    /// How long a Hold that turns the connection away before its greeting is tried again.
    again: Duration,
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
            again: STARTED,
            current: Mutex::default(),
        }
    }

    /// The connection under way, or a new one.
    fn session(&self) -> Result<Arc<Session>, String> {
        let asked = Instant::now();
        let mut current = lock(&self.current);
        if let Some(session) = current.session.as_ref().filter(|s| s.takes_calls()) {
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

    /// A new connection. One that Hold cuts before its greeting is tried again: a Hold that closes
    /// by itself takes nobody more, nothing was asked of it yet, and the next one answers.
    fn open(&self) -> Result<Arc<Session>, String> {
        let mut turned_away = None;
        loop {
            match self.open_once() {
                Err(Unopened::TurnedAway) => {
                    let first = *turned_away.get_or_insert_with(Instant::now);
                    if first.elapsed() >= self.again {
                        return Err(TURNED_AWAY.into());
                    }
                    thread::sleep(PAUSE);
                }
                Err(Unopened::Said(why)) => return Err(why),
                Ok(session) => return Ok(session),
            }
        }
    }

    fn open_once(&self) -> Result<Arc<Session>, Unopened> {
        let wire = (self.connect)()?;
        let name = self.client.get().map_or("", |name| name.trim());
        let hello = Hello {
            protocol: PROTOCOL,
            client: if name.is_empty() { "agent" } else { name }.into(),
        };
        let (queue, queued) = mpsc::channel();
        let session = Arc::new(Session {
            open: Mutex::new(Some(Open {
                last: 0,
                retired: false,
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
            return Err(unreachable(&e).into());
        }
        let why = match greeted.recv_timeout(self.greeting) {
            Ok(Welcome::Ready { .. }) => return Ok(session),
            Ok(Welcome::Refused { protocol, message }) => {
                let update = match protocol.cmp(&PROTOCOL) {
                    Ordering::Less => " (This Hold is older than hold-mcp: update Hold.)",
                    Ordering::Greater => " (This hold-mcp is older than Hold: update hold-mcp.)",
                    Ordering::Equal => "",
                };
                format!("Hold refused the connection: {message}{update}")
            }
            Err(RecvTimeoutError::Timeout) => SILENT.into(),
            Err(RecvTimeoutError::Disconnected) => {
                session.cut();
                return Err(Unopened::TurnedAway);
            }
        };
        session.cut();
        Err(why.into())
    }
}

/// Why a connection did not open.
enum Unopened {
    /// Hold took it, and cut it without a greeting.
    TurnedAway,
    /// For the agent.
    Said(String),
}

impl From<String> for Unopened {
    fn from(why: String) -> Self {
        Self::Said(why)
    }
}

impl Link for WireLink {
    fn call(&self, request: Request) -> Result<Reply, String> {
        let session = self.session()?;
        let (id, answer) = session.ask(request)?;
        match answer.recv_timeout(self.answer) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) => {
                let sent = session.give_up(id);
                let limit = self.answer.as_secs();
                Err(if sent {
                    format!(
                        "Hold did not answer within {limit} s: the disk or the network may be slow, or Hold busy. The request may still be carried out."
                    )
                } else {
                    format!(
                        "Hold took no request for {limit} s: this one was not sent, and will not be carried out. Try again in a moment."
                    )
                })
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
    /// A call waited in vain: the connection closes once `calls` is empty.
    retired: bool,
    /// The calls that wait, by their request's number.
    calls: HashMap<u64, Call>,
    /// To the thread that writes, which ends when this goes.
    queue: Sender<Frame<Request>>,
}

/// A call that waits for its answer.
struct Call {
    tell: Sender<Answer>,
    /// Hold may have its request, a part of it at least.
    sent: bool,
}

impl Session {
    /// Whether a new call may use the connection: neither cut nor retired.
    fn takes_calls(&self) -> bool {
        lock(&self.open).as_ref().is_some_and(|open| !open.retired)
    }

    /// Queues `request`, and gives its number and where its answer comes.
    fn ask(&self, request: Request) -> Result<(u64, Receiver<Answer>), String> {
        let (tell, answer) = mpsc::channel();
        let mut open = lock(&self.open);
        let open = open.as_mut().ok_or(NOT_SENT)?;
        open.last += 1;
        let id = open.last;
        open.calls.insert(id, Call { tell, sent: false });
        // (if the thread that writes ended, the connection is being cut, and this call told)
        let _ = open.queue.send(Frame { id, body: request });
        Ok((id, answer))
    }

    /// Takes back call `id`, which is over. The last one of a retired connection closes it.
    fn forget(&self, id: u64) -> Option<Call> {
        let (call, done) = {
            let mut open = lock(&self.open);
            let open = open.as_mut()?;
            let call = open.calls.remove(&id);
            (call, open.retired && open.calls.is_empty())
        };
        if done {
            self.cut();
        }
        call
    }

    /// Call `id` waits no more, and the connection takes no new call; whether its request may
    /// have been sent.
    fn give_up(&self, id: u64) -> bool {
        if let Some(open) = lock(&self.open).as_mut() {
            open.retired = true;
        }
        self.forget(id).is_none_or(|call| call.sent)
    }

    /// Whether call `id` still waits, its request about to be sent.
    fn sending(&self, id: u64) -> bool {
        let mut open = lock(&self.open);
        let call = open.as_mut().and_then(|open| open.calls.get_mut(&id));
        call.map(|call| call.sent = true).is_some()
    }

    /// Ends the connection: every call that waits is told. Safe to repeat.
    fn cut(&self) {
        let open = lock(&self.open).take();
        for call in open.into_iter().flat_map(|open| open.calls.into_values()) {
            let why = if call.sent { CUT } else { NOT_SENT };
            let _ = call.tell.send(Err(why.into()));
        }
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
                    let _ = call.tell.send(Ok(body));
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
            if !self.sending(frame.id) {
                continue;
            }
            match write_frame(&mut writer, &frame) {
                Ok(()) => {}
                // (longer than a frame: nothing of it was written)
                Err(e) if e.kind() == ErrorKind::InvalidData => {
                    if let Some(call) = self.forget(frame.id) {
                        let _ = call
                            .tell
                            .send(Err("The request is too long for Hold.".into()));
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
        ErrorKind::PermissionDenied => {
            "Hold runs under another Windows account, or refuses this one: run the agent under the account of the person who uses Hold.".into()
        }
        ErrorKind::TimedOut => {
            "Hold is busy and took no new connection. Try again in a moment.".into()
        }
        _ => format!("Hold cannot be reached: {error}"),
    }
}

/// The pause between two looks at a Hold that comes or goes.
const PAUSE: Duration = Duration::from_millis(100);

/// Whether a Hold runs, seen from outside.
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    Absent,
    Running,
    Closing,
}

/// The exit code of a Hold that was started, once it has ended.
#[cfg(any(windows, test))]
type Ended = Box<dyn Fn() -> Option<i32>>;

/// The ways to a Hold, the test's or Windows'.
#[cfg(any(windows, test))]
struct Ways<'a, T> {
    /// Opens the pipe; `NotFound` when there is none.
    connect: &'a dyn Fn() -> io::Result<T>,
    look: &'a dyn Fn() -> Seen,
    /// Starts a Hold without its window; the error is for the agent.
    start: &'a dyn Fn() -> Result<Ended, String>,
}

/// How long each wait of [`reach`] lasts.
#[cfg(any(windows, test))]
#[derive(Clone, Copy)]
struct Waits {
    starting: Duration,
    started: Duration,
    closing: Duration,
}

/// Connects to the Hold that runs, or to the one it starts: when none runs, and also when one runs
/// without its pipe. That one may be another agent's, still starting, to which the new one leaves
/// the place; or agents are off, which the new one says as it ends ([`EXIT_AGENTS_OFF`]). A Hold
/// that closes is waited for, then another is started.
#[cfg(any(windows, test))]
fn reach<T>(ways: &Ways<T>, waits: Waits) -> Result<T, String> {
    // (since when Hold is as it is: closing, or not)
    let mut since = Instant::now();
    let mut closing = false;
    let mut started: Option<Ended> = None;
    loop {
        match (ways.connect)() {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            connected => return connected.map_err(|e| unreachable(&e)),
        }
        let seen = (ways.look)();
        if closing != (seen == Seen::Closing) {
            closing = !closing;
            since = Instant::now();
            // (what was started before may have handed over to the one that closed)
            started = None;
        }
        let ended = started.as_ref().and_then(|ended| ended());
        match (seen, ended) {
            (Seen::Closing, _) if since.elapsed() >= waits.closing => {
                return Err(STILL_CLOSING.into());
            }
            (Seen::Closing, _) => {}
            (_, Some(code)) if code != 0 => return Err(not_started(code)),
            (Seen::Running, _) if started.is_none() && since.elapsed() < waits.starting => {}
            _ if started.is_some() && since.elapsed() >= waits.started => {
                let limit = waits.started.as_secs();
                return Err(match seen {
                    Seen::Running => NO_PIPE.into(),
                    _ => format!(
                        "Hold was started, but does not answer after {limit} s. Try again in a moment."
                    ),
                });
            }
            // (one that ended well handed over to another, which is gone since)
            (Seen::Absent, Some(_)) => started = Some((ways.start)()?),
            _ if started.is_none() => {
                started = Some((ways.start)().map_err(|why| match seen {
                    Seen::Running => NO_PIPE.into(),
                    _ => why,
                })?);
                since = Instant::now();
            }
            _ => {}
        }
        thread::sleep(PAUSE);
    }
}

/// What to tell the agent of a Hold that was started and ended with `code`.
#[cfg(any(windows, test))]
fn not_started(code: i32) -> String {
    match code {
        EXIT_AGENTS_OFF => AGENTS_OFF.into(),
        EXIT_SETTINGS_UNUSABLE => UNUSABLE.into(),
        _ => format!(
            "Hold was started, but ended at once (code {code}). Ask the person to start Hold, then try again."
        ),
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The `hold.exe` that this program starts: the one beside it, never another. `None` for a
/// `hold.exe` that would run under another identifier than the one spoken to: a debug build has its
/// own, and `dev` asks for it.
pub fn hold_beside(dev: bool) -> Option<PathBuf> {
    let me = std::env::current_exe().ok()?;
    (dev == cfg!(debug_assertions)).then(|| me.with_file_name("hold.exe"))
}

/// The link to the Hold that runs under the application identifier `identifier`. When none does, it
/// starts `program`, if given, its full path.
#[cfg(windows)]
pub fn to_hold(identifier: &str, program: Option<PathBuf>, client: ClientName) -> WireLink {
    use hold_win::apart::start_apart;
    use hold_win::instance::{Presence, presence};
    use hold_win::pipe::{PipeStream, pipe_name};

    let name = pipe_name(identifier);
    let identifier = identifier.to_owned();
    let look = move || match presence(&identifier) {
        Presence::Absent => Seen::Absent,
        Presence::Running => Seen::Running,
        Presence::Closing => Seen::Closing,
    };
    let start = move || -> Result<Ended, String> {
        let program = program.as_deref().ok_or(ABSENT)?;
        if !program.is_file() {
            return Err(format!(
                "Hold is not running, and cannot be started: {} is not there. hold-mcp.exe starts the hold.exe beside it. Start Hold, then try again.",
                program.display()
            ));
        }
        let folder = program.parent().unwrap_or(program);
        let started = start_apart(program, &["--background".as_ref()], folder)
            .map_err(|e| format!("Hold is not running, and Windows refuses to start it: {e}"))?;
        Ok(Box::new(move || started.ended()))
    };
    let waits = Waits {
        starting: STARTING,
        started: STARTED,
        closing: CLOSING,
    };
    let connect = move || {
        let ways = Ways {
            connect: &|| PipeStream::connect(&name, GREETING),
            look: &look,
            start: &start,
        };
        let reader = reach(&ways, waits)?;
        let cloned = || reader.try_clone().map_err(|e| unreachable(&e));
        let (writer, whole) = (cloned()?, cloned()?);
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
pub fn to_hold(_identifier: &str, _program: Option<PathBuf>, client: ClientName) -> WireLink {
    let connect = || Err(unreachable(&io::Error::other("it runs on Windows only")));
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
