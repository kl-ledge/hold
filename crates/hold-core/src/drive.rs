//! A drive letter as the sidebar shows it. Plain data: `hold-win` reads it from Windows.

use std::path::PathBuf;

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
    /// Windows did not say.
    Unknown,
}

/// One drive letter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drive {
    /// `C:\`.
    pub root: PathBuf,
    /// `C`.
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
}

impl Drive {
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
    fn a_drive_s_use_is_a_fraction() {
        let d = Drive {
            root: r"D:\".into(),
            letter: 'D',
            label: String::new(),
            kind: DriveKind::Fixed,
            total: 400,
            free: 100,
            no_media: false,
        };
        assert!((d.used_fraction() - 0.75).abs() < 1e-6);
        assert_eq!(Drive { total: 0, ..d }.used_fraction(), 0.0);
    }
}
