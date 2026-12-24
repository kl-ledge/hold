//! The order of the results: the exact name, then the name that starts with the text, then
//! the rest; on ties, folders first, then the shortest path. Windows' and the programs'
//! folders come after the rest, without being hidden.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::fold::fold;
use super::query::Query;

/// Where a result sorts; smaller first. The fields compare in order.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "camelCase")]
pub struct Rank {
    /// 0: the exact name; 1: the name starts with the text; 2: the rest. Plus 3 in
    /// Windows' and the programs' folders ([`is_system`]).
    pub class: u8,
    /// A file (`false`, a folder, sorts first).
    pub file: bool,
    /// The length of the whole path.
    pub path_len: usize,
}

/// A result of a search: what the index gives back.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hit {
    /// Where it sorts (first field: hits sort by rank, then by path).
    pub rank: Rank,
    /// Its whole path.
    pub path: PathBuf,
    /// A folder.
    pub is_dir: bool,
    /// Its Windows attributes (`FILE_ATTRIBUTE_*`) as the index read them: hidden, system,
    /// read-only, compressed, encrypted (0 when not known).
    pub attrs: u32,
}

/// The rank of the entry `name` (a folder when `is_dir`) whose whole path is `path_len`
/// long, `system` when it is in Windows' or the programs' folders.
pub fn rank(query: &Query, name: &str, is_dir: bool, path_len: usize, system: bool) -> Rank {
    let text = query.name_text();
    let folded = fold(name);
    let class = if !text.is_empty() && folded == text {
        0
    } else if !text.is_empty() && folded.starts_with(&text) {
        1
    } else {
        2
    };
    Rank {
        class: class + if system { 3 } else { 0 },
        file: !is_dir,
        path_len,
    }
}

/// The top-level folders of a drive that hold Windows and the programs.
const SYSTEM: &[&str] = &[
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
];

/// Whether `path` is in, or is, `X:\Windows`, `X:\Program Files`, `X:\Program Files (x86)`
/// or `X:\ProgramData`, on any drive, without case. Read as text, so that it holds on Linux.
pub fn is_system(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let mut parts = text.split(['\\', '/']).filter(|p| !p.is_empty());
    let drive = parts
        .next()
        .is_some_and(|d| d.len() == 2 && d.ends_with(':'));
    drive
        && parts
            .next()
            .is_some_and(|top| SYSTEM.iter().any(|s| top.eq_ignore_ascii_case(s)))
}
