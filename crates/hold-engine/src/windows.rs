//! The real sources, read from Windows by `hold-win`.

use std::path::Path;

use hold_core::drive::Drive;
use hold_core::entry::Entry;
use hold_core::listing::ListError;

use crate::drives::DriveSource;
use crate::lister::DirSource;

/// Folders read from the disk.
pub struct WinDirs;

impl DirSource for WinDirs {
    fn list(
        &self,
        dir: &Path,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        // each new type's registry entries are read here, on the listing's worker, so that
        // the rows' icon keys never read the registry under the state's lock
        let mut types = std::collections::HashSet::<std::sync::Arc<str>>::new();
        hold_win::listing::list_dir(dir, batch, cancelled, &mut |entries| {
            for e in &entries {
                if !e.ext.is_empty() && !types.contains(&e.ext) {
                    hold_win::thumbs::learn_type(&e.ext);
                    types.insert(e.ext.clone());
                }
            }
            on_batch(entries);
        })
    }
}

/// The drives Windows has, less the hidden ones and the empty card slots.
pub struct WinDrives;

impl DriveSource for WinDrives {
    fn drives(&self) -> Vec<Drive> {
        hold_win::drives::visible_drives()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lister::{Lister, ListingSink};
    use hold_core::entry::Filter;
    use hold_core::listing::TabId;
    use hold_core::sort::SortSpec;
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    struct Sink(Mutex<mpsc::Sender<(Vec<String>, bool)>>);

    impl ListingSink for Sink {
        fn progress(&self, _: TabId, _: u64, entries: Arc<[Entry]>, order: Arc<[u32]>, done: bool) {
            let names = order
                .iter()
                .map(|&i| entries[i as usize].name.to_string())
                .collect();
            let _ = self.0.lock().unwrap().send((names, done));
        }

        fn failed(&self, _: TabId, _: u64, error: ListError) {
            panic!("{error:?}");
        }
    }

    #[test]
    fn a_real_folder_is_listed_and_sorted_through_the_service() {
        let dir = std::env::temp_dir().join(format!("hold-engine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Zeta")).unwrap();
        for name in ["fichier10.txt", "fichier2.txt", "Alpha.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let (tx, rx) = mpsc::channel();
        let lister = Lister::new(Arc::new(WinDirs));
        lister.start(
            TabId(1),
            1,
            dir.clone(),
            SortSpec::default(),
            Filter::default(),
            Arc::new(Sink(Mutex::new(tx))),
        );
        let names = loop {
            let (names, done) = rx.recv_timeout(Duration::from_secs(10)).expect("listed");
            if done {
                break names;
            }
        };
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            names,
            ["Zeta", "Alpha.txt", "fichier2.txt", "fichier10.txt"]
        );
    }

    #[test]
    fn the_system_drive_is_among_the_drives() {
        assert!(WinDrives.drives().iter().any(|d| d.letter == 'C'));
    }
}
