//! The copies an earlier Hold left cut off (lot 8, PR 12): the engine finds their journals at the
//! start ([`Core::on_interrupted`]), and each is resumed as an operation of its own
//! ([`Core::cut_resume`]) or forgotten ([`Core::cut_discard`]). Their cards are in the copies
//! window, which opens with them at the start ([`SHOW_CUT_COPIES`], decision 26).

use std::path::Path;

use super::ops::Origin;
use super::{Core, Effects};
use crate::messages::count_fr;
use crate::ops::messages as words;
use crate::ops::view::{CutCard, CutId, OpsWindow};
use crate::ops::{CutCopy, Source, Work};
use crate::path;

/// The cut copies show in the copies window, which opens with them at the start. On since PR 13
/// brought their cards: nothing of them was to show before (decision 26).
pub(crate) const SHOW_CUT_COPIES: bool = true;

/// A cut copy, as the state keeps it.
#[derive(Debug, Clone)]
pub(super) struct Cut {
    id: CutId,
    copy: CutCopy,
    /// Why its last resume did nothing.
    refused: Option<String>,
}

/// The band above the cut copies (mockup lot 8).
const CUT_NOTE: &str = "Hold s’est arrêté pendant ces copies. Rien n’est perdu : ce qui est copié reste, et rien ne repart sans vous.";

impl Core {
    /// The copies an earlier Hold left cut off, found at the start.
    pub fn on_interrupted(&mut self, found: Vec<CutCopy>) -> Effects {
        for copy in found {
            self.ops.next_cut += 1;
            let id = CutId(self.ops.next_cut);
            self.ops.cut.push(Cut {
                id,
                copy,
                refused: None,
            });
        }
        if SHOW_CUT_COPIES && !self.ops.cut.is_empty() {
            self.ops.window = OpsWindow::Open;
        }
        Effects::default()
    }

    /// The cut copies' cards show even with [`SHOW_CUT_COPIES`] off: for the snapshot's fixture,
    /// which pins their shape for the views. Nothing else calls it.
    #[doc(hidden)]
    pub fn show_cut_copies(&mut self) {
        self.ops.cut_shown = true;
    }

    /// « Reprendre »: the copy carries on as an operation of its own, with an ordinary copy's card,
    /// and no undo (decision 130). Nothing while a drive of it is not there.
    pub fn cut_resume(&mut self, id: CutId) -> Effects {
        let mut fx = Effects::default();
        let Some(at) = self.ops.cut.iter().position(|c| c.id == id) else {
            return fx;
        };
        if self.unplugged(&self.ops.cut[at].copy).is_some() {
            return fx;
        }
        let cut = self.ops.cut.remove(at);
        self.ops.resuming.push(cut.clone());
        let c = cut.copy;
        let sources = (c.sources.iter())
            .map(|s| Source {
                path: s.clone(),
                name: path::file_name(s).unwrap_or_default().to_string(),
                is_dir: true,
            })
            .collect();
        let work = Work::Resume {
            journal: c.journal,
            mode: c.mode,
            sources,
            dest: c.dest,
            verify: c.verify,
        };
        let (p, t) = self.active();
        let tab = self.tab(p, t).id;
        self.start_op(work, tab, Origin::New, false, &mut fx);
        self.tick_ops();
        fx
    }

    /// The resume of `work` ended (`kept`: it did not happen, its journal stays, or it left the
    /// queue before it started): the cut copy comes back, saying why (`why`), else it is
    /// forgotten.
    pub(super) fn cut_resumed(&mut self, work: &Work, kept: bool, why: Option<String>) {
        let Work::Resume { journal, .. } = work else {
            return;
        };
        let Some(at) = self
            .ops
            .resuming
            .iter()
            .position(|c| &c.copy.journal == journal)
        else {
            return;
        };
        let mut cut = self.ops.resuming.remove(at);
        if kept {
            cut.refused = why;
            self.ops.cut.push(cut);
            self.ops.cut.sort_by_key(|c| c.id);
        }
    }

    /// « Abandonner »: forgotten; the engine removes its temporary files and its journal. What it
    /// copied stays.
    pub fn cut_discard(&mut self, id: CutId) -> Effects {
        let mut fx = Effects::default();
        if let Some(at) = self.ops.cut.iter().position(|c| c.id == id) {
            fx.cut_discard.push(self.ops.cut.remove(at).copy.journal);
        }
        // (the last card gone, the window closes)
        self.tick_ops();
        fx
    }

    /// Whether cut copies' cards are in the copies window: some are left, and they show
    /// ([`SHOW_CUT_COPIES`]).
    pub(super) fn cuts_shown(&self) -> bool {
        (SHOW_CUT_COPIES || self.ops.cut_shown) && !self.ops.cut.is_empty()
    }

    /// The cut copies' cards, the band above them and the window's header; `None` when there is
    /// none, or they are not to show (`show`, [`SHOW_CUT_COPIES`]).
    pub(super) fn cut_view(&self, show: bool) -> Option<(Vec<CutCard>, String, String)> {
        if !show || self.ops.cut.is_empty() {
            return None;
        }
        let cards: Vec<CutCard> = self.ops.cut.iter().map(|c| self.cut_card(c)).collect();
        let header = format!("Copies coupées · {}", cards.len());
        Some((cards, CUT_NOTE.to_string(), header))
    }

    fn cut_card(&self, c: &Cut) -> CutCard {
        let copy = &c.copy;
        let sources: Vec<Source> = (copy.sources.iter())
            .map(|s| Source {
                path: s.clone(),
                name: path::file_name(s).unwrap_or_default().to_string(),
                is_dir: true,
            })
            .collect();
        let title = words::title(&Work::Resume {
            journal: copy.journal.clone(),
            mode: copy.mode,
            sources,
            dest: copy.dest.clone(),
            verify: copy.verify,
        });
        let percent = match copy.files {
            0 => 0,
            files => (copy.done.min(files) * 100 / files) as u8,
        };
        let when = crate::format::datetime_fr(copy.cut_ms, &*self.env.tz);
        // `25/12/2026 10:58` → `25/12 à 10:58`
        let when = match when.split_once(' ') {
            Some((date, time)) => format!(" · coupée le {} à {time}", &date[..date.len().min(5)]),
            None => String::new(),
        };
        let files = if copy.files <= 1 {
            "fichier"
        } else {
            "fichiers"
        };
        let detail = format!(
            "{} sur {} {files}{when}",
            count_fr(copy.done as u64),
            count_fr(copy.files as u64)
        );
        let missing = self.unplugged(copy);
        CutCard {
            id: c.id,
            title,
            status: "coupée".to_string(),
            percent,
            detail,
            missing: (missing.as_ref())
                .map(|d| format!("{d} n’est pas branché : branchez-le pour reprendre.")),
            resume_off: missing.map(|d| format!("{d} n’est pas branché")),
            refused: c.refused.clone(),
        }
    }

    /// The first drive of `copy` that is not there (`F:`), once the drives are known (decision 128).
    fn unplugged(&self, copy: &CutCopy) -> Option<String> {
        if !self.drives_known() {
            return None;
        }
        let letter = |p: &Path| {
            let s = p.to_str()?;
            let c = s.chars().next()?;
            (c.is_ascii_alphabetic() && s[1..].starts_with(':')).then(|| c.to_ascii_uppercase())
        };
        let paths = copy.sources.iter().chain(std::iter::once(&copy.dest));
        paths.filter_map(|p| letter(p)).find_map(|l| {
            let there = self
                .drives
                .iter()
                .any(|d| d.letter.eq_ignore_ascii_case(&l));
            (!there).then(|| format!("{l}:"))
        })
    }
}
