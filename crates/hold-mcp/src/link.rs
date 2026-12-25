//! The connection to Hold: one for all the calls, opened at the first and again after a cut.
//!
//! Each connection has two threads: one alone writes, so frames stay whole and no call waits on a
//! pipe that Hold no longer reads; the other reads the replies, which come in any order, and hands
//! each to the call that waits for its number. Every wait is bounded. A request is never sent
//! twice: after a cut, whether Hold carried it out is not known, unless it had not left.
//!
//! Nor is one sent late: a call that its client gave up ([`GivenUp`]), or that waited [`SEND`], is
//! not sent any more. Its client may have asked again, or told the person that nothing was done.
//!
//! A connection on which a call waited in vain takes no new one: it closes once the calls that
//! still wait on it are over, and the next call opens another.
//!
//! When no Hold runs, connecting has the desktop start the `hold.exe` beside this program, without
//! its window; one that closes is waited for first. The calls that come meanwhile wait with it.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::io::{self, BufReader, ErrorKind, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use hold_core::agents::protocol::{
    Frame, Hello, NotServing, PROTOCOL, Reply, Request, Welcome, read_frame, write_frame,
};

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
#[cfg(windows)]
const STARTED: Duration = Duration::from_secs(20);

/// How long the desktop has to start a Hold.
#[cfg(windows)]
const DESKTOP: Duration = Duration::from_secs(5);

/// How long a call looks for a Hold to connect to, a Hold that closes waited for (its operations
/// have a minute to stop). What was begun by then may add the time of [`DESKTOP`] or of two
/// [`GREETING`]s: a client that gives up after a minute has its answer before.
pub const OPEN: Duration = Duration::from_secs(40);

/// How long after a call its request may still be sent.
pub const SEND: Duration = Duration::from_secs(55);

const CUT: &str = "The connection to Hold was cut before it answered: whether it carried out the request is not known. Look before asking again: it could be done twice. The next call connects again.";
const NOT_SENT: &str = "The connection to Hold was cut before the request was sent: it was not carried out. Try again.";
const CANCELLED: &str = "The call was cancelled.";
const TURNED_AWAY: &str =
    "Hold closed the connection at once. It may be closing: try again in a moment.";
#[cfg(windows)]
const ABSENT: &str = "Hold is not running, and this hold-mcp cannot start it. The person must open Hold; then try again.";
#[cfg(any(windows, test))]
const NO_PIPE: &str = "Hold is open but does not take agents: \"agents\" may be false in its settings.json, or this Hold too old. It may also be starting: try again in a moment.";
#[cfg(any(windows, test))]
const STILL_CLOSING: &str = "Hold is closing, and still waits for an operation to stop. Nothing was sent. Try again in a moment.";
#[cfg(any(windows, test))]
const NO_ANSWER: &str = "Hold was started, but does not answer. Nothing was sent. Windows may be showing the person a message about it (SmartScreen, an antivirus): ask them to look, or to open Hold; then try again.";
const SILENT: &str = "Hold took the connection but does not answer. Try again in a moment.";

/// The way to Hold.
pub trait Link: Send + Sync {
    /// Hold's answer to `request`. Blocks, for a bounded time. Once `given_up`, the request is not
    /// sent any more; one that was sent is carried out, and nobody waits for its reply.
    ///
    /// # Errors
    /// Says, for the agent, why there is no answer.
    fn call(&self, request: Request, given_up: &GivenUp) -> Result<Reply, String>;
}

/// Whether the client gave a call up: it cancelled it, or left.
#[derive(Debug, Clone, Default)]
pub struct GivenUp(Arc<AtomicBool>);

impl GivenUp {
    /// Nobody waits for the call any more.
    pub fn give_up(&self) {
        self.0.store(true, SeqCst);
    }

    /// Whether [`give_up`](Self::give_up) was called.
    pub fn is(&self) -> bool {
        self.0.load(SeqCst)
    }
}

/// What an attempt to connect is made for.
pub struct Wanted<'a> {
    /// When to stop trying.
    pub until: Instant,
    /// The call's.
    pub given_up: &'a GivenUp,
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

/// Opens a connection; blocks, until what it is told at most, and not once the call is given up. The
/// error is for the agent.
pub type Connect = Box<dyn Fn(&Wanted) -> Result<Wire, String> + Send + Sync>;

/// The [`Link`] over a stream.
pub struct WireLink {
    connect: Connect,
    client: ClientName,
    greeting: Duration,
    answer: Duration,
    open: Duration,
    send: Duration,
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
            open: OPEN,
            send: SEND,
            current: Mutex::default(),
        }
    }

    /// The connection under way, or a new one.
    fn session(&self, asked: Instant, given_up: &GivenUp) -> Result<Arc<Session>, String> {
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
        let until = asked + self.open;
        match self.open(&Wanted { until, given_up }) {
            Ok(session) => {
                current.session = Some(session.clone());
                Ok(session)
            }
            Err(why) => {
                // (one given up says nothing to the others: the next one tries for itself)
                if !given_up.is() {
                    current.failed = Some((Instant::now(), why.clone()));
                }
                Err(why)
            }
        }
    }

    /// A new connection. One that Hold cuts before its greeting is tried again: a Hold that closes
    /// by itself takes nobody more, nothing was asked of it yet, and the next one answers.
    fn open(&self, wanted: &Wanted) -> Result<Arc<Session>, String> {
        loop {
            if wanted.given_up.is() {
                return Err(CANCELLED.into());
            }
            match self.open_once(wanted) {
                Err(Unopened::TurnedAway) if Instant::now() >= wanted.until => {
                    return Err(TURNED_AWAY.into());
                }
                Err(Unopened::TurnedAway) => thread::sleep(PAUSE),
                Err(Unopened::Said(why)) => return Err(why),
                Ok(session) => return Ok(session),
            }
        }
    }

    fn open_once(&self, wanted: &Wanted) -> Result<Arc<Session>, Unopened> {
        let wire = (self.connect)(wanted)?;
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
            Ok(Welcome::NotServing { why }) => not_serving(why).into(),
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
    fn call(&self, request: Request, given_up: &GivenUp) -> Result<Reply, String> {
        let asked = Instant::now();
        let session = self.session(asked, given_up)?;
        let send_by = asked + self.send;
        let (id, answer) = session.ask(request, given_up, send_by)?;
        let start = Instant::now();
        loop {
            let left = self.answer.saturating_sub(start.elapsed());
            match answer.recv_timeout(left.min(PAUSE)) {
                Ok(answer) => return answer,
                Err(RecvTimeoutError::Disconnected) => return Err(CUT.into()),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if given_up.is() {
                session.forget(id);
                return Err(CANCELLED.into());
            }
            // (what is not sent by then will not be: the thread that writes looks at the time too)
            let late = Instant::now() >= send_by && !session.sent(id);
            if late || start.elapsed() >= self.answer {
                let limit = asked.elapsed().as_secs();
                return Err(if session.give_up(id) {
                    format!(
                        "Hold did not answer within {limit} s: the disk or the network may be slow, or Hold busy. The request may still be carried out: look before asking again, it could be done twice."
                    )
                } else {
                    format!(
                        "Hold took no request for {limit} s: this one was not sent, and will not be carried out. Try again in a moment."
                    )
                });
            }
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
    given_up: GivenUp,
    /// Past it, its request is not sent any more.
    send_by: Instant,
}

impl Session {
    /// Whether a new call may use the connection: neither cut nor retired.
    fn takes_calls(&self) -> bool {
        lock(&self.open).as_ref().is_some_and(|open| !open.retired)
    }

    /// Queues `request`, and gives its number and where its answer comes.
    fn ask(
        &self,
        request: Request,
        given_up: &GivenUp,
        send_by: Instant,
    ) -> Result<(u64, Receiver<Answer>), String> {
        let (tell, answer) = mpsc::channel();
        let mut open = lock(&self.open);
        let open = open.as_mut().ok_or(NOT_SENT)?;
        open.last += 1;
        let id = open.last;
        let call = Call {
            tell,
            sent: false,
            given_up: given_up.clone(),
            send_by,
        };
        open.calls.insert(id, call);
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

    /// Whether call `id` still waits, and in time: its request is about to be sent.
    fn sending(&self, id: u64) -> bool {
        let mut open = lock(&self.open);
        let call = open.as_mut().and_then(|open| open.calls.get_mut(&id));
        call.is_some_and(|call| {
            call.sent = !call.given_up.is() && Instant::now() < call.send_by;
            call.sent
        })
    }

    /// Whether Hold may have the request of call `id`; so when the call is over.
    fn sent(&self, id: u64) -> bool {
        let open = lock(&self.open);
        let call = open.as_ref().and_then(|open| open.calls.get(&id));
        call.is_none_or(|call| call.sent)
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
            // (its call gave up while it was queued: or waited too long: it must not be carried out later)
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

/// The ways to a Hold, the test's or Windows'.
#[cfg(any(windows, test))]
struct Ways<'a, T> {
    /// Opens the pipe; `NotFound` when there is none.
    connect: &'a dyn Fn() -> io::Result<T>,
    look: &'a dyn Fn() -> Seen,
    /// Has a Hold started without its window; the error is for the agent.
    start: &'a dyn Fn() -> Result<(), String>,
}

/// How long the waits of [`reach`] last.
#[cfg(any(windows, test))]
#[derive(Clone, Copy)]
struct Waits {
    starting: Duration,
    started: Duration,
}

/// Connects to the Hold that runs, or to the one it has started: when none runs, and also when one
/// runs without its pipe. That one may be another agent's, still starting, to which the new one
/// leaves the place; or agents are off, which the new one says over the pipe
/// ([`Welcome::NotServing`]). A Hold that closes is waited for, then another is started.
#[cfg(any(windows, test))]
fn reach<T>(ways: &Ways<T>, waits: Waits, wanted: &Wanted) -> Result<T, String> {
    // (since when Hold has been closing, or running without its pipe)
    let mut since = Instant::now();
    let mut before = None;
    let mut started: Option<Instant> = None;
    // (one more start at most, when the first handed over to a Hold that is gone since)
    let mut starts_left = 2;
    loop {
        if wanted.given_up.is() {
            return Err(CANCELLED.into());
        }
        match (ways.connect)() {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            connected => return connected.map_err(|e| unreachable(&e)),
        }
        let seen = (ways.look)();
        if before != Some(seen) {
            since = Instant::now();
            let left = matches!(before, Some(Seen::Running | Seen::Closing));
            if seen == Seen::Closing || seen == Seen::Absent && left {
                started = None;
            }
            before = Some(seen);
        }
        let late = Instant::now() >= wanted.until;
        let waited = started.is_some_and(|at| at.elapsed() >= waits.started);
        if late || waited || (started.is_none() && starts_left == 0 && seen != Seen::Closing) {
            return Err(match seen {
                Seen::Closing => STILL_CLOSING,
                Seen::Running => NO_PIPE,
                Seen::Absent => NO_ANSWER,
            }
            .into());
        }
        let starts = match seen {
            Seen::Closing => false,
            Seen::Running => started.is_none() && since.elapsed() >= waits.starting,
            Seen::Absent => started.is_none(),
        };
        if starts {
            (ways.start)().map_err(|why| match seen {
                Seen::Running => NO_PIPE.into(),
                _ => why,
            })?;
            starts_left -= 1;
            started = Some(Instant::now());
        }
        thread::sleep(PAUSE);
    }
}

/// What to tell the agent of a Hold that was started for it, and serves nobody.
fn not_serving(why: NotServing) -> &'static str {
    match why {
        NotServing::Off => {
            "Hold does not accept agents: \"agents\" is false in its settings.json. Only the person can change it, in Hold: « Accès des agents », in Paramètres › Général."
        }
        NotServing::Settings => {
            "Hold did not stay open: its settings.json cannot be used, so whether it accepts agents is not known. The person must open Hold, which says what is wrong, and turn on « Accès des agents » there, in Paramètres › Général."
        }
        NotServing::Elevated => {
            "Hold did not stay open: it would have run with an administrator's rights. The person must open Hold; then try again."
        }
        NotServing::NoDesktop => {
            "Hold did not stay open: the person would not see it where it was started. The person must open Hold; then try again."
        }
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
    use hold_win::desktop::start_from_desktop;
    use hold_win::instance::{Presence, presence};
    use hold_win::pipe::{PipeStream, pipe_name};

    let name = pipe_name(identifier);
    let identifier = identifier.to_owned();
    let look = move || match presence(&identifier) {
        Presence::Absent => Seen::Absent,
        Presence::Running => Seen::Running,
        Presence::Closing => Seen::Closing,
    };
    let start = move || -> Result<(), String> {
        let program = program.as_deref().ok_or(ABSENT)?;
        start_from_desktop(program, "--background", DESKTOP).map_err(|e| match e.kind() {
            ErrorKind::NotFound => format!(
                "Hold is not running, and cannot be started: {} is not there. hold-mcp.exe starts the hold.exe beside it. The person must open Hold; then try again.",
                program.display()
            ),
            _ => format!(
                "Hold is not running, and could not be started on the person's desktop ({e}). The person must open Hold; then try again."
            ),
        })
    };
    let waits = Waits {
        starting: STARTING,
        started: STARTED,
    };
    let connect = move |wanted: &Wanted| {
        let ways = Ways {
            connect: &|| PipeStream::connect(&name, GREETING),
            look: &look,
            start: &start,
        };
        let reader = reach(&ways, waits, wanted)?;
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
    let connect = |_: &Wanted| Err(unreachable(&io::Error::other("it runs on Windows only")));
    WireLink::new(Box::new(connect), client)
}

/// A Hold that is not there, for `tests/stdio.rs`: every folder holds `a.txt` and `sub`.
#[cfg(debug_assertions)]
pub struct Fake;

#[cfg(debug_assertions)]
impl Link for Fake {
    fn call(&self, request: Request, _given_up: &GivenUp) -> Result<Reply, String> {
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
            hidden: Some(false),
        };
        Ok(Reply::Folder(FolderReply {
            items: vec![item("sub", true), item("a.txt", false)],
            total: 2,
        }))
    }
}

#[cfg(test)]
mod tests;
