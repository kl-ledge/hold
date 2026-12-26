//! « Comparer deux fichiers » (lot 8, PR 34): the screen's state. The engine reads the two files
//! off the window's thread ([`CompareFilesJob`], [`Core::on_compare_files_read`]); the snapshot
//! carries the summary ([`CompareFilesView`]) and the rows go by slices
//! ([`Core::compare_files_lines`]), as « Comparer les dossiers »'s (decision 237).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Core, Effects};
use crate::compare::Sign;
use crate::compare_files::{self as cf, Diff, Encoding, LineEnds, NoLines, Row, Text};
use crate::format::{datetime_fr, size_fr};
use crate::messages::count_fr;

/// The panes give neither two marked files nor a file under each cursor.
pub const NOT_TWO_FILES: &str = "Comparer deux fichiers : marquez-en deux, ou placez le curseur sur un fichier dans chaque volet.";
/// A folder, an entry of an archive or a file of a remote source.
pub const ONLY_DISK_FILES: &str = "Comparer deux fichiers marche entre deux fichiers du disque.";
/// The verdict of two files the same.
pub const SAME_BYTES: &str = "Les deux fichiers ont le même contenu, octet pour octet.";
/// Why only the verdict: one is not text.
pub const NOT_TEXT: &str = "Ce fichier n'est pas du texte : pas de vue ligne à ligne.";
/// Why only the verdict: one is over 16 MB.
pub const TOO_BIG: &str = "Trop gros pour la vue ligne à ligne (plus de 16 Mo) : le verdict seul.";

/// The engine's work: read both files (each whole when neither is over [`cf::MAX_TEXT`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareFilesJob {
    /// The answer gives it back ([`Core::on_compare_files_read`]).
    pub token: u64,
    /// The left file.
    pub left: PathBuf,
    /// The right file.
    pub right: PathBuf,
}

/// What the engine found of one file, beside its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFacts {
    /// Its size in bytes.
    pub size: u64,
    /// Unix time in milliseconds.
    pub modified_ms: i64,
    /// Windows' « lecture seule » attribute (decision 241).
    pub read_only: bool,
}

/// What the engine read of the two files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesRead {
    /// Both, whole: neither is over [`cf::MAX_TEXT`].
    Both {
        /// The left file and its bytes.
        left: (FileFacts, Vec<u8>),
        /// The right file and its bytes.
        right: (FileFacts, Vec<u8>),
    },
    /// One is over [`cf::MAX_TEXT`]: the first byte that differs, read as they go.
    TooBig {
        /// The left file.
        left: FileFacts,
        /// The right file.
        right: FileFacts,
        /// Where they first differ; `None`: the same.
        first_difference: Option<u64>,
    },
    /// One could not be read: Windows' reason, as « Les erreurs de Windows » words it.
    Failed {
        /// « le fichier est utilisé par un autre programme ».
        reason: String,
    },
}

/// One side of the screen's header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareFileSide {
    /// Its full path, in `hold-mono`.
    pub path: String,
    /// Its name.
    pub name: String,
    /// `24,0 Ko`; empty until read.
    pub size: String,
    /// `26/12/2026 11:31`; empty until read.
    pub date: String,
    /// `UTF-8 · LF`, `UTF-8 avec BOM · CRLF`: for a text only.
    pub written: Option<String>,
    /// Windows' « lecture seule »: it compares, it does not change (decision 241).
    pub read_only: bool,
    /// « ● modifié »: changed in the screen, not saved.
    pub modified: bool,
}

/// Where the screen is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompareFilesState {
    /// The engine reads the files.
    Reading,
    /// The two texts side by side ([`Core::compare_files_lines`]).
    Lines,
    /// The verdict alone: the same bytes, not text, too big, or not read.
    Verdict,
}

/// The verdict alone (decisions 230, 232).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareFilesVerdict {
    /// « Identiques » or « Différents »; `None` when a file could not be read.
    pub title: Option<String>,
    /// The sentence under it: [`SAME_BYTES`], [`NOT_TEXT`], [`TOO_BIG`] or « Lecture
    /// impossible : … ».
    pub text: String,
    /// What it is; `None` for the same bytes or a file not read.
    pub why: Option<NoLines>,
    /// « Premier octet qui diffère : à la position 1 042 », when they differ.
    pub first_difference: Option<String>,
}

/// « Comparer deux fichiers », as the snapshot carries it (without its rows).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareFilesView {
    /// The screen's number, which the answers give back.
    pub id: u64,
    /// The rows of this state: those of another are old (ask again).
    pub version: u64,
    /// « Comparer les fichiers : logo.svg » (both names when they differ).
    pub title: String,
    /// The left file.
    pub left: CompareFileSide,
    /// The right file.
    pub right: CompareFileSide,
    /// Reading, the lines, or the verdict alone.
    pub state: CompareFilesState,
    /// « 6 différences », « 4 différences, 2 d'espaces ignorées »: with the lines only.
    pub counter: Option<String>,
    /// How many differences.
    pub count: usize,
    /// The difference the cursor is on (from 0); `None` when there is none.
    pub current: Option<usize>,
    /// « Différence 3 sur 6 ».
    pub position: Option<String>,
    /// The row of each difference, in the rows of [`Core::compare_files_lines`].
    pub starts: Vec<usize>,
    /// « Ignorer les espaces et fins de ligne », kept from one opening to the next.
    pub ignore_spaces: bool,
    /// The verdict, when it is all the screen shows.
    pub verdict: Option<CompareFilesVerdict>,
    /// Opened from « Comparer les dossiers »: « Copier vers… » are there (decision 229).
    pub from_compare: bool,
}

/// A slice of the rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareFilesLines {
    /// The state they are of.
    pub version: u64,
    /// The first one's place.
    pub start: usize,
    /// How many rows.
    pub total: usize,
    /// The rows.
    pub rows: Vec<Row>,
}

/// A side of the screen, in the commands that change one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileSide {
    /// The left file.
    Left,
    /// The right file.
    Right,
}

/// One side, read.
#[derive(Debug, Clone)]
pub(crate) struct Side {
    path: PathBuf,
    facts: Option<FileFacts>,
    /// The text as it is in the screen.
    text: Option<Text>,
    /// The text as it was read: the side is « modifié » when they differ.
    read: Option<Text>,
}

impl Side {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            facts: None,
            text: None,
            read: None,
        }
    }

    fn modified(&self) -> bool {
        self.text != self.read
    }

    /// Its text, when it may change: read as text, and not « lecture seule » (decision 241).
    fn changeable(&mut self) -> Option<&mut Text> {
        match self.facts.as_ref().is_some_and(|f| f.read_only) {
            true => None,
            false => self.text.as_mut(),
        }
    }
}

/// What the screen shows once read.
#[derive(Debug, Clone)]
enum Shown {
    Reading(u64),
    Lines(Diff),
    Verdict(CompareFilesVerdict),
}

#[derive(Debug, Clone)]
pub(crate) struct CompareFilesWin {
    id: u64,
    version: u64,
    left: Side,
    right: Side,
    /// Opened from line `.1` of « Comparer les dossiers » `.0`: « Copier vers… » sets its way.
    from_compare: Option<(u64, usize)>,
    shown: Shown,
    current: Option<usize>,
    /// Each change's side and its text before, for Ctrl Z; then what Ctrl Z took back, for
    /// Ctrl Y.
    undo: Vec<(FileSide, Text)>,
    redo: Vec<(FileSide, Text)>,
}

impl CompareFilesWin {
    fn side(&mut self, side: FileSide) -> &mut Side {
        match side {
            FileSide::Left => &mut self.left,
            FileSide::Right => &mut self.right,
        }
    }
}

fn name(path: &Path) -> String {
    crate::path::file_name(path)
        .map(str::to_string)
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// `UTF-8 avec BOM · CRLF`.
fn written(text: &Text) -> String {
    let encoding = match text.encoding {
        Encoding::Utf8 => "UTF-8",
        Encoding::Utf8Bom => "UTF-8 avec BOM",
        Encoding::Utf16Le => "UTF-16 LE",
        Encoding::Utf16Be => "UTF-16 BE",
    };
    match text.line_ends {
        LineEnds::Crlf => format!("{encoding} · CRLF"),
        LineEnds::Lf => format!("{encoding} · LF"),
        LineEnds::Mixed => format!("{encoding} · CRLF et LF"),
        LineEnds::None => encoding.to_string(),
    }
}

/// « 6 différences », « 1 différence », « 4 différences, 2 d'espaces ignorées ».
fn counter(count: usize, ignored: usize, ignoring: bool) -> String {
    let n = count_fr(count as u64);
    let found = if count > 1 {
        format!("{n} différences")
    } else {
        format!("{n} différence")
    };
    if !ignoring || ignored == 0 {
        return found;
    }
    let i = count_fr(ignored as u64);
    match ignored {
        1 => format!("{found}, {i} d'espaces ignorée"),
        _ => format!("{found}, {i} d'espaces ignorées"),
    }
}

impl Core {
    /// « Comparer deux fichiers par contenu » from the panes (decision 235): the two files
    /// marked in the active pane, else the file under each pane's cursor.
    pub fn compare_files_from_panes(&mut self) -> Effects {
        let mut fx = Effects::default();
        if self.dialog_view().is_some() || self.compare_files.is_some() {
            return fx;
        }
        let (p, t) = self.active();
        let marked = self.selection(p, t);
        let pick = |core: &Core, p: usize, t: usize, sources: Vec<crate::ops::request::Source>| {
            let refused =
                core.in_archive(p, t) || core.on_server(p, t) || sources.iter().any(|s| s.is_dir);
            (sources, refused)
        };
        let (files, refused) = if marked.len() == 2 {
            pick(self, p, t, marked)
        } else if self.panes.len() > 1 {
            let (a, b) = ((0, self.panes[0].active), (1, self.panes[1].active));
            let (sa, ra) = pick(self, a.0, a.1, self.cursor_source(a.0, a.1));
            let (sb, rb) = pick(self, b.0, b.1, self.cursor_source(b.0, b.1));
            ([sa, sb].concat(), ra || rb)
        } else {
            (Vec::new(), false)
        };
        if files.len() != 2 {
            self.say(p, t, NOT_TWO_FILES);
            return fx;
        }
        if refused {
            self.say(p, t, ONLY_DISK_FILES);
            return fx;
        }
        self.compare_files_open(files[0].path.clone(), files[1].path.clone(), None, &mut fx);
        fx
    }

    /// Double click on the name, Entrée, « Comparer les fichiers » on line `index` of
    /// « Comparer les dossiers » `id` (decision 234): a file on both sides. The screen covers
    /// the list, which stays as it is.
    pub fn compare_files_from_compare(&mut self, id: u64, index: usize) -> Effects {
        let mut fx = Effects::default();
        if self.compare_files.is_some() {
            return fx;
        }
        let Some(win) = self.compare.as_ref().filter(|w| w.id == id) else {
            return fx;
        };
        let Some(line) = win.lines.get(index) else {
            return fx;
        };
        let file = |root: &Path, f: &Option<crate::compare::Facts>| {
            (f.as_ref().filter(|f| !f.dir))
                .map(|f| crate::path::join(&super::compare::under(root, &line.folder), &f.name))
        };
        let (Some(left), Some(right)) =
            (file(&win.left, &line.left), file(&win.right, &line.right))
        else {
            return fx;
        };
        self.compare_files_open(left, right, Some((id, index)), &mut fx);
        fx
    }

    /// The entry under the cursor of tab `t` of pane `p`, marks aside; never `..`.
    fn cursor_source(&self, p: usize, t: usize) -> Vec<crate::ops::request::Source> {
        let tab = self.tab(p, t);
        let dir = tab.path();
        tab.list
            .entry_at(tab.cursor.row, tab.up())
            .map(|e| vec![crate::ops::request::Source::new(dir, &e.name, e.is_dir())])
            .unwrap_or_default()
    }

    /// Opens the screen on `left` and `right` and asks the engine to read them.
    pub(crate) fn compare_files_open(
        &mut self,
        left: PathBuf,
        right: PathBuf,
        from_compare: Option<(u64, usize)>,
        fx: &mut Effects,
    ) {
        let token = self.next_window();
        self.compare_files = Some(CompareFilesWin {
            id: self.next_window(),
            version: 0,
            left: Side::new(left.clone()),
            right: Side::new(right.clone()),
            from_compare,
            shown: Shown::Reading(token),
            current: None,
            undo: Vec::new(),
            redo: Vec::new(),
        });
        fx.compare_files = Some(CompareFilesJob { token, left, right });
    }

    /// What the engine read for `token`; dropped when late (the screen closed or another).
    pub fn on_compare_files_read(&mut self, token: u64, read: FilesRead) {
        let ignoring = self.compare_files_spaces;
        let Some(win) = self.compare_files.as_mut() else {
            return;
        };
        if !matches!(win.shown, Shown::Reading(t) if t == token) {
            return;
        }
        let differ = |first: Option<u64>| {
            first.map(|at| format!("Premier octet qui diffère : à la position {}", count_fr(at)))
        };
        let title = |same: bool| Some(if same { "Identiques" } else { "Différents" }.to_string());
        win.shown = match read {
            FilesRead::Failed { reason } => Shown::Verdict(CompareFilesVerdict {
                title: None,
                text: format!("Lecture impossible : {reason}"),
                why: None,
                first_difference: None,
            }),
            FilesRead::TooBig {
                left,
                right,
                first_difference,
            } => {
                win.left.facts = Some(left);
                win.right.facts = Some(right);
                Shown::Verdict(CompareFilesVerdict {
                    title: title(first_difference.is_none()),
                    text: TOO_BIG.into(),
                    why: Some(NoLines::TooBig),
                    first_difference: differ(first_difference),
                })
            }
            FilesRead::Both { left, right } => {
                let first = cf::first_difference(&left.1, &right.1);
                let texts = (cf::decode(&left.1), cf::decode(&right.1));
                win.left.facts = Some(left.0);
                win.right.facts = Some(right.0);
                match texts {
                    _ if first.is_none() => Shown::Verdict(CompareFilesVerdict {
                        title: title(true),
                        text: SAME_BYTES.into(),
                        why: None,
                        first_difference: None,
                    }),
                    (Some(l), Some(r)) => {
                        let diff = cf::diff(&l, &r, ignoring);
                        win.left.read = Some(l.clone());
                        win.right.read = Some(r.clone());
                        win.left.text = Some(l);
                        win.right.text = Some(r);
                        win.current = (diff.count > 0).then_some(0);
                        Shown::Lines(diff)
                    }
                    _ => Shown::Verdict(CompareFilesVerdict {
                        title: title(false),
                        text: NOT_TEXT.into(),
                        why: Some(NoLines::NotText),
                        first_difference: differ(first),
                    }),
                }
            }
        };
        win.version += 1;
    }

    /// Alt ↓, « ↓ Suivante »: the next difference; stops at the last (no loop).
    pub fn compare_files_next(&mut self, id: u64) -> Effects {
        self.compare_files_step(id, 1);
        Effects::default()
    }

    /// Alt ↑, « ↑ Précédente »: stops at the first.
    pub fn compare_files_prev(&mut self, id: u64) -> Effects {
        self.compare_files_step(id, -1);
        Effects::default()
    }

    fn compare_files_step(&mut self, id: u64, by: isize) {
        let Some(win) = self.compare_files.as_mut().filter(|w| w.id == id) else {
            return;
        };
        let (Shown::Lines(diff), Some(at)) = (&win.shown, win.current) else {
            return;
        };
        let to = at
            .saturating_add_signed(by)
            .min(diff.count.saturating_sub(1));
        if to != at {
            win.current = Some(to);
            win.version += 1;
        }
    }

    /// « Ignorer les espaces et fins de ligne » (decision 233): counts again, kept for the
    /// next opening.
    pub fn compare_files_ignore_spaces(&mut self, id: u64, on: bool) -> Effects {
        if self.compare_files.as_ref().is_none_or(|w| w.id != id) {
            return Effects::default();
        }
        self.compare_files_spaces = on;
        self.compare_files_recount();
        Effects::default()
    }

    /// The differences again, from the texts as they are now.
    pub(crate) fn compare_files_recount(&mut self) {
        let ignoring = self.compare_files_spaces;
        let Some(win) = self.compare_files.as_mut() else {
            return;
        };
        let (Some(l), Some(r)) = (&win.left.text, &win.right.text) else {
            return;
        };
        let diff = cf::diff(l, r, ignoring);
        win.current = match diff.count {
            0 => None,
            n => Some(win.current.unwrap_or(0).min(n - 1)),
        };
        win.shown = Shown::Lines(diff);
        win.version += 1;
    }

    /// `→` or `←` in the gutter, `Alt →`, `Alt ←` on the current one (decision 239): the side
    /// `toward` takes difference `diff`'s lines from the other.
    pub fn compare_files_take(&mut self, id: u64, diff: usize, toward: FileSide) -> Effects {
        let lines = (self.compare_files.as_mut())
            .filter(|w| w.id == id)
            .and_then(|win| {
                let Shown::Lines(d) = &win.shown else {
                    return None;
                };
                let (l, r) = d.blocks.get(diff)?.clone();
                let (from, at, other) = match toward {
                    FileSide::Right => (l, r, FileSide::Left),
                    FileSide::Left => (r, l, FileSide::Right),
                };
                let lines = win.side(other).text.as_ref()?.lines.get(from)?.to_vec();
                Some((at, lines))
            });
        if let Some((at, lines)) = lines {
            self.compare_files_change(id, toward, |t| t.splice(at, lines));
        }
        Effects::default()
    }

    /// Typing (decision 239): `text`, the whole side, its lines joined by `\n`, sent after a
    /// short pause; its ends stay those of the file.
    pub fn compare_files_edit(&mut self, id: u64, side: FileSide, text: String) -> Effects {
        self.compare_files_change(id, side, |t| t.replace_all(&text));
        Effects::default()
    }

    /// A change to `side`, kept for Ctrl Z; the differences counted again. Nothing for a side
    /// that may not change, a verdict, or a change that changes nothing.
    fn compare_files_change(&mut self, id: u64, side: FileSide, change: impl FnOnce(&mut Text)) {
        let Some(win) = self.compare_files.as_mut().filter(|w| w.id == id) else {
            return;
        };
        if !matches!(win.shown, Shown::Lines(_)) {
            return;
        }
        let Some(text) = win.side(side).changeable() else {
            return;
        };
        let before = text.clone();
        change(text);
        if *text == before {
            return;
        }
        win.undo.push((side, before));
        win.redo.clear();
        self.compare_files_recount();
    }

    /// Ctrl Z in the screen: the last change undone, arrows taken included.
    pub fn compare_files_undo(&mut self, id: u64) -> Effects {
        self.compare_files_back(id, true);
        Effects::default()
    }

    /// Ctrl Y in the screen: what Ctrl Z undid, done again.
    pub fn compare_files_redo(&mut self, id: u64) -> Effects {
        self.compare_files_back(id, false);
        Effects::default()
    }

    fn compare_files_back(&mut self, id: u64, undo: bool) {
        let Some(win) = self.compare_files.as_mut().filter(|w| w.id == id) else {
            return;
        };
        let from = if undo { &mut win.undo } else { &mut win.redo };
        let Some((side, mut text)) = from.pop() else {
            return;
        };
        if let Some(now) = win.side(side).text.as_mut() {
            std::mem::swap(now, &mut text);
        }
        let to = if undo { &mut win.redo } else { &mut win.undo };
        to.push((side, text));
        self.compare_files_recount();
    }

    /// « Copier vers la gauche », « Copier vers la droite » (decision 229): only opened from
    /// « Comparer les dossiers », the files different and neither side modified. The line's
    /// way is set toward `side`, the status line says so, and the screen closes: nothing is
    /// copied before « Synchroniser… ».
    pub fn compare_files_copy_to(&mut self, id: u64, side: FileSide) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = self.compare_files.as_ref().filter(|w| w.id == id) else {
            return fx;
        };
        let differ = match &win.shown {
            Shown::Lines(_) => true,
            Shown::Verdict(v) => v.title.as_deref() == Some("Différents"),
            Shown::Reading(_) => false,
        };
        let Some((compare, index)) = win.from_compare.filter(|_| differ) else {
            return fx;
        };
        if win.left.modified() || win.right.modified() {
            return fx;
        }
        let (way, from, toward) = match side {
            FileSide::Right => (Sign::Right, &win.left, "la droite"),
            FileSide::Left => (Sign::Left, &win.right, "la gauche"),
        };
        let said = format!(
            "{} : copié vers {toward} à la synchronisation.",
            name(&from.path)
        );
        if self.compare_set_way(compare, index, way, said) {
            self.compare_files = None;
            fx.compare_files_stop = true;
        }
        fx
    }

    /// « Fermer », Escape. (Asking first when a side has changes comes with the PR 34b.)
    pub fn compare_files_close(&mut self, id: u64) -> Effects {
        let mut fx = Effects::default();
        if self.compare_files.as_ref().is_some_and(|w| w.id == id) {
            self.compare_files = None;
            fx.compare_files_stop = true;
        }
        fx
    }

    /// `count` rows from `start`; `None`: the screen is closed, another, or shows no lines.
    pub fn compare_files_lines(
        &self,
        id: u64,
        start: usize,
        count: usize,
    ) -> Option<CompareFilesLines> {
        let win = self.compare_files.as_ref().filter(|w| w.id == id)?;
        let Shown::Lines(diff) = &win.shown else {
            return None;
        };
        Some(CompareFilesLines {
            version: win.version,
            start,
            total: diff.rows.len(),
            rows: diff.rows.iter().skip(start).take(count).cloned().collect(),
        })
    }

    pub(crate) fn compare_files_view(&self) -> Option<CompareFilesView> {
        let win = self.compare_files.as_ref()?;
        let tz = &*self.env.tz;
        let side = |s: &Side| CompareFileSide {
            path: s.path.to_string_lossy().into_owned(),
            name: name(&s.path),
            size: s
                .facts
                .as_ref()
                .map(|f| size_fr(f.size))
                .unwrap_or_default(),
            date: (s.facts.as_ref())
                .map(|f| datetime_fr(f.modified_ms, tz))
                .unwrap_or_default(),
            written: s.text.as_ref().map(written),
            read_only: s.facts.as_ref().is_some_and(|f| f.read_only),
            modified: s.modified(),
        };
        let (l, r) = (name(&win.left.path), name(&win.right.path));
        let title = match l == r {
            true => format!("Comparer les fichiers : {l}"),
            false => format!("Comparer les fichiers : {l} et {r}"),
        };
        let (state, diff, verdict) = match &win.shown {
            Shown::Reading(_) => (CompareFilesState::Reading, None, None),
            Shown::Lines(d) => (CompareFilesState::Lines, Some(d), None),
            Shown::Verdict(v) => (CompareFilesState::Verdict, None, Some(v.clone())),
        };
        let count = diff.map_or(0, |d| d.count);
        Some(CompareFilesView {
            id: win.id,
            version: win.version,
            title,
            left: side(&win.left),
            right: side(&win.right),
            state,
            counter: diff.map(|d| counter(d.count, d.ignored, self.compare_files_spaces)),
            count,
            current: win.current,
            position: win.current.map(|c| {
                format!(
                    "Différence {} sur {}",
                    count_fr(c as u64 + 1),
                    count_fr(count as u64)
                )
            }),
            starts: diff.map(|d| d.starts.clone()).unwrap_or_default(),
            ignore_spaces: self.compare_files_spaces,
            verdict,
            from_compare: win.from_compare.is_some(),
        })
    }
}
