//! The name index's folders, read from Windows by `hold-win`: listed with their file ids, the
//! walk's threads lowered, spinning disks told apart; and what the indexer reads besides
//! ([`WindowsIndexSource`]): the volume, its change journal, a watcher, the idle time.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::index::{IndexDirs, Listed};
use crate::indexer::{Changed, Gap, IndexSource, Journal, VolumeFacts};

/// [`IndexDirs`] on Windows.
pub struct WindowsIndexDirs;

impl IndexDirs for WindowsIndexDirs {
    fn list(&self, dir: &Path) -> Option<Vec<Listed>> {
        Some(
            hold_win::index_dir::list_with_ids(dir)?
                .into_iter()
                .map(|e| Listed {
                    name: e.name,
                    attrs: e.attrs,
                    reparse_tag: e.reparse_tag,
                    file_id: e.file_id,
                })
                .collect(),
        )
    }

    fn file_id(&self, path: &Path) -> Option<u64> {
        hold_win::usn::file_id(path)
    }

    fn spinning(&self, root: &Path) -> bool {
        hold_win::disk::disk_info(root).seek_penalty == Some(true)
    }

    fn lower_thread(&self, spinning: bool) {
        hold_win::idle::lower_this_thread(spinning);
    }
}

/// [`IndexSource`] on Windows.
pub struct WindowsIndexSource;

impl IndexDirs for WindowsIndexSource {
    fn list(&self, dir: &Path) -> Option<Vec<Listed>> {
        WindowsIndexDirs.list(dir)
    }

    fn file_id(&self, path: &Path) -> Option<u64> {
        WindowsIndexDirs.file_id(path)
    }

    fn spinning(&self, root: &Path) -> bool {
        WindowsIndexDirs.spinning(root)
    }

    fn lower_thread(&self, spinning: bool) {
        WindowsIndexDirs.lower_thread(spinning);
    }
}

impl IndexSource for WindowsIndexSource {
    fn volume(&self, root: &Path) -> Option<VolumeFacts> {
        hold_win::idle::volume_facts(root).map(|f| VolumeFacts {
            fs: f.fs,
            external: f.external,
            fixed: f.fixed,
            journaled: f.journaled,
            spinning: f.spinning,
        })
    }

    fn journal(&self, root: &Path) -> Option<Journal> {
        hold_win::usn::journal(root).map(|j| Journal {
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
        hold_win::usn::changed_folders(root, id, from, max).map_err(|g| match g {
            hold_win::usn::Gap::Lost => Gap::Lost,
            hold_win::usn::Gap::Unreadable => Gap::Unreadable,
        })
    }

    fn watch(&self, root: &Path, changed: Changed) -> Option<Box<dyn Send>> {
        let w = hold_win::watch::watch_tree(root, move |dir: Option<PathBuf>| changed(dir)).ok()?;
        Some(Box::new(w))
    }

    fn idle_for(&self) -> Duration {
        hold_win::idle::idle_for()
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    use super::*;
    use crate::index::{Excluded, Index, Pattern};

    #[test]
    fn indexes_a_real_folder() {
        let d = std::env::temp_dir().join(format!("hold-win-index-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Projets").join("node_modules")).unwrap();
        std::fs::write(d.join("Projets").join("facture été.pdf"), b"x").unwrap();
        std::fs::write(
            d.join("Projets").join("node_modules").join("caché.js"),
            b"x",
        )
        .unwrap();
        let ix = Index::build(
            &d,
            &WindowsIndexDirs,
            &Excluded::default(),
            &AtomicBool::new(false),
            &AtomicUsize::new(0),
        );
        let hits = ix
            .search(
                &Pattern::new("FACTURE"),
                None,
                false,
                10,
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, d.join("Projets").join("facture été.pdf"));
        assert!(
            ix.search(
                &Pattern::new("caché"),
                None,
                false,
                10,
                &AtomicBool::new(false)
            )
            .unwrap()
            .is_empty()
        );
        std::fs::remove_dir_all(&d).unwrap();
    }
}
