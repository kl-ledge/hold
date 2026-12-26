//! Les doublons' disk, read from Windows by `hold-win` (lot 8, PR 20): a file looked at as its
//! folder lists it (nothing opened, so a OneDrive file online only is never downloaded), opened
//! shared so that nobody is stopped, told by its volume and number (hard links), and the
//! folders of Windows and of the programs where Windows says they are.

use std::io::Read;
use std::path::{Path, PathBuf};

use hold_core::entry::EntryKind;

use crate::duplicates::{DupSource, FileFacts, FileKey};

/// [`DupSource`] on Windows.
pub struct WinDups;

impl DupSource for WinDups {
    fn facts(&self, file: &Path) -> Option<FileFacts> {
        let dir = file.parent()?;
        let name = file.file_name()?.to_str()?;
        let e = hold_win::listing::stat_entry(dir, name).ok()??;
        // (a link is never read as a copy: its attributes say so)
        let attrs = if e.link || e.kind == EntryKind::Dir {
            e.attrs | 0x400
        } else {
            e.attrs
        };
        Some(FileFacts {
            size: e.size,
            modified_ms: e.modified_ms,
            attrs,
        })
    }

    fn open(&self, file: &Path) -> Option<(FileKey, Box<dyn Read + Send>)> {
        let f = hold_win::read::open_shared(file).ok()?;
        let (volume, index) = hold_win::archive_sys::file_id(&f).ok()?;
        Some(((u64::from(volume), index), Box::new(f)))
    }

    fn protected_roots(&self) -> Vec<PathBuf> {
        hold_win::known_folders::system_folders()
    }

    fn lower_thread(&self) {
        hold_win::idle::lower_this_thread(false);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use hold_core::duplicates::{Candidate, HEAD};

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hold-dups-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn candidates(dir: &Path, names: &[&str]) -> Vec<Vec<Candidate>> {
        let all: Vec<Candidate> = names
            .iter()
            .map(|n| {
                let path = dir.join(n);
                let size = std::fs::metadata(&path).unwrap().len();
                Candidate { path, size }
            })
            .collect();
        vec![all]
    }

    #[test]
    fn real_copies_are_found_and_a_hard_link_is_one_file() {
        let dir = temp("real");
        let body = vec![7u8; HEAD as usize * 2 + 3];
        std::fs::write(dir.join("a.bin"), &body).unwrap();
        std::fs::write(dir.join("b.bin"), &body).unwrap();
        std::fs::hard_link(dir.join("a.bin"), dir.join("a-link.bin")).unwrap();
        let mut other = body.clone();
        *other.last_mut().unwrap() = 8;
        std::fs::write(dir.join("c.bin"), &other).unwrap();
        let groups = candidates(&dir, &["a.bin", "a-link.bin", "b.bin", "c.bin"]);
        let out = crate::duplicates::find(&WinDups, groups, &|| false, &mut |_, _| {});
        assert_eq!(out.skipped, 0);
        assert_eq!(out.groups.len(), 1, "{out:?}");
        let g = &out.groups[0];
        assert_eq!(g.files.len(), 2, "a.bin and its link are one file: {out:?}");
        assert_eq!(g.files.iter().map(|d| d.links.len()).sum::<usize>(), 1);
        assert!(g.files.iter().all(|d| !d.protected && d.modified_ms > 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_in_the_folder_of_windows_is_protected() {
        let roots = WinDups.protected_roots();
        assert_eq!(roots.len(), 3, "{roots:?}");
        let inside = roots[0].join("System32").join("notepad.exe");
        assert!(hold_core::duplicates::is_protected(&inside, &roots));
        let dir = temp("prot");
        assert!(!hold_core::duplicates::is_protected(
            &dir.join("a.bin"),
            &roots
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_link_or_a_folder_is_never_read_as_a_copy() {
        let dir = temp("facts");
        std::fs::write(dir.join("a.bin"), b"abc").unwrap();
        std::fs::create_dir(dir.join("d")).unwrap();
        let f = WinDups.facts(&dir.join("a.bin")).unwrap();
        assert_eq!(f.size, 3);
        assert_eq!(f.attrs & 0x400, 0);
        assert_ne!(WinDups.facts(&dir.join("d")).unwrap().attrs & 0x400, 0);
        assert!(WinDups.facts(&dir.join("gone.bin")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
