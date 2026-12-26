// Copyright (c) 2026 kl-ledge. MIT License: see LICENSE.

//! `std::fs` for paths that may name another item: Windows drops the dots and spaces a name ends
//! with, and `photos.` given as a plain path opens `photos`. Such a path is opened as it is written
//! ([`verbatim`]); any other goes to `std::fs` unchanged. The paths given back are plain.

use crate::wide::{may_name_another, verbatim};
use std::borrow::Cow;
use std::ffi::OsString;
use std::fs::{FileType, Metadata, Permissions};
use std::io::Result;
use std::path::{Path, PathBuf};

/// `p` as what opens the item it names, and no other.
pub fn exact(p: &Path) -> Cow<'_, Path> {
    match may_name_another(p) {
        true => verbatim(p).into(),
        false => p.into(),
    }
}

/// [`std::fs::symlink_metadata`] of the item `p` names.
///
/// # Errors
///
/// Windows' refusal.
pub fn symlink_metadata(p: impl AsRef<Path>) -> Result<Metadata> {
    std::fs::symlink_metadata(exact(p.as_ref()))
}

/// [`std::fs::metadata`] of the item `p` names.
///
/// # Errors
///
/// Windows' refusal.
pub fn metadata(p: impl AsRef<Path>) -> Result<Metadata> {
    std::fs::metadata(exact(p.as_ref()))
}

/// Whether `p` is a folder, or a link to one.
pub fn is_dir(p: &Path) -> bool {
    metadata(p).is_ok_and(|m| m.is_dir())
}

/// [`std::fs::create_dir`] of the item `p` names.
///
/// # Errors
///
/// Windows' refusal.
pub fn create_dir(p: &Path) -> Result<()> {
    std::fs::create_dir(exact(p))
}

/// [`std::fs::create_dir_all`] of the item `p` names.
///
/// # Errors
///
/// Windows' refusal.
pub fn create_dir_all(p: &Path) -> Result<()> {
    std::fs::create_dir_all(exact(p))
}

/// [`std::fs::remove_file`] of the item `p` names.
///
/// # Errors
///
/// Windows' refusal.
pub fn remove_file(p: &Path) -> Result<()> {
    std::fs::remove_file(exact(p))
}

/// [`std::fs::remove_dir`] of the item `p` names.
///
/// # Errors
///
/// Windows' refusal.
pub fn remove_dir(p: &Path) -> Result<()> {
    std::fs::remove_dir(exact(p))
}

/// [`std::fs::set_permissions`] of the item `p` names.
///
/// # Errors
///
/// Windows' refusal.
pub fn set_permissions(p: &Path, perm: Permissions) -> Result<()> {
    std::fs::set_permissions(exact(p), perm)
}

/// [`std::fs::canonicalize`] of the item `p` names.
///
/// # Errors
///
/// Windows' refusal.
pub fn canonicalize(p: &Path) -> Result<PathBuf> {
    std::fs::canonicalize(exact(p))
}

/// An item of a folder read by [`read_dir`].
pub struct Entry {
    entry: std::fs::DirEntry,
    path: PathBuf,
}

impl Entry {
    /// Its path, under the folder's as given.
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }

    /// Its name.
    pub fn file_name(&self) -> OsString {
        self.entry.file_name()
    }

    /// What the listing says of it: nothing is opened.
    ///
    /// # Errors
    ///
    /// Windows' refusal.
    pub fn metadata(&self) -> Result<Metadata> {
        self.entry.metadata()
    }

    /// Its kind, as the listing says it.
    ///
    /// # Errors
    ///
    /// Windows' refusal.
    pub fn file_type(&self) -> Result<FileType> {
        self.entry.file_type()
    }
}

/// The items of the folder `p`, each with its path under `p` as given.
///
/// # Errors
///
/// Windows' refusal.
pub fn read_dir(p: &Path) -> Result<impl Iterator<Item = Result<Entry>>> {
    let dir = p.to_path_buf();
    Ok(std::fs::read_dir(exact(p))?.map(move |e| {
        e.map(|entry| Entry {
            path: dir.join(entry.file_name()),
            entry,
        })
    }))
}
