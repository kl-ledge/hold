// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! Giving a finished file its name.

use std::io;
use std::path::{Path, PathBuf};

use crate::fs::rename_new;
use crate::names_on_disk::unique_path;

/// Renames `from` to `to`, or to the first free name after it (`a (2).txt`) when that is taken; never over anything.
pub(crate) fn rename_free(from: &Path, to: &Path, keep_ext: bool) -> io::Result<PathBuf> {
    let mut target = unique_path(to, keep_ext);
    loop {
        match rename_new(from, &target) {
            Ok(()) => return Ok(target),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                // (taken since unique_path looked; the same name again would loop for ever)
                let next = unique_path(to, keep_ext);
                if next == target {
                    return Err(e);
                }
                target = next;
            }
            Err(e) => return Err(e),
        }
    }
}
