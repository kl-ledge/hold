//! What an agent looks for longer than a request lasts: a comparison, a search of duplicates. Each
//! goes on, on a thread of its own, under a number the agent follows it by. It ends with its
//! session, or once nobody has followed it for [`IDLE`].

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use hold_core::agents::protocol::{LookupKind, Reply};

use super::compares::Compared;
use super::doubles::Doubles;
use super::read::{Answer, LONGEST, MOST, STOPPED};
use super::session::{BROKEN, Session, lock};
use super::syncs::Synced;

/// How many go on at once for an agent.
const ROOM: usize = 2;

/// How many an agent can still read, those that go on included.
const KEPT: usize = 8;

/// How many threads an agent can have, those told to stop included: a disk that no longer answers
/// keeps its own.
const THREADS: usize = 8;

/// How long one goes on without its agent.
const IDLE: Duration = Duration::from_secs(5 * 60);

/// How often a request that waits looks whether its session is over.
const LOOK: Duration = Duration::from_millis(100);

const GIVEN_UP: &str =
    "Cette recherche a été arrêtée : personne ne la suivait depuis 5 minutes. Recommencez-la.";

/// The lookups of a session, by their number.
#[derive(Default)]
pub(super) struct Lookups {
    last: u64,
    all: Vec<(u64, Arc<Lookup>)>,
    /// Those whose thread may not have ended, forgotten ones too.
    threads: Vec<Weak<Lookup>>,
}

impl Lookups {
    /// Stops them all.
    pub fn stop(&self) {
        for (_, lookup) in &self.all {
            lookup.halt.store(true, Ordering::Relaxed);
        }
    }
}

/// What was found so far.
pub(super) enum Found {
    Compared(Compared),
    Doubles(Doubles),
    Synced(Box<Synced>),
}

impl Found {
    fn about(&self) -> LookupKind {
        match self {
            Found::Compared(_) => LookupKind::Compare,
            Found::Doubles(_) => LookupKind::Duplicates,
            Found::Synced(_) => LookupKind::Sync,
        }
    }

    fn reply(&self, id: u64, running: bool, offset: usize, max: usize) -> Reply {
        match self {
            Found::Compared(c) => Reply::Compared(c.reply(id, running, offset, max)),
            Found::Doubles(d) => Reply::Duplicates(d.reply(id, running, offset, max)),
            Found::Synced(s) => Reply::Sync(Box::new(s.reply(id, running, max))),
        }
    }
}

struct State {
    found: Found,
    /// How it ended.
    over: Option<Result<(), String>>,
    /// Its thread did.
    ended: bool,
    /// How many requests wait for it, and when the last one went.
    waiting: usize,
    asked: Instant,
}

/// One of them, shared by its thread and the requests.
pub(super) struct Lookup {
    /// Told to stop.
    pub halt: AtomicBool,
    state: Mutex<State>,
    told: Condvar,
}

impl Lookup {
    fn new(found: Found) -> Self {
        Self {
            halt: AtomicBool::new(false),
            state: Mutex::new(State {
                found,
                over: None,
                ended: false,
                waiting: 0,
                asked: Instant::now(),
            }),
            told: Condvar::new(),
        }
    }

    /// Whether it is to stop: its thread asks now and then.
    pub fn stopped(&self) -> bool {
        if self.halt.load(Ordering::Relaxed) {
            return true;
        }
        let mut state = lock(&self.state);
        let alone = state.waiting == 0 && state.asked.elapsed() > IDLE;
        if alone {
            state.over = Some(Err(GIVEN_UP.into()));
            self.halt.store(true, Ordering::Relaxed);
        }
        alone
    }

    /// Changes what is found so far.
    pub fn found(&self, change: impl FnOnce(&mut Found)) {
        change(&mut lock(&self.state).found);
    }

    fn end(&self, how: Result<(), String>) {
        let mut state = lock(&self.state);
        state.over.get_or_insert(how);
        state.ended = true;
        drop(state);
        self.told.notify_all();
    }

    fn goes_on(&self) -> bool {
        !self.halt.load(Ordering::Relaxed) && lock(&self.state).over.is_none()
    }
}

/// Starts the lookup `work`, which finds what `found` says, then answers as [`follow`] does. `work`
/// says why nothing can be found.
pub(super) fn start(
    session: &Session,
    found: Found,
    (max, wait_s): (u32, u32),
    work: impl FnOnce(&Lookup) -> Result<(), String> + Send + 'static,
) -> Answer {
    let lookup = Arc::new(Lookup::new(found));
    let id = {
        let mut lookups = lock(&session.lookups);
        let going: Vec<String> = (lookups.all.iter())
            .filter(|(_, l)| l.goes_on())
            .map(|(id, _)| format!("n° {id}"))
            .collect();
        if going.len() >= ROOM {
            return Err(format!(
                "{ROOM} recherches sont déjà en cours ({}) : attendez la fin de l'une, ou arrêtez-la.",
                going.join(", ")
            ));
        }
        let ended = |l: &Lookup| lock(&l.state).ended;
        (lookups.threads).retain(|l| l.upgrade().is_some_and(|l| !ended(&l)));
        if lookups.threads.len() >= THREADS {
            return Err(
                "Trop de recherches arrêtées attendent encore un disque qui ne répond plus.".into(),
            );
        }
        if lookups.all.len() >= KEPT
            && let Some(oldest) = lookups.all.iter().position(|(_, l)| !l.goes_on())
        {
            lookups.all.remove(oldest);
        }
        lookups.last += 1;
        let id = lookups.last;
        lookups.all.push((id, lookup.clone()));
        lookups.threads.push(Arc::downgrade(&lookup));
        id
    };
    // (it ended meanwhile, maybe without seeing this one)
    if session.is_over() {
        return Err(STOPPED.into());
    }
    let its = lookup.clone();
    let started = std::thread::Builder::new()
        .name("hold-agent-lookup".into())
        .spawn(move || {
            let how = catch_unwind(AssertUnwindSafe(|| work(&its)));
            its.end(how.unwrap_or_else(|_| Err(BROKEN.into())));
        });
    if started.is_err() {
        lock(&session.lookups).all.retain(|(i, _)| *i != id);
        return Err(BROKEN.into());
    }
    answer(session, id, &lookup, 0, (max, wait_s))
}

/// The lookup `id` of the session, which is about `about`.
pub(super) fn its(session: &Session, id: u64, about: LookupKind) -> Result<Arc<Lookup>, String> {
    let lookups = lock(&session.lookups);
    let found = lookups.all.iter().find(|(i, _)| *i == id);
    let lookup = found.map(|(_, l)| l.clone());
    lookup
        .filter(|l| lock(&l.state).found.about() == about)
        .ok_or_else(|| {
            format!("Aucune recherche n° {id} ici : elle a été oubliée, ou un autre outil l'a commencée.")
        })
}

/// What lookup `id` found from `offset` on, `max` at most, once it is over or after `wait_s`
/// seconds.
pub(super) fn follow(
    session: &Session,
    id: u64,
    about: LookupKind,
    offset: u32,
    (max, wait_s): (u32, u32),
) -> Answer {
    let lookup = its(session, id, about)?;
    answer(session, id, &lookup, offset, (max, wait_s))
}

/// Stops lookup `id`, and forgets it.
pub(super) fn stop(session: &Session, id: u64, about: LookupKind) -> Answer {
    its(session, id, about)?.halt.store(true, Ordering::Relaxed);
    lock(&session.lookups).all.retain(|(i, _)| *i != id);
    Ok(Reply::Done)
}

fn answer(
    session: &Session,
    id: u64,
    lookup: &Lookup,
    offset: u32,
    (max, wait_s): (u32, u32),
) -> Answer {
    let until = Instant::now() + Duration::from_secs(wait_s.min(LONGEST).into());
    let mut state = lock(&lookup.state);
    state.waiting += 1;
    let halted = || session.is_over() || lookup.halt.load(Ordering::Relaxed);
    while state.over.is_none() && !halted() && Instant::now() < until {
        let left = until.saturating_duration_since(Instant::now()).min(LOOK);
        let waited = lookup.told.wait_timeout(state, left);
        state = waited.unwrap_or_else(|e| e.into_inner()).0;
    }
    state.waiting -= 1;
    state.asked = Instant::now();
    match &state.over {
        Some(Err(why)) => Err(why.clone()),
        None if halted() => Err(STOPPED.into()),
        over => {
            let max = max.clamp(1, MOST) as usize;
            Ok(state.found.reply(id, over.is_none(), offset as usize, max))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_nobody_follows_stops_and_says_so() {
        let lookup = Lookup::new(Found::Compared(Compared::default()));
        assert!(!lookup.stopped());
        let Some(before) = Instant::now().checked_sub(IDLE + Duration::from_secs(1)) else {
            return;
        };
        lock(&lookup.state).asked = before;
        // (a request that waits is somebody)
        lock(&lookup.state).waiting = 1;
        assert!(!lookup.stopped());
        lock(&lookup.state).waiting = 0;
        assert!(lookup.stopped() && !lookup.goes_on());
        lookup.end(Ok(()));
        assert_eq!(lock(&lookup.state).over, Some(Err(GIVEN_UP.into())));
    }
}
