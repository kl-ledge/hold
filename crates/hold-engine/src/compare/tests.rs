//! The comparison over fake listings, and over small files on the disk for the contents.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use hold_core::compare::{Line, Options, Side, Sign, Why};
use hold_core::entry::{Entry, EntryKind};
use hold_core::listing::ListError;
use hold_core::state::{CompareEnd, CompareJob, RemoteContents};

use super::{Event, run, run_with};

mod server;
use crate::lister::DirSource;

fn file(name: &str, size: u64, ms: i64) -> Entry {
    Entry::new(name, EntryKind::File, size, ms, 0)
}

fn dir(name: &str) -> Entry {
    Entry::new(name, EntryKind::Dir, 0, 0, 0)
}

/// Folders by path; any other path does not exist. Listing `cut` sets `cancel` and then stops
/// as a real listing does when asked to.
#[derive(Default)]
struct Fake {
    dirs: HashMap<PathBuf, Result<Vec<Entry>, ListError>>,
    cut: Option<(PathBuf, Arc<AtomicBool>)>,
    lists: AtomicUsize,
}

impl Fake {
    fn with(mut self, path: &str, entries: Vec<Entry>) -> Self {
        self.dirs.insert(PathBuf::from(path), Ok(entries));
        self
    }

    fn refused(mut self, path: &str, e: ListError) -> Self {
        self.dirs.insert(PathBuf::from(path), Err(e));
        self
    }
}

impl DirSource for Fake {
    fn list(
        &self,
        dir: &Path,
        _batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        self.lists.fetch_add(1, Ordering::SeqCst);
        if let Some((cut, cancel)) = &self.cut
            && cut == dir
        {
            cancel.store(true, Ordering::SeqCst);
        }
        if cancelled() {
            return Err(ListError::Cancelled);
        }
        let entries = self
            .dirs
            .get(dir)
            .cloned()
            .unwrap_or(Err(ListError::NotFound))?;
        let n = entries.len();
        // (in two batches, as a real listing may give them)
        let (a, b) = entries.split_at(n / 2);
        on_batch(a.to_vec());
        on_batch(b.to_vec());
        Ok(n)
    }
}

fn job(left: &Path, right: &Path, options: Options) -> CompareJob {
    CompareJob {
        token: 7,
        left: left.to_path_buf(),
        right: right.to_path_buf(),
        options,
        remote_contents: RemoteContents::Ask,
        date_chosen: false,
    }
}

/// What a run handed over: its batches (lines, seen) and its end; checks the end comes once,
/// last.
fn collect(f: impl FnOnce(&mut dyn FnMut(Event))) -> (Vec<(Vec<Line>, u64)>, CompareEnd) {
    let mut batches = Vec::new();
    let mut end = None;
    f(&mut |event| {
        assert!(end.is_none(), "nothing after the end");
        match event {
            Event::Found { lines, seen } => batches.push((lines, seen)),
            Event::Done(e) => end = Some(e),
            Event::MinuteDates(_) | Event::Progress(_) => {}
        }
    });
    (batches, end.expect("an end"))
}

fn lines(batches: &[(Vec<Line>, u64)]) -> Vec<Line> {
    batches.iter().flat_map(|(l, _)| l.clone()).collect()
}

/// `name` and its base sign, in order.
fn signs(lines: &[Line]) -> Vec<(String, Sign)> {
    lines
        .iter()
        .map(|l| {
            let name = l.left.as_ref().or(l.right.as_ref()).unwrap().name.clone();
            let name = if l.folder.is_empty() {
                name
            } else {
                format!("{}\\{name}", l.folder)
            };
            (name, l.base)
        })
        .collect()
}

fn two_trees() -> Fake {
    Fake::default()
        .with(
            "/g",
            vec![
                file("pareil.txt", 10, 1_000_000),
                file("neuf.txt", 10, 9_000_000),
                file("seul.txt", 1, 0),
                dir("sous"),
            ],
        )
        .with("/g/sous", vec![file("a.txt", 5, 0)])
        .with(
            "/d",
            vec![
                file("pareil.txt", 10, 1_000_000),
                file("neuf.txt", 10, 1_000_000),
                file("autre.txt", 1, 0),
                dir("sous"),
            ],
        )
        .with("/d/sous", vec![file("a.txt", 6, 0)])
}

#[test]
fn the_lines_of_two_trees_come_through_the_batches_and_the_end_is_clean() {
    let fake = two_trees();
    let j = job(Path::new("/g"), Path::new("/d"), Options::default());
    let cancel = AtomicBool::new(false);
    let (batches, end) = collect(|sink| run(&fake, None, &j, &cancel, sink));
    assert_eq!(
        signs(&lines(&batches)),
        [
            // (by name, both sides interleaved: decision 142)
            ("autre.txt".to_string(), Sign::Left),
            ("neuf.txt".to_string(), Sign::Right),
            ("pareil.txt".to_string(), Sign::Equal),
            ("seul.txt".to_string(), Sign::Right),
            ("sous\\a.txt".to_string(), Sign::Differs),
        ]
    );
    assert_eq!(end, CompareEnd::default());
    // both roots (4 + 4) and both `sous` (1 + 1)
    assert_eq!(batches.last().unwrap().1, 10);
}

#[test]
fn equal_trees_give_only_equal_lines() {
    let fake = Fake::default()
        .with("/g", vec![file("x", 3, 5), file("y", 4, 6)])
        .with("/d", vec![file("y", 4, 6), file("x", 3, 5)]);
    let j = job(Path::new("/g"), Path::new("/d"), Options::default());
    let (batches, end) = collect(|sink| run(&fake, None, &j, &AtomicBool::new(false), sink));
    let all = lines(&batches);
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|l| l.base == Sign::Equal));
    assert!(!end.cancelled);
}

#[test]
fn many_lines_go_in_several_batches_and_the_last_ones_are_flushed() {
    let names: Vec<Entry> = (0..7).map(|i| file(&format!("f{i}"), 1, 0)).collect();
    let fake = Fake::default().with("/g", names).with("/d", Vec::new());
    let j = job(Path::new("/g"), Path::new("/d"), Options::default());
    // (no time-based batch: only by count, 3 lines at most)
    let (batches, _) = collect(|sink| {
        run_with(
            &fake,
            None,
            &j,
            &AtomicBool::new(false),
            Duration::from_secs(3600),
            3,
            sink,
        );
    });
    let sizes: Vec<usize> = batches.iter().map(|(l, _)| l.len()).collect();
    assert_eq!(sizes, [3, 3, 1], "two full batches, then the last line");
    assert_eq!(lines(&batches).len(), 7);
    assert_eq!(
        batches.last().unwrap().1,
        7,
        "the final count of items read"
    );
}

#[test]
fn a_cancel_stops_the_walk_and_says_so_without_untrue_lines() {
    let cancel = Arc::new(AtomicBool::new(false));
    let mut fake = two_trees();
    // (cut while `sous` is listed: the walk would take it as unreadable)
    fake.cut = Some((PathBuf::from("/g/sous"), cancel.clone()));
    let j = job(Path::new("/g"), Path::new("/d"), Options::default());
    let (batches, end) = collect(|sink| run(&fake, None, &j, &cancel, sink));
    let all = lines(&batches);
    assert_eq!(all.len(), 4, "the roots' lines, found before the cancel");
    assert!(all.iter().all(|l| l.why != Some(Why::Unreadable)));
    assert!(end.cancelled);
    assert_eq!(end.unreadable_count, 0, "a listing cut is not unreadable");
    assert_eq!(end.unreadable_root, None);
}

#[test]
fn a_cancel_before_the_start_lists_nothing() {
    let fake = two_trees();
    let j = job(Path::new("/g"), Path::new("/d"), Options::default());
    let (batches, end) = collect(|sink| run(&fake, None, &j, &AtomicBool::new(true), sink));
    assert!(lines(&batches).is_empty());
    assert!(end.cancelled);
    assert_eq!(fake.lists.load(Ordering::SeqCst), 0);
}

#[test]
fn an_unreadable_root_is_told_with_its_side_and_its_error() {
    let fake = Fake::default()
        .with("/g", vec![file("x", 1, 0)])
        .refused("/d", ListError::AccessDenied);
    let j = job(Path::new("/g"), Path::new("/d"), Options::default());
    let (batches, end) = collect(|sink| run(&fake, None, &j, &AtomicBool::new(false), sink));
    assert!(lines(&batches).is_empty(), "nothing compared");
    assert_eq!(
        end.unreadable_root,
        Some((Side::Right, ListError::AccessDenied))
    );
    assert!(!end.cancelled);

    let j = job(Path::new("/nulle"), Path::new("/d"), Options::default());
    let (_, end) = collect(|sink| run(&fake, None, &j, &AtomicBool::new(false), sink));
    assert_eq!(end.unreadable_root, Some((Side::Left, ListError::NotFound)));
}

#[test]
fn an_unreadable_subfolder_is_a_line_and_not_a_root() {
    let fake = Fake::default()
        .with("/g", vec![dir("prive")])
        .with("/d", vec![dir("prive")])
        .with("/g/prive", Vec::new())
        .refused("/d/prive", ListError::AccessDenied);
    let j = job(Path::new("/g"), Path::new("/d"), Options::default());
    let (batches, end) = collect(|sink| run(&fake, None, &j, &AtomicBool::new(false), sink));
    let all = lines(&batches);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].why, Some(Why::Unreadable));
    assert_eq!(end.unreadable_root, None);
    assert_eq!(end.unreadable_count, 1);
}

/// A folder under the system's temporary folder, emptied first and removed when dropped.
struct TempTree(PathBuf);

impl TempTree {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("hold-engine-compare-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(path.join("g")).unwrap();
        std::fs::create_dir_all(path.join("d")).unwrap();
        Self(path)
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        std::fs::write(self.0.join(rel), bytes).unwrap();
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The real disk, files with one time so that only their contents can tell them apart.
struct Disk;

impl DirSource for Disk {
    fn list(
        &self,
        folder: &Path,
        _batch: usize,
        _cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        let read = std::fs::read_dir(folder).map_err(crate::archives::io_error)?;
        let entries: Vec<Entry> = read
            .filter_map(Result::ok)
            .map(|e| {
                let meta = e.metadata().unwrap();
                let name = e.file_name().to_string_lossy().into_owned();
                if meta.is_dir() {
                    dir(&name)
                } else {
                    file(&name, meta.len(), 1_000_000)
                }
            })
            .collect();
        let n = entries.len();
        on_batch(entries);
        Ok(n)
    }
}

#[test]
fn contents_mode_reads_the_files_and_tells_apart_those_whose_bytes_differ() {
    let t = TempTree::new("contents");
    t.write("g/pareil.bin", b"abcdef");
    t.write("d/pareil.bin", b"abcdef");
    t.write("g/change.bin", b"abcdef");
    t.write("d/change.bin", b"abcxef");
    let options = Options {
        contents: true,
        ..Options::default()
    };
    let j = job(&t.0.join("g"), &t.0.join("d"), options);
    let (batches, end) = collect(|sink| run(&Disk, None, &j, &AtomicBool::new(false), sink));
    let mut got = signs(&lines(&batches));
    got.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        got,
        [
            ("change.bin".to_string(), Sign::Differs),
            ("pareil.bin".to_string(), Sign::Equal),
        ]
    );
    let all = lines(&batches);
    let change = all
        .iter()
        .find(|l| l.left.as_ref().unwrap().name == "change.bin");
    assert_eq!(change.unwrap().why, Some(Why::ContentDiffers));
    assert_eq!(end, CompareEnd::default());

    // without it, the same facts are equal
    let j = job(&t.0.join("g"), &t.0.join("d"), Options::default());
    let (batches, _) = collect(|sink| run(&Disk, None, &j, &AtomicBool::new(false), sink));
    assert!(lines(&batches).iter().all(|l| l.base == Sign::Equal));
}

#[test]
fn contents_mode_reads_the_files_of_the_subfolders() {
    let t = TempTree::new("sous");
    std::fs::create_dir_all(t.0.join("g/sous")).unwrap();
    std::fs::create_dir_all(t.0.join("d/sous")).unwrap();
    t.write("g/sous/a.bin", b"12345");
    t.write("d/sous/a.bin", b"12345");
    let options = Options {
        contents: true,
        ..Options::default()
    };
    let j = job(&t.0.join("g"), &t.0.join("d"), options);
    let (batches, end) = collect(|sink| run(&Disk, None, &j, &AtomicBool::new(false), sink));
    let all = lines(&batches);
    assert_eq!(signs(&all), [("sous\\a.bin".to_string(), Sign::Equal)]);
    assert_eq!(end, CompareEnd::default());
}
