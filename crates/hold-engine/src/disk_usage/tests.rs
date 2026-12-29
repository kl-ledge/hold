use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hold_core::disk_tree::{DiskTree, UsageNews, UsageProgress};
use hold_core::entry::{Entry, EntryKind, attrs};

use super::*;
use crate::finder::{FindSkip, FindSource, Member};

/// A disk in memory: each folder's listing, or why it cannot be listed. `gone_after`: once that
/// many listings were given, every listing says the drive is gone (unplugged).
#[derive(Default)]
struct Disk {
    dirs: HashMap<PathBuf, Result<Vec<Entry>, FindSkip>>,
    listed: AtomicUsize,
    gone_after: Option<usize>,
    lowered: AtomicUsize,
}

impl Disk {
    fn dir(mut self, path: &str, entries: Vec<Entry>) -> Self {
        self.dirs.insert(PathBuf::from(path), Ok(entries));
        self
    }
    fn refused(mut self, path: &str) -> Self {
        self.dirs
            .insert(PathBuf::from(path), Err(FindSkip::Refused));
        self
    }
}

impl FindSource for Disk {
    fn list(&self, dir: &Path) -> Result<Vec<Entry>, FindSkip> {
        let n = self.listed.fetch_add(1, Ordering::SeqCst);
        if self.gone_after.is_some_and(|after| n >= after) {
            return Err(FindSkip::Gone);
        }
        self.dirs.get(dir).cloned().unwrap_or(Err(FindSkip::Gone))
    }
    fn open_read(&self, file: &Path) -> Result<Box<dyn Read + Send>, FindSkip> {
        panic!("the measure never reads a file: {file:?}")
    }
    fn members(&self, file: &Path, _: &dyn Fn() -> bool) -> Result<Option<Vec<Member>>, FindSkip> {
        panic!("the measure never opens an archive: {file:?}")
    }
    fn lower_thread(&self, _spinning: bool) {
        self.lowered.fetch_add(1, Ordering::SeqCst);
    }
}

fn file(name: &str, size: u64) -> Entry {
    Entry::new(name, EntryKind::File, size, 0, attrs::ARCHIVE)
}

fn dir(name: &str) -> Entry {
    Entry::new(name, EntryKind::Dir, 0, 0, attrs::DIRECTORY)
}

fn link(name: &str) -> Entry {
    let mut e = Entry::new(
        name,
        EntryKind::Dir,
        0,
        0,
        attrs::DIRECTORY | attrs::REPARSE_POINT,
    );
    e.link = true;
    e
}

fn online(name: &str, size: u64) -> Entry {
    // FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, with the cloud's reparse point: not a link
    Entry::new(
        name,
        EntryKind::File,
        size,
        0,
        attrs::REPARSE_POINT | 0x40_0000,
    )
}

/// /m: a/ (c.txt 5, d.txt 7, e/ (f 1)), b.txt 10.
fn disk() -> Disk {
    Disk::default()
        .dir("/m", vec![dir("a"), file("b.txt", 10)])
        .dir("/m/a", vec![file("c.txt", 5), file("d.txt", 7), dir("e")])
        .dir("/m/a/e", vec![file("f", 1)])
}

fn run(disk: &Disk) -> (DiskTree, bool, Vec<UsageProgress>) {
    let mut seen = Vec::new();
    let (tree, gone) = measure(disk, Path::new("/m"), &|| false, &mut |p| seen.push(p));
    (tree, gone, seen)
}

fn child(t: &DiskTree, of: u32, name: &str) -> u32 {
    t.children(of).find(|&i| t.name(i) == name).unwrap()
}

#[test]
fn the_whole_tree_is_measured() {
    let (t, gone, _) = run(&disk());
    assert!(!gone && !t.stopped());
    assert_eq!((t.size(0), t.files(0), t.folders(0)), (23, 4, 2));
    let a = child(&t, 0, "a");
    assert_eq!((t.size(a), t.files(a), t.folders(a)), (13, 3, 1));
    let f = child(&t, child(&t, a, "e"), "f");
    assert_eq!(t.path(f), Path::new("/m/a/e/f"));
}

#[test]
fn the_first_news_shows_the_folders_own_entries_at_once() {
    let (_, _, seen) = run(&disk());
    let first = &seen[0];
    let names: Vec<&str> = first.top.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["a", "b.txt"]);
    assert_eq!(
        (first.top[1].size, first.top[1].done),
        (10, true),
        "a file is done"
    );
    assert_eq!(
        (first.top[0].size, first.top[0].done),
        (0, false),
        "a/ not walked yet"
    );
}

#[test]
fn links_are_neither_followed_nor_counted() {
    let d = disk().dir("/m", vec![dir("a"), file("b.txt", 10), link("loop")]);
    let (t, _, _) = run(&d);
    assert_eq!((t.size(0), t.files(0), t.folders(0)), (23, 4, 2));
    assert!(t.children(0).all(|i| t.name(i) != "loop"));
    assert_eq!(d.listed.load(Ordering::SeqCst), 3, "/m/loop never listed");
}

#[test]
fn an_unreadable_folder_counts_for_nothing_and_is_said() {
    let d = disk().refused("/m/a/e");
    let (t, _, _) = run(&d);
    assert_eq!(t.size(0), 22);
    assert_eq!(t.uncounted().unreadable, 1);
    assert_eq!(t.folders(0), 2, "the folder itself is there");
}

#[test]
fn an_online_only_file_is_counted_by_its_size_never_read() {
    let d = disk().dir(
        "/m",
        vec![dir("a"), file("b.txt", 10), online("cloud.mp4", 1000)],
    );
    let (t, _, _) = run(&d);
    assert_eq!((t.size(0), t.files(0)), (1023, 5));
    assert_eq!(t.uncounted().online_only, 1);
}

#[test]
fn an_unplugged_drive_stops_with_what_was_found() {
    let d = Disk {
        gone_after: Some(2),
        ..disk()
    };
    let (t, gone, _) = run(&d);
    assert!(gone && t.stopped());
    assert_eq!(t.size(0), 22, "/m and /m/a were listed; e/ was not");
}

#[test]
fn a_folder_gone_meanwhile_is_not_an_unplugged_drive() {
    // e/ was deleted between the listing of a/ and its own: /m still answers
    let mut d = disk();
    d.dirs.remove(Path::new("/m/a/e"));
    let (t, gone, _) = run(&d);
    assert!(!gone && !t.stopped());
    assert_eq!(t.size(0), 22);
    assert_eq!(t.uncounted().unreadable, 0);
}

#[test]
fn a_stop_keeps_what_was_found() {
    let d = disk();
    let asked = AtomicUsize::new(0);
    let (t, gone) = measure(
        &d,
        Path::new("/m"),
        &|| asked.fetch_add(1, Ordering::SeqCst) >= 1,
        &mut |_| {},
    );
    assert!(!gone && t.stopped());
    assert!(t.size(0) < 23);
}

#[test]
fn an_unreadable_root_gives_an_empty_tree() {
    let d = Disk::default().refused("/m");
    let (t, gone, _) = run(&d);
    assert!(!gone);
    assert!(t.is_empty());
    assert_eq!(t.uncounted().unreadable, 1);
}

struct Sink(Mutex<Vec<(u64, UsageNews)>>);

impl UsageSink for Sink {
    fn news(&self, token: u64, news: UsageNews) {
        self.0.lock().unwrap().push((token, news));
    }
}

fn wait_done(sink: &Sink, token: u64) -> Arc<DiskTree> {
    for _ in 0..500 {
        let got = sink.0.lock().unwrap().iter().find_map(|(t, n)| match n {
            UsageNews::Done { tree, .. } if *t == token => Some(tree.clone()),
            _ => None,
        });
        if let Some(tree) = got {
            return tree;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no Done for {token}");
}

#[test]
fn the_measurer_walks_on_a_lowered_thread_of_its_own() {
    let d = Arc::new(disk());
    let m = Measurer::new(d.clone());
    let sink = Arc::new(Sink(Mutex::default()));
    m.start(7, PathBuf::from("/m"), sink.clone());
    let tree = wait_done(&sink, 7);
    assert_eq!(tree.size(0), 23);
    assert_eq!(d.lowered.load(Ordering::SeqCst), 1);
    assert!(sink.0.lock().unwrap().iter().all(|(t, _)| *t == 7));
}

#[test]
fn a_new_measure_stops_the_last() {
    let d = Arc::new(disk());
    let m = Measurer::new(d);
    let sink = Arc::new(Sink(Mutex::default()));
    m.start(1, PathBuf::from("/m"), sink.clone());
    m.start(2, PathBuf::from("/m"), sink.clone());
    assert_eq!(wait_done(&sink, 2).size(0), 23);
    // the first one ended too, stopped or finished: it never waits forever
    wait_done(&sink, 1);
}

#[test]
fn an_entry_still_there_is_told_from_one_gone() {
    let dir = std::env::temp_dir().join(format!("hold-usage-there-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.txt");
    std::fs::write(&file, b"x").unwrap();
    assert!(still_there(&dir) && still_there(&file));
    std::fs::remove_file(&file).unwrap();
    assert!(!still_there(&file));
    std::fs::remove_dir(&dir).unwrap();
    assert!(!still_there(&file), "its folder gone too");
}

#[test]
fn a_measure_stopped_says_which_folders_are_whole() {
    let d = Disk::default()
        .dir("/m", vec![dir("a"), dir("z")])
        .dir("/m/a", vec![file("c.txt", 5)])
        .dir("/m/z", vec![file("d.txt", 7)]);
    let stopped = || d.listed.load(Ordering::SeqCst) >= 2;
    let mut last = None;
    let (tree, _) = measure(&d, Path::new("/m"), &stopped, &mut |p| last = Some(p));
    assert!(tree.stopped());
    let top = last.unwrap().top;
    let top: Vec<_> = (top.iter())
        .map(|e| (e.name.as_str(), e.size, e.done))
        .collect();
    assert_eq!(top, [("a", 5, true), ("z", 0, false)]);
}
