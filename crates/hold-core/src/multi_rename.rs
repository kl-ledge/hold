// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-core/src/rename.rs at 00303a5 (`plan`, `Step` and the checks), adapted for Hold.

//! The multi-rename (Ctrl M, lot 8): the new name of each entry from Total Commander's masks,
//! a search and replace, a case and a counter, and why a name is refused, line by line. One
//! refusal and nothing is renamed (spec lot 8, decision 10). Plain computation: the listing
//! the state already holds gives the names, nothing here reads the disk.
//!
//! [`plan`] orders the renames so that names can be swapped (`a` → `b`, `b` → `a`) through
//! temporary names; the engine carries the plan out and puts everything back if Windows
//! refuses one of them on the way.

use std::collections::{HashMap, HashSet};

use regex::{NoExpand, Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::format::LocalOffset;
use crate::messages::count_fr;
use crate::ops::names;

/// The longest name Windows takes, in UTF-16 units.
pub const MAX_NAME_UNITS: usize = 255;

/// The most digits the counter is padded to.
pub const MAX_DIGITS: u8 = 20;

/// « Casse »: what the case of the new names becomes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Casing {
    /// « Ne rien changer ».
    #[default]
    Same,
    /// « minuscules ».
    Lower,
    /// « MAJUSCULES ».
    Upper,
    /// « Première lettre en majuscule »: the first letter in capitals, the others in small.
    First,
}

/// What the window's fields say, as the view sends them at each key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RenameMask {
    /// The mask of the name: `[N]` when the window opens.
    pub name: String,
    /// The mask of the extension: `[E]` when the window opens.
    pub ext: String,
    /// « Chercher »; empty: nothing is replaced.
    pub find: String,
    /// « Remplacer par ».
    pub replace: String,
    /// « Majuscules et minuscules différentes ».
    pub case_sensitive: bool,
    /// « Expression régulière »: `find` is one, and `$1` in `replace` its first group.
    pub regex: bool,
    /// « Casse ».
    pub casing: Casing,
    /// The counter's first value (`[C]`).
    pub start: i64,
    /// What the counter adds from one entry to the next.
    pub step: i64,
    /// How many digits the counter takes at least, zeros in front.
    pub digits: u8,
}

impl Default for RenameMask {
    fn default() -> Self {
        Self {
            name: "[N]".to_string(),
            ext: "[E]".to_string(),
            find: String::new(),
            replace: String::new(),
            case_sensitive: false,
            regex: false,
            casing: Casing::Same,
            start: 1,
            step: 1,
            digits: 1,
        }
    }
}

/// An entry to rename, as the listing has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameItem {
    /// Its name.
    pub name: String,
    /// Its folder under the one the window is on, for the files of a flat view (`2025\\Énergie`);
    /// `""` for an entry right in it.
    pub folder: String,
    /// A folder: its name has no extension.
    pub is_dir: bool,
    /// Its last write, in milliseconds since 1970 (0 = unknown), for `[A]`, `[M]`, `[J]`.
    pub modified_ms: i64,
}

/// `name` in the folder of `item`, from the one the window is on: `2025\\Énergie\\a.pdf`, or
/// `a.pdf` alone for an entry right in it.
pub fn under(item: &RenameItem, name: &str) -> String {
    joined(&item.folder, name)
}

/// `name` in `folder`, `""` for the one the window is on.
fn joined(folder: &str, name: &str) -> String {
    match folder {
        "" => name.to_string(),
        folder => format!("{folder}\\{name}"),
    }
}

/// What the names are computed in.
pub struct Place<'a> {
    /// The name of the folder the entries are in (`[P]`); empty at a drive's root.
    pub parent: &'a str,
    /// The names of the folder's other entries, outside the renaming: a new name cannot be one.
    /// Those of its subfolders, for the files of a flat view, as [`under`] writes them.
    pub others: &'a [String],
    /// The time zone of the dates.
    pub tz: &'a dyn LocalOffset,
}

/// Why a new name is refused, on its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Nothing left of the name.
    Empty,
    /// A character Windows refuses in a name: the first one.
    Forbidden(char),
    /// A last character that is a dot or a space.
    Trailing,
    /// `CON`, `NUL`, `COM1`…
    Reserved,
    /// Two new names are the same, without case.
    Duplicate,
    /// An entry of the folder outside the renaming has this name, without case.
    Exists,
    /// More than [`MAX_NAME_UNITS`] UTF-16 units.
    TooLong,
    /// « Chercher » is not a regular expression: what the regex crate says.
    BadRegex(String),
}

impl Refusal {
    /// The words on the line (spec lot 8, « Les refus, ligne à ligne »).
    pub fn text(&self) -> String {
        match self {
            Refusal::Empty => "Le nom serait vide.".to_string(),
            Refusal::Forbidden(c) => format!(
                "Windows refuse le caractère « {} » dans un nom.",
                shown_char(*c)
            ),
            Refusal::Trailing => {
                "Windows refuse un nom qui finit par un point ou une espace.".to_string()
            }
            Refusal::Reserved => "Windows réserve ce nom (CON, PRN, AUX, NUL, COM1…).".to_string(),
            Refusal::Duplicate => "Un autre fichier recevrait ce nom.".to_string(),
            Refusal::Exists => "Ce nom existe déjà dans le dossier.".to_string(),
            Refusal::TooLong => "Le nom dépasse 255 caractères.".to_string(),
            Refusal::BadRegex(why) => format!("Expression régulière invalide : {why}"),
        }
    }
}

/// A character as a refusal writes it: a control character, which shows as nothing, by its
/// number.
fn shown_char(c: char) -> String {
    match c.is_control() {
        true => format!("U+{:04X}", c as u32),
        false => c.to_string(),
    }
}

/// One line of the list: the old name, the new one, and why it is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// The name now.
    pub from: String,
    /// The name it would take.
    pub to: String,
    /// Why it would not.
    pub refusal: Option<Refusal>,
}

impl Line {
    /// The name changes.
    pub fn changes(&self) -> bool {
        self.from != self.to
    }
}

/// The new names of `items`, in their order, with their refusals.
pub fn compute(items: &[RenameItem], mask: &RenameMask, place: &Place) -> Vec<Line> {
    let find = finder(mask);
    let name_mask = parse(&mask.name);
    let ext_mask = parse(&mask.ext);
    let mut lines: Vec<Line> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let counter = mask
                .start
                .saturating_add(mask.step.saturating_mul(i as i64));
            let facts = Facts::of(item, counter, mask.digits, place);
            let name = fill(&name_mask, &facts);
            let ext = fill(&ext_mask, &facts);
            let mut to = match ext.is_empty() {
                true => name,
                false => format!("{name}.{ext}"),
            };
            let mut refusal = None;
            match &find {
                Some(Ok(re)) => {
                    to = match mask.regex {
                        true => re.replace_all(&to, mask.replace.as_str()).into_owned(),
                        false => re.replace_all(&to, NoExpand(&mask.replace)).into_owned(),
                    };
                }
                Some(Err(why)) => refusal = Some(Refusal::BadRegex(why.clone())),
                None => {}
            }
            to = cased(&to, mask.casing);
            Line {
                from: item.name.clone(),
                to,
                refusal,
            }
        })
        .collect();
    let folders: Vec<&str> = items.iter().map(|i| i.folder.as_str()).collect();
    settle(&mut lines, &folders, place.others);
    lines
}

/// The lines of names given one by one, `(old, new)`, in their order, refused as a rule's are;
/// `others`: the folder's other entries.
pub fn given(pairs: &[(String, String)], others: &[String]) -> Vec<Line> {
    let mut lines: Vec<Line> = (pairs.iter())
        .map(|(from, to)| Line {
            from: from.clone(),
            to: to.clone(),
            refusal: None,
        })
        .collect();
    settle(&mut lines, &vec![""; pairs.len()], others);
    lines
}

/// Refuses the names Windows does not take, those two lines would take, and those `others` have.
/// Each line is in its folder of `folders`: two folders may well have the same names.
/// A line that does not change is never refused, but its name is taken: WSL can hold names Windows
/// does not take, and twins by case.
fn settle(lines: &mut [Line], folders: &[&str], others: &[String]) {
    let mut count: HashMap<String, usize> = HashMap::new();
    for (l, folder) in lines.iter().zip(folders) {
        *count
            .entry(joined(folder, &l.to).to_lowercase())
            .or_default() += 1;
    }
    // (with their case: a twin by case is not the entry renamed)
    let ours: HashSet<String> = (lines.iter().zip(folders))
        .map(|(l, folder)| joined(folder, &l.from))
        .collect();
    let others: HashSet<String> = (others.iter())
        .filter(|n| !ours.contains(n.as_str()))
        .map(|n| n.to_lowercase())
        .collect();
    for (l, folder) in lines.iter_mut().zip(folders) {
        if l.refusal.is_some() || !l.changes() {
            continue;
        }
        let key = joined(folder, &l.to).to_lowercase();
        l.refusal = check(&l.to).err().or_else(|| {
            if count.get(&key).copied().unwrap_or(0) > 1 {
                Some(Refusal::Duplicate)
            } else {
                others.contains(&key).then_some(Refusal::Exists)
            }
        });
    }
}

/// What is wrong with one new name on its own, Windows' rules.
fn check(name: &str) -> Result<(), Refusal> {
    if name.trim().is_empty() {
        return Err(Refusal::Empty);
    }
    if let Some(c) = name
        .chars()
        .find(|c| names::FORBIDDEN.contains(c) || c.is_control())
    {
        return Err(Refusal::Forbidden(c));
    }
    if name.ends_with(['.', ' ']) {
        return Err(Refusal::Trailing);
    }
    if names::is_reserved(name) {
        return Err(Refusal::Reserved);
    }
    if name.encode_utf16().count() > MAX_NAME_UNITS {
        return Err(Refusal::TooLong);
    }
    Ok(())
}

/// « Chercher » made once for all the entries; `None` when it is empty.
fn finder(mask: &RenameMask) -> Option<Result<Regex, String>> {
    if mask.find.is_empty() {
        return None;
    }
    let pattern = match mask.regex {
        true => mask.find.clone(),
        false => regex::escape(&mask.find),
    };
    let built = RegexBuilder::new(&pattern)
        .case_insensitive(!mask.case_sensitive)
        .build()
        .map_err(|e| regex_error(&e));
    Some(built)
}

/// The last line of what the regex crate says, the one that names the fault.
fn regex_error(e: &regex::Error) -> String {
    let text = e.to_string();
    let last = text.lines().rev().find(|l| !l.trim().is_empty());
    last.unwrap_or("")
        .trim()
        .trim_start_matches("error: ")
        .to_string()
}

/// `name` in the case asked for.
fn cased(name: &str, casing: Casing) -> String {
    match casing {
        Casing::Same => name.to_string(),
        Casing::Lower => name.to_lowercase(),
        Casing::Upper => name.to_uppercase(),
        Casing::First => {
            let mut chars = name.chars();
            match chars.next() {
                Some(c) => c
                    .to_uppercase()
                    .chain(chars.as_str().to_lowercase().chars())
                    .collect(),
                None => String::new(),
            }
        }
    }
}

/// A part of a mask.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    /// Written as it is.
    Text(String),
    /// `[N…]`: the name without its extension, or some of its characters.
    Name(Range),
    /// `[E…]`: the extension without its dot, or some of its characters.
    Ext(Range),
    /// `[C]`.
    Counter,
    /// `[P]`.
    Parent,
    /// `[A]`, `[Y]`.
    Year,
    /// `[M]`.
    Month,
    /// `[J]`, `[D]`.
    Day,
}

/// The characters `[N…]` and `[E…]` take, Total Commander's way, counted from 1; a negative
/// place counts from the end (`-1` is the last character).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Range {
    /// `[N]`: all of them.
    All,
    /// `[N3]`: one.
    One(i64),
    /// `[N2-5]`, `[N2-]` (to the end: `None`).
    Span(i64, Option<i64>),
    /// `[N2,5]`: five from the second.
    Count(i64, i64),
}

impl Range {
    /// Reads what follows `N` or `E` in a mask; `None` when it is not a range.
    fn read(text: &str) -> Option<Self> {
        if text.is_empty() {
            return Some(Range::All);
        }
        if let Some((from, len)) = text.split_once(',') {
            return Some(Range::Count(from.parse().ok()?, len.parse().ok()?));
        }
        // the dash after the first number (a first number can be negative itself)
        let (sign, rest) = match text.strip_prefix('-') {
            Some(rest) => (-1, rest),
            None => (1, text),
        };
        match rest.find('-') {
            None => Some(Range::One(sign * rest.parse::<i64>().ok()?)),
            Some(at) => {
                let from = sign * rest[..at].parse::<i64>().ok()?;
                let to = &rest[at + 1..];
                let to = match to.is_empty() {
                    true => None,
                    false => Some(to.parse().ok()?),
                };
                Some(Range::Span(from, to))
            }
        }
    }

    /// The characters of `text` it takes.
    fn take(self, text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let len = chars.len() as i64;
        // a place from 1, or from the end, as an index from 0
        let at = |n: i64| if n < 0 { len + n } else { n - 1 };
        let (from, to) = match self {
            Range::All => return text.to_string(),
            Range::One(n) => (at(n), at(n) + 1),
            Range::Span(a, b) => (at(a), b.map_or(len, |b| at(b) + 1)),
            Range::Count(a, n) => (at(a), at(a).saturating_add(n.max(0))),
        };
        let (from, to) = (from.clamp(0, len), to.clamp(0, len));
        match from < to {
            true => chars[from as usize..to as usize].iter().collect(),
            false => String::new(),
        }
    }
}

/// Reads a mask into its parts. `[[` and `]]` write a bracket; what is between brackets and is
/// no mask is written as it is, so that a typo shows in the new names.
fn parse(mask: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut rest = mask;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("[[") {
            text.push('[');
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("]]") {
            text.push(']');
            rest = after;
            continue;
        }
        if c == '['
            && let Some(close) = rest.find(']')
            && let Some(part) = token(&rest[1..close])
        {
            if !text.is_empty() {
                parts.push(Part::Text(std::mem::take(&mut text)));
            }
            parts.push(part);
            rest = &rest[close + 1..];
            continue;
        }
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    if !text.is_empty() {
        parts.push(Part::Text(text));
    }
    parts
}

/// The mask between `[` and `]`, without case as Total Commander reads them.
fn token(inner: &str) -> Option<Part> {
    let mut chars = inner.chars();
    let first = chars.next()?.to_ascii_uppercase();
    let rest = chars.as_str();
    match (first, rest.is_empty()) {
        ('N', _) => Range::read(rest).map(Part::Name),
        ('E', _) => Range::read(rest).map(Part::Ext),
        ('C', true) => Some(Part::Counter),
        ('P', true) => Some(Part::Parent),
        ('A' | 'Y', true) => Some(Part::Year),
        ('M', true) => Some(Part::Month),
        ('J' | 'D', true) => Some(Part::Day),
        _ => None,
    }
}

/// What the masks of one entry are filled with.
struct Facts<'a> {
    stem: &'a str,
    ext: &'a str,
    counter: String,
    parent: &'a str,
    date: Option<(i64, u32, u32)>,
}

impl<'a> Facts<'a> {
    fn of(item: &'a RenameItem, counter: i64, digits: u8, place: &Place<'a>) -> Self {
        let (stem, ext) = names::stem_and_ext(&item.name, item.is_dir);
        let width = usize::from(digits.clamp(1, MAX_DIGITS));
        let counter = match counter < 0 {
            true => format!("-{:0width$}", counter.unsigned_abs()),
            false => format!("{counter:0width$}"),
        };
        let date = (item.modified_ms != 0).then(|| local_date(item.modified_ms, place.tz));
        Self {
            stem,
            ext: ext.strip_prefix('.').unwrap_or(ext),
            counter,
            parent: match item.folder.as_str() {
                "" => place.parent,
                folder => crate::entry::shown_name(folder),
            },
            date,
        }
    }
}

/// The local day of `unix_ms`: year, month, day.
fn local_date(unix_ms: i64, tz: &dyn LocalOffset) -> (i64, u32, u32) {
    let local = unix_ms.saturating_add(i64::from(tz.offset_seconds(unix_ms)) * 1000);
    crate::format::civil_from_days(local.div_euclid(1000).div_euclid(86_400))
}

/// A mask filled for one entry.
fn fill(parts: &[Part], facts: &Facts) -> String {
    let mut out = String::new();
    for part in parts {
        match part {
            Part::Text(t) => out.push_str(t),
            Part::Name(r) => out.push_str(&r.take(facts.stem)),
            Part::Ext(r) => out.push_str(&r.take(facts.ext)),
            Part::Counter => out.push_str(&facts.counter),
            Part::Parent => out.push_str(facts.parent),
            Part::Year => {
                if let Some((y, _, _)) = facts.date {
                    out.push_str(&format!("{y:04}"));
                }
            }
            Part::Month => {
                if let Some((_, m, _)) = facts.date {
                    out.push_str(&format!("{m:02}"));
                }
            }
            Part::Day => {
                if let Some((_, _, d)) = facts.date {
                    out.push_str(&format!("{d:02}"));
                }
            }
        }
    }
    out
}

/// How many lines are refused.
pub fn refused(lines: &[Line]) -> usize {
    lines.iter().filter(|l| l.refusal.is_some()).count()
}

/// `1 fichier`, `3 fichiers`, `1 248 fichiers`.
fn files(n: usize) -> String {
    let noun = if n <= 1 { "fichier" } else { "fichiers" };
    format!("{} {noun}", count_fr(n as u64))
}

/// The window's title: `Renommer 6 fichiers`.
pub fn title(count: usize) -> String {
    format!("Renommer {}", files(count))
}

/// The main button: `Renommer 5 fichiers`, the names that change.
pub fn button(lines: &[Line]) -> String {
    format!(
        "Renommer {}",
        files(lines.iter().filter(|l| l.changes()).count())
    )
}

/// The line at the bottom of the window.
pub fn summary(lines: &[Line]) -> String {
    let bad = refused(lines);
    if bad > 0 {
        let (noun, adj) = match bad {
            1 => ("nom", "refusé"),
            _ => ("noms", "refusés"),
        };
        let bad = count_fr(bad as u64);
        return format!("{bad} {noun} {adj} : rien ne sera renommé tant qu’il en reste.");
    }
    let changing = lines.iter().filter(|l| l.changes()).count();
    let same = lines.len() - changing;
    if changing == 0 {
        return "Aucun nom ne change.".to_string();
    }
    let verb = match changing {
        1 => "changera",
        _ => "changeront",
    };
    let kept = match same {
        0 => String::new(),
        1 => ", 1 garde le sien".to_string(),
        n => format!(", {} gardent le leur", count_fr(n as u64)),
    };
    format!(
        "{} {verb} de nom{kept}. Ctrl Z défait le tout.",
        files(changing)
    )
}

/// What Windows said when it refused a rename on the way, for the alert line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopped {
    /// Open in another program (`ERROR_SHARING_VIOLATION`, `ERROR_LOCK_VIOLATION`).
    InUse,
    /// `ERROR_ACCESS_DENIED`.
    Denied,
    /// Another refusal: Windows' own message.
    Other(String),
}

/// The alert line once Windows refused to rename `name` and everything was put back.
pub fn stopped(name: &str, why: &Stopped) -> String {
    match why {
        Stopped::InUse => {
            format!("« {name} » est ouvert dans un autre programme : rien n’est renommé.")
        }
        Stopped::Denied => format!("Windows refuse l’accès à « {name} » : rien n’est renommé."),
        Stopped::Other(message) => {
            let message = message.trim().trim_end_matches('.');
            format!("« {name} » : {message}. Rien n’est renommé.")
        }
    }
}

/// One rename inside a single folder (names only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The name now.
    pub from: String,
    /// The name after.
    pub to: String,
}

/// Turns `(old, new)` pairs into an ordered, swap-safe list of renames. Every pair whose target
/// equals another batch member's current name goes through a temporary name (`tmp(i)`, which must
/// not exist in the folder): first all moves-out, then the plain moves, then all moves-in.
/// Unchanged pairs are skipped; case-only renames go direct.
pub fn plan(pairs: &[(String, String)], tmp: impl Fn(usize) -> String) -> Vec<Step> {
    let changed: Vec<(usize, &(String, String))> = pairs
        .iter()
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .collect();
    let olds: HashSet<String> = changed.iter().map(|(_, (a, _))| a.to_lowercase()).collect();
    // (in WSL, a twin by case can have the very name wanted)
    let exact: HashSet<&str> = changed.iter().map(|(_, (a, _))| a.as_str()).collect();
    let (mut out, mut direct, mut back) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (old, new)) in changed {
        let case_only = old.to_lowercase() == new.to_lowercase();
        if exact.contains(new.as_str()) || (!case_only && olds.contains(&new.to_lowercase())) {
            let t = tmp(i);
            out.push(Step {
                from: old.clone(),
                to: t.clone(),
            });
            back.push(Step {
                from: t,
                to: new.clone(),
            });
        } else {
            direct.push(Step {
                from: old.clone(),
                to: new.clone(),
            });
        }
    }
    out.extend(direct);
    out.extend(back);
    out
}

#[cfg(test)]
#[path = "multi_rename_tests.rs"]
mod tests;
