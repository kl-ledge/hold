//! What agents ask of Hold, answered beside the window: each connection ([`Wire`]) is a session
//! with threads of its own, and what it reads goes through none of the services the panes, Ctrl F
//! and Alt F7 use, so that nothing the person started is stopped or replaced. Its operations go in
//! the person's queue. Only [`Request::Show`](hold_core::agents::protocol::Request::Show) and
//! `ShowOperation` change what the window shows.
//!
//! The state is reached through a [`HubHandle`], its lock held only to read memory; the disk is
//! read on the requests' threads.

mod compares;
mod doubles;
pub mod idle;
mod lookups;
mod ops;
mod read;
mod renames;
mod session;
mod sizes;
pub(crate) mod syncs;
mod tags;
#[cfg(test)]
mod tests;

pub(crate) use ops::still_there;

use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hold_core::listing::TabId;

use crate::duplicates::DupSource;
use crate::finder::{FindIndex, FindSource, Finder};
use crate::hub::HubHandle;
use crate::lister::DirSource;
use crate::ops::OpSource;

/// A client's connection.
pub trait Wire: Send + 'static {
    /// Its two directions, used by different threads. The session drops the reader as it ends:
    /// the connection must then close both ways, so that a write the client does not read fails
    /// instead of waiting for ever.
    ///
    /// # Errors
    ///
    /// The connection is dropped.
    #[allow(clippy::type_complexity)]
    fn split(self: Box<Self>) -> io::Result<(Box<dyn BufRead + Send>, Box<dyn Write + Send>)>;
}

/// Where the agents' answers come from.
pub struct AgentSources {
    /// The folders and the archives: the hub's own source.
    pub dirs: Arc<dyn DirSource>,
    /// The name index.
    pub index: Arc<dyn FindIndex>,
    /// Where the advanced searches read the disk.
    pub find: Arc<dyn FindSource>,
    /// What carries the operations out, the hub's own: asked here what is on the disk and what the
    /// recycle bin takes.
    pub ops: Arc<dyn OpSource>,
    /// Where the files compared are read, and what they are is told without opening them.
    pub dups: Arc<dyn DupSource>,
    /// Brings the window to the front. Called on a request's thread.
    pub front: Arc<dyn Fn() + Send + Sync>,
}

/// Who is in, and whether others may come: one lock for both, so that no agent comes between the
/// look that finds nobody and the door that shuts.
#[derive(Default)]
struct Door {
    /// How many agents are connected.
    count: usize,
    shut: bool,
}

/// The agents' service.
pub struct Agents {
    hub: HubHandle,
    sources: AgentSources,
    /// The agents' advanced searches, apart from the person's.
    finder: Finder,
    /// The next search's number in `finder`, where a search belongs to a tab.
    next_search: AtomicU64,
    door: Mutex<Door>,
    /// A test's: looking at an operation panics.
    #[cfg(test)]
    breaks: std::sync::atomic::AtomicBool,
}

impl Agents {
    /// A service over the state of `hub`, without a session yet.
    pub fn new(hub: HubHandle, sources: AgentSources) -> Arc<Self> {
        Arc::new(Self {
            hub,
            finder: Finder::new(sources.find.clone(), sources.index.clone()),
            sources,
            next_search: AtomicU64::new(u64::MAX / 2),
            door: Mutex::default(),
            #[cfg(test)]
            breaks: Default::default(),
        })
    }

    /// Answers the client of `wire` on a thread of its own, until it leaves. Returns at once.
    pub fn serve(self: &Arc<Self>, wire: Box<dyn Wire>) {
        let agents = self.clone();
        // (no thread: the connection goes with what it was given)
        let _ = std::thread::Builder::new()
            .name("hold-agent".into())
            .spawn(move || session::run(&agents, wire));
    }

    /// How many agents are connected.
    pub fn count(&self) -> usize {
        self.door().count
    }

    /// Shuts the door if no agent is connected, and says whether it did. From then on a client that
    /// greets is turned away without a welcome: none of its requests was sent, and it can call the
    /// next Hold.
    pub fn shut_if_none(&self) -> bool {
        let mut door = self.door();
        door.shut |= door.count == 0;
        door.shut
    }

    /// Lets agents in again after [`shut_if_none`](Self::shut_if_none).
    pub fn open_again(&self) {
        self.door().shut = false;
    }

    fn door(&self) -> MutexGuard<'_, Door> {
        self.door.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn new_search(&self) -> TabId {
        TabId(self.next_search.fetch_add(1, Ordering::Relaxed))
    }
}
