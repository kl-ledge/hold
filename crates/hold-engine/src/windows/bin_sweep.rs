//! For the tests that send their own files to the real recycle bin: what they leave there goes,
//! even when they fail before their end. Left, it would fill the person's bin test after test,
//! and every recycle an agent asks for reads all the bin holds.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use hold_win::ops::recycle::parse_info_record;

/// Takes out of the bin, once dropped, what came there from under `root` since it was made. `root`
/// names the test and its process: nothing of the person's, nor of another test program running
/// at the same time, is touched.
pub(crate) struct BinSweep {
    root: PathBuf,
    begun: SystemTime,
}

impl BinSweep {
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            // (a record's time is the file system's, which may be a little behind)
            begun: SystemTime::now() - Duration::from_secs(2),
        }
    }
}

impl Drop for BinSweep {
    fn drop(&mut self) {
        out_of_bin_under(&self.root, self.begun);
    }
}

/// The path as compared: without the `\\?\` prefix, in lower case.
fn plain(path: &str) -> String {
    path.strip_prefix(r"\\?\").unwrap_or(path).to_lowercase()
}

/// Removes for good the bin's items that were in `root` or below, recycled since `since`. The
/// records of the bins of other users cannot be read, and are passed by.
fn out_of_bin_under(root: &Path, since: SystemTime) {
    let root = plain(&root.to_string_lossy());
    let Some(drive) = root.get(..3).filter(|d| d.ends_with(":\\")) else {
        return;
    };
    let Ok(bins) = fs::read_dir(format!("{drive}$Recycle.Bin")) else {
        return;
    };
    for bin in bins.flatten() {
        let Ok(entries) = fs::read_dir(bin.path()) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(rest) = name.strip_prefix("$I") else {
                continue;
            };
            let recent = e.metadata().and_then(|m| m.modified());
            if !recent.is_ok_and(|at| at >= since) {
                continue;
            }
            let Some(info) = fs::read(e.path()).ok().and_then(|b| parse_info_record(&b)) else {
                continue;
            };
            let original = plain(&info.original);
            let inside = original
                .strip_prefix(&root)
                .is_some_and(|after| after.is_empty() || after.starts_with('\\'));
            if !inside {
                continue;
            }
            let item = e.path().with_file_name(format!("$R{rest}"));
            let _ = match item.is_dir() {
                true => fs::remove_dir_all(&item),
                false => fs::remove_file(&item),
            };
            let _ = fs::remove_file(e.path());
        }
    }
}
