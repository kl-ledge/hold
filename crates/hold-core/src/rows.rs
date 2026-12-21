//! The rows the view asks for (command `rows`, ADR 0005): a page of the active listing,
//! formatted in French, as arrays rather than objects to keep a page small.

use serde::{Deserialize, Serialize};

use crate::entry::{EntryKind, split_name_and_ext};
use crate::format::{datetime_fr, size_fr};
use crate::listing::TabId;
use crate::state::{Core, Refusal};

/// The most rows one page carries.
pub const MAX_PAGE: u32 = 512;

/// Flag of a row: the entry is hidden (written in secondary text).
pub const HIDDEN: u8 = 1;
/// Flag of a row: the entry is a link or a junction.
pub const LINK: u8 = 2;

/// One row: `[name, ext, size, modified, kind, icon, flags]`. `kind` is `up` (`..`), `dir`
/// or `file`; `icon` is the key of the shell's icon, `None` until icons come (task 11);
/// `flags` are [`HIDDEN`] and [`LINK`].
pub type Row = (String, String, String, String, RowKind, Option<String>, u8);

/// What a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RowKind {
    /// `..`, the parent folder.
    Up,
    /// A folder.
    Dir,
    /// A file.
    File,
}

/// A page of rows of a tab's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowsPage {
    /// The generation the rows belong to.
    pub generation: u64,
    /// The row the page starts at.
    pub start: u32,
    /// The rows, from `start` on; fewer than asked at the end of the list.
    pub rows: Vec<Row>,
}

impl Core {
    /// Rows `start..start + count` of tab `tab` (at most [`MAX_PAGE`]), if `generation` is
    /// still the tab's.
    ///
    /// # Errors
    ///
    /// [`Refusal::Stale`] for another generation: the view asks again with the next
    /// snapshot's; [`Refusal::UnknownTab`] for a tab closed.
    pub fn rows(
        &self,
        tab: TabId,
        generation: u64,
        start: u32,
        count: u32,
    ) -> Result<RowsPage, Refusal> {
        let (p, t) = self.locate(tab).ok_or(Refusal::UnknownTab)?;
        let tab = self.tab(p, t);
        if tab.generation != generation {
            return Err(Refusal::Stale);
        }
        let up = tab.up();
        let end = start
            .saturating_add(count.min(MAX_PAGE))
            .min(tab.list.rows(up));
        let tz = &*self.env.tz;
        let rows = (start..end)
            .map(|row| match tab.list.entry_at(row, up) {
                None => (
                    "..".to_string(),
                    String::new(),
                    "<HAUT>".to_string(),
                    String::new(),
                    RowKind::Up,
                    None,
                    0,
                ),
                Some(e) => {
                    let (name, ext) = split_name_and_ext(&e.name, e.kind);
                    let dir = e.kind == EntryKind::Dir;
                    let flags =
                        if e.is_hidden() { HIDDEN } else { 0 } | if e.link { LINK } else { 0 };
                    (
                        name.to_string(),
                        ext.to_string(),
                        if dir {
                            "<DOSSIER>".to_string()
                        } else {
                            size_fr(e.size)
                        },
                        datetime_fr(e.modified_ms, tz),
                        if dir { RowKind::Dir } else { RowKind::File },
                        None,
                        flags,
                    )
                }
            })
            .collect();
        Ok(RowsPage {
            generation,
            start,
            rows,
        })
    }
}
