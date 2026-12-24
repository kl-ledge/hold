//! What the state knows of the name index `hold-engine` keeps: the state of each indexed
//! root, and which drives are indexed or not (spec lot 5, « L'index »).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::drive::{Drive, DriveKind};

/// What the index knows of a drive Windows has, for Paramètres › Recherche et index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveIndex {
    /// `D`.
    pub letter: char,
    /// Its file system (`NTFS`, `exFAT`…); empty when it did not say.
    pub fs: String,
    /// Indexed without being asked for: an internal fixed NTFS or ReFS disk that is not a
    /// hard drive.
    pub by_default: bool,
    /// A USB stick, a disk in a USB enclosure, a card.
    pub removable: bool,
    /// What it is on, for « SSD NTFS », « Clé USB · exFAT »; `None` when Windows did not say.
    pub media: Option<Media>,
    /// The names its index holds; `None` while it has none.
    pub names: Option<u64>,
}

/// What a drive is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Media {
    /// An internal disk without seek penalty.
    Ssd,
    /// An internal spinning disk.
    Hdd,
    /// On USB: a stick, or a disk in an enclosure. A card in a reader is told as this too:
    /// Windows calls both removable, and Hold does not tell them apart yet.
    Usb,
    /// A memory card. Not given yet (see [`Media::Usb`]).
    Card,
}

/// Where the index of one root (a drive, `D:\`) stands: a row of the spec's table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RootState {
    /// The first walk is under way; what was walked already answers. `percent` once the
    /// share walked is known.
    Building {
        /// The share walked, 0 to 100.
        percent: Option<u8>,
    },
    /// Up to date: everything answers.
    Ready,
    /// To walk again (journal lost, recreated, incomplete, or over 200 000 folders
    /// changed), when the PC is idle; the old index answers meanwhile.
    Redo,
    /// The walk took over 5 minutes and was given up; what was walked answers, the walk
    /// starts again 10 minutes later.
    GivenUp,
    /// The root does not list, or its journal is refused.
    Failed {
        /// An index kept from before still answers (« ancien »).
        old: bool,
    },
}

/// The drive letter of a root (`D:\` gives `D`), upper case; `None` for a path without one.
pub fn root_letter(root: &Path) -> Option<char> {
    let text = root.to_string_lossy();
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), Some(':')) if c.is_ascii_alphabetic() => Some(c.to_ascii_uppercase()),
        _ => None,
    }
}

/// Whether a drive is indexed, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Indexing {
    /// Its letter, upper case.
    pub letter: char,
    /// What kind of drive it is (« clé USB » for [`DriveKind::Removable`]).
    pub kind: DriveKind,
    /// Its root's state; `None`: not indexed.
    pub state: Option<RootState>,
}

/// The drives with a letter (WSL's row has none) and whether each is indexed, in the order
/// of `drives`; a drive without media and a CD or DVD drive are left out.
pub fn indexing(drives: &[Drive], roots: &[(PathBuf, RootState)]) -> Vec<Indexing> {
    drives
        .iter()
        .filter(|d| !matches!(d.kind, DriveKind::Wsl | DriveKind::Optical))
        .filter(|d| !d.no_media && d.letter.is_ascii_alphabetic())
        .map(|d| {
            let letter = d.letter.to_ascii_uppercase();
            Indexing {
                letter,
                kind: d.kind,
                state: roots
                    .iter()
                    .find(|(r, _)| root_letter(r) == Some(letter))
                    .map(|&(_, s)| s),
            }
        })
        .collect()
}
