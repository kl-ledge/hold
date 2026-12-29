//! The service over pipes in memory, with a real hub and fake sources. Every wait is bounded by
//! [`LONG`], which no test reaches.

use std::io::{self, BufRead, BufReader, PipeReader, PipeWriter, Read, Write, pipe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use hold_core::agents::protocol::{
    FilesReply, FolderReply, Frame, Hello, Item, MAX_FRAME, NamesReply, NewName, NewNames, OnClash,
    OperationReply, PROTOCOL, Renaming, Reply, Request, SizesReply, TaggedItem, Welcome,
    read_frame, write_frame,
};
use hold_core::archive::{ArchiveFault, ArchivePlace, Place};
use hold_core::drive::{Drive, DriveKind};
use hold_core::entry::{Entry, EntryKind, attrs};
use hold_core::keymap::Action;
use hold_core::listing::{FolderSize, ListError};
use hold_core::messages::OpenFailure;
use hold_core::multi_rename::RenameMask;
use hold_core::ops::queue::Lanes;
use hold_core::ops::{
    Done, Failure, Member as Packed, Mode, OnConflict, OpId, Outcome, Source, Stamp, Tested, Work,
};
use hold_core::search::{Advanced, ContentRule, DateRule, Hit, Places, Query, Rank, RootState};
use hold_core::settings::Settings;
use hold_core::snapshot::{ListingState, Snapshot};
use hold_core::sort::{SortDir, SortKey, SortSpec};
use hold_core::state::{
    AccountJob, AgentOpState, Conflict, ConnectError, Core, Effects, Env, Facts, IndexRoots,
    SearchJob,
};
use hold_core::tags::TagColor;
use hold_core::whats_new::{Notes, Origin};

use super::{AgentSources, Agents, Wire, session};
use crate::finder::{FindIndex, FindSkip, FindSource, LateIndex, Member};
use crate::hub::{FRAME, Hub, HubConfig, HubHandle, Outside, SearchConfig};
use crate::lister::DirSource;
use crate::ops::{BinRefusal, Looked, OpCtl, OpSource};
use crate::search::{SearchService, SearchStart};
use crate::sizes::SizeSource;

mod acts;
mod looks;
#[cfg(windows)]
mod on_disk;

const LONG: Duration = Duration::from_secs(20);

/// How long the start of a recycle may take: Hold reads all the bin first (`not_for_bin`), and a
/// bin of thousands of items on a busy machine took more than [`LONG`].
const BIN_READ: Duration = Duration::from_secs(120);

#[track_caller]
fn until(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + LONG;
    while !ok() {
        assert!(Instant::now() < end, "never came: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Holds the threads that pass until it opens; it opens as the test ends.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
    /// How many wait now, and the most there were.
    waiting: AtomicUsize,
    most: AtomicUsize,
}

impl Gate {
    fn pass(&self) {
        let now = self.waiting.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        let open = self.open.lock().unwrap();
        drop(self.opened.wait_timeout_while(open, LONG, |open| !*open));
        self.waiting.fetch_sub(1, Ordering::SeqCst);
    }

    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }

    fn waiting(&self) -> usize {
        self.waiting.load(Ordering::SeqCst)
    }
}

/// [`by_way`], in lower case, a clone's as its original's: what the numbers are made of.
fn numbered(path: &Path) -> String {
    let real = by_way(&path.to_string_lossy()).to_lowercase();
    match real.strip_prefix(r"f:\") {
        Some(inner) => format!(r"d:\{inner}"),
        None => real,
    }
}

type Behave = dyn Fn(&Work, &OpCtl) -> Outcome + Send + Sync;

/// The folders, the index, the disk the searches walk, and what carries the operations out.
#[derive(Default)]
struct Fake {
    gate: Gate,
    /// How many searches of the index saw their session end.
    cancelled: AtomicUsize,
    /// The operations carried out, in the order they began.
    works: Mutex<Vec<Work>>,
    /// What carrying one out does; nothing without it.
    behave: Mutex<Option<Arc<Behave>>>,
}

/// What is on the disk for the operations, by its path in lower case; true for a folder.
const DISK: &[(&str, bool)] = &[
    (r"d:\", true),
    (r"d:\x", true),
    (r"d:\x\a.txt", false),
    (r"d:\x\b.txt", false),
    (r"d:\x\gros.bin", false),
    (r"d:\x\sous", true),
    (r"d:\x\sous\c.txt", false),
    (r"d:\x\sans-numero", true),
    (r"d:\x\docs.zip", false),
    (r"d:\x\secret.zip", false),
    (r"d:\x\nuage.zip", false),
    (r"d:\x\sous\fond", true),
    (r"d:\x\rapport long.txt", false),
    (r"d:\x\lien", true),
    (r"d:\grand", true),
    (r"d:\sans fin", true),
    (r"d:\refusé", true),
    (r"d:\finales", true),
    (r"d:\gauche", true),
    (r"d:\droite", true),
    (r"d:\lent", true),
    (r"d:\doubles", true),
    (r"d:\gauche\sous", true),
    (r"d:\copie", true),
    (r"d:\pleine", true),
    (r"d:\refus", true),
    (r"\\nas\part\copie", true),
    (r"\\wsl.localhost\ubuntu\cible", true),
    (r"e:\", true),
    (r"e:\y", true),
    (r"e:\y\photos.zip", false),
    (r"e:\y\neuf.txt", false),
    (r"\\nas\part", true),
    (r"\\nas\part\y", true),
    (r"\\nas\part\y\f.txt", false),
    (r"\\wsl.localhost\ubuntu\h", true),
    (r"\\wsl.localhost\ubuntu\h\a", false),
    (r"\\wsl.localhost\ubuntu\h\b", false),
    (r"\\wsl.localhost\ubuntu\mnt", true),
    (r"\\wsl.localhost\ubuntu\mnt\c", true),
    (r"\\wsl.localhost\ubuntu\mnt\c\f.txt", false),
];

/// Other ways to the same folders: `subst S: D:\X`, the junction `D:\Vers` to it and
/// `D:\x\lien` to `D:\grand`, a drive on a distribution, a share of this PC, a short name.
const WAYS: &[(&str, &str)] = &[
    (r"s:\", r"D:\X\"),
    (r"d:\vers\", r"D:\X\"),
    (r"d:\x\lien\", r"D:\grand\"),
    (r"u:\", r"\\wsl$\Ubuntu\"),
    (r"\\wsl$\ubuntu\", r"\\wsl$\Ubuntu\"),
    (r"\\pc\d$\", r"D:\"),
    (r"d:\x\rappor~1.txt\", r"D:\x\Rapport long.txt\"),
];

/// `path` once gone through [`WAYS`].
///
/// `F:` is a clone of `D:`, sector by sector: other files, under the same numbers.
fn by_way(path: &str) -> String {
    let mut at = format!("{}\\", path.trim_end_matches('\\'));
    for (way, to) in WAYS {
        let lower = at.to_lowercase();
        if lower.starts_with(way) {
            at = format!("{to}{}", &at[way.len()..]);
        }
    }
    match at.len() {
        3 => at,
        n => at[..n - 1].to_string(),
    }
}

/// The recycle bin takes neither what is on the network nor `gros.bin`; nothing tells
/// `sans-numero` from another folder; `D:\x\interdit` cannot be looked at.
impl OpSource for Fake {
    fn lanes(&self, _: &[PathBuf]) -> Lanes {
        Lanes::default()
    }

    fn run(&self, work: &Work, ctl: &OpCtl) -> Outcome {
        self.works.lock().unwrap().push(work.clone());
        let behave = self.behave.lock().unwrap().clone();
        behave.map_or_else(Outcome::default, |behave| behave(work, ctl))
    }

    fn bin_refused(&self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let refuses = |p: &&PathBuf| {
            let p = p.to_string_lossy();
            p.starts_with(r"\\") || p.ends_with("gros.bin")
        };
        paths.iter().filter(refuses).cloned().collect()
    }

    /// `D:\grand` and `E:\y` hold, each, more than half of the room left in the bin; `D:\x\sous`
    /// does not read, and `D:\x\sous\fond` is measured until the gate opens.
    fn not_for_bin(
        &self,
        paths: &[PathBuf],
        stop: &dyn Fn() -> bool,
    ) -> Vec<(PathBuf, BinRefusal)> {
        let is = |p: &Path, names: &[&str]| names.iter().any(|n| p == Path::new(n));
        if paths.iter().any(|p| is(p, &[r"D:\x\sous\fond"])) {
            self.gate.waiting.fetch_add(1, Ordering::SeqCst);
            let begun = Instant::now();
            while !stop() && !*self.gate.open.lock().unwrap() && begun.elapsed() < LONG {
                std::thread::sleep(Duration::from_millis(2));
            }
            self.gate.waiting.fetch_sub(1, Ordering::SeqCst);
        }
        let big = |p: &&PathBuf| is(p, &[r"D:\grand", r"E:\y"]);
        let full = paths.iter().filter(big).count() > 1;
        let why = |p: &PathBuf| match () {
            () if !self.bin_refused(std::slice::from_ref(p)).is_empty() => Some(BinRefusal::Never),
            () if full && big(&p) => Some(BinRefusal::NoRoom),
            () if is(p, &[r"D:\x\sous"]) => Some(BinRefusal::Unmeasured),
            () if p.starts_with(r"D:\pleine") || p.to_string_lossy().starts_with(r"D:\pleine\") => {
                Some(BinRefusal::NoRoom)
            }
            () => None,
        };
        (paths.iter())
            .filter_map(|p| Some((p.clone(), why(p)?)))
            .collect()
    }

    fn identity(&self, path: &Path) -> Option<Stamp> {
        let dir = self.look(path).ok()?.is_dir;
        let real = numbered(path);
        let number = real
            .bytes()
            .fold(7, |n, b| (n * 31 + u128::from(b)) & 0xFFFF_FFFF);
        (!real.ends_with("sans-numero")).then_some(Stamp {
            dir,
            size: 1,
            modified_ms: 1,
            id: Some(number),
        })
    }

    fn settled(&self, path: &Path) -> Option<PathBuf> {
        let real = by_way(&path.to_string_lossy());
        // (the disk does not say it for a share: only its number tells)
        let share = path.starts_with(r"\\pc") || path.to_string_lossy().starts_with(r"\\pc");
        (!share).then(|| real.into())
    }

    fn look(&self, path: &Path) -> Result<Looked, ListError> {
        // (neither the window's thread nor the state's)
        let thread = std::thread::current();
        let asks = ["hold-agent-ask", "hold-agent-sizes", "hold-agent-lookup"].map(Some);
        assert!(asks.contains(&thread.name()), "{thread:?}");
        if path == Path::new(r"D:\mort") {
            self.gate.pass();
        }
        if path == Path::new(r"D:\x\interdit") {
            return Err(ListError::AccessDenied);
        }
        let real = by_way(&path.to_string_lossy());
        let known = numbered(path).replace("wsl$", "wsl.localhost");
        let there = DISK.iter().find(|(p, _)| *p == known);
        let (_, is_dir) = *there.ok_or(ListError::NotFound)?;
        // (the link itself, by the way that leads to it)
        let up = hold_core::path::parent(path).and_then(|up| self.settled(&up));
        let name = hold_core::path::file_name(path).unwrap_or_default();
        let real = match up {
            None => path.to_path_buf(),
            Some(_) if name.contains('~') => real.into(),
            Some(up) => hold_core::path::join(&up, name),
        };
        Ok(Looked { is_dir, real })
    }

    fn name_taken(&self, path: &Path) -> Option<String> {
        let name = hold_core::path::file_name(path)?.to_string();
        self.look(path).ok().map(|_| name)
    }
}

fn file(name: &str, size: u64) -> Entry {
    Entry::new(name, EntryKind::File, size, 1000, 0)
}

fn dir(name: &str) -> Entry {
    Entry::new(name, EntryKind::Dir, 0, 1000, attrs::DIRECTORY)
}

/// `D:\x` has two files and `sous`; `D:\grand` 250 files; `D:\long` 1000 whose names make a
/// reply no pipe holds, `D:\enorme` one no frame does; `D:\x\docs.zip\2024` is in an archive.
impl DirSource for Fake {
    fn list(
        &self,
        dir_path: &Path,
        _batch: usize,
        _cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        // (what the comparison joins, on Linux)
        let entries = match dir_path.to_string_lossy().replace('/', r"\").as_str() {
            r"D:\gauche" => looks::left(),
            r"D:\droite" => looks::right(),
            r"D:\copie" => vec![file("pareil.txt", 1)],
            r"D:\pleine" => vec![file("neuf.txt", 1)],
            r"D:\refus" => vec![dir("fermé")],
            r"\\nas\part\copie" => vec![file("neuf.txt", 1), file("trop.txt", 1)],
            r"\\wsl.localhost\Ubuntu\cible" => vec![dir("SOUS")],
            r"\\wsl.localhost\Ubuntu\cible\SOUS" => Vec::new(),
            r"D:\gauche\sous" => vec![file("c.txt", 1), file("d.txt", 1)],
            r"D:\droite\sous" => vec![file("c.txt", 1)],
            r"D:\lent" => {
                self.gate.pass();
                Vec::new()
            }
            r"D:\x" => vec![file("b.txt", 2), dir("sous"), file("a.txt", 1)],
            r"D:\caché" => vec![
                Entry::new("c.txt", EntryKind::File, 1, 0, 0x2),
                Entry::new("s.txt", EntryKind::File, 1, 0, 0x4),
                Entry::new("v.txt", EntryKind::File, 1, 0, 0x20),
            ],
            r"D:\grand" => (0..250).map(|i| file(&format!("f{i:03}"), i)).collect(),
            r"D:\long" => (0..1000)
                .map(|i| file(&format!("{i}{}", "l".repeat(200)), 0))
                .collect(),
            r"D:\enorme" => vec![file(&"l".repeat(MAX_FRAME), 0)],
            r"D:\x\docs.zip" => vec![dir("2024"), file("lisez.txt", 3)],
            r"D:\x\docs.zip\2024" => vec![file("facture.pdf", 42), file("reçu.pdf", 7)],
            r"D:\x\secret.zip" => {
                return Err(ListError::Archive(ArchiveFault::PasswordNeeded));
            }
            r"\\wsl.localhost\Ubuntu\h" | r"U:\h" => vec![file("a", 1), file("A", 1), file("b", 1)],
            r"D:\finales" => vec![file("b.txt", 1), file("notes.", 1)],
            r"D:\panique" => panic!("on purpose"),
            _ => return Err(ListError::NotFound),
        };
        let n = entries.len();
        for some in entries.chunks(100) {
            on_batch(some.to_vec());
        }
        Ok(n)
    }

    fn list_placed(
        &self,
        dir_path: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        for archive in [r"D:\x\docs.zip", r"D:\x\secret.zip"] {
            if let Some(inner) = hold_core::path::below(Path::new(archive), dir_path) {
                on_place(Place::Archive(ArchivePlace {
                    file: archive.into(),
                    inner,
                    kind: "zip".into(),
                    editable: true,
                }));
            }
        }
        DirSource::list(self, dir_path, batch, cancelled, on_batch)
    }
}

/// `rapport` finds five files and a folder on `D:`; `bloque` waits at the gate; `attend` waits
/// for its session to end. Only `D:` is indexed, but for
/// `D:\exclu` and `D:\sans fin`.
impl FindIndex for Fake {
    fn find(
        &self,
        query: &Query,
        under: Option<&Path>,
        _hidden: bool,
        _folders: bool,
        max: usize,
        cancel: &AtomicBool,
    ) -> Option<Vec<Hit>> {
        if *query == Query::parse("bloque") {
            self.gate.pass();
        }
        if *query == Query::parse("attend") {
            self.gate.waiting.fetch_add(1, Ordering::SeqCst);
            let end = Instant::now() + LONG;
            while !cancel.load(Ordering::SeqCst) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(2));
            }
            self.gate.waiting.fetch_sub(1, Ordering::SeqCst);
            if cancel.load(Ordering::SeqCst) {
                self.cancelled.fetch_add(1, Ordering::SeqCst);
            }
            return None;
        }
        if under.is_some_and(|u| {
            let u = u.to_string_lossy();
            !u.starts_with("D:") || [r"D:\exclu", r"D:\sans fin"].contains(&&*u)
        }) {
            return None;
        }
        if *query != Query::parse("rapport") {
            return Some(Vec::new());
        }
        let hit = |path: String, is_dir| Hit {
            rank: Rank::default(),
            path: PathBuf::from(path),
            is_dir,
            attrs: 0,
        };
        let mut hits = vec![hit(r"D:\x\rapport".into(), true)];
        hits.extend((1..=5).map(|i| hit(format!(r"D:\x\rapport {i}.pdf"), false)));
        hits.truncate(max);
        Some(hits)
    }
}

/// `D:\sans fin` holds `trouvé.txt` and a folder that lists once the gate opens; `D:\x` three
/// files, one of them only online; `D:\daté` one file whose date is not known.
impl FindSource for Fake {
    fn list(&self, dir_path: &Path) -> Result<Vec<Entry>, FindSkip> {
        let online = Entry::new("nuage.txt", EntryKind::File, 5, 1000, 0x40_0000);
        if dir_path.ends_with("bloque") {
            self.gate.pass();
            return Ok(Vec::new());
        }
        match dir_path.to_string_lossy().replace('/', r"\").as_str() {
            r"D:\doubles" => Ok(looks::doubles()),
            r"D:\gauche\album" => Ok(vec![file("1.jpg", 10), file("2.jpg", 20)]),
            r"D:\gauche\sous" => Ok(vec![file("c.txt", 1), file("d.txt", 1)]),
            r"D:\doubles\programmes" => Ok(vec![file("a.bin", 4)]),
            r"D:\sans fin" => Ok(vec![file("trouvé.txt", 3), dir("bloque")]),
            r"D:\x" => Ok(vec![file("a.txt", 1), file("b.txt", 2), online]),
            r"D:\daté" => Ok(vec![Entry::new("a.txt", EntryKind::File, 1, 0, 0)]),
            r"D:\refusé" | r"D:\refus\fermé" => Err(FindSkip::Refused),
            _ => Err(FindSkip::Gone),
        }
    }

    fn open_read(&self, _file: &Path) -> Result<Box<dyn Read + Send>, FindSkip> {
        Ok(Box::new(io::Cursor::new(b"facture".to_vec())))
    }

    fn members(
        &self,
        _file: &Path,
        _cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<Member>>, FindSkip> {
        Ok(None)
    }
}

impl SizeSource for Fake {
    fn size(&self, _dir: &Path, _cancelled: &dyn Fn() -> bool) -> FolderSize {
        FolderSize {
            bytes: 0,
            partial: false,
        }
    }
}

type Answer = Box<dyn FnOnce(u64, Vec<Hit>) + Send>;

/// The person's Ctrl F: its searches wait for the test to answer them.
struct CtrlF(Mutex<Sender<(SearchJob, Answer)>>);

impl SearchService for CtrlF {
    fn search(&self, job: SearchJob, reply: Answer) {
        let _ = self.0.lock().unwrap().send((job, reply));
    }

    fn set_roots(&self, _: IndexRoots) {}

    fn set_excluded(&self, _: Vec<String>) {}

    fn drives(&self, _: Vec<Drive>) {}

    fn retry(&self, _: char) {}

    fn stop(&self) {}
}

/// The app: `D:\x` and `D:\grand` are folders; `D:\lent` too, once the gate opens.
struct App(Arc<Fake>);

impl Outside for App {
    fn publish(&self, _: &Snapshot) {}

    fn open(&self, _: &Path, _: bool) -> Result<(), OpenFailure> {
        Ok(())
    }

    fn quit(&self) {}

    fn is_dir(&self, path: &Path) -> bool {
        assert_eq!(std::thread::current().name(), Some("hold-agent-ask"));
        if path == Path::new(r"D:\lent") {
            self.0.gate.pass();
            return true;
        }
        [r"D:\x", r"D:\grand"].iter().any(|d| Path::new(d) == path)
    }

    fn launch(&self, _: &str, _: &str, _: &Path) -> Result<(), String> {
        Ok(())
    }

    fn edit(&self, _: Option<&str>, _: &Path) -> Result<(), String> {
        Ok(())
    }

    fn connect(&self, _: &AccountJob) -> Result<bool, ConnectError> {
        Ok(false)
    }

    fn disconnect(&self) {}

    fn log(&self, _: &str) {}
}

struct Rig {
    hub: Option<Hub>,
    agents: Arc<Agents>,
    fake: Arc<Fake>,
    /// The person's searches.
    ctrl_f: Receiver<(SearchJob, Answer)>,
    /// What the window showed, and on which thread, each time it was brought to the front.
    fronts: Receiver<(String, Option<String>)>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.fake.gate.open();
    }
}

fn shown(core: &Core) -> String {
    let s = core.snapshot();
    s.panes[s.active_pane].tab.path.clone()
}

/// A Hold on `D:\x`, listed; `C:` and `D:` are fixed drives, `D:` alone is indexed.
fn rig() -> Rig {
    let r = rig_starting(|fake| fake);
    let fixed = |letter: char| Drive {
        root: format!(r"{letter}:\").into(),
        letter,
        kind: DriveKind::Fixed,
        total: 100,
        free: 10,
        ..Drive::wsl()
    };
    let hub = r.hub();
    hub.drives_sink().drives(vec![fixed('C'), fixed('D')]);
    hub.intent_wait(|core| core.on_index_state(vec![(PathBuf::from(r"D:\"), RootState::Ready)]));
    r
}

/// A Hold on `D:\x`, listed, that has heard neither of the drives nor of their index, which is
/// what `index` gives.
fn rig_starting(index: impl FnOnce(Arc<Fake>) -> Arc<dyn FindIndex>) -> Rig {
    let core = Core::new(Settings::default(), PathBuf::from(r"D:\x"), Env::plain());
    let r = rig_hidden(core, index);
    r.hub().intent(Core::start);
    until("the first listing", || {
        r.hub().snapshot().panes[0].tab.listing == ListingState::Ready
    });
    r
}

/// The Hold of `core`, not started: its window was never opened.
fn rig_hidden(core: Core, index: impl FnOnce(Arc<Fake>) -> Arc<dyn FindIndex>) -> Rig {
    let fake = Arc::new(Fake::default());
    let (asked, ctrl_f) = mpsc::channel();
    let search = SearchConfig {
        start: Box::new(move |_: SearchStart| Arc::new(CtrlF(Mutex::new(asked)))),
        dir: PathBuf::from(r"C:\index"),
    };
    let hub = Hub::new(
        core,
        fake.clone(),
        Arc::new(App(fake.clone())),
        HubConfig {
            remote: None,
            settings: None,
            trace: false,
            started: Instant::now(),
            frame: FRAME,
            icons: None,
            archives: None,
            sizes: fake.clone(),
            watch: None,
            ops: Some(fake.clone()),
            clipboard: None,
            menus: None,
            previews: None,
            kept_sizes: None,
            tags: None,
            kept_olds: None,
            search: Some(search),
            facts: None,
            git: None,
            finder: None,
            measurer: None,
            berth: None,
        },
    );
    let (to_front, fronts) = mpsc::channel();
    let (to_front, handle) = (Mutex::new(to_front), hub.handle());
    let sources = AgentSources {
        dirs: fake.clone(),
        index: index(fake.clone()),
        find: fake.clone(),
        ops: fake.clone(),
        dups: fake.clone(),
        front: Arc::new(move || {
            let thread = std::thread::current().name().map(String::from);
            let shown = handle.read(shown).unwrap();
            let _ = to_front.lock().unwrap().send((shown, thread));
        }),
    };
    Rig {
        agents: Agents::new(hub.handle(), sources),
        hub: Some(hub),
        fake,
        ctrl_f,
        fronts,
    }
}

/// Hold's end of two pipes.
struct Pipes(PipeReader, PipeWriter);

impl Wire for Pipes {
    fn split(self: Box<Self>) -> io::Result<(Box<dyn BufRead + Send>, Box<dyn Write + Send>)> {
        Ok((Box::new(BufReader::new(self.0)), Box::new(self.1)))
    }
}

/// The client's end of a new connection to `agents`, nothing sent.
fn wire_to(agents: &Arc<Agents>) -> (PipeReader, PipeWriter) {
    let (theirs, asks) = pipe().unwrap();
    let (replies, ours) = pipe().unwrap();
    agents.serve(Box::new(Pipes(theirs, ours)));
    (replies, asks)
}

impl Rig {
    fn hub(&self) -> &Hub {
        self.hub.as_ref().unwrap()
    }

    /// The client's end of a new connection, nothing sent.
    fn wire(&self) -> (PipeReader, PipeWriter) {
        wire_to(&self.agents)
    }

    /// The client's end of a new connection, the greeting sent in version `protocol`.
    fn connect(&self, protocol: u32) -> (PipeReader, PipeWriter) {
        let (replies, mut asks) = self.wire();
        let client = "claude-code".into();
        write_frame(&mut asks, &Hello { protocol, client }).unwrap();
        (replies, asks)
    }

    /// An agent connected.
    fn agent(&self) -> Client {
        let (replies, asks) = self.connect(PROTOCOL);
        let client = Client::new(replies, asks);
        let ready = Welcome::Ready { protocol: PROTOCOL };
        assert_eq!(client.welcome(), Some(ready));
        client
    }

    /// The sessions ended, and the hub applied their leaving: a session sends `agent_left`
    /// without waiting for it, then counts itself out, so the count alone comes too early.
    fn gone(&self) {
        until("the sessions' end", || self.agents.count() == 0);
        self.hub().intent_wait(|_| Effects::default());
    }

    /// Whether the state has an agent, once the intents sent are applied.
    fn known(&self) -> bool {
        self.hub().intent_wait(|_| Effects::default());
        let known = |core: &Core| format!("{core:?}").contains("claude-code");
        self.hub().handle().read(known).unwrap()
    }
}

/// A client: what it writes, and the lines a thread of its own reads.
struct Client {
    asks: PipeWriter,
    lines: Receiver<Vec<u8>>,
}

impl Client {
    fn new(replies: PipeReader, asks: PipeWriter) -> Self {
        let (send, lines) = mpsc::channel();
        std::thread::spawn(move || {
            let mut replies = BufReader::new(replies);
            let mut line = Vec::new();
            while replies.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
                if send.send(std::mem::take(&mut line)).is_err() {
                    return;
                }
            }
        });
        Self { asks, lines }
    }

    /// The next line; an empty one once Hold closed the connection.
    #[track_caller]
    fn line(&self) -> Vec<u8> {
        self.line_within(LONG)
    }

    /// The same, waited for `patience`.
    #[track_caller]
    fn line_within(&self, patience: Duration) -> Vec<u8> {
        match self.lines.recv_timeout(patience) {
            Ok(line) => line,
            Err(mpsc::RecvTimeoutError::Disconnected) => Vec::new(),
            Err(mpsc::RecvTimeoutError::Timeout) => panic!("no message came"),
        }
    }

    #[track_caller]
    fn welcome(&self) -> Option<Welcome> {
        read_frame(&mut self.line().as_slice()).unwrap()
    }

    #[track_caller]
    fn reply(&self) -> Option<Frame<Reply>> {
        read_frame(&mut self.line().as_slice()).unwrap()
    }

    fn send(&mut self, id: u64, body: Request) {
        write_frame(&mut self.asks, &Frame { id, body }).unwrap();
    }

    #[track_caller]
    fn ask(&mut self, body: Request) -> Reply {
        self.ask_within(body, LONG)
    }

    /// As [`ask`](Self::ask), for a request Hold may answer only after `patience`: one that asks
    /// it to wait.
    #[track_caller]
    fn ask_within(&mut self, body: Request, patience: Duration) -> Reply {
        self.send(7, body);
        let line = self.line_within(patience);
        let frame: Frame<Reply> = read_frame(&mut line.as_slice()).unwrap().expect("a reply");
        assert_eq!(frame.id, 7);
        frame.body
    }

    #[track_caller]
    fn refused(&mut self, body: Request) -> String {
        match self.ask(body) {
            Reply::Failed { message } => message,
            other => panic!("not refused: {other:?}"),
        }
    }
}

fn list(path: &str, offset: u32, limit: u32) -> Request {
    Request::ListFolder {
        path: path.into(),
        offset,
        limit,
        sort: SortSpec {
            key: SortKey::Name,
            dir: SortDir::Asc,
        },
    }
}

fn names(text: &str, under: Option<&str>, max: u32) -> Request {
    Request::SearchNames {
        text: text.into(),
        under: under.map(String::from),
        hidden: false,
        max,
    }
}

fn files(text: &str, folder: &str) -> Request {
    Request::SearchFiles {
        rule: Advanced::named(text, Places::Folders(vec![PathBuf::from(folder)])),
        max: 10,
        timeout_s: 60,
    }
}

fn found(items: &[Item]) -> Vec<&str> {
    let mut names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
    names.sort_unstable();
    names
}

#[test]
fn another_protocol_is_refused_and_said() {
    let r = rig();
    for (theirs, older) in [(PROTOCOL + 1, "Hold"), (PROTOCOL - 1, "hold-mcp")] {
        let (replies, asks) = r.connect(theirs);
        let client = Client::new(replies, asks);
        let Some(Welcome::Refused { protocol, message }) = client.welcome() else {
            panic!("not refused");
        };
        assert_eq!(protocol, PROTOCOL);
        assert!(message.contains("pas de la même version"), "{message}");
        assert!(
            message.contains(&format!("mettez {older} à jour")),
            "{message}"
        );
        assert_eq!(client.welcome(), None, "the session is over");
    }
    assert_eq!(r.agents.count(), 0);
}

/// A Hold that closes by itself: a client is either served or turned away before any request.
#[test]
fn the_door_shuts_on_nobody_and_turns_the_next_one_away() {
    let r = rig();
    let agent = r.agent();
    assert!(!r.agents.shut_if_none(), "an agent is there");
    let (replies, asks) = r.connect(PROTOCOL);
    let second = Client::new(replies, asks);
    assert!(matches!(second.welcome(), Some(Welcome::Ready { .. })));
    drop((agent, second));
    r.gone();

    assert!(r.agents.shut_if_none());
    let (replies, asks) = r.connect(PROTOCOL);
    assert_eq!(Client::new(replies, asks).welcome(), None, "no welcome");
    assert_eq!(r.agents.count(), 0);
    assert!(r.agents.shut_if_none(), "still");

    r.agents.open_again();
    let mut agent = r.agent();
    assert!(matches!(agent.ask(Request::Status), Reply::Status(_)));
}

/// Of a client that greets as the door shuts, never one served by a Hold that closes.
#[test]
fn no_client_is_welcomed_once_the_door_is_shut() {
    let r = rig();
    for _ in 0..200 {
        let (replies, asks) = r.connect(PROTOCOL);
        let shut = r.agents.shut_if_none();
        let client = Client::new(replies, asks);
        let welcomed = client.welcome().is_some();
        assert_ne!(shut, welcomed);
        drop(client);
        r.gone();
        r.agents.open_again();
    }
}

#[test]
fn a_client_s_name_is_cleaned() {
    let r = rig();
    for (given, kept) in [
        ("claude-code", "claude-code"),
        ("  Claude\u{1b}[31m\n Code \t", "Claude[31m Code"),
        (" \r\n\u{0}", "agent"),
        ("", "agent"),
        ("Hold\u{202E}edoc\u{2066}\u{200B}", "Holdedoc"),
        ("\u{FEFF}\u{202A}", "agent"),
        ("Claude\u{2003}Code\u{A0}", "Claude Code"),
        (&"é".repeat(100), &"é".repeat(64)),
        (&format!("{} b", "a".repeat(63)), &"a".repeat(63)),
    ] {
        let (replies, mut asks) = r.wire();
        let client = given.into();
        let hello = Hello {
            protocol: PROTOCOL,
            client,
        };
        write_frame(&mut asks, &hello).unwrap();
        let client = Client::new(replies, asks);
        assert!(matches!(client.welcome(), Some(Welcome::Ready { .. })));
        let state = r.hub().handle().read(|core| format!("{core:?}")).unwrap();
        assert!(
            state.contains(&format!("client: {kept:?}, nth: None }}")),
            "{given:?}"
        );
        drop(client);
        r.gone();
        r.hub().intent_wait(|_| Effects::default());
    }
}

#[test]
fn a_folder_comes_by_pages() {
    let r = rig();
    let mut agent = r.agent();
    let Reply::Folder(FolderReply { items, total }) = agent.ask(list(r"D:\grand", 200, 100)) else {
        panic!("no folder");
    };
    assert_eq!((items.len(), total), (50, 250));
    assert_eq!(
        items[0],
        Item {
            path: r"D:\grand\f200".into(),
            name: "f200".into(),
            is_dir: false,
            size: Some(200),
            modified_ms: Some(1000),
            hidden: Some(false),
        }
    );
    // the whole list is sorted, folders first; the path is tidied; the limits are brought in
    let Reply::Folder(folder) = agent.ask(list("d:/x/", 0, 0)) else {
        panic!("no folder");
    };
    assert_eq!((found(&folder.items), folder.total), (vec!["sous"], 3));
    assert_eq!(folder.items[0].size, None);
    let Reply::Folder(folder) = agent.ask(list(r"D:\x", 1, u32::MAX)) else {
        panic!("no folder");
    };
    assert_eq!(found(&folder.items), ["a.txt", "b.txt"]);
    // hidden, and of the system
    let Reply::Folder(folder) = agent.ask(list(r"D:\caché", 0, 10)) else {
        panic!("no folder");
    };
    let hidden: Vec<_> = folder.items.iter().map(|i| i.hidden).collect();
    assert_eq!(hidden, [Some(true), Some(true), Some(false)]);
}

#[test]
fn an_archive_is_listed() {
    let r = rig();
    let reply = r.agent().ask(list(r"D:\x\docs.zip\2024", 0, 100));
    let Reply::Folder(folder) = reply else {
        panic!("no folder: {reply:?}");
    };
    assert_eq!(folder.items[0].path, r"D:\x\docs.zip\2024\facture.pdf");
    assert_eq!(folder.items[0].size, Some(42));
}

#[test]
fn a_folder_gone_says_why() {
    let r = rig();
    let mut agent = r.agent();
    assert_eq!(
        agent.refused(list(r"D:\parti", 0, 100)),
        r"Ce dossier n'existe plus : D:\parti"
    );
    // and a path that is not absolute is not looked for
    let refused = agent.refused(list("sous", 0, 100));
    assert!(refused.contains("chemin complet"), "{refused}");
}

#[test]
fn a_name_search_leaves_ctrl_f_alone() {
    let r = rig();
    let mut agent = r.agent();
    r.hub().intent(|core| core.search_text("facture".into()));
    let (job, answer) = r.ctrl_f.recv_timeout(LONG).expect("the person's search");
    let Reply::Names(NamesReply {
        items,
        truncated,
        not_indexed,
    }) = agent.ask(names("rapport", None, 3))
    else {
        panic!("no names");
    };
    assert_eq!(found(&items), ["rapport", "rapport 1.pdf", "rapport 2.pdf"]);
    assert_eq!(items[0].path, r"D:\x\rapport");
    assert_eq!((items[1].size, items[1].modified_ms), (None, None));
    assert!(truncated);
    assert_eq!(not_indexed, [r"C:\"]);
    // the person's search was neither replaced nor stopped: its answer still shows
    let hit = Hit {
        rank: Rank::default(),
        path: PathBuf::from(r"D:\x\facture.pdf"),
        is_dir: false,
        attrs: 0,
    };
    answer(job.token, vec![hit]);
    r.hub().intent_wait(|_| Effects::default());
    let search = r.hub().snapshot().search.expect("Ctrl F still open");
    assert_eq!((search.text.as_str(), search.total), ("facture", 1));
    assert!(r.ctrl_f.try_recv().is_err(), "nothing else was asked of it");
}

#[test]
fn a_name_search_under_a_folder_says_what_is_not_indexed() {
    let r = rig();
    let mut agent = r.agent();
    let mut under = |folder: &str| match agent.ask(names("rapport", Some(folder), 100)) {
        Reply::Names(n) => (n.items.len(), n.truncated, n.not_indexed),
        other => panic!("no names: {other:?}"),
    };
    assert_eq!(under(r"D:\x"), (6, false, vec![]));
    assert_eq!(under(r"C:\x"), (0, false, vec![r"C:\".to_string()]));
    let refused = agent.refused(names("rapport", Some(r"D:\exclu"), 100));
    assert!(refused.contains(r"D:\exclu"), "{refused}");
}

/// A Hold started by the agent's own call: nothing found must not read as nothing there.
#[test]
fn a_search_before_the_drives_are_known_never_claims_to_be_whole() {
    let r = rig_starting(|_| Arc::new(LateIndex::default()));
    let mut agent = r.agent();
    let everywhere = Request::SearchFiles {
        rule: Advanced::named("a.txt", Places::Indexed),
        max: 10,
        timeout_s: 60,
    };
    let starting = "Hold démarre : les lecteurs ne sont pas encore connus, réessayez.";
    assert_eq!(agent.refused(names("a.txt", None, 10)), starting);
    assert_eq!(agent.refused(everywhere), starting);
    // under a folder: its drive is said left out, and a file search walks it
    let Reply::Names(n) = agent.ask(names("a.txt", Some(r"D:\x"), 10)) else {
        panic!("no names");
    };
    assert_eq!((n.items.len(), n.not_indexed), (0, vec![r"D:\".into()]));
    let Reply::Files(f) = agent.ask(files("a.txt", r"D:\x")) else {
        panic!("no files");
    };
    assert_eq!(found(&f.items), ["a.txt"]);
}

/// The drives known, their index not started yet.
#[test]
fn a_search_before_the_index_names_the_drives_it_left_out() {
    let r = rig_starting(|_| Arc::new(LateIndex::default()));
    r.hub().drives_sink().drives(vec![Drive {
        root: r"C:\".into(),
        letter: 'C',
        kind: DriveKind::Fixed,
        ..Drive::wsl()
    }]);
    let mut agent = r.agent();
    let Reply::Names(n) = agent.ask(names("a.txt", None, 10)) else {
        panic!("no names");
    };
    assert_eq!((n.items.len(), n.not_indexed), (0, vec![r"C:\".into()]));
    let Reply::Files(f) = agent.ask(Request::SearchFiles {
        rule: Advanced::named("a.txt", Places::Indexed),
        max: 10,
        timeout_s: 60,
    }) else {
        panic!("no files");
    };
    assert!(f.items.is_empty() && f.unread);
}

#[test]
fn a_file_search_stops_at_its_time() {
    let r = rig();
    let mut agent = r.agent();
    let Reply::Files(FilesReply {
        items,
        truncated,
        timed_out,
        ..
    }) = agent.ask(Request::SearchFiles {
        rule: Advanced::named("trouvé", Places::Folders(vec![r"D:\sans fin".into()])),
        max: 100,
        // (brought to 1)
        timeout_s: 0,
    })
    else {
        panic!("no files");
    };
    assert_eq!(found(&items), ["trouvé.txt"]);
    assert_eq!(items[0].size, Some(3));
    assert!(timed_out && !truncated);
}

/// What `hold-mcp` asks to have the disk walked rather than the index: `D:` is indexed, and the
/// index knows nothing of this file.
#[test]
fn a_date_before_all_walks_and_finds_an_entry_without_a_date() {
    let r = rig();
    let mut agent = r.agent();
    let rule = Advanced {
        modified: Some(DateRule::Since { ms: i64::MIN }),
        ..Advanced::named("a.txt", Places::Folders(vec![r"D:\daté".into()]))
    };
    let Reply::Files(walked) = agent.ask(Request::SearchFiles {
        rule,
        max: 10,
        timeout_s: 60,
    }) else {
        panic!("no files");
    };
    assert_eq!(found(&walked.items), ["a.txt"]);
    // (the size: read on the disk)
    assert_eq!(
        (walked.items[0].size, walked.items[0].modified_ms),
        (Some(1), None)
    );
}

#[test]
fn a_file_search_says_what_it_left_out() {
    let r = rig();
    let mut agent = r.agent();
    let mut rule = Advanced::named("", Places::Folders(vec![r"D:\x".into()]));
    let mut ask = |rule: &Advanced, max| match agent.ask(Request::SearchFiles {
        rule: rule.clone(),
        max,
        timeout_s: 60,
    }) {
        Reply::Files(f) => (f.items.len(), f.truncated, f.timed_out, f.unread),
        other => panic!("no files: {other:?}"),
    };
    rule.subfolders = false;
    assert_eq!(ask(&rule, 3), (3, false, false, false));
    assert_eq!(ask(&rule, 2), (2, true, false, false));
    // the file only online is not read
    let content = |text: &str, regex| {
        Some(ContentRule {
            text: text.into(),
            case: false,
            whole_words: false,
            regex,
        })
    };
    rule.content = content("facture", false);
    assert_eq!(ask(&rule, 10), (2, false, false, true));
    let Reply::Files(by_index) = agent.ask(files("rapport", r"D:\x")) else {
        panic!("no files");
    };
    assert_eq!(by_index.items.len(), 6);
    assert!(by_index.items.iter().all(|i| i.size.is_none()));
    let refusals = [
        files("a", "sous"),
        Request::SearchFiles {
            rule: Advanced {
                content: content("(", true),
                ..rule
            },
            max: 10,
            timeout_s: 60,
        },
    ];
    let [relative, regex] = refusals.map(|ask| agent.refused(ask));
    assert!(relative.contains("chemin complet"), "{relative}");
    assert!(regex.contains("Expression régulière invalide"), "{regex}");
}

#[test]
fn reading_changes_nothing_on_screen() {
    let r = rig();
    r.hub().intent_wait(|core| {
        let mut fx = core.act(Action::Down, 10, 1);
        fx.merge(core.act(Action::MarkAll, 10, 1));
        fx
    });
    let before = r.hub().snapshot();
    let mut agent = r.agent();
    let Reply::Status(status) = agent.ask(Request::Status) else {
        panic!("no status");
    };
    assert_eq!(status.panes[0].folder, r"D:\x");
    assert!(!status.panes[0].marked.is_empty());
    assert_eq!(status.drives.len(), 2);
    for ask in [
        list(r"D:\grand", 0, 10),
        list(r"D:\parti", 0, 10),
        names("rapport", None, 10),
        files("a", r"D:\x"),
    ] {
        agent.ask(ask);
    }
    drop(agent);
    r.gone();
    r.hub().intent_wait(|_| Effects::default());
    assert_eq!(r.hub().snapshot(), before);
    assert!(r.fronts.try_recv().is_err());
}

#[test]
fn show_opens_the_folder_and_comes_to_the_front() {
    let r = rig();
    let mut agent = r.agent();
    let mut show = |path: &str| {
        assert_eq!(agent.ask(Request::Show { path: path.into() }), Reply::Done);
        r.fronts.try_recv().expect("brought to the front")
    };
    let thread = Some("hold-agent-ask".to_string());
    // (already applied when the window comes)
    assert_eq!(show("d:/grand/"), (r"D:\grand".into(), thread.clone()));
    // a file: its folder, the cursor on it
    assert_eq!(show(r"D:\x\b.txt"), (r"D:\x".into(), thread));
    until("the cursor on the file", || {
        let s = r.hub().snapshot();
        s.panes[0].tab.cursor_name.as_deref() == Some("b.txt")
    });
}

/// A hidden Hold an agent's show brings to the front: the news do not cover what it shows,
/// and come at the next start.
#[test]
fn a_show_on_a_hidden_hold_keeps_the_news_for_later() {
    let settings = Settings {
        last_seen_version: Some("0.12.0".into()),
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\x"), Env::plain());
    let notes = Notes {
        version: "0.13.0".into(),
        features: Vec::new(),
    };
    core.whats_new_from(&[notes], "0.13.0", Origin::Kept);
    let r = rig_hidden(core, |fake| fake);
    let path = r"D:\grand".into();
    assert_eq!(r.agent().ask(Request::Show { path }), Reply::Done);
    r.fronts.try_recv().expect("brought to the front");
    // (the window the front opens starts Hold)
    r.hub().intent_wait(Core::start);
    assert_eq!(r.hub().snapshot().whats_new.open, None);
    let seen = r
        .hub()
        .handle()
        .read(|core| core.settings().last_seen_version)
        .unwrap();
    assert_eq!(seen.as_deref(), Some("0.12.0"));
}

/// The share answers once the agent has left, or its access was turned off: nothing moves.
#[test]
fn a_show_whose_agent_left_shows_nothing() {
    let r = rig();
    let mut agent = r.agent();
    let path = r"D:\lent".into();
    agent.send(1, Request::Show { path });
    until("the look", || r.fake.gate.waiting() == 1);
    drop(agent);
    r.gone();
    let before = r.hub().snapshot();
    r.fake.gate.open();
    until("its threads' end", || Arc::strong_count(&r.agents) == 1);
    r.hub().intent_wait(|_| Effects::default());
    assert_eq!(r.hub().snapshot(), before);
    assert!(r.fronts.try_recv().is_err(), "nothing came to the front");
}

#[test]
fn a_client_killed_midway_ends_its_session() {
    let r = rig();
    let mut agent = r.agent();
    assert_eq!(r.agents.count(), 1);
    assert!(r.known());
    agent.send(1, names("attend", None, 10));
    agent.send(2, files("x", r"D:\sans fin"));
    // (the index's search and the walk are both under way)
    until("the two searches", || r.fake.gate.waiting() == 2);
    drop(agent);
    r.gone();
    until("the search's stop", || {
        r.fake.cancelled.load(Ordering::SeqCst) == 1
    });
    assert!(!r.known(), "the state let it go");
}

#[test]
fn a_line_that_is_no_request_ends_the_session() {
    let r = rig();
    let mut agent = r.agent();
    agent.asks.write_all(b"{\"id\":1,\"body\":{}}\n").unwrap();
    assert_eq!(agent.reply(), None);
    r.gone();
}

#[test]
fn a_panic_answers_and_the_session_goes_on() {
    let r = rig();
    let mut agent = r.agent();
    assert_eq!(agent.refused(list(r"D:\panique", 0, 10)), session::BROKEN);
    assert!(matches!(agent.ask(Request::Status), Reply::Status(_)));
}

#[test]
fn a_reply_longer_than_a_frame_is_said() {
    let r = rig();
    let mut agent = r.agent();
    let refused = agent.refused(list(r"D:\enorme", 0, 10));
    assert!(refused.contains("trop longue"), "{refused}");
    assert!(matches!(agent.ask(Request::Status), Reply::Status(_)));
}

#[test]
fn eight_requests_at_once_and_the_ninth_waits() {
    let r = rig();
    let mut agent = r.agent();
    let asked = session::RUNNING as u64 + 1;
    for id in 0..asked {
        agent.send(id, names("bloque", None, 10));
    }
    until("eight requests", || {
        r.fake.gate.waiting() == session::RUNNING
    });
    // another session has its own
    assert!(matches!(r.agent().ask(Request::Status), Reply::Status(_)));
    r.fake.gate.open();
    let mut ids: Vec<u64> = (0..asked)
        .map(|_| agent.reply().expect("a reply").id)
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, (0..asked).collect::<Vec<_>>());
    assert_eq!(
        r.fake.gate.most.load(Ordering::SeqCst),
        session::RUNNING,
        "never more at once"
    );
}

/// A client that takes no reply holds up neither the others nor the end of its own session.
#[test]
fn a_client_that_does_not_read_holds_nothing_up() {
    let r = rig();
    let (replies, mut asks) = r.connect(PROTOCOL);
    for id in 0..20 {
        let body = list(r"D:\long", 0, 1000);
        write_frame(&mut asks, &Frame { id, body }).unwrap();
    }
    // the welcome and the first byte of a reply no pipe holds whole: Hold is writing it
    let (send, begun) = mpsc::channel();
    std::thread::spawn(move || {
        let mut one = [0];
        let mut replies = replies;
        while replies.read_exact(&mut one).is_ok() && one != *b"\n" {}
        let read = replies.read_exact(&mut one).is_ok();
        let _ = send.send((read, replies));
    });
    let (read, replies) = begun.recv_timeout(LONG).expect("a reply begun");
    assert!(read);
    assert!(matches!(r.agent().ask(Request::Status), Reply::Status(_)));
    drop(asks);
    r.gone();
    // (its threads were still writing)
    drop(replies);
    until("its threads' end", || Arc::strong_count(&r.agents) == 1);
}

#[test]
fn a_hub_gone_fails_the_requests() {
    let mut r = rig();
    let mut agent = r.agent();
    r.hub = None;
    // (a thread of the hub may hold it a moment more)
    let end = Instant::now() + LONG;
    let refused = loop {
        if let Reply::Failed { message } = agent.ask(Request::Status) {
            break message;
        }
        assert!(Instant::now() < end, "still answered");
    };
    assert_eq!(refused, "Hold se ferme.");
    for ask in [
        list(r"D:\x", 0, 10),
        Request::Show {
            path: r"D:\x".into(),
        },
    ] {
        assert_eq!(agent.refused(ask), "Hold se ferme.");
    }
    // a new agent is still greeted, and told the same
    assert_eq!(r.agent().refused(Request::Status), "Hold se ferme.");
    let gone: HubHandle = r.agents.hub.clone();
    assert_eq!(gone.intent_wait(|_| ((), Effects::default())), None);
}

fn sizes(path: &str, timeout_s: u32) -> Request {
    Request::FolderSizes {
        path: path.into(),
        depth: 1,
        max: 2,
        timeout_s,
    }
}

#[track_caller]
fn measured(r: &Rig, body: Request) -> SizesReply {
    match r.agent().ask(body) {
        Reply::Sizes(sizes) => sizes,
        other => panic!("not measured: {other:?}"),
    }
}

#[test]
fn a_folder_is_measured_the_biggest_first() {
    let r = rig();
    let s = measured(&r, sizes(r"D:\x", 30));
    assert_eq!((s.total, s.files, s.items_total), (8, 3, 3));
    assert_eq!((s.online_only, s.unreadable), (1, 0));
    let items: Vec<_> = s.items.iter().map(|i| (i.path.as_str(), i.size)).collect();
    assert_eq!(items, [(r"D:\x\nuage.txt", 5), (r"D:\x\b.txt", 2)]);
    assert!(!s.timed_out && s.items.iter().all(|i| i.whole));
}

#[test]
fn a_disk_that_no_longer_answers_does_not_hold_the_measure() {
    let r = rig();
    let began = Instant::now();
    let s = measured(&r, sizes(r"D:\sans fin", 1));
    assert!(began.elapsed() < LONG / 2, "held");
    assert!(s.timed_out);
    assert_eq!(s.total, 3);
    let whole: Vec<_> = s.items.iter().map(|i| (i.path.as_str(), i.whole)).collect();
    assert_eq!(
        whole,
        [
            (r"D:\sans fin\trouvé.txt", true),
            (r"D:\sans fin\bloque", false)
        ]
    );
}

#[test]
fn a_measure_ends_with_its_session() {
    let r = rig();
    let mut agent = r.agent();
    agent.send(7, sizes(r"D:\sans fin", 60));
    until("the measure", || r.fake.gate.waiting() == 1);
    drop(agent);
    r.gone();
}

#[test]
fn what_is_no_folder_to_measure_is_refused() {
    let r = rig();
    let mut agent = r.agent();
    for path in [
        r"D:\x\a.txt",
        r"D:\x\docs.zip",
        r"D:\absent",
        r"D:\refusé",
        "x",
        r"\\wsl.localhost\Ubuntu\mnt",
        r"\\wsl.localhost\Ubuntu\mnt\c",
    ] {
        agent.refused(sizes(path, 30));
    }
}

#[test]
fn a_disk_already_dead_does_not_hold_the_measure() {
    let r = rig();
    let began = Instant::now();
    let said = r.agent().refused(sizes(r"D:\mort", 1));
    assert!(began.elapsed() < LONG / 2, "held");
    assert_eq!(said, "Ce dossier ne répond pas.");
}
