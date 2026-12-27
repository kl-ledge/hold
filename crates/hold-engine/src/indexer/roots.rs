// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/indexer.rs at 00303a5, adapted for Hold.

//! Which drives are indexed: the internal fixed NTFS or ReFS disks that are not hard drives,
//! less those unchecked in Paramètres (`indexSkipped`), plus the letters added by hand
//! (« Indexer E: », or checked in Paramètres: `indexDrives`), whatever they are.

use std::path::{Path, PathBuf};

use hold_core::drive::{Drive, DriveKind};
use hold_core::state::IndexRoots;

/// What the index needs to know of a volume (read by `hold-win` on Windows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeFacts {
    /// The file system's name (`NTFS`, `ReFS`, `exFAT`…).
    pub fs: String,
    /// On a USB stick or a disk in a USB enclosure.
    pub external: bool,
    /// Windows calls it a fixed drive.
    pub fixed: bool,
    /// It has a change journal now.
    pub journaled: bool,
    /// On a spinning disk (`None`: Windows did not say).
    pub spinning: Option<bool>,
}

fn ntfs_or_refs(fs: &str) -> bool {
    fs.eq_ignore_ascii_case("NTFS") || fs.eq_ignore_ascii_case("ReFS")
}

/// Whether a drive is indexed without being asked for: an internal fixed disk with NTFS or
/// ReFS, not a hard drive (walking one is minutes of seeking that can be heard; unknown counts
/// as an SSD). WHY not an external disk (rustyfiles issue 622): Windows calls a USB hard disk
/// fixed, and a followed drive cannot be ejected while a walk or a watcher holds it.
pub fn indexed_by_default(facts: &VolumeFacts) -> bool {
    facts.fixed && !facts.external && ntfs_or_refs(&facts.fs) && facts.spinning != Some(true)
}

/// NTFS or ReFS: a local volume whose walk goes to the end (owner's decision M6a).
pub fn local_fs(facts: &VolumeFacts) -> bool {
    facts.fs.eq_ignore_ascii_case("NTFS") || facts.fs.eq_ignore_ascii_case("ReFS")
}

/// Whether a root is walked again every half hour: a network share, whose change reports
/// cannot be counted on, or a cloud drive (a fixed internal volume that is neither NTFS nor
/// ReFS, as Google Drive for desktop mounts), whose watcher misses what changed on the other
/// side. A volume with a change journal never is.
pub fn rewalked(kind: DriveKind, facts: &VolumeFacts) -> bool {
    !facts.journaled
        && (kind == DriveKind::Network
            || (kind == DriveKind::Fixed
                && facts.fixed
                && !facts.external
                && !facts.fs.is_empty()
                && !ntfs_or_refs(&facts.fs)))
}

/// The roots to index among `drives` (each with its volume's facts, `None` when it did not
/// answer): the defaults ([`indexed_by_default`]) but those of `roots.skipped`, then every
/// letter of `roots.added` that is there now, whatever its kind (one in both is taken); a
/// letter that is not there is left out, and comes back with its drive. WSL's row and a
/// reader without media never are.
pub fn default_roots(drives: &[(Drive, Option<VolumeFacts>)], roots: &IndexRoots) -> Vec<PathBuf> {
    let among = |list: &[char], letter: char| list.iter().any(|e| e.eq_ignore_ascii_case(&letter));
    drives
        .iter()
        .filter(|(d, _)| d.kind != DriveKind::Wsl && d.letter != ' ' && !d.no_media)
        .filter(|(d, facts)| {
            among(&roots.added, d.letter)
                || (d.kind == DriveKind::Fixed
                    && facts.as_ref().is_some_and(indexed_by_default)
                    && !among(&roots.skipped, d.letter))
        })
        .map(|(d, _)| d.root.clone())
        .collect()
}

/// The file the index of `root` is kept in, in `dir`: `d.idx` for `D:\`.
pub fn file_for(dir: &Path, root: &Path) -> PathBuf {
    let tag: String = root
        .to_string_lossy()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    dir.join(format!("{}.idx", tag.trim_matches('_')))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(letter: char, kind: DriveKind) -> Drive {
        Drive {
            root: PathBuf::from(format!("{letter}:\\")),
            letter,
            label: String::new(),
            kind,
            total: 0,
            free: 0,
            no_media: false,
            share: None,
        }
    }

    fn facts(fs: &str, external: bool, spinning: Option<bool>) -> Option<VolumeFacts> {
        Some(VolumeFacts {
            fs: fs.into(),
            external,
            fixed: true,
            journaled: fs != "FAT32" && fs != "exFAT",
            spinning,
        })
    }

    fn roots(drives: &[(Drive, Option<VolumeFacts>)], extra: &[char]) -> Vec<String> {
        let roots = IndexRoots {
            added: extra.to_vec(),
            skipped: Vec::new(),
        };
        default_roots(drives, &roots)
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn default_roots_are_internal_fixed_ntfs_refs_ssd() {
        let drives = [
            (
                drive('C', DriveKind::Fixed),
                facts("NTFS", false, Some(false)),
            ),
            (drive('D', DriveKind::Fixed), facts("ReFS", false, None)),
            // a hard drive, a USB hard disk, exFAT, a cloud drive, a stick, a share, no answer
            (
                drive('E', DriveKind::Fixed),
                facts("NTFS", false, Some(true)),
            ),
            (
                drive('F', DriveKind::Fixed),
                facts("NTFS", true, Some(false)),
            ),
            (drive('G', DriveKind::Fixed), facts("FAT32", false, None)),
            (drive('H', DriveKind::Removable), facts("NTFS", false, None)),
            (drive('N', DriveKind::Network), facts("NTFS", false, None)),
            (drive('X', DriveKind::Fixed), None),
            (Drive::wsl(), None),
        ];
        assert_eq!(roots(&drives, &[]), [r"C:\", r"D:\"]);
    }

    #[test]
    fn extra_letters_are_added_whatever_they_are() {
        let drives = [
            (
                drive('C', DriveKind::Fixed),
                facts("NTFS", false, Some(false)),
            ),
            (drive('E', DriveKind::Removable), facts("exFAT", true, None)),
            (drive('N', DriveKind::Network), None),
        ];
        assert_eq!(roots(&drives, &['e', 'N']), [r"C:\", r"E:\", r"N:\"]);
    }

    #[test]
    fn missing_extra_letter_is_left_out() {
        let mut empty = drive('F', DriveKind::Removable);
        empty.no_media = true;
        let drives = [
            (
                drive('C', DriveKind::Fixed),
                facts("NTFS", false, Some(false)),
            ),
            (empty, None),
        ];
        assert_eq!(roots(&drives, &['E', 'F']), [r"C:\"]);
    }

    #[test]
    fn shares_and_cloud_drives_are_walked_again_disks_are_not() {
        let f = |fs: &str, external: bool, journaled: bool| VolumeFacts {
            fs: fs.into(),
            external,
            fixed: true,
            journaled,
            spinning: None,
        };
        assert!(rewalked(DriveKind::Network, &f("NTFS", false, false)));
        assert!(rewalked(DriveKind::Fixed, &f("FAT32", false, false)));
        assert!(!rewalked(DriveKind::Fixed, &f("NTFS", false, true)));
        assert!(!rewalked(DriveKind::Fixed, &f("exFAT", true, false)));
        assert!(!rewalked(DriveKind::Removable, &f("FAT32", false, false)));
    }

    #[test]
    fn each_root_has_its_own_file() {
        let dir = Path::new("/idx");
        assert_eq!(file_for(dir, Path::new(r"D:\")), Path::new("/idx/d.idx"));
        assert_ne!(
            file_for(dir, Path::new(r"C:\")),
            file_for(dir, Path::new(r"D:\"))
        );
    }

    #[test]
    fn a_default_skipped_is_left_out_unless_added() {
        let c = (
            drive('C', DriveKind::Fixed),
            facts("NTFS", false, Some(false)),
        );
        let e = (drive('E', DriveKind::Removable), facts("exFAT", true, None));
        let drives = [c, e];
        let roots = |added: &[char], skipped: &[char]| -> Vec<String> {
            default_roots(
                &drives,
                &IndexRoots {
                    added: added.to_vec(),
                    skipped: skipped.to_vec(),
                },
            )
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
        };
        assert_eq!(roots(&[], &[]), [r"C:\"]);
        assert!(roots(&[], &['c']).is_empty());
        assert_eq!(roots(&['E'], &['C']), [r"E:\"]);
        assert_eq!(roots(&['C'], &['C']), [r"C:\"], "in both: taken");
    }
}
