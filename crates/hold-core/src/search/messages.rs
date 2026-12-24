//! The French texts of « Rechercher partout » (spec lot 5, Partie 1), word for word.

use super::advanced::{Advanced, DateRule, Places, SizeRule, Unit};
use super::content::ContentError;
use crate::drive::DriveKind;
use crate::format::{LocalOffset, NBSP, datetime_fr, size_short_fr};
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

/// The line of a search that found nothing: `Aucun nom ne contient « facture 2025 ».`; in the
/// open folder (`here`), `Aucun nom ne contient « facture 2025 » dans ce dossier.`
pub fn no_name_contains(text: &str, here: bool) -> String {
    let place = if here { " dans ce dossier" } else { "" };
    format!("Aucun nom ne contient « {} »{place}.", text.trim())
}

/// The line of a search in a folder that could not be read.
pub const UNREAD: &str = "Ce dossier n'a pas pu être lu.";

/// The header's right part while the open folder is searched.
pub const SEARCHING: &str = "Recherche en cours…";

/// The scope that is not the open folder.
pub const EVERYWHERE: &str = "Partout";

/// The list's foot.
pub const FOOTER: &[(&str, &str)] = &[
    ("Entrée", "ouvrir"),
    ("Ctrl Entrée", "autre volet"),
    ("Maj Entrée", "dans un onglet"),
    ("Alt F7", "recherche avancée"),
];

/// The list's foot when nothing is found.
pub const FOOTER_NOTHING: &[(&str, &str)] = &[
    ("Entrée", "chercher dans le contenu"),
    ("Alt F7", "recherche avancée"),
];

/// Under the line of a search that found nothing: Enter, or Alt Shift F7, opens Alt F7 filled.
pub const CONTENT_TOO: &str = "Chercher aussi dans le contenu (Alt Maj F7)";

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

/// The footer's keys as the snapshot carries them, then Tab and the other scope: everywhere
/// from the open folder (`here`), the folder from everywhere.
pub fn footer(keys: &[(&str, &str)], here: bool) -> Vec<(String, String)> {
    let scope = ("Tab", if here { "partout" } else { "ce dossier" });
    keys.iter()
        .chain([&scope])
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

/// « Dans »'s first choice, and what the field holds for it: the view sends
/// [`Places::Indexed`] for this text.
pub const PLACE_INDEXED: &str = "Tous les lecteurs indexés";

/// The gray label of « Dans »'s choice of the other pane's folder.
pub const PLACE_OTHER_PANE: &str = "Autre volet";

/// The gray label of « Dans »'s choice of the folders selected.
pub const PLACE_SELECTION: &str = "Sélection";

/// Between the folders of « Dans » (`D:\a ; D:\b`), as in the results tab's query line: the
/// field splits on `;`.
pub const PLACE_SEPARATOR: &str = " ; ";

/// The line under « Contenu » when its regular expression is refused.
pub fn content_error(error: ContentError) -> &'static str {
    match error {
        ContentError::Invalid => {
            "Expression régulière invalide : vérifiez les parenthèses, crochets et barres obliques inverses."
        }
        ContentError::TooBig => "Expression régulière trop lourde : simplifiez-la.",
    }
}

/// The line under « Taille » when its number is badly written (the view checks it: a size
/// that is no number does not reach the state).
pub const SIZE_INVALID: &str = "Taille invalide : écrivez un nombre, par exemple 1,5.";

/// The line under « Modifié » for « Depuis » without a date (the view checks it).
pub const DATE_INVALID: &str = "Date invalide : choisissez une date.";

/// The line under « Modifié » for « Ces derniers » empty or at 0: the state refuses 0, the view
/// an empty or badly written number.
pub const COUNT_INVALID: &str = "Nombre invalide : écrivez un nombre de jours ou de mois.";

// ---- Alt F7's results tab (spec lot 5, Partie 3) ---------------------------------------

/// `n` and its noun, singular for 0 and 1, as `u64`.
fn counted_u64(n: u64, singular: &str, plural: &str) -> String {
    format!("{} {}", count_fr(n), if n <= 1 { singular } else { plural })
}

/// `37 trouvés`, `1 trouvé`; at zero, `Aucun trouvé`.
fn found_fr(found: u64) -> String {
    if found == 0 {
        "Aucun trouvé".to_string()
    } else {
        counted_u64(found, "trouvé", "trouvés")
    }
}

/// A duration as the end line writes it: `4,2 s`, one decimal, a decimal comma.
pub fn seconds_fr(ms: u64) -> String {
    let tenths = (ms + 50) / 100;
    format!("{},{}{NBSP}s", tenths / 10, tenths % 10)
}

/// The tab's title: `Recherche : *.pdf`; `Recherche : tous les fichiers` when « Rechercher »
/// is empty.
pub fn results_title(text: &str) -> String {
    match text.trim() {
        "" => "Recherche : tous les fichiers".to_string(),
        text => format!("Recherche : {text}"),
    }
}

/// The status line while the search runs: `Recherche… 12 430 fichiers lus · 37 trouvés ·
/// D:\Projets\2024\…`; without a folder read yet, the counts alone.
pub fn running(read: u64, found: u64, at: &str) -> String {
    let counts = format!(
        "Recherche… {} · {}",
        counted_u64(read, "fichier lu", "fichiers lus"),
        counted_u64(found, "trouvé", "trouvés")
    );
    match at.trim_end_matches('\\') {
        "" => counts,
        at => format!("{counts} · {at}\\…"),
    }
}

/// Escape stopped it: `Arrêtée : 37 trouvés`, `Arrêtée : 1 trouvé`; at zero, `Arrêtée : aucun
/// trouvé`.
pub fn stopped(found: u64) -> String {
    if found == 0 {
        return "Arrêtée : aucun trouvé".to_string();
    }
    format!("Arrêtée : {}", counted_u64(found, "trouvé", "trouvés"))
}

/// The end of a search that read files: `37 trouvés dans 12 430 fichiers, en 4,2 s`, then
/// `· 12 en ligne non lus · 3 refusés` for what was skipped; `Aucun trouvé dans …` at zero.
pub fn finished(found: u64, read: u64, ms: u64, online: u64, refused: u64) -> String {
    let mut line = format!(
        "{} dans {}, en {}",
        found_fr(found),
        counted_u64(read, "fichier", "fichiers"),
        seconds_fr(ms)
    );
    if online > 0 {
        line.push_str(&format!(
            " · {}",
            counted_u64(online, "en ligne non lu", "en ligne non lus")
        ));
    }
    if refused > 0 {
        line.push_str(&format!(" · {}", counted_u64(refused, "refusé", "refusés")));
    }
    line
}

/// The end of a name alone found by the index: `37 trouvés dans l'index, en 0,1 s`.
pub fn finished_by_index(found: u64, ms: u64) -> String {
    format!("{} dans l'index, en {}", found_fr(found), seconds_fr(ms))
}

/// Ctrl F's results put in a tab (Maj Entrée), as the index gave them: `37 trouvés dans
/// l'index`.
pub fn from_index(found: u64) -> String {
    format!("{} dans l'index", found_fr(found))
}

/// Maj Entrée past the bound.
pub const FIRST_RESULTS: &str = "Les 10 000 premiers résultats : précisez la recherche.";

/// The gray line of a search on « Tous les lecteurs indexés » (Partie 2).
pub const NOT_SEARCHED: &str =
    "AppData, node_modules et .git ne sont pas cherchés : choisissez un dossier pour y chercher.";

/// Files the content rule took too long on (spec lot 5, Sécurité), `name` the first and
/// `others` how many more: `Expression trop lente sur facture.pdf : sautée.`; `Expression trop
/// lente sur facture.pdf et 3 autres : sautés.`, `… et 1 autre : sautés.`
pub fn too_slow(name: &str, others: usize) -> String {
    match others {
        0 => format!("Expression trop lente sur {name} : sautée."),
        n => format!(
            "Expression trop lente sur {name} et {} : sautés.",
            counted(n, "autre", "autres")
        ),
    }
}

/// F7 in a results tab.
pub const NO_NEW_FOLDER: &str = "Pas de nouveau dossier dans des résultats de recherche.";

/// Shift F4 in a results tab (the spec names the key without a text: F7's, for a file).
pub const NO_NEW_FILE: &str = "Pas de nouveau fichier dans des résultats de recherche.";

/// F5 on results found in more than one archive, or in archives and on the disk (the owner's
/// decision of 2026-12-23).
pub const ONE_ARCHIVE_AT_A_TIME: &str = "Copiez les résultats d'une archive à la fois.";

/// F5 on results of one archive found in more than one of its folders (the owner's decision of
/// 2026-12-23): one extraction has one folder to start from.
pub const ONE_ARCHIVE_FOLDER_AT_A_TIME: &str =
    "Copiez les résultats d'un dossier de l'archive à la fois.";

/// The search in words, for the path line of its tab: `*.pdf · contenu « facture » · dans
/// D:\Projets`.
pub fn results_line(rule: &Advanced, tz: &dyn LocalOffset) -> String {
    let mut parts = vec![match rule.text.trim() {
        "" => "tous les fichiers".to_string(),
        text => text.to_string(),
    }];
    if let Some(c) = &rule.content {
        parts.push(format!("contenu « {} »", c.text));
    }
    match rule.size {
        Some(SizeRule::Over(b)) => parts.push(format!("plus de {}", size_short_fr(b))),
        Some(SizeRule::Under(b)) => parts.push(format!("moins de {}", size_short_fr(b))),
        None => {}
    }
    match rule.modified {
        Some(DateRule::Since { ms }) => {
            let date = datetime_fr(ms, tz);
            let day = date.split(' ').next().unwrap_or_default();
            parts.push(format!("depuis le {day}"));
        }
        Some(DateRule::Last { count: 1, unit }) => parts.push(match unit {
            Unit::Days => "le dernier jour".to_string(),
            Unit::Months => "le dernier mois".to_string(),
        }),
        Some(DateRule::Last { count, unit }) => parts.push(match unit {
            Unit::Days => format!("ces {count} derniers jours"),
            Unit::Months => format!("ces {count} derniers mois"),
        }),
        None => {}
    }
    parts.push(match &rule.places {
        Places::Indexed => "dans tous les lecteurs indexés".to_string(),
        Places::Folders(paths) => {
            let paths: Vec<_> = paths.iter().map(|p| p.to_string_lossy()).collect();
            format!("dans {}", paths.join(" ; "))
        }
    });
    parts.join(" · ")
}
