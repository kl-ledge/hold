//! What Alt F7 searches for (spec lot 5, Partie 2): the name, where, the content, the size,
//! the date and the options. Pure model: the walk and the reading are `hold-engine`'s.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::messages;
use super::query::Query;
use crate::format::{LocalOffset, civil_from_days};

/// An advanced search, as the window fills it.
///
/// It travels to the engine and back to reopen the window filled, so it keeps the name as
/// typed ([`text`](Self::text)); [`name`](Self::name) is parsed from it and not sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "Wire")]
pub struct Advanced {
    /// « Rechercher » as typed: Ctrl F's words and wildcards; empty, all files.
    pub text: String,
    /// [`text`](Self::text), parsed.
    #[serde(skip)]
    pub name: Query,
    /// « Dans ».
    pub places: Places,
    /// « Contenu »; `None` when the field is empty.
    pub content: Option<ContentRule>,
    /// « Taille »; `None`: « Toute taille ».
    pub size: Option<SizeRule>,
    /// « Modifié »; `None`: « Toute date ».
    pub modified: Option<DateRule>,
    /// « Sous-dossiers ».
    pub subfolders: bool,
    /// « Dans les archives »: names only.
    pub in_archives: bool,
    /// « Fichiers cachés et système ».
    pub hidden: bool,
    /// « Dossiers aussi ».
    pub folders: bool,
}

/// [`Advanced`] as it is sent: without the parsed name.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wire {
    text: String,
    places: Places,
    content: Option<ContentRule>,
    size: Option<SizeRule>,
    modified: Option<DateRule>,
    subfolders: bool,
    in_archives: bool,
    hidden: bool,
    folders: bool,
}

impl From<Wire> for Advanced {
    fn from(w: Wire) -> Self {
        Advanced {
            name: Query::parse(&w.text),
            text: w.text,
            places: w.places,
            content: w.content,
            size: w.size,
            modified: w.modified,
            subfolders: w.subfolders,
            in_archives: w.in_archives,
            hidden: w.hidden,
            folders: w.folders,
        }
    }
}

/// « Dans ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "paths", rename_all = "camelCase")]
pub enum Places {
    /// « Tous les lecteurs indexés »: the name alone, through the index.
    Indexed,
    /// Folders, walked one by one.
    Folders(Vec<PathBuf>),
}

impl Places {
    /// The folders of the field's `text`: split on `;`, each trimmed, the empty ones dropped.
    pub fn folders(text: &str) -> Places {
        Places::Folders(
            text.split(';')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .collect(),
        )
    }
}

/// « Taille », in bytes; both bounds strict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "bytes", rename_all = "camelCase")]
pub enum SizeRule {
    /// « Plus de ».
    Over(u64),
    /// « Moins de ».
    Under(u64),
}

impl SizeRule {
    /// Whether a file of `size` bytes passes.
    pub fn matches(self, size: u64) -> bool {
        match self {
            SizeRule::Over(bound) => size > bound,
            SizeRule::Under(bound) => size < bound,
        }
    }
}

/// `count` of the window's `unit` (`o`, `Ko`, `Mo`, `Go`, by 1024) in bytes; `None` for
/// another unit or a size past `u64`.
pub fn size_in_bytes(count: u64, unit: &str) -> Option<u64> {
    let shift = match unit {
        "o" => 0,
        "Ko" => 10,
        "Mo" => 20,
        "Go" => 30,
        _ => return None,
    };
    count.checked_mul(1 << shift)
}

/// « Modifié ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DateRule {
    /// « Depuis » a date: Unix milliseconds, as [`Entry::modified_ms`](crate::entry::Entry).
    Since {
        /// The date, in Unix milliseconds.
        ms: i64,
    },
    /// « Ces derniers » `count` days or months.
    Last {
        /// How many.
        count: u32,
        /// Of what.
        unit: Unit,
    },
}

/// The unit of « Ces derniers ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Unit {
    /// « jours ».
    Days,
    /// « mois »: calendar months.
    Months,
}

impl DateRule {
    /// The oldest modification time that passes, in Unix milliseconds, `now_ms` being now.
    /// « Ces derniers » is counted on the calendar of `tz`, the local time: days and months go
    /// back from the local date and hour. Months are calendar months; a day the month has not
    /// becomes its last day.
    pub fn since_ms(self, now_ms: i64, tz: &dyn LocalOffset) -> i64 {
        const DAY_MS: i64 = 86_400_000;
        let offset_ms = |at: i64| i64::from(tz.offset_seconds(at)) * 1000;
        let local_now = now_ms.saturating_add(offset_ms(now_ms));
        let local = match self {
            DateRule::Since { ms } => return ms,
            DateRule::Last {
                count,
                unit: Unit::Days,
            } => local_now.saturating_sub(i64::from(count) * DAY_MS),
            DateRule::Last {
                count,
                unit: Unit::Months,
            } => {
                let (days, of_day) = (local_now.div_euclid(DAY_MS), local_now.rem_euclid(DAY_MS));
                let (year, month, day) = civil_from_days(days);
                let months = year * 12 + i64::from(month) - 1 - i64::from(count);
                let (year, month) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
                let day = day.min(days_in_month(year, month));
                // (a count of months past the calendar: as far back as it goes)
                days_from_civil(year, month, day)
                    .saturating_mul(DAY_MS)
                    .saturating_add(of_day)
            }
        };
        // back to UTC with the offset in effect then (daylight saving may differ from now's)
        let guess = local.saturating_sub(offset_ms(now_ms));
        local.saturating_sub(offset_ms(guess))
    }
}

/// The day counted from 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's
/// `days_from_civil`, the inverse of [`civil_from_days`]).
pub(crate) fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let (month, day) = (i64::from(month), i64::from(day));
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The number of days of `month` (1 to 12) in `year`.
fn days_in_month(year: i64, month: u32) -> u32 {
    let next = if month == 12 {
        days_from_civil(year + 1, 1, 1)
    } else {
        days_from_civil(year, month + 1, 1)
    };
    (next - days_from_civil(year, month, 1)) as u32
}

/// « Contenu » and its three boxes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentRule {
    /// The text, or the regular expression, searched.
    pub text: String,
    /// « Respecter la casse ».
    pub case: bool,
    /// « Mots entiers ».
    pub whole_words: bool,
    /// « Expression régulière ».
    pub regex: bool,
}

impl Advanced {
    /// A search for the name `text` in `places`, with the window's default options.
    pub fn named(text: &str, places: Places) -> Advanced {
        Advanced {
            text: text.to_string(),
            name: Query::parse(text),
            places,
            content: None,
            size: None,
            modified: None,
            subfolders: true,
            in_archives: false,
            hidden: false,
            folders: true,
        }
    }

    /// Whether the search can start; otherwise the line written under « Dans ».
    pub fn check(&self) -> Result<(), String> {
        match &self.places {
            Places::Indexed
                if self.content.is_some() || self.size.is_some() || self.modified.is_some() =>
            {
                Err(messages::FOLDERS_ONLY.to_string())
            }
            Places::Folders(paths) if paths.is_empty() => Err(messages::NO_PLACE.to_string()),
            _ => Ok(()),
        }
    }
}
