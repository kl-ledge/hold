// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/recycle.rs at 00303a5, adapted for Hold.

//! Putting back what Hold sent to the Recycle Bin, for Ctrl Z: each item's `$R` entry is
//! moved back to its old path and its `$I` record removed, what the bin's own "undelete"
//! does, without the shell's engine (rustyfiles issue 571: the bin's verb never came back
//! when the items were no longer there, and nothing could cancel it).
//!
//! Reduced for Hold (lot 3, task 2): the restore and the bin's records only. Listing the bin,
//! its verbs, emptying it and its drag and drop are left out.
//!
//! Blocking: call from a worker thread.

use std::path::{Path, PathBuf};

use super::fileops::rename_no_replace;
use crate::exact;
use crate::trace::trace;

/// What [`restore_moved`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Restored {
    /// Put back where they were deleted from.
    pub done: usize,
    /// No longer in the bin (emptied, restored, or deleted for good meanwhile).
    pub gone: usize,
    /// Not put back, and left in the bin: their old place is taken by another item, or the
    /// move back failed. (original path, path in the bin), so the caller can name them.
    pub taken: Vec<(PathBuf, PathBuf)>,
}

/// Puts items Hold itself sent to the bin back where they were. `pairs` are (original path,
/// path in the bin), as the delete recorded them (`Tracker::results`). An item whose old
/// place is taken is never put over it: it stays in the bin and is told in
/// [`Restored::taken`]. Checked between items, `cancel` stops it.
pub fn restore_moved(pairs: &[(PathBuf, PathBuf)], cancel: &dyn Fn() -> bool) -> Restored {
    let mut out = Restored::default();
    for (orig, bin) in pairs {
        if cancel() {
            break;
        }
        if exact::symlink_metadata(bin).is_err() {
            out.gone += 1;
            continue;
        }
        if exact::symlink_metadata(orig).is_ok() {
            out.taken.push((orig.clone(), bin.clone()));
            continue;
        }
        if let Some(dir) = orig.parent() {
            let _ = exact::create_dir_all(dir);
        }
        // (never over an item that took the place meanwhile)
        match rename_no_replace(bin, orig) {
            Ok(()) => {
                out.done += 1;
                if let Some(info) = info_record_of(bin) {
                    let _ = std::fs::remove_file(info);
                }
            }
            Err(e) => {
                trace!("restore {}: {e}", orig.display());
                out.taken.push((orig.clone(), bin.clone()));
            }
        }
    }
    if out.done > 0 {
        // (the bin may be empty now: its icon and views are told, as after a recycle)
        super::fastrecycle::notify_bin();
    }
    out
}

/// The `$I` record of a bin entry `$R…` (same folder, same rest of the name).
pub fn info_record_of(bin: &Path) -> Option<PathBuf> {
    let name = bin.file_name()?.to_string_lossy().into_owned();
    let rest = name.strip_prefix("$R")?;
    Some(bin.with_file_name(format!("$I{rest}")))
}

/// What a bin record (`$I...`) says about the item beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoRecord {
    /// The item's size in bytes when it was recycled.
    pub size: u64,
    /// The deletion time as a FILETIME (UTC).
    pub deleted: u64,
    /// Where the item was deleted from, as a full path.
    pub original: String,
}

/// Reads a bin record, in either format Windows writes (`fastrecycle::info_bytes` makes
/// version 2). `None` when the bytes are not a record of a version this knows.
pub fn parse_info_record(bytes: &[u8]) -> Option<InfoRecord> {
    let word = |at: usize| -> Option<u64> {
        let mut w = [0u8; 8];
        w.copy_from_slice(bytes.get(at..at + 8)?);
        Some(u64::from_le_bytes(w))
    };
    let version = word(0)?;
    let size = word(8)?;
    let deleted = word(16)?;
    let units: Vec<u16> = match version {
        // (the path's length in UTF-16 units comes first, the NUL at its end counted)
        2 => {
            let len = u32::from_le_bytes(bytes.get(24..28)?.try_into().ok()?) as usize;
            bytes
                .get(28..28usize.checked_add(len.checked_mul(2)?)?)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect()
        }
        // (Windows Vista and 7: no length, the path always takes 260 characters)
        1 => bytes
            .get(24..24 + 260 * 2)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect(),
        _ => return None,
    };
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    let original = String::from_utf16_lossy(&units[..end]);
    (!original.is_empty()).then_some(InfoRecord {
        size,
        deleted,
        original,
    })
}

#[cfg(test)]
mod tests {
    use super::super::fastrecycle::{self, testing::*};
    use super::super::fileops::{Tracker, lock};
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    fn recycled(paths: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
        let t = Arc::new(Tracker::new(
            Box::new(|_, _, _| {}),
            Arc::new(AtomicBool::new(false)),
        ));
        let rest = fastrecycle::recycle(paths, &t);
        let pairs = lock(&t.results).clone();
        if !rest.is_empty() {
            take_out_of_bin(&pairs);
            panic!("left to the engine: {rest:?}");
        }
        pairs
    }

    #[test]
    fn records_of_both_versions_are_read() {
        let r = parse_info_record(&fastrecycle::info_bytes(9, 7, r"C:\x\été.txt")).unwrap();
        assert_eq!(
            (r.size, r.deleted, r.original.as_str()),
            (9, 7, r"C:\x\été.txt")
        );
        let mut v1 = vec![0u8; 24 + 520];
        v1[0] = 1;
        for (i, u) in r"D:\a".encode_utf16().enumerate() {
            v1[24 + i * 2..26 + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        assert_eq!(parse_info_record(&v1).unwrap().original, r"D:\a");
        assert!(parse_info_record(&[3u8; 40]).is_none());
        assert!(parse_info_record(&[2u8; 10]).is_none());
        assert_eq!(
            info_record_of(Path::new(r"C:\$Recycle.Bin\S\$RABC.txt")),
            Some(PathBuf::from(r"C:\$Recycle.Bin\S\$IABC.txt"))
        );
        assert_eq!(info_record_of(Path::new(r"C:\x\a.txt")), None);
    }

    /// A file and a folder sent to the bin come back to their places, with their content,
    /// and their records go.
    #[test]
    fn restore_moved_puts_items_back() {
        let _bin = hold_bin();
        let s = Scratch::new("restore");
        if not_run_without_fast_bin("recycle::tests::restore_moved_puts_items_back", &s.0) {
            return;
        }
        let (file, dir) = (s.0.join("a.txt"), s.0.join("dossier"));
        std::fs::write(&file, b"a").unwrap();
        std::fs::create_dir_all(dir.join("sous")).unwrap();
        std::fs::write(dir.join(r"sous\b.txt"), b"b").unwrap();
        let pairs = recycled(&[file.clone(), dir.clone()]);
        assert!(!file.exists() && !dir.exists());
        let back = restore_moved(&pairs, &|| false);
        let records: Vec<bool> = pairs
            .iter()
            .map(|(_, r)| info_record_of(r).unwrap().exists())
            .collect();
        take_out_of_bin(&pairs);
        assert_eq!(
            back,
            Restored {
                done: 2,
                gone: 0,
                taken: vec![]
            }
        );
        assert_eq!(std::fs::read(&file).unwrap(), b"a");
        assert_eq!(std::fs::read(dir.join(r"sous\b.txt")).unwrap(), b"b");
        assert_eq!(records, [false, false], "the $I records went with them");
        // a second time: nothing left in the bin
        assert_eq!(restore_moved(&pairs, &|| false).gone, 2);
    }

    /// An item whose place was taken meanwhile is not put back over it: it stays in the bin
    /// and is told.
    #[test]
    fn restore_refuses_taken_name() {
        let _bin = hold_bin();
        let s = Scratch::new("taken");
        if not_run_without_fast_bin("recycle::tests::restore_refuses_taken_name", &s.0) {
            return;
        }
        let (a, b) = (s.0.join("a.txt"), s.0.join("b.txt"));
        std::fs::write(&a, b"ancien a").unwrap();
        std::fs::write(&b, b"ancien b").unwrap();
        let pairs = recycled(&[a.clone(), b.clone()]);
        std::fs::write(&a, b"nouveau a").unwrap();
        let back = restore_moved(&pairs, &|| false);
        let still_in_bin = pairs[0].1.exists();
        take_out_of_bin(&pairs);
        assert_eq!(back.done, 1);
        assert_eq!(back.taken, vec![pairs[0].clone()]);
        assert!(still_in_bin, "the skipped item stays in the bin");
        assert_eq!(std::fs::read(&a).unwrap(), b"nouveau a", "not replaced");
        assert_eq!(std::fs::read(&b).unwrap(), b"ancien b");
        // and cancelled before the first: nothing is done
        assert_eq!(restore_moved(&pairs, &|| true), Restored::default());
    }
}
