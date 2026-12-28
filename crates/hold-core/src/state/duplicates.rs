//! Les doublons in the state (lot 8, PR 20, decision 31): searched in the measure open, on
//! the folder measured, from the tree already made (decision 77: nothing is walked again). The
//! reading is the engine's ([`DuplicatesJob`]); its news come back through
//! [`Core::on_duplicates`]. A copy is marked one by one or group by group, never every copy of
//! a group nor a copy Windows or a program keeps; F8 sends the marks to the recycle bin through
//! the usual Delete window, and Ctrl Z brings them back as any F8 does.
//!
//! PR 21 exposes them: `Snapshot.duplicates`, the Tauri commands, Space, F8, the arrows and
//! Échap in the list (decision 202), and the action « Chercher les doublons », masked until the
//! front comes (decision 201). Nothing can start a search before the page calls a command.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{Core, Effects};
use crate::disk_tree::DiskTree;
use crate::duplicates::{DEFAULT_MIN, DupNews, DupOutcome};
use crate::format::{datetime_fr, size_fr, size_short_fr};
use crate::keymap::Action;
use crate::ops::Source;

/// The refusal to mark every copy of a group (spec, « Agir »).
pub fn keep_one_text(name: &str) -> String {
    format!("Gardez au moins un exemplaire de {name}.")
}

/// A copy Windows or a program keeps: shown, never marked (spec, « Dossiers protégés »).
pub const PROTECTED_TEXT: &str = "Fichier de Windows ou d’un programme : à laisser.";

/// The line at the bottom when nothing is marked.
pub const NOTHING_MARKED: &str = "Espace marque un exemplaire.";

/// The hint under « Aucun doublon… ».
pub const LOWER_THE_MINIMUM: &str = "Baissez la taille minimale pour chercher plus petit.";

/// The minimum size typed could not be read (decision 200): the value stays.
pub const MIN_UNREADABLE: &str = "Taille illisible : écrivez par exemple 1 Mo, 500 Ko ou 1,5 Go.";

/// The field « Taille minimale » read (decision 200): a number, its decimals after a comma or a
/// point, then a unit of base 1024 (o, Ko, Mo, Go, To; their English and `Kio` spellings, any
/// case, with or without a space). No unit is Mo, the field's. `None`: not a size.
pub fn parse_min(text: &str) -> Option<u64> {
    let text: String = text
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{a0}' && *c != '\u{202f}')
        .collect();
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(end);
    let number = number.replace(',', ".");
    if number.is_empty() || number.starts_with('.') || number.matches('.').count() > 1 {
        return None;
    }
    let value: f64 = number.parse().ok()?;
    let power = match unit.to_lowercase().as_str() {
        "o" | "octet" | "octets" | "b" => 0,
        "k" | "ko" | "kio" | "kb" | "kib" => 1,
        "" | "m" | "mo" | "mio" | "mb" | "mib" => 2,
        "g" | "go" | "gio" | "gb" | "gib" => 3,
        "t" | "to" | "tio" | "tb" | "tib" => 4,
        _ => return None,
    };
    let bytes = (value * 1024f64.powi(power)).round();
    // (beyond a petabyte is no size of a file anyone types)
    (bytes.is_finite() && bytes <= 1024f64.powi(5)).then_some(bytes as u64)
}

/// A search to start: the engine reads the files of `tree` under `under`, of `min` bytes or
/// more, and answers as `token`.
#[derive(Debug, Clone)]
pub struct DuplicatesJob {
    /// The news of this search carry it; others are dropped.
    pub token: u64,
    /// The measured tree, shared with the measure: nothing is walked again.
    pub tree: Arc<DiskTree>,
    /// The folder searched: the one measured (id 0).
    pub under: u32,
    /// The minimum size, in bytes.
    pub min: u64,
}

/// Which copy « Marquer tous sauf… » keeps in each group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeepCopy {
    /// « Marquer tous sauf le plus ancien ».
    Oldest,
    /// « … sauf le plus récent ».
    Newest,
}

/// The search in the measure, while the measure is open.
#[derive(Debug)]
pub(crate) struct Dups {
    token: u64,
    min: u64,
    /// Bytes read so far and to read.
    read: (u64, u64),
    outcome: Option<DupOutcome>,
    /// (group, copy) marked.
    marks: BTreeSet<(usize, usize)>,
    /// The copy under the cursor.
    cursor: (usize, usize),
    /// The refusal said, until the next gesture.
    say: Option<String>,
}

impl Dups {
    pub(super) fn running(&self) -> bool {
        self.outcome.is_none()
    }

    pub(super) fn token(&self) -> u64 {
        self.token
    }

    /// The cursor goes on copy `copy` of group `group`; `None` when there is none.
    pub(super) fn point(&mut self, group: usize, copy: usize) -> Option<()> {
        self.outcome.as_ref()?.groups.get(group)?.files.get(copy)?;
        self.cursor = (group, copy);
        self.say = None;
        Some(())
    }

    /// The path of the copy under the cursor.
    pub(super) fn pointed(&self) -> Option<PathBuf> {
        let group = self.outcome.as_ref()?.groups.get(self.cursor.0)?;
        group.files.get(self.cursor.1).map(|c| c.path.clone())
    }
}

/// The search, as the measure's pane will show it (PR 21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatesView {
    /// The folder searched.
    pub path: String,
    /// The minimum size in bytes, and as the field writes it (« 1 Mo »).
    pub min: u64,
    /// « 1 Mo ».
    pub min_text: String,
    /// The files are being read: « Lecture… » and « Arrêter ».
    pub running: bool,
    /// Bytes read so far and to read.
    pub read: u64,
    /// Bytes to read.
    pub to_read: u64,
    /// « Lecture… 1,2 Go sur 8,4 Go ».
    pub reading_text: String,
    /// Arrêter, or the search could not run: nothing is shown.
    pub cancelled: bool,
    /// The groups, the biggest waste first.
    pub groups: Vec<DupGroupView>,
    /// « 5 groupes · 57,2 Mo à gagner »; empty while it reads or found nothing.
    pub summary: String,
    /// « 3 fichiers illisibles : sautés. »; empty when none was.
    pub skipped_text: String,
    /// « Aucun doublon de 1 Mo ou plus dans C:\ »; empty unless it found nothing.
    pub none_text: String,
    /// The refusal said: « Gardez au moins un exemplaire de IMG_2041.jpg. ».
    pub say: String,
    /// « 2 exemplaires marqués · 7,6 Mo · F8 les envoie à la corbeille », or « Espace marque un
    /// exemplaire. ».
    pub footer: String,
    /// Copies marked, and what sending them to the bin frees.
    pub marked: u32,
    /// Bytes the marks free.
    pub marked_bytes: u64,
    /// The copy under the cursor: group, copy.
    pub cursor: (u32, u32),
}

/// A group of the view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DupGroupView {
    /// « 4 exemplaires de IMG_2041.jpg, 3,8 Mo chacun · 11,4 Mo à gagner ».
    pub title: String,
    /// The name of its first copy.
    pub name: String,
    /// The size of each copy.
    pub size: u64,
    /// What it wastes.
    pub wasted: u64,
    /// Its copies, the oldest first, then by path.
    pub copies: Vec<DupCopyView>,
}

/// A copy of the view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DupCopyView {
    /// Its folder.
    pub folder: String,
    /// Its full path.
    pub path: String,
    /// Its date, as the panes write it.
    pub date: String,
    /// Its last write time, in Unix milliseconds.
    pub modified_ms: i64,
    /// Marked for the bin.
    pub marked: bool,
    /// Windows' or a program's: never marked, with [`PROTECTED_TEXT`].
    pub protected: bool,
    /// Other names of this very file: not copies.
    pub links: u32,
}

/// « 3 fichiers illisibles : sautés. ».
fn skipped_text(n: u32) -> String {
    match n {
        0 => String::new(),
        1 => "1 fichier illisible : sauté.".into(),
        n => format!("{n} fichiers illisibles : sautés."),
    }
}

impl Core {
    /// « Chercher les doublons »: searches the folder measured, once its measure is done,
    /// with the minimum size set ([`DEFAULT_MIN`] at first). A search under way is replaced.
    pub fn duplicates_start(&mut self) -> Effects {
        let mut fx = Effects::default();
        self.usage_token += 1;
        let token = self.usage_token;
        let Some(usage) = self.disk_usage.as_mut() else {
            return fx;
        };
        let Some(tree) = usage.tree.clone() else {
            return fx;
        };
        let min = usage.dups.as_ref().map_or(usage.min, |d| d.min);
        if let Some(old) = usage.dups.take().filter(|d| d.running()) {
            fx.stop_duplicates = Some(old.token);
        }
        usage.min = min;
        usage.say = None;
        usage.dups = Some(Dups {
            token,
            min,
            read: (0, 0),
            outcome: None,
            marks: BTreeSet::new(),
            cursor: (0, 0),
            say: None,
        });
        fx.duplicates = Some(DuplicatesJob {
            token,
            tree,
            under: 0,
            min,
        });
        fx
    }

    /// The minimum size typed in the line at the top, in bytes; the next search uses it.
    pub fn duplicates_set_min(&mut self, bytes: u64) {
        if let Some(usage) = self.disk_usage.as_mut() {
            usage.min = bytes.max(1);
            if let Some(d) = usage.dups.as_mut() {
                d.min = usage.min;
            }
        }
    }

    /// The field « Taille minimale » (decision 200): the text typed, read by [`parse_min`]. Read,
    /// it becomes the minimum, and the list shown is searched again with it; not read, the
    /// minimum stays and the list says [`MIN_UNREADABLE`].
    pub fn duplicates_set_min_text(&mut self, text: &str) -> Effects {
        let Some(usage) = self.disk_usage.as_mut() else {
            return Effects::default();
        };
        let Some(bytes) = parse_min(text) else {
            if let Some(d) = usage.dups.as_mut() {
                d.say = Some(MIN_UNREADABLE.into());
            }
            return Effects::default();
        };
        let shown = usage.dups.is_some();
        self.duplicates_set_min(bytes);
        if shown {
            self.duplicates_start()
        } else {
            Effects::default()
        }
    }

    /// The second press on « Chercher les doublons » (decision 201): the list closes, a reading
    /// under way stops, and the map is back. The minimum stays for the next search.
    pub fn duplicates_close(&mut self) -> Effects {
        let mut fx = Effects::default();
        if let Some(usage) = self.disk_usage.as_mut() {
            usage.stop_dups(&mut fx);
            usage.dups = None;
            usage.say = None;
        }
        fx
    }

    /// The cursor of the list moved by `by` copies, from group to group, held at the first and
    /// the last (decision 202).
    pub(super) fn duplicates_move(&mut self, by: i64) {
        let Some(d) = self.disk_usage.as_mut().and_then(|u| u.dups.as_mut()) else {
            return;
        };
        let Some(o) = d.outcome.as_ref() else {
            return;
        };
        let sizes: Vec<usize> = o.groups.iter().map(|g| g.files.len()).collect();
        let n: usize = sizes.iter().sum();
        if n == 0 {
            return;
        }
        let at: usize = sizes[..d.cursor.0.min(sizes.len())].iter().sum::<usize>() + d.cursor.1;
        let mut to = (at as i64).saturating_add(by).clamp(0, n as i64 - 1) as usize;
        for (g, &size) in sizes.iter().enumerate() {
            if to < size {
                d.cursor = (g, to);
                break;
            }
            to -= size;
        }
    }

    /// The keys of the measure while its list of doublons is shown (decision 202): the arrows,
    /// PgUp, PgDn, Début and Fin move from copy to copy; Space marks the one under the cursor;
    /// F8 sends the marks to the bin; Échap closes the list. `None`: no list, the measure's keys.
    pub(super) fn duplicates_key(&mut self, action: Action, page: i64) -> Option<Effects> {
        let d = self.disk_usage.as_ref()?.dups.as_ref()?;
        let cursor = d.cursor;
        self.disk_usage.as_mut()?.say = None;
        match action {
            Action::Up => self.duplicates_move(-1),
            Action::Down => self.duplicates_move(1),
            Action::PageUp => self.duplicates_move(-page),
            Action::PageDown => self.duplicates_move(page),
            Action::First => self.duplicates_move(i64::MIN / 2),
            Action::Last => self.duplicates_move(i64::MAX / 2),
            Action::Mark => self.duplicates_toggle(cursor.0, cursor.1),
            Action::Delete => return Some(self.duplicates_recycle()),
            Action::SearchStop => return Some(self.duplicates_close()),
            // (Tab, Ctrl Maj U and Ctrl ↑ are the measure's; Entrée and Retour arrière do nothing here)
            Action::OtherPane | Action::DiskUsage | Action::TabOpenUnderCursor => return None,
            _ => {}
        }
        Some(Effects::default())
    }

    /// News of the search `token`; those of a search stopped, replaced or closed are dropped.
    pub fn on_duplicates(&mut self, token: u64, news: DupNews) -> Effects {
        if let Some(d) = self
            .disk_usage
            .as_mut()
            .and_then(|u| u.dups.as_mut())
            .filter(|d| d.token == token && d.running())
        {
            match news {
                DupNews::Progress { done, total } => d.read = (done, total),
                DupNews::Done(outcome) => d.outcome = Some(outcome),
            }
        }
        Effects::default()
    }

    /// Arrêter: the search ends, with nothing shown.
    pub fn duplicates_stop(&mut self) -> Effects {
        let mut fx = Effects::default();
        if let Some(d) = self
            .disk_usage
            .as_ref()
            .and_then(|u| u.dups.as_ref())
            .filter(|d| d.running())
        {
            fx.stop_duplicates = Some(d.token);
        }
        fx
    }

    /// Space on a copy: marks it, or unmarks it. A copy of Windows or of a program is refused,
    /// and so is the last copy of a group not marked yet.
    pub fn duplicates_toggle(&mut self, group: usize, copy: usize) {
        if let Some(usage) = self.disk_usage.as_mut() {
            usage.say = None;
        }
        let Some(d) = self.disk_usage.as_mut().and_then(|u| u.dups.as_mut()) else {
            return;
        };
        let Some(g) = d.outcome.as_ref().and_then(|o| o.groups.get(group)) else {
            return;
        };
        let Some(c) = g.files.get(copy) else {
            return;
        };
        d.cursor = (group, copy);
        d.say = None;
        if c.protected {
            d.say = Some(PROTECTED_TEXT.into());
            return;
        }
        if d.marks.remove(&(group, copy)) {
            return;
        }
        let kept = (0..g.files.len())
            .filter(|&i| i != copy && !d.marks.contains(&(group, i)))
            .count();
        if kept == 0 {
            d.say = Some(keep_one_text(&g.name()));
            return;
        }
        d.marks.insert((group, copy));
    }

    /// « Marquer tous sauf le plus ancien » (« … sauf le plus récent »): in every group, every
    /// copy but the one kept, protected copies never. Same date: the first by path is kept.
    pub fn duplicates_mark_all_but(&mut self, keep: KeepCopy) {
        let Some(d) = self.disk_usage.as_mut().and_then(|u| u.dups.as_mut()) else {
            return;
        };
        let Some(o) = d.outcome.as_ref() else {
            return;
        };
        d.say = None;
        d.marks.clear();
        for (gi, g) in o.groups.iter().enumerate() {
            let kept = match keep {
                KeepCopy::Oldest => (0..g.files.len()).min_by_key(|&i| g.files[i].modified_ms),
                KeepCopy::Newest => (0..g.files.len())
                    .rev()
                    .max_by_key(|&i| g.files[i].modified_ms),
            };
            for (ci, c) in g.files.iter().enumerate() {
                if Some(ci) != kept && !c.protected {
                    d.marks.insert((gi, ci));
                }
            }
        }
    }

    /// F8: the marks to the recycle bin, through the usual Delete window (its confirmation,
    /// its check of what the bin refuses); Ctrl Z brings them back. Nothing marked: nothing.
    pub fn duplicates_recycle(&mut self) -> Effects {
        let mut fx = Effects::default();
        let Some(d) = self.disk_usage.as_ref().and_then(|u| u.dups.as_ref()) else {
            return fx;
        };
        let Some(o) = d.outcome.as_ref() else {
            return fx;
        };
        let sources: Vec<Source> = d
            .marks
            .iter()
            .filter_map(|&(g, c)| o.groups.get(g)?.files.get(c))
            // (never a protected copy, whatever happened to the marks)
            .filter(|c| !c.protected)
            .map(|c| Source {
                name: crate::path::file_name(&c.path)
                    .unwrap_or_default()
                    .to_string(),
                path: c.path.clone(),
                is_dir: false,
            })
            .collect();
        let (p, t) = self.active();
        self.open_delete_of(p, t, sources, false, &mut fx);
        fx
    }

    /// The search, for the measure's pane (PR 21); `None` when none was asked for.
    pub fn duplicates_view(&self) -> Option<DuplicatesView> {
        let usage = self.disk_usage.as_ref()?;
        let d = usage.dups.as_ref()?;
        let path = usage.root.to_string_lossy().into_owned();
        let min_text = size_short_fr(d.min);
        let (groups, summary, skipped, none_text, cancelled) = match &d.outcome {
            None => (
                Vec::new(),
                String::new(),
                String::new(),
                String::new(),
                false,
            ),
            Some(o) => {
                let groups: Vec<DupGroupView> = o
                    .groups
                    .iter()
                    .enumerate()
                    .map(|(gi, g)| {
                        let name = g.name();
                        let wasted = g.wasted();
                        DupGroupView {
                            title: format!(
                                "{} exemplaires de {name}, {} chacun · {} à gagner",
                                g.files.len(),
                                size_fr(g.size),
                                size_fr(wasted)
                            ),
                            name,
                            size: g.size,
                            wasted,
                            copies: g
                                .files
                                .iter()
                                .enumerate()
                                .map(|(ci, c)| DupCopyView {
                                    folder: crate::path::parent(&c.path)
                                        .map(|p| p.to_string_lossy().into_owned())
                                        .unwrap_or_default(),
                                    path: c.path.to_string_lossy().into_owned(),
                                    date: datetime_fr(c.modified_ms, &*self.env.tz),
                                    modified_ms: c.modified_ms,
                                    marked: d.marks.contains(&(gi, ci)),
                                    protected: c.protected,
                                    links: c.links.len() as u32,
                                })
                                .collect(),
                        }
                    })
                    .collect();
                let total: u64 = o.groups.iter().map(|g| g.wasted()).sum();
                let summary = match groups.len() {
                    0 => String::new(),
                    1 => format!("1 groupe · {} à gagner", size_fr(total)),
                    n => format!("{n} groupes · {} à gagner", size_fr(total)),
                };
                let none_text = if groups.is_empty() && !o.cancelled {
                    format!("Aucun doublon de {min_text} ou plus dans {path}")
                } else {
                    String::new()
                };
                (
                    groups,
                    summary,
                    skipped_text(o.skipped),
                    none_text,
                    o.cancelled,
                )
            }
        };
        let marked = d.marks.len() as u32;
        let marked_bytes: u64 = d
            .outcome
            .iter()
            .flat_map(|o| {
                d.marks.iter().filter_map(|&(g, c)| {
                    let g = o.groups.get(g)?;
                    // (a copy with other names frees nothing: its file stays, decision 180)
                    g.files
                        .get(c)
                        .filter(|d| d.links.is_empty())
                        .map(|_| g.size)
                })
            })
            .sum();
        let footer = match marked {
            0 => NOTHING_MARKED.to_string(),
            1 => format!(
                "1 exemplaire marqué · {} · F8 les envoie à la corbeille",
                size_fr(marked_bytes)
            ),
            n => format!(
                "{n} exemplaires marqués · {} · F8 les envoie à la corbeille",
                size_fr(marked_bytes)
            ),
        };
        Some(DuplicatesView {
            path,
            min: d.min,
            min_text,
            running: d.running(),
            read: d.read.0,
            to_read: d.read.1,
            reading_text: format!("Lecture… {} sur {}", size_fr(d.read.0), size_fr(d.read.1)),
            cancelled,
            groups,
            summary,
            skipped_text: skipped,
            none_text,
            say: d.say.clone().unwrap_or_default(),
            footer,
            marked,
            marked_bytes,
            cursor: (d.cursor.0 as u32, d.cursor.1 as u32),
        })
    }
}

/// The minimum size a new measure starts with.
pub(super) const START_MIN: u64 = DEFAULT_MIN;

/// The path of a copy, for the tests.
#[cfg(test)]
pub(super) fn marked_paths(core: &Core) -> Vec<PathBuf> {
    let Some(v) = core.duplicates_view() else {
        return Vec::new();
    };
    v.groups
        .iter()
        .flat_map(|g| g.copies.iter().filter(|c| c.marked))
        .map(|c| PathBuf::from(&c.path))
        .collect()
}
