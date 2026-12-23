//! The French texts of « Rechercher partout » (spec lot 5, Partie 1), word for word.

use super::content::ContentError;
use crate::drive::DriveKind;
use crate::format::NBSP;
use crate::messages::count_fr;

/// The list's header, left: `1 284 résultats`; at the bound, `Plus de 10 000 résultats`;
/// while a drive is walked for the first time, `10 résultats pour l'instant` (the mockup).
pub fn results(n: usize, capped: bool, partial: bool) -> String {
    let n = n as u64;
    if capped {
        return format!("Plus de {} résultats", count_fr(n));
    }
    let word = if n <= 1 { "résultat" } else { "résultats" };
    if partial {
        format!("{} {word} pour l'instant", count_fr(n))
    } else {
        format!("{} {word}", count_fr(n))
    }
}

/// The line of a search that found nothing: `Aucun nom ne contient « facture 2025 ».`
pub fn no_name_contains(text: &str) -> String {
    format!("Aucun nom ne contient « {} ».", text.trim())
}

/// The list's foot (PR 2: neither Maj Entrée nor Alt F7 yet).
pub const FOOTER: &[(&str, &str)] = &[("Entrée", "ouvrir"), ("Ctrl Entrée", "dans l'autre volet")];

/// The foot of the past searches.
pub const FOOTER_HISTORY: &[(&str, &str)] =
    &[("Entrée", "reprendre"), ("Suppr", "retirer de la liste")];

/// The gray line of the excluded folders.
pub const EXCLUDED: &str = "AppData, node_modules et .git ne sont pas indexés";

/// `n` and its noun, singular for 0 and 1.
fn counted(n: usize, singular: &str, plural: &str) -> String {
    format!(
        "{} {}",
        count_fr(n as u64),
        if n <= 1 { singular } else { plural }
    )
}

/// Up to date: `Index à jour · 3 lecteurs`.
pub fn ready(roots: usize) -> String {
    format!("Index à jour · {}", counted(roots, "lecteur", "lecteurs"))
}

/// The first walk: `Index en construction : D: 62 %` (`Index en construction : D:` before
/// the share is known).
pub fn building(letter: char, percent: Option<u8>) -> String {
    match percent {
        Some(p) => format!("Index en construction : {letter}: {p}{NBSP}%"),
        None => format!("Index en construction : {letter}:"),
    }
}

/// Drives not indexed: `2 lecteurs indexés · E: et F: non indexés`; `letters` written by the
/// caller (`E: et F:`), `unindexed` of them.
pub fn unindexed(indexed: usize, letters: &str, unindexed: usize) -> String {
    let not = if unindexed <= 1 {
        "non indexé"
    } else {
        "non indexés"
    };
    format!(
        "{} · {letters} {not}",
        counted(indexed, "lecteur indexé", "lecteurs indexés")
    )
}

/// The button adding a drive: `Indexer E: (clé USB)`; the kind is said for a USB stick only.
pub fn add_drive(letter: char, kind: DriveKind) -> String {
    match kind {
        DriveKind::Removable => format!("Indexer {letter}: (clé USB)"),
        _ => format!("Indexer {letter}:"),
    }
}

/// An index to walk again: `Index de D: à reprendre : journal perdu.`
pub fn redo(letter: char) -> String {
    format!("Index de {letter}: à reprendre : journal perdu.")
}

/// A walk given up: `Index de D: incomplet : parcours trop long, repris dans 10 min.`
pub fn given_up(letter: char) -> String {
    format!("Index de {letter}: incomplet : parcours trop long, repris dans 10 min.")
}

/// A failed drive: `D: non indexé : lecture refusée.`
pub fn failed(letter: char) -> String {
    format!("{letter}: non indexé : lecture refusée.")
}

/// The footer's keys as the snapshot carries them.
pub fn footer(keys: &[(&str, &str)]) -> Vec<(String, String)> {
    keys.iter()
        .map(|(k, t)| ((*k).to_string(), (*t).to_string()))
        .collect()
}

/// The list's header when nothing is found.
pub const NO_RESULT: &str = "Aucun résultat";

/// The list's header over the past searches.
pub const RECENT: &str = "Recherches récentes";

/// Alt F7 with a content, a size or a date on « Tous les lecteurs indexés » (Partie 2).
pub const FOLDERS_ONLY: &str =
    "Choisissez où chercher : le contenu, la taille et la date se lisent dossier par dossier.";

/// Alt F7 with « Dans » empty.
pub const NO_PLACE: &str = "Choisissez où chercher.";

/// The line under « Contenu » when its regular expression is refused.
pub fn content_error(error: ContentError) -> &'static str {
    match error {
        ContentError::Invalid => {
            "Expression régulière invalide : vérifiez les parenthèses, crochets et barres obliques inverses."
        }
        ContentError::TooBig => "Expression régulière trop lourde : simplifiez-la.",
    }
}
