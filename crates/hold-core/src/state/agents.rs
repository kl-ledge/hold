//! The agents connected to Hold, what `status` tells them of the drives and the panes, and the
//! operations they ask for: those share the queue of the person's (`ops.rs`), and are kept here,
//! out of the person's windows and history.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::AgentSync;
use super::agent_panel::DETAILS;
use super::{Core, Effects, Env};
use crate::agents::protocol::{DriveInfo, PaneInfo, StatusReply};
use crate::drive::DriveKind;
use crate::messages;
use crate::ops::agent_words::{self, AgentWords, Said};
use crate::ops::messages as words;
use crate::ops::pace;
use crate::ops::touched::{Awaited, Touched};
use crate::ops::undo::{Record, inverse, left_to_undo};
use crate::ops::{
    Done, Failure, LeftOut, OnConflict, OpId, Outcome, Resolve, Source, Stamp, Tested, Work,
};
use crate::path;
use crate::plain;
use crate::search::{RootState, root_letter};

/// The most marked entries [`Core::agent_status`] names in a pane: a reply has a longest size, and
/// their paths are written under the state's lock.
const MARKED: usize = 1000;

/// How many operations of agents are kept, those not over always.
const KEPT: usize = 100;

/// How many operations an agent may have that are not over: waiting, under way or asking, its
/// requests to delete for good and its undos included. One more is refused
/// ([`Core::agent_room`]); hold-mcp's tools say the number.
pub const AGENT_OPS: usize = 32;

/// The most errors, and results, of an operation [`Core::agent_op`] gives: they are written under the
/// state's lock.
pub const AGENT_TOLD: usize = 1000;

/// One connection of an agent; never given again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AgentId(pub u64);

/// An agent connected.
#[derive(Debug)]
pub(crate) struct Agent {
    pub id: AgentId,
    pub who: Who,
}

/// Who an agent is: the name its MCP client gives, and its number among those of that name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Who {
    /// The name its client gives, as it gives it.
    pub client: String,
    /// From the second connection of a name on, while the first is still there: 2, 3…
    pub nth: Option<u32>,
}

impl Who {
    /// `claude-code`, `claude-code 2`: one agent of the panel.
    pub fn name(&self) -> String {
        match self.nth {
            Some(n) => format!("{} {n}", self.client),
            None => self.client.clone(),
        }
    }
}

/// The clock the end of an agent's operation is read on, in milliseconds since 1970; a test's own.
#[derive(Clone)]
pub(crate) struct Wall(pub Arc<dyn Fn() -> u64 + Send + Sync>);

impl std::fmt::Debug for Wall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Wall")
    }
}

impl Default for Wall {
    fn default() -> Self {
        Self(Arc::new(|| {
            let since = SystemTime::now().duration_since(UNIX_EPOCH);
            since.map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        }))
    }
}

/// Where an agent's operation stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentOpState {
    /// A permanent deletion: nothing is started before the person allows it.
    Approval,
    /// The person did not allow it: nothing was deleted.
    Refused,
    /// In the queue.
    Waiting,
    /// Under way.
    Running,
    /// Stopped on a question (a conflict, the room).
    Asking,
    /// Done.
    Done,
    /// Stopped, or its request withdrawn: what it did before stays, and can be undone
    /// ([`AgentOp::undoable`]). Not [`AgentOp::undone`], nor [`Refused`](Self::Refused).
    Cancelled,
    /// Ended with items not done, or nothing done; an undo that left items changed since, too.
    Failed,
}

impl From<pace::Outcome> for AgentOpState {
    fn from(how: pace::Outcome) -> Self {
        match how {
            pace::Outcome::Done => AgentOpState::Done,
            pace::Outcome::Cancelled => AgentOpState::Cancelled,
            pace::Outcome::Failed => AgentOpState::Failed,
        }
    }
}

/// An agent's operation, as it is now.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentOp {
    /// Its number.
    pub id: OpId,
    /// Whose it is; for an undo, whose operation it undoes, whoever asked.
    pub agent: AgentId,
    /// As a card's: `rapport.pdf → E:\Sauvegarde`, `Annuler : …`.
    pub title: String,
    /// Where it stands.
    pub state: AgentOpState,
    /// 0 to 100.
    pub percent: u8,
    /// It can be undone: before its end, will be; after it, there is something left to undo and
    /// no undo of it is under way.
    pub undoable: bool,
    /// All it did was undone.
    pub undone: bool,
    /// The items not done, the first [`AGENT_TOLD`]; what is about the whole operation has no name.
    pub errors: Vec<Failure>,
    /// How many there are.
    pub errors_total: usize,
    /// Once over, what it made, where it is, the first [`AGENT_TOLD`]; less what was undone since.
    pub results: Vec<PathBuf>,
    /// How many there are.
    pub results_total: usize,
    /// What it left out without an error, once over.
    pub left_out: LeftOut,
    /// What a test of archives read, once over.
    pub tested: Option<Tested>,
    /// The folder it is about.
    pub place: Option<PathBuf>,
}

/// An item an agent asks to delete for good, as its caller found it: the state reads no disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToDelete {
    /// The item.
    pub source: Source,
    /// What it is now: one that takes its name before the yes is not deleted.
    pub seen: Stamp,
    /// Where it really is, by another path than the source's or not.
    pub real: PathBuf,
}

/// An agent's operation, kept.
#[derive(Debug)]
pub(super) struct Kept {
    pub id: OpId,
    agent: AgentId,
    /// The agent's name, which its questions tell when it is gone too.
    pub name: String,
    /// The same, as its client gives it and numbered apart.
    pub who: Who,
    /// An undo the person asked for: the agent does not stop it.
    by_person: bool,
    title: String,
    /// What the panel says of it.
    pub words: AgentWords,
    pub place: Option<PathBuf>,
    /// Said by who started it: its undo is possible where it works.
    pub undoable: bool,
    /// It is an undo.
    pub undoes: bool,
    /// Its undo, not over.
    pub undoing: Option<OpId>,
    pub undone: bool,
    /// What it deletes for good, by the path given and by where it is; empty once it is over.
    deletes: Vec<PathBuf>,
    /// What it writes or moves, by the paths given; empty once it is over.
    touched: Touched,
    /// The same where it really is, when that is another path: its undo touches it too.
    elsewhere: Touched,
    /// `None` while the queue has it.
    pub end: Option<End>,
}

/// How a [`Kept`] operation ended.
#[derive(Debug)]
pub(super) struct End {
    pub state: AgentOpState,
    percent: u8,
    errors: Vec<Failure>,
    left_out: LeftOut,
    tested: Option<Tested>,
    /// What it did and that an undo can still bring back.
    pub record: Record,
    /// A part of it cannot be brought back any more: it will never be wholly undone.
    pub lost: bool,
    /// The panel's line under its title.
    pub said: Said,
    /// The panel's « Détails », the first [`DETAILS`], and how many more there are.
    pub details: Vec<Failure>,
    pub details_more: u32,
    /// When it ended, in milliseconds since 1970.
    pub at: u64,
    /// What its action adds to its verb once over: `2 non copiés`, `41 déplacés`.
    pub count: Option<String>,
}

/// The end of an agent's operation, as the queue's side gives it.
pub(super) struct AgentEnd {
    pub state: AgentOpState,
    pub percent: u8,
    pub title: String,
    pub work: Work,
    /// The operation it undoes.
    pub undoes: Option<OpId>,
    pub outcome: Outcome,
    /// Of a deletion that had begun, how many items were gone, and of how many.
    pub deleted: Option<(u64, u64)>,
}

/// The agents.
#[derive(Debug, Default)]
pub(crate) struct Agents {
    /// Those connected, in the order they came.
    pub joined: Vec<Agent>,
    /// The last number given out.
    last: u64,
    /// Their operations, the oldest first.
    pub(super) ops: Vec<Kept>,
    /// When their operations end.
    pub(super) wall: Wall,
}

impl Agents {
    pub(super) fn op(&self, id: OpId) -> Option<&Kept> {
        self.ops.iter().find(|o| o.id == id)
    }

    fn op_mut(&mut self, id: OpId) -> Option<&mut Kept> {
        self.ops.iter_mut().find(|o| o.id == id)
    }

    /// Whether `agent` is still connected. What it asked before it left may come after.
    pub fn is_in(&self, agent: AgentId) -> bool {
        self.joined.iter().any(|a| a.id == agent)
    }

    /// Operation `id` if `by` may act on it: the person (`None`) on any, an agent on its own while it
    /// is connected.
    fn of(&self, by: Option<AgentId>, id: OpId) -> Result<&Kept, String> {
        self.op(id)
            .filter(|o| by.is_none_or(|agent| o.agent == agent && self.is_in(agent)))
            .ok_or_else(|| messages::AGENT_OP_UNKNOWN.to_string())
    }

    /// The name of the agent whose operation `id` is.
    pub(super) fn name_of(&self, id: OpId) -> Option<String> {
        self.op(id).map(|o| o.name.clone())
    }

    /// Keeps `op`, just started: the oldest that are over go when there are too many, but for one
    /// being undone, which the end of its undo looks for.
    fn keep(&mut self, op: Kept) {
        self.ops.push(op);
        while self.ops.len() > KEPT {
            let over = |o: &Kept| o.end.is_some() && o.undoing.is_none();
            let Some(oldest) = self.ops.iter().position(over) else {
                return;
            };
            self.ops.remove(oldest);
        }
    }
}

impl Core {
    /// An agent connected, whose program is `client`. Several of one name are numbered from the
    /// second on: `claude-code`, `claude-code 2`.
    pub fn agent_joined(&mut self, client: &str) -> AgentId {
        let agents = &mut self.agents;
        let mut who = Who {
            client: client.to_string(),
            nth: None,
        };
        let mut n = 1;
        while agents.joined.iter().any(|a| a.who.name() == who.name()) {
            n += 1;
            who.nth = Some(n);
        }
        agents.last += 1;
        let id = AgentId(agents.last);
        agents.joined.push(Agent { id, who });
        id
    }

    /// Sets the clock the end of the agents' operations is read on, in milliseconds since 1970 (a
    /// test's own).
    pub fn set_agents_wall_clock(&mut self, wall: Arc<dyn Fn() -> u64 + Send + Sync>) {
        self.agents.wall = Wall(wall);
    }

    /// Whether `agent` is still connected.
    pub fn agent_is_in(&self, agent: AgentId) -> bool {
        self.agents.is_in(agent)
    }

    /// The agent's connection ended: the deletions it asks for are withdrawn, and its operations
    /// stopped on a question are cancelled. The others go to their end, those answered and an undo
    /// the person asked for too.
    pub fn agent_left(&mut self, agent: AgentId) -> Effects {
        self.agents.joined.retain(|a| a.id != agent);
        let mut fx = Effects::default();
        let its = self.agents.ops.iter();
        let its = its.filter(|o| o.agent == agent && !o.by_person && self.asks(o.id));
        for id in its.map(|o| o.id).collect::<Vec<_>>() {
            self.stop_agent_op(id, &mut fx);
        }
        fx
    }

    /// Whether nothing is under way, waiting or asked: no operation, undo or extraction, the
    /// person's or an agent's, and no deletion that waits for the person's yes.
    pub fn at_rest(&self) -> bool {
        !self.has_unfinished_ops() && self.agents.ops.iter().all(|o| o.end.is_some())
    }

    /// Whether `agent` may have one more operation ([`AGENT_OPS`]); the error is for it. For the
    /// caller of [`agent_start`](Self::agent_start) and [`agent_ask_delete`](Self::agent_ask_delete),
    /// in the same step; [`agent_undo`](Self::agent_undo) looks by itself.
    pub fn agent_room(&self, agent: AgentId) -> Result<(), String> {
        let unfinished = |o: &&Kept| o.agent == agent && !o.by_person && o.end.is_none();
        match self.agents.ops.iter().filter(unfinished).count() < AGENT_OPS {
            true => Ok(()),
            false => Err(messages::agent_ops_full(AGENT_OPS)),
        }
    }

    /// Starts `work` for `agent`, in the person's queue: neither the panes, the copies window nor
    /// Ctrl Z know of it. `undoable`: its undo is possible where it works (its places have a recycle
    /// bin, when that takes one). What deletes for good, or replaces without the person's answer, is
    /// not started: it has failed at once ([`agent_ask_delete`](Self::agent_ask_delete) asks for a
    /// deletion). So has what would act on an item that waits to be deleted for good.
    pub fn agent_start(&mut self, agent: AgentId, work: Work, undoable: bool) -> (OpId, Effects) {
        self.agent_start_at(agent, work, undoable, Touched::default())
    }

    /// As [`agent_start`](Self::agent_start), with what `work` touches where that really is, when it
    /// is by another path ([`Touched::elsewhere`]).
    pub fn agent_start_at(
        &mut self,
        agent: AgentId,
        work: Work,
        undoable: bool,
        elsewhere: Touched,
    ) -> (OpId, Effects) {
        let mut fx = Effects::default();
        let touched = work.touched();
        let refused = not_allowed(&work)
            .map(str::to_string)
            .or_else(|| self.awaits_deletion(&[&touched, &elsewhere], false).err());
        if let Some(why) = refused {
            return (self.agent_op_refused(agent, work, why), fx);
        }
        let leaves_something = match &work {
            Work::Transfer { .. }
            | Work::Duplicate { .. }
            | Work::Recycle { .. }
            | Work::Rename { .. }
            | Work::MultiRename { .. }
            | Work::Sync { .. }
            | Work::NewFolder { .. }
            | Work::NewFile { .. }
            | Work::Paste { .. }
            | Work::CreateLinks { .. }
            | Work::Extract { .. }
            | Work::Compress { .. }
            | Work::Unpack { .. } => true,
            Work::Delete { .. }
            | Work::OpenMember { .. }
            | Work::Receive { .. }
            | Work::ReceiveToEdit { .. }
            | Work::SendBack { .. }
            | Work::Check { .. }
            | Work::EditArchive { .. }
            | Work::Steps(_)
            | Work::Resume { .. } => false,
        };
        let id = self.next_op();
        self.keep_agent_op(id, agent, &work, undoable && leaves_something);
        if let Some(op) = self.agents.op_mut(id) {
            (op.touched, op.elsewhere) = (touched, elsewhere);
        }
        if !self.agents.is_in(agent) {
            // (it left meanwhile: nobody follows it any more)
            self.agent_op_unstarted(id, work, AgentOpState::Cancelled, Outcome::default());
            return (id, fx);
        }
        let title = words::title(&work);
        self.start_agent_op(id, work, title, agent, None, &mut fx);
        (id, fx)
    }

    /// Asks the person to let `agent` delete `sources` for good. Nothing starts: the request waits
    /// out of sight until the person opens it ([`agent_question_open`](Self::agent_question_open)),
    /// and only their yes ([`agent_approve`](Self::agent_approve)) deletes, those items and no other.
    ///
    /// An item that nothing tells from another cannot be asked about. Whether it is a folder is said
    /// from what it is now, as the rest of its identity. Refused at once while an operation of an
    /// agent, not over, works on one of them.
    pub fn agent_ask_delete(&mut self, agent: AgentId, items: Vec<ToDelete>) -> OpId {
        let places = items.iter().flat_map(|i| [&i.source.path, &i.real]);
        let deletes: Vec<PathBuf> = places.cloned().collect();
        let seen = (items.iter()).map(|i| (i.source.path.clone(), i.seen));
        let work = Work::Delete {
            seen: seen.collect(),
            sources: (items.into_iter())
                .map(|i| Source {
                    is_dir: i.seen.dir,
                    ..i.source
                })
                .collect(),
        };
        let awaited = Awaited::new(&deletes);
        let busy = (self.agents.ops.iter().filter(|o| o.end.is_none()))
            .flat_map(|o| [&o.touched, &o.elsewhere])
            .find_map(|t| t.hits(&awaited));
        if let Some(item) = busy {
            return self.agent_op_refused(agent, work, messages::agent_still_works(item));
        }
        let id = self.next_op();
        self.keep_agent_op(id, agent, &work, false);
        if let Some(op) = self.agents.op_mut(id) {
            op.deletes = deletes;
        }
        if self.agents.is_in(agent) {
            self.ask_approval(id, work);
        } else {
            // (it left meanwhile: its requests are withdrawn)
            self.agent_op_unstarted(id, work, AgentOpState::Cancelled, Outcome::default());
        }
        id
    }

    /// Asks the person to let `agent` do the synchronisation `sync`, as a deletion for good is asked:
    /// nothing starts before their yes. `elsewhere`: as for
    /// [`agent_start_at`](Self::agent_start_at).
    pub fn agent_ask_sync(&mut self, agent: AgentId, sync: &AgentSync, elsewhere: Touched) -> OpId {
        let undoable = sync.undoable;
        let work = sync.work();
        let touched = work.touched();
        if let Err(why) = self.awaits_deletion(&[&touched, &elsewhere], false) {
            return self.agent_op_refused(agent, work, why);
        }
        // (asked twice, it would be done twice)
        let its = Awaited::new(touched.moved().iter().chain(elsewhere.moved()));
        let busy = (self.agents.ops.iter().filter(|o| o.end.is_none()))
            .flat_map(|o| [&o.touched, &o.elsewhere])
            .find_map(|t| t.hits(&its));
        if let Some(item) = busy {
            let why = messages::agent_sync_busy(item);
            return self.agent_op_refused(agent, work, why);
        }
        let id = self.next_op();
        self.keep_agent_op(id, agent, &work, undoable);
        if let Some(op) = self.agents.op_mut(id) {
            (op.touched, op.elsewhere) = (touched, elsewhere);
        }
        if self.agents.is_in(agent) {
            self.ask_sync(id, sync, work);
        } else {
            self.agent_op_unstarted(id, work, AgentOpState::Cancelled, Outcome::default());
        }
        id
    }

    /// The person's answer to the deletion or the synchronisation on screen: allowed, it starts under the same number.
    /// Does nothing for a request that is not on screen: closed, withdrawn, or answered already.
    pub fn agent_approve(&mut self, id: OpId, allow: bool) -> Effects {
        let mut fx = Effects::default();
        let Some(work) = self.take_approval_shown(id) else {
            return fx;
        };
        let Some(agent) = self.agents.op(id).map(|o| o.agent) else {
            return fx;
        };
        if allow {
            let title = words::title(&work);
            self.start_agent_op(id, work, title, agent, None, &mut fx);
        } else {
            self.agent_op_unstarted(id, work, AgentOpState::Refused, Outcome::default());
        }
        fx
    }

    /// Refuses what touches an item that waits to be deleted for good, or is being: the person said
    /// yes to it as it was shown. The person (`by_person`) is told to answer first, when they can.
    fn awaits_deletion(&self, touched: &[&Touched], by_person: bool) -> Result<(), String> {
        let hit = |ops: &mut dyn Iterator<Item = &Kept>| {
            let awaited = Awaited::new(ops.flat_map(|o| &o.deletes));
            touched.iter().find_map(|t| t.hits(&awaited)).cloned()
        };
        let ops = &self.agents.ops;
        if by_person && let Some(item) = hit(&mut ops.iter().filter(|o| self.asks(o.id))) {
            return Err(messages::answer_deletion_first(&item));
        }
        match hit(&mut ops.iter()) {
            Some(item) => Err(messages::agent_awaits_deletion(&item)),
            None => Ok(()),
        }
    }

    /// Keeps `work`, refused to `agent` before it began.
    fn agent_op_refused(&mut self, agent: AgentId, work: Work, why: String) -> OpId {
        let id = self.next_op();
        self.keep_agent_op(id, agent, &work, false);
        let outcome = Outcome {
            fatal: Some(why),
            ..Outcome::default()
        };
        self.agent_op_unstarted(id, work, AgentOpState::Failed, outcome);
        id
    }

    /// Keeps the operation `id` of `agent`, which does `work`.
    fn keep_agent_op(&mut self, id: OpId, agent: AgentId, work: &Work, undoable: bool) {
        let joined = self.agents.joined.iter().find(|a| a.id == agent);
        let who = joined.map(|a| a.who.clone()).unwrap_or_default();
        self.agents.keep(Kept {
            id,
            agent,
            name: who.name(),
            who,
            by_person: false,
            title: words::title(work),
            words: AgentWords::of(work, undoable),
            place: work.place(),
            undoable,
            undoes: false,
            undoing: None,
            undone: false,
            deletes: Vec::new(),
            touched: Touched::default(),
            elsewhere: Touched::default(),
            end: None,
        });
    }

    /// Operation `id` is over without having been started.
    pub(super) fn agent_op_unstarted(
        &mut self,
        id: OpId,
        work: Work,
        state: AgentOpState,
        outcome: Outcome,
    ) {
        let end = AgentEnd {
            state,
            percent: 0,
            title: words::title(&work),
            work,
            undoes: None,
            outcome,
            deleted: None,
        };
        self.agent_op_ended(id, end);
    }

    /// The agents' operation `id`, as it is now; `None` for one of the person's, or no longer kept.
    pub fn agent_op(&self, id: OpId) -> Option<AgentOp> {
        let op = self.agents.op(id)?;
        let mut now = AgentOp {
            id,
            agent: op.agent,
            title: op.title.clone(),
            state: AgentOpState::Waiting,
            percent: 0,
            undoable: op.undoable,
            undone: op.undone,
            errors: Vec::new(),
            errors_total: 0,
            results: Vec::new(),
            results_total: 0,
            left_out: LeftOut::default(),
            tested: None,
            place: op.place.clone(),
        };
        match &op.end {
            Some(end) => {
                let left = &end.record.done;
                (now.state, now.percent) = (end.state, end.percent);
                now.undoable &= op.undoing.is_none() && !left.is_empty();
                now.errors = end.errors.iter().take(AGENT_TOLD).cloned().collect();
                now.errors_total = end.errors.len();
                let shown = left.iter().flat_map(|d| results_of(&end.record.work, d));
                now.results_total = shown.clone().count();
                now.left_out = end.left_out.clone();
                now.tested = end.tested;
                now.results = shown.take(AGENT_TOLD).collect();
            }
            None => (now.state, now.percent) = self.agent_op_now(id)?,
        }
        Some(now)
    }

    /// Stops operation `id`, for the agent `by`, or the person (`None`): what it did stays. The
    /// error is for who asked.
    pub fn agent_cancel(&mut self, by: Option<AgentId>, id: OpId) -> Result<Effects, String> {
        let op = self.agents.of(by, id)?;
        if op.end.is_some() {
            return Err(messages::AGENT_OP_OVER.to_string());
        }
        if op.by_person && by.is_some() {
            return Err(messages::AGENT_OP_NOT_ITS.to_string());
        }
        let mut fx = Effects::default();
        self.stop_agent_op(id, &mut fx);
        Ok(fx)
    }

    /// Undoes operation `id`, for the agent `by`, or the person (`None`), as an operation of the
    /// same agent, whose number is given. Undone in part only, it can be asked again, for the rest.
    /// The error is for who asked.
    pub fn agent_undo(&mut self, by: Option<AgentId>, id: OpId) -> Result<(OpId, Effects), String> {
        let op = self.agents.of(by, id)?;
        let refused = |why: &str| Err(why.to_string());
        if op.undone {
            return refused(messages::AGENT_OP_UNDONE);
        }
        if op.undoing.is_some() {
            return refused(messages::AGENT_OP_UNDOING);
        }
        if !op.undoable {
            return refused(messages::AGENT_OP_FINAL);
        }
        let Some(end) = &op.end else {
            return refused(messages::AGENT_OP_UNDER_WAY);
        };
        if end.record.done.is_empty() && end.lost {
            return refused(messages::AGENT_OP_REST_LOST);
        }
        if end.record.done.is_empty() {
            return refused(messages::AGENT_OP_NOTHING);
        }
        if let Some(agent) = by {
            self.agent_room(agent)?;
        }
        let work = Work::Steps(inverse(&end.record.done, &end.record.seen));
        let (touched, elsewhere) = (work.touched(), op.elsewhere.clone());
        self.awaits_deletion(&[&touched, &elsewhere], by.is_none())?;
        let (agent, title) = (op.agent, words::undo_title(&op.title));
        let (name, who, place) = (op.name.clone(), op.who.clone(), op.place.clone());
        let said = op.words.undo();
        let mut fx = Effects::default();
        let undo = self.next_op();
        self.start_agent_op(undo, work, title.clone(), agent, Some(id), &mut fx);
        if let Some(op) = self.agents.op_mut(id) {
            op.undoing = Some(undo);
        }
        self.agents.keep(Kept {
            id: undo,
            agent,
            name,
            who,
            by_person: by.is_none(),
            title,
            words: said,
            place,
            undoable: false,
            undoes: true,
            undoing: None,
            undone: false,
            deletes: Vec::new(),
            touched,
            elsewhere,
            end: None,
        });
        Ok((undo, fx))
    }

    /// Operation `id` is over. For an undo, what it brought back is no longer to undo.
    pub(super) fn agent_op_ended(&mut self, id: OpId, end: AgentEnd) {
        let AgentEnd {
            mut state,
            percent,
            title,
            work,
            undoes,
            outcome,
            deleted,
        } = end;
        if let Some(undone) = undoes.and_then(|id| self.agents.op_mut(id)) {
            undone.undoing = None;
            if let Some(end) = &mut undone.end {
                let left = left_to_undo(&end.record.done, &end.record.seen, &outcome);
                end.lost |= left.lost;
                undone.undone = left.done.is_empty() && !end.lost;
                (end.record.done, end.record.seen) = (left.done, left.seen);
            }
        }
        let errors = errors_of(&work, &outcome);
        if !errors.is_empty() {
            state = AgentOpState::Failed;
        }
        let Some(op) = self.agents.op_mut(id) else {
            return;
        };
        let left_out = LeftOut::from(&outcome);
        let tested = matches!(work, Work::Check { .. }).then_some(Tested {
            files: outcome.files,
            unverified: outcome.unverified,
            open_ended: outcome.open_ended,
            unread: outcome.unread,
        });
        let said = match state {
            AgentOpState::Refused => Said::plain(match work {
                Work::Delete { .. } => agent_words::NOTHING_DELETED,
                _ => agent_words::NOTHING_CHANGED,
            }),
            AgentOpState::Cancelled => {
                Said::plain(agent_words::stopped(&work, &outcome.done, deleted))
            }
            AgentOpState::Failed => Said::plain(failed(&work, &outcome, &errors)),
            // (the size is of the archive as it was made)
            _ => match (&work, outcome.seen.last()) {
                (Work::Compress { .. }, Some((_, made))) if !made.dir => {
                    agent_words::with_size(op.words.place.clone(), made.size)
                }
                _ => op.words.place.clone(),
            },
        };
        let final_ = match outcome.done.is_empty() {
            true => Said::default(),
            false => Said::plain(op.words.no_undo.clone()),
        };
        // (done, and never to be undone: why takes the place of where, which the title has)
        let said = match state {
            AgentOpState::Done if !final_.text.is_empty() => final_,
            _ => said.and(final_),
        };
        let said = said.and(Said::plain(agent_words::left_out(&left_out)));
        let (details, details_more) = details(&errors, &left_out);
        let failed = match outcome.fatal {
            Some(_) => 0,
            None => errors.iter().filter(|e| !e.name.is_empty()).count(),
        };
        let stopped = state == AgentOpState::Cancelled;
        let count = agent_words::ended_count(&work, failed, stopped, &outcome.done, deleted);
        let at = (self.agents.wall.0)();
        let Some(op) = self.agents.op_mut(id) else {
            return;
        };
        (op.deletes, op.touched) = (Vec::new(), Touched::default());
        op.end = Some(End {
            at,
            count,
            state,
            percent,
            errors,
            left_out,
            tested,
            said,
            details,
            details_more,
            record: Record {
                work,
                title,
                done: outcome.done,
                seen: outcome.seen,
                order: 0,
            },
            lost: false,
        });
    }

    /// The drives and the panes shown, as agents ask for them: of each pane, the entries marked
    /// that its list shows, the first 1 000 and their count, never the one under the cursor.
    /// A results tab counts as the folder it was on before.
    pub fn agent_status(&self) -> StatusReply {
        let drives = self.drives.iter().map(|d| {
            let known = |bytes: u64| (d.total > 0).then_some(bytes);
            DriveInfo {
                root: text(&d.root),
                free: known(d.free),
                total: known(d.total),
                indexed: self.index_ready(&d.root),
            }
        });
        let panes = self.panes[..self.shown()].iter().enumerate();
        let panes = panes.map(|(p, pane)| {
            let tab = &pane.tabs[pane.active];
            let marked = || tab.list.order.iter().filter(|&&i| tab.marks.is(i));
            PaneInfo {
                folder: text(tab.kept_path()),
                active: p == self.active_pane,
                marked_total: marked().count() as u32,
                marked: marked()
                    .take(MARKED)
                    .filter_map(|&i| tab.list.entries.get(i as usize))
                    .map(|e| text(&path::join(tab.path(), &e.name)))
                    .collect(),
            }
        });
        StatusReply {
            drives: drives.collect(),
            panes: panes.collect(),
        }
    }

    /// The roots a search of names leaves out, in part or whole: under a folder, its own when its
    /// index is not ready; everywhere, those of the fixed drives whose index is not, or `None` while
    /// the drives are not known.
    pub fn agent_not_indexed(&self, under: Option<&Path>) -> Option<Vec<String>> {
        let roots: Vec<PathBuf> = match under {
            Some(folder) => path::root(folder).into_iter().collect(),
            None if self.drives.is_empty() => return None,
            None => {
                let fixed = self.drives.iter().filter(|d| d.kind == DriveKind::Fixed);
                fixed.map(|d| d.root.clone()).collect()
            }
        };
        let left_out = roots.iter().filter(|r| !self.index_ready(r));
        Some(left_out.map(|r| text(r)).collect())
    }

    /// What the state was given of the system (the local time, Windows' messages), for the
    /// services that answer in its place.
    pub fn env(&self) -> Env {
        self.env.clone()
    }

    /// Whether the index of the drive `root` is whole and up to date.
    fn index_ready(&self, root: &Path) -> bool {
        let letter = root_letter(root);
        let mut roots = self.search.roots().iter();
        letter.is_some()
            && roots.any(|(r, state)| root_letter(r) == letter && *state == RootState::Ready)
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Why an agent may not have `work` done without the person's answer, if it may not.
fn not_allowed(work: &Work) -> Option<&'static str> {
    match work {
        Work::Delete { .. } => Some(messages::AGENT_DELETE_ASKS),
        Work::Sync { .. } => Some(messages::AGENT_SYNC_ASKS),
        // (no agent's request makes one: an archive is changed by the person only)
        Work::EditArchive { .. } => Some(messages::ARCHIVE_READ_ONLY),
        Work::Transfer {
            on_conflict,
            answers,
            ..
        }
        | Work::Extract {
            on_conflict,
            answers,
            ..
        }
        | Work::Unpack {
            on_conflict,
            answers,
            ..
        } => {
            let replaces = matches!(on_conflict, OnConflict::Replace | OnConflict::ReplaceSame)
                || answers.iter().any(|(_, a)| *a == Resolve::Replace);
            replaces.then_some(messages::AGENT_NO_REPLACE)
        }
        Work::Duplicate { .. }
        | Work::Recycle { .. }
        | Work::Rename { .. }
        | Work::MultiRename { .. }
        | Work::NewFolder { .. }
        | Work::NewFile { .. }
        | Work::Paste { .. }
        | Work::CreateLinks { .. }
        | Work::OpenMember { .. }
        | Work::Receive { .. }
        | Work::ReceiveToEdit { .. }
        | Work::SendBack { .. }
        | Work::Compress { .. }
        | Work::Check { .. }
        | Work::Steps(_)
        | Work::Resume { .. } => None,
    }
}

/// What an operation could not do, for its agent.
fn errors_of(work: &Work, outcome: &Outcome) -> Vec<Failure> {
    let whole = |name: &str, message: &str| Failure {
        name: name.to_string(),
        message: message.to_string(),
        check: None,
    };
    let mut errors = outcome.failed.clone();
    errors.extend(outcome.fatal.as_deref().map(|why| whole("", why)));
    // (what the person is asked, or told in the alert line)
    let archive = outcome.archive.as_deref().or(work.archive());
    let archive = archive.and_then(path::file_name).unwrap_or_default();
    if outcome.locked.is_some() && !outcome.cancelled {
        errors.push(whole(archive, messages::ARCHIVE_LOCKED));
    }
    if outcome.program {
        errors.push(whole(archive, messages::PROGRAM_NOT_RUN));
    }
    if outcome.changed > 0 {
        let why = messages::undo_incomplete(outcome.changed);
        errors.push(whole("", &why.text()));
    }
    errors
}

/// The panel's line under an operation that ended with `errors`: what could not be done, or how many
/// items were not.
fn failed(work: &Work, outcome: &Outcome, errors: &[Failure]) -> String {
    match errors {
        _ if outcome.fatal.is_some() => {
            let why = outcome.fatal.as_deref().unwrap_or_default();
            words::impossible(work, &plain::shown(why))
        }
        // (about the whole of it, in a sentence)
        [one] if one.name.is_empty() => plain::shown(&one.message),
        _ => words::not_done(work, errors.len()),
    }
}

/// The panel's « Détails »: the items not done, then the links left out by name, the first
/// [`DETAILS`]; and how many more there are. What is about the whole operation is in its line
/// already.
fn details(errors: &[Failure], left_out: &LeftOut) -> (Vec<Failure>, u32) {
    let link = |name: &String| Failure {
        name: name.clone(),
        message: agent_words::LINK.to_string(),
        check: None,
    };
    let named = errors.iter().filter(|e| !e.name.is_empty());
    let all = named.clone().count() as u64 + left_out.links;
    let shown: Vec<Failure> = (named.cloned())
        .chain(left_out.links_named.iter().map(link))
        .take(DETAILS)
        .map(|e| Failure {
            name: plain::shown(&e.name),
            message: plain::shown(&e.message),
            ..e
        })
        .collect();
    let more = all.saturating_sub(shown.len() as u64);
    (shown, u32::try_from(more).unwrap_or(u32::MAX))
}

/// What `done`, of the operation `work`, left that can be shown.
fn results_of(work: &Work, done: &Done) -> Vec<PathBuf> {
    if let Done::RenamedAll { dir, names } = done {
        return (names.iter()).map(|(_, to)| path::join(dir, to)).collect();
    }
    result_of(work, done).into_iter().collect()
}

/// What `done`, of the operation `work`, left that can be shown, when it is one thing.
fn result_of(work: &Work, done: &Done) -> Option<PathBuf> {
    match done {
        Done::Copied { to, .. }
        | Done::Stayed { to, .. }
        | Done::Moved { to, .. }
        | Done::Renamed { to, .. }
        | Done::Restored { to, .. } => Some(to.clone()),
        Done::Created { path } => Some(path.clone()),
        Done::Binned { .. } | Done::RenamedAll { .. } => None,
        // (the highest folder made: what was asked for is in it)
        Done::Unpacked { path, made } => Some(match work {
            Work::NewFolder { path: asked } => asked.clone(),
            Work::Compress { .. } => match made.last() {
                Some((archive, _)) => path::join(path, &archive.to_string_lossy()),
                None => path.clone(),
            },
            _ => path.clone(),
        }),
    }
}
