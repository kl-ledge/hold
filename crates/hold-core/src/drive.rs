//! A drive letter as the sidebar shows it, and Windows' own folders. Plain data: `hold-win`
//! reads them from Windows.

use std::path::PathBuf;

use crate::settings::FolderId;

/// One of Windows' folders (Bureau, Documents…), where Windows says it is: moved by OneDrive
/// or a policy included. Read, never created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownFolder {
    /// Which.
    pub id: FolderId,
    /// Where it is.
    pub path: PathBuf,
}

/// What kind of drive a letter is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveKind {
    /// A fixed disk.
    Fixed,
    /// A USB stick, a memory card.
    Removable,
    /// A mapped network share.
    Network,
    /// A CD, DVD or Blu-ray drive.
    Optical,
    /// A RAM disk.
    RamDisk,
    /// The Linux distributions of WSL, `\\wsl.localhost`: no letter.
    Wsl,
    /// Windows did not say.
    Unknown,
}

/// One drive letter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drive {
    /// `C:\`.
    pub root: PathBuf,
    /// `C`; a space for WSL, which has none.
    pub letter: char,
    /// The volume's name (`Système`), or for a mapped share Explorer's name for it
    /// (`partage (\\nas)`); empty when it has none or did not answer in time.
    pub label: String,
    /// What kind of drive.
    pub kind: DriveKind,
    /// Total bytes, 0 when unknown.
    pub total: u64,
    /// Free bytes, 0 when unknown.
    pub free: u64,
    /// A removable drive with nothing in it (an empty slot of a card reader).
    pub no_media: bool,
    /// The share a network letter is connected to (`\\nas\photos`), as Windows says it;
    /// `None` for another drive, or when Windows did not say. An SMB connection whose letter is
    /// this drive shows in LECTEURS only (spec l. 82, design-ux, PR 6).
    pub share: Option<String>,
}

impl Drive {
    /// The row of the Linux distributions, after the letters.
    pub fn wsl() -> Self {
        Self {
            root: PathBuf::from(r"\\wsl.localhost"),
            letter: ' ',
            label: String::new(),
            kind: DriveKind::Wsl,
            total: 0,
            free: 0,
            no_media: false,
            share: None,
        }
    }

    /// The drive's name in the sidebar, as Explorer writes it: its label, then its letter in
    /// brackets (`Système (C:)`). Without a label, Explorer's name for its kind: `Disque local
    /// (D:)` for a fixed disk, a RAM disk or an unknown one, `Lecteur USB (E:)`, `Lecteur DVD
    /// (E:)`. A mapped share's label is its share name, which `hold-win` reads
    /// (`partage (\\nas) (Z:)`); when it did not answer, `Lecteur réseau (Z:)`.
    pub fn name_fr(&self) -> String {
        if self.kind == DriveKind::Wsl {
            return "Linux (WSL)".to_string();
        }
        format!("{} ({}:)", self.label_fr(), self.letter)
    }

    /// [`name_fr`](Self::name_fr) without the letter: `Système`, `Disque local`, `Lecteur USB`.
    pub fn label_fr(&self) -> &str {
        match (self.label.trim(), self.kind) {
            ("", DriveKind::Wsl) => "Linux (WSL)",
            ("", DriveKind::Removable) => "Lecteur USB",
            ("", DriveKind::Optical) => "Lecteur DVD",
            ("", DriveKind::Network) => "Lecteur réseau",
            ("", _) => "Disque local",
            (label, _) => label,
        }
    }

    /// The share of the drive in use, 0.0 to 1.0 (0.0 when the size is unknown).
    pub fn used_fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            1.0 - self.free as f32 / self.total as f32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_are_named_as_the_sidebar_shows_them() {
        let d = |letter, label: &str, kind| Drive {
            root: format!(r"{letter}:\").into(),
            letter,
            label: label.into(),
            kind,
            total: 0,
            free: 0,
            no_media: false,
            share: None,
        };
        assert_eq!(
            d('C', "Système", DriveKind::Fixed).name_fr(),
            "Système (C:)"
        );
        assert_eq!(
            d('D', "Données", DriveKind::Fixed).name_fr(),
            "Données (D:)"
        );
        assert_eq!(d('D', "", DriveKind::Fixed).name_fr(), "Disque local (D:)");
        assert_eq!(
            d('D', "  ", DriveKind::Fixed).name_fr(),
            "Disque local (D:)"
        );
        assert_eq!(
            d('E', "", DriveKind::Removable).name_fr(),
            "Lecteur USB (E:)"
        );
        assert_eq!(d('E', "CLE", DriveKind::Removable).name_fr(), "CLE (E:)");
        assert_eq!(d('F', "", DriveKind::Optical).name_fr(), "Lecteur DVD (F:)");
        assert_eq!(
            d('Z', r"partage (\\nas)", DriveKind::Network).name_fr(),
            r"partage (\\nas) (Z:)"
        );
        assert_eq!(
            d('Z', "", DriveKind::Network).name_fr(),
            "Lecteur réseau (Z:)"
        );
        assert_eq!(
            d('R', "", DriveKind::RamDisk).name_fr(),
            "Disque local (R:)"
        );
        assert_eq!(
            d('X', "", DriveKind::Unknown).name_fr(),
            "Disque local (X:)"
        );
    }

    #[test]
    fn a_drive_s_use_is_a_fraction() {
        let d = Drive {
            root: r"D:\".into(),
            letter: 'D',
            label: String::new(),
            kind: DriveKind::Fixed,
            total: 400,
            free: 100,
            no_media: false,
            share: None,
        };
        assert!((d.used_fraction() - 0.75).abs() < 1e-6);
        assert_eq!(Drive { total: 0, ..d }.used_fraction(), 0.0);
    }
}
