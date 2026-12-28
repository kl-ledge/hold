//! The rows the view asks for (command `rows`, ADR 0005): a page of the active listing,
//! formatted in French, as arrays rather than objects to keep a page small.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::entry::{EntryKind, split_name_and_ext};
use crate::format::{datetime_fr, size_fr};
use crate::icons;
use crate::listing::TabId;
use crate::state::{Core, DirSize, Refusal};

/// The most rows one page carries.
pub const MAX_PAGE: u32 = 512;

/// Flag of a row: the entry is hidden (written in secondary text).
pub const HIDDEN: u8 = 1;
/// Flag of a row: the entry is a link or a junction.
pub const LINK: u8 = 2;
/// Flag of a row: the entry is marked (written in coral, weight 600).
pub const MARKED: u8 = 4;
/// Flag of a group's header: the group is folded (lot 8).
pub const FOLDED: u8 = 8;
/// Flag of a row: the folder is an S3 prefix, drawn as a dotted folder (maquette
/// `sources-distantes`, scène s3); the row stays a `dir` for everything else. Not on a bucket
/// (the list of a connection without one), nor on `..`.
pub const PREFIX: u8 = 16;

/// One row: `[name, ext, size, modified, kind, icon, flags, attributes, color]`. A folder's size is
/// `<DOSSIER>`, `…` while it is walked, then its size (`1,2 Mo`, `1,2 Mo+` when a subfolder
/// could not be read). `kind` is `up` (`..`), `dir`, `file`, or `group`: the header of a group
/// of « Regrouper par » (lot 8), its label as `name`, its count of entries as `size`, the flag
/// [`FOLDED`] when folded, the other cells empty; `icon` is the key of its picture for the `hold-icon` protocol (see
/// [`icons`]; `..` has a plain folder's); `flags` are [`HIDDEN`], [`LINK`], [`MARKED`] and
/// [`PREFIX`];
/// `attributes`, while the Attr. column is shown (`display.columns`), the letters of
/// [`attributes`] (empty for `..`). With Ext. not shown, the name keeps its extension and
/// `ext` is empty. When the columns shown or their order change, every tab's rows get a new
/// generation, so a view drops the rows it kept; a width alone changes no row. `color`: the
/// index in `display.colorRules.rules` of the first rule that takes the entry, whose colour
/// is the snapshot's `file_colors` at that index; `None` when none does, while the switch is
/// off, and for `..`. When the switch, or the rules' masks and attributes (their count and
/// order too) change, every tab's rows get a new generation; a colour or a name alone
/// changes no row.
pub type Row = (
    String,
    String,
    String,
    String,
    RowKind,
    Option<String>,
    u8,
    Option<String>,
    Option<u32>,
);

/// The Attr. column of an entry: `L` read-only, `C` hidden, `S` system, `A` archive, in that
/// order; empty without any.
pub fn attributes(attrs: u32) -> String {
    use crate::entry::attrs::{ARCHIVE, HIDDEN, READONLY, SYSTEM};
    [
        (READONLY, 'L'),
        (HIDDEN, 'C'),
        (SYSTEM, 'S'),
        (ARCHIVE, 'A'),
    ]
    .into_iter()
    .filter(|(bit, _)| attrs & bit != 0)
    .map(|(_, letter)| letter)
    .collect()
}

/// The colour rules as the rows match them (`display.colorRules`): none while the switch is
/// off.
struct ColorRules(Vec<ColorMatch>);

/// What a colour rule takes: names matching masks, or entries with an attribute's bit.
enum ColorMatch {
    Masks(crate::mask::Mask),
    Attribute(u32),
}

impl ColorRules {
    fn of(setting: &crate::settings::ColorRules) -> Self {
        let rules = (setting.rules.iter())
            .filter(|_| setting.enabled)
            .map(|r| match (&r.masks, r.attribute) {
                // (split by spaces in the setting, by `;` for the masks of Num+)
                (Some(masks), _) => ColorMatch::Masks(crate::mask::Mask::parse(
                    &masks.split_whitespace().collect::<Vec<_>>().join(";"),
                )),
                (None, Some(a)) => ColorMatch::Attribute(a.bit()),
                // (not kept: takes nothing)
                (None, None) => ColorMatch::Attribute(0),
            })
            .collect();
        Self(rules)
    }

    /// The index of the first rule that takes the entry `name` (a folder when `is_dir`).
    fn index(&self, name: &str, is_dir: bool, attrs: u32) -> Option<u32> {
        let at = self.0.iter().position(|m| match m {
            ColorMatch::Masks(mask) => mask.matches(name, is_dir),
            ColorMatch::Attribute(bit) => attrs & bit != 0,
        })?;
        u32::try_from(at).ok()
    }
}

/// What a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RowKind {
    /// `..`, the parent folder.
    Up,
    /// The root's row, in the place of `..` at a drive's or a share's root: all of it.
    Root,
    /// A folder.
    Dir,
    /// A file.
    File,
    /// A group's header (« Regrouper par », lot 8).
    Group,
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
    /// The file of each key of a file in the page, for the icon service: the `rows` command
    /// hands them over once the state's lock is released. Not sent to the view.
    #[serde(skip)]
    pub paths: Vec<(String, PathBuf)>,
    /// In a search's results tab only (lot 5): the « Dossier » column of each row, `[shown,
    /// whole]`. Shown: the folder under the one searched (`2024\client-moreau\factures`, empty
    /// for that folder itself), or the whole folder with several folders or all the drives;
    /// whole: the folder's whole path, for the tip. Absent elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folders: Option<Vec<[String; 2]>>,
    /// Once the view asked for them ([`Core::tags_show`], lot 8, decision 216): each row's
    /// colour tags, in the menu's order; empty for `..`, an untagged row, and inside an
    /// archive. Absent until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<Vec<crate::tags::TagColor>>>,
    /// In a folder of a Git repository whose state is known (lot 8): each row's state, `null`
    /// for a clean one and for `..`. Absent elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<Vec<Option<crate::git::FileState>>>,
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
        let kinds = &*self.env.icons;
        let dir = tab.path();
        let inside = tab.inside();
        let server = crate::path::server(dir).is_some();
        // (in a bucket, every folder is a prefix; a connection's top lists buckets)
        let in_bucket = crate::remote::RemoteLocation::from_path(dir).is_some_and(|at| {
            at.kind == crate::remote::RemoteKind::S3 && !at.path.trim_matches('/').is_empty()
        });
        let folder = match server {
            true if crate::path::is_wsl(dir) => "<LINUX>",
            true => "<PARTAGE>",
            false => "<DOSSIER>",
        };
        let top = if tab.root_row() {
            let size = match dir.to_string_lossy().starts_with(r"\\") {
                true if crate::path::is_wsl(dir) => "<LINUX>",
                true => "<PARTAGE>",
                false => "<LECTEUR>",
            };
            (crate::path::root_name(dir), size, RowKind::Root, None)
        } else {
            let icon = icons::folder_key(tab.view).to_string();
            ("..".to_string(), "<HAUT>", RowKind::Up, Some(icon))
        };
        let columns = &self.prefs.display.columns;
        let shows = |id| columns.iter().any(|c| c.id == id);
        let (with_ext, with_attrs) = (
            shows(crate::settings::ColumnId::Ext),
            shows(crate::settings::ColumnId::Attributes),
        );
        let colors = ColorRules::of(&self.prefs.display.color_rules);
        let mut paths = Vec::new();
        let rows = (start..end)
            .map(|row| {
                if let Some(head) = tab.list.head_at(row, up) {
                    return (
                        head.label.clone(),
                        String::new(),
                        head.count.to_string(),
                        String::new(),
                        RowKind::Group,
                        None,
                        if head.folded { FOLDED } else { 0 },
                        with_attrs.then(String::new),
                        None,
                    );
                }
                match tab
                    .list
                    .index_at(row, up)
                    .and_then(|i| Some((i, tab.list.entries.get(i as usize)?)))
                {
                    None => (
                        top.0.clone(),
                        String::new(),
                        top.1.to_string(),
                        String::new(),
                        top.2,
                        top.3.clone(),
                        0,
                        with_attrs.then(String::new),
                        None,
                    ),
                    Some((i, e)) => {
                        let (name, ext) = match with_ext {
                            true => split_name_and_ext(e.shown_name(), e.kind),
                            false => (e.shown_name(), ""),
                        };
                        let is_dir = e.kind == EntryKind::Dir;
                        let flags = if e.is_hidden() { HIDDEN } else { 0 }
                            | if e.link { LINK } else { 0 }
                            | if tab.marks.is(i) { MARKED } else { 0 }
                            | if in_bucket && is_dir { PREFIX } else { 0 };
                        // (a result found in an archive: no path of it goes to Windows)
                        let member = || tab.result_member(&e.name).is_some();
                        let (key, path) = if inside || server || member() {
                            (icons::type_key(e, tab.view, kinds), None)
                        } else {
                            icons::key_for(e, dir, tab.view, kinds)
                        };
                        let key = key.to_string();
                        if let Some(path) = path {
                            paths.push((key.clone(), path));
                        }
                        (
                            name.to_string(),
                            ext.to_string(),
                            if is_dir {
                                match tab.sizes.get(&e.name) {
                                    None => folder.to_string(),
                                    Some(DirSize::Computing) => "…".to_string(),
                                    Some(DirSize::Known { bytes, partial }) => {
                                        let mut s = size_fr(bytes);
                                        if partial {
                                            s.push('+');
                                        }
                                        s
                                    }
                                }
                            } else {
                                size_fr(e.size)
                            },
                            datetime_fr(e.modified_ms, tz),
                            if is_dir { RowKind::Dir } else { RowKind::File },
                            Some(key),
                            flags,
                            with_attrs.then(|| attributes(e.attrs)),
                            colors.index(e.shown_name(), is_dir, e.attrs),
                        )
                    }
                }
            })
            .collect();
        let results = tab.results.as_ref().filter(|_| tab.shows_results());
        let folders = results.map(|r| {
            (start..end)
                .map(|row| match tab.list.entry_at(row, up) {
                    Some(e) => {
                        let (shown, whole) = r.folder_column(&e.name);
                        [shown, whole]
                    }
                    None => [String::new(), String::new()],
                })
                .collect()
        });
        let tags = self.tags_shown.then(|| {
            (start..end)
                .map(|row| match tab.list.entry_at(row, up) {
                    Some(e) if !inside => {
                        self.tags.tags_of(&crate::path::join(dir, &e.name)).to_vec()
                    }
                    _ => Vec::new(),
                })
                .collect()
        });
        let git = tab.git.known().then(|| {
            (start..end)
                .map(|row| {
                    tab.list
                        .entry_at(row, up)
                        .and_then(|e| tab.git.state_of(&e.name))
                })
                .collect()
        });
        Ok(RowsPage {
            generation,
            start,
            rows,
            paths,
            folders,
            tags,
            git,
        })
    }
}
