//! One client's connection: its greeting, its requests, each on a thread, and their replies.
//!
//! The session's own thread only reads, so that it sees the client leave whatever goes on; it
//! ends at the end of the stream or at the first line that is no request, and waits for no other
//! thread: those of its requests see [`Session::over`], and end on their own.

use std::collections::VecDeque;
use std::io::{self, BufRead, ErrorKind, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hold_core::agents::protocol::{
    Frame, Hello, PROTOCOL, Reply, Request, Welcome, read_frame, write_frame,
};
use hold_core::listing::TabId;
use hold_core::ops::OpId;
use hold_core::plain;
use hold_core::state::AgentId;

use super::lookups::Lookups;
use super::{Agents, Wire, ops, read};

/// How many requests of a session are carried out at once; more wait their turn.
pub(super) const RUNNING: usize = 8;

/// How many requests of a session may wait; past it, no more are read.
const WAITING: usize = 64;

/// How many waits for an operation a session has at once; one more is answered at once.
pub(super) const FOLLOWED: usize = 64;

/// The longest wait for an operation, in seconds.
const LONGEST: u32 = 60;

/// How often the operations waited for are looked at.
const LOOK: Duration = Duration::from_millis(100);

/// The longest name of a client, in characters.
const NAME: usize = 64;

const TOO_LONG: &str = "La réponse est trop longue : demandez moins d'éléments.";
pub(super) const BROKEN: &str = "Une erreur interne de Hold a interrompu cette demande.";

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a session's threads share.
pub(super) struct Session {
    pub agents: Arc<Agents>,
    /// Who it is for the state; `None` when the hub was gone.
    pub agent: Option<AgentId>,
    /// The session ended: nothing is started or written any more, and what runs gives up.
    pub over: AtomicBool,
    /// Held while a whole frame is written; `None` once closed.
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    work: Mutex<Work>,
    /// Told when a request leaves `work.waiting`, and at the end.
    room: Condvar,
    /// The searches under way in [`Agents::finder`].
    searches: Mutex<Vec<TabId>>,
    /// The comparisons and searches of duplicates, which go on between two requests.
    pub(super) lookups: Mutex<Lookups>,
    followed: Mutex<Followed>,
    /// Told at the end.
    ended: Condvar,
}

/// The requests that wait for an operation: one thread looks at them all, so that they take none of
/// the [`RUNNING`] places from the others.
#[derive(Default)]
struct Followed {
    waits: Vec<Wait>,
    /// The thread runs.
    watched: bool,
}

/// A request that waits for the end of an operation, or for a question to the person.
#[derive(Clone, Copy)]
struct Wait {
    /// The request's number.
    frame: u64,
    op: OpId,
    until: Instant,
}

#[derive(Default)]
struct Work {
    /// How many threads carry out requests. Requests wait only when it is [`RUNNING`].
    running: usize,
    waiting: VecDeque<Frame<Request>>,
}

/// An agent counted and known to the state, until this goes.
struct Connected<'a> {
    agents: &'a Agents,
    /// `None` when the hub is gone.
    id: Option<AgentId>,
}

impl<'a> Connected<'a> {
    /// `None` when Hold takes no more agents ([`Agents::shut_if_none`]).
    fn new(agents: &'a Agents, client: String) -> Option<Self> {
        {
            let mut door = agents.door();
            if door.shut {
                return None;
            }
            door.count += 1;
        }
        let joined = move |core: &mut hold_core::state::Core| {
            (core.agent_joined(&client), Default::default())
        };
        let id = agents.hub.intent_wait(joined);
        Some(Self { agents, id })
    }
}

impl Drop for Connected<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            self.agents.hub.intent(move |core| core.agent_left(id));
        }
        self.agents.door().count -= 1;
    }
}

/// Ends its session as it goes.
struct Ending(Arc<Session>);

impl Drop for Ending {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// Serves `wire` until its client leaves.
pub(super) fn run(agents: &Arc<Agents>, wire: Box<dyn Wire>) {
    let Ok((mut reader, mut writer)) = wire.split() else {
        return;
    };
    let Ok(Some(hello)) = read_frame::<Hello>(&mut reader) else {
        return;
    };
    if hello.protocol != PROTOCOL {
        let refused = Welcome::Refused {
            protocol: PROTOCOL,
            message: other_protocol(hello.protocol),
        };
        let _ = write_frame(&mut writer, &refused);
        return;
    }
    let Some(connected) = Connected::new(agents, client_name(&hello.client)) else {
        return;
    };
    if write_frame(&mut writer, &Welcome::Ready { protocol: PROTOCOL }).is_err() {
        return;
    }
    let session = Arc::new(Session {
        agents: agents.clone(),
        agent: connected.id,
        over: AtomicBool::new(false),
        writer: Mutex::new(Some(writer)),
        work: Mutex::default(),
        room: Condvar::new(),
        searches: Mutex::default(),
        lookups: Mutex::default(),
        followed: Mutex::default(),
        ended: Condvar::new(),
    });
    let _ending = Ending(session.clone());
    session.read(reader);
}

/// The name a client gives itself, fit to be shown to the person: on one line, [`NAME`]
/// characters at most, never empty, without the characters that do not show or turn the text around.
fn client_name(given: &str) -> String {
    let shown: String = (given.chars())
        .filter(|c| !plain::is_hidden(*c))
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let name: String = shown.trim().chars().take(NAME).collect();
    match name.trim_end() {
        "" => "agent".into(),
        name => name.into(),
    }
}

fn other_protocol(theirs: u32) -> String {
    let older = if theirs < PROTOCOL {
        "hold-mcp"
    } else {
        "Hold"
    };
    format!(
        "hold-mcp et Hold ne sont pas de la même version (protocole {theirs} pour hold-mcp, {PROTOCOL} pour Hold) : mettez {older} à jour, puis relancez l'agent."
    )
}

impl Session {
    pub(super) fn is_over(&self) -> bool {
        self.over.load(Ordering::SeqCst)
    }

    /// Reads the requests, to the end of the stream or the first line that is none: past an
    /// error, the stream may be in the middle of a line.
    fn read(self: &Arc<Self>, mut reader: Box<dyn BufRead + Send>) {
        while let Ok(Some(frame)) = read_frame(&mut reader) {
            if !self.take(frame) {
                return;
            }
        }
    }

    /// Carries out `frame` on a thread, now or in its turn; false when the session is over.
    fn take(self: &Arc<Self>, frame: Frame<Request>) -> bool {
        {
            let work = lock(&self.work);
            let full = |w: &mut Work| w.waiting.len() >= WAITING && !self.is_over();
            let mut work = self
                .room
                .wait_while(work, full)
                .unwrap_or_else(PoisonError::into_inner);
            if self.is_over() {
                return false;
            }
            if work.running == RUNNING {
                work.waiting.push_back(frame);
                return true;
            }
            work.running += 1;
        }
        let (me, id) = (self.clone(), frame.id);
        let started = std::thread::Builder::new()
            .name("hold-agent-ask".into())
            .spawn(move || me.carry_out(frame));
        if started.is_err() {
            lock(&self.work).running -= 1;
            self.reply(id, failed(BROKEN));
        }
        true
    }

    /// Answers `frame`, then those that wait, until none does.
    fn carry_out(self: &Arc<Self>, frame: Frame<Request>) {
        let mut next = Some(frame);
        while let Some(Frame { id, body }) = next {
            if let Request::Operation { id: op, wait_s } = body {
                let follow = || self.follow(id, op, wait_s);
                if catch_unwind(AssertUnwindSafe(follow)).is_err() {
                    self.reply(id, failed(BROKEN));
                }
            } else {
                let answer = catch_unwind(AssertUnwindSafe(|| read::answer(self, body)));
                self.reply(id, answer.unwrap_or_else(|_| failed(BROKEN)));
            }
            next = self.next();
        }
    }

    /// Answers request `frame` with operation `op`: now, or when it ends or asks something of the
    /// person, `wait_s` seconds at most.
    fn follow(self: &Arc<Self>, frame: u64, op: OpId, wait_s: u32) {
        let now = ops::operation(self, op);
        let wait = Wait {
            frame,
            op,
            until: Instant::now() + Duration::from_secs(wait_s.min(LONGEST).into()),
        };
        if wait_s == 0 || !ops::goes_on(&now) || !self.wait(wait) {
            self.reply(frame, now.map_or_else(failed, Reply::Operation));
        }
    }

    /// Leaves `wait` to the thread that looks at them; false when there are too many, or no thread.
    fn wait(self: &Arc<Self>, wait: Wait) -> bool {
        let mut followed = lock(&self.followed);
        if followed.waits.len() >= FOLLOWED {
            return false;
        }
        if !followed.watched {
            let me = self.clone();
            let started = std::thread::Builder::new()
                .name("hold-agent-wait".into())
                .spawn(move || me.watch());
            if started.is_err() {
                return false;
            }
            followed.watched = true;
        }
        followed.waits.push(wait);
        true
    }

    /// Looks at the operations waited for until none is, or the session ends.
    fn watch(&self) {
        loop {
            let followed = lock(&self.followed);
            let going = |_: &mut Followed| !self.is_over();
            let waited = self.ended.wait_timeout_while(followed, LOOK, going);
            let (mut followed, _) = waited.unwrap_or_else(PoisonError::into_inner);
            if self.is_over() {
                followed.waits.clear();
            }
            if followed.waits.is_empty() {
                followed.watched = false;
                return;
            }
            let waits = followed.waits.clone();
            drop(followed);
            for wait in waits {
                // (a panic answers this wait, and the others are still looked at)
                let look = || ops::operation(self, wait.op);
                let now = catch_unwind(AssertUnwindSafe(look));
                let now = now.unwrap_or_else(|_| Err(BROKEN.into()));
                if ops::goes_on(&now) && Instant::now() < wait.until {
                    continue;
                }
                lock(&self.followed)
                    .waits
                    .retain(|w| w.frame != wait.frame || w.until != wait.until);
                self.reply(wait.frame, now.map_or_else(failed, Reply::Operation));
            }
        }
    }

    /// The next request that waits; `None`: the thread that asks ends.
    fn next(&self) -> Option<Frame<Request>> {
        let mut work = lock(&self.work);
        let next = work.waiting.pop_front();
        match next {
            Some(_) => self.room.notify_all(),
            None => work.running -= 1,
        }
        next
    }

    /// Writes the reply to request `id`. A client that no longer takes it ends the session.
    fn reply(&self, id: u64, body: Reply) {
        let sent = match self.write(&Frame { id, body }) {
            // (longer than a frame: nothing of it was written)
            Err(e) if e.kind() == ErrorKind::InvalidData => self.write(&Frame {
                id,
                body: failed(TOO_LONG),
            }),
            sent => sent,
        };
        if sent.is_err() {
            self.end();
        }
    }

    fn write(&self, frame: &Frame<Reply>) -> io::Result<()> {
        let sent = {
            let mut writer = lock(&self.writer);
            match writer.as_mut().filter(|_| !self.is_over()) {
                Some(w) => {
                    let sent = write_frame(w, frame);
                    // (cut in the middle of a line, maybe: nothing may follow)
                    if sent
                        .as_ref()
                        .is_err_and(|e| e.kind() != ErrorKind::InvalidData)
                    {
                        *writer = None;
                    }
                    sent
                }
                None => Err(ErrorKind::BrokenPipe.into()),
            }
        };
        if self.is_over() {
            self.close_writer();
        }
        sent
    }

    /// Lets go of the writer once the session is over. A thread that writes is not waited for:
    /// it does this itself, once it has let go of the lock.
    fn close_writer(&self) {
        let writer = match self.writer.try_lock() {
            Ok(mut writer) => writer.take(),
            Err(_) => None,
        };
        drop(writer);
    }

    /// Ends the session: what waits is dropped, the searches stop. Waits for nothing.
    fn end(&self) {
        let dropped = {
            let mut work = lock(&self.work);
            self.over.store(true, Ordering::SeqCst);
            std::mem::take(&mut work.waiting)
        };
        self.room.notify_all();
        // (the lock: the thread that looks is not between its test and its wait)
        drop(lock(&self.followed));
        self.ended.notify_all();
        drop(dropped);
        for &search in lock(&self.searches).iter() {
            self.agents.finder.stop(search);
        }
        lock(&self.lookups).stop();
        self.close_writer();
    }

    /// Search `search` was started: it stops with the session.
    pub(super) fn searching(&self, search: TabId) {
        lock(&self.searches).push(search);
        // (it ended meanwhile, maybe without seeing this one)
        if self.is_over() {
            self.agents.finder.stop(search);
        }
    }

    /// Search `search` ended.
    pub(super) fn searched(&self, search: TabId) {
        lock(&self.searches).retain(|s| *s != search);
    }
}

pub(super) fn failed(message: impl Into<String>) -> Reply {
    Reply::Failed {
        message: message.into(),
    }
}
