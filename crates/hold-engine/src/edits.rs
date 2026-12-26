//! The journal of the archives being changed (lot 8, decision 190). An archive is written again in a
//! hidden file beside it (`.hold-<process>-e<n>.tmp`), which an ordinary end removes. A hard end
//! (Hold killed, the machine stopped) leaves it: before each change, a note in the journal's folder
//! names the folders the hidden file goes into and this process, and the next start removes there
//! the hidden files of that process, and only them. Hold never removes what it did not make.
//!
//! Without a folder for the journal (no `%LOCALAPPDATA%`), nothing is noted, and nothing swept.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Where the notes go: the copies' journal folder. Set once, before the first change.
pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// The name of a note: `edit-<process>-<n>.txt`.
fn note_name(process: u32, n: u64) -> String {
    format!("edit-{process}-{n}.txt")
}

/// The process a note's name says, for one of the journal's notes.
fn note_process(name: &str) -> Option<u32> {
    let (process, rest) = name.strip_prefix("edit-")?.split_once('-')?;
    let n = rest.strip_suffix(".txt")?;
    (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then(|| process.parse().ok())?
}

/// The folders the hidden file of `archive` can be in: its own, and that of the file a link
/// leads to (the target is what is written again, decision 198).
fn folders(archive: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = archive
        .parent()
        .map(Path::to_path_buf)
        .into_iter()
        .collect();
    let linked = fs::symlink_metadata(archive).is_ok_and(|m| m.file_type().is_symlink());
    if linked
        && let Some(dir) = fs::canonicalize(archive)
            .ok()
            .and_then(|t| t.parent().map(Path::to_path_buf))
    {
        all.push(dir);
    }
    all
}

/// Notes that `archive` is being changed by this process, in `dir`; the note's path. Nothing is
/// noted when it cannot be written: the change goes on all the same.
fn note_in(dir: &Path, archive: &Path) -> Option<PathBuf> {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let at = dir.join(note_name(std::process::id(), n));
    let text: Vec<String> = folders(archive)
        .iter()
        .map(|f| f.to_string_lossy().into_owned())
        .collect();
    fs::create_dir_all(dir).ok()?;
    fs::write(&at, text.join("\n")).ok()?;
    Some(at)
}

/// Notes that `archive` is being changed ([`note_in`] the journal's folder).
// (the operations that change an archive run on Windows only)
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn note(archive: &Path) -> Option<PathBuf> {
    note_in(DIR.get()?, archive)
}

/// The change noted is over, however it ended: its note goes.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn done(note: Option<PathBuf>) {
    if let Some(at) = note {
        let _ = fs::remove_file(at);
    }
}

/// What the notes of `dir` leave of the processes that wrote them: in each folder named, the hidden
/// files of their process are removed; then the notes. The notes of this process are left: they are
/// of changes under way. Blocks on the disk: called on a worker, at the start.
fn sweep_in(dir: &Path) {
    let Ok(notes) = fs::read_dir(dir) else {
        return;
    };
    for note in notes.flatten() {
        let name = note.file_name().to_string_lossy().into_owned();
        let Some(process) = note_process(&name) else {
            continue;
        };
        if process == std::process::id() {
            continue;
        }
        let text = fs::read_to_string(note.path()).unwrap_or_default();
        for folder in text.lines().filter(|l| !l.is_empty()) {
            let Ok(items) = fs::read_dir(folder) else {
                continue;
            };
            for item in items.flatten() {
                let item_name = item.file_name().to_string_lossy().into_owned();
                let ours = hold_archive::rewrite_process(&item_name) == Some(process);
                if ours && item.file_type().is_ok_and(|t| t.is_file()) {
                    let _ = fs::remove_file(item.path());
                }
            }
        }
        let _ = fs::remove_file(note.path());
    }
}

/// Removes what the Holds that ended badly left while changing archives ([`sweep_in`] the journal's
/// folder).
pub fn sweep() {
    if let Some(dir) = DIR.get() {
        sweep_in(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hold-edits-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_note_names_its_process_and_goes_when_done() {
        let base = tmp("note");
        let journal = base.join("journal");
        let note = note_in(&journal, &base.join("a.zip")).expect("noted");
        let name = note.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(note_process(&name), Some(std::process::id()));
        assert_eq!(fs::read_to_string(&note).unwrap(), base.to_string_lossy());
        done(Some(note.clone()));
        assert!(!note.exists());
    }

    /// Only the hidden files of the process a note names go, in the folders it names; the note too.
    #[test]
    fn the_sweep_removes_only_what_the_process_noted_left() {
        let base = tmp("sweep");
        let (folder, journal) = (base.join("photos"), base.join("journal"));
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&journal).unwrap();
        let file = |name: &str| {
            let at = folder.join(name);
            fs::write(&at, b"x").unwrap();
            at
        };
        let left = file(".hold-4242-e0.tmp");
        let kept = [
            file(".hold-4243-e0.tmp"),
            file(".hold-4242-a0.tmp"),
            file(".hold-4242-e0.tmp.old"),
            file("a.zip"),
            file(&format!(".hold-{}-e0.tmp", std::process::id())),
        ];
        let note = journal.join(note_name(4242, 7));
        fs::write(&note, folder.to_string_lossy().as_bytes()).unwrap();
        let mine = journal.join(note_name(std::process::id(), 9));
        fs::write(&mine, folder.to_string_lossy().as_bytes()).unwrap();
        let other = journal.join("abc.json");
        fs::write(&other, b"{}").unwrap();
        sweep_in(&journal);
        assert!(!left.exists(), "what the process left goes");
        for k in &kept {
            assert!(k.exists(), "{k:?} stays");
        }
        assert!(!note.exists(), "its note goes");
        assert!(mine.exists(), "a change under way keeps its note");
        assert!(other.exists(), "the copies' journals stay");
    }

    #[cfg(unix)]
    #[test]
    fn an_archive_behind_a_link_notes_both_folders() {
        let base = tmp("link");
        let (real, shown) = (base.join("real"), base.join("shown"));
        fs::create_dir_all(&real).unwrap();
        fs::create_dir_all(&shown).unwrap();
        fs::write(real.join("a.zip"), b"x").unwrap();
        std::os::unix::fs::symlink(real.join("a.zip"), shown.join("a.zip")).unwrap();
        let all = folders(&shown.join("a.zip"));
        assert_eq!(all, [shown, fs::canonicalize(&real).unwrap()]);
    }
}
