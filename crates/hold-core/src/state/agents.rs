//! The agents connected to Hold, and what `status` tells them of the drives and the panes.

use std::path::{Path, PathBuf};

use super::{Core, Effects, Env};
use crate::agents::protocol::{DriveInfo, PaneInfo, StatusReply};
use crate::drive::DriveKind;
use crate::path;
use crate::search::{RootState, root_letter};

/// The most marked entries [`Core::agent_status`] names in a pane: a reply has a longest size, and
/// their paths are written under the state's lock.
const MARKED: usize = 1000;

/// One connection of an agent; never given again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AgentId(pub u64);

/// An agent connected.
#[derive(Debug)]
pub(crate) struct Agent {
    pub id: AgentId,
    /// Its client's name, numbered when others have it.
    pub name: String,
}

/// The agents.
#[derive(Debug, Default)]
pub(crate) struct Agents {
    /// Those connected, in the order they came.
    pub joined: Vec<Agent>,
    /// The last number given out.
    last: u64,
}

impl Core {
    /// An agent connected, whose program is `client`. Several of one name are numbered from the
    /// second on: `claude-code`, `claude-code 2`.
    pub fn agent_joined(&mut self, client: &str) -> AgentId {
        let agents = &mut self.agents;
        let mut name = client.to_string();
        let mut n = 1;
        while agents.joined.iter().any(|a| a.name == name) {
            n += 1;
            name = format!("{client} {n}");
        }
        agents.last += 1;
        let id = AgentId(agents.last);
        agents.joined.push(Agent { id, name });
        id
    }

    /// The agent's connection ended.
    pub fn agent_left(&mut self, agent: AgentId) -> Effects {
        self.agents.joined.retain(|a| a.id != agent);
        Effects::default()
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
        let mut roots = self.search.roots.iter().flatten();
        letter.is_some()
            && roots.any(|(r, state)| root_letter(r) == letter && *state == RootState::Ready)
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
