//! The French sentences the state shows: the alert line's texts (the spec's table « Quand
//! ça ne marche pas »), the summary under the list, word for word.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::archive::ArchiveFault;
use crate::format::{NBSP, size_fr};
use crate::listing::ListError;
use crate::ops::check::quoted;
use crate::ops::view::AccountConflict;
use crate::path;
use crate::state::ConnectError;

/// The alert line above the list: a sentence around a path or a name, which the view sets
/// in Geist Mono. The whole sentence is `before + subject + after`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    /// What comes before the path (`Accès refusé : `).
    pub before: String,
    /// The path or name the sentence is about.
    pub subject: String,
    /// What comes after it (` ne répond pas.`).
    pub after: String,
}

impl Alert {
    fn new(before: &str, subject: impl Into<String>, after: &str) -> Self {
        Self {
            before: before.into(),
            subject: subject.into(),
            after: after.into(),
        }
    }

    /// The whole sentence.
    pub fn text(&self) -> String {
        format!("{}{}{}", self.before, self.subject, self.after)
    }
}

/// A piece of a sentence of the SMB form: the server, the account and the drive letter in Geist
/// Mono (`mono`), the rest in the text's font (design-ux, PR 5). The sentence is its pieces put
/// end to end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Span {
    /// Its words.
    pub text: String,
    /// In Geist Mono.
    pub mono: bool,
}

impl Span {
    fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            mono: false,
        }
    }

    fn mono(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            mono: true,
        }
    }
}

/// The sentence `spans` make.
#[must_use]
pub fn joined(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// The alert for a folder that could not be listed; `None` for a listing that was only
/// abandoned. `os_message` gives Windows' own message for an error code Hold has no
/// sentence for.
pub fn list_failed(
    error: ListError,
    dir: &Path,
    os_message: &dyn Fn(u32) -> String,
) -> Option<Alert> {
    let shown = dir.to_string_lossy();
    if matches!(error, ListError::AccessDenied | ListError::Account)
        && let Some(server) = path::server(dir)
    {
        let rest = format!(r" ne donne pas la liste de ses partages : tapez \\{server}\partage.");
        return Some(Alert::new("", server, &rest));
    }
    Some(match error {
        ListError::AccessDenied | ListError::Account => Alert::new("Accès refusé : ", shown, ""),
        ListError::NotFound => Alert::new("Ce dossier n'existe plus : ", shown, ""),
        ListError::NoMedia => Alert::new("Le lecteur ", path::drive_label(dir), " est vide."),
        ListError::NotReady => {
            Alert::new("Le lecteur ", path::drive_label(dir), " n'est pas prêt.")
        }
        ListError::NetworkPath | ListError::ServerSilent => {
            Alert::new("", path::drive_label(dir), " ne répond pas.")
        }
        // (a file's path opens its folder instead: this is only for a file without one)
        ListError::InvalidName | ListError::NotADirectory => invalid_path(&shown),
        ListError::Archive(fault) => sentence(archive_fault(fault)),
        // The spec has no sentence for other errors: Windows' message, in the form the spec
        // gives a file that does not open. See the open questions of task 6.
        ListError::Os(code) => Alert::new(
            "Impossible d'ouvrir ",
            shown,
            &format!(" : {}", os_message(code)),
        ),
        ListError::Cancelled => return None,
    })
}

/// Why an archive could not be read, in the words of `hold_archive::messages` where it has a
/// whole sentence.
pub fn archive_fault(fault: ArchiveFault) -> &'static str {
    match fault {
        ArchiveFault::PasswordNeeded => "Cette archive est protégée par un mot de passe.",
        ArchiveFault::PasswordWrong => WRONG_PASSWORD,
        ArchiveFault::Damaged => "Cette archive est abîmée ou incomplète.",
        ArchiveFault::Unsupported => "Cette archive n'est pas prise en charge.",
    }
}

/// Why something was not read, as the end of a sentence; `os_message` gives Windows' own message.
pub fn error_text(error: ListError, os_message: &dyn Fn(u32) -> String) -> String {
    os_message(match error {
        ListError::Archive(fault) => return archive_fault(fault).to_string(),
        ListError::AccessDenied | ListError::Account => 5,
        ListError::NotFound => 2,
        ListError::NoMedia => 1112,
        ListError::NotReady => 21,
        ListError::NetworkPath | ListError::ServerSilent => 53,
        ListError::InvalidName => 123,
        ListError::NotADirectory => 267,
        ListError::Os(code) => code,
        ListError::Cancelled => 995,
    })
}

/// The alert for the archive `file`, asked for something else than its list, that could not be
/// read.
pub fn archive_unread(error: ListError, file: &Path, os_message: &dyn Fn(u32) -> String) -> Alert {
    match error {
        ListError::Archive(fault) => sentence(archive_fault(fault)),
        error => {
            let name = path::file_name(file).unwrap_or_default();
            open_failed(name, &OpenFailure::Os(error_text(error, os_message)))
        }
    }
}

/// What a window says while what was asked in it is looked at (a password, a destination).
pub const CHECKING: &str = "Vérification…";

/// What the password window says of a password that is not the archive's.
pub const WRONG_PASSWORD: &str = "Mot de passe incorrect.";

/// The password window's text: `Mot de passe de « photos.7z » :`.
pub fn password_prompt(archive: &str) -> String {
    format!("Mot de passe de « {archive} » :")
}

/// The account window's text.
pub fn account_prompt(server: &str) -> String {
    format!(
        r"Le serveur refuse l'accès avec votre compte Windows. Indiquez un compte autorisé sur \\{server} :"
    )
}

/// The note under the account window's fields.
pub const ACCOUNT_NOTE: &str = "Hold les passe à Windows, comme l'Explorateur : ils servent ensuite pour tous les partages de ce serveur.";

/// The account window without a user.
pub const USER_NEEDED: &str = "Indiquez un utilisateur.";

/// Windows took the account, the share does not.
pub fn account_without_access(address: &Path) -> String {
    format!("Ce compte n'a pas accès à {}.", address.to_string_lossy())
}

/// « Fermer cet accès et réessayer » while Hold's access to `server` still serves `copies`
/// operations: it closes once they are over (spec l.133; design-ux, PR 3).
pub fn account_closing(server: &str, copies: usize) -> String {
    match copies {
        1 => format!("Fermeture de l'accès à {server} après la copie en cours…"),
        n => format!("Fermeture de l'accès à {server} après les {n} copies en cours…"),
    }
}

/// An SMB connection's drive letter Windows did not give its share, with Windows' `words` and
/// `code`: the share is open all the same, by its address (design-ux, PR 3).
pub fn letter_not_given(letter: char, share: &Path, words: &str, code: u32) -> String {
    format!(
        "La lettre {}: n'a pas pu être donnée à {} : Windows a répondu {} ({code}). Le partage est ouvert sans lettre.",
        letter.to_ascii_uppercase(),
        share.to_string_lossy(),
        words.trim().trim_end_matches('.')
    )
}

/// The line after « Créer » (`created`) or « Appliquer » of an SMB connection with « Mon compte
/// Windows » while Windows stays connected to `server` with `user`, another account than the
/// session's, by the drive `letter` or another program (PR 5, B, the owner's decision): in
/// pieces, the server, the account and the letter in Geist Mono.
pub fn windows_stays(created: bool, server: &str, user: &str, letter: Option<char>) -> Vec<Span> {
    let done = if created { "Créé." } else { "Appliqué." };
    let mut spans = vec![
        Span::plain(format!("{done} Windows reste connecté à ")),
        Span::mono(server),
        Span::plain(" avec "),
        Span::mono(user),
    ];
    let then = " : Hold utilisera ce compte tant que cet accès est ouvert.";
    match letter {
        Some(l) => spans.extend([
            Span::plain(" par le lecteur "),
            Span::mono(format!("{}:", l.to_ascii_uppercase())),
            Span::plain(then),
        ]),
        None => spans.push(Span::plain(format!(" par un autre programme{then}"))),
    }
    spans
}

/// « Tester » of an SMB connection that Windows opened with `user`, not the session's account
/// (PR 5, C): « Connexion réussie avec NAS\jdupont : 2 312 éléments dans \\nas\photos. », the
/// account and the share in Geist Mono.
pub fn tried_with_account(user: &str, count: u64, share: &str) -> Vec<Span> {
    vec![
        Span::plain("Connexion réussie avec "),
        Span::mono(user),
        Span::plain(format!(
            " : {} dans ",
            counted(count, "élément", "éléments")
        )),
        Span::mono(share),
        Span::plain("."),
    ]
}

/// Connected, but the password is asked again next time.
pub fn password_not_kept(server: &str) -> String {
    format!("Connecté à {server}, mais Windows n'a pas retenu le mot de passe.")
}

/// Why Windows did not connect to `server`, under the account window's fields.
pub fn connect_failed(
    error: &ConnectError,
    server: &str,
    os_message: &dyn Fn(u32) -> String,
) -> String {
    joined(&connect_failed_spans(error, server, os_message))
}

/// [`connect_failed`] in pieces, the server, the account and the drive in Geist Mono: what
/// « Tester » of an SMB connection with « Un autre compte » says too (PR 5).
pub fn connect_failed_spans(
    error: &ConnectError,
    server: &str,
    os_message: &dyn Fn(u32) -> String,
) -> Vec<Span> {
    match error {
        ConnectError::Refused => vec![
            Span::plain("Identifiants refusés par "),
            Span::mono(server),
            Span::plain("."),
        ],
        ConnectError::Conflict(c) => account_conflict_spans(c, server),
        ConnectError::Os(code) => vec![
            Span::plain("Connexion impossible à "),
            Span::mono(server),
            Span::plain(format!(" : {}", os_message(*code))),
        ],
    }
}

/// The account window's text while Windows is connected to `server` with another account.
#[must_use]
pub fn account_conflict(conflict: &AccountConflict, server: &str) -> String {
    joined(&account_conflict_spans(conflict, server))
}

/// [`account_conflict`] in pieces, the server, the account and the drive in Geist Mono.
#[must_use]
pub fn account_conflict_spans(conflict: &AccountConflict, server: &str) -> Vec<Span> {
    match conflict {
        AccountConflict::Hold { user } => vec![
            Span::plain("Hold est déjà connecté à "),
            Span::mono(server),
            Span::plain(" avec "),
            Span::mono(user.as_str()),
            Span::plain("."),
        ],
        AccountConflict::Other { drive } => {
            let start = Span::plain("Windows est déjà connecté à ");
            let end = "). Hold ne ferme pas cet accès.";
            match drive {
                Some(d) => vec![
                    start,
                    Span::mono(server),
                    Span::plain(" avec un autre compte (lecteur "),
                    Span::mono(d.as_str()),
                    Span::plain(format!(" ou un autre programme{end}")),
                ],
                None => vec![
                    start,
                    Span::mono(server),
                    Span::plain(format!(
                        " avec un autre compte (un lecteur réseau ou un autre programme{end}"
                    )),
                ],
            }
        }
    }
}

/// What Alt F9 and Alt Shift F9 say when nothing they could take is an archive.
pub const NO_ARCHIVE: &str = "Placez le curseur sur une archive.";

/// Why nothing is written among the shares of a server.
pub const SHARES_READ_ONLY: &str =
    "Un partage ne se crée ni ne se supprime depuis Hold : ouvrez-le pour en gérer le contenu.";
/// The same for WSL's distributions.
pub const DISTRIBUTIONS_READ_ONLY: &str = "Une distribution Linux ne se crée ni ne se supprime depuis Hold : ouvrez-la pour en gérer le contenu.";
/// The alert line once a drop has started a copy (lot 8, « Au lâcher »).
pub const DROP_COPY_STARTED: &str =
    "Copie lancée : elle passe par la file des copies. Ctrl Z l'annule.";
/// The same into an archive Hold changes, which Ctrl Z does not undo (lot 8, decision 32).
pub const DROP_INTO_ARCHIVE_STARTED: &str = "Copie lancée : elle passe par la file des copies.";
/// The same for a move.
pub const DROP_MOVE_STARTED: &str =
    "Déplacement lancé : il passe par la file des copies. Ctrl Z l'annule.";
/// Why nothing is written in an archive.
pub const ARCHIVE_READ_ONLY: &str = "Cette archive est en lecture seule.";
/// Why the Copy window refuses a destination typed in an archive Hold changes: it copies into the
/// one it proposes only (lot 8, decision 224).
pub const COPY_INTO_ARCHIVE_AS_PROPOSED: &str =
    "Pour copier dans une archive, gardez la destination que propose la fenêtre.";
/// Why an archive is not extracted into itself, or into a folder of it (lot 8, decision 224).
pub const ARCHIVE_NOT_INTO_ITSELF: &str = "Une archive ne s'extrait pas dans elle-même.";

/// Why Ctrl V writes no text nor picture in an archive or in a search's results (lot 8).
pub const NO_PASTE_HERE: &str = "Pas de collage ici.";
/// What Ctrl V says when the clipboard holds nothing at all (lot 8).
pub const CLIPBOARD_EMPTY: &str = "Le presse-papiers est vide.";
/// What Ctrl V says when the clipboard holds only formats Hold does not write (lot 8).
pub const CLIPBOARD_UNKNOWN: &str =
    "Le presse-papiers ne contient ni fichiers, ni texte, ni image.";

/// What Ctrl C says in an archive, whose files no other program can be given.
pub const COPY_OUT_INSTEAD: &str =
    "Pour sortir ces fichiers de l'archive, copiez-les vers l'autre volet.";

/// Why the command line does not launch a program that is in an archive, after
/// `Impossible de lancer « … » : `.
pub const PROGRAM_IN_ARCHIVE: &str = "ce programme est dans une archive.";

/// Why a program of an archive is not opened, whatever asks for it.
pub const PROGRAM_NOT_RUN: &str =
    "Ce programme est dans une archive : extrayez-le d'abord pour le lancer.";

/// Why a program of a server (SFTP, FTP, S3) is not opened: nothing is received
/// (design-ux, PR 8a). `name` is the pane's chip's, the connection's or the host's.
pub fn program_on_server(name: &str) -> String {
    format!("Ce programme est sur {name} : copiez-le d'abord dans un dossier local pour le lancer.")
}

/// An agent's operation on an archive whose password is not known: nobody is asked for it.
pub const ARCHIVE_LOCKED: &str = "Archive protégée par un mot de passe";

/// Stopping or undoing an agent's operation that is none of its own, or no longer kept.
pub const AGENT_OP_UNKNOWN: &str = "Opération inconnue.";
/// An agent starting one operation more than the `most` it may have unfinished.
pub fn agent_ops_full(most: usize) -> String {
    format!(
        "{most} opérations de cet agent ne sont pas terminées, c'est le maximum : rien n'a été commencé. Attendez-en la fin, ou arrêtez-en une."
    )
}

/// An agent starting a permanent deletion without asking for it.
pub const AGENT_DELETE_ASKS: &str =
    "Une suppression définitive demande un accord donné dans Hold : rien n'a été supprimé.";
/// An agent starting a synchronisation without the person's yes.
pub const AGENT_SYNC_ASKS: &str =
    "Une synchronisation demande un accord donné dans Hold : rien n'a été changé.";
/// An agent starting what replaces files.
pub const AGENT_NO_REPLACE: &str =
    "Un fichier ne se remplace que par une réponse donnée dans Hold : rien n'a été fait.";
/// Showing one whose folder is gone.
pub const AGENT_PLACE_GONE: &str = "Le dossier de cette opération n'existe plus.";
/// Stopping one that is over.
pub const AGENT_OP_OVER: &str = "Cette opération est terminée.";
/// An agent stopping the undo the person asked for.
pub const AGENT_OP_NOT_ITS: &str = "Cette annulation a été demandée dans Hold.";
/// An agent acting on what waits to be deleted for good.
pub fn agent_awaits_deletion(item: &Path) -> String {
    format!(
        "{} attend une suppression définitive : rien n'y est écrit, déplacé ni renommé avant la fin de cette demande.",
        quoted(item)
    )
}
/// The person undoing an agent's operation on what they are asked to delete for good.
pub fn answer_deletion_first(item: &Path) -> String {
    format!(
        "{} attend une suppression définitive : répondez d'abord à cette demande dans le panneau des agents.",
        quoted(item)
    )
}
/// Asking to delete for good what an operation not over works on.
pub fn agent_still_works(item: &Path) -> String {
    format!(
        "Une opération pas encore finie écrit dans {} ou le déplace : attendez sa fin pour en demander la suppression.",
        quoted(item)
    )
}
/// Asking for a synchronisation of what an operation not over works on, or waits to.
pub fn agent_sync_busy(item: &Path) -> String {
    format!(
        "Une opération pas encore finie, ou qui attend l'accord de la personne, change déjà {} : suivez-la, ou attendez sa fin.",
        quoted(item)
    )
}
/// An agent's synchronisation, once allowed, leaves an item that is no longer what was shown.
pub const SYNC_CHANGED: &str = "A changé depuis la demande : laissé tel quel.";
/// The same: the recycle bin would no longer keep all that was to go there.
pub const SYNC_NO_ROOM: &str = "La corbeille ne garderait plus tout ce qui devait y aller : rien n'a été changé. Videz-la, ou refaites la demande.";
/// The same, a mirror whose copies failed in part.
pub const SYNC_NOT_ALL_COPIED: &str =
    "Tout n'a pas été copié : rien n'a été mis à la corbeille de ce qui n'existe qu'à droite.";
/// Undoing one that is not over.
pub const AGENT_OP_UNDER_WAY: &str = "Cette opération n'est pas terminée.";
/// Undoing one a second time.
pub const AGENT_OP_UNDONE: &str = "Cette opération est déjà annulée.";
/// Undoing one whose undo is not over.
pub const AGENT_OP_UNDOING: &str = "Cette opération est en cours d'annulation.";
/// Undoing one that has no undo.
pub const AGENT_OP_FINAL: &str = "Cette opération ne peut pas être annulée.";
/// Undoing again one undone in part, when nothing more can be brought back without risk.
pub const AGENT_OP_REST_LOST: &str = "Ce qui reste de cette opération ne peut plus être annulé.";
/// Undoing one that did nothing.
pub const AGENT_OP_NOTHING: &str = "Cette opération n'a rien fait : il n'y a rien à annuler.";

/// What the quick view says of a file it cannot read without a password.
pub const MEMBER_LOCKED: &str = "Protégé par un mot de passe.";

/// The viewer's button on a file of an archive.
pub const EXTRACT_AND_OPEN: &str = "Extraire et ouvrir";

/// The details of what is in an archive: the label and the value.
pub fn archive_fact() -> [String; 2] {
    ["Archive".into(), "lue sans extraire".into()]
}

/// The alert that is one sentence, `text`.
pub fn sentence(text: &str) -> Alert {
    Alert::new(text, "", "")
}

/// Why nothing goes into the file `name`: `« notes.txt » est un fichier, pas un dossier.`
pub fn not_a_folder(name: &str) -> String {
    format!("« {name} » est un fichier, pas un dossier.")
}

/// What the path line says inside an archive, in the place of the free space: `archive zip`, and
/// `archive rar, lecture seule` for one Hold does not change.
pub fn archive_label(kind: &str, editable: bool) -> String {
    match editable {
        true => format!("archive {kind}"),
        false => format!("archive {kind}, lecture seule"),
    }
}

/// What is refused in an archive Hold changes, besides its gestures (F5 into it, F7, F2, F8).
pub const NOT_IN_ARCHIVE: &str = "Pas dans une archive.";

/// The alert for a path typed in the path line (Ctrl L) that is not one.
pub fn invalid_path(typed: &str) -> Alert {
    Alert::new("Ce chemin n'est pas valide : ", typed, "")
}

/// Why a file did not open, as the opener tells the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenFailure {
    /// Windows says no program is associated with the file's type.
    NoAssociation,
    /// It comes from an archive, and what Windows was about to be given would run something.
    Program,
    /// Another failure, with Windows' own message.
    Os(String),
}

/// The alert for a file that did not open: `Impossible d'ouvrir rapport.pdf : <message>`.
pub fn open_failed(name: &str, failure: &OpenFailure) -> Alert {
    match failure {
        OpenFailure::NoAssociation => {
            Alert::new("Impossible d'ouvrir ", name, " : aucun programme associé.")
        }
        OpenFailure::Program => sentence(PROGRAM_NOT_RUN),
        OpenFailure::Os(message) => {
            Alert::new("Impossible d'ouvrir ", name, &format!(" : {message}"))
        }
    }
}

/// `Ce fichier n'existe plus : D:\a\f.txt`.
pub fn file_gone(path: &str) -> Alert {
    Alert::new("Ce fichier n'existe plus : ", path, "")
}

/// `f.txt est caché : affichez les fichiers cachés pour le voir.`
pub fn file_hidden(name: &str) -> Alert {
    Alert::new(
        "",
        name,
        " est caché : affichez les fichiers cachés pour le voir.",
    )
}

/// The alert for `cd` (or a folder typed alone) to a folder that is not there:
/// `Dossier introuvable : D:\Projets\nulle-part`.
pub fn folder_not_found(path: &str) -> Alert {
    Alert::new("Dossier introuvable : ", path, "")
}

/// The alert for a command Windows did not launch: `Impossible de lancer « setup.exe » : `
/// followed by Windows' message.
pub fn launch_failed(program: &str, message: &str) -> Alert {
    Alert::new(
        "Impossible de lancer « ",
        program,
        &format!(" » : {message}"),
    )
}

/// Ctrl Alt T through a bastion whose key path `ssh` would not read (a `%`, a quote…): no
/// terminal opens. Not « introuvable »: the file may be there.
pub fn terminal_bastion_key(name: &str) -> Alert {
    Alert::new(
        &format!(
            "Le terminal ne peut pas utiliser la clé du bastion {name} : son chemin contient un \
             caractère que ssh ne lit pas."
        ),
        "",
        "",
    )
}

/// The alert Ctrl Alt T gives, once a session, when the terminal chosen in Ligne de commande
/// is not there and another opens (spec lot 6, approved by the owner 2026-12-24):
/// `Terminal Windows est introuvable : PowerShell 7 s'ouvre dans la console Windows.
/// Paramètres › Ligne de commande pour choisir.` `missing` names what is not there, as the
/// lists do; `opened` is what opens.
pub fn terminal_fell_back(missing: &[String], opened: &crate::settings::Terminal) -> Alert {
    use crate::settings::TerminalHost;
    let (subject, verb) = match missing {
        [one] => (one.clone(), "est introuvable"),
        // (the host and the shell both gone)
        many => (many.join(" et "), "sont introuvables"),
    };
    let host = match opened.host {
        TerminalHost::Wt => "Terminal Windows",
        TerminalHost::Console => "la console Windows",
    };
    Alert::new(
        "",
        subject,
        &format!(
            " {verb} : {} s'ouvre dans {host}. Paramètres › Ligne de commande pour choisir.",
            crate::terminal::shell_name(opened)
        ),
    )
}

/// The alert for a rename Windows refused: `Impossible de renommer « a.txt » : ` and
/// Windows' message.
pub fn rename_failed(name: &str, message: &str) -> Alert {
    Alert::new(
        "Impossible de renommer « ",
        name,
        &format!(" » : {message}"),
    )
}

/// A rename on S3 that copied without deleting the old one (no `If-Match`: spec l.295,
/// design-ux 2026-12-28): « photo.jpg renommé en photo-2026.jpg · l'ancien est gardé sur
/// s3-compat. » (its « Supprimer l'ancien… » is not there yet: a known limit of v0.9.12).
pub fn renamed_old_kept(from: &str, to: &str, server: &str) -> Alert {
    Alert::new(
        "",
        from,
        &format!(" renommé en {to} · l'ancien est gardé sur {server}."),
    )
}

/// The alert for a folder or file not made (`md` refused, Windows' failure):
/// `Impossible de créer « … » : ` and the reason.
pub fn create_failed(name: &str, reason: &str) -> Alert {
    Alert::new("Impossible de créer « ", name, &format!(" » : {reason}"))
}

/// The alert for a paste of a folder into itself or one of its subfolders (Ctrl V):
/// `Impossible de copier « docs » dans lui-même.`, `déplacer` after a cut.
pub fn paste_into_itself(name: &str, cut: bool) -> Alert {
    let verb = if cut { "déplacer" } else { "copier" };
    Alert::new(
        &format!("Impossible de {verb} « "),
        name,
        " » dans lui-même.",
    )
}

/// The alert for paths, or `names`, the clipboard did not take (Ctrl Shift C, Ctrl Alt C):
/// `Le chemin n'a pas pu être copié.`
pub fn copy_text_failed(names: bool, count: usize) -> Alert {
    sentence(match (names, count > 1) {
        (false, false) => "Le chemin n'a pas pu être copié.",
        (false, true) => "Les chemins n'ont pas pu être copiés.",
        (true, false) => "Le nom n'a pas pu être copié.",
        (true, true) => "Les noms n'ont pas pu être copiés.",
    })
}

/// The alert for an undo that skipped items changed since: `Annulation incomplète : 2
/// éléments ont changé depuis.`
pub fn undo_incomplete(n: u32) -> Alert {
    let what = if n <= 1 {
        format!("{n} élément a changé depuis.")
    } else {
        format!("{} éléments ont changé depuis.", count_fr(u64::from(n)))
    };
    Alert::new("Annulation incomplète : ", "", &what)
}

/// A group's tip in the favourites menu: `Projets : 3 favoris` (`1 favori`).
pub fn favorites_tip(group: &str, count: usize) -> String {
    let word = if count == 1 { "favori" } else { "favoris" };
    format!("{group} : {count} {word}")
}

/// A count as the summary writes it: digits grouped by three with a no-break space
/// (`41 200`).
pub fn count_fr(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 * 2);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(NBSP);
        }
        out.push(c);
    }
    out
}

/// `n` and its noun, singular for 0 and 1 as French writes it (`1 dossier`, `6 dossiers`).
fn counted(n: u64, singular: &str, plural: &str) -> String {
    format!("{} {}", count_fr(n), if n <= 1 { singular } else { plural })
}

/// The summary under a listed folder: `6 dossiers · 8 fichiers, 316,8 Ko`.
pub fn summary(dirs: u64, files: u64, bytes: u64) -> String {
    format!(
        "{} · {}, {}",
        counted(dirs, "dossier", "dossiers"),
        counted(files, "fichier", "fichiers"),
        size_fr(bytes)
    )
}

/// The summary of a server's list: `5 partages sur nas`; of WSL's: `2 distributions Linux`.
pub fn summary_shares(shares: u64, server: &str, wsl: bool) -> String {
    match wsl {
        true => counted(shares, "distribution Linux", "distributions Linux"),
        false => format!("{} sur {server}", counted(shares, "partage", "partages")),
    }
}

/// The summary of a listed folder with marks: `3 marqués sur 14, 1,2 Mo · ` before the
/// summary without marks (`1 marqué sur 14`). `total` counts the entries shown, `..` left
/// out; `bytes` is what the marked entries weigh.
pub fn summary_marked(marked: u64, total: u64, bytes: u64, summary: &str) -> String {
    format!(
        "{} sur {}, {} · {summary}",
        counted(marked, "marqué", "marqués"),
        count_fr(total),
        size_fr(bytes)
    )
}

/// The summary of a list the quick filter narrows: `summary` (which counts what the list
/// shows), then ` · filtre « rap »`.
pub fn summary_filtered(summary: &str, text: &str) -> String {
    format!("{summary} · filtre « {text} »")
}

/// The summary of a folder inside an archive: `summary`, then ` · dans l'archive`.
pub fn summary_inside(summary: &str) -> String {
    format!("{summary} · dans l'archive")
}

/// The summary while a folder is read: `Lecture… 41 200 éléments`.
pub fn reading(received: u64) -> String {
    format!("Lecture… {}", counted(received, "élément", "éléments"))
}

/// The viewer's button that opens the file with its default program.
pub const OPEN: &str = "Ouvrir";

/// The editor's name when the settings give none.
pub const NOTEPAD: &str = "Bloc-notes";

/// What the quick view says of `..`.
pub const PARENT_FOLDER: &str = "Dossier parent";

/// Enter on the root's row: « D:\ est déjà la racine. »
pub fn already_the_root(root: &Path) -> String {
    format!("{} est déjà la racine.", root.display())
}

/// What a root is, for the quick view of its row: its kind, and that it is all of it.
pub fn root_facts(root: &Path) -> (&'static str, &'static str) {
    if crate::path::is_wsl(root) {
        ("Distribution Linux", "Toute la distribution")
    } else if root.to_string_lossy().starts_with(r"\\") {
        ("Partage", "Tout le partage")
    } else {
        ("Lecteur", "Tout le lecteur")
    }
}

/// The viewer's place among the files of the list: `9 / 32`.
pub fn position(at: u64, files: u64) -> String {
    format!("{} / {}", count_fr(at), count_fr(files))
}

/// The details of a file whose content is not on this computer: it is not read.
pub const ONLINE_ONLY: &str = "Ce fichier est en ligne seulement.";

/// The details of a PDF that needs a password.
pub const PDF_PROTECTED: &str = "Ce PDF est protégé par un mot de passe.";

/// A PDF Hold did not wait for any longer.
pub const PDF_TOO_SLOW: &str = "Ce PDF met trop de temps à s'ouvrir.";

/// A PDF not tried, because Windows is still busy with one Hold did not wait for.
pub const PDF_BLOCKED: &str = "Un autre PDF bloque l'aperçu des PDF pour le moment.";

/// What [`read_failed`] says of a fault of Hold's own, for which Windows has no message.
pub const INTERNAL_ERROR: &str = "erreur interne";

/// A PDF Hold does not open: past ten thousand pages.
pub const PDF_TOO_MANY_PAGES: &str = "Ce PDF a trop de pages pour l'aperçu.";

/// What a preview says of a file or folder Windows did not read: `Impossible de lire ce
/// fichier : ` and Windows' message.
pub fn read_failed(is_dir: bool, message: &str) -> String {
    let what = if is_dir { "dossier" } else { "fichier" };
    format!("Impossible de lire ce {what} : {message}")
}

/// The size of an image in the details, `8 192 × 4 572`: the label and the value.
pub fn dimensions_fact(width: u32, height: u32) -> [String; 2] {
    let side = |n: u32| count_fr(n.into());
    [
        "Dimensions".into(),
        format!("{} × {}", side(width), side(height)),
    ]
}

/// A video or a sound of an archive past what is unpacked to be played (decision 171), of `size`
/// bytes: `Trop gros pour l’aperçu dans une archive (2,1 Go).`
pub fn member_media_too_big(size: u64) -> String {
    format!(
        "Trop gros pour l’aperçu dans une archive ({}).",
        crate::format::size_short_fr(size)
    )
}

/// How many pages a PDF has, in the details.
pub fn pages_fact(pages: usize) -> [String; 2] {
    ["Pages".into(), count_fr(pages as u64)]
}

/// What a folder holds, in the details: `3 dossiers, 120 fichiers`.
pub fn folder_fact(folders: u64, files: u64) -> [String; 2] {
    [
        "Contenu".into(),
        format!(
            "{}, {}",
            counted(folders, "dossier", "dossiers"),
            counted(files, "fichier", "fichiers")
        ),
    ]
}

/// What the previews say of an archive, of the kind `kind` (`zip`, `tar.gz`):
/// `Archive zip, lue sans extraire : 3 dossiers, 120 fichiers`; `locked`: with a password.
pub fn archive_summary(kind: &str, folders: u64, files: u64, locked: bool) -> String {
    let [_, holds] = folder_fact(folders, files);
    let locked = if locked {
        ". Protégée par un mot de passe."
    } else {
        ""
    };
    format!("Archive {kind}, lue sans extraire : {holds}{locked}")
}

/// What an empty folder shows in the middle of the list.
pub const EMPTY_FOLDER: &str = "Ce dossier est vide.";

#[cfg(test)]
mod media_tests {
    use super::*;

    #[test]
    fn a_media_too_big_in_an_archive_says_its_size() {
        let size = 2_254_857_830; // 2,1 Go
        assert_eq!(
            member_media_too_big(size),
            "Trop gros pour l’aperçu dans une archive (2,1\u{a0}Go)."
        );
        assert_eq!(
            member_media_too_big(3 << 30),
            "Trop gros pour l’aperçu dans une archive (3\u{a0}Go)."
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_os(code: u32) -> String {
        format!("erreur {code}")
    }

    fn text(e: ListError, dir: &str) -> String {
        list_failed(e, Path::new(dir), &no_os).unwrap().text()
    }

    #[test]
    fn each_row_of_the_spec_table_has_its_sentence() {
        assert_eq!(
            text(ListError::AccessDenied, r"D:\System Volume Information"),
            r"Accès refusé : D:\System Volume Information"
        );
        assert_eq!(
            text(ListError::NotFound, r"D:\Projets\ancien"),
            r"Ce dossier n'existe plus : D:\Projets\ancien"
        );
        assert_eq!(text(ListError::NoMedia, r"E:\"), "Le lecteur E: est vide.");
        assert_eq!(
            text(ListError::NotReady, r"E:\photos"),
            "Le lecteur E: n'est pas prêt."
        );
        assert_eq!(
            text(ListError::ServerSilent, r"\\NAS\partage\x"),
            r"\\NAS\partage ne répond pas."
        );
        assert_eq!(
            text(ListError::NetworkPath, r"\\NAS\partage"),
            r"\\NAS\partage ne répond pas."
        );
        assert_eq!(
            invalid_path("Projets").text(),
            "Ce chemin n'est pas valide : Projets"
        );
        assert_eq!(
            open_failed("rapport.pdf", &OpenFailure::Os("Accès refusé.".into())).text(),
            "Impossible d'ouvrir rapport.pdf : Accès refusé."
        );
        assert_eq!(
            open_failed("a.exemple", &OpenFailure::Program).text(),
            PROGRAM_NOT_RUN
        );
        assert_eq!(
            open_failed("rapport.xyz", &OpenFailure::NoAssociation).text(),
            "Impossible d'ouvrir rapport.xyz : aucun programme associé."
        );
        assert!(list_failed(ListError::Cancelled, Path::new(r"C:\"), &no_os).is_none());
    }

    #[test]
    fn the_command_line_s_failures_have_the_spec_s_sentences() {
        assert_eq!(
            folder_not_found(r"D:\Projets\nulle-part").text(),
            r"Dossier introuvable : D:\Projets\nulle-part"
        );
        let a = launch_failed("setup.exe", "Le fichier spécifié est introuvable.");
        assert_eq!(
            a.text(),
            "Impossible de lancer « setup.exe » : Le fichier spécifié est introuvable."
        );
        assert_eq!(a.subject, "setup.exe");
    }

    #[test]
    fn the_path_is_apart_for_the_mono_font() {
        let a = list_failed(ListError::AccessDenied, Path::new(r"D:\x"), &no_os).unwrap();
        assert_eq!(
            (a.before.as_str(), a.subject.as_str(), a.after.as_str()),
            ("Accès refusé : ", r"D:\x", "")
        );
    }

    #[test]
    fn a_preview_s_details() {
        assert_eq!(
            dimensions_fact(8192, 4572),
            [
                "Dimensions".to_string(),
                format!("{} × {}", count_fr(8192), count_fr(4572))
            ]
        );
        assert_eq!(pages_fact(3)[1], "3");
        assert_eq!(folder_fact(1, 120)[1], "1 dossier, 120 fichiers");
        assert_eq!(folder_fact(0, 0)[1], "0 dossier, 0 fichier");
        assert_eq!(
            archive_summary("zip", 3, 120, false),
            "Archive zip, lue sans extraire : 3 dossiers, 120 fichiers"
        );
        assert_eq!(
            archive_summary("7z", 0, 1, true),
            "Archive 7z, lue sans extraire : 0 dossier, 1 fichier. Protégée par un mot de passe."
        );
        assert_eq!(
            read_failed(false, "Accès refusé."),
            "Impossible de lire ce fichier : Accès refusé."
        );
        assert_eq!(read_failed(true, "x"), "Impossible de lire ce dossier : x");
    }

    #[test]
    fn summaries_count_and_group_digits() {
        assert_eq!(
            summary(6, 8, 324_403),
            format!("6 dossiers · 8 fichiers, 316,8{NBSP}Ko")
        );
        assert_eq!(summary(1, 0, 0), format!("1 dossier · 0 fichier, 0{NBSP}o"));
        assert_eq!(reading(41_200), format!("Lecture… 41{NBSP}200 éléments"));
        assert_eq!(count_fr(1_234_567), format!("1{NBSP}234{NBSP}567"));
        assert_eq!(count_fr(999), "999");
    }

    #[test]
    fn the_marks_come_before_the_summary() {
        assert_eq!(
            summary_marked(3, 14, 1_258_291, &summary(6, 8, 324_403)),
            format!("3 marqués sur 14, 1,2{NBSP}Mo · 6 dossiers · 8 fichiers, 316,8{NBSP}Ko")
        );
        assert_eq!(
            summary_marked(1, 14, 0, "x"),
            format!("1 marqué sur 14, 0{NBSP}o · x")
        );
        assert_eq!(
            summary_marked(1_200, 41_200, 0, "x"),
            format!("1{NBSP}200 marqués sur 41{NBSP}200, 0{NBSP}o · x")
        );
    }
}

/// Under the field of « Copier » and « Déplacer »: the server named (a connection's name, or
/// an address's server without its folder) has no session open in a pane, and a copy needs it
/// (pilot-lead and design-ux, 2026-12-28, qitem-20261228114801-05979df3; the rule of SMB, spec
/// l.139): « Ouvrez d'abord vps-prod dans un volet pour y copier. », « … pour y déplacer. ».
pub fn dest_not_open(name: &str, moves: bool) -> String {
    let verb = if moves { "déplacer" } else { "copier" };
    format!("Ouvrez d'abord {name} dans un volet pour y {verb}.")
}

/// Under the field of « Copier » and « Déplacer »: several saved connections answer the
/// address typed, and none or several of them are open in a pane (design-ux, 2026-12-28):
/// « vps-prod et vps-preprod répondent à cette adresse : ouvrez celle que vous voulez dans un
/// volet, puis copiez. » (« puis déplacez. » for F6); beyond three, « et N autres ».
pub fn dest_choose(names: &[String], moves: bool) -> String {
    let verb = if moves { "déplacez" } else { "copiez" };
    let names = crate::remote::certificate::listed(names);
    format!(
        "{names} répondent à cette adresse : ouvrez celle que vous voulez dans un volet, puis {verb}."
    )
}
