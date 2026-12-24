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

use hold_core::agents::protocol::{
    Frame, Hello, PROTOCOL, Reply, Request, Welcome, read_frame, write_frame,
};
use hold_core::listing::TabId;
use hold_core::state::AgentId;

use super::{Agents, Wire, read};

/// How many requests of a session are carried out at once; more wait their turn.
pub(super) const RUNNING: usize = 8;

/// How many requests of a session may wait; past it, no more are read.
const WAITING: usize = 64;

/// The longest name of a client, in characters.
const NAME: usize = 64;

const TOO_LONG: &str = "La réponse est trop longue : demandez moins d'éléments.";
pub(super) const BROKEN: &str = "Une erreur interne de Hold a interrompu cette demande.";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a session's threads share.
pub(super) struct Session {
    pub agents: Arc<Agents>,
    /// The session ended: nothing is started or written any more, and what runs gives up.
    pub over: AtomicBool,
    /// Held while a whole frame is written; `None` once closed.
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    work: Mutex<Work>,
    /// Told when a request leaves `work.waiting`, and at the end.
    room: Condvar,
    /// The searches under way in [`Agents::finder`].
    searches: Mutex<Vec<TabId>>,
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
    fn new(agents: &'a Agents, client: String) -> Self {
        agents.count.fetch_add(1, Ordering::SeqCst);
        let joined = move |core: &mut hold_core::state::Core| {
            (core.agent_joined(&client), Default::default())
        };
        let id = agents.hub.intent_wait(joined);
        Self { agents, id }
    }
}

impl Drop for Connected<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            self.agents.hub.intent(move |core| core.agent_left(id));
        }
        self.agents.count.fetch_sub(1, Ordering::SeqCst);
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
    let _connected = Connected::new(agents, client_name(&hello.client));
    if write_frame(&mut writer, &Welcome::Ready { protocol: PROTOCOL }).is_err() {
        return;
    }
    let session = Arc::new(Session {
        agents: agents.clone(),
        over: AtomicBool::new(false),
        writer: Mutex::new(Some(writer)),
        work: Mutex::default(),
        room: Condvar::new(),
        searches: Mutex::default(),
    });
    let _ending = Ending(session.clone());
    session.read(reader);
}

/// The name a client gives itself, fit to be shown to the person: on one line, [`NAME`]
/// characters at most, never empty.
fn client_name(given: &str) -> String {
    let shown: String = given.chars().filter(|c| !c.is_control()).collect();
    let name: String = shown.trim().chars().take(NAME).collect();
    match name.trim_end() {
        "" => "agent".into(),
        name => name.into(),
    }
}

fn other_protocol(theirs: u32) -> String {
    format!(
        "Ce programme et Hold ne sont pas de la même version (protocole {theirs}, {PROTOCOL} attendu) : mettez Hold à jour, puis relancez l'agent."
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
    fn carry_out(&self, frame: Frame<Request>) {
        let mut next = Some(frame);
        while let Some(Frame { id, body }) = next {
            let answer = catch_unwind(AssertUnwindSafe(|| read::answer(self, body)));
            self.reply(id, answer.unwrap_or_else(|_| failed(BROKEN)));
            next = self.next();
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
        drop(dropped);
        for &search in lock(&self.searches).iter() {
            self.agents.finder.stop(search);
        }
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
