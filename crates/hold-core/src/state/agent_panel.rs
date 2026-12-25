//! The « Agents » panel and the title bar's indicator (mockup `docs/mockups/agents`): each agent
//! with its operations, those that wait for the person first; and the permanent deletion asked, once
//! the person opened it. The words are [`agent_words`](crate::ops::agent_words)'s, made when an
//! operation starts and when it ends: nothing here goes through its items.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::agents::{AgentOpState, Kept};
use super::{Core, Effects};
use crate::messages;
use crate::ops::agent_words::{self as words, Said};
use crate::ops::view::ApprovalItem;
use crate::ops::{Failure, OpId};
use crate::plain;

/// The most paths of [`ApprovalView::items`]; the question on screen
/// ([`QuestionView::Delete`](crate::ops::view::QuestionView::Delete)) has them all.
const APPROVAL_ITEMS: usize = 100;

/// The most lines of an operation's « Détails »: every line of the panel goes with each snapshot.
pub(super) const DETAILS: usize = 5;

/// What the « Agents » panel shows, and its indicator.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentsView {
    /// Those connected, and those that worked since Hold opened: first who asks, then who works,
    /// then the latest.
    pub agents: Vec<AgentView>,
    /// How many questions wait for an answer.
    pub asking: u32,
    /// How many operations are under way, or wait for their turn.
    pub running: u32,
    /// The indicator's label and tip: `Agents : 1 question, 1 opération en cours`.
    pub label: String,
    /// The permanent deletion on screen; `None` without one.
    pub approval: Option<ApprovalView>,
}

/// An agent and its operations. Two connections of one name, one after the other, are one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentView {
    /// Its name.
    pub name: String,
    /// It is connected.
    pub connected: bool,
    /// Its operations: the questions, then what is under way, then the rest, the latest first.
    pub ops: Vec<AgentOpView>,
}

/// Where a line of the panel stands: [`AgentOpState`], with what became of the operation since.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentRowState {
    /// A permanent deletion to allow.
    Approval,
    /// A conflict, or the room.
    Asking,
    /// Under way.
    Running,
    /// In the queue.
    Waiting,
    /// « fini ».
    Done,
    /// « annulé »: all it did was undone.
    Undone,
    /// « arrêté » before its end: what it did stays.
    Stopped,
    /// « refusé »: nothing was deleted.
    Refused,
    /// « erreurs ».
    Errors,
}

/// An operation of an agent, as a line of the panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentOpView {
    /// Its number, for the buttons.
    pub id: OpId,
    /// `Déplacer 12 fichiers → D:\Factures`.
    pub title: String,
    /// The same, nothing cut: the tooltip.
    pub title_tip: String,
    /// Where it stands.
    pub state: AgentRowState,
    /// The same in words, at the right: `attend votre réponse`, `62 %`, `fini`.
    pub status: String,
    /// The bar, 0 to 100, while it is under way.
    pub percent: Option<u8>,
    /// The line under the title.
    pub detail: String,
    /// The same, nothing cut.
    pub detail_tip: String,
    /// « Détails »: what was not done, and the links left out.
    pub errors: Vec<Failure>,
    /// How many more there are.
    pub errors_more: u32,
    /// « Annuler » is offered.
    pub can_undo: bool,
    /// « Montrer » is offered.
    pub can_show: bool,
}

/// « Supprimer définitivement … ? »: what the person allows or refuses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalView {
    /// The operation it will be.
    pub op: OpId,
    /// Who asks.
    pub agent: String,
    /// `Supprimer définitivement 100 éléments`.
    pub title: String,
    /// The first [`APPROVAL_ITEMS`].
    pub items: Vec<ApprovalItem>,
    /// How many more there are.
    pub more: u32,
}

/// What « Montrer » shows of an operation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentShow {
    /// The first thing it made that is still its own.
    pub made: Option<PathBuf>,
    /// The folder it is about.
    pub place: Option<PathBuf>,
}

impl Core {
    /// What « Montrer » on operation `id` has to show; whether it is still there is the caller's to
    /// see, since the state reads no disk. `None` for an operation no longer kept.
    pub fn agent_to_show(&self, id: OpId) -> Option<AgentShow> {
        let op = self.agent_op(id)?;
        Some(AgentShow {
            made: op.results.into_iter().next(),
            place: op.place,
        })
    }

    /// « Montrer » had nothing left to show: the alert line says so.
    pub fn agent_nothing_to_show(&mut self) -> Effects {
        let (p, t) = self.active();
        self.say(p, t, messages::AGENT_PLACE_GONE);
        Effects::default()
    }

    /// « Annuler » in the panel; the alert line says why it cannot be.
    pub fn agent_undo_pressed(&mut self, id: OpId) -> Effects {
        let undone = self.agent_undo(None, id).map(|(_, fx)| fx);
        self.or_said(undone)
    }

    /// « Arrêter » in the panel; the alert line says why it cannot be.
    pub fn agent_stop_pressed(&mut self, id: OpId) -> Effects {
        let stopped = self.agent_cancel(None, id);
        self.or_said(stopped)
    }

    fn or_said(&mut self, done: Result<Effects, String>) -> Effects {
        done.unwrap_or_else(|why| {
            let (p, t) = self.active();
            self.say(p, t, &plain::shown(&why));
            Effects::default()
        })
    }

    /// The panel and the indicator; `None` while no agent is connected nor has worked.
    pub(crate) fn agents_view(&self) -> Option<AgentsView> {
        if self.agents.joined.is_empty() && self.agents.ops.is_empty() {
            return None;
        }
        let mut agents: Vec<(AgentView, Rank)> = Vec::new();
        let mut at: HashMap<&str, usize> = HashMap::new();
        for a in &self.agents.joined {
            at.insert(&a.name, agents.len());
            let view = AgentView {
                name: a.name.clone(),
                connected: true,
                ops: Vec::new(),
            };
            agents.push((view, Rank::default()));
        }
        let (mut asking, mut running) = (0, 0);
        // (the latest first)
        for kept in self.agents.ops.iter().rev() {
            let Some(op) = self.agent_row(kept) else {
                continue;
            };
            let i = *at.entry(&kept.name).or_insert_with(|| {
                let view = AgentView {
                    name: kept.name.clone(),
                    connected: false,
                    ops: Vec::new(),
                };
                agents.push((view, Rank::default()));
                agents.len() - 1
            });
            let (view, rank) = &mut agents[i];
            rank.latest = rank.latest.max(op.id.0);
            match order(op.state) {
                0 => {
                    asking += 1;
                    rank.asks = true;
                }
                1 | 2 => {
                    running += 1;
                    rank.works = true;
                }
                _ => {}
            }
            view.ops.push(op);
        }
        agents.sort_by_key(|(_, rank)| std::cmp::Reverse(*rank));
        let agents = agents.into_iter().map(|(mut a, _)| {
            a.ops.sort_by_key(|op| order(op.state));
            a
        });
        Some(AgentsView {
            agents: agents.collect(),
            asking,
            running,
            label: words::label(asking, running),
            approval: self.approval_view(),
        })
    }

    fn approval_view(&self) -> Option<ApprovalView> {
        let (op, title, items) = self.approval_shown()?;
        let kept = self.agents.op(op)?;
        Some(ApprovalView {
            op,
            agent: kept.name.clone(),
            title: title.to_string(),
            items: items.iter().take(APPROVAL_ITEMS).cloned().collect(),
            more: items.len().saturating_sub(APPROVAL_ITEMS) as u32,
        })
    }

    /// The line of `op`; `None` for an undo that went well, which its operation's line tells.
    fn agent_row(&self, op: &Kept) -> Option<AgentOpView> {
        let mut row = AgentOpView {
            id: op.id,
            title: op.words.title.text.clone(),
            title_tip: op.words.title.tip.clone(),
            state: AgentRowState::Done,
            status: String::new(),
            percent: None,
            detail: String::new(),
            detail_tip: String::new(),
            errors: Vec::new(),
            errors_more: 0,
            can_undo: false,
            can_show: op.place.is_some(),
        };
        let detail = match &op.end {
            Some(end) => {
                if op.undoes && end.state == AgentOpState::Done {
                    return None;
                }
                let left = !end.record.done.is_empty();
                row.can_undo = op.undoable && op.undoing.is_none() && left;
                row.errors.clone_from(&end.details);
                row.errors_more = end.details_more;
                (row.state, row.status) = match end.state {
                    _ if op.undone => (AgentRowState::Undone, "annulé".into()),
                    AgentOpState::Refused => (AgentRowState::Refused, "refusé".into()),
                    AgentOpState::Cancelled => (AgentRowState::Stopped, "arrêté".into()),
                    AgentOpState::Failed => (AgentRowState::Errors, "erreurs".into()),
                    _ => (AgentRowState::Done, "fini".into()),
                };
                if op.undone {
                    row.errors.clear();
                    row.errors_more = 0;
                    match end.state {
                        AgentOpState::Done => op.words.undone.clone(),
                        // (not all of it had been done)
                        _ => Said::plain(words::ALL_BACK),
                    }
                } else if op.undoing.is_some() {
                    Said::plain(words::UNDOING)
                } else if end.lost && !left {
                    end.said.clone().and(Said::plain(words::REST_FINAL))
                } else {
                    end.said.clone()
                }
            }
            None => {
                let (state, _) = self.agent_op_now(op.id)?;
                let (status, percent, said) = self.agent_op_words(op.id);
                row.state = match state {
                    AgentOpState::Approval => AgentRowState::Approval,
                    AgentOpState::Asking => AgentRowState::Asking,
                    AgentOpState::Waiting => AgentRowState::Waiting,
                    _ => AgentRowState::Running,
                };
                row.status = status;
                match row.state {
                    AgentRowState::Running => row.percent = Some(percent),
                    _ => row.can_show = false,
                }
                match state {
                    AgentOpState::Approval => op.words.place.clone(),
                    _ => said,
                }
            }
        };
        (row.detail, row.detail_tip) = (detail.text, detail.tip);
        Some(row)
    }
}

/// The order of the agents, the greatest first.
#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    asks: bool,
    works: bool,
    latest: u64,
}

/// The order of the lines: the questions, what is under way, what waits, the rest.
fn order(state: AgentRowState) -> u8 {
    match state {
        AgentRowState::Approval | AgentRowState::Asking => 0,
        AgentRowState::Running => 1,
        AgentRowState::Waiting => 2,
        _ => 3,
    }
}
