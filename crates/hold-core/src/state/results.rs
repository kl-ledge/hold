//! A search's results in a tab (lot 5, spec Partie 3): Alt F7's window, the results tab, its
//! status line, and its keys.
//!
//! The results are kept in memory, in the tab, as long as it is open. Each is an [`Entry`] whose
//! name is its whole path (`D:\Projets\2024\facture.pdf`): [`path::join`] gives it back as it
//! is, so every key that acts on the folder's entries acts on them. The tab's folder is
//! [`results_path`], which the listing service serves from memory ([`Effects::results`], ADR
//! 0005): sorts, the quick filter, the cursor and the marks are those of any folder.
//!
//! A result found in an archive is named by the archive's path and the member's
//! (`D:\a.zip\photos\x.jpg`); the results know which archive it is in ([`Results::members`]).
//! It opens as a folder of the archive, and its keys are those of an archive (lot 4).
//!
//! The search itself runs in `hold-engine` ([`Effects::find`], [`Effects::find_stop`]); its
//! results come back through [`Core::on_found`], its progress through
//! [`Core::on_find_progress`] and its end through [`Core::on_find_done`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::intents::Step;
use super::search::MAX_HITS;
use super::tab::{Cursor, Target};
use super::{Core, Effects, Tab};
use crate::archive::{ArchivePlace, Place, ResultsPlace, results_id, results_path};
use crate::entry::{Entry, EntryKind, result_entry, shown_name};
use crate::format::LocalOffset;
use crate::keymap::Action;
use crate::listing::TabId;
use crate::ops::{Done, Outcome, Work};
use crate::path;
use crate::search::{Advanced, ContentMatcher, DateRule, Places, messages as text};

/// A search to run for a results tab; its results come back with `run`. Running another for the
/// same tab replaces it.
#[derive(Clone)]
pub struct FindJob {
    /// The tab.
    pub tab: TabId,
    /// Given back with the results, the progress and the end.
    pub run: u64,
    /// What to find.
    pub rule: Advanced,
    /// The local time zone: « Ces derniers » days and months are counted in it.
    pub tz: Arc<dyn LocalOffset + Send + Sync>,
    /// A flat view's reading ([`flat`](super::flat)): every file, without the cap of a
    /// search's results nor the index.
    pub flat: bool,
}

impl std::fmt::Debug for FindJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FindJob")
            .field("tab", &self.tab)
            .field("run", &self.run)
            .field("rule", &self.rule)
            .field("flat", &self.flat)
            .finish_non_exhaustive()
    }
}

/// The size and date to read for results that came without them (Ctrl F's Shift Enter): read
/// as Alt F7's results of the index are, and handed to [`Core::on_result_facts`] with `run`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultFactsJob {
    /// The tab.
    pub tab: TabId,
    /// Given back with the facts; another run started in the tab stops the reading.
    pub run: u64,
    /// The results whose size and date to read.
    pub paths: Vec<PathBuf>,
}

/// Results a deletion may or may not have taken away (cancelled, or some items failed): the
/// disk is asked whether each is still there, and those it says are gone come back through
/// [`Core::on_results_gone`] with `run`. A result the disk cannot tell about (too slow,
/// refused) is not gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultCheckJob {
    /// The tab.
    pub tab: TabId,
    /// Given back with the answer; another run in the tab makes it late.
    pub run: u64,
    /// The results to look for.
    pub paths: Vec<PathBuf>,
}

/// Where a search stands while it runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindProgress {
    /// Files read (their content, their size or their date).
    pub read: u64,
    /// Results found.
    pub found: u64,
    /// Files online only, skipped unread.
    pub online: u64,
    /// Files refused or locked, skipped.
    pub refused: u64,
    /// The folder being read.
    pub at: PathBuf,
    /// The folders read, those asked for among them (a flat view counts them).
    pub dirs: u64,
}

/// How a search ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindEnd {
    /// Files read.
    pub read: u64,
    /// Results found.
    pub found: u64,
    /// Files online only, skipped unread.
    pub online: u64,
    /// Files refused or locked, skipped.
    pub refused: u64,
    /// How long it took, in milliseconds.
    pub elapsed_ms: u64,
    /// A name alone, found by the index: no file was read.
    pub by_index: bool,
    /// The files skipped because the content rule took too long on them, in the order met:
    /// the first is named in the alert line.
    pub slow: Vec<PathBuf>,
    /// It stopped at [`MAX_HITS`] results, with more to find: « Les 10 000 premiers
    /// résultats : précisez la recherche. » in place of the end line.
    pub truncated: bool,
    /// The folders read, those asked for among them.
    pub dirs: u64,
    /// The folders that could not be read, and why, in the order met (a flat view names them:
    /// « 2 dossiers illisibles, sautés »).
    pub unreadable: Vec<(PathBuf, Unreadable)>,
}

/// Why a folder could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreadable {
    /// Windows refused it, or could not reach it.
    Refused,
    /// Another program holds it.
    Locked,
    /// Its content lives only in the cloud.
    OnlineOnly,
}

impl Unreadable {
    /// What follows its path in a flat view's list of the folders skipped: « D:\x : accès
    /// refusé ».
    pub fn text(self) -> &'static str {
        match self {
            Unreadable::Refused => "accès refusé",
            Unreadable::Locked => "utilisé par un autre programme",
            Unreadable::OnlineOnly => "en ligne seulement",
        }
    }
}

/// The results the listing service serves under [`results_path`]`(id)`: all of them, as they
/// are now; `None` when the tab closed and they are forgotten.
#[derive(Debug, Clone)]
pub struct ResultsStore {
    /// The results' number.
    pub id: u64,
    /// Every result, or `None` to forget them.
    pub entries: Option<Arc<[Entry]>>,
}

/// What a results tab shows besides its list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultsTab {
    /// The search in words, in the path line: `*.pdf · contenu « facture » · dans D:\Projets`.
    pub line: String,
    /// The status line: `Recherche… 12 430 fichiers lus · 37 trouvés · D:\Projets\2024\…`,
    /// `Arrêtée : 37 trouvés`, `37 trouvés dans 12 430 fichiers, en 4,2 s`…
    pub status: String,
    /// The search runs: the thin coral bar under the tabs.
    pub running: bool,
    /// The gray line of a search on « Tous les lecteurs indexés ».
    pub excluded_line: Option<String>,
}

/// Alt F7's window, while it is open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvancedWindow {
    /// What fills it: the results tab's search (Alt F7 there), else the defaults (the active
    /// pane's folder in « Dans », « Fichiers cachés et système » as the panes show them).
    pub rule: Advanced,
    /// Filled from a results tab's search.
    pub filled: bool,
    /// The cursor starts in « Contenu » (Alt Shift F7).
    pub content: bool,
    /// The line under « Dans »: `Choisissez où chercher.`…
    pub place_error: Option<String>,
    /// The line under « Contenu »: a regular expression refused.
    pub content_error: Option<String>,
    /// The line under « Modifié »: « Ces derniers » at 0
    /// ([`text::COUNT_INVALID`](crate::search::messages::COUNT_INVALID)).
    pub date_error: Option<String>,
    /// « Dans »'s list, in its order ([`Core::place_choices`]).
    pub places: Vec<PlaceChoice>,
    /// « Rechercher »'s list: the names searched for, the most recent first.
    pub names: Vec<String>,
    /// What « Effacer » puts back in « Dans »: the active pane's folder, for a results tab the
    /// folder it was on before the search, as when the window opens empty.
    pub home: PathBuf,
}

/// A line of « Dans »'s list: choosing it puts its [`text`](Self::text) in the field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceChoice {
    /// Which line.
    pub kind: PlaceKind,
    /// What goes in the field: [`text::PLACE_INDEXED`], `C:\`, a folder, folders joined by
    /// [`text::PLACE_SEPARATOR`].
    pub text: String,
    /// The gray label beside it: the drive's name (`Système`), « Autre volet », « Sélection »;
    /// `None` for « Tous les lecteurs indexés ».
    pub note: Option<String>,
}

/// The kinds of [`PlaceChoice`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaceKind {
    /// « Tous les lecteurs indexés ».
    Indexed,
    /// A drive of the drives bar, ready.
    Drive,
    /// The other pane's folder.
    OtherPane,
    /// The folders selected in the active pane.
    Selection,
}

/// Alt F7's window in the state.
#[derive(Debug, Clone)]
pub(crate) struct AdvancedWin {
    pub view: AdvancedWindow,
    /// The results tab it was opened from: « Rechercher » runs the search there again.
    pub from: Option<TabId>,
}

/// Where a tab's search stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Run {
    Running(FindProgress),
    /// Escape stopped it with that many results.
    Stopped(u64),
    Done(FindEnd),
    /// Ctrl F's results, put in the tab (Shift Enter); more than [`MAX_HITS`] when `capped`.
    Index {
        capped: bool,
    },
}

/// A tab's results, kept as long as the tab is open.
#[derive(Debug, Clone)]
pub(crate) struct Results {
    pub place: ResultsPlace,
    /// Every result, named by its whole path.
    pub hits: Vec<Entry>,
    /// The run whose results are taken; any other is late.
    pub run: u64,
    pub state: Run,
    /// The one folder searched: the « Dossier » column shows the paths under it. `None` with
    /// several folders or all the indexed drives: the whole paths.
    pub base: Option<PathBuf>,
    /// The folder a result led to (Enter, Ctrl PgUp, Ctrl ← →): Backspace and Ctrl PgUp there
    /// come back to the results, until the tab leaves it.
    pub reached: Option<PathBuf>,
    /// The result the cursor was on when the tab left the results: it is on it again when they
    /// come back.
    pub back_to: Option<Arc<str>>,
    /// The results found in an archive (« Dans les archives »), by name: the archive, and the
    /// member's path in it (`/` separated). The state reads no disk: this is how it knows.
    pub members: HashMap<Arc<str>, (PathBuf, String)>,
    /// The folder the tab was on before the search: kept in the session, proposed by F5 from
    /// the other pane. Not the history's: Backspace from a result's folder puts that folder
    /// behind the results.
    pub before: PathBuf,
    /// A flat view's pace (spec, decision 10): its rows are stored and listed again at most
    /// every [`PACE`], then once at the end and once at Escape. `None` for a search, which has
    /// its cap.
    pub paced: Option<Pace>,
}

/// The least time between two listings of a flat view's rows while it reads.
pub(crate) const PACE: Duration = Duration::from_millis(250);

/// When a flat view's rows were last listed, and whether some came since.
#[derive(Debug, Clone, Default)]
pub(crate) struct Pace {
    pub at: Option<Instant>,
    pub behind: bool,
}

impl Results {
    pub(super) fn store(&self) -> ResultsStore {
        ResultsStore {
            id: self.place.id,
            entries: Some(self.hits.clone().into()),
        }
    }

    pub(super) fn running(&self) -> bool {
        matches!(self.state, Run::Running(_))
    }

    /// The status line.
    fn status(&self) -> String {
        match &self.state {
            Run::Running(p) => {
                text::running(p.read, self.hits.len() as u64, &p.at.to_string_lossy())
            }
            Run::Stopped(found) => text::stopped(*found),
            Run::Done(end) if end.truncated => text::FIRST_RESULTS.to_string(),
            Run::Done(end) if end.by_index => text::finished_by_index(end.found, end.elapsed_ms),
            Run::Done(end) => {
                text::finished(end.found, end.read, end.elapsed_ms, end.online, end.refused)
            }
            Run::Index { capped: true } => text::FIRST_RESULTS.to_string(),
            Run::Index { capped: false } => text::from_index(self.hits.len() as u64),
        }
    }

    /// The « Dossier » column of the result named `name`: the folder under the one searched
    /// (`2024\client-moreau\factures`, `""` for the folder itself), the whole folder with
    /// several folders; and the whole folder, for its tip.
    pub fn folder_column(&self, name: &str) -> (String, String) {
        let whole = name.rsplit_once('\\').map_or("", |(dir, _)| dir);
        let whole = if whole.ends_with(':') {
            format!("{whole}\\")
        } else {
            whole.to_string()
        };
        let under = self
            .base
            .as_deref()
            .and_then(|base| path::below(base, Path::new(&whole)))
            .map(|rest| rest.replace('/', "\\"));
        (under.unwrap_or_else(|| whole.clone()), whole)
    }
}

impl Tab {
    /// Whether the tab shows its results (and not a folder a result led to).
    pub(crate) fn shows_results(&self) -> bool {
        matches!((&self.results, results_id(self.path())), (Some(r), Some(id)) if r.place.id == id)
    }

    /// The folder of an archive the result named `name` is in, when it was found in one; `None`
    /// for any other entry, and outside the results.
    pub(crate) fn result_member(&self, name: &str) -> Option<ArchivePlace> {
        let r = self.results.as_ref().filter(|_| self.shows_results())?;
        let (file, inner) = r.members.get(name)?;
        let folder = inner.rsplit_once('/').map_or("", |(dir, _)| dir);
        Some(ArchivePlace {
            file: file.clone(),
            inner: folder.to_string(),
            kind: String::new(),
            editable: false,
        })
    }

    /// The folder of an archive the entry `name` of the list is in, and its name there: every
    /// entry's inside an archive, a result's found in one.
    pub(crate) fn archive_of<'a>(&self, name: &'a str) -> Option<(ArchivePlace, &'a str)> {
        match self.result_member(name) {
            Some(place) => Some((place, shown_name(name))),
            None => Some((self.place.at(self.path())?, name)),
        }
    }

    /// The folder a results tab shows where a folder is named (the command line's prompt, the
    /// quick view and the viewer): that of the result under the cursor, which may be in an
    /// archive (`E:\a.zip\photos`), else the folder the tab was on before. `None` outside
    /// results, whose own path is no folder.
    pub(crate) fn results_folder(&self) -> Option<PathBuf> {
        if !self.shows_results() {
            return None;
        }
        let hit = self.list.entry_at(self.cursor.row, self.up());
        let dir = hit.and_then(|e| path::parent(Path::new(&*e.name)));
        Some(dir.unwrap_or_else(|| self.kept_path().to_path_buf()))
    }

    /// The folder of the disk a results tab stands for (a program started from the command
    /// line, a `cd`): [`results_folder`](Self::results_folder), but beside the archive for a
    /// result found in one, as inside an archive.
    pub(crate) fn results_disk_folder(&self) -> Option<PathBuf> {
        let dir = self.results_folder()?;
        let hit = self.list.entry_at(self.cursor.row, self.up());
        let archive = hit.and_then(|e| self.result_member(&e.name));
        Some(archive.and_then(|a| path::parent(&a.file)).unwrap_or(dir))
    }

    /// The folder kept for the tab in the session and for Ctrl Shift T: its own, but for a
    /// results tab, the folder it was on before (the results are not kept).
    pub(crate) fn kept_path(&self) -> &Path {
        if results_id(self.path()).is_none() {
            return self.path();
        }
        if let Some(r) = &self.results {
            return &r.before;
        }
        self.history
            .back_entries()
            .find(|p| results_id(p).is_none())
            .unwrap_or(self.path())
    }
}

/// `path` and the folders above it.
fn with_parents(path: &Path) -> impl Iterator<Item = PathBuf> {
    std::iter::successors(Some(path.to_path_buf()), |p| {
        path::parent(p).filter(|up| up != p)
    })
}

/// The items an operation renamed: where each is now, by where it was before it.
#[derive(Default)]
struct Renamed {
    /// By the key of the path it had.
    to: HashMap<String, PathBuf>,
    /// The key it had, by that of the path it has now.
    was: HashMap<String, String>,
}

impl Renamed {
    /// Adds items renamed at once: their names may be swapped. One renamed before goes on from
    /// where it was.
    fn add(&mut self, pairs: &[(PathBuf, PathBuf)]) {
        let from: Vec<String> = (pairs.iter())
            .map(|(from, _)| {
                let from = path::key(from);
                self.was.remove(&from).unwrap_or(from)
            })
            .collect();
        for (from, (_, to)) in from.into_iter().zip(pairs) {
            self.was.insert(path::key(to), from.clone());
            self.to.insert(from, to.clone());
        }
    }

    /// The item now at `path` is gone: the key of the path it had before them all.
    fn forget(&mut self, path: &Path) -> String {
        let now = path::key(path);
        let was = self.was.remove(&now).unwrap_or(now);
        self.to.remove(&was);
        was
    }

    /// The item renamed that `hit` is, or is in, and where it is now.
    fn of(&self, hit: &Path) -> Option<(PathBuf, &PathBuf)> {
        if self.to.is_empty() {
            return None;
        }
        with_parents(hit).find_map(|p| self.to.get(&path::key(&p)).map(|to| (p, to)))
    }
}

impl Core {
    // ---- Alt F7's window -----------------------------------------------------------------

    /// Alt F7, Alt Shift F7 (`content`): the window, filled with the results tab's search, or
    /// with the defaults elsewhere.
    pub fn advanced_open(&mut self, content: bool) -> Effects {
        if self.dialog_view().is_some() {
            return Effects::default();
        }
        let (p, t) = self.active();
        let tab = self.tab(p, t);
        // (a flat view's: the window for its folder, as from the folder)
        let filled = tab
            .results
            .as_ref()
            .filter(|_| tab.shows_results() && !tab.shows_flat());
        let (rule, from) = match filled {
            Some(r) => (r.place.rule.clone(), Some(tab.id)),
            None => {
                let here = tab.kept_path().to_path_buf();
                let mut rule = Advanced::named("", Places::Folders(vec![here]));
                rule.hidden = self.show_hidden;
                (rule, None)
            }
        };
        self.advanced = Some(AdvancedWin {
            view: AdvancedWindow {
                rule,
                filled: from.is_some(),
                content,
                place_error: None,
                content_error: None,
                date_error: None,
                places: Vec::new(),
                names: Vec::new(),
                home: PathBuf::new(),
            },
            from,
        });
        Effects::default()
    }

    /// « Annuler », Escape: the window closes.
    pub fn advanced_cancel(&mut self) {
        self.advanced = None;
    }

    /// « Rechercher »: the search starts in a results tab of the active pane, the one the window
    /// was opened from if it was, else a new one right of the active tab; the window closes. A
    /// search that cannot start keeps the window open, with the line under its field.
    pub fn advanced_start(&mut self, rule: Advanced) -> Effects {
        let mut fx = Effects::default();
        let place_error = rule.check().err();
        let content_error = rule
            .content
            .as_ref()
            .and_then(|c| ContentMatcher::new(c).err())
            .map(|e| text::content_error(e).to_string());
        let date_error = matches!(rule.modified, Some(DateRule::Last { count: 0, .. }))
            .then(|| text::COUNT_INVALID.to_string());
        if place_error.is_some() || content_error.is_some() || date_error.is_some() {
            let from = self.advanced.as_ref().and_then(|w| w.from);
            let filled = self.advanced.as_ref().is_some_and(|w| w.view.filled);
            let content = self.advanced.as_ref().is_some_and(|w| w.view.content);
            self.advanced = Some(AdvancedWin {
                view: AdvancedWindow {
                    rule,
                    filled,
                    content,
                    place_error,
                    content_error,
                    date_error,
                    places: Vec::new(),
                    names: Vec::new(),
                    home: PathBuf::new(),
                },
                from,
            });
            return fx;
        }
        let from = self.advanced.take().and_then(|w| w.from);
        self.keep_name(&rule.text);
        let place = self.results_place(rule.clone());
        let base = match &rule.places {
            Places::Folders(paths) if paths.len() == 1 => Some(paths[0].clone()),
            _ => None,
        };
        let again = from
            .and_then(|id| self.locate(id))
            .filter(|&(p, t)| p == self.active_pane && self.tab(p, t).shows_results());
        let run = self.next_generation();
        let results = Results {
            place,
            hits: Vec::new(),
            run,
            state: Run::Running(FindProgress::default()),
            base,
            reached: None,
            back_to: None,
            members: HashMap::new(),
            before: PathBuf::new(),
            paced: None,
        };
        let (p, t) = match again {
            Some((p, t)) => {
                let tab = self.tab_mut(p, t);
                let id = tab.id;
                if tab.results.as_ref().is_some_and(|r| r.running()) {
                    fx.find_stop.push(id);
                }
                // (the same path: the results take the place of those before)
                let mut results = results;
                if let Some(old) = &tab.results {
                    results.place.id = old.place.id;
                    results.before = old.before.clone();
                }
                tab.results = Some(Box::new(results));
                tab.marks.clear();
                tab.filter = None;
                tab.unfiltered = None;
                tab.cursor = Cursor::on(Target::Top);
                self.panes[p].active = t;
                self.list(p, t, &mut fx);
                (p, t)
            }
            None => self.open_results(results, &mut fx),
        };
        let tab = self.tab(p, t);
        fx.results
            .push(tab.results.as_ref().expect("results").store());
        fx.find.push(FindJob {
            tab: tab.id,
            run,
            rule,
            tz: self.env.tz.clone(),
            flat: false,
        });
        fx
    }

    /// The place of a new search: its number, title and line.
    fn results_place(&mut self, rule: Advanced) -> ResultsPlace {
        ResultsPlace {
            id: self.next_generation(),
            title: text::results_title(&rule.text),
            line: text::results_line(&rule, &*self.env.tz),
            rule,
        }
    }

    /// A results tab right of the active tab, active, on `results`; its history starts on the
    /// active tab's folder, where it goes back to (Alt ←, the next session).
    fn open_results(&mut self, results: Results, fx: &mut Effects) -> (usize, usize) {
        let (p, t) = self.active();
        let origin = self.tab(p, t);
        let (dir, sort, view) = (origin.kept_path().to_path_buf(), origin.sort, origin.view);
        let id = self.new_tab_id();
        let mut results = results;
        results.before = dir.clone();
        let mut tab = Tab::new(id, dir, sort, view, false);
        tab.history.navigate(results_path(results.place.id));
        tab.place = Place::Results(results.place.clone());
        tab.results = Some(Box::new(results));
        let at = t + 1;
        self.panes[p].tabs.insert(at, tab);
        self.panes[p].active = at;
        self.list(p, at, fx);
        (p, at)
    }

    // ---- the search's answers ------------------------------------------------------------

    /// Results of run `run` of tab `tab`: added to the list, the cursor staying on its entry.
    /// Dropped when late (another run, Escape, the tab closed).
    pub fn on_found(&mut self, tab: TabId, run: u64, found: Vec<(PathBuf, Entry)>) -> Effects {
        let found = found
            .into_iter()
            .map(|(path, e)| (result_entry(&path.to_string_lossy(), &e), None))
            .collect();
        self.take_found(tab, run, found)
    }

    /// Results of run `run` of tab `tab` found in archives (« Dans les archives »): each is the
    /// archive, the member's path in it (`/` separated) and its entry. Named by the archive's
    /// path and the member's (`D:\a.zip\photos\x.jpg`), they show the member's name, and the
    /// archive and its folder in the « Dossier » column; they open as a folder of the archive.
    pub fn on_found_members(
        &mut self,
        tab: TabId,
        run: u64,
        found: Vec<(PathBuf, String, Entry)>,
    ) -> Effects {
        let found = found
            .into_iter()
            .map(|(archive, inner, e)| {
                // (not `path::join`: a member's path is no path of the disk, even `C:/x`)
                let at = archive.to_string_lossy();
                let whole = format!(
                    "{}\\{}",
                    at.trim_end_matches('\\'),
                    inner.replace('/', "\\")
                );
                let e = result_entry(&whole, &e);
                (e, Some((archive, inner)))
            })
            .collect();
        self.take_found(tab, run, found)
    }

    /// Results, as entries named by their whole path, with the archive they were found in.
    fn take_found(
        &mut self,
        tab: TabId,
        run: u64,
        found: Vec<(Entry, Option<(PathBuf, String)>)>,
    ) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        let now = self.now();
        let tab = self.tab_mut(p, t);
        let Some(r) = tab.results.as_mut().filter(|r| r.run == run && r.running()) else {
            return fx;
        };
        if found.is_empty() {
            return fx;
        }
        for (e, member) in found {
            if let Some(member) = member {
                r.members.insert(e.name.clone(), member);
            }
            r.hits.push(e);
        }
        if let Some(pace) = r.paced.as_mut() {
            if pace
                .at
                .is_some_and(|at| now.saturating_duration_since(at) < PACE)
            {
                pace.behind = true;
                return fx;
            }
            pace.at = Some(now);
            pace.behind = false;
        }
        fx.results.push(r.store());
        if tab.shows_results() {
            self.relist(p, t, true, &mut fx);
        }
        fx
    }

    /// A flat view's rows that came since it was last listed, listed now: when [`PACE`] has
    /// passed while it reads (the walk's progress comes every 100 ms), and always once it
    /// ended. Nothing for a search, nor when late.
    pub fn find_catch_up(&mut self, tab: TabId, run: u64) -> Effects {
        let mut fx = Effects::default();
        if let Some((p, t)) = self.locate(tab) {
            self.catch_up(p, t, run, &mut fx);
        }
        fx
    }

    fn catch_up(&mut self, p: usize, t: usize, run: u64, fx: &mut Effects) {
        let now = self.now();
        let tab = self.tab_mut(p, t);
        let Some(r) = tab.results.as_mut().filter(|r| r.run == run) else {
            return;
        };
        let running = r.running();
        let Some(pace) = r.paced.as_mut().filter(|pace| pace.behind) else {
            return;
        };
        if running
            && pace
                .at
                .is_some_and(|at| now.saturating_duration_since(at) < PACE)
        {
            return;
        }
        pace.at = Some(now);
        pace.behind = false;
        fx.results.push(r.store());
        if tab.shows_results() {
            self.relist(p, t, true, fx);
        }
    }

    /// Where run `run` of tab `tab` stands. Returns whether the state changed.
    pub fn on_find_progress(&mut self, tab: TabId, run: u64, progress: FindProgress) -> bool {
        let Some((p, t)) = self.locate(tab) else {
            return false;
        };
        match self.tab_mut(p, t).results.as_mut() {
            Some(r) if r.run == run && r.running() => {
                r.state = Run::Running(progress);
                true
            }
            _ => false,
        }
    }

    /// Run `run` of tab `tab` ended. Returns whether the state changed; nothing after Escape,
    /// whose line stays.
    pub fn on_find_done(&mut self, tab: TabId, run: u64, end: FindEnd) -> bool {
        let Some((p, t)) = self.locate(tab) else {
            return false;
        };
        let slow = match self.tab_mut(p, t).results.as_mut() {
            Some(r) if r.run == run && r.running() => {
                let slow = end.slow.first().cloned().map(|f| (f, end.slow.len() - 1));
                r.state = Run::Done(end);
                slow
            }
            _ => return false,
        };
        if let Some((file, others)) = slow {
            let name = path::file_name(&file)
                .map_or_else(|| file.to_string_lossy().into_owned(), String::from);
            self.say(p, t, &text::too_slow(&name, others));
        }
        true
    }

    /// The size and date read for results of run `run` of tab `tab` that came without them (a
    /// name alone, found by the index): their entries take them, and the list is sorted
    /// again. `None` where it could not be read: the entry keeps what it had. Dropped when
    /// late (another run, the tab closed).
    pub fn on_result_facts(
        &mut self,
        tab: TabId,
        run: u64,
        facts: Vec<(PathBuf, Option<u64>, Option<i64>)>,
    ) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        let tab = self.tab_mut(p, t);
        let Some(r) = tab.results.as_mut().filter(|r| r.run == run) else {
            return fx;
        };
        let read: std::collections::HashMap<String, (Option<u64>, Option<i64>)> = facts
            .into_iter()
            .filter(|(_, size, modified)| size.is_some() || modified.is_some())
            .map(|(path, size, modified)| (path.to_string_lossy().into_owned(), (size, modified)))
            .collect();
        let mut changed = false;
        for e in &mut r.hits {
            let Some(&(size, modified)) = read.get(&*e.name) else {
                continue;
            };
            if let Some(size) = size.filter(|_| e.kind != EntryKind::Dir) {
                e.size = size;
            }
            if let Some(modified) = modified {
                e.modified_ms = modified;
            }
            changed = true;
        }
        if !changed {
            return fx;
        }
        fx.results.push(r.store());
        if tab.shows_results() {
            self.relist(p, t, true, &mut fx);
        }
        fx
    }

    /// The results of run `run` of tab `tab` the disk says are gone, after a deletion that
    /// did not end whole ([`ResultCheckJob`]): they leave the list, and with an archive gone,
    /// the members found in it. Dropped when late.
    pub fn on_results_gone(&mut self, tab: TabId, run: u64, gone: Vec<PathBuf>) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        let tab = self.tab_mut(p, t);
        let Some(r) = tab.results.as_mut().filter(|r| r.run == run) else {
            return fx;
        };
        let before = r.hits.len();
        let members = &r.members;
        r.hits.retain(|e| {
            let whole = members
                .get(&e.name)
                .map_or(Path::new(&*e.name), |(a, _)| a.as_path());
            !gone.iter().any(|g| path::same(g, whole))
        });
        if r.hits.len() == before {
            return fx;
        }
        fx.results.push(r.store());
        if tab.shows_results() {
            self.relist(p, t, true, &mut fx);
        }
        fx
    }

    // ---- keys ----------------------------------------------------------------------------

    /// The keys that act otherwise in a results tab, or in the folder a result led to; `true`
    /// when the key was taken here.
    pub(super) fn results_key(&mut self, action: Action, fx: &mut Effects) -> bool {
        let (p, t) = self.active();
        let tab = self.tab(p, t);
        let showing = tab.shows_results();
        let reached = tab
            .results
            .as_ref()
            .and_then(|r| r.reached.as_deref())
            .is_some_and(|d| path::same(d, tab.path()));
        match action {
            Action::AdvancedSearch | Action::AdvancedSearchContent => {
                fx.merge(self.advanced_open(action == Action::AdvancedSearchContent));
            }
            Action::SearchStop => self.results_stop(p, t, fx),
            Action::Refresh if showing => self.results_again(p, t, fx),
            Action::Parent if showing => self.results_to_hit(p, t, None, fx),
            Action::Parent if reached => self.results_back(p, t, fx),
            Action::OpenLeft | Action::OpenRight if showing => {
                let to = usize::from(action == Action::OpenRight);
                self.results_to_hit(p, t, Some(to), fx);
            }
            Action::NewFolder if showing => self.say(p, t, text::NO_NEW_FOLDER),
            Action::NewFile if showing => self.say(p, t, text::NO_NEW_FILE),
            _ => return false,
        }
        true
    }

    /// Escape: the search stops, its results kept: « Arrêtée : 37 trouvés ».
    fn results_stop(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let tab = self.tab_mut(p, t);
        let id = tab.id;
        if let Some(r) = tab.results.as_mut().filter(|r| r.running()) {
            r.state = Run::Stopped(r.hits.len() as u64);
            let run = r.run;
            fx.find_stop.push(id);
            self.catch_up(p, t, run, fx);
        }
    }

    /// Ctrl R: the search runs again from nothing.
    fn results_again(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let run = self.next_generation();
        let tab = self.tab_mut(p, t);
        let id = tab.id;
        let Some(r) = tab.results.as_mut() else {
            return;
        };
        if r.running() {
            fx.find_stop.push(id);
        }
        r.hits.clear();
        r.members.clear();
        r.run = run;
        r.state = Run::Running(FindProgress::default());
        let (store, rule) = (r.store(), r.place.rule.clone());
        tab.marks.clear();
        tab.filter = None;
        tab.unfiltered = None;
        tab.cursor = Cursor::on(Target::Top);
        fx.results.push(store);
        fx.find.push(FindJob {
            tab: id,
            run,
            rule,
            tz: self.env.tz.clone(),
            flat: false,
        });
        self.list(p, t, fx);
    }

    /// Ctrl PgUp (and Backspace, the same key's action) on a result: its folder in the tab, the
    /// cursor on it; Ctrl ←, Ctrl → (`pane`): the same in that pane's active tab.
    fn results_to_hit(&mut self, p: usize, t: usize, pane: Option<usize>, fx: &mut Effects) {
        let row = self.tab(p, t).cursor.row;
        self.results_to_hit_at(p, t, row, pane, fx);
    }

    /// [`results_to_hit`](Self::results_to_hit) for the result on `row`. One found in an
    /// archive: the folder of the archive it is in.
    pub(super) fn results_to_hit_at(
        &mut self,
        p: usize,
        t: usize,
        row: u32,
        pane: Option<usize>,
        fx: &mut Effects,
    ) {
        let tab = self.tab(p, t);
        let Some(e) = tab.list.entry_at(row, tab.up()) else {
            return;
        };
        let inside = tab.result_member(&e.name);
        let hit = PathBuf::from(&*e.name);
        let (Some(dir), Some(name)) = (path::parent(&hit), path::file_name(&hit)) else {
            return;
        };
        let name: Arc<str> = name.into();
        let to = match pane {
            Some(to) => {
                self.open_dir_in_pane(to, dir.clone(), fx);
                to
            }
            None => {
                self.go(p, t, Step::To(dir.clone()), fx);
                p
            }
        };
        let tt = self.panes[to].active;
        if let Some(place) = inside {
            self.known_in_archive(to, tt, &dir, place);
        }
        let tab = self.tab_mut(to, tt);
        tab.cursor = Cursor::on(Target::Entry(name));
        tab.find_cursor();
    }

    /// Enter on the result on `row`, found in an archive: a folder of the archive is entered;
    /// a file's folder of the archive opens, the cursor on it, as Ctrl PgUp does.
    pub(super) fn results_open_member(&mut self, p: usize, t: usize, row: u32, fx: &mut Effects) {
        let tab = self.tab(p, t);
        let Some(e) = tab.list.entry_at(row, tab.up()) else {
            return;
        };
        let member = tab.results.as_ref().and_then(|r| r.members.get(&e.name));
        let (Some((file, inner)), true) = (member, e.is_dir()) else {
            self.results_to_hit_at(p, t, row, None, fx);
            return;
        };
        let place = ArchivePlace {
            file: file.clone(),
            inner: inner.clone(),
            kind: String::new(),
            editable: false,
        };
        let dir = PathBuf::from(&*e.name);
        self.go(p, t, Step::To(dir.clone()), fx);
        let t = self.panes[p].active;
        self.known_in_archive(p, t, &dir, place);
    }

    /// Tab `t`, which went to `dir`, a folder of an archive a result is in: it is at `place`
    /// before its listing says, as when Enter goes into an archive (its keys are refused).
    fn known_in_archive(&mut self, p: usize, t: usize, dir: &Path, place: ArchivePlace) {
        let tab = self.tab_mut(p, t);
        if path::same(tab.path(), dir) && tab.place.at(dir).is_none() {
            tab.place = Place::Archive(place);
        }
    }

    /// Backspace, Ctrl PgUp in the folder a result led to: back to the results, the cursor on
    /// that result.
    fn results_back(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let Some(r) = self.tab(p, t).results.as_ref() else {
            return;
        };
        let (to, back_to) = (results_path(r.place.id), r.back_to.clone());
        self.go(p, t, Step::To(to), fx);
        if let Some(name) = back_to {
            let tab = self.tab_mut(p, t);
            tab.cursor = Cursor::on(Target::Entry(name));
        }
    }

    /// Tab `t` went from `from`, its cursor on `was`, to `to`: what the results keep of it.
    pub(super) fn results_went(
        &mut self,
        p: usize,
        t: usize,
        from: &Path,
        to: &Path,
        was: &Target,
    ) {
        let tab = self.tab_mut(p, t);
        let Some(r) = tab.results.as_mut() else {
            return;
        };
        let mine = |at: &Path| results_id(at) == Some(r.place.id);
        if mine(to) {
            r.reached = None;
        } else if mine(from) {
            // (the history keeps no results to come back to: Backspace does, from there)
            tab.history.forget(|at| results_id(at).is_some());
            r.reached = Some(to.to_path_buf());
            r.back_to = match was {
                Target::Entry(name) => Some(name.clone()),
                Target::Top | Target::Root | Target::Group(_) => None,
            };
        } else if r.reached.as_deref().is_some_and(|d| path::same(d, from)) {
            r.reached = None;
        }
    }

    /// The tab at the results' place: [`Place::Results`] when its folder is its results.
    pub(super) fn results_known(&self, p: usize, t: usize) -> Option<Place> {
        let tab = self.tab(p, t);
        let r = tab.results.as_ref().filter(|_| tab.shows_results())?;
        Some(Place::Results(r.place.clone()))
    }

    /// Tab `tab` closes: its results are forgotten, its search stopped.
    pub(super) fn results_closed(&mut self, tab: &Tab, fx: &mut Effects) {
        if let Some(r) = &tab.results {
            // (Shift Enter's results may still have their size and date read)
            if r.running() || matches!(r.state, Run::Index { .. }) {
                fx.find_stop.push(tab.id);
            }
            fx.results.push(ResultsStore {
                id: r.place.id,
                entries: None,
            });
        }
    }

    // ---- Ctrl F's Shift Enter ------------------------------------------------------------

    /// Shift Enter in Ctrl F's list: all its results in a results tab of the active pane,
    /// [`MAX_HITS`] at most (the status line says so past them), with the attributes the
    /// index read. The field closes.
    pub(super) fn search_all_to_pane(
        &mut self,
        text: &str,
        hits: Vec<(PathBuf, bool, u32)>,
        capped: bool,
    ) -> Effects {
        let mut fx = Effects::default();
        let entries: Vec<Entry> = hits
            .iter()
            .take(MAX_HITS)
            .map(|(path, is_dir, attrs)| {
                let whole = path.to_string_lossy();
                let kind = if *is_dir {
                    EntryKind::Dir
                } else {
                    EntryKind::File
                };
                result_entry(&whole, &Entry::new(shown_name(&whole), kind, 0, 0, *attrs))
            })
            .collect();
        let rule = Advanced::named(text, Places::Indexed);
        let place = self.results_place(rule);
        let run = self.next_generation();
        let paths = entries.iter().map(|e| PathBuf::from(&*e.name)).collect();
        let results = Results {
            place,
            hits: entries,
            run,
            state: Run::Index { capped },
            base: None,
            reached: None,
            back_to: None,
            members: HashMap::new(),
            before: PathBuf::new(),
            paced: None,
        };
        let store = results.store();
        let list = {
            let mut list = Effects::default();
            self.open_results(results, &mut list);
            list
        };
        let (p, t) = self.active();
        fx.result_facts.push(ResultFactsJob {
            tab: self.tab(p, t).id,
            run,
            paths,
        });
        fx.results.push(store);
        fx.merge(list);
        fx
    }

    // ---- operations ----------------------------------------------------------------------

    /// The disk is asked whether the results among `paths` (or under them) are still there;
    /// those it says are gone leave the list ([`on_results_gone`](Self::on_results_gone)).
    fn results_check(&mut self, paths: &[PathBuf], fx: &mut Effects) {
        for p in 0..self.panes.len() {
            for t in 0..self.panes[p].tabs.len() {
                let id = self.tab(p, t).id;
                let Some(r) = self.tab(p, t).results.as_ref() else {
                    continue;
                };
                // (a member found in an archive is there while its archive is: the disk is
                // asked about the archive, which it can tell about, not about the member)
                let mut found: Vec<PathBuf> = Vec::new();
                for e in &r.hits {
                    let hit = PathBuf::from(&*e.name);
                    if !paths.iter().any(|g| path::below(g, &hit).is_some()) {
                        continue;
                    }
                    let ask = r
                        .members
                        .get(&e.name)
                        .map_or(hit, |(archive, _)| archive.clone());
                    if !found.iter().any(|f| path::same(f, &ask)) {
                        found.push(ask);
                    }
                }
                if !found.is_empty() {
                    fx.result_checks.push(ResultCheckJob {
                        tab: id,
                        run: r.run,
                        paths: found,
                    });
                }
            }
        }
    }

    /// What an operation did, in the results: a result deleted or moved leaves the list, one
    /// renamed is under its new name; the search does not run again.
    pub(super) fn results_follow(&mut self, work: &Work, outcome: &Outcome, fx: &mut Effects) {
        let mut gone: Vec<PathBuf> = Vec::new();
        let mut renamed = Renamed::default();
        // (for a flat view, a file moved to another of its folders is still in it)
        let mut moved = Renamed::default();
        let mut moved_gone: HashSet<String> = HashSet::new();
        for d in &outcome.done {
            match d {
                Done::Moved { from, to } => {
                    gone.push(from.clone());
                    moved.add(&[(from.clone(), to.clone())]);
                }
                Done::Binned { from, .. } => {
                    gone.push(from.clone());
                    // (one that came there meanwhile, replaced in its turn)
                    moved_gone.insert(moved.forget(from));
                }
                Done::Renamed { from, to } => renamed.add(&[(from.clone(), to.clone())]),
                Done::RenamedAll { dir, names } => {
                    let at = |name| path::join(dir, name);
                    let all: Vec<_> = names.iter().map(|(a, b)| (at(a), at(b))).collect();
                    renamed.add(&all);
                }
                _ => {}
            }
        }
        // WHY: a deletion says nothing of what it took away, its failures name items by their
        // name alone, and results of the same name are common (README.md in many folders):
        // whole, all its sources are gone; otherwise the disk tells which, path by path
        let mut unsure: Vec<PathBuf> = Vec::new();
        if let Work::Delete { sources, .. } = work {
            let paths = sources.iter().map(|s| s.path.clone());
            if outcome.fatal.is_none() && !outcome.cancelled && outcome.failed.is_empty() {
                gone.extend(paths);
            } else {
                unsure.extend(paths);
            }
        }
        if !unsure.is_empty() {
            self.results_check(&unsure, fx);
        }
        if gone.is_empty() && renamed.to.is_empty() {
            return;
        }
        // (a flat view may have 100 000 rows, and as many of them moved)
        let gone: HashSet<String> = gone.iter().map(|g| path::key(g)).collect();
        for p in 0..self.panes.len() {
            for t in 0..self.panes[p].tabs.len() {
                let tab = self.tab_mut(p, t);
                let Some(r) = tab.results.as_mut() else {
                    continue;
                };
                let before = r.hits.len();
                let mut changed = false;
                let stays = |hit: &Path| {
                    let to = moved.of(hit).map(|(_, to)| to);
                    let root = tab.flat.as_deref().map(|f| f.root.as_path());
                    to.zip(root)
                        .is_some_and(|(to, root)| path::below(root, to).is_some())
                        && !with_parents(hit).any(|p| moved_gone.contains(&path::key(&p)))
                };
                r.hits.retain(|e| {
                    let hit = Path::new(&*e.name);
                    stays(hit)
                        || gone.is_empty()
                        || !with_parents(hit).any(|p| gone.contains(&path::key(&p)))
                });
                changed |= r.hits.len() != before;
                for e in &mut r.hits {
                    let hit = PathBuf::from(&*e.name);
                    if let Some((from, to)) =
                        (renamed.of(&hit)).or_else(|| moved.of(&hit).filter(|_| tab.flat.is_some()))
                        && let Some(rest) = path::below(&from, &hit)
                    {
                        let new = match rest.as_str() {
                            "" => to.clone(),
                            rest => path::join(to, &rest.replace('/', "\\")),
                        };
                        let whole = new.to_string_lossy();
                        let fresh =
                            Entry::new(shown_name(&whole), e.kind, e.size, e.modified_ms, e.attrs);
                        let fresh = result_entry(&whole, &fresh);
                        // (an archive renamed, or a folder it is in: its results follow it)
                        if let Some((archive, inner)) = r.members.remove(&e.name) {
                            let archive = match path::below(&from, &archive).as_deref() {
                                Some("") => to.clone(),
                                Some(rest) => path::join(to, &rest.replace('/', "\\")),
                                None => archive,
                            };
                            r.members.insert(fresh.name.clone(), (archive, inner));
                        }
                        *e = fresh;
                        changed = true;
                    }
                }
                if !changed {
                    continue;
                }
                let store = r.store();
                fx.results.push(store);
                if tab.shows_results() {
                    if let Target::Entry(name) = &tab.cursor.target {
                        let at = PathBuf::from(&**name);
                        if let Some(to) = renamed.to.get(&path::key(&at)) {
                            tab.cursor.target = Target::Entry(to.to_string_lossy().into());
                        }
                    }
                    self.relist(p, t, true, fx);
                }
            }
        }
    }

    // ---- the snapshot --------------------------------------------------------------------

    /// What a results tab shows besides its list; `None` for a folder.
    pub(crate) fn results_view(&self, tab: &Tab) -> Option<ResultsTab> {
        let r = tab.results.as_ref().filter(|_| tab.shows_results())?;
        Some(ResultsTab {
            line: r.place.line.clone(),
            status: r.status(),
            running: r.running(),
            excluded_line: (r.place.rule.places == Places::Indexed)
                .then(|| text::NOT_SEARCHED.to_string()),
        })
    }

    /// Alt F7's window, while it is open.
    /// The window as the view shows it: its lists are read from the state now (the drives
    /// may come ready while it is open).
    pub(crate) fn advanced_view(&self) -> Option<AdvancedWindow> {
        self.advanced.as_ref().map(|w| AdvancedWindow {
            places: self.place_choices(),
            names: self.advanced_names.clone(),
            home: {
                let (p, t) = self.active();
                self.tab(p, t).kept_path().to_path_buf()
            },
            ..w.view.clone()
        })
    }

    /// « Dans »'s list, in its order: « Tous les lecteurs indexés »; the drives of the drives
    /// bar that are ready, in its order; the other pane's folder (that of the disk F5 proposes:
    /// before the search for results, beside the archive in one), with two panes shown; the
    /// folders selected in the active pane (those marked, else the one under the cursor; the
    /// files left out), when there are some and the pane is on a folder of the disk.
    pub(crate) fn place_choices(&self) -> Vec<PlaceChoice> {
        let mut choices = vec![PlaceChoice {
            kind: PlaceKind::Indexed,
            text: text::PLACE_INDEXED.to_string(),
            note: None,
        }];
        choices.extend(
            self.drives
                .iter()
                .filter(|d| !d.no_media && d.letter.is_ascii_alphabetic())
                .map(|d| PlaceChoice {
                    kind: PlaceKind::Drive,
                    text: d.root.to_string_lossy().into_owned(),
                    note: Some(d.label_fr().to_string()),
                }),
        );
        let (p, t) = self.active();
        if self.shown() == 2 {
            let other = 1 - p;
            let folder = self.disk_folder(other, self.panes[other].active);
            choices.push(PlaceChoice {
                kind: PlaceKind::OtherPane,
                text: folder.to_string_lossy().into_owned(),
                note: Some(text::PLACE_OTHER_PANE.to_string()),
            });
        }
        let tab = self.tab(p, t);
        if results_id(tab.path()).is_none() && tab.place.archive().is_none() {
            let folders: Vec<String> = self
                .selection(p, t)
                .into_iter()
                .filter(|s| s.is_dir)
                .map(|s| s.path.to_string_lossy().into_owned())
                .collect();
            if !folders.is_empty() {
                choices.push(PlaceChoice {
                    kind: PlaceKind::Selection,
                    text: folders.join(text::PLACE_SEPARATOR),
                    note: Some(text::PLACE_SELECTION.to_string()),
                });
            }
        }
        choices
    }

    /// The name of a search that starts joins « Rechercher »'s list, first, in the case it was
    /// typed in; the same name in another case goes. An empty name does not.
    fn keep_name(&mut self, typed: &str) {
        let name = typed.trim();
        if name.is_empty() {
            return;
        }
        let folded = name.to_lowercase();
        self.advanced_names.retain(|n| n.to_lowercase() != folded);
        self.advanced_names.insert(0, name.to_string());
        self.advanced_names
            .truncate(crate::settings::ADVANCED_NAMES);
    }
}
