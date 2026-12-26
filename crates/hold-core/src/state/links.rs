//! Ctrl Maj F5's window in the state (lot 8, « Créer un lien »): the entries taken, the other
//! pane's folder, the kind chosen, and what Windows allows there, learnt off the window's
//! thread ([`LinkCheckJob`], [`Core::on_link_check`]). « Créer » starts one operation
//! ([`Work::CreateLinks`]), which Ctrl Z undoes whole.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::ops::Origin;
use super::{Core, Effects};
use crate::links::{self, LinkFacts, LinkKind, LinkLine};
use crate::listing::TabId;
use crate::ops::{Source, Work};

/// Where Ctrl Maj F5 makes nothing: in an archive or a server's list of shares, or when the
/// other pane is not a folder of a disk (decision 92).
pub const NO_LINK_HERE: &str = "Pas de lien ici.";

/// What Windows allows for a window's links, to learn off its thread. The answer comes back
/// through [`Core::on_link_check`] with `id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkCheckJob {
    /// The window's number: an answer for a closed one is dropped.
    pub id: u64,
    /// The originals.
    pub sources: Vec<PathBuf>,
    /// The folder of the links.
    pub dest: PathBuf,
    /// Every name a link may take ([`links::candidates`]): those already in `dest` are told.
    pub names: Vec<String>,
}

/// The window, while it is open.
#[derive(Debug)]
pub(crate) struct LinkWin {
    /// Its number.
    pub id: u64,
    /// The tab it was opened from.
    pub tab: TabId,
    /// The originals, in the list's order.
    pub sources: Vec<Source>,
    /// The other pane's folder, which does not change (decision 86).
    pub dest: PathBuf,
    /// The kind chosen.
    pub kind: LinkKind,
    /// What Windows allows; `None` until known.
    pub facts: Option<LinkFacts>,
}

/// A kind, as the window offers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkKindView {
    /// The kind.
    pub kind: LinkKind,
    /// `Raccourci (.lnk)`.
    pub name: String,
    /// Its sentence.
    pub says: String,
    /// Why it is greyed out; `None` when it can be chosen. Empty while what Windows allows is
    /// not known yet.
    pub refusal: Option<String>,
}

/// Ctrl Maj F5's window, as the snapshot carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkView {
    /// The window's number, which the answers give back.
    pub id: u64,
    /// `Créer un lien vers 2 éléments`.
    pub title: String,
    /// « Dans »: the other pane's folder, shown, not to be typed in (decision 86).
    pub dest: String,
    /// The kind chosen.
    pub kind: LinkKind,
    /// The four kinds, in order.
    pub kinds: Vec<LinkKindView>,
    /// The originals and their links' names.
    pub lines: Vec<LinkLine>,
    /// The line at the bottom.
    pub summary: String,
    /// `Créer 2 raccourcis`.
    pub button: String,
    /// The button can be pressed: what Windows allows is known, the kind is allowed, no name
    /// is refused.
    pub can_create: bool,
}

impl LinkWin {
    fn refusal(&self, kind: LinkKind) -> Option<String> {
        links::refused(kind, &self.sources, &self.dest, self.facts.as_ref())
    }

    fn lines(&self) -> Vec<LinkLine> {
        links::lines(self.kind, &self.sources, self.facts.as_ref())
    }

    fn can_create(&self) -> bool {
        self.facts.is_some()
            && self.refusal(self.kind).is_none()
            && self.lines().iter().all(|l| l.refusal.is_empty())
    }
}

impl Core {
    /// Ctrl Maj F5: the window, on the marked entries of the active tab, else the one under
    /// the cursor, the links going to the other pane's folder. Refused in an archive or a
    /// server's list, or toward something that is not a folder of a disk (alert line).
    pub(super) fn link_open(&mut self) -> Effects {
        let mut fx = Effects::default();
        if self.dialog_view().is_some() || self.link.is_some() {
            return fx;
        }
        let (p, t) = self.active();
        let other = if self.panes.len() > 1 { 1 - p } else { p };
        let ot = self.panes[other].active;
        let sources = self.selection(p, t);
        let elsewhere = {
            let tab = self.tab(other, ot);
            tab.inside() || tab.shows_results() || self.on_server(other, ot)
        };
        if sources.is_empty() || self.in_archive(p, t) || self.on_server(p, t) || elsewhere {
            self.say(p, t, NO_LINK_HERE);
            return fx;
        }
        let dest = self.tab(other, ot).path().to_path_buf();
        let win = LinkWin {
            id: self.next_window(),
            tab: self.tab(p, t).id,
            sources,
            dest,
            kind: LinkKind::default(),
            facts: None,
        };
        fx.link_checks.push(LinkCheckJob {
            id: win.id,
            sources: win.sources.iter().map(|s| s.path.clone()).collect(),
            dest: win.dest.clone(),
            names: links::candidates(&win.sources),
        });
        self.link = Some(win);
        fx
    }

    /// What Windows allows for window `id`'s links. A kind chosen meanwhile that Windows
    /// refuses goes back to the shortcut.
    pub fn on_link_check(&mut self, id: u64, facts: LinkFacts) -> Effects {
        if let Some(win) = self.link.as_mut().filter(|w| w.id == id) {
            win.facts = Some(facts);
            if win.refusal(win.kind).is_some() {
                win.kind = LinkKind::Shortcut;
            }
        }
        Effects::default()
    }

    /// A kind chosen in the window; a greyed one is not taken.
    pub fn link_set_kind(&mut self, id: u64, kind: LinkKind) {
        if let Some(win) = self.link.as_mut().filter(|w| w.id == id)
            && win.refusal(kind).is_none()
        {
            win.kind = kind;
        }
    }

    /// « Créer »: the links, all in one operation; the window closes. While something is
    /// refused, or what Windows allows is not known, nothing is done.
    pub fn link_confirm(&mut self, id: u64) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = self.link.as_ref().filter(|w| w.id == id) else {
            return fx;
        };
        if !win.can_create() {
            return fx;
        }
        let links = (win.sources.iter())
            .map(|s| (s.clone(), links::link_name(win.kind, s)))
            .collect();
        let work = Work::CreateLinks {
            kind: win.kind,
            dest: win.dest.clone(),
            links,
        };
        let tab = win.tab;
        self.link = None;
        let tab = match self.locate(tab) {
            Some(_) => tab,
            None => self.tab(self.active().0, self.active().1).id,
        };
        self.start_op(work, tab, Origin::New, false, &mut fx);
        self.follow_preview(&mut fx);
        fx
    }

    /// « Annuler », Escape: the window closes, nothing is made.
    pub fn link_cancel(&mut self, id: u64) {
        if self.link.as_ref().is_some_and(|w| w.id == id) {
            self.link = None;
        }
    }

    pub(crate) fn link_view(&self) -> Option<LinkView> {
        self.link.as_ref().map(|w| {
            let lines = w.lines();
            LinkView {
                id: w.id,
                title: links::title(w.sources.len()),
                dest: crate::plain::shown(&w.dest.to_string_lossy()),
                kind: w.kind,
                kinds: (LinkKind::ALL.iter())
                    .map(|&k| LinkKindView {
                        kind: k,
                        name: k.name().to_string(),
                        says: k.says().to_string(),
                        refusal: w.refusal(k),
                    })
                    .collect(),
                summary: links::summary(w.kind, &lines, &w.dest),
                button: links::button(w.kind, w.sources.len()),
                can_create: w.can_create(),
                lines,
            }
        })
    }
}
