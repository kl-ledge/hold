// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/watch.rs at 00303a5, adapted for Hold.

//! The watch service: one watch per tab of the panes shown, set and dropped as the state asks
//! ([`Watcher::set`] with [`Core::watches`](hold_core::state::Core::watches)). Each watch runs
//! on a thread of its own: it groups a burst of notifications into one packet (at most
//! [`QUIET`] of quiet, and at least every [`MAX_WAIT`] during a burst that never pauses), reads
//! the names changed again ([`WatchSource::stat`]) there, off the state's lock, and hands the
//! packet to the state with the tab's epoch, which drops it if the tab has left the folder.
//!
//! Adapted for Hold: rustyfiles groups a burst in `rf-win`; here the grouping is apart from
//! Windows ([`WatchSource`]), so that it runs in the Linux tests with a fake source, and a
//! packet carries the names read again rather than the names alone.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hold_core::listing::{Changed, Changes, ListError, MAX_CHANGED_NAMES, TabId};
use hold_core::state::WatchJob;

/// A packet goes once the folder has been quiet this long.
pub const QUIET: Duration = Duration::from_millis(150);

/// During a burst that never pauses, a packet goes at least this often, so that the list never
/// falls behind for long.
pub const MAX_WAIT: Duration = Duration::from_millis(750);

/// How long [`Watcher::set`] waits for its new watches to be in place, so that a change made
/// right after a listing starts is not missed; a slow one (a network share) goes on being set
/// meanwhile.
const ARM_WAIT: Duration = Duration::from_millis(100);

/// One change notification of a watched folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
    /// Names directly in the folder that were added, removed, renamed from or to, or changed.
    Names(Vec<String>),
    /// An item was renamed from `from` to `to` (both names also come in
    /// [`WatchEvent::Names`]).
    Renamed {
        /// The old name.
        from: String,
        /// The new name.
        to: String,
    },
    /// The names cannot be told: the folder is to be listed again.
    Rescan,
}

/// Where folders are watched and their names read again: Windows (`hold-win`), a fake in
/// tests.
pub trait WatchSource: Send + Sync + 'static {
    /// Watches `dir`, without its subfolders, calling `on_event` with each notification (from
    /// any thread) as long as the handle returned lives. `None` for a folder that cannot be
    /// watched (some network shares, virtual folders): it is then not, silently. May block:
    /// called on the watch's own thread.
    fn watch(&self, dir: &Path, on_event: Box<dyn Fn(WatchEvent) + Send>) -> Option<Box<dyn Send>>;

    /// Each of `names` in `dir`, as the listing reads it, or gone.
    ///
    /// # Errors
    ///
    /// When a name cannot be told (the folder gone, access refused): the folder is listed
    /// again.
    fn stat(&self, dir: &Path, names: &[Arc<str>]) -> Result<Vec<Changed>, ListError>;
}

/// Where the packets go: the state, in the app. Called on a watch's thread; it must not call
/// the service back (the hub queues an intent).
pub trait WatchSink: Send + Sync {
    /// A packet of `tab`'s folder, watched at `epoch`.
    fn changes(&self, tab: TabId, epoch: u64, changes: Changes);
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a watch's thread is told.
enum Msg {
    Event(WatchEvent),
    Stop,
}

/// A tab's watch.
struct Watch {
    dir: PathBuf,
    /// The tab's epoch for this folder: packets carry it as it is when they go.
    epoch: Arc<AtomicU64>,
    /// Tells the thread to stop (it drops the source's handle then).
    tell: Sender<Msg>,
}

impl Watch {
    fn stop(&self) {
        let _ = self.tell.send(Msg::Stop);
    }
}

/// The watch service.
pub struct Watcher {
    source: Arc<dyn WatchSource>,
    sink: Arc<dyn WatchSink>,
    quiet: Duration,
    max_wait: Duration,
    watches: Mutex<HashMap<TabId, Watch>>,
}

impl Watcher {
    /// A service watching with `source`, its packets to `sink`, with [`QUIET`] and
    /// [`MAX_WAIT`].
    pub fn new(source: Arc<dyn WatchSource>, sink: Arc<dyn WatchSink>) -> Self {
        Self::with_timing(source, sink, QUIET, MAX_WAIT)
    }

    /// The same, a packet going after `quiet`, and at least every `max_wait`.
    pub fn with_timing(
        source: Arc<dyn WatchSource>,
        sink: Arc<dyn WatchSink>,
        quiet: Duration,
        max_wait: Duration,
    ) -> Self {
        Self {
            source,
            sink,
            quiet,
            max_wait,
            watches: Mutex::default(),
        }
    }

    /// Watches the folders of `wanted` and no other: a tab's watch on the same folder stays
    /// (its epoch follows), on another folder it is replaced, a tab no longer in `wanted` has
    /// its watch dropped. Waits [`ARM_WAIT`] at most for the new watches to be in place.
    pub fn set(&self, wanted: &[WatchJob]) {
        let mut armed = Vec::new();
        {
            let mut watches = lock(&self.watches);
            watches.retain(|tab, w| {
                let keep = wanted
                    .iter()
                    .any(|j| j.tab == *tab && hold_core::path::same(&j.dir, &w.dir));
                if !keep {
                    w.stop();
                }
                keep
            });
            for job in wanted {
                if let Some(w) = watches.get(&job.tab) {
                    w.epoch.store(job.epoch, Ordering::SeqCst);
                    continue;
                }
                let (watch, ready) = self.spawn(job);
                watches.insert(job.tab, watch);
                armed.push(ready);
            }
        }
        let until = Instant::now() + ARM_WAIT;
        for ready in armed {
            let _ = ready.recv_timeout(until.saturating_duration_since(Instant::now()));
        }
    }

    /// How many tabs are watched (those that could not be included).
    pub fn len(&self) -> usize {
        lock(&self.watches).len()
    }

    /// Whether no tab is watched.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Starts `job`'s watch on a `hold-watch` thread; the receiver hears once it is in place
    /// (or could not be).
    fn spawn(&self, job: &WatchJob) -> (Watch, Receiver<()>) {
        let (tell, rx) = mpsc::channel::<Msg>();
        let (armed, ready) = mpsc::channel::<()>();
        let epoch = Arc::new(AtomicU64::new(job.epoch));
        let watch = Watch {
            dir: job.dir.clone(),
            epoch: epoch.clone(),
            tell: tell.clone(),
        };
        let source = self.source.clone();
        let sink = self.sink.clone();
        let (tab, dir, quiet, max_wait) = (job.tab, job.dir.clone(), self.quiet, self.max_wait);
        let _ = std::thread::Builder::new()
            .name("hold-watch".into())
            .spawn(move || {
                let events = tell;
                let handle = source.watch(
                    &dir,
                    Box::new(move |e| {
                        let _ = events.send(Msg::Event(e));
                    }),
                );
                let _ = armed.send(());
                // a folder that cannot be watched is not, without a word: Ctrl R reads it
                let Some(_handle) = handle else {
                    return;
                };
                while let Some(packet) = next_packet(&rx, quiet, max_wait) {
                    let changes = if packet.rescan {
                        Changes::Rescan
                    } else {
                        match source.stat(&dir, &packet.names) {
                            Ok(changed) => Changes::Names {
                                changed,
                                renamed: packet.renamed,
                            },
                            Err(_) => Changes::Rescan,
                        }
                    };
                    sink.changes(tab, epoch.load(Ordering::SeqCst), changes);
                }
            });
        (watch, ready)
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        for w in lock(&self.watches).values() {
            w.stop();
        }
    }
}

/// The notifications of one burst.
#[derive(Debug, Default)]
struct Packet {
    names: Vec<Arc<str>>,
    seen: HashSet<String>,
    renamed: Vec<(Arc<str>, Arc<str>)>,
    rescan: bool,
}

impl Packet {
    fn take(&mut self, event: WatchEvent) {
        if self.rescan {
            return;
        }
        match event {
            WatchEvent::Rescan => self.rescan = true,
            WatchEvent::Names(names) => {
                for n in names {
                    if self.seen.insert(n.clone()) {
                        self.names.push(n.into());
                    }
                }
                if self.names.len() > MAX_CHANGED_NAMES {
                    self.rescan = true;
                }
            }
            WatchEvent::Renamed { from, to } => self.renamed.push((from.into(), to.into())),
        }
        if self.rescan {
            self.names.clear();
            self.renamed.clear();
        }
    }
}

/// The next packet: waits for a first notification, then swallows the burst until `quiet` goes
/// by without one, but not for longer than `max_wait`. `None` once the watch stops.
fn next_packet(rx: &Receiver<Msg>, quiet: Duration, max_wait: Duration) -> Option<Packet> {
    let Ok(Msg::Event(first)) = rx.recv() else {
        return None;
    };
    let mut packet = Packet::default();
    packet.take(first);
    let burst = Instant::now();
    loop {
        let left = max_wait.saturating_sub(burst.elapsed());
        if left.is_zero() {
            break;
        }
        match rx.recv_timeout(quiet.min(left)) {
            Ok(Msg::Event(e)) => packet.take(e),
            Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => break,
        }
    }
    Some(packet)
}

#[cfg(test)]
mod tests;
