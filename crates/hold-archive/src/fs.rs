// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! `std::fs`, with every path given to Windows in the `\\?\` form: a path over 260 characters
//! works, and a name ending in a dot or a space is the file of that name, not its neighbour.
//! The other modules use this one in the place of `std::fs`. Paths that come back
//! ([`read_dir`]) keep the form they were given in.

use std::ffi::OsString;
use std::fs::{File, Metadata};
use std::io;
use std::path::{Path, PathBuf};

/// `p` as Windows is to be given it, also for the crates that open files themselves. A relative
/// path or one with `..` stays as it is: the `\\?\` form knows neither.
#[cfg(windows)]
pub(crate) fn system(p: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let ordinary = matches!(p.components().next(), Some(Component::Prefix(x))
        if matches!(x.kind(), Prefix::Disk(_) | Prefix::UNC(..)));
    if !ordinary || !p.is_absolute() || p.components().any(|c| c == Component::ParentDir) {
        return p.to_path_buf();
    }
    // (put together again: without `.` parts and with `\` only)
    hold_win::wide::verbatim(&p.components().collect::<PathBuf>())
}

#[cfg(not(windows))]
pub(crate) fn system(p: &Path) -> PathBuf {
    p.to_path_buf()
}

pub(crate) fn open(p: impl AsRef<Path>) -> io::Result<File> {
    File::open(system(p.as_ref()))
}

/// A file that was not there: an open that finds anything at the name, a link too, fails.
pub(crate) fn create_new(p: impl AsRef<Path>) -> io::Result<File> {
    File::options()
        .write(true)
        .create_new(true)
        .open(system(p.as_ref()))
}

/// An existing file, to write in it.
pub(crate) fn open_to_write(p: impl AsRef<Path>) -> io::Result<File> {
    File::options().write(true).open(system(p.as_ref()))
}

#[cfg(test)]
pub(crate) fn read(p: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    std::fs::read(system(p.as_ref()))
}

pub(crate) fn metadata(p: impl AsRef<Path>) -> io::Result<Metadata> {
    std::fs::metadata(system(p.as_ref()))
}

pub(crate) fn symlink_metadata(p: impl AsRef<Path>) -> io::Result<Metadata> {
    std::fs::symlink_metadata(system(p.as_ref()))
}

pub(crate) fn is_file(p: impl AsRef<Path>) -> bool {
    metadata(p).is_ok_and(|m| m.is_file())
}

pub(crate) fn canonicalize(p: impl AsRef<Path>) -> io::Result<PathBuf> {
    std::fs::canonicalize(system(p.as_ref()))
}

pub(crate) fn create_dir(p: impl AsRef<Path>) -> io::Result<()> {
    std::fs::create_dir(system(p.as_ref()))
}

#[cfg(test)]
pub(crate) fn create_dir_all(p: impl AsRef<Path>) -> io::Result<()> {
    std::fs::create_dir_all(system(p.as_ref()))
}

pub(crate) fn remove_file(p: impl AsRef<Path>) -> io::Result<()> {
    std::fs::remove_file(system(p.as_ref()))
}

/// Removes a folder that is empty. An antivirus keeps a file of its own (`F0.tmp`) for a few
/// milliseconds in a folder where one was just removed: so one that is not empty is looked at again.
pub(crate) fn remove_dir(p: impl AsRef<Path>) -> io::Result<()> {
    let p = system(p.as_ref());
    let mut tries = 0;
    loop {
        match std::fs::remove_dir(&p) {
            Err(e)
                if e.kind() == io::ErrorKind::DirectoryNotEmpty && cfg!(windows) && tries < 5 =>
            {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            r => return r,
        }
    }
}

#[cfg(test)]
pub(crate) fn remove_dir_all(p: impl AsRef<Path>) -> io::Result<()> {
    std::fs::remove_dir_all(system(p.as_ref()))
}

/// Renames, failing with `AlreadyExists` where that would replace a file.
#[cfg(windows)]
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (system(from), system(to));
    let mut tries = 0;
    loop {
        match hold_win::ops::fileops::rename_no_replace(&from, &to) {
            // a file another program has open without letting it move (ERROR_SHARING_VIOLATION): again a moment later
            Err(e) if e.raw_os_error() == Some(32) && tries < 10 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            r => return r,
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?)
}

/// Puts the file `from` in the place of `to`, which it replaces, in one rename (the two are in the
/// same folder): `to` is the old one or the new one, never half of either.
#[cfg(windows)]
pub(crate) fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (system(from), system(to));
    let mut tries = 0;
    loop {
        match std::fs::rename(&from, &to) {
            // a file another program has open without letting it move (ERROR_SHARING_VIOLATION): again a moment later
            Err(e) if e.raw_os_error() == Some(32) && tries < 10 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            r => return r,
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn replace(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::rename(from, to)
}

/// One item of a folder.
pub(crate) struct Item {
    pub name: OsString,
}

pub(crate) fn read_dir(p: impl AsRef<Path>) -> io::Result<impl Iterator<Item = io::Result<Item>>> {
    Ok(std::fs::read_dir(system(p.as_ref()))?.map(|e| {
        let e = e?;
        Ok(Item {
            name: e.file_name(),
        })
    }))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn only_a_path_the_literal_form_can_hold_gets_it() {
        for (path, want) in [
            (r"C:\a\b.", r"\\?\C:\a\b."),
            (r"C:/a/./b", r"\\?\C:\a\b"),
            (r"\\nas\partage\x", r"\\?\UNC\nas\partage\x"),
            (r"\\?\C:\a", r"\\?\C:\a"),
            (r"C:\a\..\b", r"C:\a\..\b"),
            (r"a\b", r"a\b"),
            (r"C:a", r"C:a"),
        ] {
            assert_eq!(system(Path::new(path)).as_os_str(), want, "{path}");
        }
    }
}
