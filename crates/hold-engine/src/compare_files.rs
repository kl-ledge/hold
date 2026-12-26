//! « Comparer deux fichiers » (lot 8, PR 34): the reading of a [`CompareFilesJob`], on the
//! `hold-compare-files` thread, never on the window's (decision 237). Each file is read whole
//! when neither is over [`MAX_TEXT`]; else both are read side by side, a piece at a time, up to
//! their first byte that differs (decision 230). The differences are [`hold_core::compare_files`]'s.

use std::fs::{File, Metadata};
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

use hold_core::compare_files::MAX_TEXT;
use hold_core::state::{CompareFilesJob, FileFacts, FileSide, FilesRead};

use crate::ops::words;

/// What is read of each file at a time when they are too big to be read whole.
const PIECE: usize = 64 << 10;

/// Reads the two files of `job`; `None`: stopped by `cancel` (the screen closed or another).
pub fn read(job: &CompareFilesJob, cancel: &AtomicBool) -> Option<FilesRead> {
    match read_both(&job.left, &job.right, cancel) {
        Ok(read) => read,
        Err(reason) => Some(FilesRead::Failed { reason }),
    }
}

fn read_both(left: &Path, right: &Path, cancel: &AtomicBool) -> Result<Option<FilesRead>, String> {
    let (mut l, l_facts) = open(left)?;
    let (mut r, r_facts) = open(right)?;
    if l_facts.size <= MAX_TEXT && r_facts.size <= MAX_TEXT {
        // (a file that grew since its size was read is read as too big)
        let l_bytes = whole(&mut l).map_err(|e| reason(left, &e))?;
        let r_bytes = whole(&mut r).map_err(|e| reason(right, &e))?;
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        if let (Some(lb), Some(rb)) = (l_bytes, r_bytes) {
            return Ok(Some(FilesRead::Both {
                left: (l_facts, lb),
                right: (r_facts, rb),
            }));
        }
        // (else from the start again, read as they go)
        let (again_l, _) = open(left)?;
        let (again_r, _) = open(right)?;
        (l, r) = (again_l, again_r);
    }
    let first = match first_difference(&mut l, &mut r, cancel) {
        Ok(Some(first)) => first,
        Ok(None) => return Ok(None),
        Err((FileSide::Left, e)) => return Err(reason(left, &e)),
        Err((FileSide::Right, e)) => return Err(reason(right, &e)),
    };
    Ok(Some(FilesRead::TooBig {
        left: l_facts,
        right: r_facts,
        first_difference: first,
    }))
}

fn open(path: &Path) -> Result<(File, FileFacts), String> {
    // (before opening it: Windows refuses to open a folder as a file, with « Accès refusé »)
    if std::fs::metadata(path).is_ok_and(|m| m.is_dir()) {
        return Err(reason(path, &io::Error::from(io::ErrorKind::IsADirectory)));
    }
    let file = File::open(path).map_err(|e| reason(path, &e))?;
    let meta = file.metadata().map_err(|e| reason(path, &e))?;
    Ok((file, facts(&meta)))
}

fn facts(meta: &Metadata) -> FileFacts {
    let modified_ms = (meta.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    FileFacts {
        size: meta.len(),
        modified_ms,
        // (on Windows, the « lecture seule » attribute)
        read_only: meta.permissions().readonly(),
    }
}

/// The whole file, or `None` when it is over [`MAX_TEXT`].
fn whole(file: &mut File) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    file.take(MAX_TEXT + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= MAX_TEXT).then_some(bytes))
}

/// The first byte where `left` and `right` differ (`Some(None)`: the same), reading both a piece
/// at a time; `None`: stopped by `cancel`. An error says which of the two failed.
fn first_difference(
    left: &mut impl Read,
    right: &mut impl Read,
    cancel: &AtomicBool,
) -> Result<Option<Option<u64>>, (FileSide, io::Error)> {
    let mut l = BufReader::with_capacity(PIECE, left);
    let mut r = BufReader::with_capacity(PIECE, right);
    let mut at = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let a = l.fill_buf().map_err(|e| (FileSide::Left, e))?;
        let b = r.fill_buf().map_err(|e| (FileSide::Right, e))?;
        if a.is_empty() || b.is_empty() {
            let same = a.is_empty() && b.is_empty();
            return Ok(Some((!same).then_some(at)));
        }
        let n = a.len().min(b.len());
        if let Some(i) = a[..n].iter().zip(&b[..n]).position(|(x, y)| x != y) {
            return Ok(Some(Some(at + i as u64)));
        }
        l.consume(n);
        r.consume(n);
        at += n as u64;
    }
}

/// Why `path` could not be read, as « Les erreurs de Windows » says it: with its name, never a
/// code alone.
pub(crate) fn reason(path: &Path, e: &io::Error) -> String {
    // (a Windows path as the panes write it, else one of this system)
    let name = (hold_core::path::file_name(path).map(str::to_string))
        .or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION
    if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) {
        return format!("« {name} » est ouvert dans un autre programme.");
    }
    match e.kind() {
        io::ErrorKind::PermissionDenied => format!("Windows refuse l'accès à « {name} »."),
        io::ErrorKind::NotFound => format!("« {name} » est introuvable."),
        io::ErrorKind::IsADirectory => format!("« {name} » est un dossier."),
        _ => format!("« {name} » : {}", words::os_text(&e.to_string())),
    }
}

#[cfg(test)]
#[path = "compare_files_tests.rs"]
mod tests;
