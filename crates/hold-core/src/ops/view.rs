//! What the snapshot carries of the operations (the JSON contract with
//! `apps/hold/src/lib/snapshot.ts`): the copies window and its cards, the title bar's
//! indicator, the question asked (a conflict, the room), the operation window open (Copier,
//! Supprimer…), and the rename in the list.

use serde::{Deserialize, Serialize};

use super::pack::PackFormat;
use super::request::{Failure, OnConflict, OpId};

/// The copies window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OpsWindow {
    /// Not shown: nothing in it.
    #[default]
    Closed,
    /// The floating card, bottom right.
    Open,
    /// Tucked into the title bar: the indicator shows.
    Minimized,
}

/// Where a card's operation stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CardState {
    /// Under way.
    Running,
    /// Paused: « Reprendre » instead of « Pause ».
    Paused,
    /// In the queue.
    Waiting,
    /// Stopped on a question.
    Asking,
    /// Done: « fini ».
    Done,
    /// Cancelled.
    Cancelled,
    /// Ended with items not done, or nothing done: « erreurs », in coral.
    Errors,
}

/// A card of the copies window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpCard {
    /// The operation, for its buttons.
    pub id: OpId,
    /// One line, cut by the view: `rapport.pdf → E:\Sauvegarde`.
    pub title: String,
    /// Where it stands.
    pub state: CardState,
    /// 0 to 100, for the bar.
    pub percent: u8,
    /// The words at the right of the title: `62 %`, `en attente`, `fini`, `erreurs`.
    pub status: String,
    /// The line under the bar, in Geist Mono: `184 Mo/s · encore 0:41`, the wait reason, the
    /// result.
    pub detail: String,
    /// The items not done, for « Détails »: name, then Windows' message.
    pub errors: Vec<Failure>,
    /// It stays until « Fermer », which it shows: an error, the result of a test, or a card with
    /// an action.
    pub close: bool,
    /// The end line under the detail, plain text that wraps: what a copy with a server kept
    /// there, the files sent again from their start (design-ux, PR 9); `None` when there is none.
    pub end: Option<String>,
    /// Its buttons left of « Fermer », in this order: delete the sources kept, then the old files.
    pub actions: Vec<CardAction>,
}

/// A button of a finished card, which opens « Supprimer définitivement » with the limit of the
/// server (spec l.290, l.308).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardAction {
    /// What it deletes, for `op_delete_kept`.
    pub kind: KeptKind,
    /// « Supprimer les sources sur vps-prod… », « Supprimer les 12 anciens… ».
    pub label: String,
}

/// What a copy with a server left there for the person to delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeptKind {
    /// The sources a move copied and kept (decision 13).
    Sources,
    /// The old files a replacement put aside.
    Olds,
}

/// The title bar's indicator, while the copies window is tucked away.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Indicator {
    /// Of every operation under way together, 0 to 100.
    pub percent: u8,
    /// `62 %`.
    pub percent_text: String,
    /// The time left of them together (`0:41`), `en pause` when all are paused, `None` when
    /// it is not known.
    pub time: Option<String>,
    /// `+2` when operations wait.
    pub more: Option<String>,
    /// Its `aria-label` and tip: `Copies en cours : 62 %, 2 en attente`.
    pub label: String,
}

/// What « Remplacer » cannot promise on a server, for the conflict window: data only, the view
/// words it (spec, « Remplacer, publier, annuler »).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitView {
    /// `overwrites` (SFTP, FTP whose rename overwrites) or `noConditions` (S3 without
    /// `If-Match` nor versions).
    pub kind: crate::state::LimitKind,
    /// The connection's name, as the person gave it (`vps-prod`).
    pub server: String,
    /// A send back of F4: the window offers « Ne plus demander pour <nom> jusqu'à la fin de
    /// cette édition ».
    pub send_back: bool,
}

/// The question an operation waits on, one at a time, in the order they were asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum QuestionView {
    /// « Ce nom existe déjà ».
    #[serde(rename_all = "camelCase")]
    Conflict {
        /// The operation.
        op: OpId,
        /// Its place among those the operation asked about: an answer gives it back, and counts for it only.
        at: usize,
        /// `« rapport.pdf » existe déjà dans E:\Sauvegarde.`
        text: String,
        /// `Nouveau : 1,2 Mo · 20/12/2026 15:33`.
        new_line: String,
        /// `Existant : 1,1 Mo · 18/12/2026 09:41 · plus récent`.
        existing_line: String,
        /// « Remplacer » works: not between a file and a folder.
        can_replace: bool,
        /// The tip of « Remplacer » greyed.
        replace_tip: Option<String>,
        /// The name « Garder les deux » gives, and « Renommer… »'s field.
        free_name: String,
        /// `Faire de même pour les 11 autres conflits`; `None` for the last one.
        for_rest: Option<String>,
        /// A name typed in « Renommer… » refused, under the field.
        refusal: Option<String>,
        /// What « Remplacer » cannot promise on the destination's server: the window says it
        /// in place of the line under the choice, and « Remplacer » asks to be confirmed.
        /// `None` where it can (the disk, SMB, a server that refuses to overwrite).
        limit: Option<LimitView>,
    },
    /// « Pas assez de place ».
    #[serde(rename_all = "camelCase")]
    Room {
        /// The operation.
        op: OpId,
        /// `Il faut 12,4 Go sur E: ; 3,1 Go sont libres.`
        text: String,
    },
    /// « Renvoyer nginx.conf → vps-prod » (F4 on a server's file, PR 8b1; texts of design-ux,
    /// 2026-12-27): the file may have changed on the server since it was received or last sent.
    /// Buttons: `replace`, « Garder les deux » (`free_name`), « Annuler », the default (Enter and
    /// Escape): nothing is sent, and the next save asks again.
    #[serde(rename_all = "camelCase")]
    SendBack {
        /// The operation, which waits.
        op: OpId,
        /// Why it asks.
        why: crate::ops::SendBackQuestion,
        /// `Renvoyer nginx.conf → vps-prod` (the name is cut in its middle by the view).
        title: String,
        /// `nginx.conf a changé sur vps-prod depuis que vous l'avez ouvert.`, or `Hold ne peut
        /// pas savoir si nginx.conf a changé sur vps-prod.`
        text: String,
        /// In secondary ink, when Hold cannot know: `Le fichier fait plus de 16 Mo et vps-prod
        /// n'en donne pas d'empreinte : Hold le demande à chaque renvoi.`
        note: Option<String>,
        /// « Remplacer quand même » (it changed), « Remplacer » (Hold cannot know).
        replace: String,
        /// The name « Garder les deux » sends it under: `nginx (2).conf`.
        free_name: String,
    },
    /// « Remplacer sur ovh-perso » (spec l.311, l.314; maquette `remplacer-sans-condition`):
    /// « Remplacer » toward a server that cannot promise it (FTP or SFTP whose rename overwrites,
    /// S3 without `If-Match` nor versions), asked once for the files of a copy before any is
    /// written. Buttons: `replace`, « Garder les deux » when `keep_both`, « Annuler », the
    /// default. Answered with `answer_replace_confirm(op, choice, dont_ask)`.
    #[serde(rename_all = "camelCase")]
    ReplaceConfirm {
        /// The operation, which waits.
        op: OpId,
        /// `Remplacer sur ovh-perso`, `Remplacer 3 fichiers sur ovh-perso`.
        title: String,
        /// The spec's sentence (l.311 or l.314).
        text: String,
        /// One file: `index.php · 18,6 Ko · du 22/12/2026 à 18:40`; several: their names, 5 at
        /// most when there are more than 6.
        files: Vec<String>,
        /// `et 7 autres`, past the files shown.
        more: Option<String>,
        /// `Remplacer`, `Remplacer les 3`.
        replace: String,
        /// « Garder les deux » is offered: not for a send back of F4.
        keep_both: bool,
        /// A send back of F4: the box `Ne plus demander pour index.php jusqu'à la fin de cette
        /// édition`, unticked.
        ask: Option<String>,
    },
    /// « Données annexes perdues », before a move.
    #[serde(rename_all = "camelCase")]
    Streams {
        /// The operation.
        op: OpId,
        /// [`streams_text`](super::messages::streams_text).
        text: String,
    },
    /// « Abandonner les modifications de nginx.conf ? » or « Supprimer ce dossier d'édition ? »
    /// (« Modifications non renvoyées », PR 8b2; texts of design-ux): the window « Supprimer
    /// définitivement »'s, with « Annuler », the default, and `confirm` in red. Answered with
    /// `answer_unsent_abandon(id, confirmed)`.
    #[serde(rename_all = "camelCase")]
    UnsentAbandon {
        /// The item of `unsent`.
        id: String,
        /// `Abandonner les modifications de nginx.conf ?`.
        title: String,
        /// `La copie modifiée va à la corbeille ; sftp://vps-prod/etc/nginx/nginx.conf ne change
        /// pas.`
        text: String,
        /// The address in `text`, in Geist Mono; `None` when there is none.
        mono: Option<String>,
        /// `Abandonner`, `Supprimer`.
        confirm: String,
    },
    /// « Supprimer définitivement », which an agent asks: nothing is deleted before the answer.
    #[serde(rename_all = "camelCase")]
    Delete {
        /// The operation it will be.
        op: OpId,
        /// How many items.
        count: u32,
        /// Each of them.
        items: Vec<ApprovalItem>,
    },
    /// A synchronisation, which an agent asks: nothing changes before the answer.
    AgentSync(SyncAskView),
}

/// The question of a synchronisation an agent asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncAskView {
    /// The operation it will be.
    pub op: OpId,
    /// The left folder, whole.
    pub left: String,
    /// The right folder, whole.
    pub right: String,
    /// What it would do, one line each.
    pub parts: Vec<SyncAskPart>,
    /// What would be lost for good, a sentence a drive.
    pub erased: Vec<String>,
    /// It can be undone.
    pub undoable: bool,
}

/// One thing a synchronisation would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncAskPart {
    /// `Copier vers la droite`.
    pub label: String,
    /// `128 fichiers, 2,1 Go`.
    pub what: String,
    /// The items: all of those replaced or thrown away, the first of those copied.
    pub items: Vec<ApprovalItem>,
    /// How many more there are.
    pub more: u32,
    /// These are replaced or thrown away: they show at once.
    pub lost: bool,
}

/// An item of what an agent asks the person to allow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalItem {
    /// Its whole path, what could disguise it written out ([`crate::plain::exact`]).
    pub path: String,
    /// It is a folder: all it holds goes too.
    pub folder: bool,
}

/// What the copies window, its indicator and Ctrl Z show.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsView {
    /// Open, tucked away or closed.
    pub window: OpsWindow,
    /// `Copies · 1 sur 3`.
    pub header: String,
    /// The cards: under way, asking, ended (4 s, or until « Fermer » for errors).
    pub cards: Vec<OpCard>,
    /// The waiting operations, under « File d'attente (2) ».
    pub waiting: Vec<OpCard>,
    /// `File d'attente (2)`; `None` when nothing waits.
    pub waiting_button: Option<String>,
    /// The title bar's indicator: only while the window is tucked away.
    pub indicator: Option<Indicator>,
    /// The question asked.
    pub question: Option<QuestionView>,
    /// The name of the agent whose question it is; `None` for the person's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_by: Option<String>,
    /// What that agent does and stopped on it, after its name: `copie 12 fichiers vers
    /// E:\Sauvegarde`; `None` for a permanent deletion, which has not begun.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_for: Option<String>,
    /// Ctrl Z does something.
    pub can_undo: bool,
    /// Ctrl Y does something.
    pub can_redo: bool,
    /// The copies cut by a stop of Hold, each with « Reprendre » and « Abandonner » (lot 8,
    /// PR 12); empty when none is.
    pub cut: Vec<CutCard>,
    /// The band above them: `Hold s’est arrêté pendant ces copies. …`; `None` when `cut` is
    /// empty.
    pub cut_note: Option<String>,
}

/// A copy cut by a stop of Hold: its id for « Reprendre » and « Abandonner ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CutId(pub u64);

/// The card of a copy cut by a stop of Hold (lot 8, PR 12; its view comes with PR 13).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CutCard {
    /// For `cut_resume` and `cut_discard`.
    pub id: CutId,
    /// `1 248 fichiers → E:\Sauvegarde\Photos`, `Déplacer 3 éléments → F:\Archives`.
    pub title: String,
    /// `coupée`.
    pub status: String,
    /// 0 to 100: the files done of the files planned.
    pub percent: u8,
    /// `812 sur 1 248 fichiers · coupée le 25/12 à 10:58`.
    pub detail: String,
    /// `F: n’est pas branché : branchez-le pour reprendre.` (decision 128); `None` when its
    /// drives are there, or not known yet.
    pub missing: Option<String>,
    /// « Reprendre » greyed, with this tip: `F: n’est pas branché`; `None` when it can resume.
    pub resume_off: Option<String>,
    /// Why its last « Reprendre » did nothing, the card having come back (decision 138):
    /// `E:\Photos est introuvable : rien n’a été repris, la copie reste coupée.`; `None` when it
    /// was not resumed.
    pub refused: Option<String>,
}

/// Which window is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DialogKind {
    /// F5.
    Copy,
    /// F6.
    Move,
    /// Shift F5 on one entry.
    Duplicate,
    /// F7.
    NewFolder,
    /// Shift F4.
    NewFile,
    /// F8, Delete: to the recycle bin.
    Recycle,
    /// Shift Delete, or what the bin does not take.
    Delete,
    /// « Des copies sont en cours », quitting.
    Quit,
    /// « Mot de passe » of an archive.
    Password,
    /// « Se connecter à nas ».
    Account,
    /// Alt F5: « Compresser ».
    Compress,
    /// Alt F9: « Extraire ».
    Unpack,
}

/// A text field of an operation window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldView {
    /// What it holds when it opens.
    pub value: String,
    /// What is selected, in UTF-16 units: `[start, end]`.
    pub select: [u32; 2],
}

/// The fields of the « Se connecter à nas » window. The password is never in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    /// The user, as last typed for this server.
    pub user: String,
    /// « Retenir dans le Gestionnaire d'identification de Windows ».
    pub remember: bool,
    /// Windows is connected to the server with another account
    /// (`ERROR_SESSION_CREDENTIAL_CONFLICT`): the window's text and buttons say which.
    pub conflict: Option<AccountConflict>,
}

/// Who holds the other account Windows is connected to a server with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AccountConflict {
    /// Hold, with `user` (`DEV\autre`): « Fermer cet accès et réessayer ».
    Hold {
        /// The account Hold connected with.
        user: String,
    },
    /// Another program, Explorer or a network drive: « Ouvrir avec le compte déjà connecté ».
    Other {
        /// The drive on that server (`Z:`), when Windows names one.
        drive: Option<String>,
    },
}

/// A format of the « Compresser » window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatView {
    /// The format, for `dialog_format`.
    pub format: PackFormat,
    /// As it is shown: `tar.gz`.
    pub label: String,
}

/// The operation window open: the prototype's 460 px window, its texts given here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DialogView {
    /// Which one.
    pub kind: DialogKind,
    /// `Copier`, `Supprimer définitivement`.
    pub title: String,
    /// `Copier « rapport.pdf » vers :`.
    pub text: String,
    /// The field, for Copy, Move, Duplicate, the new items and a password.
    pub field: Option<FieldView>,
    /// The field is a password's: masked, always empty here, sent with its own command.
    pub secret: bool,
    /// The fields of « Se connecter à nas », sent with their own command; `None` in the others.
    pub account: Option<AccountView>,
    /// What was asked is being looked at, the window waiting for the answer: `Vérification…`.
    pub busy: Option<String>,
    /// « Si un fichier existe », for Copy, Move and Unpack: `ask` when it opens.
    pub on_conflict: Option<OnConflict>,
    /// The formats of the « Compresser » window, in order; empty in the others.
    pub formats: Vec<FormatView>,
    /// The one chosen: the extension of `field` is its own.
    pub format: Option<PackFormat>,
    /// Why the last « Copier » was refused, under the field in coral.
    pub refusal: Option<String>,
    /// The main button: `Copier`, `Corbeille`, `Supprimer`, `Quitter quand même`.
    pub button: String,
    /// The other button, at its left: `Annuler`, or `Continuer les copies`.
    pub cancel: String,
    /// The main button is the red « Supprimer ».
    pub danger: bool,
    /// A note under the text: what the recycle bin does not take; for Unpack, which archives get a
    /// folder.
    pub note: Option<String>,
    /// The names the note is about.
    pub names: Vec<String>,
    /// Copy or Move to a server: what « Remplacer » cannot promise there, the same data as a
    /// conflict's (`null` elsewhere, and on a server whose rename refuses a name taken).
    pub limit: Option<LimitView>,
    /// Copy or Move from a flat view: where each file goes and « Garder les sous-dossiers »;
    /// `null` in the others.
    pub flat: Option<super::flat_copy::FlatCopyView>,
    /// The window's own number, the same as long as it is open.
    pub id: u64,
    /// What the window says, as a number: sent back with its main button, which counts only
    /// for the window the view showed.
    pub shown: u64,
}

/// The entry being renamed in the list (Shift F6): its Name cell is a field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameView {
    /// Its row.
    pub row: u32,
    /// Its whole name.
    pub value: String,
    /// The stem selected (the whole name of a folder), in UTF-16 units.
    pub select: [u32; 2],
    /// The bubble under the field: why the name typed is refused.
    pub refusal: Option<String>,
}
