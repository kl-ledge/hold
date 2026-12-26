//! « Regrouper par » (lot 8): the groups a tab's list is shown in, under headers a click folds.
//! What group an entry falls in ([`GroupKey`]), the groups' order and their labels, and the
//! layout of the rows ([`Grouping`]): headers, then each group's entries in the sort's order.
//!
//! Masked on main until PR 32 (decision 216): a tab is grouped only once the view asks for it
//! ([`Core::group_by`](crate::state::Core::group_by)), or when its session says so.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::entry::Entry;
use crate::format::{LocalOffset, civil_from_days};
use crate::git::FileState;
use crate::tags::{TagColor, TagStore};

/// What a tab's list is grouped by; kept per tab, with the session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GroupBy {
    /// « Rien »: no group (the default).
    #[default]
    None,
    /// « Type »: the folders, then the files by extension.
    Type,
    /// « Date de modification »: today, yesterday, this week, this month, older.
    Date,
    /// « Taille »: the folders, then empty, small, medium and large files.
    Size,
    /// « Étiquette »: by colour, then the untagged.
    Tag,
    /// « État Git »: by state, then the unchanged.
    Git,
}

impl GroupBy {
    /// « Rien ».
    pub fn is_none(&self) -> bool {
        *self == GroupBy::None
    }
}

/// The group an entry falls in. The variants' order, and their values', is the groups' order
/// on screen, whatever the sort's direction (decision 217).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GroupKey {
    /// « Dossiers » (by type, by size).
    Dirs,
    /// « Fichiers PDF »: the files of one extension (lower case, as the entries keep it).
    Ext(Arc<str>),
    /// « Fichiers sans extension ».
    NoExt,
    /// By date: « Aujourd'hui », « Hier », « Cette semaine », « Ce mois-ci », « Plus ancien ».
    Date(DateBand),
    /// By size: « Vide », « Petit (< 1 Mo) », « Moyen (< 100 Mo) », « Gros ».
    Size(SizeBand),
    /// By colour, in the menu's order; the colour's name, as renamed, is the label.
    Tag(TagColor),
    /// « Sans étiquette ».
    Untagged,
    /// By Git state (see [`git_band`]).
    Git(GitBand),
    /// « Sans changement »: clean, or out of the repository's view.
    Clean,
}

/// A date's group, newest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DateBand {
    /// « Aujourd'hui »
    Today,
    /// « Hier »
    Yesterday,
    /// « Cette semaine », from Monday
    ThisWeek,
    /// « Ce mois-ci »
    ThisMonth,
    /// « Plus ancien », and an unknown date
    Older,
}

/// A file size's group, smallest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SizeBand {
    /// « Vide »
    Empty,
    /// « Petit (< 1 Mo) »
    Small,
    /// « Moyen (< 100 Mo) »
    Medium,
    /// « Gros »
    Large,
}

/// A Git state's group: what asks for attention first (decision 217).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GitBand {
    /// « En conflit »
    Conflicted,
    /// « Modifié »
    Modified,
    /// « Ajouté »
    Added,
    /// « Renommé »
    Renamed,
    /// « Supprimé »
    Deleted,
    /// « Nouveau »
    Untracked,
    /// « Ignoré »
    Ignored,
}

/// One mebioctet: « 1 Mo » in Hold's sizes (as the duplicates' minimum, decision 179).
const MB: u64 = 1_048_576;

/// The group of a Git state.
pub fn git_band(state: FileState) -> GitBand {
    match state {
        FileState::Conflicted => GitBand::Conflicted,
        FileState::Modified => GitBand::Modified,
        FileState::Added => GitBand::Added,
        FileState::Renamed => GitBand::Renamed,
        FileState::Deleted => GitBand::Deleted,
        FileState::Untracked => GitBand::Untracked,
        FileState::Ignored => GitBand::Ignored,
    }
}

/// The local day of `unix_ms`, counted from 1970-01-01.
fn local_day(unix_ms: i64, tz: &dyn LocalOffset) -> i64 {
    let local = unix_ms.saturating_add(i64::from(tz.offset_seconds(unix_ms)) * 1000);
    local.div_euclid(86_400_000)
}

/// The group of a date `modified_ms` seen at `now_ms`, in the local time zone. « Cette semaine »
/// starts on Monday; an unknown date (0) is « Plus ancien », a date to come « Aujourd'hui ».
pub fn date_band(modified_ms: i64, now_ms: i64, tz: &dyn LocalOffset) -> DateBand {
    if modified_ms == 0 {
        return DateBand::Older;
    }
    let (day, today) = (local_day(modified_ms, tz), local_day(now_ms, tz));
    // (1970-01-01 was a Thursday: Monday is 0)
    let monday = today - (today + 3).rem_euclid(7);
    let same_month = {
        let (y, m, _) = civil_from_days(day);
        let (ty, tm, _) = civil_from_days(today);
        (y, m) == (ty, tm)
    };
    if day >= today {
        DateBand::Today
    } else if day == today - 1 {
        DateBand::Yesterday
    } else if day >= monday {
        DateBand::ThisWeek
    } else if same_month {
        DateBand::ThisMonth
    } else {
        DateBand::Older
    }
}

/// The group of a file of `bytes`.
pub fn size_band(bytes: u64) -> SizeBand {
    match bytes {
        0 => SizeBand::Empty,
        b if b < MB => SizeBand::Small,
        b if b < 100 * MB => SizeBand::Medium,
        _ => SizeBand::Large,
    }
}

/// What the groups are read from, besides the entry itself.
pub struct GroupFacts<'a> {
    /// Now, in milliseconds since 1970 (by date).
    pub now_ms: i64,
    /// The local time zone (by date).
    pub tz: &'a dyn LocalOffset,
    /// The first of an entry's colour tags in the menu's order, by its name (by colour).
    pub first_tag: &'a dyn Fn(&str) -> Option<TagColor>,
    /// An entry's Git state, by its name (by Git state); `None` for clean.
    pub git_of: &'a dyn Fn(&str) -> Option<FileState>,
}

/// The group of `entry`; `None` when `by` is [`GroupBy::None`]. A file with several tags is in
/// the group of the first in the menu's order (decision 217).
pub fn key_of(by: GroupBy, entry: &Entry, facts: &GroupFacts) -> Option<GroupKey> {
    Some(match by {
        GroupBy::None => return None,
        GroupBy::Type if entry.is_dir() => GroupKey::Dirs,
        GroupBy::Type if entry.ext.is_empty() => GroupKey::NoExt,
        GroupBy::Type => GroupKey::Ext(entry.ext.clone()),
        GroupBy::Date => GroupKey::Date(date_band(entry.modified_ms, facts.now_ms, facts.tz)),
        GroupBy::Size if entry.is_dir() => GroupKey::Dirs,
        GroupBy::Size => GroupKey::Size(size_band(entry.size)),
        GroupBy::Tag => match (facts.first_tag)(&entry.name) {
            Some(color) => GroupKey::Tag(color),
            None => GroupKey::Untagged,
        },
        GroupBy::Git => match (facts.git_of)(&entry.name) {
            Some(state) => GroupKey::Git(git_band(state)),
            None => GroupKey::Clean,
        },
    })
}

/// The header's text of a group.
pub fn label(key: &GroupKey, tags: &TagStore) -> String {
    match key {
        GroupKey::Dirs => "Dossiers".to_string(),
        GroupKey::Ext(ext) => format!("Fichiers {}", ext.to_uppercase()),
        GroupKey::NoExt => "Fichiers sans extension".to_string(),
        GroupKey::Date(band) => match band {
            DateBand::Today => "Aujourd'hui",
            DateBand::Yesterday => "Hier",
            DateBand::ThisWeek => "Cette semaine",
            DateBand::ThisMonth => "Ce mois-ci",
            DateBand::Older => "Plus ancien",
        }
        .to_string(),
        GroupKey::Size(band) => match band {
            SizeBand::Empty => "Vide",
            SizeBand::Small => "Petit (< 1 Mo)",
            SizeBand::Medium => "Moyen (< 100 Mo)",
            SizeBand::Large => "Gros",
        }
        .to_string(),
        GroupKey::Tag(color) => tags.name(*color).to_string(),
        GroupKey::Untagged => "Sans étiquette".to_string(),
        GroupKey::Git(band) => match band {
            GitBand::Conflicted => "En conflit",
            GitBand::Modified => "Modifié",
            GitBand::Added => "Ajouté",
            GitBand::Renamed => "Renommé",
            GitBand::Deleted => "Supprimé",
            GitBand::Untracked => "Nouveau",
            GitBand::Ignored => "Ignoré",
        }
        .to_string(),
        GroupKey::Clean => "Sans changement".to_string(),
    }
}

/// The row a line above (`down` false) or below `row` in the Icons view, among `rows` drawn
/// on lines of `columns` tiles, where each row of `heads` (sorted) is a group's band across
/// the whole width and the tiles after it start a new line (lot 8, decision 258 (b)). From a
/// band, the row next to it; from a group's first line, its band; from its last line, the
/// next band, or the last tile when it is on a line below. Without heads, the plain grid.
pub fn grid_step(row: u32, rows: u32, heads: &[u32], columns: u32, down: bool) -> u32 {
    let line = columns.max(1);
    let last = rows.saturating_sub(1);
    if rows == 0 {
        return row;
    }
    let row = row.min(last);
    if heads.binary_search(&row).is_ok() {
        return if down {
            (row + 1).min(last)
        } else {
            row.saturating_sub(1)
        };
    }
    // the run of tiles holding `row`: after the band before it, up to the band after it
    let after = heads.partition_point(|&h| h < row);
    let start = if after == 0 { 0 } else { heads[after - 1] + 1 };
    let end = heads.get(after).copied().unwrap_or(rows);
    let (at, len) = (row - start, end - start);
    if down {
        if at + line < len {
            row + line
        } else if at / line < (len - 1) / line {
            end - 1
        } else if end < rows {
            end
        } else {
            row
        }
    } else if at >= line {
        row - line
    } else if start > 0 {
        start - 1
    } else {
        row
    }
}

/// A row of a grouped list, after `..`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// The header of group `heads[i]`.
    Head(u32),
    /// The entry at this index of the listing's entries.
    Entry(u32),
}

/// A group's header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// The group.
    pub key: GroupKey,
    /// Its header's text.
    pub label: String,
    /// How many of the entries shown are in the group, folded or not.
    pub count: u32,
    /// Folded: its entries have no row.
    pub folded: bool,
}

/// A grouped list's rows: each group's header, then, unless it is folded, its entries in the
/// order they came (the sort's). Empty groups have no header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grouping {
    /// The rows after `..`.
    pub slots: Arc<[Slot]>,
    /// The groups' headers, in their order.
    pub heads: Vec<Head>,
    /// The slots of the headers, in their order (the Icons view's bands, decision 258).
    pub head_slots: Vec<u32>,
}

impl Grouping {
    /// Lays out `order` (indices in `entries`, sorted), each entry in the group `key` gives it.
    pub fn new(
        entries: &[Entry],
        order: &[u32],
        key: impl Fn(&Entry) -> GroupKey,
        label: impl Fn(&GroupKey) -> String,
        folded: impl Fn(&GroupKey) -> bool,
    ) -> Self {
        let mut groups: std::collections::BTreeMap<GroupKey, Vec<u32>> = Default::default();
        for &i in order {
            if let Some(e) = entries.get(i as usize) {
                groups.entry(key(e)).or_default().push(i);
            }
        }
        let mut slots = Vec::with_capacity(order.len() + groups.len());
        let mut heads = Vec::with_capacity(groups.len());
        let mut head_slots = Vec::with_capacity(groups.len());
        for (k, members) in groups {
            let shut = folded(&k);
            head_slots.push(slots.len() as u32);
            slots.push(Slot::Head(heads.len() as u32));
            if !shut {
                slots.extend(members.iter().map(|&i| Slot::Entry(i)));
            }
            heads.push(Head {
                label: label(&k),
                count: members.len() as u32,
                folded: shut,
                key: k,
            });
        }
        Self {
            slots: Arc::from(slots),
            heads,
            head_slots,
        }
    }

    /// The header at `slot`, when it is one.
    pub fn head_at(&self, slot: u32) -> Option<&Head> {
        match self.slots.get(slot as usize)? {
            Slot::Head(h) => self.heads.get(*h as usize),
            Slot::Entry(_) => None,
        }
    }

    /// The rows of the headers as drawn: their slots, after `..` when `up`.
    pub fn head_rows(&self, up: bool) -> Vec<u32> {
        self.head_slots.iter().map(|s| s + u32::from(up)).collect()
    }

    /// The slot of the header of `key`.
    pub fn head_slot(&self, key: &GroupKey) -> Option<u32> {
        self.slots
            .iter()
            .position(|s| matches!(s, Slot::Head(h) if self.heads.get(*h as usize).is_some_and(|x| &x.key == key)))
            .map(|p| p as u32)
    }
}
