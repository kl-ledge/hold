//! « Comparer les dossiers » in the state (lot 8): the window, the comparison the engine runs
//! for it ([`CompareJob`], [`Core::on_compare_found`], [`Core::on_compare_done`]), the ways the
//! person chooses by clicking a line's sign, the filters and the bilan. The pure rules are
//! [`crate::compare`]'s. The lines are taken by slices ([`Core::compare_lines`]): a snapshot,
//! sent at each change, carries only the window's head.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::ops::{BinCheckJob, Origin};
use super::{Core, Effects};
use crate::compare::{self, Facts, Filters, Line, Side, Sign};
use crate::entry::{Entry, EntryKind};
use crate::format::{datetime_fr, size_fr};
use crate::listing::ListError;
use crate::messages;
use crate::messages::count_fr;
use crate::ops::dest::{self, DestRefusal};
use crate::ops::{About, OnConflict, Resolve, Source, Stamp, SyncCopy, Work};
use crate::path;
use crate::remote::{RemoteKind, RemoteLocation};
use crate::settings::CompareOptions;

/// What a comparison « Par contenu » does with the files it would have to download from a
/// server: it counts them and asks first, or the person said yes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RemoteContents {
    /// Nothing is downloaded: the files that would be are counted ([`CompareEnd::to_download`]).
    #[default]
    Ask,
    /// They are downloaded and read.
    Download,
}

/// Compares two folders for the window, of the disk or of a server: its lines come back by
/// batches through [`Core::on_compare_found`], its end through [`Core::on_compare_done`], with
/// `token`. A newer job takes its place.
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
    /// What it does with the contents of files on a server.
    pub remote_contents: RemoteContents,
    /// The person set « Ignorer la date » themselves: it is not checked for them, even for a
    /// server whose dates are to the minute.
    pub date_chosen: bool,
}

/// Where a comparison was when a server stopped answering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareLost {
    /// The side of that server.
    pub side: Side,
    /// The folder being read, its names joined by `\`; "" for the roots.
    pub folder: String,
    /// Other folders were left unread too.
    pub more: bool,
}

/// What a comparison « Par contenu » has to download before it can answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ToDownload {
    /// How many files.
    pub files: u64,
    /// Their bytes.
    pub bytes: u64,
}

/// What a comparison with a server has done beside reading names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompareProgress {
    /// The files' own dates read so far (S3, one request each).
    pub dates: u64,
    /// Those to read, as far as the walk got.
    pub dates_total: u64,
    /// The bytes downloaded so far to compare contents.
    pub downloaded: u64,
}

/// How the comparison of a [`CompareJob`] ended, as the engine reads it from
/// [`compare::Outcome`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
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
    /// A server stopped answering: the comparison stopped there.
    pub lost: Option<CompareLost>,
    /// Contents not compared until the person says yes to the download.
    pub to_download: Option<ToDownload>,
    /// Files of a pair whose server keeps no date of their own: compared by size.
    pub undated: u64,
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
            // (« Comparer deux fichiers »'s, kept beside: `Core::compare_files_spaces`)
            ignore_spaces: false,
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
    /// « Synchroniser… »'s confirmation, while it is open.
    pub confirm: Option<SyncAsk>,
    /// Why the paths typed in the fields were refused, until the window compares again.
    pub refused: Option<String>,
    /// What « Copier vers… » of « Comparer deux fichiers » did (decision 229), until the next
    /// change of a way or the next comparison.
    pub said: Option<String>,
    /// The person set « Ignorer la date » themselves.
    pub date_chosen: bool,
    /// « Ignorer la date » was checked for them: this side's dates are to the minute.
    pub minute_dates: Option<Side>,
    /// What the comparison under way has done beside reading names.
    pub progress: CompareProgress,
    /// What the comparison under way downloads in all, as the one before counted it.
    pub downloading: Option<ToDownload>,
}

/// A part of the synchronisation its confirmation can leave out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncPart {
    /// « Copier vers la droite ».
    Right,
    /// « Copier vers la gauche ».
    Left,
    /// « Envoyer à la corbeille, à droite ».
    Bin,
}

/// « Synchroniser… »'s confirmation: its three boxes, and what the recycle bin refuses.
#[derive(Debug)]
pub(crate) struct SyncAsk {
    /// « Copier vers la droite » is checked.
    pub right: bool,
    /// « Copier vers la gauche » is checked.
    pub left: bool,
    /// « Envoyer à la corbeille, à droite » is checked.
    pub bin: bool,
    /// The recycle bin's check asked at its opening ([`BinCheckJob`]).
    pub check: u64,
    /// What the recycle bin refuses, of the items to the bin and the files the copies replace;
    /// `None` until it answers.
    pub refused: Option<Vec<PathBuf>>,
}

/// One copy of the plan, with what the window says of it.
#[derive(Debug, Clone)]
pub(super) struct Planned {
    pub copy: SyncCopy,
    /// The bytes copied (0 for a folder).
    pub size: u64,
    /// The file it replaces, as the comparison saw it.
    pub replaces: Option<(PathBuf, Stamp)>,
}

impl Planned {
    /// The copy of `src`, an item of `line` under `from`, to the same folder under `to`, where
    /// `there` has its name.
    pub fn new(from: &Path, to: &Path, line: &Line, src: &Facts, there: Option<&Facts>) -> Self {
        let dest = under(to, &line.folder);
        let replaces = there
            .filter(|t| !t.dir && !src.dir)
            .map(|t| (path::join(&dest, &t.name), stamp(t)));
        Planned {
            copy: SyncCopy {
                source: Source::new(&under(from, &line.folder), &src.name, src.dir),
                dest,
            },
            size: if src.dir { 0 } else { src.size },
            replaces,
        }
    }
}

/// The operation that does `copies` and sends `bin` to the recycle bin, the files replaced answered
/// « Remplacer » beforehand for what the comparison saw.
pub(super) fn sync_work<'a>(
    (left, right): (&Path, &Path),
    planned: impl Iterator<Item = &'a Planned>,
    bin: Vec<(Source, Stamp)>,
) -> Work {
    let mut copies = Vec::new();
    let (mut answers, mut asked) = (Vec::new(), Vec::new());
    for c in planned {
        copies.push(c.copy.clone());
        if let Some((place, there)) = &c.replaces {
            answers.push((place.clone(), Resolve::Replace));
            asked.push(About {
                source: place.clone(),
                there: *there,
            });
        }
    }
    Work::Sync {
        left: left.to_path_buf(),
        right: right.to_path_buf(),
        copies,
        bin,
        on_conflict: OnConflict::ReplaceSame,
        answers,
        asked,
        allowed: None,
    }
}

/// What the lines and their ways ask for, before the confirmation's boxes.
#[derive(Debug, Default)]
struct Plan {
    to_right: Vec<Planned>,
    to_left: Vec<Planned>,
    /// To the recycle bin on the right, with their bytes.
    bin: Vec<(Source, Stamp)>,
}

impl Plan {
    /// The files the copies would replace.
    fn replaced(&self) -> impl Iterator<Item = &PathBuf> {
        (self.to_right.iter().chain(&self.to_left))
            .filter_map(|c| c.replaces.as_ref().map(|r| &r.0))
    }
}

/// The plan with the confirmation's boxes and the recycle bin's answer.
#[derive(Debug)]
struct Chosen {
    plan: Plan,
    /// « Copier vers la droite » is checked, and has something to copy.
    right_on: bool,
    /// « Copier vers la gauche » is checked, has something to copy and is not greyed.
    left_on: bool,
    /// « Envoyer à la corbeille » is checked.
    bin_on: bool,
    /// The plan's items to the bin that the bin takes (or has not answered for).
    bin: Vec<(Source, Stamp)>,
    /// The plan's items to the bin that the bin refuses: they stay.
    kept: Vec<PathBuf>,
    /// The files the copies replace that the bin refuses: they will be deleted for good.
    replaced_refused: Vec<PathBuf>,
}

impl Chosen {
    fn copies(&self) -> impl Iterator<Item = &Planned> {
        let right = self.plan.to_right.iter().filter(|_| self.right_on);
        right.chain(self.plan.to_left.iter().filter(|_| self.left_on))
    }

    fn bins(&self) -> &[(Source, Stamp)] {
        if self.bin_on { &self.bin } else { &[] }
    }

    fn has_work(&self) -> bool {
        self.copies().next().is_some() || !self.bins().is_empty()
    }

    /// One sentence by drive for what the recycle bin refuses: the items to the bin, then the
    /// files replaced.
    fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        for (drive, n) in by_drive(&self.kept) {
            notes.push(if n == 1 {
                format!("1 fichier ne va pas dans la corbeille de {drive} : il reste.")
            } else {
                format!(
                    "{} fichiers ne vont pas dans la corbeille de {drive} : ils restent.",
                    count_fr(n as u64)
                )
            });
        }
        let copied: Vec<PathBuf> = (self.copies())
            .filter_map(|c| c.replaces.as_ref().map(|r| r.0.clone()))
            .filter(|p| self.replaced_refused.iter().any(|r| path::same(r, p)))
            .collect();
        for (drive, _) in by_drive(&copied) {
            notes.push(format!(
                "Sur {drive}, la corbeille ne prend pas les fichiers remplacés : ils seront \
                 effacés, et Ctrl Z ne les rendra pas."
            ));
        }
        notes
    }

    /// The operation: the copies and the items to the bin checked.
    fn work(&self, left: &Path, right: &Path) -> Work {
        sync_work((left, right), self.copies(), self.bins().to_vec())
    }
}

/// The drives of `paths` (`E:`), in their first order, with how many paths each has.
pub(super) fn by_drive(paths: &[PathBuf]) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for p in paths {
        let drive = path::drive_label(p);
        match out.iter_mut().find(|(d, _)| d.eq_ignore_ascii_case(&drive)) {
            Some((_, n)) => *n += 1,
            None => out.push((drive, 1)),
        }
    }
    out
}

/// The folder `folder` (a [`Line::folder`]) under `root`: the root itself for "".
pub(super) fn under(root: &Path, folder: &str) -> PathBuf {
    if folder.is_empty() {
        root.to_path_buf()
    } else {
        path::join(root, folder)
    }
}

/// What the comparison saw of an item.
pub(super) fn stamp(f: &Facts) -> Stamp {
    Stamp {
        dir: f.dir,
        size: f.size,
        modified_ms: f.modified_ms,
        id: None,
    }
}

/// `1 fichier`, `12 fichiers`.
fn files_fr(n: usize) -> String {
    let s = if n > 1 { "s" } else { "" };
    format!("{} fichier{s}", count_fr(n as u64))
}

/// `4 fichiers, 12,4 Mo`, or `aucun fichier`.
fn what_fr(n: usize, bytes: u64) -> String {
    if n == 0 {
        "aucun fichier".to_string()
    } else {
        format!("{}, {}", files_fr(n), size_fr(bytes))
    }
}

/// The name a line's top folder has in a pane: the first of [`Line::folder`]'s names.
fn top_folder(folder: &str) -> &str {
    folder.split('\\').next().unwrap_or(folder)
}

impl CompareWin {
    fn base(&self, i: usize) -> Sign {
        compare::sign(&self.lines[i], self.choices.asymmetric)
    }

    fn way(&self, i: usize) -> Sign {
        self.ways[i].unwrap_or_else(|| self.base(i))
    }

    /// Whether a side is on a server: it compares, it is not synchronised.
    fn on_a_server(&self) -> bool {
        [&self.left, &self.right]
            .iter()
            .any(|p| RemoteLocation::from_path(p).is_some())
    }

    fn root(&self, side: Side) -> &Path {
        match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
        }
    }

    /// What is waiting for the person's yes to be downloaded.
    fn asked(&self) -> Option<ToDownload> {
        self.end.as_ref().and_then(|e| e.to_download)
    }

    fn passes(&self, i: usize) -> bool {
        let line = &self.lines[i];
        self.filters.shows(self.base(i), line.one_sided())
    }

    fn refilter(&mut self) {
        self.shown = (0..self.lines.len()).filter(|&i| self.passes(i)).collect();
    }

    /// What the lines ask for, way by way, as [`compare::Tally`] counts it: → from the left
    /// into the right's same folder, ← (not held) the other way, × to the bin on the right.
    fn plan(&self) -> Plan {
        let mut plan = Plan::default();
        for (i, line) in self.lines.iter().enumerate() {
            let way = self.way(i);
            match (way, &line.left, &line.right) {
                (Sign::Right, Some(l), r) => {
                    let c = Planned::new(&self.left, &self.right, line, l, r.as_ref());
                    plan.to_right.push(c);
                }
                (Sign::Left, l, Some(r)) if !compare::held(way, self.choices.asymmetric) => {
                    let c = Planned::new(&self.right, &self.left, line, r, l.as_ref());
                    plan.to_left.push(c);
                }
                (Sign::Bin, _, Some(r)) => {
                    let source = Source::new(&under(&self.right, &line.folder), &r.name, r.dir);
                    plan.bin.push((source, stamp(r)));
                }
                _ => {}
            }
        }
        plan
    }

    /// What « Synchroniser » would do now: the plan, less the boxes unchecked or greyed and
    /// the items the recycle bin refuses (they stay). `None` without the confirmation.
    fn chosen(&self) -> Option<Chosen> {
        let ask = self.confirm.as_ref()?;
        let plan = self.plan();
        let refused = ask.refused.as_deref().unwrap_or_default();
        let is_refused = |p: &Path| refused.iter().any(|r| path::same(r, p));
        let right_on = ask.right && !plan.to_right.is_empty();
        let left_on = ask.left && !self.choices.asymmetric && !plan.to_left.is_empty();
        let (bin, kept): (Vec<_>, Vec<_>) =
            (plan.bin.iter().cloned()).partition(|(s, _)| !is_refused(&s.path));
        let replaced_refused = plan.replaced().filter(|p| is_refused(p)).cloned().collect();
        Some(Chosen {
            right_on,
            left_on,
            bin_on: ask.bin,
            bin,
            kept: kept.into_iter().map(|(s, _)| s.path).collect(),
            replaced_refused,
            plan,
        })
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

impl CompareEndView {
    /// What the comparison left aside, in words: « Comparaison arrêtée : tout n’a pas été vu.
    /// 2 emplacements illisibles. 1 lien vers un dossier, non suivi. 3 dossiers trop profonds,
    /// non ouverts. »; `None` when it saw everything.
    pub fn note(&self) -> Option<String> {
        let many = |n: usize, one: &str, more: &str| {
            (n > 0).then(|| format!("{} {}.", count_fr(n as u64), if n > 1 { more } else { one }))
        };
        let words: Vec<String> = [
            self.stopped
                .then(|| "Comparaison arrêtée : tout n’a pas été vu.".to_string()),
            many(
                self.unreadable,
                "emplacement illisible",
                "emplacements illisibles",
            ),
            many(
                self.links_not_entered,
                "lien vers un dossier, non suivi",
                "liens vers des dossiers, non suivis",
            ),
            many(
                self.too_deep,
                "dossier trop profond, non ouvert",
                "dossiers trop profonds, non ouverts",
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!words.is_empty()).then(|| words.join(" "))
    }
}

/// The confirmation before files are downloaded to compare their contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareDownloadView {
    /// « Pour comparer le contenu, Hold télécharge depuis sauvegardes les fichiers de même
    /// taille des deux côtés : ».
    pub lead: String,
    /// « 2 fichiers, 2,9 Mo. ».
    pub amount: String,
    /// « Ils sont lus puis jetés : rien n’est gardé sur ce PC. » and, for S3, who may charge.
    pub warning: String,
    /// « Télécharger 2,9 Mo et comparer ».
    pub button: String,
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
    /// What the last comparison left aside, in words, after the bilan
    /// ([`CompareEndView::note`]); `None` when it saw everything, or while one runs.
    pub end_note: Option<String>,
    /// « Synchroniser… »'s confirmation, while it is open.
    pub confirm: Option<SyncConfirmView>,
    /// The status line's sentence after « Copier vers… » of « Comparer deux fichiers »:
    /// « logo.svg : copié vers la droite à la synchronisation. » (decision 229).
    pub said: Option<String>,
    /// What to know of a server's dates, one sentence each.
    pub info: Vec<String>,
    /// The download asked before contents are compared, while it waits for an answer.
    pub download: Option<CompareDownloadView>,
}

/// One box of « Synchroniser… »'s confirmation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPartView {
    /// `Copier vers la droite : 4 fichiers, 12,4 Mo`.
    pub label: String,
    /// The small line under it (`Asymétrique : la gauche ne change pas.`).
    pub extra: Option<String>,
    /// Checked (never while it is greyed).
    pub on: bool,
    /// It can be checked: greyed when there is nothing to do there, or in « Asymétrique » for
    /// the left.
    pub enabled: bool,
}

/// « Synchroniser… »'s confirmation, as the snapshot carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConfirmView {
    /// « Copier vers la droite ».
    pub to_right: SyncPartView,
    /// « Copier vers la gauche ».
    pub to_left: SyncPartView,
    /// « Envoyer à la corbeille, à droite »; `None` when nothing goes there.
    pub bin: Option<SyncPartView>,
    /// The items sent to the recycle bin, name by name: their whole paths, on the right.
    pub bin_paths: Vec<String>,
    /// What the recycle bin refuses, one sentence by drive.
    pub notes: Vec<String>,
    /// The recycle bin has not answered yet: the button waits.
    pub checking: bool,
    /// « Synchroniser », or « Synchroniser et supprimer 2 fichiers ».
    pub button: String,
    /// The button can be pressed: something to do, and the recycle bin has answered.
    pub can_go: bool,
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
            confirm: None,
            refused: None,
            said: None,
            date_chosen: false,
            minute_dates: None,
            progress: CompareProgress::default(),
            downloading: None,
        });
        self.compare_start(&mut fx);
        fx
    }

    /// Starts the window's comparison again from nothing: a new token, the old one stopped,
    /// the lines and the ways chosen forgotten.
    fn compare_start(&mut self, fx: &mut Effects) {
        self.compare_start_with(RemoteContents::Ask, fx);
    }

    fn compare_start_with(&mut self, remote_contents: RemoteContents, fx: &mut Effects) {
        let token = self.next_window();
        let Some(win) = self.compare.as_mut() else {
            return;
        };
        fx.compare_stop |= win.running.is_some();
        win.running = Some(token);
        win.downloading = match remote_contents {
            RemoteContents::Ask => None,
            RemoteContents::Download => win.asked(),
        };
        win.progress = CompareProgress::default();
        win.lines.clear();
        win.ways.clear();
        win.shown.clear();
        win.seen = 0;
        win.end = None;
        win.refused = None;
        win.said = None;
        win.version += 1;
        fx.compare = Some(CompareJob {
            token,
            left: win.left.clone(),
            right: win.right.clone(),
            options: win.choices.walk(),
            remote_contents,
            date_chosen: win.date_chosen,
        });
    }

    fn compare_win(&mut self, id: u64) -> Option<&mut CompareWin> {
        self.compare.as_mut().filter(|w| w.id == id)
    }

    /// The window `id`, while its confirmation is not open: what changes the lines waits.
    fn compare_free(&mut self, id: u64) -> Option<&mut CompareWin> {
        self.compare_win(id).filter(|w| w.confirm.is_none())
    }

    /// The options changed. « Sous-dossiers », « Par contenu » and « Ignorer la date » compare
    /// again (and are kept for the next opening); « Asymétrique » only changes the signs.
    pub fn compare_set(&mut self, id: u64, choices: CompareChoices) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = self.compare_free(id) else {
            return fx;
        };
        if win.choices == choices {
            return fx;
        }
        let again = !win.choices.walks_like(choices);
        if win.choices.ignore_date != choices.ignore_date {
            win.date_chosen = true;
            win.minute_dates = None;
        }
        win.choices = choices;
        win.refilter();
        win.version += 1;
        // (« Ignorer la date » checked by Hold for a server is not the person's choice)
        let hold_checked = win.minute_dates.is_some();
        let ignore_date = self.compare_kept.ignore_date;
        self.compare_kept = choices.to_keep();
        if hold_checked {
            self.compare_kept.ignore_date = ignore_date;
        }
        if again {
            self.compare_start(&mut fx);
        }
        fx
    }

    /// « Comparer »: compares again, the ways chosen by hand forgotten.
    pub fn compare_run(&mut self, id: u64) -> Effects {
        let mut fx = Effects::default();
        if self.compare_free(id).is_some() {
            self.compare_start(&mut fx);
        }
        fx
    }

    /// « Comparer » with the folders typed in the window's fields (`%NOM%` expanded; one not
    /// from a root is read from the folder it takes the place of), a server's by its address
    /// (`sftp://vps-prod/var/www`), its connection open in a pane: the window compares them
    /// from nothing, the ways chosen by hand forgotten. A path that cannot be a folder (empty,
    /// a forbidden character, a server alone) is refused in the alert line, and nothing else
    /// changes. A folder that does not exist or cannot be listed is said there by the
    /// comparison, as the panes say it (decision 45). The window stays open either way.
    pub fn compare_set_paths(&mut self, id: u64, left: &str, right: &str) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = (self.compare.as_ref()).filter(|w| w.id == id && w.confirm.is_none())
        else {
            return fx;
        };
        let (l, r) = (
            self.compare_read(left, &win.left),
            self.compare_read(right, &win.right),
        );
        let kept_date = self.compare_kept.ignore_date;
        let Some(win) = self.compare_free(id) else {
            return fx;
        };
        match (l, r) {
            (Ok(l), Ok(r)) => {
                // (another folder: what Hold checked for the one before no longer holds)
                if l != win.left || r != win.right {
                    if win.minute_dates.take().is_some() {
                        win.choices.ignore_date = kept_date;
                    }
                    win.date_chosen = false;
                }
                win.left = l;
                win.right = r;
                self.compare_start(&mut fx);
            }
            (Err(why), _) | (_, Err(why)) => {
                win.refused = Some(why);
                win.version += 1;
            }
        }
        fx
    }

    /// The folder a field of the window says: `typed`, in the place of `base`.
    fn compare_read(&self, typed: &str, base: &Path) -> Result<PathBuf, String> {
        let typed = typed.trim();
        // (the field left as the window wrote it)
        let folder = if typed == self.with_addresses(&base.to_string_lossy()) {
            base.to_path_buf()
        } else if let Some(Err(why)) = self.book.resolve(typed, self.env.offered) {
            return Err(why);
        } else if let Some(at) = self.dest_location(typed, false) {
            at.ok()
                .and_then(|at| at.to_path())
                .ok_or_else(|| not_open(typed))?
        } else {
            let typed = self.env.vars.expand(typed);
            dest::read(&typed, base)
                .and_then(|p| {
                    dest::not_a_server(&p)?;
                    Ok(p)
                })
                .map_err(|e| match e {
                    DestRefusal::Empty => compare::TWO_FOLDERS_TYPED.to_string(),
                    e => e.text(),
                })?
        };
        // (nothing opens from this window: a server's folder is one a pane already reaches)
        match RemoteLocation::from_path(&folder) {
            Some(at) if !self.session_live(at.connection) => Err(not_open(typed)),
            _ => Ok(folder),
        }
    }

    /// « Arrêter »: the comparison stops; what it found stays.
    pub fn compare_stop(&mut self, id: u64) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = self.compare_win(id) else {
            return fx;
        };
        // (waiting for the yes to a download: « Arrêter » is a no)
        if win.asked().is_some() && win.running.is_none() {
            return self.compare_download(id, false);
        }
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

    /// « Télécharger … et comparer » (`yes`): compares again, reading the contents from the
    /// server. « Comparer sans le contenu »: what was compared stays, « Par contenu »
    /// unchecked.
    pub fn compare_download(&mut self, id: u64, yes: bool) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = self.compare_free(id) else {
            return fx;
        };
        if win.running.is_some() || win.asked().is_none() {
            return fx;
        }
        if yes {
            self.compare_start_with(RemoteContents::Download, &mut fx);
        } else {
            win.choices.contents = false;
            if let Some(end) = &mut win.end {
                end.to_download = None;
            }
            win.version += 1;
        }
        fx
    }

    /// The server of `side` gives its dates to the minute: « Ignorer la date » is checked, for
    /// the comparison of `token` only.
    pub fn on_compare_minute_dates(&mut self, token: u64, side: Side) {
        let Some(win) = self.compare.as_mut().filter(|w| w.running == Some(token)) else {
            return;
        };
        win.minute_dates = Some(side);
        win.choices.ignore_date = true;
        win.version += 1;
    }

    /// What the comparison of `token` has done beside reading names.
    pub fn on_compare_progress(&mut self, token: u64, progress: CompareProgress) {
        let Some(win) = self.compare.as_mut().filter(|w| w.running == Some(token)) else {
            return;
        };
        win.progress = progress;
        win.version += 1;
    }

    /// A click on the sign of line `index` (among all the lines): its way turns
    /// ([`compare::next_way`]).
    pub fn compare_way(&mut self, id: u64, index: usize) -> Effects {
        if let Some(win) = self.compare_free(id).filter(|w| index < w.lines.len()) {
            let base = win.base(index);
            let next = compare::next_way(&win.lines[index], base, win.way(index));
            win.ways[index] = (next != base).then_some(next);
            win.said = None;
            win.version += 1;
        }
        Effects::default()
    }

    /// « Copier vers… » of « Comparer deux fichiers » on line `index` (decision 229): its way
    /// set to `way`, and `said` on the status line. `false`: the window is gone, its
    /// confirmation open, or the line not there.
    pub(super) fn compare_set_way(
        &mut self,
        id: u64,
        index: usize,
        way: Sign,
        said: String,
    ) -> bool {
        let Some(win) = self.compare_free(id).filter(|w| index < w.lines.len()) else {
            return false;
        };
        let base = win.base(index);
        win.ways[index] = (way != base).then_some(way);
        win.said = Some(said);
        win.version += 1;
        true
    }

    /// The filters changed: they show or hide lines, they change nothing that will be done.
    pub fn compare_filter(&mut self, id: u64, filters: Filters) -> Effects {
        if let Some(win) = self.compare_free(id).filter(|w| w.filters != filters) {
            win.filters = filters;
            win.refilter();
            win.version += 1;
        }
        Effects::default()
    }

    /// « Synchroniser… »: its confirmation opens, and the recycle bin is asked what it refuses of
    /// the items to the bin and of the files the copies replace (as Suppr does). Nothing while
    /// the comparison runs, or with nothing to do.
    pub fn compare_sync(&mut self, id: u64) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = self.compare.as_ref().filter(|w| w.id == id) else {
            return fx;
        };
        // (nothing is written on a server from this window)
        if win.running.is_some() || win.confirm.is_some() || win.on_a_server() {
            return fx;
        }
        let tally = win.tally();
        if tally.to_right + tally.to_left + tally.bins == 0 {
            return fx;
        }
        let plan = win.plan();
        let mut paths: Vec<PathBuf> = plan.bin.iter().map(|(s, _)| s.path.clone()).collect();
        paths.extend(plan.replaced().cloned());
        let check = self.next_window();
        let win = self.compare.as_mut().expect("the window is open");
        win.confirm = Some(SyncAsk {
            right: true,
            left: true,
            bin: true,
            check,
            refused: if paths.is_empty() {
                Some(Vec::new())
            } else {
                None
            },
        });
        win.version += 1;
        if !paths.is_empty() {
            fx.bin_checks.push(BinCheckJob { check, paths });
        }
        fx
    }

    /// A box of the confirmation is checked (`on`) or unchecked.
    pub fn compare_sync_set(&mut self, id: u64, part: SyncPart, on: bool) -> Effects {
        if let Some(win) = self.compare_win(id)
            && let Some(ask) = &mut win.confirm
        {
            match part {
                SyncPart::Right => ask.right = on,
                SyncPart::Left => ask.left = on,
                SyncPart::Bin => ask.bin = on,
            }
            win.version += 1;
        }
        Effects::default()
    }

    /// « Retour »: the confirmation closes, the window stays.
    pub fn compare_sync_back(&mut self, id: u64) -> Effects {
        if let Some(win) = self.compare_win(id)
            && win.confirm.take().is_some()
        {
            win.version += 1;
        }
        Effects::default()
    }

    /// « Synchroniser »: one operation ([`Work::Sync`]) with what is checked, the items the bin
    /// refuses left out, through the queue; one Ctrl Z undoes it. The window closes. Nothing
    /// while the recycle bin has not answered, or with nothing to do.
    pub fn compare_sync_go(&mut self, id: u64) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = self.compare.as_ref().filter(|w| w.id == id) else {
            return fx;
        };
        let Some(chosen) = win.chosen() else {
            return fx;
        };
        let checking = win.confirm.as_ref().is_some_and(|a| a.refused.is_none());
        if checking || !chosen.has_work() {
            return fx;
        }
        let work = chosen.work(&win.left, &win.right);
        self.compare = None;
        let (p, t) = self.active();
        let tab = self.tab(p, t).id;
        self.start_op(work, tab, Origin::New, false, &mut fx);
        self.follow_preview(&mut fx);
        fx
    }

    /// What the recycle bin refuses, for the confirmation that asked with `check`; `false`: the
    /// answer is for another window (Suppr's).
    pub(super) fn on_sync_bin_check(&mut self, check: u64, refused: &[PathBuf]) -> bool {
        let Some(ask) = (self.compare.as_mut())
            .and_then(|w| w.confirm.as_mut().map(|a| (a, &mut w.version)))
            .filter(|(a, _)| a.check == check)
        else {
            return false;
        };
        let (ask, version) = ask;
        ask.refused = Some(refused.to_vec());
        *version += 1;
        true
    }

    /// « Marquer dans les volets »: the window closes, and each pane still on its folder marks
    /// what would be copied to the other side: the left one its → items, the right one its ←
    /// items (not held). A folder both sides have is marked as soon as a line under it would.
    /// Neither ≠ without a way, nor ×, nor fixed lines.
    pub fn compare_mark(&mut self, id: u64) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = self.compare.as_ref().filter(|w| w.id == id) else {
            return fx;
        };
        let mut names: [Vec<String>; 2] = [Vec::new(), Vec::new()];
        for (i, line) in win.lines.iter().enumerate() {
            let way = win.way(i);
            if line.fixed() {
                continue;
            }
            let side = match way {
                Sign::Right if line.left.is_some() => 0,
                Sign::Left
                    if line.right.is_some() && !compare::held(way, win.choices.asymmetric) =>
                {
                    1
                }
                _ => continue,
            };
            let own = if side == 0 { &line.left } else { &line.right };
            let name = if line.folder.is_empty() {
                own.as_ref().expect("its side is there").name.clone()
            } else {
                top_folder(&line.folder).to_string()
            };
            let key = compare::name_key(&name);
            if !names[side].iter().any(|n| compare::name_key(n) == key) {
                names[side].push(name);
            }
        }
        let roots = [win.left.clone(), win.right.clone()];
        let win = self.compare.take().expect("the window is open");
        fx.compare_stop = win.running.is_some();
        for (p, names) in names.iter().enumerate() {
            if p >= self.panes.len() || names.is_empty() {
                continue;
            }
            let t = self.panes[p].active;
            if !path::same(self.tab(p, t).path(), &roots[p]) {
                continue;
            }
            let keys: Vec<String> = names.iter().map(|n| compare::name_key(n)).collect();
            let tab = self.tab_mut(p, t);
            let found: Vec<u32> = (tab.list.entries.iter().enumerate())
                .filter(|(_, e)| keys.contains(&compare::name_key(&e.name)))
                .map(|(i, _)| i as u32)
                .collect();
            for i in found {
                tab.marks.set(i, true);
            }
            self.rows_changed(p, t);
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// F3 on line `index`: the viewer opens above the window on its left file, or on its right
    /// one when the left is missing; « Précédent » and « Suivant » go to the other side. Closing
    /// the viewer gives the window back. Nothing on a folder.
    pub fn compare_view(&mut self, id: u64, index: usize) -> Effects {
        let mut fx = Effects::default();
        let Some(win) = self.compare.as_ref().filter(|w| w.id == id) else {
            return fx;
        };
        let Some(line) = win.lines.get(index) else {
            return fx;
        };
        let file = |root: &Path, f: &Option<Facts>| {
            f.as_ref().filter(|f| !f.dir).map(|f| {
                let entry = Entry::new(&f.name, EntryKind::File, f.size, f.modified_ms, 0);
                (under(root, &line.folder), entry)
            })
        };
        let first = line.left.as_ref().or(line.right.as_ref());
        if first.is_none_or(|f| f.dir) {
            return fx;
        }
        let files: Vec<_> = [file(&win.left, &line.left), file(&win.right, &line.right)]
            .into_iter()
            .flatten()
            .collect();
        self.open_viewer_on(files, &mut fx);
        fx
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

    pub(crate) fn compare_window_view(&self) -> Option<CompareView> {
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
        let lost = win.end.as_ref().and_then(|e| e.lost.as_ref());
        let alert = lost
            .map(|l| {
                format!(
                    "Connexion à {} perdue : la comparaison s’est arrêtée.",
                    self.server_name(win.root(l.side))
                )
            })
            .or_else(|| {
                let (side, e) = win.end.as_ref()?.unreadable_root?;
                let failed = messages::list_failed(e, win.root(side), &*self.env.os_message)?;
                Some(self.with_addresses(&failed.text()))
            });
        let alert = win.refused.clone().or(alert);
        let end = win.end.as_ref().map(|e| CompareEndView {
            stopped: e.cancelled,
            unreadable: e.unreadable_count,
            links_not_entered: e.links_not_entered,
            too_deep: e.too_deep,
        });
        Some(CompareView {
            id: win.id,
            version: win.version,
            left: self.with_addresses(&win.left.to_string_lossy()),
            right: self.with_addresses(&win.right.to_string_lossy()),
            options: win.choices,
            filters: win.filters,
            counts,
            shown: win.shown.len(),
            note: match win.on_a_server() {
                true => format!("{} {NO_SYNC_TO_A_SERVER}", tally.text()),
                false => tally.text(),
            },
            busy: self.compare_busy(win),
            can_sync: !win.on_a_server() && tally.to_right + tally.to_left + tally.bins > 0,
            alert,
            end_note: lost.map(lost_note).or_else(|| end.and_then(|e| e.note())),
            end,
            confirm: win.chosen().map(|c| confirm_view(win, &c)),
            said: win.said.clone(),
            info: self.compare_info(win),
            download: self.compare_asks(win),
        })
    }

    /// What the window calls the server of `path`: its connection's name.
    pub(super) fn server_name(&self, path: &Path) -> String {
        let Some(at) = RemoteLocation::from_path(path) else {
            return String::new();
        };
        self.any_connection(at.connection)
            .map_or_else(|| at.connection.to_string(), |c| c.name.clone())
    }

    /// The servers of the window's sides of a kind `of` takes, by name: « sauvegardes », or
    /// « vps-prod et sauvegardes ».
    fn compare_servers(&self, win: &CompareWin, of: impl Fn(RemoteKind) -> bool) -> String {
        let mut names: Vec<String> = [&win.left, &win.right]
            .iter()
            .filter(|p| RemoteLocation::from_path(p).is_some_and(|at| of(at.kind)))
            .map(|p| self.server_name(p))
            .collect();
        names.dedup();
        names.join(" et ")
    }

    /// The line under the bilan while something is still going on.
    fn compare_busy(&self, win: &CompareWin) -> Option<String> {
        if win.running.is_none() {
            return (win.asked()).map(|_| {
                "Noms et tailles lus. En attente de votre accord pour le contenu.".into()
            });
        }
        let mut busy = compare::busy_text(win.seen);
        let p = win.progress;
        if p.dates_total > 0 {
            let servers = self.compare_servers(win, |k| k == RemoteKind::S3);
            busy.push_str(&format!(
                " · dates lues sur {servers} : {} sur {}",
                count_fr(p.dates),
                count_fr(p.dates_total)
            ));
        }
        if let Some(all) = win.downloading.filter(|_| p.downloaded > 0) {
            busy.push_str(&format!(
                " · contenu téléchargé : {} sur {}",
                size_fr(p.downloaded.min(all.bytes)),
                size_fr(all.bytes)
            ));
        }
        Some(busy)
    }

    /// What to know of the servers' dates.
    fn compare_info(&self, win: &CompareWin) -> Vec<String> {
        let mut info = Vec::new();
        if let Some(side) = win.minute_dates {
            info.push(format!(
                "Les dates de {} sont à la minute près : « Ignorer la date » a été coché. Vous \
                 pouvez le décocher.",
                self.server_name(win.root(side))
            ));
        }
        let s3 = self.compare_servers(win, |k| k == RemoteKind::S3);
        if !s3.is_empty() && !win.choices.ignore_date {
            info.push(format!(
                "{s3} (S3) : la date comparée est celle du fichier, pas celle de l’envoi."
            ));
        }
        match win.end.as_ref().map_or(0, |e| e.undated) {
            0 => {}
            1 => info.push(
                "1 fichier sur S3 ne garde pas sa date : seules les tailles sont comparées."
                    .to_string(),
            ),
            n => info.push(format!(
                "{} fichiers sur S3 ne gardent pas leur date : seules leurs tailles sont comparées.",
                count_fr(n)
            )),
        }
        info
    }

    /// The confirmation before a download, while it waits.
    fn compare_asks(&self, win: &CompareWin) -> Option<CompareDownloadView> {
        let all = win.asked().filter(|_| win.running.is_none())?;
        let servers = self.compare_servers(win, |_| true);
        let charged = (!self
            .compare_servers(win, |k| k == RemoteKind::S3)
            .is_empty())
        .then_some(" Le fournisseur S3 peut facturer ce transfert.");
        Some(CompareDownloadView {
            lead: format!(
                "Pour comparer le contenu, Hold télécharge depuis {servers} les fichiers de même \
                 taille des deux côtés :"
            ),
            amount: format!("{}.", what_fr(all.files as usize, all.bytes)),
            warning: format!(
                "Ils sont lus puis jetés : rien n’est gardé sur ce PC.{}",
                charged.unwrap_or_default()
            ),
            button: format!("Télécharger {} et comparer", size_fr(all.bytes)),
        })
    }
}

/// After the bilan, when a side is on a server.
pub const NO_SYNC_TO_A_SERVER: &str =
    "Vers un serveur, pas de synchronisation : « Marquer dans les volets », puis F5.";

/// A server's folder typed in a field with no open connection.
fn not_open(typed: &str) -> String {
    format!("Ouvrez d’abord {typed} dans un volet pour le comparer.")
}

/// « Incomplet : le dossier Photos n’a pas été lu. … »
fn lost_note(lost: &CompareLost) -> String {
    let folder = lost.folder.rsplit('\\').next().unwrap_or_default();
    let unread = match (folder.is_empty(), lost.more) {
        (true, _) => return "Incomplet : rien n’a été lu. « Comparer » reprend tout.".to_string(),
        (false, false) => format!(
            "le dossier {folder} n’a pas été lu. Ses fichiers ne sont pas comptés comme absents."
        ),
        (false, true) => format!(
            "le dossier {folder} et d’autres n’ont pas été lus. Leurs fichiers ne sont pas comptés \
             comme absents."
        ),
    };
    format!("Incomplet : {unread} « Comparer » reprend tout.")
}

/// The confirmation as the window shows it, as the mockup writes it.
fn confirm_view(win: &CompareWin, c: &Chosen) -> SyncConfirmView {
    let ask = win.confirm.as_ref().expect("the confirmation is open");
    let bytes = |xs: &[Planned]| xs.iter().map(|x| x.size).sum::<u64>();
    let (right, left) = (&c.plan.to_right, &c.plan.to_left);
    let right_enabled = !right.is_empty();
    let left_enabled = !win.choices.asymmetric && !left.is_empty();
    let to_right = SyncPartView {
        label: format!(
            "Copier vers la droite : {}",
            what_fr(right.len(), bytes(right))
        ),
        extra: None,
        on: ask.right && right_enabled,
        enabled: right_enabled,
    };
    let to_left = SyncPartView {
        label: format!(
            "Copier vers la gauche : {}",
            what_fr(left.len(), bytes(left))
        ),
        extra: (win.choices.asymmetric).then(|| "Asymétrique : la gauche ne change pas.".into()),
        on: ask.left && left_enabled,
        enabled: left_enabled,
    };
    let bin = (!c.bin.is_empty()).then(|| {
        let size = (c.bin.iter())
            .map(|(_, s)| if s.dir { 0 } else { s.size })
            .sum();
        SyncPartView {
            label: format!(
                "Envoyer à la corbeille, à droite : {}, {}",
                files_fr(c.bin.len()),
                size_fr(size)
            ),
            extra: Some("Ils n’existent qu’à droite. Ctrl Z les rend.".into()),
            on: ask.bin,
            enabled: true,
        }
    });
    let checking = ask.refused.is_none();
    let deleted = c.bins().len();
    SyncConfirmView {
        to_right,
        to_left,
        bin,
        bin_paths: (c.bin.iter())
            .map(|(s, _)| s.path.to_string_lossy().into_owned())
            .collect(),
        notes: c.notes(),
        checking,
        button: if deleted > 0 {
            format!("Synchroniser et supprimer {}", files_fr(deleted))
        } else {
            "Synchroniser".to_string()
        },
        can_go: !checking && c.has_work(),
    }
}
