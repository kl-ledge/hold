//! The operations in the state (lot 3): the window asked for (Copier, Supprimer…), the
//! rename in the list, the operations and their queue, the copies window and its indicator,
//! the questions, undo and redo. Nothing here touches the disk: an operation started is an
//! [`OpJob`] the engine carries out; what it reports comes back through
//! [`Core::on_op_lanes`], [`Core::on_op_progress`], [`Core::on_op_conflicts`],
//! [`Core::on_op_room`], [`Core::on_op_streams`] and [`Core::on_op_done`]. Its results reach the lists through the
//! watch (task 3): nothing is listed again here.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use super::AgentSync;
use super::agents::{AgentEnd, AgentId, AgentOpState};
use super::archives::Out;
use super::passwords::Waiting;
use super::tab::Target;
use super::{Core, Effects, OpenJob};
use crate::archive::ArchivePlace;
use crate::archive::opens_on_enter;
use crate::format::datetime_fr;
use crate::keymap::Action;
use crate::listing::TabId;
use crate::messages as alerts;
use crate::ops::agent_words::{self, Said};
use crate::ops::check;
use crate::ops::dest;
use crate::ops::flat_copy::{FlatCopyView, FromFlat};
use crate::ops::messages as words;
use crate::ops::names::{self, NameRefusal};
use crate::ops::pace::{self, CardIn, SpeedMeter, Stage};
use crate::ops::pack::{self, PackFormat};
use crate::ops::queue::{Lanes, Queue};
use crate::ops::undo::{History, Record, inverse};
use crate::ops::view::{
    ApprovalItem, CardAction, CardState, DialogKind, DialogView, FieldView, FormatView, Indicator,
    KeptKind, LimitView, OpCard, OpsView, OpsWindow, QuestionView, SyncAskView,
};
use crate::ops::{
    About, ArchiveEdit, Done, Failure, Mode, OnConflict, OpId, Outcome, Progress, Resolve,
    SendBackQuestion, Source, Stamp, Step, Work,
};
use crate::path;
use crate::plain;
use crate::remote::RemoteLocation;
use crate::update::UpdateView;

/// An operation to carry out: `short` ones start at once on a worker (a rename, a creation, a
/// move on one volume); the others wait for their lanes ([`Core::on_op_lanes`]) and start
/// when [`Effects::op_run`] names them.
#[derive(Debug, Clone, PartialEq)]
pub struct OpJob {
    /// The operation.
    pub id: OpId,
    /// What to do.
    pub work: Work,
    /// It starts now, outside the queue.
    pub short: bool,
    /// An agent's: nothing it does may open a window.
    pub quiet: bool,
}

/// Who asked for an operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    /// The person, from this tab: where its alerts go.
    Person(TabId),
    /// An agent: it has no tab, no window, and no place in the person's history.
    Agent(AgentId),
}

/// What a button or a key does to an operation under way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpControl {
    /// Stop between two chunks; it keeps its lanes.
    Pause,
    /// Carry on.
    Resume,
    /// Stop: what is done stays.
    Cancel,
}

/// The buttons of « Renvoyer nginx.conf → vps-prod » that send (« Annuler » is none).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SendBackChoice {
    /// « Remplacer quand même », « Remplacer »: the file there is put aside, and kept.
    Replace,
    /// « Garder les deux »: sent under the free name the question showed.
    KeepBoth,
}

/// « Pas assez de place »'s buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoomChoice {
    /// « Copier quand même ».
    Anyway,
    /// « Réessayer »: the room is looked at again.
    Retry,
}

/// The answer an operation's thread waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpAnswer {
    /// Every conflict answered, by the path of the file that existed.
    Conflicts(Vec<(PathBuf, Resolve)>),
    /// The room question answered.
    Room(RoomChoice),
    /// « Renvoyer nginx.conf → vps-prod » answered: « Remplacer quand même » or « Remplacer »
    /// ([`Resolve::Replace`]), « Garder les deux » ([`Resolve::KeepBoth`]); `None` is « Annuler ».
    SendBack(Option<Resolve>),
    /// « Déplacer quand même », without the files' extra data.
    Streams,
    /// « Remplacer sur … » answered: « Remplacer » (`keep_both` false) or « Garder les deux »;
    /// `dont_ask`, the box of a send back of F4. « Annuler » cancels the operation.
    ReplaceConfirm {
        /// « Garder les deux ».
        keep_both: bool,
        /// « Ne plus demander pour … jusqu'à la fin de cette édition ».
        dont_ask: bool,
    },
}

/// What « Remplacer sur … » asks about (spec l.311, l.314): the files a copy would replace on a
/// server that cannot promise it, asked once before any of them is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceAsk {
    /// Why it cannot promise.
    pub kind: LimitKind,
    /// The server: the connection of the destination.
    pub connection: crate::remote::ConnectionId,
    /// The files there that would be replaced, in the copy's order: their name, size and date.
    pub files: Vec<(String, u64, i64)>,
    /// A send back of F4: no « Garder les deux », and the box « Ne plus demander … ».
    pub send_back: bool,
}

/// A button of « Remplacer sur … » (`"replace"`, `"keepBoth"`); `None` is « Annuler ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReplaceChoice {
    /// « Remplacer », « Remplacer les 3 ».
    Replace,
    /// « Garder les deux ».
    KeepBoth,
}

/// A button of the conflict window (`"skip"`, `{"rename": "neuf.pdf"}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictChoice {
    /// « Remplacer ».
    Replace,
    /// « Ignorer ».
    Skip,
    /// « Garder les deux ».
    KeepBoth,
    /// « Renommer… », the name typed.
    Rename(String),
    /// « Annuler la copie », or Escape.
    Cancel,
}

/// What a file of a conflict is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    /// Its size.
    pub size: u64,
    /// Its date, in milliseconds since 1970 (UTC).
    pub modified_ms: i64,
}

/// A name a copy meets at its destination, as the engine plans it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The file copied; of an archive, its path there after the archive's.
    pub source: PathBuf,
    /// The name.
    pub name: String,
    /// The folder where it exists.
    pub folder: PathBuf,
    /// The file copied.
    pub new: Facts,
    /// The file there.
    pub existing: Facts,
    /// The same with its number, by which a redo knows whether it is still it.
    pub there: Stamp,
    /// A file against a folder, or the other way: « Remplacer » is greyed.
    pub mismatched: bool,
    /// The name « Garder les deux » would give (`rapport (2).pdf`).
    pub free_name: String,
    /// What « Remplacer » cannot promise at a server's destination; `None` where it can.
    pub limit: Option<ReplaceLimit>,
}

/// What « Remplacer » cannot promise on the server of a copy's destination (spec, « Remplacer,
/// publier, annuler »): data only, the view words it. « Remplacer » is then confirmed for each
/// copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplaceLimit {
    /// Why.
    pub kind: LimitKind,
    /// The server: the connection of the destination.
    pub connection: crate::remote::ConnectionId,
    /// The copy is a send back of F4 (« Renvoyer »): the window offers « Ne plus demander pour
    /// <nom> jusqu'à la fin de cette édition ».
    pub send_back: bool,
}

/// Why « Remplacer » cannot promise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LimitKind {
    /// SFTP or FTP whose rename overwrites a name taken: an entry made under the name by someone
    /// else during the send could be overwritten (spec l.311).
    Overwrites,
    /// S3 that neither replaces on condition (`If-Match`) nor keeps versions: a change made to
    /// the file between the question and the end of the send is lost (spec l.314).
    NoConditions,
}

/// Ask what the recycle bin refuses of `paths` (a network drive, a USB key, an item larger
/// than the bin), while the Delete window opens; the answer comes back through
/// [`Core::on_bin_check`] with `check`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinCheckJob {
    /// The window's check: a later window makes it late.
    pub check: u64,
    /// The items.
    pub paths: Vec<PathBuf>,
}

/// Whether an operation asked in the Copy or Move window may go to its destination: not into an
/// archive, nor through a file. The answer comes back through [`Core::on_dest_check`] with
/// `check`, the window staying open until then.
#[derive(Debug, Clone, PartialEq)]
pub struct DestCheckJob {
    /// The press on the window's button: a later one makes it late.
    pub check: u64,
    /// The operation asked.
    pub work: Work,
}

/// Whether a name typed in the rename field of a results tab is taken in its result's folder,
/// which the tab does not list. The answer comes back through [`Core::on_rename_check`] with
/// `tab` and `check`, the field staying open until then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameCheckJob {
    /// The tab of the field.
    pub tab: TabId,
    /// The commit of the field: a later one, or the field closing, makes it late.
    pub check: u64,
    /// The path the result would get. Taken when a file or folder of that name exists there,
    /// names compared without case as Windows does.
    pub to: PathBuf,
}

/// Why an operation cannot go to the destination asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestRefused {
    /// The sentence, for the window.
    pub text: String,
    /// The archive the destination is, or goes through; `None` when it is something else.
    pub archive: Option<PathBuf>,
}

/// Where an operation came from, for the history when it ends.
#[derive(Debug, Clone)]
pub(super) enum Origin {
    /// Asked: it can be undone once done.
    New,
    /// The undo of this record: it can be redone once done.
    Undo(Box<Record>),
    /// The redo of this record: it can be undone again, what could be redone kept. With what
    /// gives it back ([`History::give_back_redo`]).
    Redo(Box<Record>, u64),
    /// An agent's: what it did is kept with the agents' operations, never in the history. The one
    /// it undoes, for an undo.
    Agent {
        /// The operation undone.
        undoes: Option<OpId>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpState {
    /// In the queue (its lanes not known yet, or busy).
    Waiting,
    Running,
    Paused,
    Ended(pace::Outcome),
}

/// An operation to add to the list.
struct NewOp {
    id: OpId,
    work: Work,
    title: String,
    asker: Asker,
    origin: Origin,
    queued: bool,
}

#[derive(Debug, Clone)]
struct Op {
    id: OpId,
    work: Work,
    title: String,
    origin: Origin,
    asker: Asker,
    state: OpState,
    started: Option<Instant>,
    ended: Option<Instant>,
    progress: Progress,
    meter: SpeedMeter,
    failures: Vec<Failure>,
    fatal: Option<String>,
    /// How many conflicts it asked about, question after question.
    conflicts: usize,
    /// Links left out, of an archive or of what is compressed.
    links: u64,
    /// Its question answered, for its thread, which gets it once its disks are free again.
    answer: Option<OpAnswer>,
    /// What its card says once all went well, when that is more than its title.
    result: Option<String>,
    /// What a copy with a server checked, kept there and sent again (the engine's `Outcome`).
    server: ServerEnd,
    /// « File d'attente »: behind the queue.
    queued: bool,
    /// « Fermer » on its error card.
    dismissed: bool,
    /// A paste of a cut: the clipboard is emptied once it is done, as Explorer does.
    clear_clip: bool,
    /// The stage its card had at the last tick: a change to a question or an error reopens
    /// the window.
    seen: Stage,
}

impl Op {
    fn secs(&self, now: Instant) -> f64 {
        self.started
            .map_or(0.0, |s| now.saturating_duration_since(s).as_secs_f64())
    }

    fn stage(&self, now: Instant, asking: bool) -> Stage {
        let ms = |a: Instant, b: Instant| b.saturating_duration_since(a).as_millis() as u64;
        let (outcome, ran, since_end) = match (self.state, self.started, self.ended) {
            (OpState::Waiting, ..) => return Stage::Hidden,
            (OpState::Ended(o), Some(s), Some(e)) => (Some(o), ms(s, e), ms(e, now)),
            (OpState::Ended(o), None, Some(e)) => (Some(o), 0, ms(e, now)),
            (_, Some(s), _) => (None, ms(s, now), 0),
            _ => (None, 0, 0),
        };
        pace::card_stage(&CardIn {
            outcome,
            // (what was left out is told, however short it was)
            ran_ms: if self.links > 0 {
                ran.max(pace::CARD_APPEAR_MS)
            } else {
                ran
            },
            since_end_ms: since_end,
            asking,
            dismissed: self.dismissed,
            stays: self.stays(),
        })
    }

    fn running(&self) -> bool {
        matches!(self.state, OpState::Running | OpState::Paused)
    }

    fn ended(&self) -> bool {
        matches!(self.state, OpState::Ended(_))
    }

    /// The person's: the copies window and its keys are for those only.
    fn persons(&self) -> bool {
        match self.asker {
            Asker::Person(_) => true,
            Asker::Agent(_) => false,
        }
    }

    /// How far it is, 0 to 100.
    fn percent(&self) -> u8 {
        match (self.state, self.progress.verifying) {
            (OpState::Ended(pace::Outcome::Done), _) => 100,
            // (the check counts again from 0)
            (_, Some(v)) => (v.min(1000) / 10) as u8,
            _ => (self.progress.fraction() * 100.0).floor() as u8,
        }
    }

    /// Its card stays until « Fermer » even when all went well: a test, and a copy or move
    /// with a server that kept its sources there, whose card carries « Supprimer les sources… »
    /// (spec l.290; recette S3 5.12: a short F6 never showed it, a longer one lost it after 4 s).
    /// Old files a replacement kept do not hold it: they have their section in Paramètres (lead).
    fn stays(&self) -> bool {
        match self.work {
            Work::Check { .. } => true,
            Work::Transfer { .. } => !self.server.kept_sources.is_empty(),
            _ => false,
        }
    }

    /// Counted by bytes, or by items (a deletion).
    fn by_items(&self) -> bool {
        matches!(self.work, Work::Recycle { .. } | Work::Delete { .. })
    }
}

/// The end of a copy or move with a server, for its card (PR 9).
#[derive(Debug, Clone, Default)]
pub(super) struct ServerEnd {
    pub(super) verified: bool,
    pub(super) kept_sources: Vec<PathBuf>,
    pub(super) kept_old: Vec<PathBuf>,
    pub(super) restarted: u64,
}

#[derive(Debug, Clone)]
enum Question {
    Conflicts {
        op: OpId,
        /// How many the operation asked about before these.
        before: usize,
        list: Vec<Conflict>,
        answers: Vec<Option<Resolve>>,
        refusal: Option<String>,
    },
    Room {
        op: OpId,
        text: String,
    },
    /// « Renvoyer nginx.conf → vps-prod »: the file may have changed on the server.
    SendBack {
        op: OpId,
        question: SendBackQuestion,
        /// The file, `<sftp c1>/…`.
        file: PathBuf,
        /// The name « Garder les deux » sends it under, free on the server.
        free_name: String,
    },
    /// The person's move, which would lose extra data of files (an agent's is refused).
    Streams {
        op: OpId,
        text: String,
    },
    /// « Remplacer sur … », its words made once.
    ReplaceConfirm {
        op: OpId,
        view: Box<QuestionView>,
    },
    /// An agent's permanent deletion or synchronisation, to allow: no operation yet. What it would do
    /// is here and nowhere else until then, so that it is what was shown.
    Approval {
        op: OpId,
        work: Work,
        /// `Supprimer définitivement 102 éléments`.
        title: String,
        /// What is shown of each item, made once: the snapshot has them all.
        items: Vec<ApprovalItem>,
        /// What a synchronisation shows, instead of `items`.
        sync: Option<Box<SyncAskView>>,
    },
}

impl Question {
    fn op(&self) -> OpId {
        match self {
            Question::Conflicts { op, .. }
            | Question::Room { op, .. }
            | Question::SendBack { op, .. }
            | Question::Streams { op, .. }
            | Question::ReplaceConfirm { op, .. }
            | Question::Approval { op, .. } => *op,
        }
    }
}

/// An operation window open, with what it acts on.
#[derive(Debug, Clone)]
struct Dialog {
    kind: DialogKind,
    tab: TabId,
    base: PathBuf,
    sources: Vec<Source>,
    /// The sources are in an archive: what comes out of it.
    out: Option<Out>,
    /// The window changes this archive Hold can change, in this folder of it (lot 8): F7, F8 in
    /// it; F5 into it from the other pane.
    into: Option<ArchivePlace>,
    field: Option<FieldView>,
    /// « Compresser »'s.
    format: Option<PackFormat>,
    /// Copy or Move from a flat view: the folder it started from, and what the window adds.
    flat: Option<(PathBuf, FlatCopyView)>,
    refusal: Option<String>,
    /// The window's number when it opened, which the Delete window's check of the recycle bin
    /// has too, and what that refuses (`None` until known).
    check: u64,
    refused: Option<Vec<PathBuf>>,
    /// The operation asked, while its destination is looked at.
    asked: Option<Asked>,
    /// What the window says, as a number that changes when that changes (the bin's answer
    /// turning items to a permanent deletion): its main button counts only for what the view
    /// showed ([`DialogView::shown`]).
    shown: u64,
    /// Not shown: F8 to the bin without asking (`delete.confirmRecycle` off). It goes as soon
    /// as the bin takes everything; the window shows when the bin refuses an item.
    quiet: bool,
    /// [`DialogKind::Quit`]'s: it asks for the update that is ready, and not to quit.
    update: bool,
    /// The server's limit under the text, for the deletion of what a copy kept there (PR 8b3).
    limit: Option<String>,
}

/// An operation asked in the Copy or Move window, which waits for its [`DestCheckJob`].
#[derive(Debug, Clone)]
struct Asked {
    check: u64,
    work: Work,
    queued: bool,
}

/// The operations' part of the state.
#[derive(Debug, Default)]
pub(crate) struct Ops {
    next_id: u64,
    next_check: u64,
    list: Vec<Op>,
    queue: Queue,
    pub(super) window: OpsWindow,
    questions: VecDeque<Question>,
    /// The agent's operation whose question the person opened (« Répondre »).
    opened: Option<OpId>,
    history: History,
    dialog: Option<Dialog>,
    /// Operations that wait for their archive's password.
    held: Vec<Held>,
    /// The copies an earlier Hold left cut off (lot 8), and the last id given one.
    pub(super) cut: Vec<super::cut::Cut>,
    pub(super) next_cut: u64,
    /// The cut copies' cards show although [`super::cut::SHOW_CUT_COPIES`] is off: for the
    /// snapshot's fixture only ([`Core::show_cut_copies`]).
    pub(super) cut_shown: bool,
    /// The cut copies resumed, until their operation ends: one that did not happen comes back.
    pub(super) resuming: Vec<super::cut::Cut>,
    /// A Ctrl Z that deletes on a server, which has no recycle bin: the « Supprimer
    /// définitivement » window it opened (its number), the operation undone, and what each item
    /// was left as. The window closed without it, the operation can be undone again.
    undo_delete: Option<UndoDelete>,
    /// The files of servers being changed with F4, each sent back at its saves.
    pub(super) editing: Vec<super::editing::Editing>,
    /// The question at closing, while it is asked (PR 8b3).
    pub(super) closing: Option<super::closing::Closing>,
    /// Every copy of it answered: the next [`Core::quit`] goes past it.
    pub(super) closing_answered: bool,
    /// The view shows the question at closing (PR 9): until then it is not asked.
    pub(super) close_unsent_shown: bool,
    /// The editions an earlier Hold kept, and the window « Modifications non renvoyées ».
    pub(super) unsent: super::unsent::UnsentState,
}

impl Ops {
    /// What the open Copy, Move or Compress window's destination field holds, if one is open.
    pub(super) fn dialog_target(&self) -> Option<&str> {
        self.dialog
            .as_ref()?
            .field
            .as_ref()
            .map(|f| f.value.as_str())
    }
}

/// A Ctrl Z waiting for the « Supprimer définitivement » window (sources distantes).
#[derive(Debug)]
struct UndoDelete {
    check: u64,
    record: Box<Record>,
    /// All the undo's steps, those the window asks about with the others: none runs before
    /// it is confirmed.
    steps: Vec<Step>,
}

/// An operation that did nothing, for want of its archive's password: to start again as it was.
#[derive(Debug, Clone)]
struct Held {
    id: OpId,
    work: Work,
    /// Always the person: an agent's fails instead.
    asker: Asker,
    origin: Origin,
    queued: bool,
    /// The paste of a cut: the clipboard is emptied once it is done, under its new id
    /// (review-qa, PR 3).
    clear_clip: bool,
}

/// The clock the operations' times are read on: [`Instant::now`], or a test's.
#[derive(Clone)]
pub(crate) struct Clock(pub Arc<dyn Fn() -> Instant + Send + Sync>);

impl std::fmt::Debug for Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Clock")
    }
}

impl Core {
    /// Sets the clock the operations read their times on (a test's own).
    pub fn set_clock(&mut self, clock: Arc<dyn Fn() -> Instant + Send + Sync>) {
        self.clock = Clock(clock);
    }

    pub(super) fn now(&self) -> Instant {
        (self.clock.0)()
    }

    /// The entries an operation of tab `t` of pane `p` acts on: the marked ones the list shows
    /// (those the quick filter hides do not count), else the one under the cursor; never `..`.
    pub(crate) fn selection(&self, p: usize, t: usize) -> Vec<Source> {
        let tab = self.tab(p, t);
        let dir = tab.path();
        let list = &tab.list;
        let marked: Vec<Source> = list
            .order
            .iter()
            .filter(|&&i| tab.marks.is(i))
            .filter_map(|&i| list.entries.get(i as usize))
            .map(|e| Source::new(dir, &e.name, e.is_dir()))
            .collect();
        if !marked.is_empty() {
            return marked;
        }
        list.entry_at(tab.cursor.row, tab.up())
            .map(|e| vec![Source::new(dir, &e.name, e.is_dir())])
            .unwrap_or_default()
    }

    /// Shift F5 in a folder of a server that cannot copy on itself (SFTP, FTP): the alert line
    /// says so, word for word from the spec, and nothing opens.
    fn refused_duplicate(&mut self, p: usize, t: usize) -> bool {
        let Some(text) = self.duplicate_refusal(self.tab(p, t).path()) else {
            return false;
        };
        self.say(p, t, &text);
        true
    }

    /// Why nothing can be duplicated in `folder`: a folder of a server that cannot copy on
    /// itself (SFTP, FTP), with the spec's words; `None` elsewhere (the disk, S3).
    pub(super) fn duplicate_refusal(&self, folder: &Path) -> Option<String> {
        use crate::remote::RemoteLocation;
        use crate::remote::kind::refusal;
        let at = RemoteLocation::from_path(folder).filter(|at| !at.kind.allows().duplicate)?;
        Some(refusal::duplicate(&self.connection_name(at.connection)))
    }

    /// Why Ctrl C, Ctrl X give nothing to other programs from `folder`: a folder of a server
    /// whose files no other program can take (SFTP, FTP, S3), with the spec's words; `None`
    /// elsewhere.
    pub(super) fn clipboard_refusal(&self, folder: &Path) -> Option<String> {
        use crate::remote::RemoteLocation;
        use crate::remote::kind::refusal;
        let at = RemoteLocation::from_path(folder).filter(|at| !at.kind.allows().clipboard_out)?;
        Some(refusal::clipboard_out(&self.connection_name(at.connection)))
    }

    /// The name a connection is shown by (a connection of a day: its host); empty when it is
    /// gone.
    fn connection_name(&self, id: crate::remote::ConnectionId) -> String {
        self.any_connection(id)
            .map_or_else(String::new, |c| c.name.clone())
    }

    /// Whether an operation of the person's is not over yet; `running`: not waiting nor paused.
    pub(super) fn has_copies(&self, running: bool) -> bool {
        let mut list = self.ops.list.iter();
        list.any(|o| o.persons() && !o.ended() && (!running || o.running()))
    }

    /// Whether Ctrl Z has something to undo.
    pub(super) fn can_undo(&self) -> bool {
        self.ops.history.can_undo()
    }

    /// Whether Ctrl Y has something to do again.
    pub(super) fn can_redo(&self) -> bool {
        self.ops.history.can_redo()
    }

    /// The keys of lot 3, on the active pane (from [`act`](Self::act)).
    pub(super) fn op_action(&mut self, action: Action, fx: &mut Effects) {
        let (p, t) = self.active();
        if self.refused_key(p, t, action) {
            return;
        }
        match action {
            Action::CopyToOther if self.in_archive(p, t) => {
                self.copy_out(p, t, self.selection(p, t));
            }
            Action::CopyToOther => {
                self.open_transfer(p, t, Mode::Copy);
                self.ask_names_for_dialog(fx);
            }
            Action::MoveToOther => {
                self.open_transfer(p, t, Mode::Move);
                self.ask_names_for_dialog(fx);
            }
            Action::Compress => self.open_compress(p, t),
            Action::Unpack => self.open_unpack(p, t),
            Action::CheckArchive => self.check_archives(p, t, fx),
            Action::NewFolder => self.open_create(p, t, DialogKind::NewFolder),
            Action::NewFile => self.open_create(p, t, DialogKind::NewFile),
            // (F8 and Suppr: where `delete.default` says; Maj Suppr: always for good)
            Action::Delete => {
                let permanent = self.prefs.delete.default == crate::settings::DeleteTo::Permanent;
                self.open_delete(p, t, permanent, fx);
            }
            Action::DeletePermanent => self.open_delete(p, t, true, fx),
            // (on a server, only S3 duplicates: spec « Ce qui change selon le type »)
            Action::Duplicate if self.refused_duplicate(p, t) => {}
            Action::Duplicate => {
                let sources = self.selection(p, t);
                match sources.as_slice() {
                    [] => {}
                    [one] => {
                        let tab = self.tab(p, t);
                        let free = names::free_name_in(&tab.list.entries, &one.name, one.is_dir);
                        let (a, b) = names::selection(&free, one.is_dir);
                        let field = FieldView {
                            value: free,
                            select: [a, b],
                        };
                        self.open_dialog(p, t, DialogKind::Duplicate, sources, Some(field));
                    }
                    _ => {
                        self.unmark_sources(p, t, &sources);
                        let tab = self.tab(p, t).id;
                        self.start_op(
                            Work::Duplicate {
                                sources,
                                name: None,
                            },
                            tab,
                            Origin::New,
                            false,
                            fx,
                        );
                    }
                }
            }
            Action::RenameInPlace => self.rename_begin(p, t),
            Action::Undo => self.undo(fx),
            Action::Redo => self.redo(fx),
            Action::ShowQueue => {
                self.ops.window = match self.ops.window {
                    OpsWindow::Open => OpsWindow::Minimized,
                    OpsWindow::Minimized => OpsWindow::Open,
                    OpsWindow::Closed
                        if (self.ops.list.iter()).any(|o| o.persons() && !o.ended())
                            || self.cuts_shown() =>
                    {
                        OpsWindow::Open
                    }
                    OpsWindow::Closed => OpsWindow::Closed,
                };
            }
            Action::PauseAll => self.pause_all(fx),
            Action::CancelCurrent => {
                let mut list = self.ops.list.iter();
                if let Some(id) = list.find(|o| o.persons() && o.running()).map(|o| o.id) {
                    fx.op_control.push((id, OpControl::Cancel));
                }
            }
            Action::ClipCopy
            | Action::ClipCut
            | Action::ClipPaste
            | Action::CopyPath
            | Action::CopyNames
            | Action::Properties
            | Action::ContextMenu => self.clip_action(action, fx),
            // F2 « File d'attente » is the Copy window's own
            _ => {}
        }
        self.tick_ops();
    }

    /// Whether an operation, whoever's, waits, runs or asks: quitting then asks first.
    pub fn has_unfinished_ops(&self) -> bool {
        self.ops.list.iter().any(|o| !o.ended())
    }

    /// Alt F4, « Quitter »: with operations under way, the agents' too, the window « Des copies sont en
    /// cours » asks first.
    pub(super) fn quit(&mut self, fx: &mut Effects) {
        // (a copy of F4 with changes its server does not have: asked first, PR 8b3)
        let answered = std::mem::take(&mut self.ops.closing_answered);
        if !answered && self.closing_asks() {
            return;
        }
        if self.has_unfinished_ops() {
            let (p, t) = self.active();
            self.open_dialog(p, t, DialogKind::Quit, Vec::new(), None);
        } else {
            self.ops.opened = None;
            fx.quit = true;
        }
    }

    /// A click on « Mise à jour prête »: the installer ends Hold, so that this asks as [`quit`](Self::quit)
    /// does. Nothing when no update is ready (a second click while it installs).
    pub fn install_update(&mut self) -> Effects {
        let mut fx = Effects::default();
        if !matches!(self.update, UpdateView::Ready { .. }) {
            return fx;
        }
        if self.has_unfinished_ops() {
            let (p, t) = self.active();
            self.open_dialog(p, t, DialogKind::Quit, Vec::new(), None);
            if let Some(d) = &mut self.ops.dialog {
                d.update = true;
            }
        } else {
            self.ops.opened = None;
            self.start_install(&mut fx);
        }
        fx
    }

    /// The update that is ready is installed; no agent comes in any more ([`Core::installing`]).
    fn start_install(&mut self, fx: &mut Effects) {
        if self.begin_update_install().is_some() {
            fx.install = true;
            fx.agents = true;
        }
    }

    /// The update of `version` could not start: an operation told to stop did not. It is offered
    /// again, agents may come back, and the person is told.
    pub fn update_put_off(&mut self, version: String) -> Effects {
        self.update = UpdateView::Ready { version };
        let (p, t) = self.active();
        self.say(p, t, words::UPDATE_PUT_OFF);
        Effects {
            agents: true,
            ..Effects::default()
        }
    }

    /// The number of a window that opens, or that says something else from now on.
    pub(super) fn next_window(&mut self) -> u64 {
        self.ops.next_check += 1;
        self.ops.next_check
    }

    fn open_dialog(
        &mut self,
        p: usize,
        t: usize,
        kind: DialogKind,
        sources: Vec<Source>,
        field: Option<FieldView>,
    ) {
        self.give_back_undo_delete();
        self.kept_window_closed();
        self.ops.next_check += 1;
        // (whole archives are files of the disk, wherever the tab is)
        let out = match kind {
            DialogKind::Unpack => None,
            _ => self.members(p, t, &sources),
        };
        let into = match kind {
            DialogKind::NewFolder | DialogKind::Delete => self.editing(p, t),
            _ => None,
        };
        self.ops.dialog = Some(Dialog {
            out,
            into,
            kind,
            tab: self.tab(p, t).id,
            base: self.tab(p, t).path().to_path_buf(),
            sources,
            field,
            format: (kind == DialogKind::Compress).then_some(self.prefs.archives.format),
            flat: None,
            refusal: None,
            check: self.ops.next_check,
            refused: None,
            asked: None,
            shown: self.ops.next_check,
            quiet: false,
            update: false,
            limit: None,
        });
    }

    /// F5, F6: the other pane's folder (even hidden), and `\`, all selected; for a pane inside an
    /// archive, the archive's folder.
    fn open_transfer(&mut self, p: usize, t: usize, mode: Mode) {
        let sources = self.selection(p, t);
        self.open_transfer_of(p, t, mode, sources);
    }

    /// The Copy or Move window for `sources` of tab `t` (F5, F6, an archive's menu).
    pub(super) fn open_transfer_of(
        &mut self,
        p: usize,
        t: usize,
        mode: Mode,
        sources: Vec<Source>,
    ) {
        if sources.is_empty() {
            return;
        }
        let other = if self.panes.len() > 1 { 1 - p } else { p };
        // (F5 copies into the archive Hold changes that the other pane is in; F6 never moves into
        // one: its folder, as for any archive)
        let into = match mode {
            Mode::Copy if !self.in_archive(p, t) => self.editing(other, self.panes[other].active),
            _ => None,
        };
        let dir = match &into {
            Some(place) => path::join(&place.file, &place.inner.replace('/', "\\")),
            None => self.other_folder(p),
        };
        let kind = match mode {
            Mode::Copy => DialogKind::Copy,
            Mode::Move => DialogKind::Move,
        };
        let field = self
            .remote_destination(&dir)
            .unwrap_or_else(|| destination(&dir));
        // (what goes into an archive goes to one folder of it)
        let flat = (into.is_none())
            .then(|| self.tab(p, t).flat_root())
            .flatten()
            .map(|root| (root.to_path_buf(), FlatCopyView::new(mode, root, &sources)));
        self.open_dialog(p, t, kind, sources, Some(field));
        if let Some(d) = &mut self.ops.dialog {
            d.into = into;
            d.flat = flat;
        }
    }

    /// The folder of the disk F5, F6, Alt F5 and Alt F9 propose: the other pane's, even hidden
    /// ([`disk_folder`](Self::disk_folder): never a results tab's own path).
    fn other_folder(&self, p: usize) -> PathBuf {
        let other = if self.panes.len() > 1 { 1 - p } else { p };
        self.disk_folder(other, self.panes[other].active)
    }

    /// The field of F5 and F6 toward a server's folder: its address, by the connection's name
    /// (`sftp://vps-prod/var/www/`), as Ctrl L reads it back; `None` for a folder of the disk.
    fn remote_destination(&self, dir: &Path) -> Option<FieldView> {
        use crate::remote::{Address, RemoteLocation};
        let at = RemoteLocation::from_path(dir)?;
        let connection = self.any_connection(at.connection)?;
        let path = match at.path.ends_with('/') {
            true => at.path.clone(),
            false => format!("{}/", at.path),
        };
        // a connection of a day by its whole address (user, port), which reads back to it; a
        // saved one by its name
        let value = match at.connection {
            crate::remote::ConnectionId::Typed(_) => day_address(connection, &path),
            crate::remote::ConnectionId::Saved(_) => {
                Address::named(at.kind, &connection.name, &path)
            }
        }
        .to_string();
        let len = value.encode_utf16().count() as u32;
        Some(FieldView {
            value,
            select: [0, len],
        })
    }

    /// Where the destination `typed` in the Copy or Move window is when it names a server's
    /// folder: an address read as Ctrl L reads it, or a server's path as Hold writes it; `None`
    /// for anything else, read as a path of the disk. Refused when it names no connection open
    /// in a pane: a copy needs its session (pilot-lead, 2026-12-28).
    fn remote_dest(&self, typed: &str, moves: bool) -> Option<Result<PathBuf, String>> {
        Some(self.dest_location(typed, moves)?.and_then(|at| {
            let name = (self.any_connection(at.connection))
                .map_or_else(|| typed.trim().to_string(), |c| c.name.clone());
            match self.session_live(at.connection) {
                true => at
                    .to_path()
                    .ok_or_else(|| alerts::dest_not_open(&name, moves)),
                false => Err(alerts::dest_not_open(&name, moves)),
            }
        }))
    }

    /// The server's folder the destination `typed` names, as [`Self::remote_dest`] reads it,
    /// whether its session is open or not (also for the line under « Si un fichier existe »);
    /// `None` for a path of the disk.
    pub(super) fn dest_location(
        &self,
        typed: &str,
        moves: bool,
    ) -> Option<Result<crate::remote::RemoteLocation, String>> {
        use crate::remote::book::Resolved;
        use crate::remote::{Address, Connection, ConnectionId, RemoteLocation};
        let typed = typed.trim();
        let internal = typed.strip_suffix('\\').unwrap_or(typed);
        let at = match RemoteLocation::from_path(Path::new(internal)) {
            Some(at) => at,
            None => match self.book.resolve(typed, self.env.offered)? {
                Err(text) => return Some(Err(text)),
                Ok(Resolved::Saved(at)) => at,
                // several connections of that server: the one open in a pane, if only one is
                // (design-ux, 2026-12-28)
                Ok(Resolved::Candidates(ids)) => {
                    let open: Vec<ConnectionId> = ids
                        .iter()
                        .copied()
                        .filter(|id| self.session_live(*id))
                        .collect();
                    let (Ok(address), [id]) = (Address::parse(typed), open.as_slice()) else {
                        let names: Vec<String> = (ids.iter())
                            .filter_map(|id| self.any_connection(*id).map(|c| c.name.clone()))
                            .collect();
                        return Some(Err(alerts::dest_choose(&names, moves)));
                    };
                    RemoteLocation {
                        kind: address.kind,
                        connection: *id,
                        path: inner_path(&address),
                    }
                }
                // a server of no saved connection: one of a day already open, else refused
                // (nothing opens from this window)
                Ok(Resolved::Typed(address)) => {
                    let probe = Connection::typed(ConnectionId::Typed(0), &address);
                    let Some(c) = self.typed.like(&probe) else {
                        // (the server, without the folder the field still shows)
                        let server = crate::remote::Address {
                            path: String::new(),
                            ..address
                        };
                        return Some(Err(alerts::dest_not_open(&server.to_string(), moves)));
                    };
                    RemoteLocation {
                        kind: address.kind,
                        connection: c.id,
                        path: inner_path(&address),
                    }
                }
            },
        };
        // (the folder without the `/` the field writes at its end, as a pane's path has it:
        // one form for the copy, the probe of the rename and the names)
        let path = match at.path.trim_end_matches('/') {
            "" => "/".to_string(),
            p => p.to_string(),
        };
        Some(Ok(RemoteLocation { path, ..at }))
    }

    /// Alt F5: a new archive in the other pane's folder, its name selected without its extension.
    fn open_compress(&mut self, p: usize, t: usize) {
        let sources = self.selection(p, t);
        if sources.is_empty() {
            return;
        }
        let format = self.prefs.archives.format;
        let name = pack::archive_name(&sources, self.tab(p, t).path(), format);
        let field = archive_field(&path::join(&self.other_folder(p), &name));
        self.open_dialog(p, t, DialogKind::Compress, sources, Some(field));
    }

    /// The archives Alt F9 and Alt Shift F9 take: those marked, else the one under the cursor;
    /// inside one, that one. By their names. None: the alert line says so.
    fn archives_here(&mut self, p: usize, t: usize) -> Vec<Source> {
        let tab = self.tab(p, t);
        if let Some(place) = tab.place.archive().filter(|_| tab.inside()) {
            let name = path::file_name(&place.file).unwrap_or_default().to_string();
            return vec![Source {
                path: place.file.clone(),
                name,
                is_dir: false,
            }];
        }
        let is_archive = |s: &Source| !s.is_dir && opens_on_enter(&s.name);
        let mut found = self.selection(p, t);
        found.retain(is_archive);
        if found.is_empty() {
            let under = tab.list.entry_at(tab.cursor.row, tab.up());
            let under = under.map(|e| Source::new(tab.path(), &e.name, e.is_dir()));
            found.extend(under.filter(is_archive));
        }
        if found.is_empty() {
            self.say(p, t, alerts::NO_ARCHIVE);
        }
        found
    }

    /// Alt F9: the « Extraire » window.
    fn open_unpack(&mut self, p: usize, t: usize) {
        let archives = self.archives_here(p, t);
        if !archives.is_empty() {
            let field = destination(&self.other_folder(p));
            self.open_dialog(p, t, DialogKind::Unpack, archives, Some(field));
        }
    }

    /// Alt Shift F9: the test starts, its card says the rest.
    fn check_archives(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let found = self.archives_here(p, t);
        if found.is_empty() {
            return;
        }
        if !self.tab(p, t).inside() {
            self.unmark_sources(p, t, &found);
        }
        let archives = pack::paths_of_each(&found);
        self.start_once(Work::Check { archives }, self.tab(p, t).id, fx);
    }

    /// F7, Shift F4.
    pub(super) fn open_create(&mut self, p: usize, t: usize, kind: DialogKind) {
        let (value, select) = match kind {
            DialogKind::NewFolder => ("Nouveau dossier", names::selection("Nouveau dossier", true)),
            _ => ("nouveau.txt", names::selection("nouveau.txt", false)),
        };
        let field = FieldView {
            value: value.to_string(),
            select: [select.0, select.1],
        };
        self.open_dialog(p, t, kind, Vec::new(), Some(field));
    }

    /// F8, Delete, Shift Delete: the bin's refusals are asked for while the window opens.
    fn open_delete(&mut self, p: usize, t: usize, permanent: bool, fx: &mut Effects) {
        let sources = self.selection(p, t);
        self.open_delete_of(p, t, sources, permanent, fx);
    }

    /// The Delete window for `sources` of tab `t` (F8, the menu's « Supprimer »).
    pub(super) fn open_delete_of(
        &mut self,
        p: usize,
        t: usize,
        sources: Vec<Source>,
        permanent: bool,
        fx: &mut Effects,
    ) {
        if sources.is_empty() {
            return;
        }
        // (an archive has no recycle bin: always asked, for good; decision 32)
        let permanent = permanent || self.editing(p, t).is_some();
        let kind = if permanent {
            DialogKind::Delete
        } else {
            DialogKind::Recycle
        };
        let paths = sources.iter().map(|s| s.path.clone()).collect();
        self.open_dialog(p, t, kind, sources, None);
        if !permanent
            && !self.prefs.delete.confirm_recycle
            && let Some(d) = &mut self.ops.dialog
        {
            d.quiet = true;
        }
        if !permanent {
            fx.bin_checks.push(BinCheckJob {
                check: self.ops.next_check,
                paths,
            });
        }
    }

    /// What the recycle bin refuses of the Delete window's items: the window says so before
    /// asking. A late answer (another window since) is dropped. Not asked
    /// (`delete.confirmRecycle` off): the bin takes everything and it goes at once, else the
    /// window shows.
    pub fn on_bin_check(&mut self, check: u64, refused: Vec<PathBuf>) -> Effects {
        if self.on_sync_bin_check(check, &refused) {
            return Effects::default();
        }
        if let Some(d) = &mut self.ops.dialog
            && d.check == check
            && d.kind == DialogKind::Recycle
            && d.quiet
        {
            if refused.is_empty() {
                let shown = d.shown;
                return self.dialog_submit("", OnConflict::default(), false, shown);
            }
            d.quiet = false;
        }
        if let Some(d) = &mut self.ops.dialog
            && d.check == check
            && d.kind == DialogKind::Recycle
        {
            // (items turned to a permanent deletion: the window says something else now)
            if !refused.is_empty() {
                self.ops.next_check += 1;
                d.shown = self.ops.next_check;
            }
            d.refused = Some(refused);
        }
        Effects::default()
    }

    /// Whether the destination of the operation asked with `check` will do: the operation starts,
    /// or the window stays open with `refused` under its field, the marks kept. Proposed by the
    /// window itself and in an archive, the archive's folder takes its place as what the window
    /// proposes, to be confirmed. Late (another press, the window closed): nothing.
    pub fn on_dest_check(&mut self, check: u64, refused: Option<DestRefused>) -> Effects {
        let mut fx = Effects::default();
        let Some(d) = &mut self.ops.dialog else {
            return fx;
        };
        let Some(asked) = d.asked.take_if(|a| a.check == check) else {
            return fx;
        };
        if let Some(refused) = refused {
            // (proposed for a hidden tab nobody listed yet: the state could not know)
            let new = match &asked.work {
                Work::Compress { dest, .. } => Some(dest.as_path()),
                _ => None,
            };
            let field = d.field.as_mut().filter(|f| {
                let dest = new.or(asked.work.dest().map(|(dest, _)| dest));
                dest.is_some_and(|dest| {
                    path::same(Path::new(&f.value), dest)
                        && refused
                            .archive
                            .as_ref()
                            .is_some_and(|a| path::below(a, dest).is_some())
                })
            });
            let folder = refused.archive.as_deref().and_then(path::parent);
            if let (Some(field), Some(folder)) = (field, folder) {
                *field = match new.and_then(path::file_name) {
                    Some(name) => archive_field(&path::join(&folder, name)),
                    None => destination(&folder),
                };
                self.ops.next_check += 1;
                d.shown = self.ops.next_check;
            }
            d.refusal = Some(refused.text);
            return fx;
        }
        self.start_asked(vec![asked.work], asked.queued, &mut fx);
        fx
    }

    /// Whether `dest` is on the disk for sure: a folder shown, as its listing told, or one above
    /// it.
    fn known_folder(&self, dest: &Path) -> bool {
        let shown = self.panes[..self.shown()].iter().flat_map(|p| &p.tabs);
        let mut told = shown.filter_map(|t| t.on_disk.as_ref());
        told.any(|d| path::below(dest, d).is_some())
    }

    /// Whether a question is on screen: a conflict, the room, extra data lost, an agent's.
    pub(super) fn has_question(&self) -> bool {
        self.shown_question().is_some()
    }

    /// Whether an operation of the person asks something (a conflict, the room, extra data lost).
    pub(super) fn has_own_question(&self) -> bool {
        self.own_question().is_some()
    }

    /// The place of the first question asked by the person's operations.
    fn own_question(&self) -> Option<usize> {
        self.ops.questions.iter().position(|q| !self.is_agents(q))
    }

    /// Whether `q` is asked for an agent.
    fn is_agents(&self, q: &Question) -> bool {
        match q {
            Question::Approval { .. } => true,
            Question::Conflicts { op, .. }
            | Question::Room { op, .. }
            | Question::SendBack { op, .. }
            | Question::Streams { op, .. }
            | Question::ReplaceConfirm { op, .. } => self.is_agent_op(*op),
        }
    }

    /// The place of the question on screen: the person's first, else the agent's they opened, once
    /// no window of theirs is open.
    fn shown_question(&self) -> Option<usize> {
        self.own_question().or_else(|| {
            let opened = self.ops.opened?;
            let at = || self.ops.questions.iter().position(|q| q.op() == opened);
            (!self.has_own_window()).then(at).flatten()
        })
    }

    /// Whether a window of the person's is on screen: a question of theirs, an operation's, a
    /// password's, an account's, Alt F7's.
    pub(super) fn has_own_window(&self) -> bool {
        self.has_own_question() || self.advanced.is_some() || self.dialog_shown() != 0
    }

    /// After each change: an agent's question that a window of the person has covered goes back to the
    /// indicator, as after « Plus tard ». It would else come back under a click or a key meant for
    /// that window.
    pub fn agent_question_covered(&mut self) {
        if self.ops.opened.is_some() && self.has_own_window() {
            self.agent_question_close();
        }
    }

    /// « Répondre »: the question of the agent's operation `id` comes on screen; not over a window of
    /// the person, nor once it closes.
    pub fn agent_question_open(&mut self, id: OpId) {
        if self.has_own_window() {
            return;
        }
        let mut questions = self.ops.questions.iter();
        if questions.any(|q| q.op() == id && self.is_agents(q)) {
            self.ops.opened = Some(id);
        }
    }

    /// Escape, « Plus tard »: the agent's question on screen waits again, nothing decided.
    pub fn agent_question_close(&mut self) {
        let opened = self.ops.opened.take();
        for q in &mut self.ops.questions {
            if let Question::Conflicts { op, refusal, .. } = q
                && Some(*op) == opened
            {
                *refusal = None;
            }
        }
    }

    /// Whether operation `id` waits for an answer.
    pub(super) fn asks(&self, id: OpId) -> bool {
        self.ops.questions.iter().any(|q| q.op() == id)
    }

    /// The question of operation `id`, if any, is no longer asked.
    fn forget_question(&mut self, id: OpId) {
        self.ops.questions.retain(|q| q.op() != id);
        if self.ops.opened == Some(id) {
            self.ops.opened = None;
        }
    }

    /// `work`, asked by an agent under the number `id`, waits for the person to allow it.
    pub(super) fn ask_approval(&mut self, id: OpId, work: Work) {
        let sources = match &work {
            Work::Delete { sources, .. } => sources.as_slice(),
            _ => &[],
        };
        let item = |s: &Source| ApprovalItem {
            path: plain::in_order(&plain::exact(&s.path.to_string_lossy())),
            folder: s.is_dir,
        };
        let asked = Question::Approval {
            op: id,
            title: agent_words::deletion(sources),
            items: sources.iter().map(item).collect(),
            work,
            sync: None,
        };
        self.ops.questions.push_back(asked);
    }

    /// The synchronisation `sync`, asked by an agent under the number `id`, waits for the person to
    /// allow it.
    pub(super) fn ask_sync(&mut self, id: OpId, sync: &AgentSync, work: Work) {
        self.ops.questions.push_back(Question::Approval {
            op: id,
            work,
            title: sync.title(),
            items: Vec::new(),
            sync: Some(Box::new(sync.view(id))),
        });
    }

    /// Takes what the agent's request `id` would do, when it is the question on screen.
    pub(super) fn take_approval_shown(&mut self, id: OpId) -> Option<Work> {
        let at = self.shown_question()?;
        match &self.ops.questions[at] {
            Question::Approval { op, .. } if *op == id => self.take_approval(id),
            _ => None,
        }
    }

    fn take_approval(&mut self, id: OpId) -> Option<Work> {
        let approval = |q: &Question| matches!(q, Question::Approval { op, .. } if *op == id);
        let at = self.ops.questions.iter().position(approval)?;
        let taken = self.ops.questions.remove(at)?;
        self.forget_question(id);
        match taken {
            Question::Approval { work, .. } => Some(work),
            Question::Conflicts { .. }
            | Question::Room { .. }
            | Question::SendBack { .. }
            | Question::Streams { .. }
            | Question::ReplaceConfirm { .. } => None,
        }
    }

    /// What the window open says ([`DialogView::shown`]); 0 without one.
    pub fn dialog_shown(&self) -> u64 {
        // (a quiet one, waiting for the bin, is not shown: the password window may be)
        let dialog = self
            .ops
            .dialog
            .as_ref()
            .filter(|d| !d.quiet)
            .map(|d| d.shown);
        dialog
            .or_else(|| self.password_shown())
            .or_else(|| self.account_shown())
            .unwrap_or(0)
    }

    /// Escape, « Annuler », « Continuer les copies »: the window closes, nothing is done. What
    /// waited for a password is given up. `shown`: what the view showed of the window
    /// ([`DialogView::shown`]); meant for a window replaced since, it does nothing, but one that
    /// only says something else since is closed.
    pub fn dialog_cancel(&mut self, shown: u64) -> Effects {
        if let Some(d) = self.ops.dialog.as_ref().filter(|d| !d.quiet) {
            if (d.check..=d.shown).contains(&shown) {
                self.ops.dialog = None;
                self.give_back_undo_delete();
                self.kept_window_closed();
            }
            return Effects::default();
        }
        if self.dialog_shown() != shown {
            return Effects::default();
        }
        match self.password_shown() {
            Some(_) => self.password_cancel(),
            None => self.account_cancel(),
        }
    }

    /// What the window `shown` asks was changed by the person: the look at the destination asked
    /// for before is dropped, and nothing starts until the next press.
    pub fn dialog_edited(&mut self, shown: u64) {
        if let Some(d) = &mut self.ops.dialog
            && d.shown == shown
        {
            d.asked = None;
        }
    }

    /// Another format chosen in the « Compresser » window `shown`, its field holding `text`: the
    /// extension is changed ([`pack::with_format`]), the name typed kept, and nothing starts until
    /// the next press.
    pub fn dialog_format(&mut self, shown: u64, text: &str, format: PackFormat) {
        if let Some(d) = &mut self.ops.dialog
            && d.shown == shown
            && d.kind == DialogKind::Compress
        {
            d.format = Some(format);
            d.field = Some(archive_field(Path::new(&pack::with_format(text, format))));
            d.asked = None;
            d.refusal = None;
        }
    }

    /// « Garder les sous-dossiers » checked or not in the Copy or Move window `shown`, opened from a
    /// flat view: nothing starts until the next press.
    pub fn dialog_keep(&mut self, shown: u64, keep: bool) {
        if let Some(d) = &mut self.ops.dialog
            && d.shown == shown
            && let Some((_, flat)) = &mut d.flat
        {
            flat.keep = keep;
            d.asked = None;
            d.refusal = None;
        }
    }

    /// The window's main button (Enter): `text` is its field (empty without one),
    /// `on_conflict` « Si un fichier existe », `queued` « File d'attente » (F2), `shown`
    /// what the view showed of the window ([`DialogView::shown`]). A refusal keeps the window
    /// open with its sentence under the field; otherwise the operation starts and the
    /// sources' marks go. A destination that may be an archive is looked at first, the window
    /// staying open meanwhile ([`on_dest_check`](Self::on_dest_check)). A press on a window
    /// that says something else since (« Corbeille » become « Supprimer définitivement ») does
    /// nothing: the view shows the window as it is.
    pub fn dialog_submit(
        &mut self,
        text: &str,
        on_conflict: OnConflict,
        queued: bool,
        shown: u64,
    ) -> Effects {
        let mut fx = Effects::default();
        let Some(d) = self.ops.dialog.clone() else {
            return fx;
        };
        if d.shown != shown {
            return fx;
        }
        let place = self.locate(d.tab);
        let entries = place.map(|(p, t)| self.tab(p, t).list.entries.clone());
        let exists = |name: &str| {
            entries
                .as_deref()
                .and_then(|e| names::exists_here(e, name, None))
                .map(|e| e.name.to_string())
        };
        let refuse = |core: &mut Core, refusal: String| {
            if let Some(d) = &mut core.ops.dialog {
                d.asked = None;
                d.refusal = Some(refusal);
            }
        };
        let typed = [text.to_string(), self.env.vars.expand(text)];
        if let Some(made) = into_archive(&d, &typed, &exists) {
            match made {
                Ok(work) => self.start_asked(vec![work], queued, &mut fx),
                Err(refusal) => refuse(self, refusal),
            }
            return fx;
        }
        let work = match d.kind {
            DialogKind::Copy | DialogKind::Move => {
                let mode = if d.kind == DialogKind::Copy {
                    Mode::Copy
                } else {
                    Mode::Move
                };
                let typed = self.env.vars.expand(text);
                // a server's folder, written as an address (spec, F5 « la destination écrite en
                // adresse ») or as its path; anything else, a path of the disk
                let made = match self.remote_dest(&typed, mode == Mode::Move) {
                    Some(made) => made,
                    None => dest::read(&typed, &d.base).map_err(|e| e.text()),
                };
                let made = made.and_then(|dest| match d.out.clone() {
                    Some(out) => {
                        check::extract(out.archive, out.members, out.base, dest, on_conflict)
                    }
                    None => match &d.flat {
                        Some((root, flat)) => {
                            let from = FromFlat {
                                root: root.clone(),
                                keep: flat.keep,
                            };
                            check::from_flat(d.sources.clone(), dest, mode, on_conflict, from)
                        }
                        None => check::transfer(d.sources.clone(), dest, mode, on_conflict),
                    },
                });
                let mut work = match made {
                    Ok(work) => work,
                    Err(refusal) => {
                        refuse(self, refusal);
                        return fx;
                    }
                };
                // F5 into the folder it is in duplicates: on SFTP or FTP, the refusal of Shift
                // F5, not the engine's « impossible sur ce serveur » (review of hold-pc, PR 10)
                if matches!(work, Work::Duplicate { .. })
                    && let Some(text) = self.duplicate_refusal(&d.base)
                {
                    refuse(self, text);
                    return fx;
                }
                if let Work::Transfer { dest, folder, .. } | Work::Extract { dest, folder, .. } =
                    &mut work
                {
                    // the other pane's folder, as the window proposed it, or typed as one
                    *folder = typed.trim_end().ends_with(['\\', '/'])
                        || d.field
                            .as_ref()
                            .is_some_and(|f| path::same(Path::new(&f.value), dest));
                    // (a server's folder is no archive: nothing to look at first)
                    let remote = crate::remote::RemoteLocation::from_path(dest).is_some();
                    if !remote && !self.known_folder(dest) {
                        self.look_first(work, queued, &mut fx);
                        return fx;
                    }
                }
                vec![work]
            }
            DialogKind::Compress => {
                let typed = self.env.vars.expand(text);
                let typed = typed.trim();
                let chosen = d.format.unwrap_or_default();
                // (the extension typed says the format; without one, the format chosen gives it)
                let format = PackFormat::of(typed).unwrap_or(chosen);
                let typed = match typed.ends_with(['\\', '/']) {
                    true => typed.to_string() + &pack::archive_name(&d.sources, &d.base, format),
                    false => pack::with_format(typed, format),
                };
                let made = dest::read(&typed, &d.base).map_err(|e| match e {
                    dest::DestRefusal::Empty => NameRefusal::Empty.text(),
                    e => e.text(),
                });
                let (level, delete) = (self.prefs.archives.level, self.prefs.archives.delete_after);
                let made = made.and_then(|dest| {
                    check::compress(d.sources.clone(), dest, format, level, delete)
                });
                let work = match made {
                    Ok(work) => work,
                    Err(refusal) => {
                        refuse(self, refusal);
                        return fx;
                    }
                };
                if !work
                    .place()
                    .is_some_and(|folder| self.known_folder(&folder))
                {
                    self.look_first(work, queued, &mut fx);
                    return fx;
                }
                vec![work]
            }
            DialogKind::Unpack => {
                let typed = self.env.vars.expand(text);
                let made = dest::read(&typed, &d.base).map_err(|e| e.text());
                let made = made.and_then(|dest| check::unpack(&d.sources, dest, on_conflict));
                let work = match made {
                    Ok(work) => work,
                    Err(refusal) => {
                        refuse(self, refusal);
                        return fx;
                    }
                };
                if !work
                    .place()
                    .is_some_and(|folder| self.known_folder(&folder))
                {
                    self.look_first(work, queued, &mut fx);
                    return fx;
                }
                vec![work]
            }
            DialogKind::Duplicate | DialogKind::NewFile | DialogKind::NewFolder => {
                let nested = d.kind == DialogKind::NewFolder;
                let name = text.trim_end_matches(['\r', '\n']);
                let first = names::first_level(name);
                let refusal = match names::check(name, nested) {
                    Err(e) => Some(e),
                    // `a\b` where `a` exists makes `b` in it
                    Ok(()) if first == name => exists(name).map(NameRefusal::Exists),
                    Ok(()) => None,
                };
                if let Some(r) = refusal {
                    refuse(self, r.text());
                    return fx;
                }
                let at = path::join(&d.base, name);
                let work = match d.kind {
                    DialogKind::Duplicate => Work::Duplicate {
                        sources: d.sources.clone(),
                        name: Some(name.to_string()),
                    },
                    DialogKind::NewFolder => Work::NewFolder { path: at },
                    _ => Work::NewFile { path: at },
                };
                vec![work]
            }
            DialogKind::Recycle => {
                let refused = d.refused.clone().unwrap_or_default();
                let (bin, gone): (Vec<Source>, Vec<Source>) = d
                    .sources
                    .iter()
                    .cloned()
                    .partition(|s| !refused.iter().any(|r| path::same(r, &s.path)));
                let mut works = Vec::new();
                if !bin.is_empty() {
                    works.push(Work::Recycle { sources: bin });
                }
                if !gone.is_empty() {
                    works.push(Work::Delete {
                        sources: gone,
                        seen: Vec::new(),
                    });
                }
                works
            }
            DialogKind::Delete => {
                if let Some(undo) = self.ops.undo_delete.take_if(|u| u.check == d.check) {
                    let work = Work::Steps(undo.steps);
                    let tab = d.tab;
                    self.ops.dialog = None;
                    self.start_op(work, tab, Origin::Undo(undo.record), false, &mut fx);
                    self.tick_ops();
                    return fx;
                }
                // (what a copy kept on a server: the list waits for the deletion's end)
                if d.limit.is_some() {
                    let work = Work::Delete {
                        sources: d.sources.clone(),
                        seen: Vec::new(),
                    };
                    let (tab, check) = (d.tab, d.check);
                    self.ops.dialog = None;
                    let op = self.start_op(work, tab, Origin::New, false, &mut fx);
                    self.kept_delete_started(check, op);
                    self.tick_ops();
                    return fx;
                }
                vec![Work::Delete {
                    sources: d.sources.clone(),
                    seen: Vec::new(),
                }]
            }
            // (their own commands: `password_submit`, `account_submit`)
            DialogKind::Password | DialogKind::Account => return fx,
            DialogKind::Quit => {
                let update = d.update;
                self.ops.dialog = None;
                // (no update is ready any more: nothing to stop the operations for)
                if update && !matches!(self.update, UpdateView::Ready { .. }) {
                    return fx;
                }
                for o in self.ops.list.iter().filter(|o| !o.ended()) {
                    fx.op_control.push((o.id, OpControl::Cancel));
                }
                self.ops.opened = None;
                match update {
                    true => self.start_install(&mut fx),
                    false => fx.quit = true,
                }
                return fx;
            }
        };
        self.start_asked(work, queued, &mut fx);
        fx
    }

    /// The window stays while its destination is looked at ([`on_dest_check`](Self::on_dest_check)),
    /// then `work` starts.
    fn look_first(&mut self, work: Work, queued: bool, fx: &mut Effects) {
        let check = self.next_window();
        let Some(d) = &mut self.ops.dialog else {
            return;
        };
        // (the same press twice: its answer is on its way)
        let same = |a: &Asked| a.work == work && a.queued == queued;
        if d.asked.as_ref().is_some_and(same) {
            return;
        }
        d.refusal = None;
        d.asked = Some(Asked {
            check,
            work: work.clone(),
            queued,
        });
        fx.dest_checks.push(DestCheckJob { check, work });
    }

    /// The window closes and what it asked starts, its sources unmarked.
    fn start_asked(&mut self, works: Vec<Work>, queued: bool, fx: &mut Effects) {
        let Some(d) = self.ops.dialog.take() else {
            return;
        };
        // (an archive taken from inside it is no entry of the list)
        if let Some((p, t)) = self.locate(d.tab)
            && (d.kind != DialogKind::Unpack || !self.tab(p, t).inside())
        {
            self.unmark_sources(p, t, &d.sources);
        }
        for work in works {
            self.start_op(work, d.tab, Origin::New, queued, fx);
        }
        self.tick_ops();
    }

    /// The sources' marks go when their operation starts.
    pub(super) fn unmark_sources(&mut self, p: usize, t: usize, sources: &[Source]) {
        let tab = self.tab_mut(p, t);
        let entries = tab.list.entries.clone();
        let mut changed = false;
        let names: std::collections::HashSet<&str> =
            sources.iter().map(|s| s.name.as_str()).collect();
        for (i, e) in entries.iter().enumerate() {
            if tab.marks.is(i as u32) && names.contains(&*e.name) {
                tab.marks.unmark(i as u32, &e.name);
                changed = true;
            }
        }
        if changed {
            self.rows_changed(p, t);
        }
    }

    /// Starts `work`, asked by the person from `tab`: a short one at once, the others in the queue.
    pub(super) fn start_op(
        &mut self,
        work: Work,
        tab: TabId,
        origin: Origin,
        queued: bool,
        fx: &mut Effects,
    ) -> OpId {
        let title = match &origin {
            Origin::Undo(r) => words::undo_title(&r.title),
            Origin::New | Origin::Redo(..) | Origin::Agent { .. } => words::title(&work),
        };
        if matches!(origin, Origin::New) && changes(&work) {
            self.ops.history.new_op();
        }
        let id = self.next_op();
        let new = NewOp {
            id,
            work,
            title,
            asker: Asker::Person(tab),
            origin,
            queued,
        };
        self.add_op(new, fx);
        id
    }

    /// The number of a new operation.
    pub(super) fn next_op(&mut self) -> OpId {
        self.ops.next_id += 1;
        OpId(self.ops.next_id)
    }

    /// Starts `work` as operation `id`, asked by `agent`: in the same queue, the person's history
    /// left alone. `undoes`: the operation it undoes.
    pub(super) fn start_agent_op(
        &mut self,
        id: OpId,
        work: Work,
        title: String,
        agent: AgentId,
        undoes: Option<OpId>,
        fx: &mut Effects,
    ) {
        let new = NewOp {
            id,
            work,
            title,
            asker: Asker::Agent(agent),
            origin: Origin::Agent { undoes },
            queued: false,
        };
        self.add_op(new, fx);
    }

    fn add_op(&mut self, new: NewOp, fx: &mut Effects) {
        let NewOp {
            id,
            work,
            title,
            asker,
            origin,
            queued,
        } = new;
        let short = work.is_short();
        let quiet = match asker {
            Asker::Person(_) => false,
            Asker::Agent(_) => true,
        };
        let now = self.now();
        self.ops.list.push(Op {
            id,
            work: work.clone(),
            title,
            origin,
            asker,
            state: if short {
                OpState::Running
            } else {
                OpState::Waiting
            },
            started: short.then_some(now),
            ended: None,
            progress: Progress::default(),
            meter: SpeedMeter::default(),
            conflicts: 0,
            failures: Vec::new(),
            fatal: None,
            links: 0,
            server: ServerEnd::default(),
            answer: None,
            result: None,
            queued,
            dismissed: false,
            clear_clip: false,
            seen: Stage::Hidden,
        });
        if !short {
            self.ops.queue.add(id, queued, work.copies());
            if quiet {
                self.ops.queue.set_agents(id);
            }
        }
        fx.ops.push(OpJob {
            id,
            work,
            short,
            quiet,
        });
    }

    /// No operation runs, waits in the queue or waits for a password, the agents' neither.
    pub(super) fn ops_idle(&self) -> bool {
        self.ops.held.is_empty() && self.ops.list.iter().all(|o| o.ended())
    }

    /// Starts `work`, unless the person has the same under way already.
    pub(super) fn start_once(&mut self, work: Work, tab: TabId, fx: &mut Effects) {
        let same = |o: &Op| o.persons() && !o.ended() && o.work == work;
        if !self.ops.list.iter().any(same) {
            self.start_op(work, tab, Origin::New, false, fx);
            self.tick_ops();
        }
    }

    /// Whether operation `id` waits for its archive's password.
    pub(super) fn is_held(&self, id: OpId) -> bool {
        self.ops.held.iter().any(|h| h.id == id)
    }

    /// The password is known: operation `id` starts again, under another number.
    pub(super) fn start_held(&mut self, id: OpId, fx: &mut Effects) {
        if let Some(at) = self.ops.held.iter().position(|h| h.id == id) {
            let h = self.ops.held.remove(at);
            match h.asker {
                Asker::Person(tab) => {
                    let again = self.start_op(h.work, tab, h.origin, h.queued, fx);
                    if h.clear_clip {
                        self.clears_clipboard(again);
                    }
                }
                // (never held: it failed)
                Asker::Agent(_) => {}
            }
            self.tick_ops();
        }
    }

    /// Operation `id` will not have its password: it is forgotten, but a redo can be asked again.
    /// Gives who asked for it.
    pub(super) fn drop_held(&mut self, id: OpId) -> Option<Asker> {
        let at = self.ops.held.iter().position(|h| h.id == id)?;
        let h = self.ops.held.remove(at);
        self.give_back(h.origin);
        Some(h.asker)
    }

    /// An operation did nothing: an undo, or a redo, can be asked again.
    fn give_back(&mut self, origin: Origin) {
        match origin {
            Origin::New => {}
            Origin::Undo(record) => self.ops.history.give_back_undo(*record),
            Origin::Redo(record, taken) => self.ops.history.give_back_redo(*record, taken),
            // (kept with the agents' operations)
            Origin::Agent { .. } => {}
        }
    }

    fn op_mut(&mut self, id: OpId) -> Option<&mut Op> {
        self.ops.list.iter_mut().find(|o| o.id == id)
    }

    /// Operation `id` is the paste of a cut: the clipboard is emptied once it is done.
    pub(super) fn clears_clipboard(&mut self, id: OpId) {
        if let Some(op) = self.op_mut(id) {
            op.clear_clip = true;
        }
    }

    /// Starts what the queue lets start; one that had stopped on a question goes on with its answer.
    fn run_queue(&mut self, fx: &mut Effects) {
        let now = self.now();
        for id in self.ops.queue.start_ready() {
            if let Some(op) = self.op_mut(id) {
                op.state = OpState::Running;
                op.started.get_or_insert(now);
                if let Some(answer) = op.answer.take() {
                    fx.op_answers.push((id, answer));
                    continue;
                }
            }
            fx.op_run.push(id);
        }
    }

    /// The disks of operation `id` are known: it starts if they are free.
    pub fn on_op_lanes(&mut self, id: OpId, lanes: Lanes) -> Effects {
        let mut fx = Effects::default();
        self.ops.queue.set_lanes(id, lanes);
        self.run_queue(&mut fx);
        self.tick_ops();
        fx
    }

    /// Where operation `id` stands. Only the copies window changes: never a list.
    pub fn on_op_progress(&mut self, id: OpId, progress: Progress) {
        let now = self.now();
        if let Some(op) = self.op_mut(id) {
            op.progress = progress;
            let t = op.secs(now);
            let counter = if op.by_items() {
                progress.items
            } else {
                progress.bytes
            };
            op.meter.push(t, counter);
        }
        self.tick_ops();
    }

    /// Operation `id` meets these names at its destination: « Ce nom existe déjà » asks,
    /// after the questions already asked. An agent's waits, nothing on screen, and what its disks
    /// held back starts.
    pub fn on_op_conflicts(&mut self, id: OpId, list: Vec<Conflict>) -> Effects {
        if list.is_empty() {
            return Effects::default();
        }
        let mut before = 0;
        if let Some(op) = self.op_mut(id) {
            before = op.conflicts;
            op.conflicts += list.len();
            let about: Vec<(PathBuf, PathBuf)> = (list.iter())
                .map(|c| (c.source.clone(), path::join(&c.folder, &c.name)))
                .collect();
            op.work.asking(&about);
        }
        let answers = vec![None; list.len()];
        self.ops.questions.push_back(Question::Conflicts {
            op: id,
            before,
            list,
            answers,
            refusal: None,
        });
        self.question_asked(id)
    }

    /// Operation `id` needs `need` bytes on `drive`, where `free` are: « Pas assez de place ».
    /// An agent's waits as its conflicts do.
    pub fn on_op_room(&mut self, id: OpId, need: u64, free: u64, drive: &str) -> Effects {
        self.ops.questions.push_back(Question::Room {
            op: id,
            text: words::room_text(need, free, drive),
        });
        self.question_asked(id)
    }

    /// The send back `id` ([`Work::SendBack`]) asks before it goes, `why`: « Renvoyer nginx.conf
    /// → vps-prod ». `free_name`: what « Garder les deux » sends it as.
    pub fn on_op_send_back(&mut self, id: OpId, why: SendBackQuestion, free_name: &str) -> Effects {
        let found = self.ops.list.iter().find(|o| o.id == id);
        let Some(Work::SendBack { file, .. }) = found.map(|o| o.work.clone()) else {
            return Effects::default();
        };
        if self.closing_sends(id) {
            // closing: a send that would ask is not sent; its copy stays for the next launch
            // (maquette fermeture-non-renvoyes, owner's decision 1)
            let mut fx = Effects::default();
            self.give_answer(id, OpAnswer::SendBack(None), &mut fx);
            return fx;
        }
        self.ops.questions.push_back(Question::SendBack {
            op: id,
            question: why,
            file,
            free_name: free_name.to_string(),
        });
        self.question_asked(id)
    }

    /// Operation `id`, a move, would lose the extra data of `files` files, which `drive` cannot
    /// keep: « Données annexes perdues ».
    pub fn on_op_streams(&mut self, id: OpId, files: u64, drive: &str) -> Effects {
        let drive = self.connections_named(drive);
        self.ops.questions.push_back(Question::Streams {
            op: id,
            text: words::streams_text(files, &drive),
        });
        self.question_asked(id)
    }

    /// `text` with each server the engine wrote as its connection alone (`<sftp c1>`, not followed
    /// by a path) named as the person reads it, the connection's name (`vps-prod`), in the texts
    /// of the extra data a server cannot keep (issue 6, design-ux (a)). A path on a server, and a
    /// connection Hold no longer knows, stay as they are.
    pub(super) fn connections_named(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find('<') {
            let (before, from) = rest.split_at(start);
            out.push_str(before);
            let named = from.find('>').and_then(|end| {
                let (token, after) = from.split_at(end + 1);
                if after.starts_with('/') {
                    return None;
                }
                let at = RemoteLocation::from_path(Path::new(&format!("{token}/")))?;
                let name = &self.any_connection(at.connection)?.name;
                Some((name.clone(), after))
            });
            match named {
                Some((name, after)) => {
                    out.push_str(&name);
                    rest = after;
                }
                None => {
                    out.push('<');
                    rest = &from[1..];
                }
            }
        }
        out.push_str(rest);
        out
    }

    /// A button of « Renvoyer nginx.conf → vps-prod »: « Remplacer quand même » or « Remplacer »,
    /// « Garder les deux »; `None` is « Annuler »,
    /// which sends nothing: the operation ends « non renvoyé », not as a failure.
    pub fn answer_send_back(&mut self, op: OpId, choice: Option<SendBackChoice>) -> Effects {
        let mut fx = Effects::default();
        let shown = self.shown_question().filter(|&at| {
            matches!(&self.ops.questions[at], Question::SendBack { op: asked, .. } if *asked == op)
        });
        if shown.is_none() {
            return fx;
        }
        let choice = choice.map(|c| match c {
            SendBackChoice::Replace => Resolve::Replace,
            SendBackChoice::KeepBoth => Resolve::KeepBoth,
        });
        self.forget_question(op);
        self.give_answer(op, OpAnswer::SendBack(choice), &mut fx);
        self.tick_ops();
        fx
    }

    /// Operation `id` asks: an agent's gives its disks back until its answer, which may be long to
    /// come; the person's keeps them.
    fn question_asked(&mut self, id: OpId) -> Effects {
        let mut fx = Effects::default();
        if self.is_agent_op(id) {
            self.ops.queue.ask(id);
            self.run_queue(&mut fx);
        }
        self.tick_ops();
        fx
    }

    /// The answer to operation `id`'s question: to its thread at once, but for an agent's of the
    /// queue, whose thread goes on once its disks are free again.
    fn give_answer(&mut self, id: OpId, answer: OpAnswer, fx: &mut Effects) {
        if self.is_agent_op(id) {
            self.ops.queue.answered(id);
        }
        if !self.is_agent_op(id) || !self.ops.queue.is_waiting(id) {
            fx.op_answers.push((id, answer));
            return;
        }
        if let Some(op) = self.op_mut(id) {
            op.state = OpState::Waiting;
            op.answer = Some(answer);
        }
        self.run_queue(fx);
    }

    /// « Annuler la copie » of a question.
    fn cancel_asking(&mut self, id: OpId, fx: &mut Effects) {
        if self.is_agent_op(id) {
            self.stop_agent_op(id, fx);
        } else {
            self.forget_question(id);
            fx.op_control.push((id, OpControl::Cancel));
        }
    }

    /// A button of the conflict window, for the conflict shown, `place` among the operation's:
    /// an answer to another one does nothing (two clicks for one conflict). `all` is the box « Faire de
    /// même pour les … autres conflits ». Once every conflict is answered, the operation's
    /// thread gets the answers.
    pub fn answer_conflict(
        &mut self,
        op: OpId,
        place: usize,
        choice: ConflictChoice,
        all: bool,
    ) -> Effects {
        let mut fx = Effects::default();
        let Some(shown) = self.shown_question() else {
            return fx;
        };
        let Some(Question::Conflicts {
            op: asked,
            before,
            list,
            answers,
            refusal,
        }) = self.ops.questions.get_mut(shown)
        else {
            return fx;
        };
        if *asked != op {
            return fx;
        }
        let Some(at) =
            (answers.iter().position(Option::is_none)).filter(|&at| *before + at == place)
        else {
            return fx;
        };
        let resolve = match choice {
            ConflictChoice::Cancel => {
                self.cancel_asking(op, &mut fx);
                self.tick_ops();
                return fx;
            }
            ConflictChoice::Replace if list[at].mismatched => return fx,
            ConflictChoice::Replace => Resolve::Replace,
            ConflictChoice::Skip => Resolve::Skip,
            ConflictChoice::KeepBoth => Resolve::KeepBoth,
            ConflictChoice::Rename(name) => match names::check(&name, false) {
                Err(e) => {
                    *refusal = Some(e.text());
                    return fx;
                }
                Ok(()) => Resolve::As(name),
            },
        };
        *refusal = None;
        let for_rest = all && !matches!(resolve, Resolve::As(_));
        answers[at] = Some(resolve.clone());
        if for_rest {
            for (i, a) in answers.iter_mut().enumerate().skip(at + 1) {
                let fits = resolve != Resolve::Replace || !list[i].mismatched;
                if a.is_none() && fits {
                    *a = Some(resolve.clone());
                }
            }
        }
        if answers.iter().all(Option::is_some) {
            let given: Vec<(PathBuf, Resolve)> = list
                .iter()
                .zip(answers.iter())
                .map(|(c, a)| {
                    (
                        path::join(&c.folder, &c.name),
                        a.clone().unwrap_or(Resolve::Skip),
                    )
                })
                .collect();
            let about: Vec<About> = (list.iter())
                .map(|c| About {
                    source: c.source.clone(),
                    there: c.there,
                })
                .collect();
            self.forget_question(op);
            if let Some(o) = self.op_mut(op) {
                o.work.answered(&given, about);
            }
            self.give_answer(op, OpAnswer::Conflicts(given), &mut fx);
        }
        self.tick_ops();
        fx
    }

    /// A button of « Pas assez de place »: `None` is « Annuler la copie ».
    pub fn answer_room(&mut self, op: OpId, choice: Option<RoomChoice>) -> Effects {
        let mut fx = Effects::default();
        let shown = self.shown_question().filter(|&at| {
            matches!(&self.ops.questions[at], Question::Room { op: asked, .. } if *asked == op)
        });
        if shown.is_none() {
            return fx;
        }
        match choice {
            Some(c) => {
                self.forget_question(op);
                self.give_answer(op, OpAnswer::Room(c), &mut fx);
            }
            None => self.cancel_asking(op, &mut fx),
        }
        self.tick_ops();
        fx
    }

    /// Operation `id` would replace `ask.files` on a server that cannot promise it: « Remplacer
    /// sur … » (spec l.311, l.314; maquette `remplacer-sans-condition`).
    pub fn on_op_replace_confirm(&mut self, id: OpId, ask: &ReplaceAsk) -> Effects {
        let server = self
            .any_connection(ask.connection)
            .map_or_else(|| ask.connection.to_string(), |c| c.name.clone());
        let tz = &*self.env.tz;
        let files: Vec<(String, String)> = ask
            .files
            .iter()
            .map(|(name, size, ms)| {
                (
                    name.clone(),
                    words::replace_file_line(name, *size, &datetime_fr(*ms, tz)),
                )
            })
            .collect();
        let view = words::replace_confirm(id, ask.kind, &server, &files, ask.send_back);
        self.ops.questions.push_back(Question::ReplaceConfirm {
            op: id,
            view: Box::new(view),
        });
        self.question_asked(id)
    }

    /// A button of « Remplacer sur … »: `choice`, or `None` for « Annuler », which cancels the
    /// operation. `dont_ask`: the box of a send back of F4.
    pub fn answer_replace_confirm(
        &mut self,
        op: OpId,
        choice: Option<ReplaceChoice>,
        dont_ask: bool,
    ) -> Effects {
        let mut fx = Effects::default();
        let shown = self.shown_question().filter(|&at| {
            matches!(&self.ops.questions[at], Question::ReplaceConfirm { op: asked, .. } if *asked == op)
        });
        if shown.is_none() {
            return fx;
        }
        match choice {
            Some(choice) => {
                self.forget_question(op);
                let answer = OpAnswer::ReplaceConfirm {
                    keep_both: choice == ReplaceChoice::KeepBoth,
                    dont_ask,
                };
                self.give_answer(op, answer, &mut fx);
            }
            None => self.cancel_asking(op, &mut fx),
        }
        self.tick_ops();
        fx
    }

    /// A button of « Données annexes perdues »: « Déplacer quand même » (`anyway`), or « Annuler ».
    pub fn answer_streams(&mut self, op: OpId, anyway: bool) -> Effects {
        let mut fx = Effects::default();
        let shown = self.shown_question().filter(|&at| {
            matches!(&self.ops.questions[at], Question::Streams { op: asked, .. } if *asked == op)
        });
        if shown.is_none() {
            return fx;
        }
        if anyway {
            self.forget_question(op);
            self.give_answer(op, OpAnswer::Streams, &mut fx);
        } else {
            self.cancel_asking(op, &mut fx);
        }
        self.tick_ops();
        fx
    }

    /// Whether operation `id` is one of the person's, which the copies window's buttons act on.
    fn is_persons(&self, id: OpId) -> bool {
        self.ops.list.iter().any(|o| o.id == id && o.persons())
    }

    /// Whether operation `id`, started, is an agent's.
    fn is_agent_op(&self, id: OpId) -> bool {
        self.ops.list.iter().any(|o| o.id == id && !o.persons())
    }

    /// « Pause » on a card.
    pub fn op_pause(&mut self, id: OpId) -> Effects {
        let mut fx = Effects::default();
        if self.is_persons(id) && self.ops.queue.pause(id) {
            if let Some(op) = self.op_mut(id) {
                op.state = OpState::Paused;
                op.meter.pause();
            }
            fx.op_control.push((id, OpControl::Pause));
        }
        fx
    }

    /// « Reprendre » on a card.
    pub fn op_resume(&mut self, id: OpId) -> Effects {
        let mut fx = Effects::default();
        let now = self.now();
        if self.is_persons(id) && self.ops.queue.resume(id) {
            if let Some(op) = self.op_mut(id) {
                op.state = OpState::Running;
                let t = op.secs(now);
                op.meter.resume(t);
            }
            fx.op_control.push((id, OpControl::Resume));
        }
        fx
    }

    /// Ctrl Alt P: every operation of the person under way paused, or all resumed when all are
    /// paused; the agents' go on.
    fn pause_all(&mut self, fx: &mut Effects) {
        let running: Vec<(OpId, bool)> = self
            .ops
            .list
            .iter()
            .filter(|o| o.persons() && o.running())
            .map(|o| (o.id, o.state == OpState::Paused))
            .collect();
        let resume = !running.is_empty() && running.iter().all(|(_, paused)| *paused);
        for (id, paused) in running {
            if resume {
                fx.merge(self.op_resume(id));
            } else if !paused {
                fx.merge(self.op_pause(id));
            }
        }
    }

    /// « Annuler » on a card: a waiting operation leaves the queue, its card with it (an undo or a
    /// redo can be asked again); one under way stops, what it did staying (its end comes through
    /// [`on_op_done`](Self::on_op_done)). An agent's is stopped by
    /// [`agent_cancel`](Self::agent_cancel) only.
    pub fn op_cancel(&mut self, id: OpId) -> Effects {
        let mut fx = Effects::default();
        if !self.is_persons(id) {
            return fx;
        }
        if let Some(op) = self.leave_queue(id, &mut fx) {
            // (a resume that never started: its journal is untouched)
            self.cut_resumed(&op.work, true, None);
            self.give_back(op.origin);
        } else if self.ops.list.iter().any(|o| o.id == id && o.running()) {
            fx.op_control.push((id, OpControl::Cancel));
        }
        self.close_when_free(&mut fx);
        self.tick_ops();
        fx
    }

    /// Operation `id`, if it waits, leaves the queue, and what it held back starts.
    fn leave_queue(&mut self, id: OpId, fx: &mut Effects) -> Option<Op> {
        if !self.ops.queue.is_waiting(id) {
            return None;
        }
        self.ops.queue.remove(id);
        self.forget_question(id);
        fx.op_control.push((id, OpControl::Cancel));
        self.run_queue(fx);
        let at = self.ops.list.iter().position(|o| o.id == id)?;
        Some(self.ops.list.remove(at))
    }

    /// Stops the agent's operation `id`, not over yet: at once if it has not begun, else when its
    /// thread says so, with what it did, its question or its answer gone meanwhile.
    pub(super) fn stop_agent_op(&mut self, id: OpId, fx: &mut Effects) {
        self.stop_agent_op_now(id, fx);
        // (an operation taken out of the queue may have been the last one a close of Hold's
        // access waited for: review-qa, PR 3)
        self.close_when_free(fx);
    }

    fn stop_agent_op_now(&mut self, id: OpId, fx: &mut Effects) {
        if let Some(work) = self.take_approval(id) {
            self.agent_op_unstarted(id, work, AgentOpState::Cancelled, Outcome::default());
            return;
        }
        if let Some(op) = self.op_mut(id).filter(|o| o.started.is_some()) {
            op.state = OpState::Running;
            op.answer = None;
            self.ops.queue.stopping(id);
        }
        match self.leave_queue(id, fx) {
            Some(op) => {
                let outcome = Outcome {
                    cancelled: true,
                    ..Outcome::default()
                };
                self.agent_op_over(op, outcome);
            }
            None => {
                self.forget_question(id);
                fx.op_control.push((id, OpControl::Cancel));
            }
        }
    }

    /// Where the agent's operation `id` stands and how far it is; `None` once it is over.
    pub(super) fn agent_op_now(&self, id: OpId) -> Option<(AgentOpState, u8)> {
        let approval = |q: &Question| matches!(q, Question::Approval { op, .. } if *op == id);
        if self.ops.questions.iter().any(approval) {
            return Some((AgentOpState::Approval, 0));
        }
        let op = self.ops.list.iter().find(|o| o.id == id)?;
        let state = match op.state {
            _ if self.asks(id) => AgentOpState::Asking,
            OpState::Waiting => AgentOpState::Waiting,
            OpState::Running | OpState::Paused => AgentOpState::Running,
            OpState::Ended(how) => how.into(),
        };
        Some((state, op.percent()))
    }

    /// What the panel says of the agent's operation `id`, not over: its state, how far it is, and
    /// the line under its title.
    pub(super) fn agent_op_words(&self, id: OpId) -> (String, u8, Said) {
        let asked = self.ops.questions.iter().find(|q| q.op() == id);
        if let Some(asked) = asked {
            let said = match asked {
                // (its line says where)
                Question::Approval { .. } => Said::default(),
                Question::Room { text, .. } | Question::Streams { text, .. } => {
                    Said::plain(text.clone())
                }
                // (a person's only: F4; an agent's copy never asks « Remplacer sur … »)
                Question::SendBack { .. } | Question::ReplaceConfirm { .. } => Said::default(),
                Question::Conflicts { list, answers, .. } => {
                    let at = answers.iter().position(Option::is_none).unwrap_or(0);
                    list.get(at)
                        .map_or_else(Said::default, |c| agent_words::exists(&c.name))
                }
            };
            return (agent_words::ASKS.to_string(), 0, said);
        }
        let Some(op) = self.ops.list.iter().find(|o| o.id == id) else {
            return Default::default();
        };
        if let Some(why) = self.ops.queue.wait_reason(id) {
            let said = Said::plain(why.text());
            return (words::WAITING.to_string(), 0, said);
        }
        let card = self.card(op, Stage::Hidden, self.now());
        (card.status, card.percent, Said::plain(card.detail))
    }

    /// What an agent asks to allow, on screen: its number, its title, and the items of a deletion.
    pub(super) fn approval_shown(&self) -> Option<(OpId, &str, &[ApprovalItem])> {
        match &self.ops.questions[self.shown_question()?] {
            Question::Approval {
                op, title, items, ..
            } => Some((*op, title, items)),
            _ => None,
        }
    }

    /// An agent's operation is over: kept with the agents', out of the person's sight.
    fn agent_op_over(&mut self, mut op: Op, outcome: Outcome) {
        op.state = OpState::Ended(how_it_ended(&outcome));
        let undoes = match op.origin {
            Origin::Agent { undoes } => undoes,
            Origin::New | Origin::Undo(_) | Origin::Redo(..) => None,
        };
        let begun = op.started.is_some() && matches!(op.work, Work::Delete { .. });
        let end = AgentEnd {
            deleted: begun.then_some((op.progress.items, op.progress.total_items)),
            state: how_it_ended(&outcome).into(),
            percent: op.percent(),
            title: op.title,
            work: op.work,
            undoes,
            outcome,
        };
        self.agent_op_ended(op.id, end);
    }

    /// The end of an agent's operation: the lists follow what it did, and nothing else of the
    /// person's moves (neither the cursor, nor an alert, nor the editor, nor the history).
    fn on_agent_op_done(&mut self, op: Op, outcome: Outcome, fx: &mut Effects) {
        self.forget_touched_sizes(&op.work, &outcome.done, fx);
        self.tags_follow(&outcome.done);
        self.results_follow(&op.work, &outcome, fx);
        self.agent_op_over(op, outcome);
        self.run_queue(fx);
        self.tick_ops();
        self.follow_preview(fx);
    }

    /// « Fermer » on a card in error.
    pub fn op_dismiss(&mut self, id: OpId) {
        if let Some(op) = self.op_mut(id)
            && op.ended()
        {
            op.dismissed = true;
        }
        self.tick_ops();
    }

    /// « Réduire dans la barre de titre » (`Minimized`), a click on the indicator (`Open`).
    pub fn ops_window(&mut self, window: OpsWindow) {
        if self.ops.window != OpsWindow::Closed && window != OpsWindow::Closed {
            self.ops.window = window;
        }
    }

    /// Operation `id` is over: its card says how; what it did goes to the history (a
    /// permanent deletion does not undo); its alerts go to its tab's alert line; the cursor
    /// goes to what it made, renamed or brought back in the folder open. An agent's does none of
    /// that ([`agent_op`](Self::agent_op) says how it went).
    pub fn on_op_done(&mut self, id: OpId, outcome: Outcome) -> Effects {
        let mut outcome = outcome;
        let absent = self.kept_delete_done(id, &mut outcome);
        self.kept_olds_add(&outcome, crate::sizes_cache::now_secs() * 1000);
        let mut fx = self.op_over(id, outcome);
        if let Some(absent) = absent
            && let Some(op) = self.ops.list.iter_mut().find(|o| o.id == id)
        {
            let done = op
                .result
                .clone()
                .unwrap_or_else(|| words::done_detail(&op.work, &op.title));
            op.result = Some(format!("{done} · {absent}"));
        }
        self.closing_op_done(id, &mut fx);
        self.close_when_free(&mut fx);
        fx
    }

    fn op_over(&mut self, id: OpId, mut outcome: Outcome) -> Effects {
        // (a server the files' extra data could not go to is named as the person reads it)
        outcome.no_streams = (outcome.no_streams.take()).map(|t| self.connections_named(&t));
        outcome.fatal = (outcome.fatal.take()).map(|t| self.connections_named(&t));
        let mut fx = Effects::default();
        let now = self.now();
        self.ops.queue.remove(id);
        self.forget_question(id);
        let Some(at) = self.ops.list.iter().position(|o| o.id == id) else {
            self.run_queue(&mut fx);
            return fx;
        };
        let tab = match self.ops.list[at].asker {
            Asker::Person(tab) => tab,
            Asker::Agent(_) => {
                let op = self.ops.list.remove(at);
                self.on_agent_op_done(op, outcome, &mut fx);
                return fx;
            }
        };
        // (a resume that did not happen: its cut copy comes back — review C6)
        let work = self.ops.list[at].work.clone();
        self.cut_resumed(&work, outcome.cut_kept, outcome.fatal.clone());
        // (closed without a card: a window or the alert line says it)
        let own = self.ops.list[at].work.archive();
        let archive = outcome.archive.as_deref().or(own).map(Path::to_path_buf);
        if let Some(archive) = archive
            && !outcome.cancelled
            && (outcome.program || outcome.locked.is_some())
        {
            let op = self.ops.list.remove(at);
            if outcome.program {
                let (p, t) = self.locate(tab).unwrap_or_else(|| self.active());
                self.say(p, t, alerts::PROGRAM_NOT_RUN);
            } else {
                self.ops.held.push(Held {
                    id,
                    work: op.work,
                    asker: op.asker,
                    origin: op.origin,
                    queued: op.queued,
                    clear_clip: op.clear_clip,
                });
                let wrong = outcome.locked == Some(true);
                self.ask_password(archive, wrong, Waiting::Op(id));
            }
            self.run_queue(&mut fx);
            self.tick_ops();
            return fx;
        }
        // (once: with an account taken for that server, the share refusing again is the
        // operation's own failure, on its card; so is a share on no server)
        if let Some(share) = outcome.account.clone().filter(|_| !outcome.cancelled)
            && self.may_ask_account(&share)
        {
            let op = self.ops.list.remove(at);
            self.ops.held.push(Held {
                id,
                work: op.work,
                asker: op.asker,
                origin: op.origin,
                queued: op.queued,
                clear_clip: op.clear_clip,
            });
            self.ask_account_for_op(&share, tab, id);
            self.run_queue(&mut fx);
            self.tick_ops();
            return fx;
        }
        let result = how_it_ended(&outcome);
        let op = &mut self.ops.list[at];
        op.state = OpState::Ended(result);
        op.ended = Some(now);
        op.failures = outcome.failed.clone();
        op.fatal = outcome.fatal.clone();
        op.links = outcome.links;
        op.server = ServerEnd {
            verified: outcome.verified,
            kept_sources: outcome.kept_sources.clone(),
            kept_old: outcome.kept_old.clone(),
            restarted: outcome.restarted,
        };
        op.result = match (&op.work, outcome.done.last()) {
            (Work::Check { archives }, _) => Some(words::checked(
                archives.len(),
                outcome.files,
                (outcome.unverified, outcome.open_ended),
            )),
            // (under the name it has; in a folder made for it, the last thing made there)
            (Work::Compress { .. }, Some(Done::Created { path })) => {
                path::file_name(path).map(words::compressed)
            }
            (Work::Compress { .. }, Some(Done::Unpacked { made, .. })) => made
                .last()
                .and_then(|(rel, _)| rel.to_str()?.rsplit('\\').next())
                .map(words::compressed),
            _ => None,
        };
        let (work, title, origin) = (op.work.clone(), op.title.clone(), op.origin.clone());
        let record = |title: String| Record {
            work: work.clone(),
            title,
            done: outcome.done.clone(),
            seen: outcome.seen.clone(),
            order: 0,
        };
        // (refused, or cancelled, before it did anything: it can be asked again)
        let unbegun = (outcome.fatal.is_some() || outcome.cancelled) && outcome.done.is_empty();
        match origin {
            // (a resume is not undone: decision 130)
            Origin::New if !matches!(work, Work::Delete { .. } | Work::Resume { .. }) => {
                // (a send back is not undone: its `done` would make Ctrl Z delete the
                // server's file it just sent)
                if changes(&work) {
                    self.ops.history.push(record(title.clone()));
                }
                // Shift F4's file opens in the editor (not when Ctrl Y makes it again)
                if let (Work::NewFile { .. }, [Done::Created { path }, ..]) =
                    (&work, outcome.done.as_slice())
                {
                    self.edit(tab, path.clone(), &mut fx);
                }
                // a pasted text or picture: its rename in place opens in the tab pasted into,
                // once its list shows it (not when Ctrl Y writes it again)
                if let (Work::Paste { .. }, [Done::Created { path }, ..]) =
                    (&work, outcome.done.as_slice())
                    && let (Some(dir), Some(name)) = (path::parent(path), path::file_name(path))
                    && let Some((p, t)) = self.locate(tab)
                {
                    self.tab_mut(p, t).rename_made = Some((dir, name.into()));
                }
                // « Supprimer les fichiers compressés » (`archives.deleteAfter`): to the bin, once
                // the archive is made whole
                if let Work::Compress {
                    sources,
                    delete_after: true,
                    ..
                } = &work
                    && result == pace::Outcome::Done
                {
                    self.start_once(
                        Work::Recycle {
                            sources: sources.clone(),
                        },
                        tab,
                        &mut fx,
                    );
                }
            }
            // (an agent's: gone above)
            Origin::New | Origin::Agent { .. } => {}
            Origin::Undo(_) | Origin::Redo(..) if unbegun => self.give_back(origin),
            // (a copy or a move whose every item was refused, gone for one: nothing would be left of it)
            Origin::Redo(..)
                if matches!(work, Work::Transfer { .. } | Work::Duplicate { .. })
                    && outcome.done.is_empty()
                    && !outcome.failed.is_empty() =>
            {
                self.give_back(origin);
            }
            Origin::Undo(mut undone) => {
                if !outcome.done.is_empty() {
                    undone.work.undone(&outcome);
                    self.ops.history.push_redo(*undone);
                }
            }
            Origin::Redo(..) => self.ops.history.push(record(title.clone())),
        }
        if self.ops.list[at].clear_clip && result == pace::Outcome::Done {
            fx.clip.push(super::ClipJob::Clear);
        }
        // (F4 on a server's file: its edition's copy, received, opens in the editor; the hub
        // watches its folder from then on, and each save sends it back)
        if let (Work::ReceiveToEdit { file, .. }, Some(copy), pace::Outcome::Done) =
            (&work, &outcome.copy, result)
        {
            self.edition_opened(tab, file, copy, &mut fx);
        }
        if let Work::SendBack { .. } = &work {
            self.edition_sent(id, outcome.send_back.as_ref(), &mut fx);
            self.unsent_sent(id, outcome.send_back.as_ref(), &mut fx);
        }
        let opened = match &work {
            Work::OpenMember { member, .. } => Some(member.name().to_string()),
            Work::Receive { file, .. } => path::file_name(file).map(str::to_string),
            _ => None,
        };
        if let (Some(name), Some(copy), pace::Outcome::Done) = (opened, &outcome.copy, result) {
            fx.open.push(OpenJob {
                tab,
                path: copy.clone(),
                name,
                from_archive: true,
            });
        }
        self.op_alerts(&work, &outcome, tab);
        self.forget_touched_sizes(&work, &outcome.done, &mut fx);
        self.tags_follow(&outcome.done);
        self.follow_done(&outcome.done, &work);
        if let Some((p, t)) = self.locate(tab) {
            self.rename_made(p, t);
        }
        self.results_follow(&work, &outcome, &mut fx);
        self.relist_servers(&work, &mut fx);
        self.run_queue(&mut fx);
        self.tick_ops();
        self.follow_preview(&mut fx);
        fx
    }

    /// A server's folder has no watch: once F5 or F6 is over, the panes on the server's folders
    /// it wrote in (or moved out of) are listed again, so that what Hold sent shows at once
    /// (spec l.179).
    fn relist_servers(&mut self, work: &Work, fx: &mut Effects) {
        let Work::Transfer {
            mode,
            sources,
            dest,
            flat,
            ..
        } = work
        else {
            return;
        };
        // (and the subfolders a flat view's files went to)
        let kept: std::collections::BTreeSet<PathBuf> = (flat.iter())
            .flat_map(|from| sources.iter().map(|s| from.folder(dest, &s.path)))
            .collect();
        // (the destination is a folder, or the new path of one entry: its folder)
        let mut folders: Vec<&Path> = vec![dest.as_path()];
        folders.extend(dest.parent());
        folders.extend(kept.iter().map(PathBuf::as_path));
        if *mode == Mode::Move {
            folders.extend(sources.iter().filter_map(|s| s.path.parent()));
        }
        folders.retain(|f| crate::remote::RemoteLocation::from_path(f).is_some());
        if folders.is_empty() {
            return;
        }
        let showing: Vec<(usize, usize)> = (self.panes.iter().enumerate())
            .flat_map(|(p, pane)| (0..pane.tabs.len()).map(move |t| (p, t)))
            .filter(|&(p, t)| {
                let here = self.tab(p, t).path();
                folders.iter().any(|f| path::same(f, here))
            })
            .collect();
        for (p, t) in showing {
            self.relist(p, t, true, fx);
        }
    }

    fn op_alerts(&mut self, work: &Work, outcome: &Outcome, tab: TabId) {
        let failure = outcome
            .failed
            .first()
            .map(|f| f.message.clone())
            .or(outcome.fatal.clone());
        let alert = match (work, failure) {
            (Work::Rename { from, .. }, Some(message)) => Some(alerts::rename_failed(
                path::file_name(from).unwrap_or_default(),
                &message,
            )),
            // (S3 without If-Match: both objects stay, and the person is told where)
            (Work::Rename { from, to }, None) if !outcome.kept_sources.is_empty() => {
                let server = RemoteLocation::from_path(from)
                    .and_then(|at| self.any_connection(at.connection))
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                Some(alerts::renamed_old_kept(
                    path::file_name(from).unwrap_or_default(),
                    path::file_name(to).unwrap_or_default(),
                    &server,
                ))
            }
            // (the sentence says it all: « « x » est ouvert dans un autre programme : … »)
            (Work::MultiRename { .. }, Some(message)) => Some(alerts::sentence(&message)),
            (
                Work::NewFolder { path: at }
                | Work::NewFile { path: at }
                | Work::Paste { path: at, .. },
                Some(message),
            ) => Some(alerts::create_failed(
                path::file_name(at).unwrap_or_default(),
                &message,
            )),
            (Work::Steps(_), _) if outcome.changed > 0 => {
                Some(alerts::undo_incomplete(outcome.changed))
            }
            _ => None,
        };
        // (a small copy is over before its card shows)
        let alert = alert.or_else(|| outcome.no_streams.as_deref().map(alerts::sentence));
        if let Some(alert) = alert {
            let (p, t) = self.locate(tab).unwrap_or_else(|| self.active());
            self.tab_mut(p, t).alert = Some(alert);
        }
    }

    /// The folder sizes an operation made wrong are forgotten: in every list, the row of the
    /// folder that holds a path it wrote, moved or took away shows « … » and its folder is
    /// walked again (`<DOSSIER>` if it is no longer in the list); the kept sizes of those
    /// paths and of every folder above them go.
    fn forget_touched_sizes(&mut self, work: &Work, done: &[Done], fx: &mut Effects) {
        let mut touched: Vec<PathBuf> = done
            .iter()
            .flat_map(|d| match d {
                Done::Copied { to, .. } | Done::Stayed { to, .. } | Done::Restored { to, .. } => {
                    vec![to.clone()]
                }
                Done::Moved { from, to } | Done::Renamed { from, to } => {
                    vec![from.clone(), to.clone()]
                }
                Done::RenamedAll { dir, names } => (names.iter())
                    .flat_map(|(from, to)| [path::join(dir, from), path::join(dir, to)])
                    .collect(),
                Done::Binned { from, .. } => vec![from.clone()],
                Done::Created { path } | Done::Unpacked { path, .. } => vec![path.clone()],
            })
            .collect();
        if let Work::Delete { sources, .. } = work {
            touched.extend(sources.iter().map(|s| s.path.clone()));
        }
        for x in &touched {
            self.forget_kept_with_parents(x);
        }
        for p in 0..self.panes.len() {
            for t in 0..self.panes[p].tabs.len() {
                let dir = self.tab(p, t).path().to_path_buf();
                let mut changed = false;
                for name in touched.iter().filter_map(|x| name_under(&dir, x)) {
                    let tab = self.tab_mut(p, t);
                    if tab.sizes.get(&name).is_none() {
                        continue;
                    }
                    changed = true;
                    let shown = tab
                        .list
                        .entries
                        .iter()
                        .find(|e| e.is_dir() && *e.name == *name)
                        .map(|e| e.name.clone());
                    match shown {
                        Some(name) => self.walk_name(p, t, name, fx),
                        None => tab.sizes.forget(&name),
                    }
                }
                if changed {
                    self.rows_changed(p, t);
                }
            }
        }
    }

    /// Whether operations are in the state (under way, waiting, or a card still shown): the
    /// engine calls [`tick_ops`](Self::tick_ops) a few times a second while there are.
    pub fn has_ops(&self) -> bool {
        !self.ops.list.is_empty()
    }

    /// The cursor goes to what an operation made, renamed or brought back, in every tab
    /// whose folder holds it: at once if its entry is there, else when the watch brings it.
    /// Under the viewer, the active tab's cursor stays on the file shown, or follows its new
    /// name.
    fn follow_done(&mut self, done: &[Done], work: &Work) {
        let viewing = self.viewing_cursor().then(|| self.active());
        if let (Some((p, t)), Some(viewed)) = (viewing, self.viewed()) {
            let name = done.iter().find_map(|d| match d {
                Done::Renamed { from, to } if path::same(from, &viewed) => path::file_name(to),
                _ => None,
            });
            if let Some(name) = name {
                self.expect(p, t, name.into());
            }
        }
        let made: Vec<PathBuf> = match work {
            Work::Rename { .. }
            | Work::NewFolder { .. }
            | Work::NewFile { .. }
            | Work::Paste { .. }
            | Work::Steps(_) => done
                .iter()
                .filter_map(|d| match d {
                    Done::Renamed { to, .. }
                    | Done::Moved { to, .. }
                    | Done::Restored { to, .. } => Some(to.clone()),
                    Done::Created { path } | Done::Unpacked { path, .. } => Some(path.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let Some(first) = made.first() else {
            return;
        };
        let (Some(folder), Some(name)) = (path::parent(first), path::file_name(first)) else {
            return;
        };
        let name: Arc<str> = name.into();
        for p in 0..self.panes.len() {
            for t in 0..self.panes[p].tabs.len() {
                if viewing != Some((p, t)) && path::same(self.tab(p, t).path(), &folder) {
                    self.expect(p, t, name.clone());
                }
            }
        }
    }

    /// The cursor of tab `t` of pane `p` goes to the entry `name`: now if the list shows it,
    /// else as soon as a change of the watch brings it.
    pub(super) fn expect(&mut self, p: usize, t: usize, name: Arc<str>) {
        let tab = self.tab_mut(p, t);
        let shown = tab.list.order.iter().any(|&i| {
            tab.list
                .entries
                .get(i as usize)
                .is_some_and(|e| *e.name == *name)
        });
        if shown {
            tab.expect = None;
            tab.cursor.target = Target::Entry(name);
            tab.find_cursor();
        } else {
            tab.expect = Some(name);
        }
    }

    /// Ctrl Z: the last operation done is undone, as an operation of its own (« Annuler :
    /// … »). Nothing to undo: nothing.
    fn undo(&mut self, fx: &mut Effects) {
        let Some(record) = self.ops.history.take_undo() else {
            return;
        };
        let steps = inverse(&record.done, &record.seen);
        // (a server has no recycle bin: what the undo takes away there is deleted for good,
        // through the « Supprimer définitivement » window, only while it is as it was left.
        // Nothing of the undo runs before the window is confirmed; closed, it can be asked
        // again)
        let mut sources = Vec::new();
        for step in &steps {
            let (path, stamp) = match step {
                Step::Recycle(path, stamp)
                | Step::RecycleCopy {
                    path, seen: stamp, ..
                }
                | Step::RecycleMade {
                    path, seen: stamp, ..
                } if RemoteLocation::from_path(path).is_some() => (path, stamp),
                _ => continue,
            };
            // (what it cannot know as it was left is not deleted: the step counts it as changed.
            // A folder a copy filled is known by what it put in it)
            let is_dir = match (step, stamp) {
                (Step::RecycleMade { made, .. }, _) if !made.is_empty() => true,
                (_, Some(stamp)) => stamp.dir,
                (_, None) => continue,
            };
            sources.push(Source {
                name: path::file_name(path).unwrap_or_default().to_string(),
                is_dir,
                path: path.clone(),
            });
        }
        let (p, t) = self.active();
        if !sources.is_empty() {
            self.open_delete_of(p, t, sources, true, fx);
            if let Some(d) = &mut self.ops.dialog {
                // (never into an archive the active tab is in: these are a server's)
                d.into = None;
                d.out = None;
                self.ops.undo_delete = Some(UndoDelete {
                    check: d.check,
                    record: Box::new(record),
                    steps,
                });
            } else {
                self.ops.history.give_back_undo(record);
            }
            return;
        }
        let tab = self.tab(p, t).id;
        self.start_op(
            Work::Steps(steps),
            tab,
            Origin::Undo(Box::new(record)),
            false,
            fx,
        );
    }

    /// What finished operation `op`'s card offers to delete: the sources it kept, or the old
    /// files it put aside; `None` when there is none, or no such card.
    pub(super) fn op_kept(&self, op: OpId, kind: KeptKind) -> Option<Vec<PathBuf>> {
        let o = self.ops.list.iter().find(|o| o.id == op)?;
        let paths = match kind {
            KeptKind::Sources => o.server.kept_sources.clone(),
            KeptKind::Olds => o.server.kept_old.clone(),
        };
        (!paths.is_empty()).then_some(paths)
    }

    /// The « Supprimer définitivement » window just opened says the server's `limit`, and
    /// deletes only the server's files (never into an archive the active tab is in); its
    /// number, if it is open.
    pub(super) fn kept_window(&mut self, limit: String) -> Option<u64> {
        let d = self.ops.dialog.as_mut()?;
        if d.kind != DialogKind::Delete {
            return None;
        }
        d.into = None;
        d.out = None;
        d.limit = Some(limit);
        Some(d.check)
    }

    /// The undo a « Supprimer définitivement » window waited for, closed without it: it can be
    /// asked again.
    fn give_back_undo_delete(&mut self) {
        if let Some(undo) = self.ops.undo_delete.take() {
            self.ops.history.give_back_undo(*undo.record);
        }
    }

    /// Ctrl Y: the last operation undone is done again as it was asked, its conflicts
    /// answered as they were.
    fn redo(&mut self, fx: &mut Effects) {
        let Some((record, taken)) = self.ops.history.take_redo() else {
            return;
        };
        let tab = self.tab(self.active().0, self.active().1).id;
        let work = record.work.clone();
        self.start_op(work, tab, Origin::Redo(Box::new(record), taken), false, fx);
    }

    /// Shift F6: the entry under the cursor is renamed in the list.
    pub(super) fn rename_begin(&mut self, p: usize, t: usize) {
        if self.editing(p, t).is_none() && self.refused_inside(p, t) {
            return;
        }
        let tab = self.tab(p, t);
        let Some(e) = tab.list.entry_at(tab.cursor.row, tab.up()) else {
            return;
        };
        // (the row under the cursor found in an archive, whatever the marks: read only there)
        if tab.result_member(&e.name).is_some() {
            self.say(p, t, alerts::ARCHIVE_READ_ONLY);
            return;
        }
        // (a folder of a server that cannot rename one, S3: said before the field opens; spec,
        // « Ce qui change selon le type », recette 5.6)
        if e.is_dir()
            && crate::remote::RemoteLocation::from_path(tab.path())
                .is_some_and(|at| !at.kind.allows().rename_folder)
        {
            self.say(p, t, crate::remote::kind::refusal::S3_FOLDER_RENAME);
            return;
        }
        let renaming = super::tab::Renaming {
            name: e.name.clone(),
            is_dir: e.is_dir(),
            refusal: None,
            pending: None,
        };
        self.tab_mut(p, t).rename = Some(renaming);
    }

    /// Enter in the rename field (`next`: Tab, which then renames the next row). A name
    /// unchanged closes the field; a refused one keeps it open with its bubble. In a results
    /// tab, whose list does not hold the result's folder, the field stays open while the name
    /// is looked for there ([`on_rename_check`](Self::on_rename_check)).
    pub fn rename_commit(&mut self, tab: TabId, text: &str, next: bool) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        let Some(r) = self.tab(p, t).rename.clone() else {
            return fx;
        };
        // (a search's result is named by its whole path: its name is the last part)
        let shown = crate::entry::shown_name(&r.name);
        if text != shown {
            let results = self.tab(p, t).shows_results();
            let refusal = names::check(text, false).err().or_else(|| {
                // (a results tab lists whole paths: its folder is looked at on disk below)
                (!results)
                    .then(|| names::exists_here(&self.tab(p, t).list.entries, text, Some(&r.name)))
                    .flatten()
                    .map(|e| NameRefusal::Exists(e.name.to_string()))
            });
            if let Some(refusal) = refusal {
                if let Some(r) = &mut self.tab_mut(p, t).rename {
                    r.refusal = Some(refusal.text());
                    r.pending = None;
                }
                return fx;
            }
            let from = path::join(self.tab(p, t).path(), &r.name);
            let dir = path::parent(&from).unwrap_or_else(|| self.tab(p, t).path().to_path_buf());
            let to = path::join(&dir, text);
            // (only the case changed: the same file, which Windows does not count as taken)
            if results && !path::same(&from, &to) {
                let check = self.next_window();
                if let Some(r) = &mut self.tab_mut(p, t).rename {
                    r.pending = Some(super::tab::PendingRename {
                        check,
                        from,
                        to: to.clone(),
                        next,
                    });
                }
                fx.rename_checks.push(RenameCheckJob { tab, check, to });
                return fx;
            }
            let work = match self.editing(p, t) {
                // (in an archive Hold changes: through the queue, « Mise à jour de a.zip »)
                Some(place) => Work::EditArchive {
                    edit: ArchiveEdit::Rename {
                        from: super::archives::member(&place, &r.name, r.is_dir, 0).path,
                        name: text.to_string(),
                    },
                    archive: place.file,
                },
                None => Work::Rename { from, to },
            };
            self.start_op(work, tab, Origin::New, false, &mut fx);
        }
        self.rename_done(p, t, next, &mut fx);
        fx
    }

    /// Whether the name committed with `check` in the rename field of `tab` is taken in the
    /// result's folder: `existing` is the name found there, as on disk. Taken, the field stays
    /// open with « « nom » existe déjà ici. »; free, the rename starts and the field closes as
    /// [`rename_commit`](Self::rename_commit) does. Late (another commit, the field closed):
    /// nothing.
    pub fn on_rename_check(&mut self, tab: TabId, check: u64, existing: Option<String>) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        let Some(r) = &mut self.tab_mut(p, t).rename else {
            return fx;
        };
        let Some(pending) = r.pending.take_if(|q| q.check == check) else {
            return fx;
        };
        if let Some(name) = existing {
            r.refusal = Some(NameRefusal::Exists(name).text());
            return fx;
        }
        let work = Work::Rename {
            from: pending.from,
            to: pending.to,
        };
        self.start_op(work, tab, Origin::New, false, &mut fx);
        self.rename_done(p, t, pending.next, &mut fx);
        fx
    }

    /// The rename field closes; `next` (Tab): the next row is renamed.
    fn rename_done(&mut self, p: usize, t: usize, next: bool, fx: &mut Effects) {
        self.tab_mut(p, t).rename = None;
        if next {
            self.move_cursor(p, t, |row, _| row.saturating_add(1));
            self.rename_begin(p, t);
        }
        self.follow_preview(fx);
    }

    /// Escape, a click elsewhere: the field closes, the name stays.
    pub fn rename_cancel(&mut self, tab: TabId) {
        if let Some((p, t)) = self.locate(tab) {
            self.tab_mut(p, t).rename = None;
        }
    }

    /// `md <nom>`: the folder made as F7 makes it, without a window; a name refused goes to
    /// the alert line.
    pub(super) fn make_dir(&mut self, typed: &str, fx: &mut Effects) {
        let (p, t) = self.active();
        if self.refused_inside(p, t) {
            return;
        }
        let cwd = self.tab(p, t).path().to_path_buf();
        let typed = self.env.vars.expand(typed);
        // the names under the root, as typed
        let body = match typed.as_bytes() {
            [l, b':', ..] if l.is_ascii_alphabetic() => &typed[2..],
            _ => typed.trim_start_matches(['\\', '/']),
        };
        let checked = body
            .split(['\\', '/'])
            .filter(|n| !n.is_empty() && *n != "." && *n != "..")
            .try_for_each(|n| names::check(n, false));
        let at = crate::command::resolve(&cwd, &typed);
        match (checked, at) {
            (Ok(()), Some(at)) if !path::same(&at, &cwd) => {
                let tab = self.tab(p, t).id;
                self.start_op(Work::NewFolder { path: at }, tab, Origin::New, false, fx);
            }
            (Err(e), _) => {
                self.tab_mut(p, t).alert = Some(alerts::create_failed(&typed, &e.text()))
            }
            _ => {
                self.tab_mut(p, t).alert = Some(alerts::create_failed(
                    &typed,
                    &NameRefusal::Forbidden.text(),
                ));
            }
        }
    }

    /// The copies window follows its cards, the person's operations: it opens when a card shows
    /// (an operation past 600 ms), stays tucked away once tucked, except for a question or an
    /// error, and closes when its last card goes. Ended operations whose card is gone are
    /// forgotten. The engine calls it a few times a second while operations exist. Returns
    /// whether the window or a card changed.
    pub fn tick_ops(&mut self) -> bool {
        let now = self.now();
        let asking: Vec<OpId> = self.ops.questions.iter().map(Question::op).collect();
        let mut changed = false;
        let mut reopen = false;
        let mut shows = false;
        for op in self.ops.list.iter_mut().filter(|o| o.persons()) {
            let stage = op.stage(now, asking.contains(&op.id));
            if stage != op.seen {
                changed = true;
                let alarm = matches!(stage, Stage::Asking | Stage::Result(pace::Outcome::Failed));
                if alarm || op.seen == Stage::Hidden {
                    reopen |= alarm;
                    shows |= stage != Stage::Hidden;
                }
                op.seen = stage;
            }
        }
        let before = self.ops.list.len();
        self.ops
            .list
            .retain(|o| !(o.ended() && o.seen == Stage::Hidden));
        changed |= before != self.ops.list.len();
        let window = self.ops.window;
        let mut persons = self.ops.list.iter().filter(|o| o.persons());
        let visible = persons.clone().any(|o| o.seen != Stage::Hidden);
        let waiting = persons.any(|o| self.ops.queue.is_waiting(o.id));
        // (a cut copy's card keeps the window — PR 13 review B1)
        let cuts = self.cuts_shown();
        self.ops.window = match window {
            _ if !visible && !waiting && !cuts => OpsWindow::Closed,
            OpsWindow::Closed if shows => OpsWindow::Open,
            OpsWindow::Minimized if reopen => OpsWindow::Open,
            w => w,
        };
        changed || window != self.ops.window
    }

    /// What the snapshot shows of the person's operations, at this moment.
    pub(crate) fn ops_view(&self) -> OpsView {
        let now = self.now();
        let question = (self.shown_question()).map(|at| &self.ops.questions[at]);
        let agents = question.filter(|q| self.is_agents(q));
        let asking: Vec<OpId> = self.ops.questions.iter().map(Question::op).collect();
        let mut cards = Vec::new();
        let mut waiting = Vec::new();
        for op in self.ops.list.iter().filter(|o| o.persons()) {
            if self.ops.queue.is_waiting(op.id) {
                if let Some(reason) = self.ops.queue.wait_reason(op.id) {
                    waiting.push(OpCard {
                        id: op.id,
                        title: self.with_addresses(&op.title),
                        state: CardState::Waiting,
                        percent: 0,
                        status: words::WAITING.to_string(),
                        detail: reason.text_named(|id| self.book.name_of(id).map(String::from)),
                        errors: Vec::new(),
                        close: false,
                        end: None,
                        actions: Vec::new(),
                    });
                }
                continue;
            }
            let stage = op.stage(now, asking.contains(&op.id));
            if stage == Stage::Hidden {
                continue;
            }
            cards.push(self.card(op, stage, now));
        }
        let running: Vec<&Op> = self
            .ops
            .list
            .iter()
            .filter(|o| o.running() && cards.iter().any(|c| c.id == o.id))
            .collect();
        let all = cards.len() + waiting.len();
        let minimized = self.ops.window == OpsWindow::Minimized;
        // (only cut copies left: what waits there, not a copy stuck at 0 % — decision 140)
        let cuts_only = (minimized && all == 0 && self.cuts_shown()).then(|| {
            let n = self.ops.cut.len();
            Indicator {
                percent: 0,
                percent_text: format!("{n} {}", if n == 1 { "coupée" } else { "coupées" }),
                time: None,
                more: None,
                label: format!("Copies coupées · {n}"),
            }
        });
        let indicator = (minimized && all > 0).then(|| {
            let (done, total) = running.iter().fold((0.0, 0.0), |(d, t), o| {
                let (a, b) = if o.by_items() {
                    (o.progress.items, o.progress.total_items)
                } else {
                    (o.progress.bytes, o.progress.total_bytes)
                };
                (d + a as f64, t + b as f64)
            });
            let percent = if total > 0.0 {
                ((done / total) * 100.0).floor().min(100.0) as u8
            } else {
                0
            };
            let paused = !running.is_empty() && running.iter().all(|o| o.state == OpState::Paused);
            let time = if paused {
                Some(words::PAUSED.to_string())
            } else {
                let rate: f64 = running
                    .iter()
                    .filter(|o| !o.by_items())
                    .filter_map(|o| o.meter.rate(o.secs(now)))
                    .sum();
                let left: u64 = running
                    .iter()
                    .filter(|o| !o.by_items())
                    .map(|o| o.progress.total_bytes.saturating_sub(o.progress.bytes))
                    .sum();
                pace::eta_secs(left, (rate > 0.0).then_some(rate)).map(pace::eta_fr)
            };
            Indicator {
                percent,
                percent_text: words::percent(percent),
                time,
                more: (!waiting.is_empty()).then(|| format!("+{}", waiting.len())),
                label: words::indicator_label(percent, waiting.len()),
            }
        });
        let (cut, cut_note, cut_header) = match self.cut_view(self.cuts_shown()) {
            Some((cards, note, header)) => (cards, Some(note), Some(header)),
            None => (Vec::new(), None, None),
        };
        OpsView {
            window: self.ops.window,
            header: cut_header.unwrap_or_else(|| words::header(running.len(), all)),
            waiting_button: (!waiting.is_empty()).then(|| words::waiting_button(waiting.len())),
            cards,
            waiting,
            indicator: indicator.or(cuts_only),
            question: self
                .unsent_question()
                .or_else(|| question.map(|q| self.question_view(q))),
            asked_by: agents.and_then(|q| self.agents.name_of(q.op())),
            asked_for: (agents.filter(|q| !matches!(q, Question::Approval { .. })))
                .and_then(|q| Some(self.agents.op(q.op())?.words.asks.tip.clone())),
            can_undo: self.ops.history.can_undo(),
            can_redo: self.ops.history.can_redo(),
            cut,
            cut_note,
        }
    }

    /// Whether `work` goes at the speed limit: copies and moves, with a limit set
    /// (`copies.speedLimit`; not the extraction, nor the compression).
    fn limited(&self, work: &Work) -> bool {
        self.prefs.copies.speed_limit.is_some()
            && matches!(
                work,
                Work::Transfer { .. } | Work::Duplicate { .. } | Work::Resume { .. }
            )
    }

    fn card(&self, op: &Op, stage: Stage, now: Instant) -> OpCard {
        let percent = op.percent();
        let (state, status, detail) = match (stage, op.state) {
            (Stage::Result(pace::Outcome::Done), _) => (
                CardState::Done,
                // (every file compared by its hash, design-ux PR 9)
                match op.server.verified {
                    true => "vérifié",
                    false => "fini",
                }
                .to_string(),
                match &op.result {
                    Some(result) => result.clone(),
                    None => words::done_detail(&op.work, &op.title),
                },
            ),
            // (a send back the person did not let go: « non renvoyé », design-ux, PR 8b1)
            (Stage::Result(pace::Outcome::Cancelled), _) => {
                let status = match op.work {
                    Work::SendBack { .. } => words::not_done_word(&op.work, false),
                    _ => "annulé",
                };
                (CardState::Cancelled, status.to_string(), String::new())
            }
            (Stage::Result(pace::Outcome::Failed), _) => (
                CardState::Errors,
                "erreurs".to_string(),
                match &op.fatal {
                    Some(m) => words::impossible(&op.work, m),
                    None => words::not_done(&op.work, op.failures.len()),
                },
            ),
            (Stage::Asking, _) => (CardState::Asking, words::percent(percent), String::new()),
            (_, OpState::Paused) => (
                CardState::Paused,
                words::percent(percent),
                words::PAUSED.to_string(),
            ),
            _ => {
                let nothing = op.progress.total_bytes == 0 && op.progress.total_items == 0;
                let detail = if op.progress.verifying.is_some() {
                    words::verifying(percent)
                } else if op.progress.planning || nothing {
                    words::PREPARING.to_string()
                } else if op.by_items() {
                    words::items_detail(op.progress.items, op.progress.total_items)
                } else {
                    match op.meter.rate(op.secs(now)) {
                        Some(rate) => {
                            let left = op.progress.total_bytes.saturating_sub(op.progress.bytes);
                            let eta = pace::eta_secs(left, Some(rate)).map(pace::eta_fr);
                            let speed = pace::speed_fr(rate);
                            let speed = match self.limited(&op.work) {
                                true => words::limited(&speed),
                                false => speed,
                            };
                            let detail = words::running_detail(&speed, eta.as_deref());
                            // (a reception says its source first: `depuis aws-perso · …`)
                            match self.received_from(&op.work) {
                                Some(from) => format!("depuis {from} · {detail}"),
                                None => detail,
                            }
                        }
                        None => words::PREPARING.to_string(),
                    }
                };
                (CardState::Running, words::percent(percent), detail)
            }
        };
        let detail = match state {
            CardState::Done | CardState::Errors if op.links > 0 => {
                detail + &words::links_skipped(op.links)
            }
            _ => detail,
        };
        let (end, actions) = match state {
            CardState::Done => self.server_end(&op.server),
            _ => (None, Vec::new()),
        };
        OpCard {
            id: op.id,
            // (a remote path is written as its address: `→ sftp://vps-prod/var/www/site`)
            title: self.with_addresses(&op.title),
            state,
            percent,
            status,
            detail: self.with_addresses(&detail),
            // (and a server's path in a failure, never `<sftp c1>`: acceptance 16:00Z)
            errors: op
                .failures
                .iter()
                .map(|f| crate::ops::Failure {
                    name: self.with_addresses(&f.name),
                    message: self.with_addresses(&f.message),
                    ..f.clone()
                })
                .collect(),
            close: state == CardState::Errors
                || (state == CardState::Done && (op.stays() || !actions.is_empty())),
            end,
            actions,
        }
    }

    /// A finished copy with a server's end line and buttons: what it kept there, which the person
    /// deletes from the card, and the files sent again from their start (design-ux, PR 9).
    pub(super) fn server_end(&self, end: &ServerEnd) -> (Option<String>, Vec<CardAction>) {
        let server = |paths: &[PathBuf]| {
            let at = RemoteLocation::from_path(paths.first()?)?;
            Some(
                self.any_connection(at.connection)
                    .map_or_else(|| at.connection.to_string(), |c| c.name.clone()),
            )
        };
        let name = server(&end.kept_sources)
            .or_else(|| server(&end.kept_old))
            .unwrap_or_default();
        let line = words::server_end(&name, end.kept_sources.len(), &end.kept_old, end.restarted);
        let mut actions = Vec::new();
        if !end.kept_sources.is_empty() {
            actions.push(CardAction {
                kind: KeptKind::Sources,
                label: words::delete_sources_button(&name, end.kept_sources.len()),
            });
        }
        if !end.kept_old.is_empty() {
            actions.push(CardAction {
                kind: KeptKind::Olds,
                label: words::delete_olds_button(end.kept_old.len()),
            });
        }
        (line, actions)
    }

    fn question_view(&self, q: &Question) -> QuestionView {
        match q {
            Question::Approval {
                sync: Some(sync), ..
            } => QuestionView::AgentSync((**sync).clone()),
            Question::Approval { op, items, .. } => QuestionView::Delete {
                op: *op,
                count: items.len() as u32,
                items: items.clone(),
            },
            Question::Room { op, text } => QuestionView::Room {
                op: *op,
                text: text.clone(),
            },
            Question::SendBack {
                op,
                question,
                file,
                free_name,
            } => {
                let name = path::file_name(file).unwrap_or_default();
                let server = RemoteLocation::from_path(file)
                    .and_then(|at| self.any_connection(at.connection))
                    .map_or_else(String::new, |c| c.name.clone());
                let (text, note) = words::send_back_text(*question, name, &server);
                QuestionView::SendBack {
                    op: *op,
                    why: *question,
                    title: words::send_back_title(name, &server),
                    text,
                    note,
                    replace: words::send_back_replace(*question).to_string(),
                    free_name: free_name.clone(),
                }
            }
            Question::ReplaceConfirm { view, .. } => (**view).clone(),
            Question::Streams { op, text } => QuestionView::Streams {
                op: *op,
                text: text.clone(),
            },
            Question::Conflicts {
                op,
                before,
                list,
                answers,
                refusal,
            } => {
                let at = answers.iter().position(Option::is_none).unwrap_or(0);
                let c = &list[at];
                let others = answers.iter().skip(at + 1).filter(|a| a.is_none()).count();
                let tz = &*self.env.tz;
                let newer_new = c.new.modified_ms > c.existing.modified_ms;
                let agents = self.is_agents(q);
                let drawn = |text: &str| plain::in_order(&plain::asked(text));
                let newer_old = c.existing.modified_ms > c.new.modified_ms;
                QuestionView::Conflict {
                    op: *op,
                    at: before + at,
                    text: match agents {
                        true => words::conflict_text(
                            &drawn(&c.name),
                            Path::new(&drawn(&c.folder.to_string_lossy())),
                        ),
                        // (a server's folder by its address, never `<sftp c1>`)
                        false => self.with_addresses(&words::conflict_text(&c.name, &c.folder)),
                    },
                    new_line: words::conflict_line(
                        "Nouveau",
                        c.new.size,
                        &datetime_fr(c.new.modified_ms, tz),
                        newer_new,
                    ),
                    existing_line: words::conflict_line(
                        "Existant",
                        c.existing.size,
                        &datetime_fr(c.existing.modified_ms, tz),
                        newer_old,
                    ),
                    can_replace: !c.mismatched,
                    replace_tip: c.mismatched.then(|| words::MISMATCHED.to_string()),
                    // (a name to be given: what can be composed is, and no isolate goes in it)
                    free_name: match agents {
                        true => plain::asked(&plain::composed(&c.free_name)),
                        false => c.free_name.clone(),
                    },
                    for_rest: words::for_the_rest(others),
                    refusal: refusal.clone(),
                    limit: c.limit.map(|l| LimitView {
                        kind: l.kind,
                        // (the connection gone since: its number, rather than nothing)
                        server: self
                            .connection(l.connection)
                            .map_or_else(|| l.connection.to_string(), |c| c.name.clone()),
                        send_back: l.send_back,
                    }),
                }
            }
        }
    }

    /// The window open, for the snapshot: an operation's, else a password's or an account's.
    pub(crate) fn dialog_view(&self) -> Option<DialogView> {
        let Some(d) = self.ops.dialog.as_ref().filter(|d| !d.quiet) else {
            return self.password_view().or_else(|| self.account_view());
        };
        let cancel = "Annuler".to_string();
        let plain = |title: &str, text: String, button: &str| DialogView {
            kind: d.kind,
            title: title.to_string(),
            text,
            field: d.field.clone(),
            secret: false,
            account: None,
            busy: d.asked.as_ref().map(|_| alerts::CHECKING.to_string()),
            on_conflict: None,
            formats: Vec::new(),
            format: d.format,
            refusal: d.refusal.clone(),
            button: button.to_string(),
            cancel: cancel.clone(),
            danger: false,
            note: None,
            names: Vec::new(),
            limit: None,
            flat: None,
            id: d.check,
            shown: d.shown,
        };
        // (from a flat view, the window says how many files, and where each goes)
        let said = |mode: Mode| match &d.flat {
            Some(_) => (words::flat_title(mode, d.sources.len()), "Vers".to_string()),
            None => (
                match mode {
                    Mode::Copy => "Copier",
                    Mode::Move => "Déplacer",
                }
                .to_string(),
                words::transfer_prompt(mode, &d.sources),
            ),
        };
        let flat = || d.flat.as_ref().map(|(_, flat)| flat.clone());
        Some(match d.kind {
            DialogKind::Copy => DialogView {
                on_conflict: Some(OnConflict::Ask),
                note: self.replaced_is_lost(d.field.as_ref()),
                limit: self.replace_limit(d.field.as_ref()),
                flat: flat(),
                ..plain(&said(Mode::Copy).0, said(Mode::Copy).1, "Copier")
            },
            DialogKind::Move => DialogView {
                on_conflict: Some(OnConflict::Ask),
                note: self.replaced_is_lost(d.field.as_ref()),
                limit: self.replace_limit(d.field.as_ref()),
                flat: flat(),
                ..plain(&said(Mode::Move).0, said(Mode::Move).1, "Déplacer")
            },
            DialogKind::Compress => DialogView {
                formats: PackFormat::ALL
                    .map(|format| FormatView {
                        format,
                        label: format.extension().to_string(),
                    })
                    .to_vec(),
                ..plain(
                    "Compresser",
                    words::compress_prompt(&d.sources),
                    "Compresser",
                )
            },
            DialogKind::Unpack => DialogView {
                on_conflict: Some(OnConflict::Ask),
                note: Some(words::OWN_FOLDER.to_string()),
                ..plain(
                    "Extraire",
                    words::unpack_prompt(&pack::one_of_each(&d.sources)),
                    "Extraire",
                )
            },
            DialogKind::Duplicate => plain("Dupliquer", "Nom de la copie :".into(), "Dupliquer"),
            DialogKind::NewFolder => plain("Nouveau dossier", "Nom du dossier :".into(), "Créer"),
            DialogKind::NewFile => {
                plain("Nouveau fichier texte", "Nom du fichier :".into(), "Créer")
            }
            DialogKind::Delete if d.into.is_some() => DialogView {
                danger: true,
                ..plain(
                    "Supprimer",
                    words::delete_from_archive_prompt(
                        &d.sources,
                        &d.into.as_ref().map(|a| a.file.clone()).unwrap_or_default(),
                    ),
                    "Supprimer",
                )
            },
            DialogKind::Delete => DialogView {
                danger: true,
                note: d.limit.clone(),
                ..plain(
                    "Supprimer définitivement",
                    words::delete_prompt(&d.sources),
                    "Supprimer",
                )
            },
            DialogKind::Recycle => {
                let refused = d.refused.as_deref().unwrap_or_default();
                let (bin, gone): (Vec<&Source>, Vec<&Source>) = d
                    .sources
                    .iter()
                    .partition(|s| !refused.iter().any(|r| path::same(r, &s.path)));
                if bin.is_empty() {
                    DialogView {
                        danger: true,
                        ..plain(
                            "Supprimer définitivement",
                            words::BIN_REFUSES.into(),
                            "Supprimer",
                        )
                    }
                } else {
                    let bin: Vec<Source> = bin.into_iter().cloned().collect();
                    DialogView {
                        note: (!gone.is_empty()).then(|| words::BIN_REFUSES.to_string()),
                        names: gone.iter().map(|s| s.name.clone()).collect(),
                        ..plain("Supprimer", words::recycle_prompt(&bin), "Corbeille")
                    }
                }
            }
            // (not an operation's window: see `password_view`, `account_view`)
            DialogKind::Password | DialogKind::Account => return None,
            DialogKind::Quit => {
                let n = self.ops.list.iter().filter(|o| !o.ended()).count();
                let text = words::quit_prompt(n, d.update);
                let (now, anyway) = match d.update {
                    true => ("Installer", "Installer quand même"),
                    false => ("Quitter", "Quitter quand même"),
                };
                match n {
                    // (they ended while it asked: nothing goes on by itself, so that one that failed
                    // is seen)
                    0 => plain("Plus rien n'est en cours", text, now),
                    _ => DialogView {
                        cancel: "Continuer les copies".into(),
                        ..plain("Des copies sont en cours", text, anyway)
                    },
                }
            }
        })
    }
}

/// Whether `work` changes something Ctrl Z could undo: a file of an archive opened, a server's
/// file received (to look at or to edit), an edition sent back (« Not undone »: its old file
/// stays aside on the server) and a test do not.
fn changes(work: &Work) -> bool {
    !matches!(
        work,
        Work::OpenMember { .. }
            | Work::Receive { .. }
            | Work::ReceiveToEdit { .. }
            | Work::SendBack { .. }
            | Work::Check { .. }
    )
}

/// How an operation ended, in a word.
fn how_it_ended(outcome: &Outcome) -> pace::Outcome {
    if outcome.fatal.is_some() || !outcome.failed.is_empty() {
        pace::Outcome::Failed
    } else if outcome.cancelled {
        pace::Outcome::Cancelled
    } else {
        pace::Outcome::Done
    }
}

/// What window `d` changes in the archive Hold can change it writes into (lot 8), with `typed`, its
/// field as typed and with its variables expanded: F7 a folder made there, F8 members removed, F5
/// the sources added to the folder of the other pane, as the window proposed it. `None` when it writes into none, or for a destination
/// typed elsewhere, read as any other (one in an archive is refused, decision 224); `Err` refuses.
fn into_archive(
    d: &Dialog,
    [typed, expanded]: &[String; 2],
    exists: &dyn Fn(&str) -> Option<String>,
) -> Option<Result<Work, String>> {
    let place = d.into.clone()?;
    let edit = match d.kind {
        DialogKind::Copy => {
            let folder = path::join(&place.file, &place.inner.replace('/', "\\"));
            let typed = expanded.trim().trim_end_matches(['\\', '/']);
            if !path::same(Path::new(typed), &folder) {
                return None;
            }
            ArchiveEdit::Add {
                sources: d.sources.clone(),
                inner: place.inner,
            }
        }
        // (one folder only: `\` makes no folders between in an archive)
        DialogKind::NewFolder => {
            let name = typed.trim_end_matches(['\r', '\n']);
            let refusal = match names::check(name, false) {
                Err(e) => Some(e),
                Ok(()) => exists(name).map(NameRefusal::Exists),
            };
            if let Some(r) = refusal {
                return Some(Err(r.text()));
            }
            ArchiveEdit::NewFolder {
                inner: place.inner,
                name: name.to_string(),
            }
        }
        DialogKind::Delete => {
            let member = |s: &Source| super::archives::member(&place, &s.name, s.is_dir, 0).path;
            ArchiveEdit::Delete {
                members: d.sources.iter().map(member).collect(),
            }
        }
        _ => return None,
    };
    Some(Ok(Work::EditArchive {
        archive: place.file,
        edit,
    }))
}

/// The address of `path` on connection of a day `c`, with what it was typed with (user, port,
/// `ftps`), so that reading it again finds `c` (`Connection::typed` gives the same settings).
/// S3's path is the bucket's own, without it in front.
pub(super) fn day_address(c: &crate::remote::Connection, path: &str) -> crate::remote::Address {
    use crate::remote::{Address, Authority, ConnectionSettings, FtpTls};
    let (user, port, tls, path) = match &c.settings {
        ConnectionSettings::Sftp { port, user, .. } => (
            (!user.is_empty()).then(|| user.clone()),
            (*port != 22).then_some(*port),
            false,
            path.to_string(),
        ),
        ConnectionSettings::Ftp {
            port,
            user,
            anonymous,
            tls,
            ..
        } => (
            (!*anonymous && !user.is_empty()).then(|| user.clone()),
            *port,
            !matches!(tls, FtpTls::None),
            path.to_string(),
        ),
        ConnectionSettings::S3 { bucket, .. } => {
            let own = path.strip_prefix(&format!("/{bucket}")).unwrap_or(path);
            let own = if own.starts_with('/') {
                own.to_string()
            } else {
                format!("/{own}")
            };
            (None, None, false, own)
        }
        ConnectionSettings::Smb { .. } => (None, None, false, path.to_string()),
    };
    Address {
        kind: c.kind(),
        tls,
        authority: Authority {
            user,
            host: c.name.clone(),
            port,
        },
        path,
    }
}

/// The folder an address names on its server, as
/// [`RemoteLocation::path`](crate::remote::RemoteLocation) keeps it: S3's starts with its
/// bucket, the address's host.
fn inner_path(address: &crate::remote::Address) -> String {
    match address.kind {
        crate::remote::RemoteKind::S3 => match address.path.as_str() {
            "/" => format!("/{}", address.authority.host),
            p => format!("/{}{p}", address.authority.host),
        },
        _ => address.path.clone(),
    }
}

/// A destination as the Copy window's field proposes it: the folder and `\`, all selected.
fn destination(folder: &Path) -> FieldView {
    let folder = folder.to_string_lossy();
    let value = format!("{}\\", folder.trim_end_matches('\\'));
    let len = value.encode_utf16().count() as u32;
    FieldView {
        value,
        select: [0, len],
    }
}

/// The path of a new archive as the « Compresser » window's field holds it, its name selected
/// without its extension.
fn archive_field(at: &Path) -> FieldView {
    let value = at.to_string_lossy().into_owned();
    let units = |text: &str| text.encode_utf16().count() as u32;
    let start = value.rfind(['\\', '/']).map_or(0, |i| i + 1);
    let stem = pack::without_format(&value[start..]);
    FieldView {
        select: [units(&value[..start]), units(&value[..start + stem.len()])],
        value,
    }
}

/// The name of the entry of folder `dir` that holds `path` (or is it), if `path` is under
/// `dir`.
fn name_under(dir: &std::path::Path, path: &std::path::Path) -> Option<String> {
    let mut cur = path.to_path_buf();
    while let Some(up) = path::parent(&cur) {
        if path::same(&up, dir) {
            return path::file_name(&cur).map(str::to_string);
        }
        if up == cur {
            return None;
        }
        cur = up;
    }
    None
}

impl Core {
    /// The copies for the person, waiting or under way, that go through connection `id`.
    pub(super) fn copies_on(&self, id: crate::remote::ConnectionId) -> usize {
        self.ops.queue.copies_on(id)
    }

    /// The operations under way or waiting that read or write on the SMB server `server` (in
    /// lower case): Hold's access to it still serves them.
    pub(super) fn copies_on_server(&self, server: &str) -> usize {
        let on = |p: &PathBuf| {
            super::accounts::address_of(p).is_some_and(|(_, s)| s.to_lowercase() == server)
        };
        (self.ops.list.iter())
            .filter(|op| !op.ended() && op.work.paths().iter().any(on))
            .count()
    }

    /// The copies for the person that go through connection `id`, by their operation.
    pub(super) fn copy_ids_on(&self, id: crate::remote::ConnectionId) -> Vec<OpId> {
        self.ops.queue.copy_ids_on(id)
    }
}
