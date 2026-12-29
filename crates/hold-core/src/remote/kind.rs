//! The four kinds of remote source, those Hold offers, and what each allows (spec, « Ce qui
//! change selon le type »), with the texts of its refusals, word for word.

use serde::{Deserialize, Serialize};

/// A kind of remote source. SSH is only SFTP's transport, not a kind of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteKind {
    /// A Windows share, by Windows (UNC paths).
    Smb,
    /// Files over SSH.
    Sftp,
    /// FTP or FTPS.
    Ftp,
    /// Amazon S3 or a compatible service.
    S3,
}

/// The kinds Hold offers: a card in the choice of the kind, an address recognised, a line in
/// the drives' window. Each view PR adds its kind (plan, « Inerte sur main »): SMB with
/// Paramètres › Connexions, the first PR where a connection can be created; SFTP with its form,
/// its pane and its copies; FTP with its form (PR 13); S3 with its view (PR 11), once its source
/// is there (PR 10).
pub const OFFERED_KINDS: &[RemoteKind] = &[
    RemoteKind::Smb,
    RemoteKind::Sftp,
    RemoteKind::Ftp,
    RemoteKind::S3,
];

/// Whether `kind` is offered by `offered` (Hold's is [`OFFERED_KINDS`]; tests give theirs).
pub fn is_offered(offered: &[RemoteKind], kind: RemoteKind) -> bool {
    offered.contains(&kind)
}

/// How the date of a file is kept when it is copied there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatesKept {
    /// Always.
    Yes,
    /// If the server allows it (`MFMT`).
    IfServerAllows,
    /// In the object's `mtime` metadata (decision 12).
    InMetadata,
}

/// What a kind allows, as the table « Ce qui change selon le type » says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allows {
    /// F7 makes a real folder (S3: an empty `nom/` object, which [`Allows::folder_object`] says).
    pub folder_object: bool,
    /// Shift F6 renames a folder.
    pub rename_folder: bool,
    /// Shift F6 renames a file by a copy then a deletion on the server (S3).
    pub rename_by_copy: bool,
    /// Shift F5 duplicates on the server.
    pub duplicate: bool,
    /// F8 can send to the recycle bin: never, a remote deletion is final (« définitivement »).
    pub trash: bool,
    /// Ctrl Z undoes as lot 3 does (SMB); else a rename, a creation or an upload only.
    pub undo_like_disk: bool,
    /// Ctrl C, Ctrl X to other programs.
    pub clipboard_out: bool,
    /// The right click shows Explorer's menu; else Hold's items only.
    pub explorer_menu: bool,
    /// How dates are kept by a copy.
    pub dates: DatesKept,
}

impl RemoteKind {
    /// All four, in the order of the choice of the kind (« Partage SMB », « S3 », « SFTP »,
    /// « FTP »).
    pub const ALL: [RemoteKind; 4] = [Self::Smb, Self::S3, Self::Sftp, Self::Ftp];

    /// Whether a connection of this kind goes through the bastion it names: SMB's is made by
    /// Windows, and FTP's not yet.
    pub fn goes_by_bastion(self) -> bool {
        matches!(self, Self::Sftp | Self::S3)
    }

    /// What it allows.
    pub fn allows(self) -> Allows {
        let remote = Allows {
            folder_object: false,
            rename_folder: true,
            rename_by_copy: false,
            duplicate: false,
            trash: false,
            undo_like_disk: false,
            clipboard_out: false,
            explorer_menu: false,
            dates: DatesKept::Yes,
        };
        match self {
            Self::Smb => Allows {
                duplicate: true,
                undo_like_disk: true,
                clipboard_out: true,
                explorer_menu: true,
                ..remote
            },
            Self::Sftp => remote,
            Self::Ftp => Allows {
                dates: DatesKept::IfServerAllows,
                ..remote
            },
            Self::S3 => Allows {
                folder_object: true,
                rename_folder: false,
                rename_by_copy: true,
                duplicate: true,
                dates: DatesKept::InMetadata,
                ..remote
            },
        }
    }

    /// Its scheme in an address (`sftp://`); SMB has none, it keeps UNC paths. FTP reads
    /// `ftps://` too ([`RemoteKind::from_scheme`]).
    pub fn scheme(self) -> Option<&'static str> {
        match self {
            Self::Smb => None,
            Self::Sftp => Some("sftp"),
            Self::Ftp => Some("ftp"),
            Self::S3 => Some("s3"),
        }
    }

    /// The kind a scheme names, and whether it asked for TLS (`ftps`). Lower case only, as
    /// Hold writes them.
    pub fn from_scheme(scheme: &str) -> Option<(Self, bool)> {
        Some(match scheme {
            "sftp" => (Self::Sftp, false),
            "ftp" => (Self::Ftp, false),
            "ftps" => (Self::Ftp, true),
            "s3" => (Self::S3, false),
            _ => return None,
        })
    }

    /// Its name in the lists (« SFTP »).
    pub fn label(self) -> &'static str {
        match self {
            Self::Smb => "SMB",
            Self::Sftp => "SFTP",
            Self::Ftp => "FTP",
            Self::S3 => "S3",
        }
    }
}

/// The refusals of the alert line, word for word from the spec. `name` is the connection's.
pub mod refusal {
    /// The root of an S3 account that may not list its buckets, and has none in its
    /// connection (spec, « S3 : buckets… »; hold-s3's `BUCKETS_REFUSED`).
    pub const BUCKETS_REFUSED: &str =
        "Ce compte ne peut pas lister les buckets : indiquez le bucket dans la connexion.";

    /// Shift F6 on an S3 folder.
    pub const S3_FOLDER_RENAME: &str =
        "Un dossier S3 ne se renomme pas : copiez-le sous le nouveau nom, puis supprimez l'ancien.";

    /// An archived S3 object (Glacier) opened or copied.
    pub const S3_ARCHIVED: &str =
        "Ce fichier est archivé : il faut le restaurer dans la console S3 avant de le lire.";

    /// Shift F5 where the server cannot duplicate (SFTP, FTP).
    pub fn duplicate(name: &str) -> String {
        format!(
            "{name} ne sait pas dupliquer un fichier : copiez-le vers l'autre volet, puis renvoyez-le."
        )
    }

    /// Ctrl C, Ctrl X to other programs from SFTP, FTP or S3.
    pub fn clipboard_out(name: &str) -> String {
        format!("Pour sortir ces fichiers de {name}, copiez-les vers l'autre volet.")
    }

    /// Another word than `cd` on the command line of a remote pane.
    pub fn command_line(name: &str) -> String {
        format!("Sur {name}, la ligne de commande ne comprend que cd.")
    }

    /// An address to another bucket than the one a connection is limited to.
    pub fn other_bucket(name: &str, bucket: &str) -> String {
        format!("{name} est limitée au bucket {bucket}.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smb_sftp_ftp_and_s3_are_offered() {
        assert_eq!(
            OFFERED_KINDS,
            &[
                RemoteKind::Smb,
                RemoteKind::Sftp,
                RemoteKind::Ftp,
                RemoteKind::S3
            ]
        );
        for kind in RemoteKind::ALL {
            assert_eq!(
                is_offered(OFFERED_KINDS, kind),
                matches!(
                    kind,
                    RemoteKind::Smb | RemoteKind::Sftp | RemoteKind::Ftp | RemoteKind::S3
                ),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn the_table_of_what_each_kind_allows() {
        let (smb, sftp, ftp, s3) = (
            RemoteKind::Smb.allows(),
            RemoteKind::Sftp.allows(),
            RemoteKind::Ftp.allows(),
            RemoteKind::S3.allows(),
        );
        // Dupliquer (Maj F5): SMB oui, SFTP refusé, FTP refusé, S3 oui
        assert_eq!(
            [smb.duplicate, sftp.duplicate, ftp.duplicate, s3.duplicate],
            [true, false, false, true]
        );
        // Renommer un dossier: refusé sur S3 seulement; un fichier S3 par copie
        assert_eq!(
            [smb.rename_folder, sftp.rename_folder, ftp.rename_folder],
            [true; 3]
        );
        assert!(!s3.rename_folder && s3.rename_by_copy);
        // F8: définitivement partout
        assert!(!smb.trash && !sftp.trash && !ftp.trash && !s3.trash);
        // Ctrl C, Ctrl X vers d'autres programmes; clic droit de l'Explorateur: SMB seul
        assert_eq!(
            [
                smb.clipboard_out,
                sftp.clipboard_out,
                ftp.clipboard_out,
                s3.clipboard_out
            ],
            [true, false, false, false]
        );
        assert_eq!(
            [
                smb.explorer_menu,
                sftp.explorer_menu,
                ftp.explorer_menu,
                s3.explorer_menu
            ],
            [true, false, false, false]
        );
        assert!(smb.undo_like_disk && !sftp.undo_like_disk);
        assert_eq!(ftp.dates, DatesKept::IfServerAllows);
        assert_eq!(s3.dates, DatesKept::InMetadata);
        assert!(s3.folder_object);
    }

    #[test]
    fn refusals_say_the_spec_word_for_word() {
        assert_eq!(
            refusal::duplicate("vps-prod"),
            "vps-prod ne sait pas dupliquer un fichier : copiez-le vers l'autre volet, puis renvoyez-le."
        );
        assert_eq!(
            refusal::clipboard_out("vps-prod"),
            "Pour sortir ces fichiers de vps-prod, copiez-les vers l'autre volet."
        );
        assert_eq!(
            refusal::command_line("vps-prod"),
            "Sur vps-prod, la ligne de commande ne comprend que cd."
        );
        assert_eq!(
            refusal::other_bucket("aws-perso", "photos-famille"),
            "aws-perso est limitée au bucket photos-famille."
        );
    }

    #[test]
    fn schemes_read_back() {
        for kind in [RemoteKind::Sftp, RemoteKind::Ftp, RemoteKind::S3] {
            assert_eq!(
                RemoteKind::from_scheme(kind.scheme().unwrap()),
                Some((kind, false))
            );
        }
        assert_eq!(
            RemoteKind::from_scheme("ftps"),
            Some((RemoteKind::Ftp, true))
        );
        assert_eq!(RemoteKind::from_scheme("SFTP"), None);
        assert_eq!(RemoteKind::Smb.scheme(), None);
    }
}
