use std::cell::Cell;
use std::collections::HashMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use hold_core::entry::{Entry, EntryKind, attrs};
use hold_core::listing::TabId;
use hold_core::search::{
    Advanced, ContentRule, DateRule, Hit, Places, Query, Rank, SizeRule, fold,
};

use super::*;

const OFFLINE: u32 = 0x1000;
const WAIT: Duration = Duration::from_secs(10);

// ------------------------------------------------------------------ the sink

#[derive(Debug)]
enum Event {
    Found(Vec<Found>),
    Progress(Progress, Instant),
    Ended(FindEnd),
}

/// What the sink was told, with the search's tab and generation.
type Told = (TabId, u64, Event);

struct Rec {
    tx: Mutex<Sender<Told>>,
}

impl FindSink for Rec {
    fn found(&self, tab: TabId, generation: u64, batch: Vec<Found>) {
        let _ = self
            .tx
            .lock()
            .unwrap()
            .send((tab, generation, Event::Found(batch)));
    }

    fn progress(&self, tab: TabId, generation: u64, progress: Progress) {
        let _ = self.tx.lock().unwrap().send((
            tab,
            generation,
            Event::Progress(progress, Instant::now()),
        ));
    }

    fn ended(&self, tab: TabId, generation: u64, end: FindEnd) {
        let _ = self
            .tx
            .lock()
            .unwrap()
            .send((tab, generation, Event::Ended(end)));
    }
}

fn sink() -> (Arc<dyn FindSink>, Receiver<Told>) {
    let (tx, rx) = mpsc::channel();
    (Arc::new(Rec { tx: Mutex::new(tx) }), rx)
}

/// What a search gave, once ended.
struct Run {
    found: Vec<Found>,
    progress: Vec<(Progress, Instant)>,
    end: FindEnd,
    batches: Vec<usize>,
}

impl Run {
    fn paths(&self) -> Vec<PathBuf> {
        let mut p: Vec<PathBuf> = self.found.iter().map(|f| f.path.clone()).collect();
        p.sort();
        p
    }
}

fn collect(rx: &Receiver<Told>) -> Run {
    let mut run = Run {
        found: Vec::new(),
        progress: Vec::new(),
        end: FindEnd {
            stopped: false,
            by_index: false,
            read: 0,
            found: 0,
            online: 0,
            refused: 0,
            took: Duration::ZERO,
            slow: Vec::new(),
            rule_error: None,
            truncated: false,
            unread: false,
            dirs: 0,
            unreadable: Vec::new(),
        },
        batches: Vec::new(),
    };
    loop {
        let (_, _, event) = rx.recv_timeout(WAIT).expect("the search ends");
        match event {
            Event::Found(b) => {
                run.batches.push(b.len());
                run.found.extend(b);
            }
            Event::Progress(p, at) => run.progress.push((p, at)),
            Event::Ended(end) => {
                run.end = end;
                return run;
            }
        }
    }
}

fn search(finder: &Finder, rule: Advanced) -> Run {
    let (sink, rx) = sink();
    finder.start(TabId(1), 1, rule, utc(), sink);
    collect(&rx)
}

/// The time zone of the tests: UTC.
fn utc() -> Tz {
    Arc::new(hold_core::format::FixedOffset(0))
}

// ------------------------------------------------------------------ a fake disk

thread_local! {
    /// While set, every look at the fake clock on this thread moves it by 600 ms: an
    /// expression that is slow on the file being read.
    static SLOW: Cell<bool> = const { Cell::new(false) };
}

#[derive(Default)]
struct Fake {
    dirs: HashMap<PathBuf, Vec<Entry>>,
    contents: HashMap<PathBuf, Vec<u8>>,
    skips: HashMap<PathBuf, FindSkip>,
    members: HashMap<PathBuf, Vec<Member>>,
    /// Files whose matching is slow.
    slow: Vec<PathBuf>,
    /// How long each listing takes.
    delay: Duration,
    listed: Mutex<Vec<PathBuf>>,
    opened: Mutex<Vec<PathBuf>>,
    asked_members: Mutex<Vec<PathBuf>>,
    blocks_read: AtomicU64,
    /// How far the clock was moved past the real time.
    shift_ms: AtomicU64,
}

impl Fake {
    fn new() -> Fake {
        Fake::default()
    }

    fn dir(mut self, dir: &str, entries: Vec<Entry>) -> Fake {
        self.dirs.insert(PathBuf::from(dir), entries);
        self
    }

    fn content(mut self, file: &str, bytes: &[u8]) -> Fake {
        self.contents.insert(PathBuf::from(file), bytes.to_vec());
        self
    }

    fn skip(mut self, file: &str, skip: FindSkip) -> Fake {
        self.skips.insert(PathBuf::from(file), skip);
        self
    }

    fn opened(&self) -> Vec<PathBuf> {
        self.opened.lock().unwrap().clone()
    }
}

fn file(name: &str, size: u64) -> Entry {
    Entry::new(name, EntryKind::File, size, 1_000, attrs::ARCHIVE)
}

fn folder(name: &str) -> Entry {
    Entry::new(name, EntryKind::Dir, 0, 1_000, attrs::DIRECTORY)
}

/// A reader that tells the fake how many blocks were asked for, and keeps the clock slow on
/// its thread while it lives.
struct FakeReader {
    bytes: io::Cursor<Vec<u8>>,
    fake: Arc<Fake>,
    slow: bool,
}

impl Read for FakeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.fake.blocks_read.fetch_add(1, Ordering::Relaxed);
        self.bytes.read(buf)
    }
}

impl Drop for FakeReader {
    fn drop(&mut self) {
        if self.slow {
            SLOW.set(false);
        }
    }
}

/// The fake behind an `Arc`, so that its readers can point back at it.
struct Disk(Arc<Fake>);

impl FindSource for Disk {
    fn list(&self, dir: &Path) -> Result<Vec<Entry>, FindSkip> {
        self.0.listed.lock().unwrap().push(dir.to_path_buf());
        if !self.0.delay.is_zero() {
            std::thread::sleep(self.0.delay);
        }
        if let Some(&skip) = self.0.skips.get(dir) {
            return Err(skip);
        }
        self.0.dirs.get(dir).cloned().ok_or(FindSkip::Gone)
    }

    fn open_read(&self, file: &Path) -> Result<Box<dyn Read + Send>, FindSkip> {
        self.0.opened.lock().unwrap().push(file.to_path_buf());
        if let Some(&skip) = self.0.skips.get(file) {
            return Err(skip);
        }
        let bytes = self.0.contents.get(file).cloned().unwrap_or_default();
        let slow = self.0.slow.iter().any(|s| s == file);
        if slow {
            SLOW.set(true);
        }
        Ok(Box::new(FakeReader {
            bytes: io::Cursor::new(bytes),
            fake: self.0.clone(),
            slow,
        }))
    }

    fn members(
        &self,
        file: &Path,
        _cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<Member>>, FindSkip> {
        self.0
            .asked_members
            .lock()
            .unwrap()
            .push(file.to_path_buf());
        if let Some(&skip) = self.0.skips.get(file) {
            return Err(skip);
        }
        Ok(self.0.members.get(file).cloned())
    }

    fn now(&self) -> Instant {
        if SLOW.get() {
            self.0.shift_ms.fetch_add(600, Ordering::Relaxed);
        }
        Instant::now() + Duration::from_millis(self.0.shift_ms.load(Ordering::Relaxed))
    }
}

/// An index that knows the folders under `/idx`, and says which searches it was asked.
#[derive(Default)]
struct FakeIndex {
    hits: Vec<Hit>,
    asked: Mutex<Vec<Option<PathBuf>>>,
    /// « Dossiers aussi » and the most results of each search asked.
    asked_max: Mutex<Vec<(bool, usize)>>,
}

impl FindIndex for FakeIndex {
    fn find(
        &self,
        query: &Query,
        under: Option<&Path>,
        _hidden: bool,
        folders: bool,
        max: usize,
        _cancel: &AtomicBool,
    ) -> Option<Vec<Hit>> {
        self.asked
            .lock()
            .unwrap()
            .push(under.map(Path::to_path_buf));
        self.asked_max.lock().unwrap().push((folders, max));
        if under.is_some_and(|u| !u.starts_with("/idx")) {
            return None;
        }
        Some(
            self.hits
                .iter()
                .filter(|h| under.is_none_or(|u| h.path.starts_with(u)))
                .filter(|h| folders || !h.is_dir)
                .filter(|h| {
                    let name = h.path.file_name().unwrap().to_string_lossy();
                    query.is_empty() || query.matches_name(&fold(&name))
                })
                .take(max)
                .cloned()
                .collect(),
        )
    }
}

fn hit(path: &str, is_dir: bool) -> Hit {
    Hit {
        rank: Rank {
            class: 0,
            file: !is_dir,
            path_len: path.len(),
        },
        path: PathBuf::from(path),
        is_dir,
        attrs: 0,
    }
}

fn finder(fake: Fake) -> (Finder, Arc<Fake>) {
    finder_with(fake, Arc::new(NoIndex))
}

fn finder_with(fake: Fake, index: Arc<dyn FindIndex>) -> (Finder, Arc<Fake>) {
    let fake = Arc::new(fake);
    (Finder::new(Arc::new(Disk(fake.clone())), index), fake)
}

fn rule(text: &str, folder: &str) -> Advanced {
    Advanced::named(text, Places::Folders(vec![PathBuf::from(folder)]))
}

fn content(text: &str) -> Option<ContentRule> {
    Some(ContentRule {
        text: text.into(),
        case: false,
        whole_words: false,
        regex: false,
    })
}

fn paths(list: &[&str]) -> Vec<PathBuf> {
    list.iter().map(PathBuf::from).collect()
}

// ------------------------------------------------------------------ a real folder

/// Reads a real folder with `std::fs`: a name starting with a dot is hidden, a symbolic link
/// is a link.
struct StdDisk;

impl FindSource for StdDisk {
    fn list(&self, dir: &Path) -> Result<Vec<Entry>, FindSkip> {
        let read = std::fs::read_dir(dir).map_err(|_| FindSkip::Refused)?;
        let mut entries = Vec::new();
        for item in read.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            let Ok(meta) = std::fs::metadata(item.path()) else {
                continue;
            };
            let link = item.file_type().is_ok_and(|t| t.is_symlink());
            let modified_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64);
            let hidden = if name.starts_with('.') {
                attrs::HIDDEN
            } else {
                0
            };
            let mut e = if meta.is_dir() {
                Entry::new(
                    &name,
                    EntryKind::Dir,
                    0,
                    modified_ms,
                    attrs::DIRECTORY | hidden,
                )
            } else {
                Entry::new(&name, EntryKind::File, meta.len(), modified_ms, hidden)
            };
            e.link = link;
            entries.push(e);
        }
        Ok(entries)
    }

    fn open_read(&self, file: &Path) -> Result<Box<dyn Read + Send>, FindSkip> {
        std::fs::File::open(file)
            .map(|f| Box::new(f) as Box<dyn Read + Send>)
            .map_err(|_| FindSkip::Refused)
    }

    fn members(
        &self,
        file: &Path,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<Member>>, FindSkip> {
        members_of(file, cancelled)
    }
}

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hold-finder-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn real() -> Finder {
    Finder::new(Arc::new(StdDisk), Arc::new(NoIndex))
}

// ------------------------------------------------------------------ the tests

#[test]
fn index_results_keep_their_attributes() {
    use hold_core::entry::attrs;
    let with = |path: &str, is_dir: bool, a: u32| Hit {
        attrs: a,
        ..hit(path, is_dir)
    };
    let index = Arc::new(FakeIndex {
        hits: vec![
            with("/idx/caché.txt", false, attrs::HIDDEN | attrs::SYSTEM),
            with("/idx/cachés", true, attrs::DIRECTORY | attrs::HIDDEN),
            with("/idx/cassé.txt", false, attrs::COMPRESSED),
        ],
        ..FakeIndex::default()
    });
    let (finder, _) = finder_with(Fake::new(), index);
    let run = search(&finder, Advanced::named("c", Places::Indexed));
    assert!(run.end.by_index);
    let attrs_of = |name: &str| {
        run.found
            .iter()
            .find(|f| f.path.ends_with(name))
            .unwrap_or_else(|| panic!("{name} found"))
            .entry
            .attrs
    };
    assert_eq!(attrs_of("caché.txt"), attrs::HIDDEN | attrs::SYSTEM);
    assert_eq!(attrs_of("cachés"), attrs::DIRECTORY | attrs::HIDDEN);
    assert_eq!(attrs_of("cassé.txt"), attrs::COMPRESSED);
}

#[test]
fn name_alone_on_indexed_drives_uses_the_index() {
    let index = Arc::new(FakeIndex {
        hits: vec![
            hit("/idx/2024/facture-moreau.pdf", false),
            hit("/idx/factures", true),
            hit("/idx/notes.txt", false),
        ],
        ..FakeIndex::default()
    });
    let (finder, fake) = finder_with(Fake::new(), index.clone());

    let run = search(&finder, Advanced::named("facture", Places::Indexed));
    assert!(run.end.by_index && !run.end.stopped);
    assert_eq!(
        run.paths(),
        paths(&["/idx/2024/facture-moreau.pdf", "/idx/factures"])
    );
    assert_eq!(run.end.found, 2);
    assert_eq!(run.end.read, 0, "nothing read");
    let moreau = run
        .found
        .iter()
        .find(|f| f.path.ends_with("facture-moreau.pdf"))
        .unwrap();
    assert_eq!(&*moreau.entry.name, "facture-moreau.pdf");
    assert!(run.found.iter().any(|f| f.entry.is_dir()));

    // folders all on indexed drives: the index too, under each
    let run = search(&finder, rule("facture", "/idx/2024"));
    assert!(run.end.by_index);
    assert_eq!(run.paths(), paths(&["/idx/2024/facture-moreau.pdf"]));
    assert_eq!(
        index.asked.lock().unwrap().last().unwrap().as_deref(),
        Some(Path::new("/idx/2024"))
    );

    // « Dossiers aussi » unticked: the folders found by the index are left out
    let mut files_only = Advanced::named("facture", Places::Indexed);
    files_only.folders = false;
    assert_eq!(
        search(&finder, files_only).paths(),
        paths(&["/idx/2024/facture-moreau.pdf"])
    );
    assert!(fake.listed.lock().unwrap().is_empty(), "nothing walked");

    // a folder on a drive the index does not have, or a size: walked
    let (finder, fake) = finder_with(
        Fake::new().dir("/d", vec![file("facture.pdf", 10)]),
        index.clone(),
    );
    let run = search(&finder, rule("facture", "/d"));
    assert!(!run.end.by_index);
    assert_eq!(run.paths(), paths(&["/d/facture.pdf"]));
    assert_eq!(*fake.listed.lock().unwrap(), paths(&["/d"]));
    let (finder, fake) = finder_with(
        Fake::new().dir("/idx", vec![file("facture.pdf", 10)]),
        index,
    );
    let mut sized = rule("facture", "/idx");
    sized.size = Some(SizeRule::Over(5));
    let run = search(&finder, sized);
    assert!(!run.end.by_index);
    assert_eq!(run.paths(), paths(&["/idx/facture.pdf"]));
    assert!(!fake.listed.lock().unwrap().is_empty());
}

#[test]
fn size_and_date_walk_the_folder() {
    let root = temp("size-date");
    write(&root.join("petit.txt"), b"abc");
    write(&root.join("2024/gros.txt"), &[b'x'; 5000]);
    write(&root.join("2024/client/gros-vieux.txt"), &[b'x'; 5000]);
    let old = std::fs::File::options()
        .write(true)
        .open(root.join("2024/client/gros-vieux.txt"))
        .unwrap();
    old.set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000))
        .unwrap();
    drop(old);
    let finder = real();

    let mut big = rule("", root.to_str().unwrap());
    big.size = Some(SizeRule::Over(1000));
    let run = search(&finder, big.clone());
    assert_eq!(
        run.paths(),
        [
            root.join("2024/client/gros-vieux.txt"),
            root.join("2024/gros.txt")
        ]
    );
    assert!(!run.end.by_index && !run.end.stopped);
    assert_eq!(run.end.read, 3, "every file looked at");
    assert!(run.found.iter().all(|f| f.entry.size == 5000));

    big.modified = Some(DateRule::Since {
        ms: 1_000_000_000_000,
    }); // 2001
    assert_eq!(search(&finder, big).paths(), [root.join("2024/gros.txt")]);

    let mut small = rule("*.txt", root.to_str().unwrap());
    small.size = Some(SizeRule::Under(10));
    assert_eq!(search(&finder, small).paths(), [root.join("petit.txt")]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn subfolders_off_stays_at_the_top() {
    let root = temp("top");
    write(&root.join("rapport.txt"), b"a");
    write(&root.join("2024/rapport.txt"), b"b");
    std::fs::create_dir_all(root.join("rapports")).unwrap();
    let mut top = rule("rapport", root.to_str().unwrap());
    top.subfolders = false;
    let run = search(&real(), top.clone());
    assert_eq!(
        run.paths(),
        [root.join("rapport.txt"), root.join("rapports")]
    );

    top.folders = false;
    assert_eq!(
        search(&real(), top.clone()).paths(),
        [root.join("rapport.txt")]
    );

    top.subfolders = true;
    assert_eq!(
        search(&real(), top).paths(),
        [root.join("2024/rapport.txt"), root.join("rapport.txt")]
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn hidden_files_follow_the_option() {
    let root = temp("hidden");
    write(&root.join(".cache/note.txt"), b"a");
    write(&root.join(".note.txt"), b"a");
    write(&root.join("note.txt"), b"a");
    let mut r = rule("note", root.to_str().unwrap());
    assert_eq!(search(&real(), r.clone()).paths(), [root.join("note.txt")]);
    r.hidden = true;
    assert_eq!(search(&real(), r).found.len(), 3);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn content_found_in_order_cheapest_first() {
    let fake = Fake::new()
        .dir(
            "/d",
            vec![
                file("a.txt", 30),
                file("b.log", 30),
                file("enorme.txt", 50_000),
                file("c.txt", 30),
                folder("sous"),
            ],
        )
        .dir("/d/sous", vec![file("d.txt", 30)])
        .content("/d/a.txt", b"la facture de mars")
        .content("/d/b.log", b"facture")
        .content("/d/enorme.txt", b"facture")
        .content("/d/c.txt", b"rien ici")
        .content("/d/sous/d.txt", b"FACTURE");
    let (finder, fake) = finder(fake);
    let mut r = rule("*.txt", "/d");
    r.content = content("facture");
    r.size = Some(SizeRule::Under(1000));
    let run = search(&finder, r);
    assert_eq!(run.paths(), paths(&["/d/a.txt", "/d/sous/d.txt"]));
    let mut opened = fake.opened();
    opened.sort();
    assert_eq!(
        opened,
        paths(&["/d/a.txt", "/d/c.txt", "/d/sous/d.txt"]),
        "neither the wrong name nor the wrong size is read"
    );
    assert_eq!(run.end.read, 5);
    assert!(
        !run.found.iter().any(|f| f.entry.is_dir()),
        "a folder has no content"
    );
}

#[test]
fn online_only_is_skipped_and_counted() {
    let online = Entry::new("cloud.txt", EntryKind::File, 30, 1_000, OFFLINE);
    let recall = Entry::new("rappel.txt", EntryKind::File, 30, 1_000, 0x40_0000);
    let fake = Fake::new()
        .dir("/d", vec![online, recall, file("ici.txt", 30)])
        .content("/d/cloud.txt", b"facture")
        .content("/d/rappel.txt", b"facture")
        .content("/d/ici.txt", b"facture");
    let (finder, fake) = finder(fake);
    let mut r = rule("", "/d");
    r.content = content("facture");
    let run = search(&finder, r);
    assert_eq!(run.paths(), paths(&["/d/ici.txt"]));
    assert_eq!(run.end.online, 2);
    assert_eq!(fake.opened(), paths(&["/d/ici.txt"]), "never opened");

    // without a content, it is found by its name and nothing is counted
    let run = search(&finder, rule("cloud", "/d"));
    assert_eq!(run.paths(), paths(&["/d/cloud.txt"]));
    assert_eq!(run.end.online, 0);
}

#[test]
fn refused_and_locked_are_counted_not_fatal() {
    let fake = Fake::new()
        .dir(
            "/d",
            vec![
                file("refuse.txt", 9),
                file("verrou.txt", 9),
                file("parti.txt", 9),
                folder("x"),
            ],
        )
        .dir("/d/x", vec![file("ok.txt", 9)])
        .skip("/d/refuse.txt", FindSkip::Refused)
        .skip("/d/verrou.txt", FindSkip::Locked)
        .skip("/d/parti.txt", FindSkip::Gone)
        .content("/d/x/ok.txt", b"facture");
    let (finder, _) = finder(fake);
    let mut r = rule("", "/d");
    r.content = content("facture");
    let run = search(&finder, r);
    assert_eq!(run.paths(), paths(&["/d/x/ok.txt"]));
    assert_eq!(run.end.refused, 2, "refused and locked, not the one gone");
    assert!(!run.end.stopped);
}

#[test]
fn a_folder_that_cannot_be_listed_is_left_out() {
    let fake = Fake::new()
        .dir("/d", vec![folder("interdit"), file("ok.txt", 1)])
        .skip("/d/interdit", FindSkip::Refused);
    let (finder, _) = finder(fake);
    let run = search(&finder, rule("ok", "/d"));
    assert_eq!(run.paths(), paths(&["/d/ok.txt"]));
}

#[test]
fn slow_regex_is_cut() {
    let big = vec![b'a'; 3 * BLOCK + 10];
    let mut fake = Fake::new()
        .dir(
            "/d",
            vec![file("facture.pdf", big.len() as u64), file("ok.txt", 20)],
        )
        .content("/d/facture.pdf", &big)
        .content("/d/ok.txt", b"aaz");
    fake.slow = paths(&["/d/facture.pdf"]);
    let (finder, fake) = finder(fake);
    let mut r = rule("", "/d");
    r.content = Some(ContentRule {
        text: "(a|aa)+z".into(),
        case: true,
        whole_words: false,
        regex: true,
    });
    let run = search(&finder, r);
    assert_eq!(run.paths(), paths(&["/d/ok.txt"]));
    assert_eq!(run.end.slow, paths(&["/d/facture.pdf"]));
    assert!(!run.end.stopped);
    // two blocks at 600 ms each: past 1 s after the second, the third is not read
    let blocks = fake.blocks_read.load(Ordering::Relaxed);
    assert!(blocks < 6, "{blocks} reads");
}

#[cfg(unix)]
#[test]
fn links_outside_are_not_followed() {
    let base = temp("links");
    let root = base.join("cherche");
    let outside = base.join("ailleurs");
    write(&root.join("dedans/facture.txt"), b"facture");
    write(&outside.join("facture-dehors.txt"), b"facture");
    std::os::unix::fs::symlink(&outside, root.join("lien")).unwrap();
    std::os::unix::fs::symlink(
        outside.join("facture-dehors.txt"),
        root.join("facture-lien.txt"),
    )
    .unwrap();
    std::os::unix::fs::symlink(&root, root.join("dedans/boucle")).unwrap();

    let run = search(&real(), rule("facture", root.to_str().unwrap()));
    assert_eq!(
        run.paths(),
        [
            root.join("dedans/facture.txt"),
            root.join("facture-lien.txt")
        ],
        "the link itself is a name, its folder is not entered"
    );

    let mut by_content = rule("", root.to_str().unwrap());
    by_content.content = content("facture");
    let run = search(&real(), by_content);
    assert_eq!(
        run.paths(),
        [root.join("dedans/facture.txt")],
        "a link's content is not read"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn archive_names_found_and_opened_as_archive_folder() {
    let mut fake = Fake::new().dir("/d", vec![file("docs.zip", 500), file("autre.txt", 5)]);
    fake.members.insert(
        PathBuf::from("/d/docs.zip"),
        vec![
            Member {
                inner: "2024".into(),
                entry: folder("2024"),
            },
            Member {
                inner: "2024/facture.pdf".into(),
                entry: file("facture.pdf", 42),
            },
            Member {
                inner: "lisez-moi.txt".into(),
                entry: file("lisez-moi.txt", 3),
            },
        ],
    );
    let (finder, fake) = finder(fake);

    assert!(
        search(&finder, rule("facture", "/d")).found.is_empty(),
        "not in archives by default"
    );
    assert!(fake.asked_members.lock().unwrap().is_empty());

    let mut r = rule("facture", "/d");
    r.in_archives = true;
    let run = search(&finder, r.clone());
    assert_eq!(
        run.found,
        [Found {
            path: PathBuf::from("/d/docs.zip"),
            entry: file("facture.pdf", 42),
            inside: Some("2024/facture.pdf".into()),
        }]
    );
    assert!(fake.opened().is_empty(), "names only: no member read");

    r.subfolders = false;
    assert!(
        search(&finder, r.clone()).found.is_empty(),
        "top of the archive only"
    );

    // the real thing: a zip made on the disk
    let root = temp("zip");
    write(&root.join("src/2024/facture-moreau.pdf"), b"%PDF");
    let zip = root.join("docs.zip");
    hold_archive::compress(
        &[root.join("src")],
        &zip,
        hold_archive::Format::Zip,
        1,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    std::fs::remove_dir_all(root.join("src")).unwrap();
    let mut r = rule("moreau", root.to_str().unwrap());
    r.in_archives = true;
    let run = search(&real(), r);
    assert_eq!(run.found.len(), 1, "{:?}", run.found);
    assert_eq!(run.found[0].path, zip);
    assert_eq!(
        run.found[0].inside.as_deref(),
        Some("src/2024/facture-moreau.pdf")
    );
    assert_eq!(run.found[0].entry.size, 4);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn online_only_archive_is_skipped_before_any_read() {
    let cloud = Entry::new("docs.zip", EntryKind::File, 500, 1_000, OFFLINE);
    let cloud_doc = Entry::new("note.bin", EntryKind::File, 500, 1_000, OFFLINE);
    let mut fake = Fake::new().dir("/d", vec![cloud, cloud_doc]);
    fake.members.insert(
        PathBuf::from("/d/docs.zip"),
        vec![Member {
            inner: "facture.pdf".into(),
            entry: file("facture.pdf", 1),
        }],
    );
    let (finder, fake) = finder(fake);
    let mut r = rule("facture", "/d");
    r.in_archives = true;
    let run = search(&finder, r);
    assert!(run.found.is_empty());
    assert!(
        fake.asked_members.lock().unwrap().is_empty(),
        "not even its first bytes"
    );
    assert!(fake.opened().is_empty());
    assert_eq!(
        run.end.online, 1,
        "the archive by its name; not the other file"
    );
}

#[test]
fn stop_ends_within_100_ms() {
    // a wide, deep tree (259 folders), each listing slow
    let mut fake = Fake::new();
    let mut level = vec![PathBuf::from("/d")];
    for depth in 0..4 {
        let mut next = Vec::new();
        for dir in &level {
            let mut entries = vec![file("facture.txt", 1)];
            if depth < 3 {
                for k in 0..6 {
                    entries.push(folder(&k.to_string()));
                    next.push(dir.join(k.to_string()));
                }
            }
            fake.dirs.insert(dir.clone(), entries);
        }
        level = next;
    }
    fake.delay = Duration::from_millis(40);
    let (finder, _) = finder(fake);
    let (sink, rx) = sink();
    finder.start(TabId(3), 7, rule("facture", "/d"), utc(), sink);
    std::thread::sleep(Duration::from_millis(150));
    let asked = Instant::now();
    finder.stop(TabId(3));
    let run = collect(&rx);
    let took = asked.elapsed();
    assert!(took < Duration::from_millis(100), "{took:?}");
    assert!(run.end.stopped);
    assert_eq!(run.end.found, run.found.len() as u64);
    std::thread::sleep(Duration::from_millis(200));
    assert!(rx.try_recv().is_err(), "nothing after the end");
}

#[test]
fn progress_never_more_than_10_a_second() {
    let mut fake = Fake::new();
    let mut top = Vec::new();
    for d in 0..120 {
        top.push(folder(&d.to_string()));
        fake.dirs.insert(
            PathBuf::from(format!("/d/{d}")),
            vec![file("a.txt", 1), file("b.txt", 1)],
        );
    }
    fake.dirs.insert(PathBuf::from("/d"), top);
    fake.delay = Duration::from_millis(25);
    let (finder, _) = finder(fake);
    let started = Instant::now();
    let run = search(&finder, rule("a", "/d"));
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(300),
        "long enough to say something: {took:?}"
    );
    let said = run.progress.len() as u128;
    assert!(said >= 2, "{said}");
    assert!(said <= took.as_millis() / 100 + 1, "{said} in {took:?}");
    assert!(run.progress.windows(2).all(|w| w[0].0.read <= w[1].0.read));
    assert_eq!(run.end.read, 240);
    assert_eq!(run.found.len(), 120);
    // (on a busy machine, the first word may come before the walk has begun: nowhere, nothing read)
    assert!(
        run.progress
            .iter()
            .all(|(p, _)| p.at.starts_with("/d") || (p.at.as_os_str().is_empty() && p.read == 0)),
        "{:?}",
        run.progress
    );
}

#[test]
fn results_come_by_batches_of_200_at_most() {
    let entries: Vec<Entry> = (0..1000).map(|i| file(&format!("f{i}.txt"), 1)).collect();
    let (finder, _) = finder(Fake::new().dir("/d", entries));
    let run = search(&finder, rule("", "/d"));
    assert_eq!(run.found.len(), 1000);
    assert!(run.batches.iter().all(|&b| b <= BATCH), "{:?}", run.batches);
}

#[test]
fn one_search_per_tab_the_new_one_replaces_the_old() {
    let mut fake = Fake::new()
        .dir("/lent", vec![folder("a")])
        .dir("/lent/a", vec![file("x.txt", 1)])
        .dir("/vite", vec![file("x.txt", 1)]);
    fake.delay = Duration::from_millis(100);
    let (finder, _) = finder(fake);
    let (sink, rx) = sink();
    finder.start(TabId(1), 1, rule("x", "/lent"), utc(), sink.clone());
    std::thread::sleep(Duration::from_millis(20));
    finder.start(TabId(1), 2, rule("x", "/vite"), utc(), sink.clone());
    finder.start(TabId(2), 1, rule("x", "/vite"), utc(), sink);
    let mut ends = Vec::new();
    while let Ok((tab, generation, event)) = rx.recv_timeout(Duration::from_secs(2)) {
        if let Event::Ended(end) = event {
            ends.push((tab, generation, end.stopped));
        }
        if ends.len() == 2 {
            break;
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    while let Ok((tab, generation, _)) = rx.try_recv() {
        assert_ne!(
            (tab, generation),
            (TabId(1), 1),
            "the replaced search says nothing"
        );
    }
    ends.sort_by_key(|e| e.0);
    assert_eq!(ends, [(TabId(1), 2, false), (TabId(2), 1, false)]);
}

#[test]
fn a_bad_rule_ends_at_once_with_its_error() {
    let (finder, fake) = finder(Fake::new().dir("/d", vec![file("a", 1)]));
    let mut r = rule("", "/d");
    r.content = Some(ContentRule {
        text: "(".into(),
        case: false,
        whole_words: false,
        regex: true,
    });
    let run = search(&finder, r);
    assert_eq!(
        run.end.rule_error,
        Some(hold_core::search::ContentError::Invalid)
    );
    assert!(fake.listed.lock().unwrap().is_empty());
}

#[test]
fn folders_under_another_are_walked_once() {
    let fake = Fake::new()
        .dir("/d", vec![folder("p")])
        .dir("/d/p", vec![file("x.txt", 1)]);
    let (finder, _) = finder(fake);
    let mut r = rule("x", "/d");
    r.places = Places::Folders(paths(&["/d", "/d/p", "/d"]));
    assert_eq!(search(&finder, r).paths(), paths(&["/d/p/x.txt"]));
}

#[test]
fn past_the_most_results_a_walk_ends_truncated() {
    let entries: Vec<Entry> = (0..MAX_FOUND + 50)
        .map(|i| file(&format!("f{i}"), 1))
        .collect();
    let (past, _) = finder(Fake::new().dir("/d", entries));
    let run = search(&past, rule("", "/d"));
    assert_eq!(run.found.len(), MAX_FOUND);
    assert_eq!(run.end.found, MAX_FOUND as u64);
    assert!(run.end.truncated && !run.end.stopped);

    let entries: Vec<Entry> = (0..MAX_FOUND).map(|i| file(&format!("f{i}"), 1)).collect();
    let (exact, _) = finder(Fake::new().dir("/d", entries));
    let run = search(&exact, rule("", "/d"));
    assert_eq!(run.found.len(), MAX_FOUND);
    assert!(!run.end.truncated, "exactly as many is all of them");
}

/// A flat view (spec of the flat view, decision 10): every file of the folder, without the
/// search's cap, walked even where the index knows the folder.
#[test]
fn a_flat_view_walks_every_file_without_the_cap_nor_the_index() {
    let entries: Vec<Entry> = (0..MAX_FOUND + 50)
        .map(|i| file(&format!("f{i}"), 1))
        .collect();
    let index = Arc::new(FakeIndex {
        hits: vec![hit("/idx/indexed.txt", false)],
        ..FakeIndex::default()
    });
    let (finder, _) = finder_with(Fake::new().dir("/idx", entries), index.clone());
    let mut r = rule("", "/idx");
    r.folders = false;
    let (sink, rx) = sink();
    finder.start_flat(TabId(1), 1, r, utc(), sink);
    let run = collect(&rx);
    assert!(!run.end.by_index && index.asked.lock().unwrap().is_empty());
    assert_eq!(run.found.len(), MAX_FOUND + 50);
    assert_eq!(run.end.found, (MAX_FOUND + 50) as u64);
    assert!(!run.end.truncated && !run.end.stopped);
}

#[test]
fn past_the_most_results_the_index_ends_truncated() {
    let many = |n: usize| -> Arc<FakeIndex> {
        Arc::new(FakeIndex {
            hits: (0..n).map(|i| hit(&format!("/idx/f{i}"), false)).collect(),
            ..FakeIndex::default()
        })
    };
    let (finder, _) = finder_with(Fake::new(), many(MAX_FOUND + 50));
    let run = search(&finder, Advanced::named("", Places::Indexed));
    assert!(run.end.by_index);
    assert_eq!(run.found.len(), MAX_FOUND);
    assert_eq!(run.end.found, MAX_FOUND as u64);
    assert!(run.end.truncated && !run.end.stopped);

    let (exact, _) = finder_with(Fake::new(), many(MAX_FOUND));
    let run = search(&exact, Advanced::named("", Places::Indexed));
    assert_eq!(run.found.len(), MAX_FOUND);
    assert!(!run.end.truncated, "exactly as many is all of them");
}

#[test]
fn folders_left_out_do_not_take_the_index_results_room() {
    // the index ranks folders first here: asked for the most results alone, it would give
    // folders only, and the files after them would be lost
    let mut hits: Vec<Hit> = (0..MAX_FOUND)
        .map(|i| hit(&format!("/idx/d{i}"), true))
        .collect();
    hits.extend((0..5).map(|i| hit(&format!("/idx/f{i}"), false)));
    let index = Arc::new(FakeIndex {
        hits,
        ..FakeIndex::default()
    });
    let (finder, _) = finder_with(Fake::new(), index);
    let mut r = Advanced::named("", Places::Indexed);
    r.folders = false;
    let run = search(&finder, r);
    assert_eq!(run.found.len(), 5);
    assert!(!run.end.truncated);
}

#[test]
fn content_is_searched_to_the_end_of_the_file_and_across_blocks() {
    // a Windows-1252 file ending on an accent
    let mut at_block = vec![b' '; BLOCK - 7];
    at_block.extend_from_slice(b"facture");
    let mut cut_word = at_block.clone();
    cut_word.extend_from_slice(b"s de mars");
    let fake = Fake::new()
        .dir(
            "/d",
            vec![
                file("ansi.txt", 9),
                file("pile.txt", BLOCK as u64),
                file("coupe.txt", (BLOCK + 9) as u64),
            ],
        )
        .content("/d/ansi.txt", b"un caf\xe9")
        .content("/d/pile.txt", &at_block)
        .content("/d/coupe.txt", &cut_word);
    let (finder, _) = finder(fake);
    let mut r = rule("", "/d");
    r.content = content("café");
    assert_eq!(search(&finder, r.clone()).paths(), paths(&["/d/ansi.txt"]));
    r.content = Some(ContentRule {
        whole_words: true,
        ..content("facture").unwrap()
    });
    assert_eq!(
        search(&finder, r).paths(),
        paths(&["/d/pile.txt"]),
        "a whole word ending a file of one block is found; one cut by the block's end is not"
    );
}

#[test]
fn a_folder_under_another_is_searched_too_without_subfolders() {
    let fake = Fake::new()
        .dir("/d", vec![file("rapport.txt", 1), folder("2024")])
        .dir("/d/2024", vec![file("rapport.txt", 1)]);
    let (finder, fake) = finder(fake);
    let mut r = Advanced::named("rapport", Places::Folders(paths(&["/d", "/d/2024"])));
    r.subfolders = false;
    assert_eq!(
        search(&finder, r.clone()).paths(),
        paths(&["/d/2024/rapport.txt", "/d/rapport.txt"])
    );
    fake.listed.lock().unwrap().clear();
    r.subfolders = true;
    assert_eq!(
        search(&finder, r).paths(),
        paths(&["/d/2024/rapport.txt", "/d/rapport.txt"])
    );
    let mut listed = fake.listed.lock().unwrap().clone();
    listed.sort();
    assert_eq!(listed, paths(&["/d", "/d/2024"]), "each folder once");
}

#[test]
fn roots_compare_paths_without_case_as_windows() {
    let p = |list: &[&str]| -> Vec<PathBuf> { list.iter().map(PathBuf::from).collect() };
    assert_eq!(
        walk::roots(&p(&[r"C:\A", r"c:\a\b", r"C:\a"]), true),
        p(&[r"C:\A"])
    );
    assert_eq!(
        walk::roots(&p(&[r"C:\A", r"c:\a\b", r"C:\a"]), false),
        p(&[r"C:\A", r"c:\a\b"])
    );
    assert_eq!(
        walk::roots(&p(&[r"C:\Ab", r"C:\a"]), true),
        p(&[r"C:\Ab", r"C:\a"]),
        "a name that starts like another is not under it"
    );
}

#[test]
fn files_only_are_asked_of_the_index_within_the_most_results() {
    // more folders than the most results, ranked before the files
    let mut hits: Vec<Hit> = (0..MAX_FOUND + 1)
        .map(|i| hit(&format!("/idx/d{i}"), true))
        .collect();
    hits.extend((0..5).map(|i| hit(&format!("/idx/f{i}"), false)));
    let index = Arc::new(FakeIndex {
        hits,
        ..FakeIndex::default()
    });
    let (finder, _) = finder_with(Fake::new(), index.clone());
    let mut r = Advanced::named("", Places::Indexed);
    r.folders = false;
    let run = search(&finder, r);
    assert_eq!(run.found.len(), 5);
    assert!(!run.end.truncated);
    let asked = index.asked_max.lock().unwrap().clone();
    assert_eq!(asked, [(false, MAX_FOUND + 1)], "files only, never more");
    let run = search(&finder, Advanced::named("", Places::Indexed));
    assert!(run.end.truncated);
    assert_eq!(index.asked_max.lock().unwrap()[1], (true, MAX_FOUND + 1));
}

#[test]
fn an_unreadable_archive_is_counted_refused() {
    let root = temp("bad-zip");
    write(
        &root.join("abime.zip"),
        b"PK\x03\x04 ceci n'est pas une archive",
    );
    write(&root.join("note.txt"), b"PK");
    let mut r = rule("", root.to_str().unwrap());
    r.in_archives = true;
    let run = search(&real(), r);
    assert_eq!(run.end.refused, 1, "the damaged archive, not the text file");
    assert_eq!(run.found.len(), 2, "both still found by their names");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_folder_asked_for_that_cannot_be_listed_is_said_unread() {
    let run = |fake: Fake| {
        let finder = Finder::new(Arc::new(Disk(Arc::new(fake))), Arc::new(NoIndex));
        let rule = Advanced::named("x", Places::Folders(vec![PathBuf::from("/d")]));
        search(&finder, rule).end
    };
    assert!(run(Fake::new()).unread, "the folder itself");
    assert!(!run(Fake::new().dir("/d", vec![])).unread, "empty is read");
    let below = Fake::new().dir("/d", vec![folder("refusé")]);
    assert!(!run(below).unread, "one under it is left out, as before");
}

/// A flat view reads the hidden files whatever Ctrl H says (the list shows them or not, as in a
/// folder), but a hidden subfolder only when Ctrl H shows them (spec of the flat view, decision
/// 11).
#[test]
fn a_flat_view_reads_hidden_files_and_hidden_folders_only_when_shown() {
    let hidden_file = Entry::new("caché.txt", EntryKind::File, 1, 1_000, attrs::HIDDEN);
    let hidden_dir = Entry::new(
        "cachés",
        EntryKind::Dir,
        0,
        1_000,
        attrs::DIRECTORY | attrs::HIDDEN,
    );
    let fake = || {
        Fake::new()
            .dir(
                "/d",
                vec![file("x.txt", 1), hidden_file.clone(), hidden_dir.clone()],
            )
            .dir("/d/cachés", vec![file("dedans.txt", 1)])
    };
    let read = |shown: bool| {
        let (finder, _) = finder(fake());
        let mut r = rule("", "/d");
        r.folders = false;
        r.hidden = shown;
        let (sink, rx) = sink();
        finder.start_flat(TabId(1), 1, r, utc(), sink);
        let mut got = collect(&rx).paths();
        got.sort();
        got
    };
    assert_eq!(read(false), paths(&["/d/caché.txt", "/d/x.txt"]));
    assert_eq!(
        read(true),
        paths(&["/d/caché.txt", "/d/cachés/dedans.txt", "/d/x.txt"])
    );
    // a search keeps skipping both
    let (finder, _) = finder(fake());
    let mut r = rule("", "/d");
    r.folders = false;
    assert_eq!(search(&finder, r).paths(), paths(&["/d/x.txt"]));
}

/// The folders read and those that could not be (spec of the flat view, « La ligne grise »):
/// counted, the root among them; a folder refused named with why, one gone since not.
#[test]
fn the_folders_read_are_counted_and_those_unreadable_named() {
    let fake = Fake::new()
        .dir(
            "/d",
            vec![
                folder("a"),
                folder("refusé"),
                folder("parti"),
                file("x.txt", 1),
            ],
        )
        .dir("/d/a", vec![folder("b"), file("y.txt", 1)])
        .dir("/d/a/b", vec![])
        .skip("/d/refusé", FindSkip::Refused);
    let (finder, _) = finder(fake);
    let run = search(&finder, rule("", "/d"));
    assert_eq!(run.end.dirs, 3, "/d, /d/a, /d/a/b");
    assert_eq!(
        run.end.unreadable,
        vec![(PathBuf::from("/d/refusé"), FindSkip::Refused)]
    );
    assert!(!run.end.unread);
    assert!(run.progress.iter().all(|(p, _)| p.dirs <= 3));
}
