//! The name index's folders, read from Windows by `hold-win`: listed with their file ids, the
//! walk's threads lowered, spinning disks told apart.

use std::path::Path;

use crate::index::{IndexDirs, Listed};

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
