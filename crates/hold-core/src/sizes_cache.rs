//! The folder sizes kept from one launch to the next (lot 3, decision 20): a table path →
//! (size, partial, date of the walk), the [`MAX_KEPT`] most recent, in memory in the state
//! and on disk in `sizes.json`. A folder of a list that has a kept size shows it at once and
//! is walked again in the background; operations and the watch forget the sizes they make
//! wrong.
//!
//! [`load`] and [`save`] touch the disk: call them on a worker thread, never on the window's
//! thread nor under the state's lock. A damaged file is set aside (`sizes.json.bad-<secs>`)
//! and the table starts empty; a write goes through a temporary file, so that a crash never
//! leaves half a file.

use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::path;

/// How many sizes are kept: the most recent ones.
pub const MAX_KEPT: usize = 10_000;

/// The version of `sizes.json`.
pub const FILE_VERSION: u32 = 1;

/// A size kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kept {
    /// What the folder weighs.
    pub bytes: u64,
    /// A subfolder could not be read: the size shows a « + ».
    pub partial: bool,
    /// When it was walked, in seconds since 1970 (UTC).
    pub at: u64,
}

#[derive(Debug, Clone)]
struct Row {
    path: PathBuf,
    kept: Kept,
    /// The order of use: the highest is the most recent.
    seq: u64,
}

/// The kept sizes, by path without case.
#[derive(Debug, Clone, Default)]
pub struct KeptSizes {
    by_key: HashMap<String, Row>,
    next: u64,
    /// Changes when a size is added, changed or forgotten: the table is to be written.
    revision: u64,
}

/// The key of a path: Windows reads names without case; a trailing separator does not count.
fn key(p: &Path) -> String {
    let text = p.to_string_lossy();
    let trimmed = text.trim_end_matches(['\\', '/']);
    let trimmed = if trimmed.is_empty() { &*text } else { trimmed };
    trimmed.to_lowercase()
}

/// Seconds since 1970, now.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl KeptSizes {
    /// The size kept for `path`.
    pub fn get(&self, path: &Path) -> Option<Kept> {
        self.by_key.get(&key(path)).map(|r| r.kept)
    }

    /// How many sizes are kept.
    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    /// Whether no size is kept.
    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }

    /// Changes each time the table does: compared by the writer.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Keeps `path`'s size, walked at `at`, as the most recent one; the oldest goes beyond
    /// [`MAX_KEPT`].
    pub fn keep(&mut self, path: &Path, bytes: u64, partial: bool, at: u64) {
        self.next += 1;
        let seq = self.next;
        let kept = Kept { bytes, partial, at };
        let k = key(path);
        match self.by_key.get_mut(&k) {
            Some(row) => {
                if row.kept.bytes != bytes || row.kept.partial != partial {
                    self.revision += 1;
                }
                row.kept = kept;
                row.seq = seq;
            }
            None => {
                self.by_key.insert(
                    k,
                    Row {
                        path: path.to_path_buf(),
                        kept,
                        seq,
                    },
                );
                self.revision += 1;
                self.cap();
            }
        }
    }

    /// Drops the oldest sizes beyond [`MAX_KEPT`].
    fn cap(&mut self) {
        while self.by_key.len() > MAX_KEPT {
            let Some(oldest) = self
                .by_key
                .iter()
                .min_by_key(|(_, r)| r.seq)
                .map(|(k, _)| k.clone())
            else {
                return;
            };
            self.by_key.remove(&oldest);
        }
    }

    /// Forgets `path`'s size. Returns whether there was one.
    pub fn forget(&mut self, path: &Path) -> bool {
        let gone = self.by_key.remove(&key(path)).is_some();
        if gone {
            self.revision += 1;
        }
        gone
    }

    /// Forgets the size of `path` and of every folder above it: an operation changed what
    /// they hold.
    pub fn forget_with_parents(&mut self, path: &Path) {
        if self.by_key.is_empty() {
            return;
        }
        let mut at = Some(path.to_path_buf());
        while let Some(p) = at {
            self.forget(&p);
            at = path::parent(&p);
        }
    }

    /// The sizes, the most recent first: what [`save`] writes.
    pub fn entries(&self) -> Vec<(PathBuf, Kept)> {
        let mut rows: Vec<&Row> = self.by_key.values().collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.seq));
        rows.into_iter().map(|r| (r.path.clone(), r.kept)).collect()
    }

    /// The table of `entries`, the most recent first (as [`entries`](Self::entries) gives
    /// them), capped to [`MAX_KEPT`].
    pub fn from_entries(entries: Vec<(PathBuf, Kept)>) -> Self {
        let mut table = Self::default();
        let n = entries.len().min(MAX_KEPT) as u64;
        for (i, (path, kept)) in entries.into_iter().take(MAX_KEPT).enumerate() {
            let k = key(&path);
            table.by_key.entry(k).or_insert(Row {
                path,
                kept,
                seq: n - i as u64,
            });
        }
        table.next = n;
        table
    }
}

#[derive(Serialize, Deserialize)]
struct FileRow {
    path: String,
    bytes: u64,
    #[serde(default)]
    partial: bool,
    #[serde(default)]
    at: u64,
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    sizes: Vec<FileRow>,
}

/// `entries` (the most recent first) as `sizes.json`'s text.
pub fn to_json(entries: &[(PathBuf, Kept)]) -> Vec<u8> {
    let file = File {
        version: FILE_VERSION,
        sizes: entries
            .iter()
            .take(MAX_KEPT)
            .map(|(p, k)| FileRow {
                path: p.to_string_lossy().into_owned(),
                bytes: k.bytes,
                partial: k.partial,
                at: k.at,
            })
            .collect(),
    };
    serde_json::to_vec(&file).unwrap_or_default()
}

/// The table written in `bytes`; `None` when it is not `sizes.json`'s text.
pub fn from_json(bytes: &[u8]) -> Option<KeptSizes> {
    let file: File = serde_json::from_slice(bytes).ok()?;
    if file.version == 0 || file.version > FILE_VERSION {
        return None;
    }
    Some(KeptSizes::from_entries(
        file.sizes
            .into_iter()
            .map(|r| {
                (
                    PathBuf::from(r.path),
                    Kept {
                        bytes: r.bytes,
                        partial: r.partial,
                        at: r.at,
                    },
                )
            })
            .collect(),
    ))
}

/// Reads the table at `path`: empty when there is no file; a damaged file is set aside
/// beside it (`<name>.bad-<secs>`), never written over, and the table starts empty. The
/// note says what happened, for the log.
pub fn load(path: &Path) -> (KeptSizes, Option<String>) {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return (KeptSizes::default(), None),
        Err(e) => {
            return (
                KeptSizes::default(),
                Some(format!("sizes: {} unreadable: {e}", path.display())),
            );
        }
    };
    if let Some(table) = from_json(&bytes) {
        return (table, None);
    }
    let note = match set_aside(path) {
        Ok(backup) => format!("sizes: damaged, moved to {}", backup.display()),
        Err(e) => format!("sizes: damaged and could not be moved aside: {e}"),
    };
    (KeptSizes::default(), Some(note))
}

/// Writes `entries` to `path` through a temporary file (see
/// [`crate::settings::write_atomic`]).
///
/// # Errors
///
/// When the folder, the temporary file or the rename fails.
pub fn save(path: &Path, entries: &[(PathBuf, Kept)]) -> io::Result<()> {
    crate::settings::write_atomic(path, &to_json(entries))
}

/// Moves `path` to `<name>.bad-<secs>` beside it (another number if taken).
fn set_aside(path: &Path) -> io::Result<PathBuf> {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".bad-{}", now_secs()));
    let base = PathBuf::from(name);
    let mut backup = base.clone();
    let mut n = 1;
    while backup.exists() {
        let mut name = base.as_os_str().to_owned();
        name.push(format!("-{n}"));
        backup = PathBuf::from(name);
        n += 1;
    }
    std::fs::rename(path, &backup)?;
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    /// A folder of the test's own, removed when it ends.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let d = std::env::temp_dir().join(format!(
                "hold-sizes-{tag}-{}-{}",
                std::process::id(),
                now_secs()
            ));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn kept_by_path_without_case() {
        let mut t = KeptSizes::default();
        t.keep(&p(r"D:\x\Docs"), 10, false, 5);
        assert_eq!(
            t.get(&p(r"d:\X\docs\")),
            Some(Kept {
                bytes: 10,
                partial: false,
                at: 5
            })
        );
        assert!(t.forget(&p(r"D:\X\DOCS")));
        assert!(t.is_empty());
    }

    #[test]
    fn the_same_size_again_is_not_a_change_to_write() {
        let mut t = KeptSizes::default();
        t.keep(&p(r"D:\a"), 10, false, 1);
        let r = t.revision();
        t.keep(&p(r"D:\a"), 10, false, 2);
        assert_eq!(t.revision(), r);
        assert_eq!(t.get(&p(r"D:\a")).unwrap().at, 2, "its date is the new one");
        t.keep(&p(r"D:\a"), 11, false, 3);
        assert_ne!(t.revision(), r);
    }

    #[test]
    fn cache_capped_at_10000_most_recent() {
        let mut t = KeptSizes::default();
        for i in 0..MAX_KEPT + 5 {
            t.keep(&p(&format!(r"D:\d{i}")), i as u64, false, 0);
            if i == 9_000 {
                // used again: among the most recent
                t.keep(&p(r"D:\d0"), 0, false, 0);
            }
        }
        assert_eq!(t.len(), MAX_KEPT);
        assert!(t.get(&p(r"D:\d0")).is_some(), "walked again, kept");
        for gone in 1..=5 {
            assert!(t.get(&p(&format!(r"D:\d{gone}"))).is_none(), "d{gone}");
        }
        assert!(t.get(&p(&format!(r"D:\d{}", MAX_KEPT + 4))).is_some());
        let entries = t.entries();
        assert_eq!(entries.len(), MAX_KEPT);
        assert_eq!(entries[0].0, p(&format!(r"D:\d{}", MAX_KEPT + 4)));
        // the file holds as many, in the same order
        let back = from_json(&to_json(&entries)).unwrap();
        assert_eq!(back.len(), MAX_KEPT);
        assert_eq!(back.entries()[0].0, entries[0].0);
        assert_eq!(back.entries().last(), entries.last());
    }

    #[test]
    fn forget_with_parents_goes_up_to_the_root() {
        let mut t = KeptSizes::default();
        for d in [r"D:\", r"D:\a", r"D:\a\b", r"D:\a\b\c", r"D:\a\z", r"E:\a"] {
            t.keep(&p(d), 1, false, 0);
        }
        t.forget_with_parents(&p(r"D:\a\b\c\fichier.txt"));
        let left: Vec<String> = t
            .entries()
            .into_iter()
            .map(|(p, _)| p.to_string_lossy().into_owned())
            .collect();
        let mut left = left;
        left.sort();
        assert_eq!(left, [r"D:\a\z", r"E:\a"]);
    }

    #[test]
    fn written_and_read_back() {
        let d = TempDir::new("rw");
        let file = d.0.join("Hold").join("sizes.json");
        let mut t = KeptSizes::default();
        t.keep(&p(r"D:\a"), 1, true, 7);
        t.keep(&p(r"D:\b"), 2, false, 8);
        save(&file, &t.entries()).unwrap();
        let (back, note) = load(&file);
        assert_eq!(note, None);
        assert_eq!(back.entries(), t.entries());
        assert!(!d.0.join("Hold").join("sizes.json.tmp").exists());
    }

    #[test]
    fn cache_file_damaged_ignored_not_overwritten_badly() {
        let d = TempDir::new("bad");
        let file = d.0.join("sizes.json");
        std::fs::write(&file, b"{\"version\":1,\"sizes\":[{\"path\":").unwrap();
        let (t, note) = load(&file);
        assert!(t.is_empty(), "a damaged file is no size");
        assert!(note.unwrap().contains("damaged"));
        let names: Vec<String> = std::fs::read_dir(&d.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with("sizes.json.bad-"), "{names:?}");
        let damaged = std::fs::read(d.0.join(&names[0])).unwrap();
        assert!(
            damaged.starts_with(b"{\"version\":1"),
            "set aside as it was"
        );
        // the next write is a whole file, read back
        let mut t = t;
        t.keep(&p(r"D:\a"), 3, false, 1);
        save(&file, &t.entries()).unwrap();
        assert_eq!(load(&file).0.get(&p(r"D:\a")).unwrap().bytes, 3);
        // a newer Hold's file, or another file, is damaged too
        std::fs::write(&file, b"{\"version\":99,\"sizes\":[]}").unwrap();
        assert!(load(&file).0.is_empty());
    }

    #[test]
    fn no_file_is_an_empty_table_without_a_note() {
        let d = TempDir::new("none");
        let (t, note) = load(&d.0.join("sizes.json"));
        assert!(t.is_empty());
        assert_eq!(note, None);
    }
}
