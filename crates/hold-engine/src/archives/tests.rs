//! Archives through real files, made here with `hold_archive`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use hold_archive::Format;

use super::*;

/// The disk as `std` reads it, with the errors `hold-win` gives.
struct Disk;

impl DirSource for Disk {
    fn list(
        &self,
        dir: &Path,
        _batch: usize,
        _cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        match std::fs::metadata(dir) {
            Ok(m) if m.is_file() => return Err(ListError::NotADirectory),
            Ok(_) => {}
            Err(_) => return Err(ListError::NotFound),
        }
        let entries: Vec<Entry> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                let kind = if e.path().is_dir() {
                    EntryKind::Dir
                } else {
                    EntryKind::File
                };
                Entry::new(&e.file_name().to_string_lossy(), kind, 0, 0, 0)
            })
            .collect();
        let n = entries.len();
        on_batch(entries);
        Ok(n)
    }
}

impl SizeSource for Disk {
    fn size(&self, _: &Path, _: &dyn Fn() -> bool) -> FolderSize {
        FolderSize {
            bytes: 1,
            partial: true,
        }
    }
}

/// A folder of the test's own, removed with it.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("hold-arch-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// The zip `name`, holding `files` (path, content).
    fn zip(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let from = self.0.join("source");
        let _ = std::fs::remove_dir_all(&from);
        for (path, content) in files {
            let at = from.join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, content).unwrap();
        }
        let mut sources: Vec<PathBuf> = std::fs::read_dir(&from)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        sources.sort();
        let made = self.0.join("made.zip");
        hold_archive::compress(&sources, &made, Format::Zip, 0, &mut |_| {}, &|| false).unwrap();
        let _ = std::fs::remove_dir_all(&from);
        let at = self.0.join(name);
        std::fs::rename(made, &at).unwrap();
        at
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn photos(dir: &Dir, name: &str) -> PathBuf {
    dir.zip(
        name,
        &[
            ("photos/été/mer.jpg", "12345"),
            ("photos/port.jpg", "123"),
            ("lisez.txt", "1"),
        ],
    )
}

/// Tables that count their readings.
fn counted(forget_after: Duration) -> (Arc<Tables>, Arc<AtomicUsize>) {
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    let tables = Tables::with(forget_after, move |file, secret, stop| {
        count.fetch_add(1, Ordering::SeqCst);
        Table::read(file, secret, stop)
    });
    (tables, reads)
}

const LONG: Duration = Duration::from_secs(3600);

fn dirs(tables: &Arc<Tables>) -> ArchiveDirs {
    ArchiveDirs::new(Arc::new(Disk), tables.clone())
}

type Listed = (Place, BTreeMap<String, (bool, u64)>);

/// Where `path` is, and its entries: whether each is a folder, and its size.
fn list(dirs: &ArchiveDirs, path: &Path) -> Result<Listed, ListError> {
    let mut place = Place::Disk;
    let mut found = BTreeMap::new();
    let n = dirs.list_placed(path, 1, &|| false, &mut |p| place = p, &mut |batch| {
        for e in batch {
            found.insert(e.name.to_string(), (e.is_dir(), e.size));
        }
    })?;
    assert_eq!(n, found.len());
    Ok((place, found))
}

fn names(listed: &Listed) -> Vec<&str> {
    listed.1.keys().map(String::as_str).collect()
}

fn until(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !ok() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn real_folder_named_x_zip_stays_a_folder() {
    let dir = Dir::new("folder");
    let real = dir.0.join("x.zip");
    std::fs::create_dir_all(real.join("sous")).unwrap();
    let (tables, reads) = counted(LONG);
    let listed = list(&dirs(&tables), &real).unwrap();
    assert_eq!(
        (listed.0.clone(), names(&listed)),
        (Place::Disk, vec!["sous"])
    );
    // what is not there is not there
    let missing = list(&dirs(&tables), &real.join("rien"));
    assert_eq!(missing, Err(ListError::NotFound));
    assert_eq!(reads.load(Ordering::SeqCst), 0);
}

#[test]
fn lists_inside() {
    let dir = Dir::new("inside");
    let zip = photos(&dir, "a.zip");
    let dirs = dirs(&Tables::new());
    let root = list(&dirs, &zip).unwrap();
    assert_eq!(
        root.0,
        Place::Archive(ArchivePlace {
            file: zip.clone(),
            inner: String::new(),
            kind: "zip".into(),
            editable: true,
        })
    );
    assert_eq!(root.1["photos"], (true, 0));
    assert_eq!(root.1["lisez.txt"], (false, 1));
    let deep = list(&dirs, &zip.join("photos").join("été")).unwrap();
    assert_eq!(deep.0.archive().unwrap().inner, "photos/été");
    assert_eq!(deep.1["mer.jpg"], (false, 5));
    // a file's path is the state's to open its folder
    let file = list(&dirs, &zip.join("photos").join("port.jpg"));
    assert_eq!(file, Err(ListError::NotADirectory));
    assert_eq!(list(&dirs, &zip.join("rien")), Err(ListError::NotFound));
    // a file that is no archive stays one, an archive under any name is one
    let text = dir.0.join("notes.txt");
    std::fs::write(&text, "bonjour").unwrap();
    assert_eq!(list(&dirs, &text), Err(ListError::NotADirectory));
    assert_eq!(list(&dirs, &text.join("x")), Err(ListError::NotFound));
    let docx = photos(&dir, "b.docx");
    assert_eq!(names(&list(&dirs, &docx).unwrap()), ["lisez.txt", "photos"]);
}

#[test]
fn an_archive_not_read_says_why() {
    let dir = Dir::new("faults");
    let dirs = dirs(&Tables::new());
    let bad = dir.0.join("bad.zip");
    std::fs::write(&bad, "ce n'est pas un zip").unwrap();
    assert_eq!(
        list(&dirs, &bad),
        Err(ListError::Archive(ArchiveFault::Damaged))
    );
    for (e, want) in [
        (ArchiveError::PasswordNeeded, ArchiveFault::PasswordNeeded),
        (ArchiveError::PasswordWrong, ArchiveFault::PasswordWrong),
        (ArchiveError::Unsupported(None), ArchiveFault::Unsupported),
    ] {
        let text = e.to_string();
        assert_eq!(list_error(e, &bad), ListError::Archive(want));
        // one wording for one thing
        if want != ArchiveFault::PasswordNeeded {
            assert_eq!(hold_core::messages::archive_fault(want), text);
        }
    }
    assert_eq!(
        hold_core::messages::archive_fault(ArchiveFault::Damaged),
        ArchiveError::Damaged(None).to_string()
    );
}

#[test]
fn second_folder_does_not_read_again() {
    let dir = Dir::new("once");
    let zip = photos(&dir, "a.zip");
    let (tables, reads) = counted(LONG);
    let dirs = dirs(&tables);
    for path in [zip.clone(), zip.join("photos"), zip.clone()] {
        list(&dirs, &path).unwrap();
    }
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

#[test]
fn changed_archive_is_read_again() {
    let dir = Dir::new("changed");
    let zip = photos(&dir, "a.zip");
    let (tables, reads) = counted(LONG);
    let dirs = dirs(&tables);
    list(&dirs, &zip).unwrap();
    dir.zip("a.zip", &[("neuf.txt", "123456789")]);
    let listed = list(&dirs, &zip).unwrap();
    assert_eq!(names(&listed), ["neuf.txt"]);
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    assert_eq!(tables.kept(), 1, "the old table goes");
    std::fs::remove_file(&zip).unwrap();
    assert_eq!(list(&dirs, &zip), Err(ListError::NotFound));
}

#[test]
fn an_archive_that_changes_while_it_is_read_is_read_again() {
    let dir = Arc::new(Dir::new("moving"));
    let zip = photos(&dir, "a.zip");
    let (first, there) = (AtomicBool::new(true), dir.clone());
    let tables = Tables::with(LONG, move |file, secret, stop| {
        let table = Table::read(file, secret, stop);
        if first.swap(false, Ordering::SeqCst) {
            there.zip("a.zip", &[("neuf.txt", "123456789")]);
        }
        table
    });
    assert_eq!(names(&list(&dirs(&tables), &zip).unwrap()), ["neuf.txt"]);
}

#[test]
fn fifth_table_drops_the_first() {
    let dir = Dir::new("five");
    let (tables, reads) = counted(LONG);
    let dirs = dirs(&tables);
    let zips: Vec<PathBuf> = (0..5).map(|i| photos(&dir, &format!("{i}.zip"))).collect();
    for zip in &zips[..4] {
        list(&dirs, zip).unwrap();
    }
    // the first is asked again: the second is now the oldest
    list(&dirs, &zips[0]).unwrap();
    list(&dirs, &zips[4]).unwrap();
    assert_eq!((reads.load(Ordering::SeqCst), tables.kept()), (5, 4));
    list(&dirs, &zips[0]).unwrap();
    assert_eq!(reads.load(Ordering::SeqCst), 5);
    list(&dirs, &zips[1]).unwrap();
    assert_eq!(reads.load(Ordering::SeqCst), 6);
}

/// Tables whose readings stop at a gate, asking `stop` meanwhile. Each reading tells `started`;
/// how each ended is in `ended`: whether it was stopped.
struct Gated {
    tables: Arc<Tables>,
    open: Sender<()>,
    started: Receiver<()>,
    ended: Arc<Mutex<Vec<bool>>>,
}

fn gated() -> Gated {
    let (open, gate) = mpsc::channel();
    let (tell, started) = mpsc::channel();
    let ended: Arc<Mutex<Vec<bool>>> = Arc::default();
    let ends = ended.clone();
    let (gate, tell) = (Mutex::new(gate), Mutex::new(tell));
    let tables = Tables::with(LONG, move |file, secret, stop| {
        tell.lock().unwrap().send(()).unwrap();
        let gate = gate.lock().unwrap();
        while gate.recv_timeout(Duration::from_millis(2)).is_err() {
            if stop() {
                ends.lock().unwrap().push(true);
                return Err(ArchiveError::Cancelled);
            }
        }
        ends.lock().unwrap().push(false);
        Table::read(file, secret, stop)
    });
    Gated {
        tables,
        open,
        started,
        ended,
    }
}

/// Asks for `zip`'s table on a thread, until `gone`.
fn ask(
    g: &Gated,
    zip: &Path,
    gone: &Arc<AtomicBool>,
) -> std::thread::JoinHandle<Result<Arc<Table>, ListError>> {
    let (tables, zip, gone) = (g.tables.clone(), zip.to_path_buf(), gone.clone());
    std::thread::spawn(move || tables.table(&zip, &|| gone.load(Ordering::SeqCst)))
}

#[test]
fn two_panes_read_it_once_and_the_reading_outlives_the_first() {
    let dir = Dir::new("two");
    let zip = photos(&dir, "a.zip");
    let g = gated();
    let (left, right) = (Arc::default(), Arc::default());
    let first = ask(&g, &zip, &left);
    g.started.recv_timeout(Duration::from_secs(20)).unwrap();
    let second = ask(&g, &zip, &right);
    until("both wait", || g.tables.waiting() == 2);
    // the tab that started it goes elsewhere: the other still has it
    left.store(true, Ordering::SeqCst);
    until("one waits", || g.tables.waiting() == 1);
    g.open.send(()).unwrap();
    assert!(second.join().unwrap().unwrap().is_file("lisez.txt"));
    assert_eq!(first.join().unwrap().err(), Some(ListError::Cancelled));
    assert_eq!(*g.ended.lock().unwrap(), [false]);
    assert!(g.started.try_recv().is_err(), "read once");
    assert_eq!(g.tables.kept(), 1);
}

#[test]
fn a_reading_nobody_waits_for_stops() {
    let dir = Dir::new("nobody");
    let zip = photos(&dir, "a.zip");
    let g = gated();
    let (left, right) = (Arc::default(), Arc::default());
    let first = ask(&g, &zip, &left);
    g.started.recv_timeout(Duration::from_secs(20)).unwrap();
    let second = ask(&g, &zip, &right);
    until("both wait", || g.tables.waiting() == 2);
    right.store(true, Ordering::SeqCst);
    assert_eq!(second.join().unwrap().err(), Some(ListError::Cancelled));
    assert!(g.ended.lock().unwrap().is_empty(), "the first still waits");
    left.store(true, Ordering::SeqCst);
    assert_eq!(first.join().unwrap().err(), Some(ListError::Cancelled));
    assert_eq!(*g.ended.lock().unwrap(), [true]);
    assert_eq!(g.tables.kept(), 0);
    // asked again, it is read
    g.open.send(()).unwrap();
    assert!(g.tables.table(&zip, &|| false).is_ok());
}

#[test]
fn an_archive_being_read_does_not_hold_another() {
    let dir = Dir::new("other");
    let (a, b) = (photos(&dir, "a.zip"), photos(&dir, "b.zip"));
    let (tell, started) = mpsc::channel();
    let tell = Mutex::new(tell);
    let gone: Arc<AtomicBool> = Arc::default();
    let tables = Tables::with(LONG, move |file, secret, stop| {
        if file.ends_with("a.zip") {
            tell.lock().unwrap().send(()).unwrap();
            while !stop() {
                std::thread::sleep(Duration::from_millis(2));
            }
            return Err(ArchiveError::Cancelled);
        }
        Table::read(file, secret, stop)
    });
    let (there, left) = (tables.clone(), gone.clone());
    let stuck = std::thread::spawn(move || there.table(&a, &|| left.load(Ordering::SeqCst)));
    started.recv_timeout(Duration::from_secs(20)).unwrap();
    assert!(list(&dirs(&tables), &b).is_ok());
    gone.store(true, Ordering::SeqCst);
    assert!(stuck.join().unwrap().is_err());
}

#[test]
fn a_reading_that_panics_leaves_nobody_waiting() {
    let dir = Dir::new("panic");
    let zip = photos(&dir, "a.zip");
    let (open, gate) = mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let tables = Tables::with(LONG, move |_, _, _| {
        let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(20));
        panic!("on purpose");
    });
    let ask = || {
        let (tables, zip) = (tables.clone(), zip.clone());
        std::thread::spawn(move || tables.table(&zip, &|| false))
    };
    let asks = [ask(), ask()];
    until("both wait", || tables.waiting() == 2);
    open.send(()).unwrap();
    let ends: Vec<bool> = asks.map(|a| a.join().is_err()).into();
    assert_eq!(ends.iter().filter(|e| **e).count(), 1, "only the reader's");
}

#[test]
fn the_tables_go_once_no_tab_is_inside() {
    let dir = Dir::new("forget");
    let zip = photos(&dir, "a.zip");
    let (tables, _) = counted(LONG);
    tables.in_use(true);
    list(&dirs(&tables), &zip).unwrap();
    tables.in_use(false);
    assert_eq!(tables.kept(), 1, "not at once: a tab may come back");
    let (tables, _) = counted(Duration::from_millis(20));
    tables.in_use(true);
    list(&dirs(&tables), &zip).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(tables.kept(), 1, "a tab is inside");
    tables.in_use(false);
    until("they go", || tables.kept() == 0);
    // one read for a tab that left meanwhile goes too
    list(&dirs(&tables), &zip).unwrap();
    until("it goes", || tables.kept() == 0);
}

#[test]
fn folders_weigh_what_the_table_says() {
    let dir = Dir::new("sizes");
    let zip = photos(&dir, "a.zip");
    let (tables, reads) = counted(LONG);
    let sizes = ArchiveSizes::new(Arc::new(Disk), tables.clone());
    list(&dirs(&tables), &zip).unwrap();
    let size = sizes.size(&zip.join("photos"), &|| false);
    assert_eq!((size.bytes, size.partial), (8, false));
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    // a folder of the disk is walked there
    let size = sizes.size(&dir.0, &|| false);
    assert_eq!((size.bytes, size.partial), (1, true));
    // an archive that cannot be read: what it holds is not known
    let bad = dir.0.join("bad.zip");
    std::fs::write(&bad, "rien").unwrap();
    assert!(sizes.size(&bad.join("x"), &|| false).partial);
}

#[test]
fn an_archive_is_found_from_a_path() {
    let dir = Dir::new("locate");
    let zip = photos(&dir, "a.zip");
    let tables = Tables::new();
    let at = tables.locate(&zip.join("photos").join("été")).unwrap();
    assert_eq!((at.file, at.inner.as_str()), (zip.clone(), "photos/été"));
    assert_eq!(tables.locate(&zip).unwrap().inner, "");
    assert_eq!(tables.locate(&dir.0), None);
    assert_eq!(tables.locate(&dir.0.join("rien")), None);
    let text = dir.0.join("notes.txt");
    std::fs::write(&text, "bonjour").unwrap();
    assert_eq!(tables.locate(&text), None);
}

#[test]
fn what_an_archive_has_at_a_path() {
    let dir = Dir::new("entry");
    let zip = photos(&dir, "a.zip");
    let tables = Tables::new();
    let at = |inner: &str| {
        tables.entry(&ArchivePlace {
            file: zip.clone(),
            inner: inner.into(),
            kind: String::new(),
            editable: true,
        })
    };
    assert_eq!(at(""), InArchive::Folder);
    assert_eq!(at("photos/été"), InArchive::Folder);
    assert_eq!(at("lisez.txt"), InArchive::File);
    assert_eq!(at("faute"), InArchive::Nothing);
    std::fs::write(&zip, "abîmé").unwrap();
    assert_eq!(at("photos"), InArchive::Unread);
}

#[test]
fn a_table_kept_makes_no_walk_wait() {
    let dir = Dir::new("waits");
    let zip = photos(&dir, "a.zip");
    let sizes = ArchiveSizes::new(Arc::new(Disk), Tables::new());
    let waited = |path: &Path| {
        let mut waited = 0;
        sizes.size_or_wait(path, &|| false, &mut || waited += 1);
        waited
    };
    assert_eq!(waited(&dir.0), 0, "a folder of the disk");
    assert_eq!(waited(&zip.join("photos")), 1);
    assert_eq!(waited(&zip.join("photos")), 0);
}

/// A reading told to stop is slow to do so; one asked meanwhile waits for its end.
#[test]
fn an_archive_is_never_read_twice_at_once() {
    let dir = Dir::new("alone");
    let zip = photos(&dir, "a.zip");
    let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (tell, heard) = mpsc::channel();
    let (end, slow) = mpsc::channel::<()>();
    let (tell, slow) = (Mutex::new(tell), Mutex::new(slow));
    let (n, m) = (now.clone(), most.clone());
    let first = AtomicBool::new(true);
    let tables = Tables::with(LONG, move |file, secret, stop| {
        m.fetch_max(n.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        let read = if first.swap(false, Ordering::SeqCst) {
            while !stop() {
                std::thread::sleep(Duration::from_millis(1));
            }
            tell.lock().unwrap().send(()).unwrap();
            let _ = slow.lock().unwrap().recv_timeout(Duration::from_secs(20));
            Err(ArchiveError::Cancelled)
        } else {
            Table::read(file, secret, stop)
        };
        n.fetch_sub(1, Ordering::SeqCst);
        read
    });
    let (there, path) = (tables.clone(), zip.clone());
    let left = std::thread::spawn(move || there.table(&path, &|| true));
    heard.recv_timeout(Duration::from_secs(20)).unwrap();
    // one that is given up while it waits does not wait on
    let asked = AtomicUsize::new(0);
    let gone = tables.table(&zip, &|| asked.fetch_add(1, Ordering::SeqCst) > 0);
    assert_eq!(gone.err(), Some(ListError::Cancelled));
    let (there, path) = (tables.clone(), zip.clone());
    let (polls, polled) = mpsc::channel();
    let next = std::thread::spawn(move || {
        there.table(&path, &|| {
            let _ = polls.send(());
            false
        })
    });
    polled.recv_timeout(Duration::from_secs(20)).unwrap();
    end.send(()).unwrap();
    assert!(next.join().unwrap().is_ok());
    assert!(left.join().unwrap().is_err());
    assert_eq!(most.load(Ordering::SeqCst), 1);
}

/// An archive that changes at every reading: the reader gives up on it after a few, and its table
/// is of an older version than the file. One who waited looks, and has it read again.
#[test]
fn one_who_waited_never_gets_an_older_version() {
    let dir = Arc::new(Dir::new("late"));
    let zip = photos(&dir, "a.zip");
    let (open, gate) = mpsc::channel::<()>();
    let (gate, there) = (Mutex::new(gate), dir.clone());
    let reads = AtomicUsize::new(0);
    let tables = Tables::with(LONG, move |file, secret, stop| {
        let n = reads.fetch_add(1, Ordering::SeqCst);
        if n == 0 {
            let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(20));
        }
        let table = Table::read(file, secret, stop);
        if n <= READ_AGAIN {
            there.zip("a.zip", &[(&format!("v{n}.txt"), &"x".repeat(n + 1))]);
        }
        table
    });
    let ask = || {
        let (tables, zip) = (tables.clone(), zip.clone());
        std::thread::spawn(move || tables.table(&zip, &|| false))
    };
    let first = ask();
    until("it reads", || tables.waiting() == 1);
    let late = ask();
    until("both wait", || tables.waiting() == 2);
    open.send(()).unwrap();
    assert!(first.join().unwrap().is_ok());
    let last = format!("v{READ_AGAIN}.txt");
    assert!(late.join().unwrap().unwrap().is_file(&last));
}

/// An archive known by its content only, being written over: it is still the archive.
#[test]
fn an_archive_emptied_for_a_moment_stays_one() {
    let dir = Dir::new("moment");
    let docx = photos(&dir, "b.docx");
    let dirs = dirs(&Tables::new());
    std::fs::write(dir.0.join("c.docx"), "").unwrap();
    assert_eq!(
        list(&dirs, &dir.0.join("c.docx")),
        Err(ListError::NotADirectory),
        "never read"
    );
    list(&dirs, &docx).unwrap();
    std::fs::write(&docx, "").unwrap();
    for path in [docx.clone(), docx.join("photos")] {
        assert!(matches!(list(&dirs, &path), Err(ListError::Archive(_))));
    }
    // another content is another file
    std::fs::write(&docx, "du texte, désormais").unwrap();
    assert_eq!(list(&dirs, &docx), Err(ListError::NotADirectory));
}

/// The same, held by the program that writes it.
#[cfg(windows)]
#[test]
fn an_archive_held_for_a_moment_stays_one() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Dir::new("held");
    let docx = photos(&dir, "b.docx");
    let dirs = ArchiveDirs::new(Arc::new(crate::windows::WinDirs), Tables::new());
    list(&dirs, &docx).unwrap();
    let mut alone = std::fs::OpenOptions::new();
    let held = alone.write(true).share_mode(0).open(&docx).unwrap();
    let read = list(&dirs, &docx);
    assert!(!matches!(read, Err(ListError::NotADirectory)), "{read:?}");
    drop(held);
    assert!(list(&dirs, &docx).is_ok());
}

/// Windows' folders say where they are once opened, before their entries.
#[cfg(windows)]
#[test]
fn a_folder_of_windows_is_told_as_it_opens() {
    let dir = Dir::new("opens");
    std::fs::write(dir.0.join("a.txt"), "1").unwrap();
    let dirs = ArchiveDirs::new(Arc::new(crate::windows::WinDirs), Tables::new());
    let told = Cell::new(0);
    dirs.list_placed(
        &dir.0,
        1,
        &|| false,
        &mut |p| {
            assert_eq!(p, Place::Disk);
            told.set(told.get() + 1);
        },
        &mut |_| assert_eq!(told.get(), 1),
    )
    .unwrap();
    let missing = dirs.list_placed(
        &dir.0.join("rien"),
        1,
        &|| false,
        &mut |_| panic!("not there"),
        &mut |_| {},
    );
    assert!(missing.is_err());
}

/// What the disk's source says of a folder it has opened reaches the listing at once.
#[test]
fn the_disk_s_own_place_passes_through() {
    struct Slow;
    impl DirSource for Slow {
        fn list(
            &self,
            _: &Path,
            _: usize,
            _: &dyn Fn() -> bool,
            _: &mut dyn FnMut(Vec<Entry>),
        ) -> Result<usize, ListError> {
            Ok(0)
        }
        fn list_placed(
            &self,
            _: &Path,
            _: usize,
            _: &dyn Fn() -> bool,
            on_place: &mut dyn FnMut(Place),
            _: &mut dyn FnMut(Vec<Entry>),
        ) -> Result<usize, ListError> {
            on_place(Place::Disk);
            Ok(0)
        }
    }
    let dirs = ArchiveDirs::new(Arc::new(Slow), Tables::new());
    let mut told = Vec::new();
    dirs.list_placed(
        Path::new("x.zip"),
        1,
        &|| false,
        &mut |p| told.push(p),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(told, [Place::Disk]);
}

const SECRET: &str = "sésame-ouvre-toi";

impl Dir {
    /// The 7z `name`, whose names are encrypted with `password`, holding the file `held`.
    fn locked(&self, name: &str, held: &str, password: &str) -> PathBuf {
        let source = self.0.join(held);
        std::fs::write(&source, held).unwrap();
        let made = self.0.join("made.7z");
        let options = hold_archive::CompressOptions {
            password: Some(password.into()),
            ..Default::default()
        };
        let sources = std::slice::from_ref(&source);
        let format = Format::SevenZ;
        hold_archive::compress_with(sources, &made, format, 1, &options, &mut |_| {}, &|| false)
            .unwrap();
        std::fs::remove_file(&source).unwrap();
        let at = self.0.join(name);
        std::fs::rename(made, &at).unwrap();
        at
    }
}

fn unlock(tables: &Tables, file: &Path, password: &str) -> Result<(), ListError> {
    tables.unlock(file, &Password::new(password), &|| false)
}

/// Names that open with a password have proved it: no member is decoded for it. (Here none could
/// be.) The table read for that is the listing's.
#[test]
fn encrypted_names_prove_the_password() {
    let dir = Dir::new("proof");
    let file = dir.locked("a.7z", "secret.txt", SECRET);
    let mut bytes = std::fs::read(&file).unwrap();
    // (the members' data follow the 32 bytes of the signature)
    bytes[33] ^= 0xFF;
    std::fs::write(&file, bytes).unwrap();
    let (tables, reads) = counted(LONG);
    assert_eq!(unlock(&tables, &file, "faux"), Err(WRONG));
    assert_eq!(unlock(&tables, &file, SECRET), Ok(()));
    let before = reads.load(Ordering::SeqCst);
    assert_eq!(names(&list(&dirs(&tables), &file).unwrap()), ["secret.txt"]);
    assert_eq!(reads.load(Ordering::SeqCst), before);
}

/// A zip's names are in clear: its password is tried on a member.
#[test]
fn names_in_clear_prove_nothing() {
    let dir = Dir::new("clear");
    let source = dir.0.join("a.txt");
    std::fs::write(&source, "un").unwrap();
    let file = dir.0.join("a.zip");
    let options = hold_archive::CompressOptions {
        password: Some(SECRET.into()),
        ..Default::default()
    };
    let sources = [source];
    let zip = Format::Zip;
    hold_archive::compress_with(&sources, &file, zip, 1, &options, &mut |_| {}, &|| false).unwrap();
    let tables = Tables::new();
    assert_eq!(unlock(&tables, &file, "faux"), Err(WRONG));
    assert_eq!(tables.passwords().get(&file), None);
    assert_eq!(unlock(&tables, &file, SECRET), Ok(()));
    assert!(tables.passwords().get(&file).is_some());
}

/// Names that asked for a password, then an archive in clear under the same name: that it opens
/// proves nothing.
#[test]
fn an_archive_replaced_meanwhile_proves_nothing() {
    let dir = Dir::new("replaced");
    let source = dir.0.join("a.txt");
    std::fs::write(&source, "un").unwrap();
    let clear = dir.0.join("clear.zip");
    let options = hold_archive::CompressOptions {
        password: Some(SECRET.into()),
        ..Default::default()
    };
    let (sources, zip) = ([source], Format::Zip);
    hold_archive::compress_with(&sources, &clear, zip, 1, &options, &mut |_| {}, &|| false)
        .unwrap();
    let file = dir.0.join("a.zip");
    std::fs::write(&file, "0").unwrap();
    let reads = AtomicUsize::new(0);
    let tables = Tables::with(LONG, move |file, secret, stop| {
        // (it changes under each reading of the first look, and is in clear after the last)
        match reads.fetch_add(1, Ordering::SeqCst) {
            n if n < READ_AGAIN => std::fs::write(file, "0".repeat(n + 2)).unwrap(),
            READ_AGAIN => std::fs::rename(&clear, file).unwrap(),
            _ => return Table::read(file, secret, stop),
        }
        Err(ArchiveError::PasswordNeeded)
    });
    assert_eq!(unlock(&tables, &file, "faux"), Err(WRONG));
    assert_eq!(tables.passwords().get(&file), None);
    assert_eq!(unlock(&tables, &file, SECRET), Ok(()));
}

/// The right one, but no longer wanted.
#[test]
fn a_password_given_up_is_not_kept() {
    let dir = Dir::new("givenup");
    let file = dir.locked("a.7z", "secret.txt", SECRET);
    let tables = Tables::new();
    let asked = AtomicUsize::new(0);
    for after in 0..4 {
        asked.store(0, Ordering::SeqCst);
        // (from the start, or once the reading has begun; the last look decides)
        let stop = || asked.fetch_add(1, Ordering::SeqCst) >= after;
        let gone = tables.unlock(&file, &Password::new(SECRET), &stop);
        if gone.is_ok() {
            assert!(after > 0, "never asked");
            break;
        }
        assert_eq!(gone, Err(ListError::Cancelled));
        assert_eq!(tables.passwords().get(&file), None);
    }
}

const NEEDED: ListError = ListError::Archive(ArchiveFault::PasswordNeeded);
const WRONG: ListError = ListError::Archive(ArchiveFault::PasswordWrong);

#[test]
fn an_archive_opens_once_its_password_is_known() {
    let dir = Dir::new("locked");
    let file = dir.locked("a.7z", "secret.txt", SECRET);
    let tables = Tables::new();
    let dirs = dirs(&tables);
    assert_eq!(list(&dirs, &file), Err(NEEDED));
    assert_eq!(unlock(&tables, &file, "faux"), Err(WRONG));
    assert_eq!(list(&dirs, &file), Err(NEEDED), "a wrong one is not kept");
    assert_eq!(unlock(&tables, &file, SECRET), Ok(()));
    assert_eq!(names(&list(&dirs, &file).unwrap()), ["secret.txt"]);
    assert_eq!(
        tables.passwords().get(&file),
        Some(Secret::new(SECRET)),
        "for what reads its files"
    );
    // another archive under the same name has its own
    dir.locked("a.7z", "un autre fichier.txt", "autre");
    assert_eq!(tables.passwords().get(&file), None);
    assert_eq!(list(&dirs, &file), Err(NEEDED));
    // one that is not there says so
    std::fs::remove_file(&file).unwrap();
    let gone = unlock(&tables, &file, SECRET);
    assert_eq!(gone, Err(ListError::NotFound));
}

#[test]
fn a_password_outlives_the_tables() {
    let dir = Dir::new("outlives");
    let file = dir.locked("a.7z", "secret.txt", SECRET);
    let tables = Tables::with(Duration::from_millis(10), Table::read);
    unlock(&tables, &file, SECRET).unwrap();
    list(&dirs(&tables), &file).unwrap();
    until("the table goes", || tables.kept() == 0);
    assert!(list(&dirs(&tables), &file).is_ok());
}

#[test]
fn a_password_is_in_no_debug() {
    let dir = Dir::new("debug");
    let file = dir.locked("a.7z", "secret.txt", SECRET);
    let tables = Tables::new();
    unlock(&tables, &file, SECRET).unwrap();
    let shown = format!("{:?}", tables.passwords());
    assert!(shown.contains("***") && !shown.contains(SECRET), "{shown}");
}

/// A reading that began before the password was typed does not answer for the one after.
#[test]
fn a_reading_begun_without_the_password_is_done_again() {
    let dir = Dir::new("begun");
    let file = dir.locked("a.7z", "secret.txt", SECRET);
    let (open, gate) = mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let first = AtomicBool::new(true);
    let tables = Tables::with(LONG, move |file, secret, stop| {
        if first.swap(false, Ordering::SeqCst) {
            let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(20));
        }
        Table::read(file, secret, stop)
    });
    let ask = || {
        let (tables, file) = (tables.clone(), file.clone());
        std::thread::spawn(move || tables.table(&file, &|| false).map(|_| ()))
    };
    let before = ask();
    until("it reads", || tables.waiting() == 1);
    // (known without its table being kept, as a member's password is)
    let stamp = stamp_of(&file).unwrap();
    tables.passwords().set(&file, stamp, Secret::new(SECRET));
    let after = ask();
    until("both wait", || tables.waiting() == 2);
    open.send(()).unwrap();
    assert_eq!(before.join().unwrap(), Err(NEEDED));
    assert_eq!(after.join().unwrap(), Ok(()));
}

mod refusals {
    use hold_core::messages;
    use hold_core::ops::{Mode, OnConflict, Source, Step, Work};

    use super::*;

    fn said(work: &Work) -> Option<String> {
        refused(work).map(|r| r.text)
    }

    fn copy(sources: &[PathBuf], dest: PathBuf, folder: bool) -> Work {
        Work::Transfer {
            mode: Mode::Copy,
            sources: sources.iter().map(|p| source(p)).collect(),
            dest,
            folder,
            on_conflict: OnConflict::Ask,
            answers: Vec::new(),
            asked: Vec::new(),
            flat: None,
        }
    }

    fn source(p: &Path) -> Source {
        Source {
            path: p.to_path_buf(),
            name: p.file_name().unwrap().to_string_lossy().into_owned(),
            is_dir: false,
        }
    }

    /// In the Copy or Move window, an archive typed says what is true of it: one Hold changes, how
    /// to copy into it, or that nothing is moved there; one it does not change, that it is read
    /// only (lot 8, decisions 223 and 224). The operations themselves, an agent's included, keep
    /// « lecture seule »: no window proposes them another destination.
    #[test]
    fn an_archive_typed_in_the_window_says_what_holds_for_it() {
        let dir = Dir::new("typed");
        let zip = photos(&dir, "a.zip");
        let rar = photos(&dir, "b.rar");
        let text = dir.0.join("b.txt");
        std::fs::write(&text, "bonjour").unwrap();
        let one = [text];
        let moved = |dest: PathBuf, folder: bool| match copy(&one, dest, folder) {
            Work::Transfer {
                sources,
                dest,
                folder,
                on_conflict,
                answers,
                asked,
                ..
            } => Work::Transfer {
                mode: Mode::Move,
                sources,
                dest,
                folder,
                on_conflict,
                answers,
                asked,
                flat: None,
            },
            _ => unreachable!(),
        };
        let typed = |work: Work| refused_as_typed(&work).map(|r| r.text);
        let text = |s: &str| Some(s.to_string());
        for folder in [true, false] {
            for to in [zip.clone(), zip.join("photos")] {
                let copied = typed(copy(&one, to.clone(), folder));
                assert_eq!(copied, text(messages::COPY_INTO_ARCHIVE_AS_PROPOSED));
                assert_eq!(typed(moved(to, folder)), text(messages::NOT_IN_ARCHIVE));
            }
            for to in [rar.clone(), rar.join("photos")] {
                let read_only = text(messages::ARCHIVE_READ_ONLY);
                assert_eq!(typed(copy(&one, to.clone(), folder)), read_only);
                assert_eq!(typed(moved(to, folder)), read_only);
            }
        }
        let through = refused(&copy(&one, zip.join("photos"), true)).map(|r| r.text);
        assert_eq!(through, text(messages::ARCHIVE_READ_ONLY));
    }

    #[test]
    fn no_operation_goes_through_a_file() {
        let dir = Dir::new("refused");
        let zip = photos(&dir, "a.zip");
        let text = dir.0.join("b.txt");
        std::fs::write(&text, "bonjour").unwrap();
        let real = dir.0.join("x.zip");
        std::fs::create_dir(&real).unwrap();
        let one = [text.clone()];
        let two = [text.clone(), dir.0.join("c.txt")];
        let archive = Some(messages::ARCHIVE_READ_ONLY.to_string());
        let plain = Some(messages::not_a_folder("b.txt"));
        for sources in [&one[..], &two[..]] {
            assert_eq!(said(&copy(sources, zip.clone(), true)), archive);
            assert_eq!(said(&copy(sources, zip.join("photos"), false)), archive);
            assert_eq!(said(&copy(sources, zip.join("a").join("b"), true)), archive);
            assert_eq!(said(&copy(sources, text.join("x"), false)), plain);
            assert_eq!(said(&copy(sources, text.clone(), true)), plain);
            assert_eq!(refused(&copy(sources, real.clone(), true)), None);
            assert_eq!(refused(&copy(sources, dir.0.join("neuf"), true)), None);
            // a plain name, taken or not: the copy's
            assert_eq!(refused(&copy(sources, text.clone(), false)), None);
            assert_eq!(refused(&copy(sources, dir.0.join("neuf.txt"), false)), None);
            // in the Copy window, an archive typed is refused however it is typed
            for folder in [true, false] {
                let looked = |to: PathBuf| refused_as_typed(&copy(sources, to, folder));
                // (it says which archive, for another folder to be proposed)
                for to in [zip.clone(), zip.join("photos")] {
                    assert_eq!(looked(to).unwrap().archive.as_ref(), Some(&zip));
                }
                assert!(looked(text.join("x")).unwrap().archive.is_none());
                let asked = |to: PathBuf| looked(to).map(|r| r.text);
                // (a zip Hold changes: the window says how to copy into it, decision 224)
                let proposed = Some(messages::COPY_INTO_ARCHIVE_AS_PROPOSED.to_string());
                assert_eq!(asked(zip.clone()), proposed);
                assert_eq!(asked(zip.join("photos")), proposed);
                assert_eq!(asked(dir.0.join("neuf.zip")), None);
                assert_eq!(asked(real.clone()), None);
                assert_eq!(asked(text.clone()), plain.clone().filter(|_| folder));
            }
        }
        let inside = zip.join("photos").join("port.jpg");
        for work in [
            copy(std::slice::from_ref(&inside), dir.0.clone(), true),
            Work::Delete {
                sources: vec![source(&inside)],
                seen: Vec::new(),
            },
            Work::Recycle {
                sources: vec![source(&inside)],
            },
            Work::Duplicate {
                sources: vec![source(&inside)],
                name: None,
            },
            Work::Rename {
                from: inside.clone(),
                to: zip.join("photos").join("x.jpg"),
            },
            Work::NewFolder {
                path: zip.join("neuf"),
            },
            Work::NewFile {
                path: zip.join("neuf.txt"),
            },
            Work::Steps(vec![Step::Restore {
                bin: text.clone(),
                to: zip.join("a.txt"),
            }]),
        ] {
            assert_eq!(said(&work), archive, "{work:?}");
        }
        // the archive itself is a file like another
        let delete = Work::Delete {
            sources: vec![source(&zip)],
            seen: Vec::new(),
        };
        assert_eq!(refused(&delete), None);
    }
}

#[cfg(windows)]
#[test]
fn only_folders_are_watched() {
    use crate::watcher::WatchSource;
    let dir = Dir::new("watched");
    let zip = photos(&dir, "a.zip");
    let watch = |p: &Path| {
        crate::windows::WinWatch
            .watch(p, Box::new(|_| {}))
            .is_some()
    };
    assert!(watch(&dir.0));
    assert!(!watch(&zip));
}

/// Windows' own errors lead to the archive too, also for a name Windows does not take.
#[cfg(windows)]
#[test]
fn windows_folders_and_archives() {
    let dir = Dir::new("windows");
    let zip = dir.zip("a.zip", &[("dossier_x/a.txt", "1"), ("b.txt", "12")]);
    let mut bytes = std::fs::read(&zip).unwrap();
    let name = b"dossier_x";
    for at in 0..bytes.len() - name.len() {
        if bytes[at..].starts_with(name) {
            bytes[at + 7] = b'?';
        }
    }
    std::fs::write(&zip, bytes).unwrap();
    let dirs = ArchiveDirs::new(Arc::new(crate::windows::WinDirs), Tables::new());
    assert_eq!(names(&list(&dirs, &zip).unwrap()), ["b.txt", "dossier?x"]);
    let odd = list(&dirs, &zip.join("dossier?x")).unwrap();
    assert_eq!(names(&odd), ["a.txt"]);
    assert_eq!(list(&dirs, &zip.join("rien")), Err(ListError::NotFound));
    let file = list(&dirs, &zip.join("b.txt"));
    assert_eq!(file, Err(ListError::NotADirectory));
    let real = dir.0.join("x.zip");
    std::fs::create_dir_all(real.join("sous")).unwrap();
    assert_eq!(list(&dirs, &real).unwrap().0, Place::Disk);
    let sizes = ArchiveSizes::new(Arc::new(crate::windows::WinSizes), Tables::new());
    assert_eq!(sizes.size(&zip.join("dossier?x"), &|| false).bytes, 1);
}

/// The state's copy of the rule and the crate's give one answer.
#[test]
fn both_rules_of_enter_agree() {
    let mut exts: Vec<String> = hold_archive::formats()
        .iter()
        .map(|f| f.to_string())
        .collect();
    for ext in [
        "docx",
        "xlsx",
        "epub",
        "txt",
        "exe",
        "r00",
        "r01",
        "r1",
        "r100",
        "s00",
        "002",
        "01",
        "0001",
        "1000",
        "99999999999",
        "part1.rar",
        "part02.rar",
        "7z.001",
        "7z.002",
        "tar",
        "gzip",
        "zipx",
        "001.zip",
        "tar.lz",
        "z01",
    ] {
        exts.push(ext.into());
    }
    let mut yes = 0;
    for ext in exts {
        for name in [
            format!("a.{ext}"),
            format!("Été 2026.{}", ext.to_uppercase()),
            format!(".{ext}"),
            format!("a (1).{ext}"),
            format!("a.tar (2).{ext}"),
            format!(".tar (2).{ext}"),
            ext.clone(),
            format!("a.{ext} "),
            format!("a.{ext}."),
        ] {
            let here = opens_on_enter(&name);
            assert_eq!(here, hold_archive::opens_on_enter(&name), "{name:?}");
            yes += usize::from(here);
        }
    }
    assert!(yes > 50);
}
