// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-core/src/panecompare.rs and treecompare.rs at 00303a5, adapted for Hold.

//! « Comparer les dossiers »: the pure part. Two folder trees are walked side by side, every
//! name becomes one [`Line`] with the sign of what to do about it (copy to the right, to the
//! left, nothing to choose because both are equal, or a difference with no direction), the
//! person changes a line's way by clicking its sign, filters show or hide lines, and the
//! bilan sums up what « Synchroniser… » would do.
//!
//! Nothing here reads the disk: the walk gets its listings and its contents checks through a
//! [`TreeSource`], so the tests walk trees held in memory and the engine reads the disk on its
//! own thread. What the walk finds goes to a callback line by line; nothing big is collected.
//!
//! What the walk does not do, and why:
//! - It never enters a link (a symbolic link, a junction or a mount point:
//!   [`TreeItem::link`]). A link can point out of the tree or back above itself, and the walk
//!   would then compare what is not in the folders the person chose, or circle until the path
//!   is too long. Two same-named folders that are both links make one [`Sign::Equal`] line,
//!   not entered, as two folders were equal in a comparison without subfolders. A link on one
//!   side against a real folder on the other is one fixed [`Why::LinkDiffers`] line: called
//!   equal, it would be hidden and left out of a sync. Both are counted in
//!   [`Outcome::links_not_entered`].
//! - It does not enter a folder that only one side has: it is one line, to be copied whole,
//!   nor a folder that is a file on the other side (one [`Why::KindDiffers`] line).
//! - It stops going deeper at [`Options::max_depth`]: with links not followed no loop is
//!   possible, but a tree can still be made deeper than any stack of ours should go.
//!
//! Memory: the walk is depth first and keeps, for each folder on the way down, only the names
//! of its subfolders still to be walked; the two listings of a folder are dropped as soon as
//! its lines are given out. So it holds at most (depth × subfolders of one folder) names,
//! however many files the trees hold, and [`Outcome::peak_pending`] says how many it held.

use std::collections::{HashMap, HashSet};
use std::io::Read;

use serde::{Deserialize, Serialize};

use crate::entry::Entry;
use crate::format::size_fr;
use crate::messages::count_fr;
use crate::sort::natural_cmp;

/// Two times this close count as the same: FAT and exFAT keep a file's time to 2 seconds, so a
/// copy on a USB stick would otherwise look older or newer than its original.
pub const TIME_SLACK_MS: i64 = 2_000;

/// How deep the walk goes by default: far deeper than real trees (Windows' own tools give up
/// long before), not so deep that a made-up tree costs much.
pub const MAX_DEPTH: usize = 256;

/// The unreadable places kept with their error; the others are only counted.
pub const MAX_REPORTED: usize = 50;

/// What « Comparer les dossiers » says when a pane is not a folder (an archive, search results).
pub const NOT_TWO_FOLDERS: &str = "Comparer marche entre deux dossiers.";

/// What an unreadable line says: its folder could not be listed (or its file read for a
/// contents check), so it was compared by its name only.
pub const UNREADABLE: &str = "Accès refusé : comparé sans son contenu.";

/// The tag of a line with a file on one side and a folder of the same name on the other.
pub const KIND_DIFFERS: &str = "un fichier d’un côté, un dossier de l’autre";

/// The tag of a line with a link (symbolic link, junction) on one side and a real folder of
/// the same name on the other: the link is not entered, so what it holds is not compared.
pub const LINK_DIFFERS: &str = "un lien d’un côté, un dossier de l’autre";

/// What tells two same-named items apart, from the left one's view. Two items that nothing
/// tells apart get no mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    /// The right file of that name is older.
    Newer,
    /// The right file of that name is newer.
    Older,
    /// Same time (or a time that does not count), another size.
    Differs,
    /// A file on one side, a folder of the same name on the other.
    KindDiffers,
    /// Same size and time, other contents (known only after a contents check).
    ContentDiffers,
}

/// The facts of one item the comparison needs.
#[derive(Clone, Copy, Debug)]
pub struct Item<'a> {
    /// The name on disk.
    pub name: &'a str,
    /// A folder.
    pub dir: bool,
    /// Size in bytes (0 for a folder).
    pub size: u64,
    /// Unix time in milliseconds; 0 = unknown.
    pub modified_ms: i64,
}

/// The key two names meet on: the name in lower case, as Windows does not tell "Photo.JPG" from
/// "photo.jpg" in one folder. Nothing else is folded, unlike `jump::fold`: "kır.txt" and
/// "kir.txt" are two files for Windows, and so are a composed and a decomposed "é" (NTFS keeps
/// names as they were written, without normalizing them), so they are two here.
pub fn name_key(name: &str) -> String {
    if name.is_ascii() {
        return name.to_ascii_lowercase();
    }
    name.chars().flat_map(char::to_lowercase).collect()
}

/// The name of `right` each name of `left` meets, one to one: the very same one first, then, of
/// those left, one of the same [`name_key`]. In WSL a folder can have `Makefile` and `makefile`,
/// and neither may pass for the other.
fn meet(left: &[String], right: &[String]) -> Vec<Option<usize>> {
    // (taken out as it is met: two names no text can write may read the same)
    let mut exact: HashMap<&str, usize> = (right.iter().enumerate())
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    let mut met: Vec<Option<usize>> = left.iter().map(|n| exact.remove(n.as_str())).collect();
    let mut taken = vec![false; right.len()];
    for &i in met.iter().flatten() {
        taken[i] = true;
    }
    let mut loose: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, n) in right.iter().enumerate().rev().filter(|(i, _)| !taken[*i]) {
        loose.entry(name_key(n)).or_default().push(i);
    }
    for (n, at) in left.iter().zip(&mut met).filter(|(_, at)| at.is_none()) {
        *at = loose.get_mut(&name_key(n)).and_then(Vec::pop);
    }
    met
}

/// A finished contents check of one pair of files, kept with the facts it was made on: once a
/// file changes, it no longer counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentCheck {
    /// The size both files had.
    pub size: u64,
    /// The left file's time.
    pub left_ms: i64,
    /// The right file's time.
    pub right_ms: i64,
    /// Whether their bytes were the same.
    pub same: bool,
}

/// Contents checks by the left file's own name.
pub type ContentChecks = HashMap<String, ContentCheck>;

/// The mark of two items of the same name, from the left one's view; `None` when nothing tells
/// them apart. With `ignore_date` (« Ignorer la date ») the times say nothing, as an unknown time
/// (0, which some network and phone folders give) never does: only the size (and the contents,
/// when checked) is compared then.
pub fn mark(l: &Item, r: &Item, check: Option<&ContentCheck>, ignore_date: bool) -> Option<Mark> {
    match (l.dir, r.dir) {
        (true, true) => return None,
        (true, false) | (false, true) => return Some(Mark::KindDiffers),
        (false, false) => {}
    }
    if !ignore_date && l.modified_ms != 0 && r.modified_ms != 0 {
        let gap = l.modified_ms - r.modified_ms;
        if gap > TIME_SLACK_MS {
            return Some(Mark::Newer);
        }
        if gap < -TIME_SLACK_MS {
            return Some(Mark::Older);
        }
    }
    if l.size != r.size {
        return Some(Mark::Differs);
    }
    match check {
        Some(c)
            if c.size == l.size
                && c.left_ms == l.modified_ms
                && c.right_ms == r.modified_ms
                && !c.same =>
        {
            Some(Mark::ContentDiffers)
        }
        _ => None,
    }
}

/// A pair of files whose contents are worth reading: same name and size, and a time that does
/// not tell them apart, so nothing else does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentPair {
    /// The left file's own name, which no other of its folder has.
    pub key: String,
    /// The left file's own name.
    pub left_name: String,
    /// The right file's own name.
    pub right_name: String,
    /// The size both have.
    pub size: u64,
    /// The left file's time.
    pub left_ms: i64,
    /// The right file's time.
    pub right_ms: i64,
}

impl ContentPair {
    /// The check of this pair, with `same` its answer.
    pub fn checked(&self, same: bool) -> ContentCheck {
        ContentCheck {
            size: self.size,
            left_ms: self.left_ms,
            right_ms: self.right_ms,
            same,
        }
    }
}

/// The pairs a contents check reads, leaving out those already checked on the same facts. Empty
/// files are equal without reading them. `ignore_date` as for [`mark`]: with it, files of the
/// same size are read whatever their times.
pub fn content_pairs(
    left: &[Item],
    right: &[Item],
    checks: &ContentChecks,
    ignore_date: bool,
) -> Vec<ContentPair> {
    let of = |items: &[Item]| items.iter().map(|i| i.name.to_string()).collect::<Vec<_>>();
    let met = meet(&of(left), &of(right));
    left.iter()
        .zip(met)
        .filter(|(l, _)| !l.dir && l.size > 0)
        .filter_map(|(l, r)| {
            let key = l.name.to_string();
            let r = &right[r?];
            if r.dir || mark(l, r, None, ignore_date).is_some() {
                return None;
            }
            let pair = ContentPair {
                key,
                left_name: l.name.to_string(),
                right_name: r.name.to_string(),
                size: l.size,
                left_ms: l.modified_ms,
                right_ms: r.modified_ms,
            };
            match checks.get(&pair.key) {
                Some(c) if *c == pair.checked(c.same) => None,
                _ => Some(pair),
            }
        })
        .collect()
}

/// Whether two readers give the same bytes. `cancelled` is asked between chunks; `None` when it
/// said yes. `progress` gets the bytes read from each side since the last call. The engine
/// opens the two files and hands them here, so that this module never touches the disk.
pub fn same_reader(
    a: &mut dyn Read,
    b: &mut dyn Read,
    progress: &mut dyn FnMut(u64),
    cancelled: &dyn Fn() -> bool,
) -> std::io::Result<Option<bool>> {
    const CHUNK: usize = 1 << 20;
    let mut x = vec![0u8; CHUNK];
    let mut y = vec![0u8; CHUNK];
    loop {
        if cancelled() {
            return Ok(None);
        }
        let n = fill(a, &mut x)?;
        let m = fill(b, &mut y)?;
        if n != m || x[..n] != y[..m] {
            return Ok(Some(false));
        }
        if n == 0 {
            return Ok(Some(true));
        }
        progress(n as u64);
    }
}

/// Reads until `buf` is full or the reader ends: a reader may give less than asked for before
/// its end (a network file does), and the two sides' chunks must line up.
fn fill(r: &mut dyn Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// The left or the right tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// The left pane's folder.
    Left,
    /// The right pane's folder.
    Right,
}

/// One item of a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeItem {
    /// The name on disk.
    pub name: String,
    /// A folder.
    pub dir: bool,
    /// Size in bytes (0 for a folder).
    pub size: u64,
    /// Unix time in milliseconds; 0 = unknown.
    pub modified_ms: i64,
    /// A symbolic link, a junction or a mount point: never entered (see the module's notes).
    pub link: bool,
}

impl TreeItem {
    /// The facts of a listed entry.
    pub fn of(e: &Entry) -> Self {
        TreeItem {
            name: e.name.to_string(),
            dir: e.is_dir(),
            size: e.size,
            modified_ms: e.modified_ms,
            link: e.link,
        }
    }

    fn item(&self) -> Item<'_> {
        Item {
            name: &self.name,
            dir: self.dir,
            size: self.size,
            modified_ms: self.modified_ms,
        }
    }

    fn facts(&self) -> Facts {
        Facts {
            name: self.name.clone(),
            dir: self.dir,
            size: self.size,
            modified_ms: self.modified_ms,
            link: self.link,
        }
    }
}

/// Where the walk gets its listings and, when asked to, the answer to whether two files have
/// the same contents.
pub trait TreeSource {
    /// The items of the folder at `rel` on `side`: `rel` is the path under that side's root,
    /// that side's own names joined by `\` ("" for the root itself). The source is also where
    /// the engine counts the items read for « Comparaison… 1 240 fichiers lus » while the walk
    /// runs ([`busy_text`]); [`Outcome::items_seen`] is the same count at the end.
    fn list(&mut self, side: Side, rel: &str) -> std::io::Result<Vec<TreeItem>>;

    /// Called once both folders of a pair are listed, before their names are compared: a source
    /// whose listing does not give the files' own dates (a server that lists when each was
    /// sent) puts them in place here. Nothing to do for the others.
    ///
    /// # Errors
    ///
    /// The pair cannot be compared: it is told as unreadable.
    fn dates(
        &mut self,
        _left_rel: &str,
        _left: &mut [TreeItem],
        _right_rel: &str,
        _right: &mut [TreeItem],
    ) -> std::io::Result<()> {
        Ok(())
    }

    /// Whether the file at `left` (under the left root) and the one at `right` have the same
    /// bytes; `None` when the reading was cancelled. Asked only with [`Options::contents`], for
    /// files that nothing else tells apart; `pair` holds their facts (a source may answer from a
    /// check made earlier on the same facts instead of reading).
    fn same_content(
        &mut self,
        _left: &str,
        _right: &str,
        _pair: &ContentPair,
    ) -> std::io::Result<Option<bool>> {
        Ok(Some(true))
    }
}

/// The window's options, as the walk takes them (« Asymétrique » is not one: it changes what is
/// done about a line, not the line, see [`sign`]).
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// « Sous-dossiers »: the folders both sides have are entered. Without it only the two roots
    /// are compared, and a folder both have makes no line (the mockup shows none).
    pub subfolders: bool,
    /// « Par contenu (plus lent) »: files that nothing else tells apart are read and compared
    /// byte by byte.
    pub contents: bool,
    /// « Ignorer la date »: files of the same size are equal, unless their contents differ.
    pub ignore_date: bool,
    /// A link to a file is told from a file, and two of them are not said equal: their size says
    /// nothing of what they lead to. The window does without.
    pub file_links: bool,
    /// Folders this many levels below the roots are not entered.
    pub max_depth: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            subfolders: true,
            contents: false,
            ignore_date: false,
            file_links: false,
            max_depth: MAX_DEPTH,
        }
    }
}

/// What a line's sign says is done about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sign {
    /// → copy to the right: missing there, or newer on the left.
    Right,
    /// ← copy to the left.
    Left,
    /// ≠ same time, other sizes or contents (or a file against a folder): no direction is
    /// chosen for the person, as neither side is surely the right one (decision 14).
    Differs,
    /// = equal: nothing to do.
    Equal,
    /// × to the recycle bin on the right: only with « Asymétrique », for what only the right has.
    Bin,
    /// · nothing is done: only ever a way the person chose.
    Nothing,
}

impl Sign {
    /// The glyph the window draws for it.
    pub fn glyph(self) -> char {
        match self {
            Sign::Right => '→',
            Sign::Left => '←',
            Sign::Differs => '≠',
            Sign::Equal => '=',
            Sign::Bin => '×',
            Sign::Nothing => '·',
        }
    }
}

/// Why a line is what it is, when its sign alone does not say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    /// Same size and time, other bytes (« Par contenu »).
    ContentDiffers,
    /// A file on one side, a folder of the same name on the other: neither can replace the
    /// other, so the line's way never changes.
    KindDiffers,
    /// A link on one side, a real folder of the same name on the other: the link is never
    /// entered, so nothing says they hold the same; the line's way never changes.
    LinkDiffers,
    /// The folder could not be listed on one side (or the file read for a contents check): it
    /// is compared by its name only, and its way never changes.
    Unreadable,
}

impl Why {
    /// The words the line shows for it, when there are some: « contenu différent » as a tag on
    /// the name, [`UNREADABLE`] for an unreadable line. The mockup gives no words for a file
    /// against a folder.
    pub fn text(self) -> Option<&'static str> {
        match self {
            Why::ContentDiffers => Some("contenu différent"),
            Why::KindDiffers => Some(KIND_DIFFERS),
            Why::LinkDiffers => Some(LINK_DIFFERS),
            Why::Unreadable => Some(UNREADABLE),
        }
    }

    /// Whether a line with this reason keeps its sign whatever is clicked.
    pub fn fixed(self) -> bool {
        matches!(self, Why::KindDiffers | Why::LinkDiffers | Why::Unreadable)
    }
}

/// One side of a line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    /// The name on that side.
    pub name: String,
    /// A folder.
    pub dir: bool,
    /// Size in bytes (0 for a folder: one only one side has is not measured).
    pub size: u64,
    /// Unix time in milliseconds; 0 = unknown.
    pub modified_ms: i64,
    /// A link: what it leads to is not said.
    #[serde(default)]
    pub link: bool,
}

/// One name of the comparison, the left and the right face to face.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    /// The folder the line is in, under the roots: the left side's own names joined by `\`, ""
    /// for the roots. Every folder above a line exists on both sides (the walk enters no
    /// other), and Windows does not mind the case of a name, so the same path serves the right.
    pub folder: String,
    /// The left item; `None` when only the right has the name.
    pub left: Option<Facts>,
    /// The right item; `None` when only the left has the name.
    pub right: Option<Facts>,
    /// What the comparison says, before « Asymétrique » (see [`sign`]) and before any click.
    pub base: Sign,
    /// Why, when the sign does not say it.
    pub why: Option<Why>,
}

impl Line {
    /// Only one side has the name.
    pub fn one_sided(&self) -> bool {
        self.left.is_none() || self.right.is_none()
    }

    /// Whether clicking the sign changes nothing: a file against a folder, an unreadable place.
    pub fn fixed(&self) -> bool {
        self.why.is_some_and(Why::fixed)
    }
}

/// The sign a line starts with: its [`Line::base`], but with « Asymétrique » what only the
/// right has goes to the recycle bin (decision 19).
pub fn sign(line: &Line, asymmetric: bool) -> Sign {
    if asymmetric && line.left.is_none() {
        Sign::Bin
    } else {
        line.base
    }
}

/// The way of `line` after a click on its sign, from `current`; `base` is its starting sign as
/// [`sign`] gives it. A line on both sides turns as the mockup does: →, ←, nothing, and ≠ goes
/// to → first. A line on one side only turns between its starting sign and nothing: the other
/// way would copy from a side that has nothing (× is such a line). = never changes, nor a line
/// that is [`Line::fixed`].
pub fn next_way(line: &Line, base: Sign, current: Sign) -> Sign {
    if line.fixed() || base == Sign::Equal {
        return current;
    }
    if line.one_sided() {
        return if current == base { Sign::Nothing } else { base };
    }
    match current {
        Sign::Right => Sign::Left,
        Sign::Left => Sign::Nothing,
        Sign::Nothing | Sign::Differs => Sign::Right,
        other => other,
    }
}

/// With « Asymétrique » the left does not change: a line whose way is ← is held, drawn dimmed
/// and not counted.
pub fn held(way: Sign, asymmetric: bool) -> bool {
    asymmetric && way == Sign::Left
}

/// Which lines the list shows. Filters act on a line's starting sign: they show or hide, they
/// never change what will be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Filters {
    /// `→`.
    pub right: bool,
    /// `←`.
    pub left: bool,
    /// `≠`.
    pub differs: bool,
    /// `=`.
    pub equal: bool,
    /// `×`.
    pub bin: bool,
    /// « Des deux côtés ».
    pub both_sides: bool,
    /// « D'un seul côté ».
    pub one_side: bool,
}

impl Default for Filters {
    /// As the mockup opens: everything but the equal lines.
    fn default() -> Self {
        Filters {
            right: true,
            left: true,
            differs: true,
            equal: false,
            bin: true,
            both_sides: true,
            one_side: true,
        }
    }
}

impl Filters {
    /// Whether a line shows: `base` is its starting sign as [`sign`] gives it (so that × lines
    /// follow the × filter), `one_sided` as [`Line::one_sided`].
    pub fn shows(&self, base: Sign, one_sided: bool) -> bool {
        let by_sign = match base {
            Sign::Right => self.right,
            Sign::Left => self.left,
            Sign::Differs => self.differs,
            Sign::Equal => self.equal,
            Sign::Bin => self.bin,
            Sign::Nothing => true,
        };
        by_sign
            && if one_sided {
                self.one_side
            } else {
                self.both_sides
            }
    }
}

/// What the chosen ways add up to, for the bilan ([`Tally::text`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Copies to the right, and the bytes of their left items.
    pub to_right: u64,
    /// See [`Tally::to_right`].
    pub to_right_bytes: u64,
    /// Copies to the left (held ones left out), and the bytes of their right items.
    pub to_left: u64,
    /// See [`Tally::to_left`].
    pub to_left_bytes: u64,
    /// Items sent to the recycle bin on the right, and their bytes.
    pub bins: u64,
    /// See [`Tally::bins`].
    pub bin_bytes: u64,
    /// ≠ lines with no way chosen yet (fixed ones left out: a click would not give them one).
    pub to_choose: u64,
    /// « Asymétrique » was on.
    pub asymmetric: bool,
}

impl Tally {
    /// An empty tally.
    pub fn new(asymmetric: bool) -> Self {
        Tally {
            asymmetric,
            ..Tally::default()
        }
    }

    /// Counts one line whose way is `way`. A copy from a side that lacks the item (→ chosen on
    /// a line only the right has) copies nothing and is not counted.
    pub fn add(&mut self, line: &Line, way: Sign) {
        match way {
            Sign::Right => {
                if let Some(l) = &line.left {
                    self.to_right += 1;
                    self.to_right_bytes += l.size;
                }
            }
            Sign::Left if !held(way, self.asymmetric) => {
                if let Some(r) = &line.right {
                    self.to_left += 1;
                    self.to_left_bytes += r.size;
                }
            }
            Sign::Bin => {
                if let Some(r) = &line.right {
                    self.bins += 1;
                    self.bin_bytes += r.size;
                }
            }
            Sign::Differs if !line.fixed() => self.to_choose += 1,
            _ => {}
        }
    }

    /// The bilan under the list, as the mockup writes it: « 4 copies vers la droite (12,4 Mo),
    /// 1 vers la gauche (220 Ko). 2 à la corbeille, à droite (3,1 Mo). 3 à choisir (≠) : un
    /// clic donne un sens. », then « Rien n’est supprimé. » when « Asymétrique » is off.
    pub fn text(&self) -> String {
        let mut out = if self.to_right == 0 {
            "aucune copie vers la droite".to_string()
        } else {
            format!(
                "{} {} vers la droite ({})",
                count_fr(self.to_right),
                if self.to_right > 1 { "copies" } else { "copie" },
                size_fr(self.to_right_bytes)
            )
        };
        out.push_str(", ");
        if self.to_left > 0 {
            out.push_str(&format!(
                "{} vers la gauche ({})",
                count_fr(self.to_left),
                size_fr(self.to_left_bytes)
            ));
        } else if self.asymmetric {
            out.push_str("aucune vers la gauche (asymétrique)");
        } else {
            out.push_str("aucune vers la gauche");
        }
        out.push('.');
        if self.bins > 0 {
            out.push_str(&format!(
                " {} à la corbeille, à droite ({}).",
                count_fr(self.bins),
                size_fr(self.bin_bytes)
            ));
        }
        if self.to_choose > 0 {
            out.push_str(&format!(
                " {} à choisir (≠) : un clic donne un sens.",
                count_fr(self.to_choose)
            ));
        }
        if !self.asymmetric {
            out.push_str(" Rien n’est supprimé.");
        }
        out
    }
}

/// The tally of `lines`, each with its way (the chosen one, or [`sign`] when none was chosen).
pub fn tally<'a>(lines: impl IntoIterator<Item = (&'a Line, Sign)>, asymmetric: bool) -> Tally {
    let mut t = Tally::new(asymmetric);
    for (line, way) in lines {
        t.add(line, way);
    }
    t
}

/// The alert line when a field of « Comparer les dossiers » is left empty.
pub const TWO_FOLDERS_TYPED: &str = "Indiquez les deux dossiers à comparer.";

/// What the window says while the walk runs: « Comparaison… 1 240 fichiers lus ».
pub fn busy_text(seen: u64) -> String {
    if seen <= 1 {
        format!("Comparaison… {} fichier lu", count_fr(seen))
    } else {
        format!("Comparaison… {} fichiers lus", count_fr(seen))
    }
}

/// A folder that could not be listed, or a pair of files that could not be read for a contents
/// check (`side` is then `None` and `path` the left file's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable {
    /// The side whose listing failed.
    pub side: Option<Side>,
    /// The path under that side's root.
    pub path: String,
    /// The system's message.
    pub error: String,
}

/// What a walk did.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// Lines given out.
    pub lines: u64,
    /// Some line is not [`Sign::Equal`] (as far as the walk got).
    pub differs: bool,
    /// Listings asked for (each side's folder counts once).
    pub folders_listed: u64,
    /// Items in those listings, both sides: the count « Comparaison… 1 240 fichiers lus » shows.
    pub items_seen: u64,
    /// Pairs of files read for a contents check.
    pub files_read: u64,
    /// The first [`MAX_REPORTED`] places that could not be read.
    pub unreadable: Vec<Unreadable>,
    /// How many places could not be read in all.
    pub unreadable_count: usize,
    /// Pairs of same-named folders where one or both are links, not entered.
    pub links_not_entered: usize,
    /// Pairs of folders not entered for being deeper than [`Options::max_depth`].
    pub too_deep: usize,
    /// The most subfolder names waiting to be walked at one time: the walk's memory.
    pub peak_pending: usize,
    /// The walk was cancelled: what it found before that is true, but it did not see everything.
    pub cancelled: bool,
    /// Pairs of folders found and not walked because of that cancel.
    pub left_out: usize,
}

impl Outcome {
    /// Everything was walked and read: no cancel, no unreadable place, no folder left out for
    /// its depth.
    pub fn complete(&self) -> bool {
        !self.cancelled && self.unreadable_count == 0 && self.too_deep == 0
    }

    fn unreadable(&mut self, side: Option<Side>, path: &str, error: std::io::Error) {
        self.unreadable_count += 1;
        if self.unreadable.len() < MAX_REPORTED {
            self.unreadable.push(Unreadable {
                side,
                path: path.to_string(),
                error: error.to_string(),
            });
        }
    }
}

/// A subfolder that both sides have, to be walked: its two items, for its line if it turns out
/// unreadable.
struct Child {
    left: Facts,
    right: Facts,
}

/// A pair of folders being walked.
struct Frame {
    left: String,
    right: String,
    pending: Vec<Child>,
}

/// Why a pair of folders gave no frame.
enum Stop {
    Cancelled,
    Unreadable,
}

fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}\\{name}")
    }
}

/// Walks the two trees of `source` from their roots, giving every name to `found` as one
/// [`Line`], equal ones too (the window has an « Identiques » filter). A folder both sides have
/// and that is entered is not a line: it is the [`Line::folder`] of the lines inside it, and a
/// folder's lines come one after the other, by name ([`pair_order`], both sides interleaved),
/// before those of its subfolders, which are walked by name too (but for an
/// unreadable subfolder's line, which comes when the walk tries to enter it). An unreadable
/// root gives no line: [`Outcome::unreadable`] says it. `cancelled` is asked before every
/// listing and every file read.
pub fn walk(
    source: &mut dyn TreeSource,
    opts: &Options,
    cancelled: &dyn Fn() -> bool,
    found: &mut dyn FnMut(Line),
) -> Outcome {
    let mut out = Outcome::default();
    let mut emit = |out: &mut Outcome, line: Line| {
        out.lines += 1;
        if line.base != Sign::Equal {
            out.differs = true;
        }
        found(line);
    };
    let mut stack: Vec<Frame> = Vec::new();
    let mut pending_now = 0usize;
    if let Ok(root) = level(
        source,
        opts,
        cancelled,
        String::new(),
        String::new(),
        &mut out,
        &mut emit,
    ) {
        pending_now += root.pending.len();
        out.peak_pending = pending_now;
        stack.push(root);
    }
    loop {
        let depth = stack.len();
        let Some(top) = stack.last_mut() else { break };
        // (after a cancel the folders on the way down are dropped: what was given out is true)
        let next = if out.cancelled {
            None
        } else {
            top.pending.pop()
        };
        let Some(child) = next else {
            let done = stack.pop().expect("the top frame is there");
            pending_now -= done.pending.len();
            if out.cancelled {
                out.left_out += done.pending.len();
            }
            continue;
        };
        pending_now -= 1;
        if depth > opts.max_depth {
            out.too_deep += 1;
            continue;
        }
        let folder = top.left.clone();
        let (left, right) = (
            join(&top.left, &child.left.name),
            join(&top.right, &child.right.name),
        );
        match level(source, opts, cancelled, left, right, &mut out, &mut emit) {
            Ok(frame) => {
                pending_now += frame.pending.len();
                out.peak_pending = out.peak_pending.max(pending_now);
                stack.push(frame);
            }
            Err(Stop::Unreadable) => {
                let line = Line {
                    folder,
                    left: Some(child.left),
                    right: Some(child.right),
                    base: Sign::Differs,
                    why: Some(Why::Unreadable),
                };
                emit(&mut out, line);
            }
            Err(Stop::Cancelled) => {}
        }
    }
    out
}

/// One side's listing of `rel`, or `None` (noted in `out`) when it cannot be read.
fn list_side(
    source: &mut dyn TreeSource,
    side: Side,
    rel: &str,
    out: &mut Outcome,
) -> Option<Vec<TreeItem>> {
    out.folders_listed += 1;
    match source.list(side, rel) {
        Ok(items) => {
            out.items_seen += items.len() as u64;
            Some(items)
        }
        Err(e) => {
            out.unreadable(Some(side), rel, e);
            None
        }
    }
}

/// The line of two same-named items, or of one item only one side has.
fn pair_line(
    folder: &str,
    l: Option<&TreeItem>,
    r: Option<&TreeItem>,
    checks: &ContentChecks,
    ignore_date: bool,
) -> Line {
    let (base, why) = match (l, r) {
        (Some(_), None) => (Sign::Right, None),
        (None, Some(_)) => (Sign::Left, None),
        (Some(l), Some(r)) => {
            let check = checks.get(&l.name);
            match mark(&l.item(), &r.item(), check, ignore_date) {
                None => (Sign::Equal, None),
                Some(Mark::Newer) => (Sign::Right, None),
                Some(Mark::Older) => (Sign::Left, None),
                Some(Mark::Differs) => (Sign::Differs, None),
                Some(Mark::KindDiffers) => (Sign::Differs, Some(Why::KindDiffers)),
                Some(Mark::ContentDiffers) => (Sign::Differs, Some(Why::ContentDiffers)),
            }
        }
        (None, None) => unreachable!("a line has a side"),
    };
    Line {
        folder: folder.to_string(),
        left: l.map(TreeItem::facts),
        right: r.map(TreeItem::facts),
        base,
        why,
    }
}

/// The order of a folder's lines (decision 142): the panes' order by name, both sides' names
/// interleaved as Total Commander does. Folders first, as in the panes; a name that is a
/// folder on one side only counts as a folder. Then [`natural_cmp`] on the name, the left
/// side's when it has one: the two names of a pair differ only by case, which it does not
/// tell apart but for a tie.
fn pair_order(a: Pair<'_>, b: Pair<'_>) -> std::cmp::Ordering {
    fn dir(p: Pair<'_>) -> bool {
        p.0.is_some_and(|t| t.dir) || p.1.is_some_and(|t| t.dir)
    }
    fn name(p: Pair<'_>) -> &str {
        &p.0.or(p.1).expect("a line has a side").name
    }
    dir(b)
        .cmp(&dir(a))
        .then_with(|| natural_cmp(name(a), name(b)))
}

/// A name's two items in one folder, either side missing.
type Pair<'a> = (Option<&'a TreeItem>, Option<&'a TreeItem>);

/// Compares one pair of folders: each of their names goes to `emit` as a line, but for the
/// subfolders both have (links left out), which are what the returned frame has still to walk.
fn level(
    source: &mut dyn TreeSource,
    opts: &Options,
    cancelled: &dyn Fn() -> bool,
    left_rel: String,
    right_rel: String,
    out: &mut Outcome,
    emit: &mut dyn FnMut(&mut Outcome, Line),
) -> Result<Frame, Stop> {
    if cancelled() {
        out.cancelled = true;
        return Err(Stop::Cancelled);
    }
    // (a source may give up while it reads: then the walk stops, nothing is unreadable)
    let stopped = |out: &mut Outcome| {
        if cancelled() {
            out.cancelled = true;
            Stop::Cancelled
        } else {
            Stop::Unreadable
        }
    };
    let Some(mut l) = list_side(source, Side::Left, &left_rel, out) else {
        return Err(stopped(out));
    };
    let Some(mut r) = list_side(source, Side::Right, &right_rel, out) else {
        return Err(stopped(out));
    };
    if let Err(e) = source.dates(&left_rel, &mut l, &right_rel, &mut r) {
        if !cancelled() {
            out.unreadable(None, &left_rel, e);
        }
        return Err(stopped(out));
    }
    let mut checks = ContentChecks::new();
    // keys of the pairs whose contents could not be read
    let mut failed: Vec<String> = Vec::new();
    if opts.contents {
        let (li, ri): (Vec<Item>, Vec<Item>) = (
            l.iter().map(TreeItem::item).collect(),
            r.iter().map(TreeItem::item).collect(),
        );
        let links = |items: &[TreeItem]| -> HashSet<String> {
            let links = items.iter().filter(|t| opts.file_links && t.link);
            links.map(|t| t.name.clone()).collect()
        };
        let (on_left, on_right) = (links(&l), links(&r));
        for pair in content_pairs(&li, &ri, &ContentChecks::new(), opts.ignore_date) {
            if cancelled() {
                out.cancelled = true;
                break;
            }
            if on_left.contains(&pair.left_name) || on_right.contains(&pair.right_name) {
                continue;
            }
            let left = join(&left_rel, &pair.left_name);
            match source.same_content(&left, &join(&right_rel, &pair.right_name), &pair) {
                Ok(Some(same)) => {
                    out.files_read += 1;
                    checks.insert(pair.key.clone(), pair.checked(same));
                }
                Ok(None) => {
                    out.cancelled = true;
                    break;
                }
                Err(e) => {
                    out.unreadable(None, &left, e);
                    failed.push(pair.key);
                }
            }
        }
    }
    let mut frame = Frame {
        pending: Vec::new(),
        left: left_rel,
        right: right_rel,
    };
    let of = |items: &[TreeItem]| items.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    let met = meet(&of(&l), &of(&r));
    let mut matched = vec![false; r.len()];
    let mut pairs: Vec<Pair<'_>> = l
        .iter()
        .zip(met)
        .map(|(t, met)| {
            let other = met.map(|i| {
                matched[i] = true;
                &r[i]
            });
            (Some(t), other)
        })
        .collect();
    pairs.extend(
        r.iter()
            .zip(&matched)
            .filter(|(_, m)| !**m)
            .map(|(t, _)| (None, Some(t))),
    );
    // decision 142: both sides' names interleaved in the panes' order by name
    pairs.sort_by(|a, b| pair_order(*a, *b));
    for (left, right) in pairs {
        match (left, right) {
            (Some(t), Some(o)) if t.dir && o.dir => {
                if !opts.subfolders {
                    continue;
                }
                if t.link || o.link {
                    out.links_not_entered += 1;
                    let one_sided = t.link != o.link;
                    let line = Line {
                        folder: frame.left.clone(),
                        left: Some(t.facts()),
                        right: Some(o.facts()),
                        base: if one_sided {
                            Sign::Differs
                        } else {
                            Sign::Equal
                        },
                        why: one_sided.then_some(Why::LinkDiffers),
                    };
                    emit(out, line);
                } else {
                    frame.pending.push(Child {
                        left: t.facts(),
                        right: o.facts(),
                    });
                }
            }
            (Some(t), Some(o)) if opts.file_links && t.link && o.link => {
                out.links_not_entered += 1;
            }
            (Some(t), Some(o)) if opts.file_links && (t.link || o.link) => {
                let line = Line {
                    folder: frame.left.clone(),
                    left: Some(t.facts()),
                    right: Some(o.facts()),
                    base: Sign::Differs,
                    why: Some(Why::LinkDiffers),
                };
                emit(out, line);
            }
            _ => {
                let mut line = pair_line(&frame.left, left, right, &checks, opts.ignore_date);
                if left.is_some_and(|t| failed.contains(&t.name)) {
                    line.base = Sign::Differs;
                    line.why = Some(Why::Unreadable);
                }
                emit(out, line);
            }
        }
    }
    // (walked by name, as their lines would come: `walk` takes them from the end)
    frame.pending.reverse();
    Ok(frame)
}

#[cfg(test)]
#[path = "compare_tests.rs"]
mod tests;
