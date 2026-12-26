// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/own.rs at 00303a5, adapted for Hold.

//! The French texts of this crate: what a person reads when an archive cannot be read or
//! written, and the names given to what has none. Windows' own messages pass as they are.

use std::io;
use std::path::Path;

use crate::ArchiveError;

/// The folder made for an archive whose name is only an extension.
pub(crate) const UNNAMED_ARCHIVE: &str = "Archive";
/// The file made from a compressed file whose name is only an extension.
pub(crate) const UNNAMED_FILE: &str = "contenu";
/// A password asked for a format that has none.
pub(crate) const NO_PASSWORD_HERE: &str = "ce format n'a pas de mot de passe";
/// Nothing was given to pack.
pub(crate) const NOTHING_TO_PACK: &str = "Rien à compresser.";

/// Only links were given to pack.
pub(crate) const ONLY_LINKS: &str = "Rien à compresser : les liens sont ignorés.";
/// A source whose path no archive holds.
pub(crate) const NAME_TOO_LONG: &str = "Son chemin est trop long pour une archive.";

/// A file being packed that became shorter than the archive already says.
pub(crate) const FILE_SHRANK: &str = "le fichier a raccourci pendant la compression.";

/// A file that a folder or a link has replaced since it was found.
pub(crate) const NO_LONGER_A_FILE: &str =
    "Remplacé par un dossier ou un lien pendant la compression.";

/// Beside the name of a member whose content is not what was packed.
pub(crate) const DAMAGED_MEMBER: &str = "Ce fichier est abîmé dans l'archive.";

/// A new archive that does not give back the names and the sizes of what was packed.
pub(crate) const NOT_AS_PACKED: &str =
    "L'archive n'a pas été gardée : relue, elle ne contient pas ce qui a été compressé.";

/// An archive written again that, read back, does not hold what it was to hold.
pub(crate) const NOT_AS_EDITED: &str = "L'archive n'a pas été modifiée : relue, sa nouvelle version ne contient pas ce qu'elle devait.";

/// An archive cut between two of its files.
pub(crate) const END_MISSING: &str =
    "La fin de cette archive manque : elle avait peut-être d'autres fichiers.";
/// Files put after the mark that ends an archive.
pub(crate) const MORE_AFTER_END: &str =
    "Des fichiers suivent la fin de cette archive : ils n'ont pas été lus.";

/// An archive that is no longer the one whose table was read.
pub(crate) const ARCHIVE_CHANGED: &str = "l'archive a changé depuis sa lecture.";

/// A dictionary that would not leave enough of the free memory.
pub(crate) const NO_MEMORY_FOR_IT: &str = "dictionnaire trop grand pour la mémoire libre";
/// A dictionary bigger than Hold accepts for any archive.
pub(crate) const HUGE_DICTIONARY: &str = "dictionnaire de plus de 1 Go";

/// An archive Hold reads and does not change: RAR, ISO, a single compressed file, a split one.
pub(crate) const READ_ONLY: &str = "Cette archive est en lecture seule.";

/// A name typed for a member that Windows would refuse, or that would leave the archive.
pub(crate) const BAD_NAME: &str = "Ce nom n'est pas valide.";

/// A name typed for a member that another member of the same folder has.
pub(crate) const NAME_TAKEN: &str = "Un élément porte déjà ce nom.";

/// A member to change that the archive no longer has.
pub(crate) const NOT_IN_ARCHIVE: &str = "Cet élément n'est plus dans l'archive.";

/// Nothing given to add to an archive.
pub(crate) const NOTHING_TO_ADD: &str = "Rien à ajouter.";

/// A member to delete that a hard link kept in a tar leads to: what the link holds is stored under
/// that member only.
pub(crate) fn hard_link_to(link: &str, target: &str) -> String {
    format!(
        "« {link} » est un lien dur vers « {target} », qui garde son contenu : supprimez-les ensemble."
    )
}

/// A folder of the destination that became a link while files were put in it.
pub(crate) const FOLDER_MOVED: &str =
    "Le dossier de ce fichier a été déplacé ou remplacé pendant l'extraction.";

/// A new file that could not take the name of the one it replaces, already moved away: `text` is
/// the system's message.
pub(crate) fn kept_as(text: &str, name: &str) -> String {
    format!("{text} Le nouveau fichier est gardé sous le nom « {name} ».")
}

/// What a person reads for `e`.
pub fn text(e: &ArchiveError) -> String {
    let with = |text: &str, detail: &Option<String>| match detail {
        Some(detail) => format!("{text} : {detail}."),
        None => format!("{text}."),
    };
    match e {
        ArchiveError::PasswordNeeded => "Protégé par un mot de passe.".into(),
        ArchiveError::PasswordWrong => "Mot de passe incorrect.".into(),
        ArchiveError::Damaged(d) => with("Cette archive est abîmée ou incomplète", d),
        ArchiveError::Unsupported(d) => with("Cette archive n'est pas prise en charge", d),
        ArchiveError::DangerousName => {
            "Cette archive contient un nom dangereux : rien n'a été extrait.".into()
        }
        ArchiveError::TooBig => {
            "Le contenu dépasse la taille prévue : l'opération est arrêtée.".into()
        }
        ArchiveError::Cancelled => "Annulé.".into(),
        ArchiveError::NothingPacked(_) => NOTHING_TO_PACK.into(),
        ArchiveError::Io(text) => text.clone(),
    }
}

/// The system's message without the ` (os error 5)` Rust adds, and without its line end.
pub(crate) fn os_text(e: &io::Error) -> String {
    let text = e.to_string();
    let text = text.trim();
    let text = match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => &text[..at],
        _ => text,
    };
    text.trim().to_string()
}

/// The system's message after the path it is about.
pub(crate) fn at_path(path: &Path, text: &str) -> String {
    format!("{} : {text}", path.display())
}

/// A source that has no name of its own (a drive's root).
pub(crate) fn cannot_pack(path: &Path) -> String {
    format!("« {} » ne peut pas être compressé.", path.display())
}

/// A feature rarchive names in English, in French; `None` for one this list does not know.
pub(crate) fn feature(what: &str) -> Option<&'static str> {
    Some(match what {
        "old RAR encryption" => "ancien chiffrement de RAR 1.5 et 2.0",
        "dictionary larger than 4 GB" => "dictionnaire de plus de 4 Go (RAR 7)",
        "RAR compression method" | "unknown RAR 5 compression version" => {
            "méthode de compression RAR inconnue"
        }
        "RAR unpack version" => "version de compression RAR inconnue",
        "custom RAR filter program" => "filtre RAR particulier",
        "distance beyond 32 GB" => "dictionnaire RAR de plus de 32 Go",
        "ZIP volume set" => "zip en plusieurs morceaux",
        "ZIP compression or encryption method" | "ZIP compression method" => {
            "méthode de compression ou de chiffrement zip"
        }
        "ZIP AES strength" => "force du chiffrement AES du zip",
        "encryption version" | "encryption method" => "méthode de chiffrement",
        "members of unknown size" => "fichiers sans taille enregistrée",
        "unknown header type" => "type d'en-tête inconnu",
        w if w.starts_with("7z") => "méthode de compression ou en-tête 7z",
        _ => return None,
    })
}

/// RAR 1.3 and 1.4, which rarchive does not read.
pub(crate) const OLD_RAR: &str = "format RAR 1.3 ou 1.4";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_error_has_its_french_text() {
        for (e, want) in [
            (ArchiveError::PasswordWrong, "Mot de passe incorrect."),
            (
                ArchiveError::Damaged(None),
                "Cette archive est abîmée ou incomplète.",
            ),
            (
                ArchiveError::Damaged(Some("a/b.txt".into())),
                "Cette archive est abîmée ou incomplète : a/b.txt.",
            ),
            (
                ArchiveError::Unsupported(Some(OLD_RAR.into())),
                "Cette archive n'est pas prise en charge : format RAR 1.3 ou 1.4.",
            ),
            (
                ArchiveError::DangerousName,
                "Cette archive contient un nom dangereux : rien n'a été extrait.",
            ),
            (ArchiveError::Io("Accès refusé.".into()), "Accès refusé."),
        ] {
            assert_eq!(e.to_string(), want);
        }
    }

    #[test]
    fn a_feature_without_a_french_name_is_not_shown_in_english() {
        assert_eq!(feature("7z filter"), feature("7z header"));
        assert!(feature("7z filter").is_some());
        // every feature rarchive 0.1.2 names outside 7z ("missing volume" is a damaged archive)
        for known in [
            "RAR compression method",
            "RAR unpack version",
            "ZIP AES strength",
            "ZIP compression method",
            "ZIP compression or encryption method",
            "ZIP volume set",
            "custom RAR filter program",
            "dictionary larger than 4 GB",
            "distance beyond 32 GB",
            "encryption method",
            "encryption version",
            "members of unknown size",
            "old RAR encryption",
            "unknown RAR 5 compression version",
            "unknown header type",
        ] {
            assert!(feature(known).is_some(), "{known}");
        }
        assert_eq!(feature("something new"), None);
    }
}
