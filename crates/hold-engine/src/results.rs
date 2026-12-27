//! A search's results, listed like a folder (lot 5, the results tab; ADR 0005): the state keeps
//! them and hands them over ([`hold_core::state::Effects::results`]); [`ResultsDirs`] serves them
//! under their path ([`results_path`](hold_core::archive::results_path)), from memory, through
//! the same [`DirSource`] as the folders and the archives. Every other path goes to the source
//! it wraps.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hold_core::archive::{Place, results_id};
use hold_core::entry::Entry;
use hold_core::listing::ListError;
use hold_core::state::ResultsStore;

use crate::lister::DirSource;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The results kept in memory, served by their number; the folders and archives, by `inner`.
pub struct ResultsDirs {
    inner: Arc<dyn DirSource>,
    kept: Mutex<HashMap<u64, Arc<[Entry]>>>,
}

impl ResultsDirs {
    /// `inner`'s folders, and the results the state hands over.
    pub fn new(inner: Arc<dyn DirSource>) -> Self {
        Self {
            inner,
            kept: Mutex::default(),
        }
    }

    /// Keeps the results `store` hands over in the place of those before, or forgets them.
    pub fn keep(&self, store: ResultsStore) {
        let mut kept = lock(&self.kept);
        match store.entries {
            Some(entries) => {
                kept.insert(store.id, entries);
            }
            None => {
                kept.remove(&store.id);
            }
        }
    }

    /// How many results are kept, for the tests.
    pub fn kept(&self) -> usize {
        lock(&self.kept).len()
    }
}

impl DirSource for ResultsDirs {
    fn list(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        self.list_placed(dir, batch, cancelled, &mut |_| {}, on_batch)
    }

    fn list_placed(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        self.list_stepped(dir, batch, cancelled, &mut |_| {}, on_place, on_batch)
    }

    fn list_stepped(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_step: &mut dyn FnMut(&'static str),
        on_place: &mut dyn FnMut(Place),
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        let Some(id) = results_id(dir) else {
            return (self.inner).list_stepped(dir, batch, cancelled, on_step, on_place, on_batch);
        };
        // (taken out of the lock: the batches go out without it)
        let entries = lock(&self.kept).get(&id).cloned();
        let Some(entries) = entries else {
            return Err(ListError::NotFound);
        };
        for some in entries.chunks(batch.max(1)) {
            if cancelled() {
                return Err(ListError::Cancelled);
            }
            on_batch(some.to_vec());
        }
        Ok(entries.len())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use hold_core::archive::results_path;
    use hold_core::entry::EntryKind;

    use super::*;

    /// A folder source that lists one name in any folder.
    struct Disk;

    impl DirSource for Disk {
        fn list(
            &self,
            _: &Path,
            _: usize,
            _: &dyn Fn() -> bool,
            on_batch: &mut dyn FnMut(Vec<Entry>),
        ) -> Result<usize, ListError> {
            on_batch(vec![Entry::new("disque.txt", EntryKind::File, 1, 0, 0)]);
            Ok(1)
        }
    }

    fn listed(dirs: &ResultsDirs, dir: &Path) -> Result<Vec<String>, ListError> {
        let mut names = Vec::new();
        dirs.list(dir, 2, &|| false, &mut |b| {
            names.extend(b.into_iter().map(|e| e.name.to_string()));
        })?;
        Ok(names)
    }

    fn hit(path: &str) -> Entry {
        let mut e = Entry::new(path.rsplit('\\').next().unwrap(), EntryKind::File, 1, 0, 0);
        e.name = path.into();
        e
    }

    #[test]
    fn results_are_served_from_memory_under_their_id() {
        let dirs = ResultsDirs::new(Arc::new(Disk));
        let results = results_path(3);
        assert_eq!(listed(&dirs, &results), Err(ListError::NotFound));
        dirs.keep(ResultsStore {
            id: 3,
            entries: Some(vec![hit(r"D:\a.pdf"), hit(r"D:\b\c.pdf"), hit(r"E:\d.pdf")].into()),
        });
        assert_eq!(
            listed(&dirs, &results).unwrap(),
            [r"D:\a.pdf", r"D:\b\c.pdf", r"E:\d.pdf"]
        );
        // the folders are the disk's
        assert_eq!(
            listed(&dirs, &PathBuf::from(r"D:\Projets")).unwrap(),
            ["disque.txt"]
        );
        // new results take the place of the old ones; forgotten, they are no more
        dirs.keep(ResultsStore {
            id: 3,
            entries: Some(vec![hit(r"D:\x.pdf")].into()),
        });
        assert_eq!(listed(&dirs, &results).unwrap(), [r"D:\x.pdf"]);
        dirs.keep(ResultsStore {
            id: 3,
            entries: None,
        });
        assert_eq!(dirs.kept(), 0);
        assert_eq!(listed(&dirs, &results), Err(ListError::NotFound));
    }

    #[test]
    fn a_cancelled_listing_of_results_stops() {
        let dirs = ResultsDirs::new(Arc::new(Disk));
        dirs.keep(ResultsStore {
            id: 1,
            entries: Some(vec![hit(r"D:\a"), hit(r"D:\b"), hit(r"D:\c")].into()),
        });
        let result = dirs.list(&results_path(1), 2, &|| true, &mut |_| {});
        assert_eq!(result, Err(ListError::Cancelled));
    }
}
