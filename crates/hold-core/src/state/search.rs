//! Ctrl F's field (lot 5, spec Partie 1), in the open folder or everywhere, in the state: the field's text, the
//! results of the last search asked (an older answer is dropped), the 12 rows shown, the
//! result chosen, the past searches kept with the session, and where the index stands.
//!
//! The search itself runs in `hold-engine`'s index: [`Core::search_text`] gives a
//! [`SearchJob`] with a new token, [`Core::on_search`] takes its answer. In the open folder,
//! Alt F7's finder runs it: a [`HereJob`], [`Core::on_here_found`] and [`Core::on_here_done`].
//! The size and the
//! date of the rows shown are read apart ([`Effects::search_facts`],
//! [`Core::on_search_facts`]): the index has names only.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::intents::Step;
use super::tab::{Cursor, Target};
use super::{Core, Effects};
use crate::format::{LocalOffset, datetime_fr, size_fr};
use crate::icons;
use crate::keymap::Action;
use crate::path;
use crate::search::{
    Advanced, Hit, Places, Query, RootState, indexing, messages as text, root_letter, utf16_ranges,
};
use crate::settings::{KeptSearch, SEARCH_HISTORY};

/// The rows of the list shown at once; PgUp and PgDn move by as many.
pub const SEARCH_ROWS: usize = 12;

/// The most results one search gives.
pub const MAX_HITS: usize = 10_000;

/// The drives the index takes beside its defaults, and the defaults it leaves out (a letter
/// in both is taken).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexRoots {
    /// `indexDrives`.
    pub added: Vec<char>,
    /// `indexSkipped`.
    pub skipped: Vec<char>,
}

/// A search to run in the index; its answer comes back through [`Core::on_search`] with
/// `token`. A newer job makes it late: the index may drop it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchJob {
    /// Given back with the answer.
    pub token: u64,
    /// What to find.
    pub query: Query,
    /// Hidden files and folders are found too (Hold's « fichiers cachés », Ctrl H).
    pub hidden: bool,
    /// The most results to give back, the best ranked.
    pub max: usize,
}

/// A search of names in the open folder and under it, run as Alt F7's (the index when it holds
/// the folder, else a walk); its answer comes back through [`Core::on_here_found`] and
/// [`Core::on_here_done`] with `token`. A newer job takes its place.
#[derive(Clone)]
pub struct HereJob {
    /// Given back with the answer.
    pub token: u64,
    /// What to find, and in which folder.
    pub rule: Advanced,
    /// The local time zone, which the rule does not use.
    pub tz: Arc<dyn LocalOffset + Send + Sync>,
}

impl std::fmt::Debug for HereJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HereJob")
            .field("token", &self.token)
            .field("rule", &self.rule)
            .finish_non_exhaustive()
    }
}

/// How the search of a [`HereJob`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HereEnd {
    /// The index answered; else the folder was walked.
    pub by_index: bool,
    /// Cut at [`MAX_HITS`] results.
    pub truncated: bool,
    /// The folder could not be read (a share cut, access refused), nor its search started.
    pub unread: bool,
}

/// Where the field searches.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Scope {
    /// The folder of the active pane when the field opened, and under it.
    Folder(PathBuf),
    /// Every indexed drive.
    Everywhere,
}

/// Where the field searches, as the views show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeView {
    /// Every indexed drive, not the open folder.
    pub everywhere: bool,
    /// The folder's name, or « Partout ».
    pub label: String,
    /// The folder, whole; `None` everywhere.
    pub path: Option<String>,
}

/// A button of the list's header that acts on a drive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum IndexNotice {
    /// « Indexer E: (clé USB) »: adds a drive the defaults leave out
    /// ([`Core::index_add_drive`]).
    AddDrive {
        /// The drive's letter.
        letter: char,
        /// The button's text.
        label: String,
    },
    /// « Réessayer »: walks a failed drive again ([`Core::index_retry`]).
    Retry {
        /// The drive's letter.
        letter: char,
        /// The button's text.
        label: String,
    },
}

/// A row of the list: a result, or a past search while the field is empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRow {
    /// The entry's name.
    pub name: String,
    /// The parts of `name` drawn in coral, bold: `[start, end)` ranges in **UTF-16 code
    /// units** (what `String.prototype.slice` takes), sorted, not overlapping.
    pub highlight: Vec<(usize, usize)>,
    /// The folder it is in, whole (the view shortens it by the middle).
    pub folder: String,
    /// A folder.
    pub is_dir: bool,
    /// The key of its icon for the `hold-icon` protocol.
    pub icon: String,
    /// « Dossier », or the file's size once read; `None` until then.
    pub size: Option<String>,
    /// The date it was modified, once read (`20/12/2026 15:33`).
    pub modified: Option<String>,
}

/// A past search, shown while the field is empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PastSearch {
    /// The text searched.
    pub text: String,
    /// When a result of it was last opened (`20/12/2026 15:33`).
    pub date: String,
}

/// « Rechercher partout », while it has the cursor or a text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchView {
    /// The field has the cursor: the list is shown.
    pub open: bool,
    /// The field's text.
    pub text: String,
    /// The results shown, [`SEARCH_ROWS`] at most, from `first` on. Empty until the answer of
    /// the field's text comes: never an older list.
    pub rows: Vec<SearchRow>,
    /// The index of the first row shown among the results.
    pub first: usize,
    /// How many results the answer holds.
    pub total: usize,
    /// The result chosen, an index among the results (or among `history` while the field is
    /// empty); `None` when there is none.
    pub chosen: Option<usize>,
    /// The header's left part: `1 284 résultats`, `Plus de 10 000 résultats`; `None` while the
    /// answer has not come, or with nothing found.
    pub count_line: Option<String>,
    /// The header's right part: where the index stands (`Index à jour · 3 lecteurs`).
    pub index_line: String,
    /// The first walk's share (`Index en construction : D: 62 %`): the thin coral bar.
    pub building: Option<u8>,
    /// A button after `index_line`: « Indexer E: (clé USB) », « Réessayer ».
    pub notice: Option<IndexNotice>,
    /// The gray line at the head of the results: `AppData, node_modules et .git ne sont pas
    /// indexés`, once per session.
    pub excluded_line: Option<String>,
    /// The line of a search that found nothing: `Aucun nom ne contient « facture 2025 ».`
    pub empty_line: Option<String>,
    /// Under it: `Chercher aussi dans le contenu (Alt Maj F7)`, which opens Alt F7 filled (as
    /// Enter does then).
    pub content_too: Option<String>,
    /// The past searches, the most recent first, while the field is empty.
    pub history: Vec<PastSearch>,
    /// The list's foot: the keys that act; `None` when none does.
    /// The keys of the footer and what they do: `[key, text]`, the views put the « · ».
    pub footer: Option<Vec<(String, String)>>,
    /// Where it searches; Tab changes it.
    pub scope: ScopeView,
}

/// The search's part of the state.
#[derive(Debug)]
pub(crate) struct Searches {
    open: bool,
    text: String,
    /// Set each time the field opens: the open folder.
    scope: Scope,
    /// The folder's search came to its end ([`Core::on_here_done`]).
    done: bool,
    /// The index answered the folder's search: what it leaves out was not looked at.
    by_index: bool,
    /// The folder could not be read.
    unread: bool,
    /// ↑ ↓ chose a result: it stays the one chosen as others come.
    moved: bool,
    /// The last token given out.
    token: u64,
    /// The token whose answer `hits` holds.
    answered: Option<u64>,
    hits: Vec<Hit>,
    chosen: usize,
    first: usize,
    /// The size and the date read, by path.
    facts: HashMap<PathBuf, (Option<u64>, Option<i64>)>,
    asked: HashSet<PathBuf>,
    /// The index's roots and their states; `None` before the index says anything.
    roots: Option<Vec<(PathBuf, RootState)>>,
    /// The gray line: shown from the first search's answer until the field first closes.
    excluded: Excluded,
    /// Whether the index found more than [`MAX_HITS`].
    more: bool,
    pub(crate) history: Vec<KeptSearch>,
    pub(crate) index_drives: Vec<char>,
    /// What the index says of each drive, for Paramètres.
    pub(crate) drive_facts: Vec<crate::search::DriveIndex>,
    /// The wall clock, in milliseconds since 1970 (the past searches' dates).
    pub(crate) now: fn() -> i64,
}

impl Searches {
    /// The index's roots and their states, as last told.
    pub(crate) fn roots(&self) -> &[(PathBuf, RootState)] {
        self.roots.as_deref().unwrap_or_default()
    }
}

fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

impl Searches {
    pub(crate) fn new(history: &[KeptSearch], index_drives: &[char]) -> Self {
        Self {
            open: false,
            text: String::new(),
            scope: Scope::Everywhere,
            done: false,
            by_index: false,
            unread: false,
            moved: false,
            token: 0,
            answered: None,
            hits: Vec::new(),
            chosen: 0,
            first: 0,
            facts: HashMap::new(),
            asked: HashSet::new(),
            roots: None,
            excluded: Excluded::NotYet,
            more: false,
            history: history.iter().take(SEARCH_HISTORY).cloned().collect(),
            index_drives: index_drives.to_vec(),
            drive_facts: Vec::new(),
            now: wall_ms,
        }
    }

    /// The results of the field's text, once answered.
    fn current(&self) -> Option<&[Hit]> {
        (self.answered == Some(self.token) && !self.text.trim().is_empty())
            .then_some(self.hits.as_slice())
    }

    /// How many rows ↑ ↓ choose among.
    fn choices(&self) -> usize {
        if self.text.trim().is_empty() {
            self.history.len()
        } else {
            self.current().map_or(0, <[Hit]>::len)
        }
    }

    /// The chosen row within bounds, and in sight.
    fn settle(&mut self) {
        let n = self.choices();
        self.chosen = self.chosen.min(n.saturating_sub(1));
        if self.chosen < self.first {
            self.first = self.chosen;
        } else if self.chosen >= self.first + SEARCH_ROWS {
            self.first = self.chosen + 1 - SEARCH_ROWS;
        }
        self.first = self.first.min(n.saturating_sub(1));
    }

    /// Forgets the results: a newer token makes a late answer drop.
    fn drop_results(&mut self) {
        self.token += 1;
        self.done = false;
        self.by_index = false;
        self.unread = false;
        self.moved = false;
        self.answered = None;
        self.hits.clear();
        self.more = false;
        self.chosen = 0;
        self.first = 0;
    }

    /// The field gives the keyboard back: the gray line has been seen for the session, and
    /// the sizes and dates read are forgotten (read again at the next search: a file may
    /// change in between).
    fn closed(&mut self) {
        self.open = false;
        if self.excluded == Excluded::Showing {
            self.excluded = Excluded::Seen;
        }
        self.facts.clear();
        self.asked.clear();
    }
}

/// The gray line « AppData, node_modules et .git ne sont pas indexés », once a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Excluded {
    NotYet,
    /// From the first answer, through every letter typed, until the field closes.
    Showing,
    Seen,
}

/// `E:`, `E: et F:`, `E:, F: et G:`.
fn letters_fr(letters: &[char]) -> String {
    let named: Vec<String> = letters.iter().map(|l| format!("{l}:")).collect();
    match named.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} et {last}", rest.join(", ")),
    }
}

impl Core {
    pub(crate) fn search_action(&mut self, action: Action) -> Option<Effects> {
        // the list's keys act only while the field has the cursor
        if action != Action::SearchEverywhere
            && action.contexts() == [crate::keymap::KeyContext::Search]
            && !self.search.open
        {
            return Some(Effects::default());
        }
        let fx = match action {
            Action::SearchEverywhere => self.search_focus(),
            Action::SearchUp => self.search_step(-1),
            Action::SearchDown => self.search_step(1),
            Action::SearchPageUp => self.search_step(-(SEARCH_ROWS as i32)),
            Action::SearchPageDown => self.search_step(SEARCH_ROWS as i32),
            Action::SearchOpen => self.search_open(false),
            Action::SearchOpenOther => self.search_open(true),
            Action::SearchAllToPane => self.search_all(),
            // (from the panes, the results tab's: `state/results.rs`)
            Action::AdvancedSearch if self.search.open => self.search_advanced(false),
            Action::AdvancedSearchContent if self.search.open => self.search_advanced(true),
            Action::SearchScope => self.search_scope(),
            Action::SearchClose => self.search_close(),
            Action::SearchLeave => self.search_leave(),
            Action::SearchForget => {
                self.search_forget();
                Effects::default()
            }
            _ => return None,
        };
        Some(fx)
    }

    /// Ctrl F: the cursor in the field (the view selects its text), which searches the open
    /// folder; one that had the cursor keeps its scope. The text there is searched again: the
    /// disk may have changed since. A modal window keeps its keys: nothing then.
    pub fn search_focus(&mut self) -> Effects {
        if self.dialog_view().is_some() {
            return Effects::default();
        }
        if !self.search.open {
            let (p, t) = self.active();
            self.search.scope = Scope::Folder(self.disk_folder(p, t));
        }
        self.search.open = true;
        let text = self.search.text.clone();
        self.search_text(text)
    }

    /// Tab: everywhere instead of the open folder, or back; the text is searched again there.
    pub fn search_scope(&mut self) -> Effects {
        if self.dialog_view().is_some() {
            return Effects::default();
        }
        self.search.scope = match self.search.scope {
            Scope::Folder(_) => Scope::Everywhere,
            Scope::Everywhere => {
                let (p, t) = self.active();
                Scope::Folder(self.disk_folder(p, t))
            }
        };
        let text = self.search.text.clone();
        self.search_text(text)
    }

    /// The rule of a search of the field's text in `dir` and under it.
    fn here_rule(&self, dir: &std::path::Path) -> Advanced {
        Advanced {
            hidden: self.show_hidden,
            ..Advanced::named(
                self.search.text.trim(),
                Places::Folders(vec![dir.to_path_buf()]),
            )
        }
    }

    /// The field's text changed: searched with a new token; an older answer is dropped.
    /// Empty, or spaces only: nothing is searched, the past searches show.
    pub fn search_text(&mut self, text: String) -> Effects {
        let mut fx = Effects::default();
        if self.dialog_view().is_some() {
            return fx;
        }
        self.search.open = true;
        self.search.text = text;
        self.search.drop_results();
        let query = Query::parse(&self.search.text);
        if query.is_empty() {
            fx.here_stop = true;
        } else if let Scope::Folder(dir) = &self.search.scope {
            fx.here = Some(HereJob {
                token: self.search.token,
                rule: self.here_rule(dir),
                tz: self.env.tz.clone(),
            });
        } else {
            fx.here_stop = true;
            fx.search = Some(SearchJob {
                token: self.search.token,
                query,
                hidden: self.show_hidden,
                // one more than shown: « Plus de 10 000 » only when there are more
                max: MAX_HITS + 1,
            });
        }
        fx
    }

    /// The index's answer to the search of `token`, the best ranked first; an answer to an
    /// older token is dropped. The size and the date of the rows shown are asked for. A
    /// second answer to the same token (more of the index walked) keeps the row chosen on
    /// the same result, wherever it ranks now (in sight).
    pub fn on_search(&mut self, token: u64, mut hits: Vec<Hit>) -> Effects {
        let s = &mut self.search;
        if token != s.token || s.text.trim().is_empty() {
            return Effects::default();
        }
        hits.sort();
        s.more = hits.len() > MAX_HITS;
        hits.truncate(MAX_HITS);
        // (a walk finds in any order: the best stays chosen until ↑ ↓ choose another)
        let stays = s.moved || s.scope == Scope::Everywhere;
        let kept = match s.hits.get(s.chosen) {
            Some(was) if s.answered == Some(token) && stays => {
                hits.iter().position(|h| h.path == was.path)
            }
            _ => None,
        };
        match kept {
            Some(i) => s.chosen = i,
            None => {
                s.chosen = 0;
                s.first = 0;
            }
        }
        s.answered = Some(token);
        s.hits = hits;
        if s.excluded == Excluded::NotYet && s.scope == Scope::Everywhere {
            s.excluded = Excluded::Showing;
        }
        s.settle();
        self.search_facts()
    }

    /// More results of the folder's search of `token`, in any order; dropped when late.
    pub fn on_here_found(&mut self, token: u64, batch: Vec<Hit>) -> Effects {
        let s = &self.search;
        // (closed: asked again when it opens)
        if token != s.token || !s.open {
            return Effects::default();
        }
        let mut hits = s.current().map(<[Hit]>::to_vec).unwrap_or_default();
        hits.extend(batch);
        self.on_search(token, hits)
    }

    /// The folder's search of `token` ended.
    pub fn on_here_done(&mut self, token: u64, end: HereEnd) {
        let s = &mut self.search;
        if token != s.token {
            return;
        }
        s.answered = Some(token);
        s.done = true;
        s.by_index = end.by_index;
        s.unread = end.unread && s.hits.is_empty();
        s.more |= end.truncated;
        if end.by_index && s.excluded == Excluded::NotYet {
            s.excluded = Excluded::Showing;
        }
    }

    /// The size (files) and the date read for rows shown; `None` where they did not read in
    /// time.
    /// Neither read in time: asked again when the row is shown again.
    /// Nothing once the field has closed (read again at its next opening).
    pub fn on_search_facts(&mut self, facts: Vec<(PathBuf, Option<u64>, Option<i64>)>) {
        if !self.search.open {
            return;
        }
        for (path, size, modified) in facts {
            if size.is_none() && modified.is_none() {
                self.search.asked.remove(&path);
            } else {
                self.search.facts.insert(path, (size, modified));
            }
        }
    }

    /// ↑ ↓ (`delta` ±1), PgUp PgDn (±12): another result, or past search, chosen; the list
    /// scrolls to keep it in sight. The facts of rows newly shown are asked for.
    pub fn search_step(&mut self, delta: i32) -> Effects {
        if self.dialog_view().is_some() {
            return Effects::default();
        }
        let s = &mut self.search;
        let n = s.choices();
        if n == 0 {
            return Effects::default();
        }
        s.moved = true;
        s.chosen = s.chosen.saturating_add_signed(delta as isize).min(n - 1);
        s.settle();
        self.search_facts()
    }

    /// A click on row `index` (among the results): as Enter on it.
    pub fn search_pick(&mut self, index: usize) -> Effects {
        if index >= self.search.choices() {
            return Effects::default();
        }
        self.search.chosen = index;
        self.search.settle();
        self.search_open(false)
    }

    /// Enter (`other_pane` false), Ctrl Enter (true): the chosen result's folder in the
    /// active pane, or in the other one (shown if need be; the active pane stays), the
    /// cursor on the result; on a folder, its parent with the cursor on it. The search is
    /// kept in the past searches, the field closes and empties. With the field empty, the
    /// chosen past search is searched again.
    pub fn search_open(&mut self, other_pane: bool) -> Effects {
        if self.dialog_view().is_some() {
            return Effects::default();
        }
        if self.search.text.trim().is_empty() {
            return match self.search.history.get(self.search.chosen) {
                Some(past) => {
                    let text = past.text.clone();
                    self.search_text(text)
                }
                None => Effects::default(),
            };
        }
        if self.search.unread {
            return Effects::default();
        }
        if self.search.current().is_some_and(<[Hit]>::is_empty) {
            // « Entrée chercher dans le contenu »
            return self.search_advanced(true);
        }
        let Some(hit) = self
            .search
            .current()
            .and_then(|h| h.get(self.search.chosen))
            .cloned()
        else {
            return Effects::default();
        };
        let (Some(dir), Some(name)) = (path::parent(&hit.path), path::file_name(&hit.path)) else {
            return Effects::default();
        };
        let name: Arc<str> = name.into();
        self.keep_search();
        let mut fx = Effects {
            here_stop: true,
            ..Effects::default()
        };
        let (p, t) = self.active();
        let to = if other_pane { 1 - p } else { p };
        if other_pane {
            self.open_dir_in_pane(to, dir, &mut fx);
        } else if !path::same(&dir, self.tab(p, t).path()) {
            self.go(p, t, Step::To(dir), &mut fx);
        }
        let tt = self.panes[to].active;
        let tab = self.tab_mut(to, tt);
        let up = tab.up();
        tab.cursor = Cursor::on(Target::Entry(name));
        tab.cursor.resolve(&tab.list, up);
        self.search.closed();
        self.search.text.clear();
        self.search.drop_results();
        fx
    }

    /// Shift Enter: every result in a results tab of the active pane ([`MAX_HITS`] at most);
    /// the search is kept in the past searches, the field closes and empties. Nothing before
    /// the answer, nor with nothing found. In the open folder, the tab runs the whole search
    /// itself, as Alt F7's, whatever came yet.
    pub fn search_all(&mut self) -> Effects {
        if self.dialog_view().is_some() {
            return Effects::default();
        }
        if let Scope::Folder(dir) = &self.search.scope {
            let nothing = self.search.done && self.search.hits.is_empty();
            if nothing || self.search.text.trim().is_empty() {
                return Effects::default();
            }
            let rule = self.here_rule(dir);
            self.keep_search();
            self.search.closed();
            self.search.text.clear();
            self.search.drop_results();
            let mut fx = self.advanced_start(rule);
            fx.here_stop = true;
            return fx;
        }
        let hits: Vec<(PathBuf, bool, u32)> = match self.search.current() {
            Some(hits) if !hits.is_empty() => (hits.iter())
                .map(|h| (h.path.clone(), h.is_dir, h.attrs))
                .collect(),
            _ => return Effects::default(),
        };
        let (text, capped) = (self.search.text.trim().to_string(), self.search.more);
        self.keep_search();
        self.search.closed();
        self.search.text.clear();
        self.search.drop_results();
        self.search_all_to_pane(&text, hits, capped)
    }

    /// Alt F7 from the field (`content` false): the window with its text in « Rechercher »;
    /// Alt Shift F7, and Enter when nothing is found: with it in « Contenu ». « Dans » is where the
    /// field searches, but for the content, never read everywhere: the active pane's folder. The field gives the keyboard back, its text kept.
    pub fn search_advanced(&mut self, content: bool) -> Effects {
        if self.dialog_view().is_some() {
            return Effects::default();
        }
        let typed = self.search.text.trim().to_string();
        let places = match &self.search.scope {
            Scope::Folder(dir) => Places::Folders(vec![dir.clone()]),
            Scope::Everywhere => Places::Indexed,
        };
        self.search.closed();
        let mut fx = self.advanced_open(content);
        fx.here_stop = true;
        if let Some(w) = self.advanced.as_mut() {
            if content && !typed.is_empty() {
                w.view.rule.content = Some(crate::search::ContentRule {
                    text: typed,
                    case: false,
                    whole_words: false,
                    regex: false,
                });
            } else if !content {
                w.view.rule = Advanced {
                    hidden: w.view.rule.hidden,
                    ..Advanced::named(&typed, places)
                };
            }
        }
        fx
    }

    /// The field's text joins the past searches, first, dated now.
    fn keep_search(&mut self) {
        let s = &mut self.search;
        let text = s.text.trim().to_string();
        s.history.retain(|k| k.text != text);
        s.history.insert(
            0,
            KeptSearch {
                text,
                at: (s.now)(),
            },
        );
        s.history.truncate(SEARCH_HISTORY);
    }

    /// Escape: empties the field if it has text; else gives the keyboard back to the pane.
    pub fn search_close(&mut self) -> Effects {
        if self.search.text.is_empty() {
            self.search.closed();
        } else {
            self.search.text.clear();
            self.search.drop_results();
        }
        Effects {
            here_stop: true,
            ..Effects::default()
        }
    }

    /// A click elsewhere: gives the keyboard back to the pane, the text kept.
    pub fn search_leave(&mut self) -> Effects {
        self.search.closed();
        Effects {
            here_stop: true,
            ..Effects::default()
        }
    }

    /// Delete, the field empty: the chosen past search is taken off the list.
    pub fn search_forget(&mut self) {
        let s = &mut self.search;
        if s.text.trim().is_empty() && s.chosen < s.history.len() {
            s.history.remove(s.chosen);
            s.settle();
        }
    }

    /// The past search of row `index` taken off the list (the view's `search_forget`), as
    /// Delete on it; nothing while the field has text (its rows are results).
    pub fn search_forget_at(&mut self, index: usize) {
        if self.search.text.trim().is_empty() && index < self.search.history.len() {
            self.search.chosen = index;
            self.search_forget();
        }
    }

    /// What the index says of each drive Windows has (its file system, whether it is indexed
    /// by default, its names), for Paramètres › Recherche et index.
    pub fn on_index_drives(&mut self, drives: Vec<crate::search::DriveIndex>) {
        self.search.drive_facts = drives;
    }

    /// Where the index of each root stands, all of them each time; told again as a first walk
    /// publishes more of its index. While a first walk goes on (and when it ends), the results
    /// shown are searched again under the same token: the list grows, the row chosen stays on
    /// its result ([`Self::on_search`]).
    pub fn on_index_state(&mut self, roots: Vec<(PathBuf, RootState)>) -> Effects {
        let building = |roots: &[(PathBuf, RootState)]| {
            roots
                .iter()
                .any(|(_, st)| matches!(st, RootState::Building { .. }))
        };
        let s = &mut self.search;
        let grows = s.roots.as_deref().is_some_and(building) || building(&roots);
        s.roots = Some(roots);
        // (a folder is walked meanwhile, whole)
        let grows = grows && s.scope == Scope::Everywhere;
        if !grows || !s.open || s.answered != Some(s.token) || s.text.trim().is_empty() {
            return Effects::default();
        }
        Effects {
            search: Some(SearchJob {
                token: s.token,
                query: Query::parse(&s.text),
                hidden: self.show_hidden,
                max: MAX_HITS + 1,
            }),
            ..Effects::default()
        }
    }

    /// « Indexer E: »: the drive joins the index, kept in the settings
    /// ([`Effects::index_roots`]).
    pub fn index_add_drive(&mut self, letter: char) -> Effects {
        let letter = letter.to_ascii_uppercase();
        let mut fx = Effects::default();
        if !letter.is_ascii_alphabetic() {
            return fx;
        }
        if !self.search.index_drives.contains(&letter) {
            self.search.index_drives.push(letter);
        }
        self.prefs.index_skipped.retain(|l| *l != letter);
        fx.index_roots = Some(self.index_roots());
        fx
    }

    /// The drives the index takes, as the settings say ([`Effects::index_roots`]).
    pub fn index_roots(&self) -> IndexRoots {
        IndexRoots {
            added: self.search.index_drives.clone(),
            skipped: self.prefs.index_skipped.clone(),
        }
    }

    /// « Réessayer »: the failed drive is walked again ([`Effects::index_retry`]).
    pub fn index_retry(&mut self, letter: char) -> Effects {
        Effects {
            index_retry: vec![letter.to_ascii_uppercase()],
            ..Effects::default()
        }
    }

    /// The facts of the rows shown not asked for yet.
    fn search_facts(&mut self) -> Effects {
        let s = &mut self.search;
        let Some(hits) = s.current() else {
            return Effects::default();
        };
        let wanted: Vec<PathBuf> = hits
            .iter()
            .skip(s.first)
            .take(SEARCH_ROWS)
            .filter(|h| !s.facts.contains_key(&h.path) && !s.asked.contains(&h.path))
            .map(|h| h.path.clone())
            .collect();
        s.asked.extend(wanted.iter().cloned());
        Effects {
            search_facts: wanted,
            ..Effects::default()
        }
    }

    /// The header's right part, its bar and its button, by the spec's table; the first
    /// state that applies, in this order: a failed drive, an index to redo, a walk given
    /// up, the first walk, drives not indexed, up to date. Empty before the index says
    /// anything.
    fn index_header(&self) -> (String, Option<u8>, Option<IndexNotice>) {
        let Some(roots) = &self.search.roots else {
            return (String::new(), None, None);
        };
        let first = |want: fn(&RootState) -> bool| {
            roots
                .iter()
                .find(|(_, s)| want(s))
                .map(|(r, s)| (root_letter(r).unwrap_or('?'), *s))
        };
        if let Some((l, _)) = first(|s| matches!(s, RootState::Failed { .. })) {
            let notice = IndexNotice::Retry {
                letter: l,
                label: "Réessayer".into(),
            };
            return (text::failed(l), None, Some(notice));
        }
        if let Some((l, _)) = first(|s| *s == RootState::Redo) {
            return (text::redo(l), None, None);
        }
        if let Some((l, _)) = first(|s| *s == RootState::GivenUp) {
            return (text::given_up(l), None, None);
        }
        if let Some((l, RootState::Building { percent })) =
            first(|s| matches!(s, RootState::Building { .. }))
        {
            return (text::building(l, percent), Some(percent.unwrap_or(0)), None);
        }
        let drives = indexing(&self.drives, roots);
        let unindexed: Vec<_> = drives.iter().filter(|d| d.state.is_none()).collect();
        if let Some(offer) = unindexed.first() {
            let letters: Vec<char> = unindexed.iter().map(|d| d.letter).collect();
            let notice = IndexNotice::AddDrive {
                letter: offer.letter,
                label: text::add_drive(offer.letter, offer.kind),
            };
            let line = text::unindexed(roots.len(), &letters_fr(&letters), letters.len());
            return (line, None, Some(notice));
        }
        (text::ready(roots.len()), None, None)
    }

    /// The tooltip of the field: where the index stands, `ancien` after a failed drive whose
    /// kept index still answers. Empty before the index says anything.
    pub(crate) fn index_tip(&self) -> String {
        let (line, _, _) = self.index_header();
        let old = self
            .search
            .roots
            .iter()
            .flatten()
            .any(|(_, s)| matches!(s, RootState::Failed { old: true }));
        if old {
            format!("{line} (ancien)")
        } else {
            line
        }
    }

    /// The snapshot's part: `None` while the field has neither the cursor nor a text.
    pub(crate) fn search_view(&self) -> Option<SearchView> {
        let s = &self.search;
        if !s.open && s.text.is_empty() {
            return None;
        }
        let empty_text = s.text.trim().is_empty();
        let hits = s.current();
        let here = match &s.scope {
            Scope::Folder(dir) => Some(dir),
            Scope::Everywhere => None,
        };
        let searching = here.is_some() && !empty_text && !s.done;
        let (index_line, building, notice) = match here {
            Some(_) if searching => (text::SEARCHING.to_string(), None, None),
            Some(dir) => (dir.to_string_lossy().into_owned(), None, None),
            None => self.index_header(),
        };
        let query = Query::parse(&s.text);
        let rows: Vec<SearchRow> = hits
            .unwrap_or_default()
            .iter()
            .skip(s.first)
            .take(SEARCH_ROWS)
            .map(|h| self.search_row(&query, h))
            .collect();
        let total = hits.map_or(0, <[Hit]>::len);
        let count_line = if total > 0 {
            let building = || {
                s.roots
                    .iter()
                    .flatten()
                    .any(|(_, st)| matches!(st, RootState::Building { .. }))
            };
            let partial = if here.is_some() {
                searching
            } else {
                building()
            };
            Some(text::results(total, s.more, partial))
        } else if s.unread {
            None
        } else if hits.is_some() && !empty_text {
            Some(text::NO_RESULT.to_string())
        } else if empty_text && !s.history.is_empty() {
            Some(text::RECENT.to_string())
        } else {
            None
        };
        let empty_line = (hits.is_some() && total == 0).then(|| {
            if s.unread {
                text::UNREAD.to_string()
            } else {
                text::no_name_contains(&s.text, here.is_some())
            }
        });
        let history: Vec<PastSearch> = if empty_text {
            s.history
                .iter()
                .map(|k| PastSearch {
                    text: k.text.clone(),
                    date: datetime_fr(k.at, &*self.env.tz),
                })
                .collect()
        } else {
            Vec::new()
        };
        let choices = if empty_text { history.len() } else { total };
        let footer = if empty_text && !history.is_empty() {
            Some(text::footer(text::FOOTER_HISTORY, here.is_some()))
        } else if total > 0 {
            Some(text::footer(text::FOOTER, here.is_some()))
        } else if s.unread {
            Some(text::footer(&[], here.is_some()))
        } else if empty_line.is_some() {
            Some(text::footer(text::FOOTER_NOTHING, here.is_some()))
        } else {
            None
        };
        Some(SearchView {
            open: s.open,
            text: s.text.clone(),
            rows,
            first: s.first,
            total,
            chosen: (choices > 0).then_some(s.chosen),
            count_line,
            index_line,
            building,
            notice,
            excluded_line: (s.excluded == Excluded::Showing
                && hits.is_some()
                && (here.is_none() || s.by_index))
                .then(|| text::EXCLUDED.to_string()),
            content_too: empty_line
                .as_ref()
                .filter(|_| !s.unread)
                .map(|_| text::CONTENT_TOO.to_string()),
            empty_line,
            history,
            footer,
            scope: match here {
                Some(dir) => ScopeView {
                    everywhere: false,
                    label: path::file_name(dir).map(str::to_string).unwrap_or_else(|| {
                        dir.to_string_lossy().trim_end_matches('\\').to_string()
                    }),
                    path: Some(dir.to_string_lossy().into_owned()),
                },
                None => ScopeView {
                    everywhere: true,
                    label: text::EVERYWHERE.to_string(),
                    path: None,
                },
            },
        })
    }

    fn search_row(&self, query: &Query, hit: &Hit) -> SearchRow {
        let name = path::file_name(&hit.path).unwrap_or_default().to_string();
        let folder = path::parent(&hit.path)
            .map(|d| d.to_string_lossy().into_owned())
            .unwrap_or_default();
        let facts = self.search.facts.get(&hit.path);
        let size = if hit.is_dir {
            Some("Dossier".to_string())
        } else {
            facts.and_then(|f| f.0).map(size_fr)
        };
        let modified = facts
            .and_then(|f| f.1)
            .map(|ms| datetime_fr(ms, &*self.env.tz))
            .filter(|d| !d.is_empty());
        SearchRow {
            highlight: utf16_ranges(&name, &query.highlight(&name)),
            icon: icons::name_key(&name, hit.is_dir, &*self.env.icons).to_string(),
            name,
            folder,
            is_dir: hit.is_dir,
            size,
            modified,
        }
    }
}
