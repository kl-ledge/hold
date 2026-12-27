//! The real sources, read from Windows by `hold-win`: folders, their sizes, drives, the
//! shell's pictures, the file operations ([`WinOps`]), the previews ([`WinPreview`]), the
//! clipboard ([`WinClip`]), the right-click menu ([`WinMenu`]), and for the search the size
//! and date of its rows ([`WinFacts`]), the name index ([`search_start`]) and its folders
//! ([`WindowsIndexDirs`]), Alt F7's disk ([`WinFind`]) and the doublons' ([`WinDups`]).

#[cfg(test)]
pub(crate) mod bin_sweep;
mod duplicates;
mod extract;
mod finder;
mod index;
mod ops;
mod pack;
mod preview;
mod shell;

pub use duplicates::WinDups;
pub use finder::WinFind;
pub use index::{WindowsIndexDirs, WindowsIndexSource};
pub use ops::WinOps;
pub use preview::WinPreview;
pub use shell::{WinClip, WinMenu};

use std::path::Path;

use hold_core::archive::Place;
use hold_core::drive::{Drive, KnownFolder};
use hold_core::entry::Entry;
use hold_core::listing::{Changed, FolderSize, ListError};
use hold_win::process::{Process, process};

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::drives::DriveSource;
use crate::finder::LateIndex;
use crate::icons::{Done, Job, Painter, Png, Target};
use crate::index::Excluded;
use crate::indexer::{Indexer, Timing};
use crate::lister::DirSource;
use crate::search::{FactSource, SearchService, SearchStart, StartSearch};
use crate::sizes::SizeSource;
use crate::temp::{self, TempDir};
use crate::watcher::{WatchEvent, WatchSource};

/// The folder of all Holds' temporary copies: `%TEMP%\Hold`.
fn temp_root() -> std::path::PathBuf {
    std::env::temp_dir().join("Hold")
}

/// This Hold's folder for its temporary copies.
pub fn temp_dir() -> Arc<TempDir> {
    let me = std::process::id();
    let started = match process(me) {
        Process::Since(t) => t,
        _ => 0,
    };
    TempDir::new(temp_root(), me, started)
}

/// Removes the temporary copies of the Holds that no longer run, on a thread of its own.
pub fn sweep_temp() {
    let lives = |pid, started| match process(pid) {
        Process::Since(t) => t == started,
        Process::Gone => false,
        // (in doubt, they are left)
        Process::Unknown => true,
    };
    let _ = std::thread::Builder::new()
        .name("hold-sweep".into())
        .spawn(move || temp::sweep(&temp_root(), &lives));
}

/// The free bytes of the drive `p` is on, `p` or the nearest folder above it that exists (one
/// not made yet); `None` when the drive cannot say. Blocks on the disk.
pub fn free_at(p: &Path) -> Option<u64> {
    hold_win::drives::space_of(&ops::existing(p)).map(|(free, _)| free)
}

/// The mark of the web of a file received from a server: Windows and its programs hold it to
/// come from the Internet, and ask before running what is in it.
const FROM_A_SERVER: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

/// Marks `file`, received from a server, as come from the Internet
/// ([`Received::mark`](crate::remote_ops::Received)).
///
/// # Errors
///
/// Windows' own: the copy is then not opened.
pub fn mark_from_a_server(file: &Path) -> std::io::Result<()> {
    hold_win::zone::set_zone(file, FROM_A_SERVER)
}

/// Folders read from the disk.
pub struct WinDirs;

impl DirSource for WinDirs {
    fn list(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        self.list_placed(dir, batch, cancelled, &mut |_| {}, on_batch)
    }

    fn list_placed(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        self.list_stepped(dir, batch, cancelled, &mut |_| {}, on_place, on_batch)
    }

    /// On the disk, told as soon as Windows opens the folder: its entries may be slow to come;
    /// on an SMB server, each step on the way.
    fn list_stepped(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_step: &mut dyn FnMut(&'static str),
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        // each new type's registry entries are read here, on the listing's worker, so that
        // the rows' icon keys never read the registry under the state's lock
        let mut types = HashSet::new();
        let mut opened = || on_place(Place::Disk);
        hold_win::listing::list_dir_opened(
            dir,
            batch,
            cancelled,
            on_step,
            &mut opened,
            &mut |entries| {
                learn_types(&entries, &mut types);
                on_batch(entries);
            },
        )
    }
}

/// Reads the registry entries of the types of `entries` that are not in `seen` yet.
pub(crate) fn learn_types(entries: &[Entry], seen: &mut HashSet<Arc<str>>) {
    for e in entries {
        if !e.ext.is_empty() && !seen.contains(&e.ext) {
            hold_win::thumbs::learn_type(&e.ext);
            seen.insert(e.ext.clone());
        }
    }
}

/// Folders watched by Windows (`ReadDirectoryChangesW`), their names read again as the
/// listing reads them.
pub struct WinWatch;

impl WatchSource for WinWatch {
    fn watch(&self, dir: &Path, on_event: Box<dyn Fn(WatchEvent) + Send>) -> Option<Box<dyn Send>> {
        // (Windows tells nothing of a server's shares: Ctrl R reads them again)
        if hold_core::path::server(dir).is_some() {
            return None;
        }
        // (an archive typed as a path, until its listing says what it is: Windows would watch
        // its folder, for changes that are not those of a list)
        if std::fs::metadata(dir).is_ok_and(|m| m.is_file()) {
            return None;
        }
        let watch = hold_win::watch::watch_dir(dir, move |e| {
            on_event(match e {
                hold_win::watch::Event::Names(names) => WatchEvent::Names(names),
                hold_win::watch::Event::Renamed { from, to } => WatchEvent::Renamed { from, to },
                hold_win::watch::Event::Rescan => WatchEvent::Rescan,
            });
        })
        .ok()?;
        Some(Box::new(watch))
    }

    fn stat(&self, dir: &Path, names: &[Arc<str>]) -> Result<Vec<Changed>, ListError> {
        let changed = hold_win::stat::stat_names(dir, names)?;
        // as the listing does: a new type's registry entries read here, off the state's lock
        for c in &changed {
            if let Some(e) = &c.entry
                && !e.ext.is_empty()
            {
                hold_win::thumbs::learn_type(&e.ext);
            }
        }
        Ok(changed)
    }
}

/// The size and date of a search's rows, read as the listing reads an entry.
pub struct WinFacts;

impl FactSource for WinFacts {
    fn facts(&self, path: &Path) -> (Option<u64>, Option<i64>) {
        let (Some(dir), Some(name)) = (
            hold_core::path::parent(path),
            hold_core::path::file_name(path),
        ) else {
            return (None, None);
        };
        let name: Arc<str> = name.into();
        let entry = hold_win::stat::stat_names(&dir, &[name])
            .ok()
            .and_then(|mut changed| changed.pop())
            .and_then(|c| c.entry);
        match entry {
            Some(e) => ((!e.is_dir()).then_some(e.size), Some(e.modified_ms)),
            None => (None, None),
        }
    }
    fn present(&self, path: &Path) -> Option<bool> {
        let (Some(dir), Some(name)) = (
            hold_core::path::parent(path),
            hold_core::path::file_name(path),
        ) else {
            return None;
        };
        crate::search::presence(hold_win::listing::stat_entry(&dir, name), || {
            hold_core::path::root(path).is_some_and(|root| std::fs::metadata(root).is_ok())
        })
    }
}

/// Starts the name index of the drives: the [`Indexer`] on Windows' disks and journals; Alt
/// F7 asks it through `find`, once it runs.
pub fn search_start(find: Arc<LateIndex>) -> StartSearch {
    Box::new(move |start: SearchStart| {
        let indexer = Arc::new(Indexer::start(
            Arc::new(WindowsIndexSource),
            start.sink,
            start.dir,
            start.roots,
            Excluded::from_list(&start.excluded),
            Timing::default(),
        ));
        // an eject or a lock of a drive asks first: the index lets it go (its watcher keeps a
        // handle on it)
        let weak = Arc::downgrade(&indexer);
        hold_win::removal::start(move |letter, done| match weak.upgrade() {
            Some(ix) => ix.release(letter, done),
            None => {
                let _ = done.send(());
            }
        });
        find.set(indexer.clone());
        let service: Arc<dyn SearchService> = indexer;
        service
    })
}

/// Folders walked on the disk for their size, links not followed.
pub struct WinSizes;

impl SizeSource for WinSizes {
    fn size(&self, dir: &Path, cancelled: &dyn Fn() -> bool) -> FolderSize {
        hold_win::dirsize::folder_size(dir, cancelled)
    }
}

/// The drives Windows has, less the hidden ones and the empty card slots, then WSL when it has
/// a distribution.
pub struct WinDrives;

impl DriveSource for WinDrives {
    fn drives(&self) -> Vec<Drive> {
        let mut drives = hold_win::drives::visible_drives();
        if !hold_win::shares::distributions().is_empty() {
            drives.push(Drive::wsl());
        }
        drives
    }

    fn known_folders(&self) -> Vec<KnownFolder> {
        hold_win::known_folders::known_folders()
    }
}

/// The shell's pictures, painted by `hold-win`'s pool: newest first, on worker threads in
/// background mode, each a COM single-threaded apartment; encoded as PNG there too.
pub struct ShellPainter {
    pool: hold_win::thumbs::ThumbPool,
    waiting: Arc<Mutex<HashMap<u64, Done>>>,
    next: AtomicU64,
}

/// How many workers paint thumbnails (one more paints only icons).
const PAINTERS: usize = 3;

impl ShellPainter {
    /// The pool and its workers.
    pub fn new() -> Self {
        let waiting: Arc<Mutex<HashMap<u64, Done>>> = Arc::default();
        let answers = waiting.clone();
        let pool = hold_win::thumbs::ThumbPool::new(PAINTERS, move |r| {
            let done = answers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&r.key);
            if let Some(done) = done {
                done(
                    r.image
                        .and_then(|b| hold_win::thumbs::png(&b))
                        .map(Png::from),
                );
            }
        });
        Self {
            pool,
            waiting,
            next: AtomicU64::new(1),
        }
    }
}

impl Default for ShellPainter {
    fn default() -> Self {
        Self::new()
    }
}

impl Painter for ShellPainter {
    fn paint(&self, job: Job, done: Done) {
        use hold_win::thumbs::{Kind, Request, stand_in};
        let key = self.next.fetch_add(1, Ordering::Relaxed);
        let path = match job.target {
            Target::Type { ext, folder } => stand_in(folder, &ext),
            Target::File(path) => path,
        };
        let kind = if job.thumbnail {
            Kind::Thumbnail
        } else {
            Kind::Icon
        };
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, done);
        self.pool
            .request(Request::new(key, path, (job.width, job.height), kind));
    }

    fn clear(&self) {
        self.pool.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lister::{Lister, ListingSink};
    use hold_core::entry::Filter;
    use hold_core::listing::TabId;
    use hold_core::sort::SortSpec;
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    struct Sink(Mutex<mpsc::Sender<(Vec<String>, bool)>>);

    impl ListingSink for Sink {
        fn place(&self, _: TabId, _: u64, _: hold_core::archive::Place) {}

        fn progress(&self, _: TabId, _: u64, entries: Arc<[Entry]>, order: Arc<[u32]>, done: bool) {
            let names = order
                .iter()
                .map(|&i| entries[i as usize].name.to_string())
                .collect();
            let _ = self.0.lock().unwrap().send((names, done));
        }

        fn failed(&self, _: TabId, _: u64, error: ListError) {
            panic!("{error:?}");
        }
    }

    #[test]
    fn a_real_folder_is_listed_and_sorted_through_the_service() {
        let dir = std::env::temp_dir().join(format!("hold-engine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Zeta")).unwrap();
        for name in ["fichier10.txt", "fichier2.txt", "Alpha.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let (tx, rx) = mpsc::channel();
        let lister = Lister::new(Arc::new(WinDirs));
        lister.start(
            TabId(1),
            1,
            dir.clone(),
            SortSpec::default(),
            Filter::default(),
            Arc::new(Sink(Mutex::new(tx))),
        );
        let names = loop {
            let (names, done) = rx.recv_timeout(Duration::from_secs(10)).expect("listed");
            if done {
                break names;
            }
        };
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            names,
            ["Zeta", "Alpha.txt", "fichier2.txt", "fichier10.txt"]
        );
    }

    #[test]
    fn the_shell_paints_a_type_s_icon_as_png() {
        let painter = ShellPainter::new();
        let (tx, rx) = mpsc::channel();
        painter.paint(
            Job {
                target: Target::Type {
                    ext: "txt".into(),
                    folder: false,
                },
                width: 16,
                height: 16,
                thumbnail: false,
            },
            Box::new(move |png| {
                let _ = tx.send(png);
            }),
        );
        let png = rx
            .recv_timeout(Duration::from_secs(30))
            .unwrap()
            .expect("a picture");
        assert_eq!(&png[1..4], b"PNG");
    }

    #[test]
    fn the_system_drive_is_among_the_drives() {
        assert!(WinDrives.drives().iter().any(|d| d.letter == 'C'));
    }
}
