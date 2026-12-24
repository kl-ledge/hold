//! The archives' passwords, typed once: in memory only, until Hold closes. One is an archive's by
//! its path, size and date, those of every part of its set: another file under the same name, or
//! the same one written again, asks for its own.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use hold_archive::{ArchiveError, Secret};
use hold_core::archive::ArchiveFault;
use hold_core::listing::ListError;

use crate::archives::{Stamp, list_error, stamp_of};

/// A password, and the archive it opened.
#[derive(Debug)]
struct Kept {
    file: PathBuf,
    stamp: Stamp,
    secret: Secret,
}

/// The passwords known. Its functions block on the disk.
#[derive(Debug, Default)]
pub struct Passwords {
    kept: Mutex<Vec<Kept>>,
}

impl Passwords {
    fn kept(&self) -> MutexGuard<'_, Vec<Kept>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The password of the archive `file`, as it is on the disk now.
    pub fn get(&self, file: &Path) -> Option<Secret> {
        let same = |k: &&Kept| hold_core::path::same(&k.file, file);
        // (most archives have none: the disk is not asked)
        self.kept().iter().find(same)?;
        let stamp = stamp_of(file).ok()?;
        let kept = self.kept();
        let its = kept.iter().find(same).filter(|k| k.stamp == stamp)?;
        Some(its.secret.clone())
    }

    /// The password kept for the archive `file` proved wrong: it is asked for again.
    pub fn forget(&self, file: &Path) {
        self.kept()
            .retain(|k| !hold_core::path::same(&k.file, file));
    }

    /// Forgets them all (« Jamais retenus », once nothing uses an archive).
    pub fn forget_all(&self) {
        self.kept().clear();
    }

    /// Keeps `secret` for the archive `file` as `stamp` says it was, in the place of another.
    pub(crate) fn set(&self, file: &Path, stamp: Stamp, secret: Secret) {
        let mut kept = self.kept();
        kept.retain(|k| !hold_core::path::same(&k.file, file));
        kept.push(Kept {
            file: file.to_path_buf(),
            stamp,
            secret,
        });
    }

    /// Tries `secret` on a member of `file`, whose names are in clear, and keeps it if it is the
    /// right one; `cancelled` is asked meanwhile, and once more before it is kept. A zip has one chance in 256 to
    /// take a wrong one of the old encryption (`ZipCrypto`): it shows when a file is read.
    ///
    /// # Errors
    ///
    /// [`ArchiveFault::PasswordWrong`], [`ListError::Cancelled`], or why the archive cannot be read.
    pub(crate) fn unlock(
        &self,
        file: &Path,
        secret: Secret,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), ListError> {
        // (looked at first: changed meanwhile, it is not the one that was opened)
        let stamp = stamp_of(file)?;
        hold_archive::check_password_until(file, &secret, cancelled).map_err(|e| match e {
            ArchiveError::PasswordNeeded => ListError::Archive(ArchiveFault::PasswordWrong),
            e => list_error(e, file),
        })?;
        self.set(file, stamp, secret);
        Ok(())
    }
}
