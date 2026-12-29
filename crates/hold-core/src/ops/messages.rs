//! The French words of the operations, word for word from the spec: the windows' texts and
//! refusals, the cards' titles and details, the wait reasons, the copies window's header, the
//! title bar's indicator, the conflict and room questions.

use std::path::{Path, PathBuf};

use super::request::{Member, Mode, Source, Work};
use crate::format::{NBSP, size_fr};
use crate::messages::count_fr;

/// `n` and its noun, singular for 0 and 1.
pub(super) fn counted(n: usize, singular: &str, plural: &str) -> String {
    format!(
        "{} {}",
        count_fr(n as u64),
        if n <= 1 { singular } else { plural }
    )
}

/// What a card's title names: the entry's name for one, else `3 dossiers`, `1 248 fichiers`,
/// or `5 éléments` when folders and files mix.
pub fn what(sources: &[Source]) -> String {
    let items: Vec<_> = sources.iter().map(|s| (&*s.name, s.is_dir)).collect();
    what_of(&items)
}

/// [`what`], of what comes out of an archive.
fn what_members(members: &[Member]) -> String {
    let items: Vec<_> = members.iter().map(|m| (m.name(), m.is_dir)).collect();
    what_of(&items)
}

/// [`what`], from names and whether each is a folder.
fn what_of(items: &[(&str, bool)]) -> String {
    match items {
        [(name, _)] => name.to_string(),
        _ if items.iter().all(|i| i.1) => counted(items.len(), "dossier", "dossiers"),
        _ if items.iter().all(|i| !i.1) => counted(items.len(), "fichier", "fichiers"),
        _ => counted(items.len(), "élément", "éléments"),
    }
}

/// `photos.zip`, `3 archives`.
fn what_archives(archives: &[PathBuf]) -> String {
    match archives {
        [one] => name_of(one),
        _ => counted(archives.len(), "archive", "archives"),
    }
}

/// `3 éléments`, whatever they are: the windows' texts.
pub(super) fn items(n: usize) -> String {
    counted(n, "élément", "éléments")
}

/// A card's title: a copy has no verb (`rapport.pdf → E:\Sauvegarde`), the others have one
/// (`Déplacer 3 éléments → D:\Archives`, `Dupliquer rapport.pdf`, `Corbeille : 3 éléments`,
/// `Supprimer : 3 éléments`). An undo's title is [`undo_title`] of the operation undone.
pub fn title(work: &Work) -> String {
    match work {
        Work::Transfer {
            mode,
            sources,
            dest,
            ..
        } => transfer_title(*mode, &what(sources), dest),
        // (the journal does not say which are folders: `3 éléments`)
        Work::Resume {
            mode,
            sources,
            dest,
            ..
        } => {
            let what = match &sources[..] {
                [one] => one.name.clone(),
                _ => items(sources.len()),
            };
            transfer_title(*mode, &what, dest)
        }
        Work::Duplicate { sources, .. } => format!("Dupliquer {}", what(sources)),
        Work::Recycle { sources } => format!("Corbeille : {}", items_or_name(sources)),
        Work::Delete { sources, .. } => format!("Supprimer : {}", items_or_name(sources)),
        Work::Rename { from, .. } => format!("Renommer {}", name_of(from)),
        Work::MultiRename { names, .. } => crate::multi_rename::title(names.len()),
        Work::Sync { left, right, .. } => sync_title(left, right),
        Work::CreateLinks { kind, dest, links } => format!(
            "{} → {}",
            crate::links::button(*kind, links.len()),
            dest.to_string_lossy()
        ),
        Work::NewFolder { path } | Work::NewFile { path } => format!("Créer {}", name_of(path)),
        Work::Paste { path, .. } => format!("Coller « {} »", name_of(path)),
        Work::Extract { members, dest, .. } => {
            format!("{} → {}", what_members(members), dest.to_string_lossy())
        }
        Work::OpenMember { member, .. } => format!("Extraire {} pour l'ouvrir", member.name()),
        Work::Receive { file, .. } => format!("Recevoir {} pour l'ouvrir", name_of(file)),
        Work::ReceiveToEdit { file, .. } => format!("Recevoir {} pour le modifier", name_of(file)),
        // (« → vps-prod », the connection's name, comes with the view: PR 9)
        Work::SendBack { file, .. } => format!("Renvoyer {}", name_of(file)),
        Work::Compress { dest, .. } => format!("Compresser → {}", name_of(dest)),
        Work::EditArchive { archive, .. } => format!("Mise à jour de {}", name_of(archive)),
        Work::Unpack { archives, dest, .. } => {
            let what = what_archives(archives);
            format!("Extraire {what} → {}", dest.to_string_lossy())
        }
        Work::Check { archives } => format!("Tester {}", what_archives(archives)),
        Work::Steps(_) => "Annuler".to_string(),
    }
}

/// `rapport.pdf → E:\Sauvegarde`, `Déplacer 3 éléments → D:\Archives`.
fn transfer_title(mode: Mode, what: &str, dest: &Path) -> String {
    let body = format!("{what} → {}", dest.to_string_lossy());
    match mode {
        Mode::Copy => body,
        Mode::Move => format!("Déplacer {body}"),
    }
}

fn items_or_name(sources: &[Source]) -> String {
    match sources {
        [one] => one.name.clone(),
        _ => items(sources.len()),
    }
}

fn name_of(path: &Path) -> String {
    crate::path::file_name(path)
        .map(str::to_string)
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// A synchronisation's title: `Synchroniser Photos ↔ Sauvegarde`, the two folders' names.
pub fn sync_title(left: &Path, right: &Path) -> String {
    let (l, r) = (crate::path::title(left), crate::path::title(right));
    format!("Synchroniser {l} ↔ {r}")
}

/// An undo's title: `Annuler : ` and the title of the operation undone.
pub fn undo_title(undone: &str) -> String {
    format!("Annuler : {undone}")
}

/// A finished card's detail: `Copié : 1 248 fichiers → E:\Sauvegarde`, `Déplacé : …`,
/// `Envoyé à la corbeille : 3 éléments`, `Supprimé : 3 éléments`.
pub fn done_detail(work: &Work, title: &str) -> String {
    match work {
        Work::Transfer {
            mode: Mode::Copy, ..
        }
        | Work::Resume {
            mode: Mode::Copy, ..
        }
        | Work::Extract { .. } => format!("Copié : {title}"),
        Work::OpenMember { member, .. } => format!("Extrait : {}", member.name()),
        Work::Receive { file, .. } | Work::ReceiveToEdit { file, .. } => {
            format!("Reçu : {}", name_of(file))
        }
        Work::SendBack { file, .. } => format!("Renvoyé : {}", name_of(file)),
        Work::Transfer {
            mode: Mode::Move,
            sources,
            dest,
            ..
        }
        | Work::Resume {
            mode: Mode::Move,
            sources,
            dest,
            ..
        } => format!("Déplacé : {} → {}", what(sources), dest.to_string_lossy()),
        Work::Duplicate { sources, .. } => format!("Dupliqué : {}", what(sources)),
        Work::Recycle { sources } => {
            format!("Envoyé à la corbeille : {}", items_or_name(sources))
        }
        Work::Delete { sources, .. } => format!("Supprimé : {}", items_or_name(sources)),
        Work::Compress { dest, .. } => compressed(&name_of(dest)),
        Work::EditArchive { archive, .. } => format!("Mis à jour : {}", name_of(archive)),
        Work::Unpack { archives, dest, .. } => {
            let what = what_archives(archives);
            format!("Extrait : {what} → {}", dest.to_string_lossy())
        }
        // (with the number of files: `checked`)
        Work::Check { archives } => checked(archives.len(), 0, (false, false)),
        Work::Steps(_) => "Annulé".to_string(),
        Work::Rename { .. }
        | Work::MultiRename { .. }
        | Work::Sync { .. }
        | Work::NewFolder { .. }
        | Work::NewFile { .. }
        | Work::Paste { .. }
        | Work::CreateLinks { .. } => "fini".to_string(),
    }
}

/// A new archive's card, once done: the name it has, which may not be the one asked.
pub fn compressed(name: &str) -> String {
    format!("Compressé : {name}")
}

/// The card of a test that found nothing wrong: `Archive en bon état : 1 204 fichiers`, which is said
/// only of files that were compared with a checksum (not `unverified`), of an archive that says where it
/// ends (not `open_ended`), and never of none.
pub fn checked(archives: usize, files: u64, (unverified, open_ended): (bool, bool)) -> String {
    let one = archives <= 1;
    let read = match one {
        true => "Archive lue en entier".to_string(),
        false => format!(
            "{} lues en entier",
            counted(archives, "archive", "archives")
        ),
    };
    if files == 0 {
        return format!("{read} : aucun fichier.");
    }
    let their = if files == 1 { "son" } else { "leur" };
    let files = counted(
        usize::try_from(files).unwrap_or(usize::MAX),
        "fichier",
        "fichiers",
    );
    let unknown = match (unverified, open_ended) {
        (false, false) if one => return format!("Archive en bon état : {files}"),
        (false, false) => {
            let archives = counted(archives, "archive", "archives");
            return format!("{archives} en bon état : {files}");
        }
        (true, false) => format!("{their} contenu"),
        (false, true) => "qu'il n'en manque pas".to_string(),
        (true, true) => format!("{their} contenu, ni qu'il n'en manque pas"),
    };
    let none = match (one, open_ended) {
        (true, false) => "Ce format ne permet pas",
        (true, true) => "Rien ne permet",
        (false, _) => "Tous les formats ne permettent pas",
    };
    format!("{read} : {files}. {none} de vérifier {unknown}.")
}

/// The participle of an operation's items not done: `non copiés`.
pub(crate) fn not_done_word(work: &Work, plural: bool) -> &'static str {
    match (work, plural) {
        (
            Work::Transfer {
                mode: Mode::Move, ..
            },
            false,
        ) => "non déplacé",
        (
            Work::Transfer {
                mode: Mode::Move, ..
            },
            true,
        ) => "non déplacés",
        (Work::Recycle { .. }, false) => "non envoyé à la corbeille",
        (Work::Recycle { .. }, true) => "non envoyés à la corbeille",
        (Work::Delete { .. }, false) => "non supprimé",
        (Work::Delete { .. }, true) => "non supprimés",
        (Work::Extract { .. } | Work::OpenMember { .. } | Work::Unpack { .. }, false) => {
            "non extrait"
        }
        (Work::Extract { .. } | Work::OpenMember { .. } | Work::Unpack { .. }, true) => {
            "non extraits"
        }
        (Work::Receive { .. } | Work::ReceiveToEdit { .. }, false) => "non reçu",
        (Work::Receive { .. } | Work::ReceiveToEdit { .. }, true) => "non reçus",
        (Work::SendBack { .. }, false) => "non renvoyé",
        (Work::SendBack { .. }, true) => "non renvoyés",
        (Work::Compress { .. }, false) => "non compressé",
        (Work::Compress { .. }, true) => "non compressés",
        (Work::Steps(_), false) => "non annulé",
        (Work::Steps(_), true) => "non annulés",
        (_, false) => "non copié",
        (_, true) => "non copiés",
    }
}

/// A card ended with errors: `3 éléments non copiés`; for a test, `2 fichiers abîmés`.
pub fn not_done(work: &Work, n: usize) -> String {
    match work {
        Work::Check { archives } if archives.len() == 1 => {
            return counted(n, "fichier abîmé", "fichiers abîmés");
        }
        // (a whole archive may be one of them)
        Work::Check { .. } => return format!("{} en erreur", items(n)),
        _ => {}
    }
    format!("{} {}", items(n), not_done_word(work, n > 1))
}

/// What is said of an archive that holds a name which would leave the destination, when nothing
/// was extracted; `hold_archive::messages` has the same words.
pub const DANGEROUS_NAME: &str = "Cette archive contient un nom dangereux : rien n'a été extrait.";

/// The links of an archive left out, after a card's detail: ` · 2 liens ignorés`.
pub fn links_skipped(n: u64) -> String {
    let n = usize::try_from(n).unwrap_or(usize::MAX);
    format!(" · {}", counted(n, "lien ignoré", "liens ignorés"))
}

/// A card whose operation could do nothing: `Impossible de copier : ` and Windows' message.
/// A dangerous name has its own sentence, and so has what a test found of the archive.
pub fn impossible(work: &Work, message: &str) -> String {
    if matches!(work, Work::Check { .. }) && message.starts_with("Cette archive ") {
        return message.to_string();
    }
    if message == DANGEROUS_NAME {
        return message.to_string();
    }
    if work.archive().is_some() {
        return format!("Impossible d'extraire : {message}");
    }
    let verb = match work {
        Work::Transfer {
            mode: Mode::Move, ..
        } => "déplacer",
        Work::Recycle { .. } => "envoyer à la corbeille",
        Work::Delete { .. } => "supprimer",
        Work::Steps(_) => "annuler",
        Work::Compress { .. } => "compresser",
        Work::Check { .. } => "tester",
        Work::Unpack { .. } => return format!("Impossible d'extraire : {message}"),
        _ => "copier",
    };
    format!("Impossible de {verb} : {message}")
}

/// While the plan is made.
pub const PREPARING: &str = "préparation…";
/// A paused operation's detail; also the indicator's in place of the time left.
pub const PAUSED: &str = "en pause";
/// A waiting card's state, at its right.
pub const WAITING: &str = "en attente";

/// A running copy's detail: `184 Mo/s · encore 0:41`; the speed alone while the time left
/// is not known.
pub fn running_detail(speed: &str, eta: Option<&str>) -> String {
    match eta {
        Some(eta) => format!("{speed} · encore {eta}"),
        None => speed.to_string(),
    }
}

/// A copy's speed under the limit (`copies.speedLimit`): `20 Mo/s, limitée`.
pub fn limited(speed: &str) -> String {
    format!("{speed}, limitée")
}

/// The copies read back and compared: `Vérification · 38 %`.
pub fn verifying(percent: u8) -> String {
    format!("Vérification · {}", self::percent(percent))
}

/// A copy that differs from its original (`copies.verify`): `La copie de rapport.pdf diffère
/// de l'original.`
pub fn copy_differs(name: &str) -> String {
    format!("La copie de {name} diffère de l'original.")
}

/// A copy that could not be read back: `Impossible de relire la copie de rapport.pdf : Accès
/// refusé.` (`why` ends with its full stop, as Windows writes it).
pub fn copy_unreadable(name: &str, why: &str) -> String {
    let why = why.trim_end();
    let stop = if why.ends_with('.') { "" } else { "." };
    format!("Impossible de relire la copie de {name} : {why}{stop}")
}

/// A deletion's detail: `1 204 sur 3 410 éléments`.
pub fn items_detail(done: u64, total: u64) -> String {
    format!(
        "{} sur {}",
        count_fr(done),
        counted(total as usize, "élément", "éléments")
    )
}

/// A percentage: `62 %`.
pub fn percent(p: u8) -> String {
    format!("{p}{NBSP}%")
}

/// The copies window's header: `Copies · 1 sur 3`.
pub fn header(running: usize, all: usize) -> String {
    format!("Copies · {running} sur {all}")
}

/// The button that unfolds the waiting cards: `File d'attente (2)`.
pub fn waiting_button(n: usize) -> String {
    format!("File d'attente ({n})")
}

/// The indicator's label and tip: `Copies en cours : 62 %, 2 en attente`.
pub fn indicator_label(p: u8, waiting: usize) -> String {
    if waiting == 0 {
        format!("Copies en cours : {}", percent(p))
    } else {
        format!("Copies en cours : {}, {waiting} en attente", percent(p))
    }
}

/// The Copy and Move windows' text: `Copier « rapport.pdf » vers :`, `Copier 3 éléments vers :`.
pub fn transfer_prompt(mode: Mode, sources: &[Source]) -> String {
    let verb = match mode {
        Mode::Copy => "Copier",
        Mode::Move => "Déplacer",
    };
    match sources {
        [one] => format!("{verb} « {} » vers :", one.name),
        _ => format!("{verb} {} vers :", items(sources.len())),
    }
}

/// The Copy and Move windows' title from a flat view: `Copier 3 fichiers`.
pub fn flat_title(mode: Mode, n: usize) -> String {
    let verb = match mode {
        Mode::Copy => "Copier",
        Mode::Move => "Déplacer",
    };
    format!("{verb} {}", counted(n, "fichier", "fichiers"))
}

/// The line under « Garder les sous-dossiers »: `Recrée « 2025\Énergie », « 2026\Garanties »…
/// dans le dossier de destination. Décoché, tous les fichiers vont au même endroit.` `folders`:
/// the first subfolders of the files, two at most.
pub fn keep_help(folders: &[String]) -> String {
    let made = match folders {
        [] => "Recrée les sous-dossiers".to_string(),
        [one] => format!("Recrée « {one} »"),
        [one, two, ..] => format!("Recrée « {one} », « {two} »…"),
    };
    format!(
        "{made} dans le dossier de destination. Décoché, tous les fichiers vont au même endroit."
    )
}

/// `n` files of the name `name` go to one folder: the queue asks for those after the first.
pub fn twins(name: &str, n: usize) -> String {
    match n {
        2 => format!(
            "Deux fichiers s'appellent « {name} » : la file des copies posera la question \
             habituelle pour le second."
        ),
        _ => format!(
            "{} fichiers s'appellent « {name} » : la file des copies posera la question \
             habituelle pour les suivants.",
            count_fr(n as u64)
        ),
    }
}

/// The last line of the Copy and Move windows from a flat view.
pub fn flat_undo(mode: Mode) -> &'static str {
    match mode {
        Mode::Copy => "Les copies passent par la file des copies ; Ctrl Z les défait.",
        Mode::Move => "Les déplacements passent par la file des copies ; Ctrl Z les défait.",
    }
}

/// What follows the files the window names: `et 1 148 autres fichiers`.
pub fn more_files(n: usize) -> String {
    match n {
        1 => "et 1 autre fichier".to_string(),
        n => format!("et {} autres fichiers", count_fr(n as u64)),
    }
}

/// The « Compresser » window's text: `Compresser « photos » dans :`.
pub fn compress_prompt(sources: &[Source]) -> String {
    match sources {
        [one] => format!("Compresser « {} » dans :", one.name),
        _ => format!("Compresser {} dans :", items(sources.len())),
    }
}

/// The « Extraire » window's text: `Extraire « photos.zip » vers :`.
pub fn unpack_prompt(archives: &[&Source]) -> String {
    match archives {
        [one] => format!("Extraire « {} » vers :", one.name),
        _ => format!(
            "Extraire {} vers :",
            counted(archives.len(), "archive", "archives")
        ),
    }
}

/// What the « Extraire » window says of where the files go.
pub const OWN_FOLDER: &str =
    "Une archive qui a plusieurs éléments à sa racine reçoit un dossier à son nom.";

/// The Delete window's text: `Envoyer « rapport.pdf » à la corbeille ?`.
pub fn recycle_prompt(sources: &[Source]) -> String {
    match sources {
        [one] => format!("Envoyer « {} » à la corbeille ?", one.name),
        _ => format!("Envoyer {} à la corbeille ?", items(sources.len())),
    }
}

/// The « Supprimer définitivement » window's text.
pub fn delete_prompt(sources: &[Source]) -> String {
    let what = match sources {
        [one] => format!("« {} »", one.name),
        _ => items(sources.len()),
    };
    format!("Supprimer définitivement {what} ? Cette suppression ne s'annule pas.")
}

/// F8 in an archive Hold changes (lot 8): `Supprimer 3 éléments de photos.zip ? Ils ne vont pas à la
/// corbeille.`
pub fn delete_from_archive_prompt(sources: &[Source], archive: &Path) -> String {
    let archive = name_of(archive);
    match sources {
        [one] => format!(
            "Supprimer « {} » de {archive} ? Il ne va pas à la corbeille.",
            one.name
        ),
        _ => format!(
            "Supprimer {} de {archive} ? Ils ne vont pas à la corbeille.",
            items(sources.len())
        ),
    }
}

/// What the recycle bin does not take, said before asking.
pub const BIN_REFUSES: &str =
    "Ces éléments ne peuvent pas aller à la corbeille : ils seront supprimés définitivement.";

/// Quitting with `n` operations under way: `Quitter arrête 2 opérations. Ce qui est déjà copié
/// reste.` `Installer`, for an `update` of Hold. They may all end while the window asks.
pub fn quit_prompt(n: usize, update: bool) -> String {
    match (n, update) {
        (0, false) => return "Hold peut se fermer.".into(),
        (0, true) => return "La mise à jour peut s'installer.".into(),
        _ => {}
    }
    format!(
        "{} arrête {}. Ce qui est déjà copié reste.",
        if update { "Installer" } else { "Quitter" },
        counted(n, "opération", "opérations")
    )
}

/// The update of Hold given up, for now.
pub const UPDATE_PUT_OFF: &str = "La mise à jour n'a pas commencé : une opération ne s'arrête pas. Réessayez quand elle sera finie.";

/// The file of « Remplacer sur … »: `index.php · 18,6 Ko · du 22/12/2026 à 18:40`
/// (maquette `remplacer-sans-condition`); `date` as the Modified column writes it.
pub fn replace_file_line(name: &str, bytes: u64, date: &str) -> String {
    match date.split_once(' ') {
        Some((day, time)) => format!("{name} · {} · du {day} à {time}", size_fr(bytes)),
        None => format!("{name} · {}", size_fr(bytes)),
    }
}

/// « Remplacer sur ovh-perso » (spec l.311, l.314; maquette `remplacer-sans-condition`): `files`,
/// each its name and its line, those a copy would replace on `server`, which cannot promise it
/// for `kind`.
pub fn replace_confirm(
    op: crate::ops::OpId,
    kind: crate::state::LimitKind,
    server: &str,
    files: &[(String, String)],
    send_back: bool,
) -> crate::ops::view::QuestionView {
    use crate::state::LimitKind;
    let n = files.len();
    let one = files.first().map_or("", |(name, _)| name.as_str());
    let title = if n == 1 {
        format!("Remplacer sur {server}")
    } else {
        format!("Remplacer {n} fichiers sur {server}")
    };
    let text = match kind {
        LimitKind::Overwrites => format!(
            "Sur {server}, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé."
        ),
        LimitKind::NoConditions => {
            let which = if n == 1 {
                one.to_string()
            } else {
                "l'un de ces fichiers".to_string()
            };
            format!(
                "{server} ne permet pas de remplacer à condition, et ce bucket ne garde pas les versions. Si {which} change entre cette question et la fin de l'envoi, ce changement sera perdu."
            )
        }
    };
    // (one file: its size and date; several: their names, the first 5 past 6)
    let (shown, more) = match n {
        1 => (vec![files[0].1.clone()], None),
        2..=6 => (files.iter().map(|(name, _)| name.clone()).collect(), None),
        _ => (
            files.iter().take(5).map(|(name, _)| name.clone()).collect(),
            Some(format!("et {} autres", n - 5)),
        ),
    };
    crate::ops::view::QuestionView::ReplaceConfirm {
        op,
        title,
        text,
        files: shown,
        more,
        replace: if n == 1 {
            "Remplacer".to_string()
        } else {
            format!("Remplacer les {n}")
        },
        keep_both: !send_back,
        ask: send_back
            .then(|| format!("Ne plus demander pour {one} jusqu'à la fin de cette édition")),
    }
}

/// A conflict: `« rapport.pdf » existe déjà dans E:\Sauvegarde.`
pub fn conflict_text(name: &str, folder: &Path) -> String {
    format!("« {name} » existe déjà dans {}.", folder.to_string_lossy())
}

/// A line of a conflict: `Nouveau : 1,2 Mo · 20/12/2026 15:33`, `· plus récent` after the
/// newer one.
pub fn conflict_line(label: &str, bytes: u64, date: &str, newer: bool) -> String {
    let mut line = format!("{label} : {} · {date}", size_fr(bytes));
    if newer {
        line.push_str(" · plus récent");
    }
    line
}

/// The conflict window's box: `Faire de même pour les 11 autres conflits`; `None` for the
/// last one.
pub fn for_the_rest(others: usize) -> Option<String> {
    match others {
        0 => None,
        1 => Some("Faire de même pour l'autre conflit".to_string()),
        n => Some(format!("Faire de même pour les {n} autres conflits")),
    }
}

/// The tip of « Remplacer », greyed between a file and a folder.
pub const MISMATCHED: &str = "Un dossier et un fichier ne se remplacent pas";

/// Not enough room: `Il faut 12,4 Go sur E: ; 3,1 Go sont libres.`
pub fn room_text(need: u64, free: u64, drive: &str) -> String {
    format!(
        "Il faut {} sur {drive} ; {} sont libres.",
        size_fr(need),
        size_fr(free)
    )
}

/// The title of « Renvoyer nginx.conf → vps-prod », the question of a send back (texts of
/// design-ux, PR 8b1): `server` is the connection's name.
pub fn send_back_title(name: &str, server: &str) -> String {
    format!("Renvoyer {name} → {server}")
}

/// The sentence of a send back's question, and its line in secondary ink.
pub fn send_back_text(
    why: crate::ops::SendBackQuestion,
    name: &str,
    server: &str,
) -> (String, Option<String>) {
    match why {
        crate::ops::SendBackQuestion::Changed => (
            format!("{name} a changé sur {server} depuis que vous l'avez ouvert."),
            None,
        ),
        crate::ops::SendBackQuestion::CannotKnow => (
            format!("Hold ne peut pas savoir si {name} a changé sur {server}."),
            Some(format!(
                "Le fichier fait plus de 16 Mo et {server} n'en donne pas d'empreinte : Hold le demande à chaque renvoi."
            )),
        ),
    }
}

/// The button that sends all the same: « quand même » answers a change known.
pub fn send_back_replace(why: crate::ops::SendBackQuestion) -> &'static str {
    match why {
        crate::ops::SendBackQuestion::Changed => "Remplacer quand même",
        crate::ops::SendBackQuestion::CannotKnow => "Remplacer",
    }
}

/// `3 fichiers`, `1 fichier`.
fn files(n: u64) -> String {
    let n = usize::try_from(n).unwrap_or(usize::MAX);
    counted(n, "fichier", "fichiers")
}

/// « Données annexes perdues », before a move of `n` files to `drive`, which cannot keep the extra
/// data they have.
pub fn streams_text(n: u64, drive: &str) -> String {
    let of = if n == 1 { "du fichier" } else { "des fichiers" };
    format!(
        "{drive} ne peut pas garder les données annexes de {}, comme des notes ajoutées par un autre programme. Le contenu {of} sera déplacé, mais ces données seront perdues, même avec Ctrl+Z.",
        files(n)
    )
}

/// After a copy of `n` files to `drive`, which cannot keep the extra data they have.
pub fn streams_not_copied(n: u64, drive: &str) -> String {
    let (copied, their, originals) = match n {
        1 => ("copié", "ses", "L'original les a encore."),
        _ => ("copiés", "leurs", "Les originaux les ont encore."),
    };
    format!(
        "{} {copied} sans {their} données annexes : {drive} ne peut pas les garder. {originals}",
        files(n)
    )
}

/// An agent's move of `n` files to `drive`, which cannot keep the extra data they have: not done.
pub fn streams_kept_from_agent(n: u64, drive: &str) -> String {
    let copy = match n {
        1 => "Copiez-le, l'original gardera ces données.",
        _ => "Copiez-les, les originaux garderont ces données.",
    };
    format!(
        "Rien n'a été déplacé : {drive} ne peut pas garder les données annexes de {}. {copy}",
        files(n)
    )
}

/// A copy or move with a server's end line, under the card's detail (design-ux, PR 9; spec,
/// « Copier entre local et distant », l.283–308): what it kept there, then the files sent again
/// from their start. `server` names where the sources are kept; `olds` are the old files a
/// replacement put aside (`.rapport.pdf.hold-…-ancien`). `None` when there is nothing to say.
pub fn server_end(
    server: &str,
    sources: usize,
    olds: &[PathBuf],
    restarted: u64,
) -> Option<String> {
    let kept = match (sources, olds) {
        (0, []) => None,
        (0, [old]) => {
            let hidden = old
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = hidden
                .strip_prefix('.')
                .and_then(|n| n.rfind(".hold-").map(|at| n[..at].to_string()))
                .unwrap_or_else(|| hidden.clone());
            Some(format!(
                "{name} remplacé · l'ancien est gardé sous {hidden}"
            ))
        }
        (0, olds) => Some(format!(
            "{} fichiers remplacés · les anciens sont gardés à côté, en fichiers cachés",
            count_fr(olds.len() as u64)
        )),
        (1, []) => Some(format!("Copie faite. La source sur {server} est gardée.")),
        (n, []) => Some(format!(
            "Copie faite. Les {} sources sur {server} sont gardées.",
            count_fr(n as u64)
        )),
        (n, olds) => {
            let sources = match n {
                1 => "La source".to_string(),
                n => format!("Les {} sources", count_fr(n as u64)),
            };
            let olds = match olds.len() {
                1 => "l'ancien remplacé".to_string(),
                n => format!("les {} anciens remplacés", count_fr(n as u64)),
            };
            Some(format!(
                "Copie faite. {sources} et {olds} sont gardés sur {server}."
            ))
        }
    };
    let again = match restarted {
        0 => None,
        1 => Some("1 fichier repris depuis le début".to_string()),
        n => Some(format!("{} fichiers repris depuis le début", count_fr(n))),
    };
    match (kept, again) {
        (Some(kept), Some(again)) => Some(format!("{kept} · {again}")),
        (kept, again) => kept.or(again),
    }
}

/// The button that deletes the sources a move kept on `server`: « Supprimer la source sur
/// vps-prod… », « Supprimer les sources sur vps-prod… ».
pub fn delete_sources_button(server: &str, n: usize) -> String {
    match n {
        1 => format!("Supprimer la source sur {server}…"),
        _ => format!("Supprimer les sources sur {server}…"),
    }
}

/// The button that deletes the old files a replacement kept: « Supprimer l'ancien… »,
/// « Supprimer les 12 anciens… ».
pub fn delete_olds_button(n: usize) -> String {
    match n {
        1 => "Supprimer l'ancien…".to_string(),
        n => format!("Supprimer les {} anciens…", count_fr(n as u64)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::request::OnConflict;

    #[test]
    fn the_extra_data_a_disk_cannot_keep() {
        assert_eq!(
            streams_text(3, "E:"),
            "E: ne peut pas garder les données annexes de 3 fichiers, comme des notes ajoutées par un autre programme. Le contenu des fichiers sera déplacé, mais ces données seront perdues, même avec Ctrl+Z."
        );
        assert_eq!(
            streams_text(1, "E:"),
            "E: ne peut pas garder les données annexes de 1 fichier, comme des notes ajoutées par un autre programme. Le contenu du fichier sera déplacé, mais ces données seront perdues, même avec Ctrl+Z."
        );
        assert_eq!(
            streams_not_copied(3, "E:"),
            "3 fichiers copiés sans leurs données annexes : E: ne peut pas les garder. Les originaux les ont encore."
        );
        assert_eq!(
            streams_not_copied(1, "E:"),
            "1 fichier copié sans ses données annexes : E: ne peut pas les garder. L'original les a encore."
        );
        assert_eq!(
            streams_kept_from_agent(3, "E:"),
            "Rien n'a été déplacé : E: ne peut pas garder les données annexes de 3 fichiers. Copiez-les, les originaux garderont ces données."
        );
        assert_eq!(
            streams_kept_from_agent(1, "E:"),
            "Rien n'a été déplacé : E: ne peut pas garder les données annexes de 1 fichier. Copiez-le, l'original gardera ces données."
        );
    }

    fn srcs(names: &[(&str, bool)]) -> Vec<Source> {
        names
            .iter()
            .map(|(n, d)| Source::new(Path::new(r"D:\x"), n, *d))
            .collect()
    }

    fn files(n: usize) -> Vec<Source> {
        (0..n)
            .map(|i| Source::new(Path::new(r"D:\x"), &format!("f{i}"), false))
            .collect()
    }

    fn transfer(mode: Mode, sources: Vec<Source>, dest: &str) -> Work {
        Work::Transfer {
            mode,
            sources,
            dest: PathBuf::from(dest),
            folder: false,
            on_conflict: OnConflict::Ask,
            answers: Vec::new(),
            asked: Vec::new(),
            flat: None,
        }
    }

    #[test]
    fn titles_and_details_per_spec() {
        let n = NBSP;
        assert_eq!(
            title(&transfer(
                Mode::Copy,
                srcs(&[("rapport.pdf", false)]),
                r"E:\Sauvegarde"
            )),
            r"rapport.pdf → E:\Sauvegarde"
        );
        assert_eq!(
            title(&transfer(
                Mode::Copy,
                srcs(&[("a", true), ("b", true), ("c", true)]),
                r"E:\Sauvegarde"
            )),
            r"3 dossiers → E:\Sauvegarde"
        );
        let many = transfer(Mode::Copy, files(1248), r"E:\Sauvegarde");
        assert_eq!(title(&many), format!(r"1{n}248 fichiers → E:\Sauvegarde"));
        assert_eq!(
            done_detail(&many, &title(&many)),
            format!(r"Copié : 1{n}248 fichiers → E:\Sauvegarde")
        );
        assert_eq!(
            title(&transfer(
                Mode::Copy,
                srcs(&[("a", true), ("b", false)]),
                r"E:\S"
            )),
            r"2 éléments → E:\S"
        );
        let moved = transfer(
            Mode::Move,
            srcs(&[("a", true), ("b", false), ("c", false)]),
            r"D:\Archives",
        );
        assert_eq!(title(&moved), r"Déplacer 3 éléments → D:\Archives");
        assert_eq!(
            done_detail(&moved, &title(&moved)),
            r"Déplacé : 3 éléments → D:\Archives"
        );
        let dup = Work::Duplicate {
            sources: srcs(&[("rapport.pdf", false)]),
            name: None,
        };
        assert_eq!(title(&dup), "Dupliquer rapport.pdf");
        let bin = Work::Recycle { sources: files(3) };
        assert_eq!(title(&bin), "Corbeille : 3 éléments");
        assert_eq!(
            done_detail(&bin, &title(&bin)),
            "Envoyé à la corbeille : 3 éléments"
        );
        let del = Work::Delete {
            sources: files(3),
            seen: Vec::new(),
        };
        assert_eq!(title(&del), "Supprimer : 3 éléments");
        assert_eq!(done_detail(&del, &title(&del)), "Supprimé : 3 éléments");
        assert_eq!(
            undo_title(r"rapport.pdf → E:\Sauvegarde"),
            r"Annuler : rapport.pdf → E:\Sauvegarde"
        );
        assert_eq!(PREPARING, "préparation…");
        assert_eq!(PAUSED, "en pause");
        assert_eq!(
            running_detail(&format!("184{n}Mo/s"), Some("0:41")),
            format!("184{n}Mo/s · encore 0:41")
        );
        assert_eq!(
            items_detail(1204, 3410),
            format!("1{n}204 sur 3{n}410 éléments")
        );
        assert_eq!(not_done(&many, 3), "3 éléments non copiés");
        assert_eq!(not_done(&moved, 1), "1 élément non déplacé");
        assert_eq!(
            impossible(&many, "Le chemin d'accès spécifié est introuvable."),
            "Impossible de copier : Le chemin d'accès spécifié est introuvable."
        );
        assert_eq!(header(1, 3), "Copies · 1 sur 3");
        assert_eq!(waiting_button(2), "File d'attente (2)");
    }

    #[test]
    fn windows_texts() {
        let one = srcs(&[("rapport.pdf", false)]);
        assert_eq!(
            transfer_prompt(Mode::Copy, &one),
            "Copier « rapport.pdf » vers :"
        );
        assert_eq!(
            transfer_prompt(Mode::Move, &files(3)),
            "Déplacer 3 éléments vers :"
        );
        assert_eq!(
            recycle_prompt(&one),
            "Envoyer « rapport.pdf » à la corbeille ?"
        );
        assert_eq!(
            recycle_prompt(&files(3)),
            "Envoyer 3 éléments à la corbeille ?"
        );
        assert_eq!(
            delete_prompt(&one),
            "Supprimer définitivement « rapport.pdf » ? Cette suppression ne s'annule pas."
        );
        assert_eq!(
            quit_prompt(2, false),
            "Quitter arrête 2 opérations. Ce qui est déjà copié reste."
        );
        assert_eq!(
            conflict_text("rapport.pdf", Path::new(r"E:\Sauvegarde")),
            r"« rapport.pdf » existe déjà dans E:\Sauvegarde."
        );
        assert_eq!(
            conflict_line("Nouveau", 1_258_291, "20/12/2026 15:33", true),
            format!("Nouveau : 1,2{NBSP}Mo · 20/12/2026 15:33 · plus récent")
        );
        assert_eq!(
            for_the_rest(11).as_deref(),
            Some("Faire de même pour les 11 autres conflits")
        );
        assert_eq!(for_the_rest(0), None);
        assert_eq!(
            room_text(13_314_398_618, 3_328_599_654, "E:"),
            format!("Il faut 12,4{NBSP}Go sur E: ; 3,1{NBSP}Go sont libres.")
        );
    }

    #[test]
    fn the_check_after_the_copy_says() {
        assert_eq!(
            limited(&format!("20{NBSP}Mo/s")),
            format!("20{NBSP}Mo/s, limitée")
        );
        assert_eq!(verifying(38), format!("Vérification · 38{NBSP}%"));
        assert_eq!(
            copy_differs("rapport.pdf"),
            "La copie de rapport.pdf diffère de l'original."
        );
        assert_eq!(
            copy_unreadable("rapport.pdf", "Accès refusé."),
            "Impossible de relire la copie de rapport.pdf : Accès refusé."
        );
        assert_eq!(
            copy_unreadable("rapport.pdf", "Le périphérique n'est pas prêt"),
            "Impossible de relire la copie de rapport.pdf : Le périphérique n'est pas prêt."
        );
    }
}
