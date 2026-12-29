//! Testing an archive: everything is decoded and compared with its checksums, nothing is written.

use std::path::Path;

use crate::disk::{Aim, Job};
use crate::error::{ArchiveError, Result, guarded};
use crate::format::Kind;
use crate::list::End;
use crate::{Failure, Secret, Table, Watcher, messages, zipend};

/// What [`check`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    /// The files read, damaged or not. Links are not read.
    pub files: u64,
    /// Those whose content is not what was packed. In a tar and a single compressed file the
    /// reading ends at the first one.
    pub damaged: Vec<Failure>,
    /// Whether the archive keeps a checksum of every file. Otherwise (a plain tar, an iso, some zst)
    /// all of it was read, and nothing says that a content is the one that was packed.
    pub verified: bool,
    /// Whether the archive says where it ends. Otherwise (a rar 4, a rar 5 whose names are encrypted)
    /// it could have been cut between two files, and nothing tells.
    pub complete: bool,
    /// What the archive has and Hold does not read: links, names no folder of Windows can hold.
    pub unread: u64,
}

/// Reads all of `file` without writing anything, not even a temporary file. Blocks. `w` is asked
/// and told as by [`extract`](crate::extract), but nothing is replaced or written.
///
/// A plain tar and an iso keep no checksum of their files, and a zst may have none: only a missing
/// part, or data that does not decode, shows.
///
/// # Errors
///
/// A wrong password, and an archive whose table cannot be read; a damaged file is in
/// [`Checked::damaged`].
pub fn check(file: &Path, password: Option<&Secret>, w: &dyn Watcher) -> Result<Checked> {
    guarded(|| {
        // (a cancel's own error is given back, whichever it is)
        let stopped = std::cell::RefCell::new(None);
        let cancelled = || match w.check() {
            Ok(()) => false,
            Err(e) => {
                stopped.replace(Some(e));
                true
            }
        };
        let table = Table::read(file, password, &cancelled)
            .map_err(|e| stopped.borrow_mut().take().unwrap_or(e))?;
        check_table(file, &table, password, w)
    })
}

/// [`check`], by the table read from the same archive: a compressed tar is not decoded once more to
/// know what it holds.
///
/// # Errors
///
/// As [`check`], and an archive that changed since its table was read.
pub fn check_table(
    file: &Path,
    table: &Table,
    password: Option<&Secret>,
    w: &dyn Watcher,
) -> Result<Checked> {
    guarded(|| {
        let job = Job::new(file, table, password, w, Aim::Test);
        match job.run() {
            Ok(done) => {
                let files = done.files + done.failed.len() as u64;
                // (whatever the reader, one that ends early does not pass for the whole)
                if files < table.counts().1 {
                    return Err(ArchiveError::Damaged(None));
                }
                let mut damaged = done.failed;
                if table.format == Kind::Zip {
                    for i in zipend::altered(file, &|| w.check())? {
                        let name = table.path_of(i).unwrap_or(messages::UNNAMED_FILE.into());
                        if !damaged.iter().any(|f| f.name == name) {
                            let message = messages::DAMAGED_MEMBER.into();
                            damaged.push(Failure { name, message });
                        }
                    }
                }
                if let Some(message) = table.cut().filter(|_| damaged.is_empty()) {
                    let name = file.file_name().unwrap_or_default();
                    damaged.push(Failure {
                        name: name.to_string_lossy().into_owned(),
                        message: message.into(),
                    });
                }
                Ok(Checked {
                    files,
                    damaged,
                    verified: table.verified,
                    complete: table.end != End::Unknown,
                    unread: table.hidden.len() as u64,
                })
            }
            Err(ArchiveError::Damaged(Some(name))) => Ok(Checked {
                files: job.finished() + 1,
                damaged: vec![Failure {
                    name,
                    message: messages::DAMAGED_MEMBER.into(),
                }],
                verified: table.verified,
                complete: table.end != End::Unknown,
                unread: table.hidden.len() as u64,
            }),
            Err(e) => Err(e),
        }
    })
}
