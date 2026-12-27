//! The indexer on a fake disk: a tree in memory, a fake change journal, a clock and an idle
//! time the tests move by hand.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicU64;

use super::*;

const DIRECTORY: u32 = 0x10;

#[derive(Default)]
struct FakeJournal {
    id: u64,
    first: i64,
    next: i64,
    /// (record, folder id)
    records: Vec<(i64, u64)>,
    /// Folders counted as changed on top of the records (a flood).
    flood: usize,
}

struct Fake {
    tree: Mutex<BTreeMap<PathBuf, BTreeMap<String, index::Listed>>>,
    next_id: AtomicU64,
    clock: Mutex<Instant>,
    idle: Mutex<Duration>,
    volumes: Mutex<HashMap<PathBuf, VolumeFacts>>,
    journals: Mutex<HashMap<PathBuf, FakeJournal>>,
    watchers: Mutex<HashMap<PathBuf, Arc<Changed>>>,
    live_watches: Arc<AtomicUsize>,
    /// Listing this folder waits until it is cleared.
    gate: Mutex<Vec<PathBuf>>,
    gate_open: Condvar,
    /// Listings of each folder.
    lists: Mutex<HashMap<PathBuf, usize>>,
    max_asked: AtomicUsize,
    /// Listings under way.
    listing: AtomicUsize,
}

struct WatchGuard(Arc<AtomicUsize>);

impl Drop for WatchGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn d() -> PathBuf {
    PathBuf::from(r"D:\")
}

fn c() -> PathBuf {
    PathBuf::from(r"C:\")
}

fn e() -> PathBuf {
    PathBuf::from(r"E:\")
}

impl Fake {
    fn new() -> Arc<Fake> {
        Arc::new(Fake {
            tree: Mutex::new(BTreeMap::new()),
            next_id: AtomicU64::new(100),
            clock: Mutex::new(Instant::now()),
            idle: Mutex::new(Duration::ZERO),
            volumes: Mutex::new(HashMap::new()),
            journals: Mutex::new(HashMap::new()),
            watchers: Mutex::new(HashMap::new()),
            live_watches: Arc::new(AtomicUsize::new(0)),
            gate: Mutex::new(Vec::new()),
            gate_open: Condvar::new(),
            lists: Mutex::new(HashMap::new()),
            max_asked: AtomicUsize::new(0),
            listing: AtomicUsize::new(0),
        })
    }

    /// A volume at `root`: NTFS with a journal, or exFAT without.
    fn volume(&self, root: &Path, journaled: bool) {
        let fs = if journaled { "NTFS" } else { "exFAT" };
        lock(&self.volumes).insert(
            root.to_path_buf(),
            VolumeFacts {
                fs: fs.into(),
                external: !journaled,
                fixed: true,
                journaled,
                spinning: Some(false),
            },
        );
        lock(&self.tree).entry(root.to_path_buf()).or_default();
        if journaled {
            lock(&self.journals).insert(
                root.to_path_buf(),
                FakeJournal {
                    id: 1,
                    first: 0,
                    next: 10,
                    ..FakeJournal::default()
                },
            );
        }
    }

    fn add(&self, path: &Path, dir: bool) {
        let parent = path.parent().unwrap().to_path_buf();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let mut t = lock(&self.tree);
        let file_id = if dir {
            t.entry(path.to_path_buf()).or_default();
            self.next_id.fetch_add(1, Ordering::Relaxed)
        } else {
            0
        };
        t.entry(parent).or_default().insert(
            name.clone(),
            index::Listed {
                name,
                attrs: if dir { DIRECTORY } else { 0x20 },
                reparse_tag: 0,
                file_id,
            },
        );
    }

    fn dir(&self, root: &Path, rel: &str) -> PathBuf {
        let p = root.join(rel);
        self.add(&p, true);
        p
    }

    fn file(&self, root: &Path, rel: &str) -> PathBuf {
        let p = root.join(rel);
        self.add(&p, false);
        p
    }

    fn id_of(&self, dir: &Path) -> u64 {
        let parent = dir.parent().unwrap();
        let name = dir.file_name().unwrap().to_string_lossy();
        lock(&self.tree)[parent][name.as_ref()].file_id
    }

    /// The journal records a change in folder `dir`.
    fn touch(&self, root: &Path, dir: &Path) {
        let id = self.id_of(dir);
        let mut j = lock(&self.journals);
        let j = j.get_mut(root).unwrap();
        j.records.push((j.next, id));
        j.next += 1;
    }

    fn advance(&self, by: Duration) {
        *lock(&self.clock) += by;
    }

    fn set_idle(&self, idle: Duration) {
        *lock(&self.idle) = idle;
    }

    fn lists_of(&self, dir: &Path) -> usize {
        lock(&self.lists).get(dir).copied().unwrap_or(0)
    }

    fn close_gate(&self, dir: &Path) {
        lock(&self.gate).push(dir.to_path_buf());
    }

    fn open_gate(&self) {
        lock(&self.gate).clear();
        self.gate_open.notify_all();
    }

    /// Tells the watcher of `root` that something changed in `dir`.
    fn report(&self, root: &Path, dir: Option<PathBuf>) {
        let w = lock(&self.watchers).get(root).cloned();
        (w.expect("a watcher on the root"))(dir);
    }
}

impl IndexDirs for Fake {
    fn list(&self, dir: &Path) -> Option<Vec<index::Listed>> {
        *lock(&self.lists).entry(dir.to_path_buf()).or_default() += 1;
        self.listing.fetch_add(1, Ordering::SeqCst);
        let mut g = lock(&self.gate);
        while g.iter().any(|x| x == dir) {
            g = self
                .gate_open
                .wait(g)
                .unwrap_or_else(PoisonError::into_inner);
        }
        drop(g);
        let out = lock(&self.tree)
            .get(dir)
            .map(|m| m.values().cloned().collect());
        self.listing.fetch_sub(1, Ordering::SeqCst);
        out
    }

    fn file_id(&self, _path: &Path) -> Option<u64> {
        None
    }

    fn spinning(&self, _root: &Path) -> bool {
        false
    }
}

impl IndexSource for Fake {
    fn volume(&self, root: &Path) -> Option<VolumeFacts> {
        lock(&self.volumes).get(root).cloned()
    }

    fn journal(&self, root: &Path) -> Option<Journal> {
        lock(&self.journals).get(root).map(|j| Journal {
            id: j.id,
            first: j.first,
            next: j.next,
        })
    }

    fn changed_folders(
        &self,
        root: &Path,
        id: u64,
        from: i64,
        max: usize,
    ) -> Result<(HashSet<u64>, i64), Gap> {
        self.max_asked.store(max, Ordering::Relaxed);
        let g = lock(&self.journals);
        let j = g.get(root).ok_or(Gap::Unreadable)?;
        if j.id != id || from < j.first || from > j.next {
            return Err(Gap::Lost);
        }
        let set: HashSet<u64> = j
            .records
            .iter()
            .filter(|(usn, _)| *usn >= from)
            .map(|(_, f)| *f)
            .collect();
        if set.len() + j.flood > max {
            return Err(Gap::Lost);
        }
        Ok((set, j.next))
    }

    fn watch(&self, root: &Path, changed: Changed) -> Option<Box<dyn Send>> {
        lock(&self.watchers).insert(root.to_path_buf(), Arc::new(changed));
        self.live_watches.fetch_add(1, Ordering::Relaxed);
        Some(Box::new(WatchGuard(self.live_watches.clone())))
    }

    fn idle_for(&self) -> Duration {
        *lock(&self.idle)
    }

    fn now(&self) -> Instant {
        *lock(&self.clock)
    }
}

/// Every state told, the last one last; what was last told of the drives.
#[derive(Default)]
struct Sink(
    Mutex<Vec<Vec<(PathBuf, RootState)>>>,
    Mutex<Vec<DriveIndex>>,
);

impl IndexSink for Sink {
    fn state(&self, roots: Vec<(PathBuf, RootState)>) {
        lock(&self.0).push(roots);
    }

    fn drives(&self, drives: Vec<DriveIndex>) {
        *lock(&self.1) = drives;
    }
}

impl Sink {
    fn of(&self, root: &Path) -> Option<RootState> {
        lock(&self.0)
            .last()?
            .iter()
            .find(|(r, _)| r == root)
            .map(|(_, s)| *s)
    }
}

fn drive(root: &Path, kind: DriveKind) -> Drive {
    let letter = root.to_string_lossy().chars().next().unwrap();
    Drive {
        root: root.to_path_buf(),
        letter,
        label: String::new(),
        kind,
        total: 0,
        free: 0,
        no_media: false,
        share: None,
    }
}

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn temp_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("hold-indexer-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

const FAST: Timing = Timing {
    tick: Duration::from_millis(5),
    search_wait: Duration::from_secs(2),
};

struct Test {
    sink: Arc<Sink>,
    dir: PathBuf,
    ix: Indexer,
}

fn start_excluding(fake: &Arc<Fake>, dir: &Path, excluded: Excluded) -> Test {
    let sink = Arc::new(Sink::default());
    let ix = Indexer::start(
        fake.clone(),
        sink.clone(),
        dir.to_path_buf(),
        IndexRoots::default(),
        excluded,
        FAST,
    );
    Test {
        sink,
        dir: dir.to_path_buf(),
        ix,
    }
}

fn start(fake: &Arc<Fake>, dir: &Path, extra: &[char], timing: Timing) -> Test {
    let sink = Arc::new(Sink::default());
    let ix = Indexer::start(
        fake.clone(),
        sink.clone(),
        dir.to_path_buf(),
        IndexRoots {
            added: extra.to_vec(),
            skipped: Vec::new(),
        },
        Excluded::default(),
        timing,
    );
    Test {
        sink,
        dir: dir.to_path_buf(),
        ix,
    }
}

/// Saves an index of `root` as the fake tree is now, at journal record `next`.
fn save_index(fake: &Fake, dir: &Path, root: &Path, next: Option<i64>) {
    let mut ix = Index::build(
        root,
        fake,
        &Excluded::default(),
        &AtomicBool::new(false),
        &AtomicUsize::new(0),
    );
    ix.set_journal(next.map(|n| (1, n)));
    ix.save(&file_for(dir, root)).unwrap();
}

fn wait_until(what: &str, mut ok: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < until, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A few rounds of the controller.
fn settle() {
    std::thread::sleep(Duration::from_millis(60));
}

fn job(token: u64, text: &str) -> SearchJob {
    SearchJob {
        token,
        query: Query::parse(text),
        hidden: false,
        max: 100,
    }
}

impl Test {
    fn drives(&self, drives: &[(&Path, DriveKind)]) {
        self.ix
            .drives(drives.iter().map(|(r, k)| drive(r, *k)).collect());
    }

    fn find(&self, text: &str) -> Vec<String> {
        let (tx, rx) = mpsc::channel();
        self.ix.search(
            job(1, text),
            Box::new(move |_, hits| {
                let _ = tx.send(hits);
            }),
        );
        rx.recv_timeout(Duration::from_secs(10))
            .expect("an answer")
            .into_iter()
            .map(|h| h.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    fn state(&self, root: &Path) -> Option<RootState> {
        self.sink.of(root)
    }

    fn saved(&self, root: &Path) -> Option<Index> {
        Index::load(&file_for(&self.dir, root), root).ok()
    }
}

fn names_in(ix: &Index, text: &str) -> Vec<String> {
    ix.search(
        &QueryMatch(&Query::parse(text)),
        None,
        false,
        100,
        &AtomicBool::new(false),
    )
    .unwrap()
    .into_iter()
    .map(|h| h.path.file_name().unwrap().to_string_lossy().into_owned())
    .collect()
}

// ---- the cycle ----

#[test]
fn saved_index_answers_at_once_then_catches_up() {
    let fake = Fake::new();
    fake.volume(&d(), true);
    let projets = fake.dir(&d(), "Projets");
    fake.file(&d(), r"Projets/ancien.txt");
    let dir = temp_dir();
    save_index(&fake, &dir, &d(), Some(10));
    // changed while Hold was closed
    fake.file(&d(), r"Projets/nouveau.txt");
    fake.touch(&d(), &projets);
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("the saved index answers", || {
        t.find("ancien") == ["ancien.txt"]
    });
    wait_until("caught up", || t.find("nouveau") == ["nouveau.txt"]);
    assert_eq!(t.state(&d()), Some(RootState::Ready));
    // from the journal: no walk, only the changed folder listed again
    assert_eq!(fake.lists_of(&d()), 1, "the save's own walk only");
    assert_eq!(fake.lists_of(&projets), 2);
    t.ix.stop();
}

#[test]
fn lost_journal_keeps_answering_and_walks_when_idle() {
    let fake = Fake::new();
    fake.volume(&d(), true);
    fake.file(&d(), "ancien.txt");
    let dir = temp_dir();
    save_index(&fake, &dir, &d(), Some(10));
    fake.file(&d(), "nouveau.txt");
    // the journal was recreated
    lock(&fake.journals).get_mut(&d()).unwrap().id = 2;
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("redo", || t.state(&d()) == Some(RootState::Redo));
    assert_eq!(t.find("ancien"), ["ancien.txt"], "the old index answers");
    settle();
    assert!(t.find("nouveau").is_empty(), "no walk while the PC is used");
    fake.set_idle(IDLE_BEFORE_WALK);
    wait_until("walked", || t.state(&d()) == Some(RootState::Ready));
    assert_eq!(t.find("nouveau"), ["nouveau.txt"]);
    t.ix.stop();
}

#[test]
fn over_200000_folders_is_lost() {
    let fake = Fake::new();
    fake.volume(&d(), true);
    fake.file(&d(), "a.txt");
    let dir = temp_dir();
    save_index(&fake, &dir, &d(), Some(10));
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("followed", || fake.max_asked.load(Ordering::Relaxed) != 0);
    assert_eq!(fake.max_asked.load(Ordering::Relaxed), MAX_FOLDERS);
    assert_eq!(t.state(&d()), Some(RootState::Ready));
    lock(&fake.journals).get_mut(&d()).unwrap().flood = MAX_FOLDERS + 1;
    wait_until("redo", || t.state(&d()) == Some(RootState::Redo));
    t.ix.stop();
}

#[test]
fn unjournaled_root_follows_its_watcher() {
    let fake = Fake::new();
    fake.volume(&e(), false);
    let photos = fake.dir(&e(), "Photos");
    let dir = temp_dir();
    let t = start(&fake, &dir, &['E'], FAST);
    t.drives(&[(&e(), DriveKind::Removable)]);
    wait_until("walked", || t.state(&e()) == Some(RootState::Ready));
    fake.file(&e(), "Photos/plage.jpg");
    assert!(t.find("plage").is_empty());
    fake.report(&e(), Some(photos));
    wait_until("followed", || t.find("plage") == ["plage.jpg"]);
    // a watcher that lost track: walked again (once idle)
    fake.file(&e(), "Photos/montagne.jpg");
    fake.report(&e(), None);
    fake.set_idle(IDLE_BEFORE_WALK);
    wait_until("walked again", || t.find("montagne") == ["montagne.jpg"]);
    t.ix.stop();
}

#[test]
fn network_and_cloud_rewalk_every_30_min() {
    let fake = Fake::new();
    let n = PathBuf::from(r"N:\");
    fake.volume(&n, false);
    fake.file(&n, "plan.pdf");
    let dir = temp_dir();
    let t = start(&fake, &dir, &['N'], FAST);
    t.drives(&[(&n, DriveKind::Network)]);
    wait_until("walked", || t.state(&n) == Some(RootState::Ready));
    // a change the share never reported
    fake.file(&n, "budget.xlsx");
    fake.advance(REWALK_EVERY - Duration::from_secs(60));
    settle();
    assert!(t.find("budget").is_empty());
    assert_eq!(fake.lists_of(&n), 1);
    fake.advance(Duration::from_secs(60));
    wait_until("walked again", || t.find("budget") == ["budget.xlsx"]);
    assert_eq!(fake.lists_of(&n), 2);
    t.ix.stop();
}

#[test]
fn walk_over_5_min_is_given_up_and_root_left_10_min() {
    let fake = Fake::new();
    fake.volume(&e(), false);
    fake.file(&e(), "racine.txt");
    let lent = fake.dir(&e(), "Lent");
    fake.file(&e(), "Lent/dedans.txt");
    fake.close_gate(&lent);
    let dir = temp_dir();
    let t = start(&fake, &dir, &['E'], FAST);
    t.drives(&[(&e(), DriveKind::Removable)]);
    wait_until("walking", || fake.lists_of(&lent) == 1);
    fake.advance(WALK_LIMIT);
    wait_until("given up", || t.state(&e()) == Some(RootState::GivenUp));
    fake.open_gate();
    // what was walked answers
    wait_until("partial", || t.find("racine") == ["racine.txt"]);
    assert!(t.saved(&e()).is_none(), "a walk given up is not written");
    fake.advance(QUIET - Duration::from_secs(60));
    settle();
    assert_eq!(fake.lists_of(&e()), 1, "left alone");
    fake.advance(Duration::from_secs(60));
    wait_until("walked again", || t.state(&e()) == Some(RootState::Ready));
    assert_eq!(fake.lists_of(&e()), 2);
    assert_eq!(t.find("dedans"), ["dedans.txt"]);
    t.ix.stop();
}

#[test]
fn saves_position_every_5_min_whole_every_30() {
    let fake = Fake::new();
    fake.volume(&d(), true);
    let docs = fake.dir(&d(), "Docs");
    let dir = temp_dir();
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("walked and written", || t.saved(&d()).is_some());
    let pos = Index::position_file(&file_for(&dir, &d()));
    fake.advance(POSITION_EVERY - Duration::from_secs(1));
    settle();
    assert!(!pos.exists());
    fake.advance(Duration::from_secs(1));
    wait_until("position written", || pos.exists());
    // a change: written whole 30 minutes after the last write
    fake.file(&d(), "Docs/lettre.odt");
    fake.touch(&d(), &docs);
    wait_until("followed", || t.find("lettre") == ["lettre.odt"]);
    fake.advance(WHOLE_EVERY - Duration::from_secs(1));
    settle();
    assert!(names_in(&t.saved(&d()).unwrap(), "lettre").is_empty());
    fake.advance(Duration::from_secs(1));
    wait_until("written whole", || {
        t.saved(&d())
            .is_some_and(|ix| names_in(&ix, "lettre") == ["lettre.odt"])
    });
    t.ix.stop();
}

#[test]
fn stop_saves_whole() {
    let fake = Fake::new();
    fake.volume(&d(), true);
    let docs = fake.dir(&d(), "Docs");
    let dir = temp_dir();
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("walked", || t.saved(&d()).is_some());
    fake.file(&d(), "Docs/lettre.odt");
    fake.touch(&d(), &docs);
    wait_until("followed", || t.find("lettre") == ["lettre.odt"]);
    t.ix.stop();
    let saved = t.saved(&d()).unwrap();
    assert_eq!(names_in(&saved, "lettre"), ["lettre.odt"]);
    assert_eq!(
        saved.journal(),
        Some((1, 11)),
        "with the journal's position"
    );
}

// ---- searching ----

#[test]
fn keystroke_burst_runs_the_last_only() {
    let fake = Fake::new();
    fake.volume(&d(), true);
    fake.file(&d(), "facture.pdf");
    let dir = temp_dir();
    save_index(&fake, &dir, &d(), Some(10));
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("ready", || t.find("facture").len() == 1);
    let (tx, rx) = mpsc::channel();
    {
        // a refresh holds the index: the first search waits, the others come meanwhile
        let slot = lock(&t.ix.shared.slots)[0].clone();
        let held = write(&slot.index);
        for token in 1..=5 {
            let tx = tx.clone();
            t.ix.search(
                job(token, "facture"),
                Box::new(move |token, hits| {
                    let _ = tx.send((token, hits.len()));
                }),
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(held);
    }
    let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(first, (5, 1));
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
    t.ix.stop();
}

#[test]
fn searches_ready_and_partial_roots_while_building() {
    let fake = Fake::new();
    fake.volume(&c(), true);
    fake.volume(&d(), true);
    fake.file(&c(), "facture-c.pdf");
    fake.file(&d(), "facture-d.pdf");
    let lent = fake.dir(&d(), "Lent");
    fake.file(&d(), "Lent/facture-lente.pdf");
    let dir = temp_dir();
    save_index(&fake, &dir, &c(), Some(10));
    fake.close_gate(&lent);
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&c(), DriveKind::Fixed), (&d(), DriveKind::Fixed)]);
    wait_until("walking D:", || fake.lists_of(&lent) == 1);
    assert_eq!(t.find("facture"), ["facture-c.pdf"]);
    fake.advance(quota::PARTIAL_EVERY);
    wait_until("D: partly searched", || t.find("facture").len() == 2);
    assert_eq!(t.state(&d()), Some(RootState::Building { percent: None }));
    fake.open_gate();
    // WHY wait for the state, not read it once the third name is found: the whole index
    // answers searches as soon as it is put, and the state is told at the end of the round,
    // after the index is written to disk (slow on Windows)
    wait_until("D: told ready", || t.state(&d()) == Some(RootState::Ready));
    assert_eq!(t.find("facture").len(), 3);
    t.ix.stop();
}

#[test]
fn results_of_all_roots_are_merged_by_rank() {
    let fake = Fake::new();
    fake.volume(&c(), true);
    fake.volume(&d(), true);
    fake.file(&c(), "rapport annuel.pdf");
    fake.file(&c(), "vieux rapport.doc");
    fake.dir(&c(), "Windows");
    fake.file(&c(), "Windows/rapport");
    fake.file(&d(), "rapport");
    let dir = temp_dir();
    save_index(&fake, &dir, &c(), Some(10));
    save_index(&fake, &dir, &d(), Some(10));
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&c(), DriveKind::Fixed), (&d(), DriveKind::Fixed)]);
    wait_until("both", || t.find("rapport").len() == 4);
    // exact, start, rest; Windows' folder last
    assert_eq!(
        t.find("rapport"),
        [
            "rapport",
            "rapport annuel.pdf",
            "vieux rapport.doc",
            "rapport"
        ]
    );
    let (tx, rx) = mpsc::channel();
    let mut few = job(2, "rapport");
    few.max = 2;
    t.ix.search(few, Box::new(move |_, hits| tx.send(hits).unwrap()));
    let hits = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].path, d().join("rapport"));
    assert_eq!(hits[0].rank.class, 0);
    t.ix.stop();
}

#[test]
fn removed_drive_leaves_results_and_lets_go() {
    let fake = Fake::new();
    fake.volume(&c(), true);
    fake.volume(&e(), false);
    fake.file(&e(), "cle.txt");
    let dir = temp_dir();
    let t = start(&fake, &dir, &['E'], FAST);
    t.drives(&[(&c(), DriveKind::Fixed), (&e(), DriveKind::Removable)]);
    wait_until("walked", || t.find("cle") == ["cle.txt"]);
    assert_eq!(fake.live_watches.load(Ordering::Relaxed), 1);
    t.drives(&[(&c(), DriveKind::Fixed)]);
    // at once, not at the next round
    assert!(t.find("cle").is_empty());
    wait_until("let go", || fake.live_watches.load(Ordering::Relaxed) == 0);
    wait_until("told", || t.state(&e()).is_none());
    // back: its index (written when let go) answers at once
    t.drives(&[(&c(), DriveKind::Fixed), (&e(), DriveKind::Removable)]);
    wait_until("back", || t.find("cle") == ["cle.txt"]);
    t.ix.stop();
}

#[test]
fn a_held_write_lock_does_not_hang_the_search() {
    let fake = Fake::new();
    fake.volume(&d(), true);
    fake.file(&d(), "facture.pdf");
    let dir = temp_dir();
    save_index(&fake, &dir, &d(), Some(10));
    let timing = Timing {
        search_wait: Duration::from_millis(300),
        ..FAST
    };
    let t = start(&fake, &dir, &[], timing);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("ready", || t.find("facture").len() == 1);
    let slot = lock(&t.ix.shared.slots)[0].clone();
    let held = write(&slot.index);
    let started = Instant::now();
    assert!(t.find("facture").is_empty());
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(300) && took < Duration::from_secs(2),
        "{took:?}"
    );
    drop(held);
    assert_eq!(Timing::default().search_wait, Duration::from_secs(2));
    t.ix.stop();
}

#[test]
fn retry_walks_a_failed_root_again() {
    let fake = Fake::new();
    fake.volume(&e(), false);
    // the root does not list
    lock(&fake.tree).remove(&e());
    let dir = temp_dir();
    let t = start(&fake, &dir, &['E'], FAST);
    t.drives(&[(&e(), DriveKind::Removable)]);
    wait_until("failed", || {
        t.state(&e()) == Some(RootState::Failed { old: false })
    });
    fake.file(&e(), "revenu.txt");
    t.ix.retry('e');
    wait_until("walked again", || t.state(&e()) == Some(RootState::Ready));
    assert_eq!(t.find("revenu"), ["revenu.txt"]);
    t.ix.stop();
}

#[test]
fn a_slow_relisting_holds_nothing_up() {
    // a new folder walked on its own thread: the other drive is followed, the journal's
    // position waits for the folder to be applied
    let fake = Fake::new();
    fake.volume(&c(), true);
    fake.volume(&d(), true);
    let projets = fake.dir(&d(), "Projets");
    let notes = fake.dir(&c(), "Notes");
    let dir = temp_dir();
    save_index(&fake, &dir, &c(), Some(10));
    save_index(&fake, &dir, &d(), Some(10));
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&c(), DriveKind::Fixed), (&d(), DriveKind::Fixed)]);
    wait_until("ready", || t.state(&d()) == Some(RootState::Ready));
    let lent = fake.dir(&d(), "Projets/Lent");
    fake.file(&d(), "Projets/Lent/profond.txt");
    fake.close_gate(&lent);
    fake.touch(&d(), &projets);
    wait_until("walking the new folder", || fake.lists_of(&lent) == 1);
    fake.file(&c(), "Notes/vite.txt");
    fake.touch(&c(), &notes);
    wait_until("C: followed meanwhile", || t.find("vite") == ["vite.txt"]);
    let pos = |root: &Path| {
        lock(&t.ix.shared.slots)
            .iter()
            .find(|s| s.root == root)
            .and_then(|s| read(&s.index).as_ref().and_then(Index::journal))
    };
    assert_eq!(pos(&d()), Some((1, 10)), "not moved before it is applied");
    fake.open_gate();
    wait_until("applied", || t.find("profond") == ["profond.txt"]);
    wait_until("moved after", || pos(&d()) == Some((1, 11)));
    t.ix.stop();
}

#[test]
fn stop_does_not_wait_for_a_stuck_listing() {
    // a share that stops answering in the middle of a walk: Hold still exits
    let fake = Fake::new();
    fake.volume(&e(), false);
    let lent = fake.dir(&e(), "Lent");
    fake.close_gate(&lent);
    let dir = temp_dir();
    let t = start(&fake, &dir, &['E'], FAST);
    t.drives(&[(&e(), DriveKind::Removable)]);
    wait_until("walking", || fake.lists_of(&lent) == 1);
    let at = Instant::now();
    t.ix.stop();
    assert!(at.elapsed() < Duration::from_secs(2), "{:?}", at.elapsed());
    fake.open_gate();
}

#[test]
fn failed_root_whose_journal_reads_again_is_ready() {
    let fake = Fake::new();
    fake.volume(&d(), true);
    fake.file(&d(), "ancien.txt");
    let dir = temp_dir();
    save_index(&fake, &dir, &d(), Some(10));
    // journal recreated and the root unreadable: walked, failed, the old index answers
    lock(&fake.journals).get_mut(&d()).unwrap().id = 2;
    let kept = lock(&fake.tree).remove(&d()).unwrap();
    fake.set_idle(IDLE_BEFORE_WALK);
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("failed", || {
        t.state(&d()) == Some(RootState::Failed { old: true })
    });
    // readable again, the index's journal with it: followed, no longer failed
    lock(&fake.tree).insert(d(), kept);
    lock(&fake.journals).get_mut(&d()).unwrap().id = 1;
    wait_until("ready", || t.state(&d()) == Some(RootState::Ready));
    t.ix.stop();
}

#[test]
fn first_walk_tells_again_as_it_grows() {
    let fake = Fake::new();
    fake.volume(&d(), true);
    let lent = fake.dir(&d(), "Lent");
    fake.file(&d(), "Lent/x.txt");
    fake.close_gate(&lent);
    let dir = temp_dir();
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("walking", || fake.lists_of(&lent) == 1);
    settle();
    let told = lock(&t.sink.0).len();
    settle();
    assert_eq!(lock(&t.sink.0).len(), told, "nothing new: nothing told");
    fake.advance(quota::PARTIAL_EVERY);
    wait_until("told again", || lock(&t.sink.0).len() > told);
    assert_eq!(t.state(&d()), Some(RootState::Building { percent: None }));
    fake.open_gate();
    t.ix.stop();
}

#[test]
fn removed_drive_cancels_its_walk() {
    let fake = Fake::new();
    fake.volume(&e(), false);
    let lent = fake.dir(&e(), "Lent");
    let sous = fake.dir(&e(), "Lent/Sous");
    fake.close_gate(&lent);
    let dir = temp_dir();
    let t = start(&fake, &dir, &['E'], FAST);
    t.drives(&[(&e(), DriveKind::Removable)]);
    wait_until("walking", || fake.lists_of(&lent) == 1);
    t.drives(&[]);
    fake.open_gate();
    settle();
    assert_eq!(
        fake.lists_of(&sous),
        0,
        "the walk stopped at its next folder"
    );
    t.ix.stop();
}

#[test]
fn eject_asked_lets_go_then_takes_back_if_refused() {
    let fake = Fake::new();
    fake.volume(&e(), false);
    fake.file(&e(), "cle.txt");
    let dir = temp_dir();
    let t = start(&fake, &dir, &['E'], FAST);
    t.drives(&[(&e(), DriveKind::Removable)]);
    wait_until("walked", || t.find("cle") == ["cle.txt"]);
    assert_eq!(fake.live_watches.load(Ordering::Relaxed), 1);
    let (tx, rx) = mpsc::channel();
    t.ix.release('e', tx);
    // out of the searches at once
    assert!(t.find("cle").is_empty());
    rx.recv_timeout(Duration::from_secs(10)).expect("told");
    assert_eq!(
        fake.live_watches.load(Ordering::Relaxed),
        0,
        "nothing open on it when Windows is told"
    );
    // the eject refused by another program: the drive still there, taken back later
    settle();
    assert!(t.find("cle").is_empty(), "left alone meanwhile");
    fake.advance(RELEASE_GRACE);
    wait_until("taken back", || t.find("cle") == ["cle.txt"]);
    t.ix.stop();
}

#[test]
fn eject_waits_for_the_walk_to_let_go() {
    let fake = Fake::new();
    fake.volume(&e(), false);
    let lent = fake.dir(&e(), "Lent");
    fake.close_gate(&lent);
    let dir = temp_dir();
    let t = start(&fake, &dir, &['E'], FAST);
    t.drives(&[(&e(), DriveKind::Removable)]);
    wait_until("walking", || fake.lists_of(&lent) == 1);
    let opener = {
        let fake = fake.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            fake.open_gate();
        })
    };
    let (tx, rx) = mpsc::channel();
    t.ix.release('e', tx);
    rx.recv_timeout(Duration::from_secs(10)).expect("told");
    assert_eq!(
        fake.listing.load(Ordering::SeqCst),
        0,
        "no listing of the drive under way when Windows is told"
    );
    opener.join().unwrap();
    t.ix.stop();
}

#[test]
fn a_stuck_relisting_is_given_up_and_the_rest_followed() {
    let fake = Fake::new();
    fake.volume(&e(), false);
    let lent = fake.dir(&e(), "Lent");
    let vite = fake.dir(&e(), "Vite");
    let dir = temp_dir();
    let t = start(&fake, &dir, &['E'], FAST);
    t.drives(&[(&e(), DriveKind::Removable)]);
    wait_until("walked", || t.state(&e()) == Some(RootState::Ready));
    fake.close_gate(&lent);
    fake.file(&e(), "Lent/coince.txt");
    fake.report(&e(), Some(lent.clone()));
    wait_until("relisting stuck", || fake.lists_of(&lent) == 2);
    fake.advance(RELIST_LIMIT);
    settle();
    // given up: another folder is followed meanwhile
    fake.file(&e(), "Vite/la.txt");
    fake.report(&e(), Some(vite));
    wait_until("followed", || t.find("la") == ["la.txt"]);
    // later, the folder given up is listed again
    fake.open_gate();
    fake.advance(RELIST_LIMIT);
    wait_until("listed again", || t.find("coince") == ["coince.txt"]);
    t.ix.stop();
}

#[test]
fn two_relistings_given_up_both_listed_again() {
    // the second one given up adds its folders to the first one's, not in their place
    let fake = Fake::new();
    fake.volume(&e(), false);
    let un = fake.dir(&e(), "Un");
    let deux = fake.dir(&e(), "Deux");
    let dir = temp_dir();
    let t = start(&fake, &dir, &['E'], FAST);
    t.drives(&[(&e(), DriveKind::Removable)]);
    wait_until("walked", || t.state(&e()) == Some(RootState::Ready));
    fake.close_gate(&un);
    fake.close_gate(&deux);
    fake.file(&e(), "Un/premier.txt");
    fake.report(&e(), Some(un.clone()));
    wait_until("first stuck", || fake.lists_of(&un) == 2);
    fake.advance(RELIST_LIMIT);
    settle();
    fake.file(&e(), "Deux/second.txt");
    fake.report(&e(), Some(deux.clone()));
    wait_until("second stuck", || fake.lists_of(&deux) == 2);
    fake.advance(RELIST_LIMIT);
    settle();
    fake.open_gate();
    fake.advance(RELIST_LIMIT);
    wait_until("second listed again", || t.find("second") == ["second.txt"]);
    wait_until("first listed again", || {
        t.find("premier") == ["premier.txt"]
    });
    t.ix.stop();
}

#[test]
fn ntfs_share_walk_is_given_up() {
    // a mounted share reports the server's file system, often NTFS: still limited (M6a)
    let fake = Fake::new();
    let n = PathBuf::from(r"N:\");
    fake.volume(&n, false);
    lock(&fake.volumes).get_mut(&n).unwrap().fs = "NTFS".into();
    let lent = fake.dir(&n, "Lent");
    fake.file(&n, "Lent/dedans.txt");
    fake.close_gate(&lent);
    let dir = temp_dir();
    let t = start(&fake, &dir, &['N'], FAST);
    t.drives(&[(&n, DriveKind::Network)]);
    wait_until("walking", || fake.lists_of(&lent) == 1);
    fake.advance(WALK_LIMIT);
    wait_until("given up", || t.state(&n) == Some(RootState::GivenUp));
    fake.open_gate();
    t.ix.stop();
}

#[test]
fn refs_walk_goes_to_the_end() {
    // ReFS has no journal Hold reads, but it is a local volume: no 5-minute limit (M6a)
    let fake = Fake::new();
    fake.volume(&d(), false);
    lock(&fake.volumes).get_mut(&d()).unwrap().fs = "ReFS".into();
    let lent = fake.dir(&d(), "Lent");
    fake.file(&d(), "Lent/dedans.txt");
    fake.close_gate(&lent);
    let dir = temp_dir();
    let t = start(&fake, &dir, &['D'], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("walking", || fake.lists_of(&lent) == 1);
    fake.advance(WALK_LIMIT);
    settle();
    assert_eq!(t.state(&d()), Some(RootState::Building { percent: None }));
    fake.open_gate();
    wait_until("walked", || t.state(&d()) == Some(RootState::Ready));
    assert_eq!(t.find("dedans"), ["dedans.txt"]);
    t.ix.stop();
}

#[test]
fn alt_f7_finds_every_name_under_a_folder_and_nothing_off_the_index() {
    use crate::finder::FindIndex;
    let fake = Fake::new();
    fake.volume(&d(), true);
    let projets = fake.dir(&d(), "Projets");
    fake.file(&d(), "Projets/facture.pdf");
    fake.file(&d(), "Projets/notes.txt");
    fake.file(&d(), "ailleurs.pdf");
    let dir = temp_dir();
    save_index(&fake, &dir, &d(), Some(10));
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("the saved index answers", || !t.find("facture").is_empty());
    let no = AtomicBool::new(false);
    let names = |q: &str, under: Option<&Path>| {
        t.ix.find(&Query::parse(q), under, false, true, 100, &no)
            .map(|hits| {
                let mut n: Vec<String> = hits
                    .into_iter()
                    .map(|h| h.path.file_name().unwrap().to_string_lossy().into_owned())
                    .collect();
                n.sort();
                n
            })
    };
    assert_eq!(
        names("", Some(&projets)).unwrap(),
        ["facture.pdf", "notes.txt"],
        "an empty name is every file"
    );
    assert_eq!(
        names("*.pdf", None).unwrap(),
        ["ailleurs.pdf", "facture.pdf"]
    );
    assert_eq!(names("pdf", Some(&e())), None, "a drive the index has not");
    assert_eq!(
        t.ix.find(
            &Query::parse(""),
            None,
            false,
            true,
            100,
            &AtomicBool::new(true)
        ),
        None,
        "cancelled"
    );
    t.ix.stop();
}

#[test]
fn a_folder_is_not_asked_of_an_index_partly_walked() {
    use crate::finder::FindIndex;
    let fake = Fake::new();
    fake.volume(&d(), true);
    let projets = fake.dir(&d(), "Projets");
    fake.file(&d(), "Projets/facture.pdf");
    let lent = fake.dir(&d(), "Lent");
    fake.close_gate(&lent);
    let dir = temp_dir();
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("walking D:", || fake.lists_of(&lent) == 1);
    // a part is taken each PARTIAL_EVERY: on a busy machine, the first may come before Projets
    // was walked, so the clock goes on until one has it (far below the walk's own limit)
    wait_until("partly searched", || {
        fake.advance(quota::PARTIAL_EVERY);
        // (100 ms a turn: at most 100 turns, 200 s of the clock, in wait_until's 10 s)
        std::thread::sleep(Duration::from_millis(100));
        !t.find("facture").is_empty()
    });
    let find = || {
        let no = AtomicBool::new(false);
        t.ix.find(
            &Query::parse("facture"),
            Some(&projets),
            false,
            true,
            100,
            &no,
        )
        .map(|hits| hits.len())
    };
    assert_eq!(find(), None, "a part may be missing: the folder is walked");
    fake.open_gate();
    wait_until("D: told ready", || t.state(&d()) == Some(RootState::Ready));
    assert_eq!(find(), Some(1));
    t.ix.stop();
}

// ---- Paramètres: the drives and the folders left out ----

#[test]
fn a_default_drive_unchecked_is_let_go() {
    let fake = Fake::new();
    fake.volume(&d(), true);
    fake.file(&d(), "a.txt");
    let dir = temp_dir();
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("indexed", || t.state(&d()) == Some(RootState::Ready));
    wait_until("its names told", || {
        lock(&t.sink.1).first().is_some_and(|f| f.names.is_some())
    });
    let told = lock(&t.sink.1).clone();
    assert_eq!(told.len(), 1);
    assert_eq!(
        (
            told[0].letter,
            told[0].fs.as_str(),
            told[0].by_default,
            told[0].removable
        ),
        ('D', "NTFS", true, false)
    );
    assert_eq!(told[0].media, Some(Media::Ssd));
    t.ix.set_roots(IndexRoots {
        added: Vec::new(),
        skipped: vec!['D'],
    });
    wait_until("let go", || t.state(&d()).is_none());
    assert!(t.find("a").is_empty());
    wait_until("no names any more", || {
        lock(&t.sink.1).first().is_some_and(|f| f.names.is_none())
    });
    t.ix.stop();
}

#[test]
fn excluded_folder_is_skipped_but_found() {
    let fake = Fake::new();
    fake.volume(&d(), true);
    fake.dir(&d(), "web");
    fake.dir(&d(), "web/node_modules");
    fake.file(&d(), "web/node_modules/pkg.json");
    fake.dir(&d(), "Archives");
    fake.file(&d(), "Archives/vieux.txt");
    let dir = temp_dir();
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("indexed", || t.state(&d()) == Some(RootState::Ready));
    assert!(t.find("pkg").is_empty(), "rustyfiles' list by default");
    assert_eq!(t.find("vieux"), ["vieux.txt"]);
    // the list changed in Paramètres: the drive is walked again with it
    // (as the fake builds its paths on Linux: `D:\/Archives`)
    let archives = d().join("Archives").to_string_lossy().into_owned();
    t.ix.set_excluded(vec![archives.clone()]);
    wait_until("walked again", || t.find("pkg") == ["pkg.json"]);
    assert!(t.find("vieux").is_empty());
    assert_eq!(
        t.find("Archives"),
        ["Archives"],
        "the folder itself is found"
    );
    // what it left out is kept beside the index: another start with the same list does not walk
    wait_until("saved", || {
        std::fs::read_to_string(dir.join("d.excluded")).is_ok_and(|x| x.contains("Archives"))
    });
    t.ix.stop();
    let lists = fake.lists_of(&d());
    let t = start_excluding(&fake, &dir, Excluded::from_list(&[archives]));
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("ready", || t.state(&d()) == Some(RootState::Ready));
    settle();
    assert_eq!(fake.lists_of(&d()), lists, "not walked again");
    t.ix.stop();
    // and with another list it is
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("walked with the defaults", || {
        t.state(&d()) == Some(RootState::Ready)
            && t.find("pkg").is_empty()
            && t.find("vieux") == ["vieux.txt"]
    });
    t.ix.stop();
}

#[test]
fn a_folder_left_out_on_another_drive_walks_nothing_here() {
    let fake = Fake::new();
    fake.volume(&d(), true);
    fake.file(&d(), "a.txt");
    let dir = temp_dir();
    let t = start(&fake, &dir, &[], FAST);
    t.drives(&[(&d(), DriveKind::Fixed)]);
    wait_until("indexed", || t.state(&d()) == Some(RootState::Ready));
    let lists = fake.lists_of(&d());
    let mut list: Vec<String> = index::DEFAULT_EXCLUDED
        .iter()
        .map(|s| s.to_string())
        .collect();
    list.push(r"E:\Vieux".into());
    t.ix.set_excluded(list);
    settle();
    assert_eq!(fake.lists_of(&d()), lists);
    t.ix.stop();
}
