//! « Comparer les dossiers » in the state (lot 8): the window, the comparison the engine runs
//! for it ([`CompareJob`], [`Core::on_compare_found`], [`Core::on_compare_done`]), the ways the
//! person chooses by clicking a line's sign, the filters and the bilan. The pure rules are
//! [`crate::compare`]'s. The lines are taken by slices ([`Core::compare_lines`]): a snapshot,
//! sent at each change, carries only the window's head.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{Core, Effects};
use crate::compare::{self, Facts, Filters, Line, Side, Sign};
use crate::format::{datetime_fr, size_fr};
use crate::listing::ListError;
use crate::messages;
use crate::settings::CompareOptions;

/// Compares two folders for the window: its lines come back by batches through
/// [`Core::on_compare_found`], its end through [`Core::on_compare_done`], with `token`. A newer
/// job takes its place.
#[derive(Debug, Clone)]
pub struct CompareJob {
    /// Given back with the lines and the end.
    pub token: u64,
    /// The left folder.
    pub left: PathBuf,
    /// The right folder.
    pub right: PathBuf,
    /// How to compare.
    pub options: compare::Options,
}

/// How the comparison of a [`CompareJob`] ended, as the engine reads it from
/// [`compare::Outcome`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompareEnd {
    /// It was stopped: what was found is true, but not everything was seen.
    pub cancelled: bool,
    /// A root could not be listed: its side and why. Nothing was compared.
    pub unreadable_root: Option<(Side, ListError)>,
    /// How many places could not be read (each has its line, but for a root).
    pub unreadable_count: usize,
    /// Pairs of same-named folders not entered, one or both being links.
    pub links_not_entered: usize,
    /// Pairs of folders not entered for their depth.
    pub too_deep: usize,
}

/// The window's options: those kept between openings ([`CompareOptions`]) and « Asymétrique ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareChoices {
    /// « Sous-dossiers ».
    pub subfolders: bool,
    /// « Par contenu (plus lent) ».
    pub contents: bool,
    /// « Ignorer la date ».
    pub ignore_date: bool,
    /// « Asymétrique : à droite, supprimer ce qui manque à gauche »: unchecked at every
    /// opening (decision 19).
    pub asymmetric: bool,
}

impl CompareChoices {
    fn kept(o: CompareOptions) -> Self {
        Self {
            subfolders: o.subfolders,
            contents: o.contents,
            ignore_date: o.ignore_date,
            asymmetric: false,
        }
    }

    fn to_keep(self) -> CompareOptions {
        CompareOptions {
            subfolders: self.subfolders,
            contents: self.contents,
            ignore_date: self.ignore_date,
        }
    }

    /// Whether `self` and `other` give the same lines: all but « Asymétrique » are the same.
    fn walks_like(self, other: Self) -> bool {
        self.to_keep() == other.to_keep()
    }

    fn walk(self) -> compare::Options {
        compare::Options {
            subfolders: self.subfolders,
            contents: self.contents,
            ignore_date: self.ignore_date,
            ..compare::Options::default()
        }
    }
}

/// The window, while it is open.
#[derive(Debug)]
pub(crate) struct CompareWin {
    /// Its number: an answer for another window is not for it.
    pub id: u64,
    /// Grows at each change: lines of an older one are not shown.
    pub version: u64,
    /// The left folder.
    pub left: PathBuf,
    /// The right folder.
    pub right: PathBuf,
    /// The options.
    pub choices: CompareChoices,
    /// The lines found, in the walk's order.
    pub lines: Vec<Line>,
    /// The way chosen by hand for each line of `lines`; `None`: its starting sign. Forgotten
    /// when compared again.
    pub ways: Vec<Option<Sign>>,
    /// Which lines show.
    pub filters: Filters,
    /// The indices in `lines` of the lines the filters show, in order.
    pub shown: Vec<usize>,
    /// The token of the comparison under way; `None` once it ended or was stopped.
    pub running: Option<u64>,
    /// How many items the comparison under way has read.
    pub seen: u64,
    /// How the last comparison ended; `None` while one runs.
    pub end: Option<CompareEnd>,
}

impl CompareWin {
    fn base(&self, i: usize) -> Sign {
        compare::sign(&self.lines[i], self.choices.asymmetric)
    }

    fn way(&self, i: usize) -> Sign {
        self.ways[i].unwrap_or_else(|| self.base(i))
    }

    fn passes(&self, i: usize) -> bool {
        let line = &self.lines[i];
        self.filters.shows(self.base(i), line.one_sided())
    }

    fn refilter(&mut self) {
        self.shown = (0..self.lines.len()).filter(|&i| self.passes(i)).collect();
    }

    fn tally(&self) -> compare::Tally {
        compare::tally(
            (0..self.lines.len()).map(|i| (&self.lines[i], self.way(i))),
            self.choices.asymmetric,
        )
    }
}

/// How many lines start with each sign (the filters' counts).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareCounts {
    /// `→`.
    pub right: usize,
    /// `←`.
    pub left: usize,
    /// `≠`.
    pub differs: usize,
    /// `=`.
    pub equal: usize,
    /// `×`.
    pub bin: usize,
}

/// How the last comparison ended, as the window says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareEndView {
    /// It was stopped (« Arrêter »): not everything was seen.
    pub stopped: bool,
    /// Places that could not be read.
    pub unreadable: usize,
    /// Pairs of folders not entered, being links.
    pub links_not_entered: usize,
    /// Pairs of folders not entered for their depth.
    pub too_deep: usize,
}

/// « Comparer les dossiers », as the snapshot carries it (without its lines).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareView {
    /// The window's number, which the answers give back.
    pub id: u64,
    /// The lines of this state: those [`Core::compare_lines`] gives of another are old.
    pub version: u64,
    /// The left folder.
    pub left: String,
    /// The right folder.
    pub right: String,
    /// The options.
    pub options: CompareChoices,
    /// The filters.
    pub filters: Filters,
    /// How many lines start with each sign, « Asymétrique » counted.
    pub counts: CompareCounts,
    /// How many lines the filters show.
    pub shown: usize,
    /// The bilan under the list ([`compare::Tally::text`]), over every line with its way.
    pub note: String,
    /// « Comparaison… 1 240 fichiers lus » while the comparison runs.
    pub busy: Option<String>,
    /// « Synchroniser… » can be pressed: something is copied or sent to the recycle bin.
    pub can_sync: bool,
    /// A root that could not be listed, in the alert line's words.
    pub alert: Option<String>,
    /// How the last comparison ended; `None` while one runs.
    pub end: Option<CompareEndView>,
}

/// One side of a line, as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareSideView {
    /// The name on that side.
    pub name: String,
    /// A folder.
    pub dir: bool,
    /// `58,2 Ko`; empty for a folder (not measured).
    pub size: String,
    /// `24/12/2026 16:40`; empty when unknown.
    pub date: String,
}

/// One line of the list, as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareLineView {
    /// Its place among all the lines, filtered or not: what [`Core::compare_way`] takes.
    pub index: usize,
    /// The folder it is in, under the roots (`Photos`, "" for the roots).
    pub folder: String,
    /// The left item.
    pub left: Option<CompareSideView>,
    /// The right item.
    pub right: Option<CompareSideView>,
    /// Its starting sign, « Asymétrique » counted.
    pub base: Sign,
    /// Its way: the one chosen, else `base`.
    pub way: Sign,
    /// A ← held by « Asymétrique »: dimmed, not counted.
    pub held: bool,
    /// Why, in words ([`compare::Why::text`]).
    pub why: Option<String>,
    /// A click on its sign changes nothing.
    pub fixed: bool,
}

/// A slice of the lines the filters show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareLines {
    /// The state they are of.
    pub version: u64,
    /// The first one's place among the lines shown.
    pub start: usize,
    /// How many lines are shown.
    pub total: usize,
    /// The lines.
    pub lines: Vec<CompareLineView>,
}

impl Core {
    /// Maj F2, Ctrl Maj S: the window, on the folders of the two panes (the second one even
    /// hidden, as F5's destination), and their comparison at once. Refused when either pane is
    /// in an archive, in search results or on a server's shares (alert line).
    pub(super) fn compare_open(&mut self) -> Effects {
        let mut fx = Effects::default();
        if self.dialog_view().is_some() || self.compare.is_some() {
            return fx;
        }
        let (p, t) = self.active();
        let left = (0, self.panes[0].active);
        let right = if self.panes.len() > 1 {
            (1, self.panes[1].active)
        } else {
            left
        };
        let folder = |core: &Core, (p, t): (usize, usize)| {
            let tab = core.tab(p, t);
            let refused = tab.inside() || tab.shows_results() || core.on_server(p, t);
            (!refused).then(|| tab.path().to_path_buf())
        };
        let (Some(left), Some(right)) = (folder(self, left), folder(self, right)) else {
            self.say(p, t, compare::NOT_TWO_FOLDERS);
            return fx;
        };
        self.compare = Some(CompareWin {
            id: self.next_window(),
            version: 0,
            left,
            right,
            choices: CompareChoices::kept(self.compare_kept),
            lines: Vec::new(),
            ways: Vec::new(),
            filters: Filters::default(),
            shown: Vec::new(),
            running: None,
            seen: 0,
            end: None,
        });
        self.compare_start(&mut fx);
        fx
    }

    /// Starts the window's comparison again from nothing: a new token, the old one stopped,
    /// the lines and the ways chosen forgotten.
    fn compare_start(&mut self, fx: &mut Effects) {
        let token = self.next_window();
        let Some(win) = self.compare.as_mut() else {
            return;
        };
        fx.compare_stop |= win.running.is_some();
        win.running = Some(token);
        win.lines.clear();
        win.ways.clear();
        win.shown.clear();
        win.seen = 0;
        win.end = None;
        win.version += 1;
        fx.compare = Some(CompareJob {
            token,
            left: win.left.clone(),
            right: win.right.clone(),
            options: win.choices.walk(),
        });
    }

    fn compare_win(&mut self, id: u64) -> Option<&mut CompareWin> {
        self.compare.as_mut().filter(|w| w.id == id)
    }

    /// The options changed. « Sous-dossiers », « Par contenu » and « Ignorer la date » compare
    /// again (and are kept for the next opening); « Asymétrique » only changes the signs.
    pub fn compare_set(&mut self, id: u64, choices: CompareChoices) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = self.compare_win(id) else {
            return fx;
        };
        if win.choices == choices {
            return fx;
        }
        let again = !win.choices.walks_like(choices);
        win.choices = choices;
        win.refilter();
        win.version += 1;
        self.compare_kept = choices.to_keep();
        if again {
            self.compare_start(&mut fx);
        }
        fx
    }

    /// « Comparer »: compares again, the ways chosen by hand forgotten.
    pub fn compare_run(&mut self, id: u64) -> Effects {
        let mut fx = Effects::default();
        if self.compare_win(id).is_some() {
            self.compare_start(&mut fx);
        }
        fx
    }

    /// « Arrêter »: the comparison stops; what it found stays.
    pub fn compare_stop(&mut self, id: u64) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = self.compare_win(id) else {
            return fx;
        };
        if win.running.take().is_some() {
            fx.compare_stop = true;
            win.end = Some(CompareEnd {
                cancelled: true,
                ..CompareEnd::default()
            });
            win.version += 1;
        }
        fx
    }

    /// A click on the sign of line `index` (among all the lines): its way turns
    /// ([`compare::next_way`]).
    pub fn compare_way(&mut self, id: u64, index: usize) -> Effects {
        if let Some(win) = self.compare_win(id).filter(|w| index < w.lines.len()) {
            let base = win.base(index);
            let next = compare::next_way(&win.lines[index], base, win.way(index));
            win.ways[index] = (next != base).then_some(next);
            win.version += 1;
        }
        Effects::default()
    }

    /// The filters changed: they show or hide lines, they change nothing that will be done.
    pub fn compare_filter(&mut self, id: u64, filters: Filters) -> Effects {
        if let Some(win) = self.compare_win(id).filter(|w| w.filters != filters) {
            win.filters = filters;
            win.refilter();
            win.version += 1;
        }
        Effects::default()
    }

    /// « Fermer », Escape: the window closes, its comparison stops.
    pub fn compare_close(&mut self, id: u64) -> Effects {
        let mut fx = Effects::default();
        if self.compare.as_ref().is_some_and(|w| w.id == id) {
            let win = self.compare.take().expect("the window is open");
            fx.compare_stop = win.running.is_some();
        }
        fx
    }

    /// More lines of the comparison of `token`; `seen`: how many items it has read so far.
    /// Dropped when late (another comparison, stopped, the window closed).
    pub fn on_compare_found(&mut self, token: u64, lines: Vec<Line>, seen: u64) -> Effects {
        let Some(win) = self.compare.as_mut().filter(|w| w.running == Some(token)) else {
            return Effects::default();
        };
        let from = win.lines.len();
        win.lines.extend(lines);
        win.ways.resize(win.lines.len(), None);
        for i in from..win.lines.len() {
            if win.passes(i) {
                win.shown.push(i);
            }
        }
        win.seen = seen;
        win.version += 1;
        Effects::default()
    }

    /// The comparison of `token` ended.
    pub fn on_compare_done(&mut self, token: u64, end: CompareEnd) {
        let Some(win) = self.compare.as_mut().filter(|w| w.running == Some(token)) else {
            return;
        };
        win.running = None;
        win.end = Some(end);
        win.version += 1;
    }

    /// `count` lines of those the filters show, from `start`; `None`: the window is closed, or
    /// another one.
    pub fn compare_lines(&self, id: u64, start: usize, count: usize) -> Option<CompareLines> {
        let win = self.compare.as_ref().filter(|w| w.id == id)?;
        let tz = &*self.env.tz;
        let side = |f: &Option<Facts>| {
            f.as_ref().map(|f| CompareSideView {
                name: f.name.clone(),
                dir: f.dir,
                size: if f.dir {
                    String::new()
                } else {
                    size_fr(f.size)
                },
                date: datetime_fr(f.modified_ms, tz),
            })
        };
        let lines = (win.shown.iter().skip(start).take(count))
            .map(|&i| {
                let line = &win.lines[i];
                let way = win.way(i);
                CompareLineView {
                    index: i,
                    folder: line.folder.clone(),
                    left: side(&line.left),
                    right: side(&line.right),
                    base: win.base(i),
                    way,
                    held: compare::held(way, win.choices.asymmetric),
                    why: line.why.and_then(compare::Why::text).map(str::to_string),
                    fixed: line.fixed() || win.base(i) == Sign::Equal,
                }
            })
            .collect();
        Some(CompareLines {
            version: win.version,
            start,
            total: win.shown.len(),
            lines,
        })
    }

    pub(crate) fn compare_view(&self) -> Option<CompareView> {
        let win = self.compare.as_ref()?;
        let mut counts = CompareCounts::default();
        for i in 0..win.lines.len() {
            match win.base(i) {
                Sign::Right => counts.right += 1,
                Sign::Left => counts.left += 1,
                Sign::Differs => counts.differs += 1,
                Sign::Equal => counts.equal += 1,
                Sign::Bin => counts.bin += 1,
                Sign::Nothing => {}
            }
        }
        let tally = win.tally();
        let alert = win.end.and_then(|e| e.unreadable_root).and_then(|(s, e)| {
            let root = match s {
                Side::Left => &win.left,
                Side::Right => &win.right,
            };
            messages::list_failed(e, root, &*self.env.os_message).map(|a| a.text())
        });
        Some(CompareView {
            id: win.id,
            version: win.version,
            left: win.left.to_string_lossy().into_owned(),
            right: win.right.to_string_lossy().into_owned(),
            options: win.choices,
            filters: win.filters,
            counts,
            shown: win.shown.len(),
            note: tally.text(),
            busy: win.running.map(|_| compare::busy_text(win.seen)),
            can_sync: tally.to_right + tally.to_left + tally.bins > 0,
            alert,
            end: win.end.map(|e| CompareEndView {
                stopped: e.cancelled,
                unreadable: e.unreadable_count,
                links_not_entered: e.links_not_entered,
                too_deep: e.too_deep,
            }),
        })
    }
}
