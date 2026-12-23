//! « Dans les archives »: the names of an archive's members, through `hold-archive`'s table
//! (spec lot 5, Question 7); their content is never searched (it would mean extracting each
//! one). A member found opens as a folder of the archive ([`Found::inside`]).

use std::path::Path;

use hold_archive::Table;
use hold_core::entry::{Entry, EntryKind, attrs};

use super::walk::Shared;
use super::{FindSkip, Found};

/// A member of an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// Its path in the archive, `/` separated.
    pub inner: String,
    /// What it is: its own name, size and date.
    pub entry: Entry,
}

/// The members of the archive `file`, every folder's included; `None` when its first bytes say
/// it is no archive; [`FindSkip::Refused`] when its table cannot be read (damaged, names
/// encrypted), unless `cancelled` (then `None`). Blocks: reads the archive's directory (a
/// compressed tar to its end); `cancelled` is asked between members. Never call it for a file
/// online only: it reads.
pub fn members_of(
    file: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Vec<Member>>, FindSkip> {
    if !hold_archive::sniff(file) {
        return Ok(None);
    }
    let table = match Table::read(file, None, cancelled) {
        Ok(table) => table,
        Err(_) if cancelled() => return Ok(None),
        Err(_) => return Err(FindSkip::Refused),
    };
    let mut members = Vec::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        for e in table.children(&folder).unwrap_or_default() {
            let name = e.path.rsplit('/').next().unwrap_or(&e.path);
            let entry = if e.is_dir {
                folders.push(e.path.clone());
                Entry::new(name, EntryKind::Dir, 0, e.modified_ms, attrs::DIRECTORY)
            } else {
                Entry::new(name, EntryKind::File, e.size, e.modified_ms, 0)
            };
            members.push(Member {
                inner: e.path,
                entry,
            });
        }
    }
    Ok(Some(members))
}

/// The members of `archive` that pass the rule's name, size, date and options, into `batch`.
pub(super) fn search(sh: &Shared, archive: &Path, batch: &mut Vec<Found>) {
    let members = match sh.source().members(archive, &|| sh.stopped()) {
        Ok(Some(m)) => m,
        Ok(None) => return,
        Err(skip) => {
            sh.count_skip(skip);
            return;
        }
    };
    let rule = sh.rule();
    for m in members {
        if !rule.subfolders && m.inner.contains('/') {
            continue;
        }
        if m.entry.is_dir() && !sh.folders_found() {
            continue;
        }
        let path = archive.join(m.inner.replace('/', std::path::MAIN_SEPARATOR_STR));
        if sh.named(&m.entry.name, &path) && sh.sized_and_dated(&m.entry) {
            batch.push(Found {
                path: archive.to_path_buf(),
                entry: m.entry,
                inside: Some(m.inner),
            });
        }
    }
}
