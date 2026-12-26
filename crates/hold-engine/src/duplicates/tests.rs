//! The doublons' reading (lot 8, PR 20) over a fake disk in memory: what is compared, what is
//! read, hard links, OneDrive files, the minimum size, the protected folders, the service.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hold_core::disk_tree::{Chunk, DiskTree, Listed, Uncounted};
use hold_core::duplicates::{Candidate, DupNews, DupOutcome, HEAD};
use hold_core::state::DuplicatesJob;

use super::*;

/// `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`: a OneDrive file online only.
const ONLINE: u32 = 0x40_0000;

struct File {
    bytes: Vec<u8>,
    key: FileKey,
    attrs: u32,
    modified_ms: i64,
}

/// A disk in memory, which writes down every file opened.
#[derive(Default)]
struct Mem {
    files: Mutex<HashMap<PathBuf, File>>,
    opened: Mutex<Vec<PathBuf>>,
    roots: Vec<PathBuf>,
}

impl Mem {
    fn put(&self, path: &Path, bytes: Vec<u8>, key: u64) {
        self.put_with(path, bytes, key, 0);
    }

    fn put_with(&self, path: &Path, bytes: Vec<u8>, key: u64, attrs: u32) {
        self.files.lock().unwrap().insert(
            path.to_path_buf(),
            File {
                bytes,
                key: (7, key),
                attrs,
                modified_ms: key as i64 * 1000,
            },
        );
    }

    fn opened(&self, path: &Path) -> usize {
        self.opened
            .lock()
            .unwrap()
            .iter()
            .filter(|p| *p == path)
            .count()
    }
}

impl DupSource for Mem {
    fn facts(&self, file: &Path) -> Option<FileFacts> {
        let files = self.files.lock().unwrap();
        let f = files.get(file)?;
        Some(FileFacts {
            size: f.bytes.len() as u64,
            modified_ms: f.modified_ms,
            attrs: f.attrs,
        })
    }

    fn open(&self, file: &Path) -> Option<(FileKey, Box<dyn Read + Send>)> {
        self.opened.lock().unwrap().push(file.to_path_buf());
        let files = self.files.lock().unwrap();
        let f = files.get(file)?;
        if f.attrs & 0x8000_0000 != 0 {
            // (refused: in use)
            return None;
        }
        Some((f.key, Box::new(Cursor::new(f.bytes.clone()))))
    }

    fn protected_roots(&self) -> Vec<PathBuf> {
        self.roots.clone()
    }
}

/// `len` bytes of `fill`, the last one `last`.
fn bytes(len: usize, fill: u8, last: u8) -> Vec<u8> {
    let mut b = vec![fill; len];
    if let Some(l) = b.last_mut() {
        *l = last;
    }
    b
}

fn root() -> PathBuf {
    PathBuf::from(r"D:\x")
}

fn at(name: &str) -> PathBuf {
    root().join(name)
}

/// A tree of files directly in `D:\x`, by name and size.
fn tree(files: &[(&str, u64)]) -> Arc<DiskTree> {
    let listed: Vec<Listed> = files
        .iter()
        .map(|(n, s)| Listed {
            name: (*n).into(),
            size: *s,
            dir: false,
        })
        .collect();
    let chunks = vec![Chunk::new(1, 0, &listed)];
    Arc::new(DiskTree::assemble(
        &root(),
        1 + files.len(),
        chunks,
        Uncounted::default(),
        false,
    ))
}

/// The search over `mem`, every file of it listed in the tree with its size.
fn run(mem: &Mem, min: u64) -> DupOutcome {
    let files: Vec<(String, u64)> = mem
        .files
        .lock()
        .unwrap()
        .iter()
        .map(|(p, f)| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name, f.bytes.len() as u64)
        })
        .collect();
    let refs: Vec<(&str, u64)> = files.iter().map(|(n, s)| (n.as_str(), *s)).collect();
    let job = DuplicatesJob {
        token: 1,
        tree: tree(&refs),
        under: 0,
        min,
    };
    search(mem, &job, &|| false, &mut |_, _| {})
}

fn names(out: &DupOutcome) -> Vec<Vec<String>> {
    out.groups
        .iter()
        .map(|g| {
            g.files
                .iter()
                .map(|d| d.path.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        })
        .collect()
}

const BIG: usize = HEAD as usize * 3;

#[test]
fn files_of_different_sizes_are_never_read() {
    let mem = Mem::default();
    mem.put(&at("a.bin"), bytes(BIG, 1, 1), 1);
    mem.put(&at("b.bin"), bytes(BIG + 1, 1, 1), 2);
    let out = run(&mem, 1);
    assert!(out.groups.is_empty());
    assert_eq!(mem.opened(&at("a.bin")) + mem.opened(&at("b.bin")), 0);
}

#[test]
fn the_same_size_with_other_first_64_kb_is_not_a_duplicate() {
    let mem = Mem::default();
    mem.put(&at("a.bin"), bytes(BIG, 1, 9), 1);
    mem.put(&at("b.bin"), bytes(BIG, 2, 9), 2);
    let out = run(&mem, 1);
    assert!(out.groups.is_empty(), "{:?}", names(&out));
    assert_eq!(
        mem.opened(&at("a.bin")),
        1,
        "the start only, never the whole"
    );
    assert_eq!(mem.opened(&at("b.bin")), 1);
}

#[test]
fn the_same_first_64_kb_with_another_end_is_not_a_duplicate() {
    let mem = Mem::default();
    mem.put(&at("a.bin"), bytes(BIG, 1, 8), 1);
    mem.put(&at("b.bin"), bytes(BIG, 1, 9), 2);
    let out = run(&mem, 1);
    assert!(out.groups.is_empty(), "{:?}", names(&out));
    assert_eq!(mem.opened(&at("a.bin")), 2, "the start, then the whole");
    assert_eq!(out.skipped, 0);
}

#[test]
fn true_duplicates_are_found_the_biggest_waste_first() {
    let mem = Mem::default();
    mem.put(&at("IMG_2041.jpg"), bytes(BIG, 3, 3), 1);
    mem.put(&at("IMG_2041 (2).jpg"), bytes(BIG, 3, 3), 2);
    mem.put(&at("copie.jpg"), bytes(BIG, 3, 3), 3);
    mem.put(&at("x.txt"), bytes(1000, 5, 5), 4);
    mem.put(&at("y.txt"), bytes(1000, 5, 5), 5);
    mem.put(&at("other.jpg"), bytes(BIG, 4, 4), 6);
    let out = run(&mem, 1);
    assert_eq!(
        names(&out),
        vec![
            vec!["IMG_2041 (2).jpg", "IMG_2041.jpg", "copie.jpg"],
            vec!["x.txt", "y.txt"],
        ]
    );
    assert_eq!(out.groups[0].size, BIG as u64);
    assert_eq!(out.groups[0].wasted(), 2 * BIG as u64);
    assert_eq!(out.groups[0].files[1].modified_ms, 1000);
    // a file within its first 64 Ko is read once
    assert_eq!(mem.opened(&at("x.txt")), 1);
    assert!(!out.cancelled);
}

#[test]
fn hard_links_of_one_file_are_merged_not_duplicates() {
    let mem = Mem::default();
    mem.put(&at("a.bin"), bytes(BIG, 1, 1), 1);
    mem.put(&at("a-link.bin"), bytes(BIG, 1, 1), 1);
    let out = run(&mem, 1);
    assert!(
        out.groups.is_empty(),
        "two names of one file: {:?}",
        names(&out)
    );
    // with a real copy: one group of two, the names kept as links
    mem.put(&at("copy.bin"), bytes(BIG, 1, 1), 2);
    let out = run(&mem, 1);
    assert_eq!(out.groups.len(), 1);
    let g = &out.groups[0];
    assert_eq!(g.files.len(), 2, "{:?}", names(&out));
    assert_eq!(g.files.iter().map(|d| d.links.len()).sum::<usize>(), 1);
    assert_eq!(
        g.wasted(),
        BIG as u64,
        "the copy with two names frees nothing"
    );
}

#[test]
fn a_onedrive_file_online_only_is_never_read() {
    let mem = Mem::default();
    mem.put(&at("a.bin"), bytes(BIG, 1, 1), 1);
    mem.put(&at("b.bin"), bytes(BIG, 1, 1), 2);
    mem.put_with(&at("cloud.bin"), bytes(BIG, 1, 1), 3, ONLINE);
    let out = run(&mem, 1);
    assert_eq!(
        mem.opened(&at("cloud.bin")),
        0,
        "opening it would download it"
    );
    assert_eq!(names(&out), vec![vec!["a.bin", "b.bin"]]);
    assert_eq!(out.skipped, 0, "not unreadable: left alone");
}

#[test]
fn the_minimum_size_leaves_smaller_files_out() {
    let mem = Mem::default();
    mem.put(&at("a.bin"), bytes(1000, 1, 1), 1);
    mem.put(&at("b.bin"), bytes(1000, 1, 1), 2);
    assert_eq!(
        run(&mem, 1000).groups.len(),
        1,
        "exactly the minimum counts"
    );
    assert!(run(&mem, 1001).groups.is_empty());
    assert_eq!(mem.opened(&at("a.bin")), 1, "not read under the minimum");
}

#[test]
fn copies_in_the_folders_of_windows_are_protected() {
    let mut mem = Mem::default();
    mem.put(&at("a.dll"), bytes(1000, 1, 1), 1);
    mem.put(&at("b.dll"), bytes(1000, 1, 1), 2);
    // D:\x where Windows says its folder is
    mem.roots = vec![root()];
    let out = run(&mem, 1);
    assert!(out.groups[0].files.iter().all(|d| d.protected));
    mem.roots = vec![PathBuf::from(r"C:\Windows")];
    let out = run(&mem, 1);
    assert!(out.groups[0].files.iter().all(|d| !d.protected));
}

#[test]
fn unreadable_or_changed_files_are_skipped_and_counted() {
    let mem = Mem::default();
    mem.put(&at("a.bin"), bytes(BIG, 1, 1), 1);
    mem.put(&at("b.bin"), bytes(BIG, 1, 1), 2);
    mem.put_with(&at("locked.bin"), bytes(BIG, 1, 1), 3, 0x8000_0000);
    let out = run(&mem, 1);
    assert_eq!(out.skipped, 1);
    assert_eq!(names(&out), vec![vec!["a.bin", "b.bin"]]);
    // a file whose size changed since the measure
    let groups = vec![vec![
        Candidate {
            path: at("a.bin"),
            size: BIG as u64 + 5,
        },
        Candidate {
            path: at("b.bin"),
            size: BIG as u64 + 5,
        },
    ]];
    let out = find(&mem, groups, &|| false, &mut |_, _| {});
    assert_eq!(out.skipped, 2);
    assert!(out.groups.is_empty());
}

#[test]
fn a_stopped_search_finds_nothing() {
    let mem = Mem::default();
    mem.put(&at("a.bin"), bytes(BIG, 1, 1), 1);
    mem.put(&at("b.bin"), bytes(BIG, 1, 1), 2);
    let job = DuplicatesJob {
        token: 1,
        tree: tree(&[("a.bin", BIG as u64), ("b.bin", BIG as u64)]),
        under: 0,
        min: 1,
    };
    let out = search(&mem, &job, &|| true, &mut |_, _| {});
    assert!(out.cancelled);
    assert!(out.groups.is_empty());
}

#[test]
fn the_progress_counts_the_starts_then_the_whole_files() {
    let mem = Mem::default();
    mem.put(&at("a.bin"), bytes(BIG, 1, 1), 1);
    mem.put(&at("b.bin"), bytes(BIG, 1, 1), 2);
    let job = DuplicatesJob {
        token: 1,
        tree: tree(&[("a.bin", BIG as u64), ("b.bin", BIG as u64)]),
        under: 0,
        min: 1,
    };
    let mut told = Vec::new();
    search(&mem, &job, &|| false, &mut |d, t| told.push((d, t)));
    assert_eq!(told.first(), Some(&(0, 2 * HEAD)));
    let last = *told.last().unwrap();
    assert_eq!(last, (2 * HEAD + 2 * BIG as u64, 2 * HEAD + 2 * BIG as u64));
}

struct Sink(Mutex<std::sync::mpsc::Sender<(u64, DupNews)>>);

impl DupSink for Sink {
    fn news(&self, token: u64, news: DupNews) {
        let _ = self.0.lock().unwrap().send((token, news));
    }
}

fn sink() -> (Arc<Sink>, Receiver<(u64, DupNews)>) {
    let (tx, rx) = channel();
    (Arc::new(Sink(Mutex::new(tx))), rx)
}

fn done(rx: &Receiver<(u64, DupNews)>) -> (u64, DupOutcome) {
    loop {
        match rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the search ends")
        {
            (t, DupNews::Done(o)) => return (t, o),
            _ => continue,
        }
    }
}

#[test]
fn the_service_searches_on_its_own_thread_and_always_ends() {
    let finder: Arc<dyn crate::finder::FindSource> = Arc::new(NoDisk);
    let mem = Arc::new(Mem::default());
    mem.put(&at("a.bin"), bytes(BIG, 1, 1), 1);
    mem.put(&at("b.bin"), bytes(BIG, 1, 1), 2);
    let m = Measurer::new(finder.clone()).with_duplicates(mem);
    let (s, rx) = sink();
    let job = DuplicatesJob {
        token: 4,
        tree: tree(&[("a.bin", BIG as u64), ("b.bin", BIG as u64)]),
        under: 0,
        min: 1,
    };
    m.find_duplicates(job.clone(), s);
    let (t, o) = done(&rx);
    assert_eq!(t, 4);
    assert_eq!(o.groups.len(), 1);
    // without a source: it ends at once, stopped
    let (s, rx) = sink();
    Measurer::new(finder).find_duplicates(job, s);
    assert!(done(&rx).1.cancelled);
}

/// A Alt F7 disk that lists nothing: the measure is not what is tested here.
struct NoDisk;

impl crate::finder::FindSource for NoDisk {
    fn list(&self, _: &Path) -> Result<Vec<hold_core::entry::Entry>, crate::finder::FindSkip> {
        Err(crate::finder::FindSkip::Gone)
    }

    fn open_read(&self, _: &Path) -> Result<Box<dyn Read + Send>, crate::finder::FindSkip> {
        Err(crate::finder::FindSkip::Gone)
    }

    fn members(
        &self,
        _: &Path,
        _: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<crate::finder::Member>>, crate::finder::FindSkip> {
        Ok(None)
    }
}
