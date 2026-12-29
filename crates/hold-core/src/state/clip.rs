//! The clipboard, the right-click menu and the properties (lot 3, task 8). Nothing here
//! touches the clipboard or the shell: the state asks for [`ClipJob`]s, [`MenuJob`]s and
//! [`PropertiesJob`]s that the engine carries out on the shell's threads; what comes of them
//! comes back through [`Core::on_paste`], [`Core::on_clipped`] and [`Core::on_menu`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::ops::Origin;
use super::tab::{Cursor, Target};
use super::{Core, Effects};
use crate::ctxmenu::{self, ExtraItem, HoldAction, MenuFor};
use crate::dnd::DropTarget;
use crate::listing::TabId;
use crate::messages;
use crate::ops::dest;
use crate::ops::view::DialogKind;
use crate::ops::{Mode, OnConflict, Source, Work};
use crate::paste::{self, Clipped, PasteKind, Pasted};
use crate::path;
use crate::state::View;

/// What the clipboard is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipJob {
    /// Ctrl C (`cut` false) and Ctrl X: these files, in Explorer's format.
    Files {
        /// The files and folders.
        paths: Vec<PathBuf>,
        /// Ctrl X: « Preferred DropEffect » says move.
        cut: bool,
    },
    /// Ctrl Shift C, Ctrl Alt C: this text, a line each. What came of it goes to
    /// [`Core::on_copied`].
    Text {
        /// The paths or the names.
        text: String,
        /// Where they were taken.
        from: CopiedFrom,
    },
    /// Ctrl V in tab `tab`: the files on the clipboard are read and handed to
    /// [`Core::on_paste`]; without files, its text or its picture, to [`Core::on_clipped`].
    Paste {
        /// The tab pasted into.
        tab: TabId,
    },
    /// The paste of a cut is done: the clipboard is emptied, as Explorer does.
    Clear,
}

/// Where a text put on the clipboard was taken: what lights up once it is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiedFrom {
    /// The tab.
    pub tab: TabId,
    /// The folder it showed: another one shown since does not light up.
    pub dir: PathBuf,
    /// What was copied of it.
    pub what: CopiedWhat,
    /// Ctrl Alt C: the names, not the paths.
    pub names: bool,
    /// How many.
    pub count: usize,
}

/// What of a tab was copied as text (`{"kind": "row", "row": 3}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum CopiedWhat {
    /// The entry of that row.
    Row {
        /// The row.
        row: u32,
    },
    /// The marked entries.
    Marked,
    /// The open folder (on `..`, or from the menu under the rows).
    Folder,
}

/// The last text the clipboard took, for the view to light up where it was taken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopiedView {
    /// Goes up with each copy: a new number is a new copy, to light up once.
    pub seq: u64,
    /// The tab.
    pub tab: TabId,
    /// What of it.
    pub what: CopiedWhat,
}

/// What a right-click menu or the properties are for, as the shell reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuTarget {
    /// Entries of one folder.
    Items(Vec<PathBuf>),
    /// One item through its own parent: the folder a pane shows (Alt Enter on `..`).
    One(PathBuf),
    /// The empty part of a folder's list.
    Background(PathBuf),
    /// Nothing for the shell, which would go into an archive: the menu has Hold's rows only.
    Own,
}

/// Opens Windows' menu for `target` with Hold's rows (`menu_for`, the engine filling
/// [`MenuFor::Background`]'s `paste`), at `at` in screen pixels (`None`: where the mouse
/// is). What is chosen comes back through [`Core::on_menu`] with `menu`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuJob {
    /// The menu's number: a later menu makes it late.
    pub menu: u64,
    /// What the menu is for.
    pub target: MenuTarget,
    /// Which of Hold's rows it gets.
    pub menu_for: MenuFor,
    /// Where it opens.
    pub at: Option<(i32, i32)>,
    /// Hold's rows of lot 8, after those of `menu_for`: « Étiquette ▸ », « Regrouper par ▸ », or
    /// a menu of their rows alone ([`MenuFor::Alone`]).
    pub more: Vec<ExtraItem>,
}

/// Opens Windows' properties of `target` (Alt Enter).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertiesJob {
    /// The entries, or the folder.
    pub target: MenuTarget,
}

/// What came of a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuChoice {
    /// One of Hold's rows.
    Hold(HoldAction),
    /// « Nouveau ▸ Dossier » of Windows: Hold's F7.
    NewFolder,
    /// Closed, or one of Windows' rows that ran (its result reaches the list through the
    /// watch, out of the undo history).
    Done,
}

/// Where a right-click or the menu key opens the menu (`{"row": 3}`, `"background"`,
/// `"selection"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MenuAt {
    /// A right-click on that row: the marked entries if it is marked, else that entry alone
    /// (the cursor goes there, the marks stay); nothing on `..`.
    Row(u32),
    /// A right-click under the rows: the open folder's menu.
    Background,
    /// Shift F10, the menu key: the selection (the marks, else the cursor's entry); the open
    /// folder's on `..`.
    Selection,
    /// The action « Étiquette » (lot 8, decision 256): its rows alone, for the selection.
    Tag,
    /// The action « Regrouper par » (lot 8, decision 256): its rows alone, for the tab.
    GroupBy,
}

/// A menu of one block of Hold's rows alone (lot 8, decision 256).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Only {
    Tag,
    GroupBy,
}

/// The menu open: what its rows act on.
#[derive(Debug, Clone)]
pub(crate) struct OpenMenu {
    id: u64,
    tab: TabId,
    /// The entries; empty for the open folder's menu.
    sources: Vec<Source>,
    /// The folder shown, when it was inside an archive.
    inside: Option<PathBuf>,
}

impl Core {
    /// Ctrl C, X, V, Ctrl Shift C, Ctrl Alt C, Alt Enter, Shift F10 on the active pane.
    pub(super) fn clip_action(&mut self, action: crate::keymap::Action, fx: &mut Effects) {
        use crate::keymap::Action;
        let (p, t) = self.active();
        let sources = self.selection(p, t);
        let dir = self.tab(p, t).path().to_path_buf();
        match action {
            Action::ClipCopy | Action::ClipCut if !sources.is_empty() => {
                fx.clip.push(ClipJob::Files {
                    paths: sources.into_iter().map(|s| s.path).collect(),
                    cut: action == Action::ClipCut,
                });
            }
            Action::ClipPaste => fx.clip.push(ClipJob::Paste {
                tab: self.tab(p, t).id,
            }),
            Action::CopyPath | Action::CopyNames => {
                let names = action == Action::CopyNames;
                fx.clip.push(self.copy_text(p, t, &sources, names));
            }
            Action::Properties => fx.properties.push(PropertiesJob {
                target: if sources.is_empty() {
                    MenuTarget::One(dir)
                } else {
                    MenuTarget::Items(sources.into_iter().map(|s| s.path).collect())
                },
            }),
            Action::ContextMenu => self.open_menu(p, t, sources, None, fx),
            _ => {}
        }
    }

    /// A right-click on tab `tab`'s list drawn at `generation` (`at`), or the menu key, with
    /// where the menu opens in screen pixels (`None`: at the mouse). See [`MenuAt`].
    pub fn context_menu(
        &mut self,
        tab: TabId,
        generation: u64,
        at: MenuAt,
        screen: Option<(i32, i32)>,
    ) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.drawn(tab, generation) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        let mut only = None;
        let sources = match at {
            MenuAt::Background => Vec::new(),
            MenuAt::Selection => self.selection(p, t),
            MenuAt::Tag => {
                only = Some(Only::Tag);
                self.selection(p, t)
            }
            MenuAt::GroupBy => {
                only = Some(Only::GroupBy);
                Vec::new()
            }
            MenuAt::Row(row) => {
                let list_tab = self.tab(p, t);
                let up = list_tab.up();
                if up && row == 0 {
                    return fx;
                }
                let Some(i) = list_tab.list.index_at(row, up) else {
                    return fx;
                };
                if list_tab.marks.is(i) {
                    self.selection(p, t)
                } else {
                    self.move_cursor(p, t, |_, _| row);
                    let list_tab = self.tab(p, t);
                    let dir = list_tab.path();
                    list_tab
                        .list
                        .entries
                        .get(i as usize)
                        .map(|e| vec![Source::new(dir, &e.name, e.is_dir())])
                        .unwrap_or_default()
                }
            }
        };
        self.open_menu_of(p, t, sources, screen, only, &mut fx);
        self.follow_preview(&mut fx);
        fx
    }

    /// Asks for the menu of `sources` of tab `t` (none: the open folder's).
    fn open_menu(
        &mut self,
        p: usize,
        t: usize,
        sources: Vec<Source>,
        at: Option<(i32, i32)>,
        fx: &mut Effects,
    ) {
        self.open_menu_of(p, t, sources, at, None, fx);
    }

    /// The action « Étiquette » (`tag`) or « Regrouper par » on tab `t`, from a key: its rows
    /// alone, for the selection or the tab, where the mouse is (lot 8, decision 256).
    pub(super) fn only_menu(&mut self, p: usize, t: usize, tag: bool, fx: &mut Effects) {
        let (sources, only) = if tag {
            (self.selection(p, t), Only::Tag)
        } else {
            (Vec::new(), Only::GroupBy)
        };
        self.open_menu_of(p, t, sources, None, Some(only), fx);
    }

    /// Asks for the menu of `sources` of tab `t`, or for the rows of `only` alone (lot 8).
    fn open_menu_of(
        &mut self,
        p: usize,
        t: usize,
        sources: Vec<Source>,
        at: Option<(i32, i32)>,
        only: Option<Only>,
        fx: &mut Effects,
    ) {
        // (a share is no file of Windows' menu, and none of Hold's rows acts on it)
        if self.on_server(p, t) {
            return;
        }
        let tab = self.tab(p, t);
        let (dir, view, tab_id, grouped) =
            (tab.path().to_path_buf(), tab.view, tab.id, tab.group_by);
        let members = self.selects_members(p, t, &sources);
        let inside = (tab.inside() || members).then(|| dir.clone());
        // lot 8 (decision 254): « Étiquette ▸ » for entries of the disk, « Regrouper par ▸ » for the
        // list's background; nothing of them in an archive (its paths are no files of the disk)
        let paths: Vec<PathBuf> = sources.iter().map(|s| s.path.clone()).collect();
        let tag_rows = || ctxmenu::tag_rows(&self.tags.names(), self.tag_ticks(&paths));
        if let Some(only) = only {
            let rows = match only {
                Only::Tag if inside.is_some() || sources.is_empty() => return,
                Only::Tag => tag_rows(),
                Only::GroupBy => ctxmenu::group_rows(grouped),
            };
            self.next_menu += 1;
            let id = self.next_menu;
            self.menu = Some(OpenMenu {
                id,
                tab: tab_id,
                sources,
                inside,
            });
            fx.menus.push(MenuJob {
                menu: id,
                target: MenuTarget::Own,
                menu_for: MenuFor::Alone,
                at,
                more: rows,
            });
            return;
        }
        let more = match (inside.is_some(), sources.is_empty()) {
            (true, _) => Vec::new(),
            (false, true) => ctxmenu::submenu("Regrouper par", ctxmenu::group_rows(grouped)),
            // (« Comparer les deux fichiers » is not offered here for v0.9.12: chosen from
            // Windows' menu it showed nothing, recette 8b.1)
            (false, false) => {
                let program = matches!(sources.as_slice(),
                    [one] if !one.is_dir && crate::shortcuts::is_launchable(&one.name)
                        // (a server's file has no path Windows launches)
                        && crate::shortcuts::program_file(&one.path.to_string_lossy()).is_some());
                let add = program.then(ctxmenu::add_shortcut_row);
                (add.into_iter())
                    .chain(ctxmenu::submenu("Étiquette", tag_rows()))
                    .collect()
            }
        };
        let (target, menu_for) = match sources.as_slice() {
            // (no path of an archive goes to the shell)
            of if inside.is_some() => (MenuTarget::Own, MenuFor::Inside(of.len())),
            [] => (
                MenuTarget::Background(dir),
                MenuFor::Background {
                    view,
                    paste: PasteKind::Nothing,
                },
            ),
            [one] => (
                MenuTarget::Items(vec![one.path.clone()]),
                if one.is_dir {
                    MenuFor::Folder {
                        favorite: self.is_favorite(&one.path),
                    }
                } else if tab.shows_flat() {
                    MenuFor::FlatFile
                } else {
                    MenuFor::File
                },
            ),
            many => (
                MenuTarget::Items(many.iter().map(|s| s.path.clone()).collect()),
                MenuFor::Many(many.len()),
            ),
        };
        self.next_menu += 1;
        let id = self.next_menu;
        self.menu = Some(OpenMenu {
            id,
            tab: tab_id,
            sources,
            inside,
        });
        fx.menus.push(MenuJob {
            menu: id,
            target,
            menu_for,
            at,
            more,
        });
    }

    /// What was chosen in menu `menu`: Hold's rows do Hold's actions on the menu's entries
    /// (spec, « Le menu contextuel »); a late answer (another menu since) is dropped.
    pub fn on_menu(&mut self, menu: u64, choice: MenuChoice) -> Effects {
        let mut fx = Effects::default();
        if self.menu.as_ref().is_none_or(|m| m.id != menu) {
            return fx;
        }
        let Some(open) = self.menu.take() else {
            return fx;
        };
        let Some((p, t)) = self.locate(open.tab) else {
            return fx;
        };
        if choice == MenuChoice::Done {
            return fx;
        }
        let refused = match &open.inside {
            // (the tab went elsewhere meanwhile)
            Some(dir) => {
                // (inside an archive, or on results found in one)
                let tab = self.tab(p, t);
                !((tab.inside() || tab.shows_results()) && path::same(dir, tab.path()))
            }
            // (a menu opened on the disk, answered from inside an archive)
            None => self.refused_inside(p, t),
        };
        if refused {
            return fx;
        }
        let action = match choice {
            MenuChoice::Done => return fx,
            MenuChoice::NewFolder => {
                self.focus(p, t, &mut fx);
                self.begin();
                self.open_create(p, t, DialogKind::NewFolder);
                self.follow_preview(&mut fx);
                return fx;
            }
            MenuChoice::Hold(action) => action,
        };
        self.focus(p, t, &mut fx);
        self.begin();
        let sources = open.sources;
        let paths = || sources.iter().map(|s| s.path.clone()).collect::<Vec<_>>();
        let folder = match sources.as_slice() {
            [one] if one.is_dir => Some(one.path.clone()),
            _ => None,
        };
        match action {
            HoldAction::Cut | HoldAction::Copy if !sources.is_empty() => {
                fx.clip.push(ClipJob::Files {
                    paths: paths(),
                    cut: action == HoldAction::Cut,
                });
            }
            HoldAction::Cut | HoldAction::Copy => {}
            HoldAction::Paste => fx.clip.push(ClipJob::Paste { tab: open.tab }),
            HoldAction::CopyPath => fx.clip.push(self.copy_text(p, t, &sources, false)),
            HoldAction::Rename => {
                if let [one] = sources.as_slice() {
                    self.cursor_on_name(p, t, &one.name);
                    self.rename_begin(p, t);
                }
            }
            HoldAction::Delete => {
                // (as F8: where `delete.default` says)
                let permanent = self.prefs.delete.default == crate::settings::DeleteTo::Permanent;
                self.open_delete_of(p, t, sources.clone(), permanent, &mut fx);
            }
            HoldAction::OpenInNewTab => {
                if let Some(folder) = folder {
                    self.open_dir_in_new_tab(p, t, folder, &mut fx);
                }
            }
            HoldAction::OpenInOtherPane => {
                if let Some(folder) = folder {
                    // Ctrl → from the left pane, Ctrl ← from the right one
                    self.open_dir_in_pane(1 - p.min(1), folder, &mut fx);
                }
            }
            HoldAction::AddFavorite | HoldAction::RemoveFavorite => {
                if let Some(folder) = folder {
                    self.favorite_dir(&folder, action == HoldAction::AddFavorite, &mut fx);
                }
            }
            HoldAction::AddShortcut => {
                if let [one] = sources.as_slice() {
                    let file = one.path.to_string_lossy().into_owned();
                    fx.merge(self.shortcut_add(file));
                }
            }
            HoldAction::ViewDetails => self.tab_mut(p, t).view = View::Details,
            HoldAction::ViewIcons => self.tab_mut(p, t).view = View::Icons,
            HoldAction::Refresh => self.refresh(p, t, &mut fx),
            HoldAction::Open => {
                if let [one] = sources.as_slice()
                    && self.cursor_on_name(p, t, &one.name)
                {
                    let row = self.tab(p, t).cursor.row;
                    self.open_at(p, t, row, &mut fx);
                }
            }
            HoldAction::View => {
                if let [one] = sources.as_slice()
                    && self.cursor_on_name(p, t, &one.name)
                {
                    self.open_viewer();
                }
            }
            HoldAction::CopyToOther => self.copy_out(p, t, sources.clone()),
            HoldAction::Tag(color) => self.tag_paths(&paths(), Some(color)),
            HoldAction::TagClear => self.tag_paths(&paths(), None),
            HoldAction::GroupBy(by) => fx.merge(self.group_by(open.tab, by)),
            HoldAction::CompareFiles => {
                if let [a, b] = sources.as_slice()
                    && self.compare_files.is_none()
                {
                    self.compare_files_open(a.path.clone(), b.path.clone(), None, &mut fx);
                }
            }
            HoldAction::GoToFolder => {
                if let [one] = sources.as_slice()
                    && self.cursor_on_name(p, t, &one.name)
                {
                    self.flat_to_file(p, t, &mut fx);
                }
            }
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// The paths, or the `names`, of `sources` of tab `t` (none: the open folder's), for the
    /// clipboard.
    fn copy_text(&self, p: usize, t: usize, sources: &[Source], names: bool) -> ClipJob {
        let tab = self.tab(p, t);
        let dir = tab.path().to_path_buf();
        // (the drawn row: group headers counted, `None` in a folded group)
        let row_of = |name: &str| tab.list.position(name).map(|n| n + u32::from(tab.up()));
        let what = match sources {
            [] => CopiedWhat::Folder,
            [one] => row_of(&one.name).map_or(CopiedWhat::Marked, |row| CopiedWhat::Row { row }),
            _ => CopiedWhat::Marked,
        };
        ClipJob::Text {
            text: if names {
                names_text(sources, &dir)
            } else {
                paths_text(sources, &dir)
            },
            from: CopiedFrom {
                tab: tab.id,
                dir,
                what,
                names,
                count: sources.len().max(1),
            },
        }
    }

    /// The clipboard took the text taken `from` a tab (`ok`), which then lights up, or it did
    /// not, which the alert line says. Nothing once the tab shows another folder.
    pub fn on_copied(&mut self, from: &CopiedFrom, ok: bool) {
        let Some((p, t)) = self.locate(from.tab) else {
            return;
        };
        if !path::same(&from.dir, self.tab(p, t).path()) {
            return;
        }
        if ok {
            self.copied = Some(CopiedView {
                seq: self.copied.as_ref().map_or(1, |c| c.seq + 1),
                tab: from.tab,
                what: from.what,
            });
        } else {
            self.tab_mut(p, t).alert = Some(messages::copy_text_failed(from.names, from.count));
        }
    }

    /// The files on the clipboard, read for Ctrl V in tab `tab` (`cut`: Ctrl X put them
    /// there): copied, or moved, into its folder without a window, « Si un fichier existe »
    /// asking; those already in that folder are duplicated (`nom (2).ext`) by a copy, left
    /// where they are by a cut. The clipboard is emptied once a cut is pasted. Nothing
    /// without files, nor in a search's results.
    pub fn on_paste(&mut self, tab: TabId, items: Vec<(PathBuf, bool)>, cut: bool) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        // (nothing is pasted into results, without a word, as before lot 8)
        if items.is_empty() || self.tab(p, t).shows_results() || self.refused_inside(p, t) {
            return fx;
        }
        let dir = self.tab(p, t).path().to_path_buf();
        let sources: Vec<Source> = items
            .into_iter()
            .filter_map(|(at, is_dir)| {
                let name = path::file_name(&at)?.to_string();
                Some(Source {
                    path: at,
                    name,
                    is_dir,
                })
            })
            .collect();
        if let Some(s) = sources
            .iter()
            .find(|s| s.is_dir && dest::inside(&dir, &s.path))
        {
            self.tab_mut(p, t).alert = Some(messages::paste_into_itself(&s.name, cut));
            return fx;
        }
        let (here, elsewhere): (Vec<Source>, Vec<Source>) = sources
            .into_iter()
            .partition(|s| path::parent(&s.path).is_some_and(|parent| path::same(&parent, &dir)));
        let mut works = Vec::new();
        // (on SFTP or FTP nothing duplicates: Shift F5's words, the others still pasted)
        let refused = (!here.is_empty() && !cut)
            .then(|| self.duplicate_refusal(&dir))
            .flatten();
        if let Some(text) = &refused {
            self.say(p, t, text);
        } else if !here.is_empty() && !cut {
            works.push(Work::Duplicate {
                sources: here,
                name: None,
            });
        }
        if !elsewhere.is_empty() {
            works.push(Work::Transfer {
                mode: if cut { Mode::Move } else { Mode::Copy },
                sources: elsewhere,
                dest: dir,
                folder: true,
                on_conflict: OnConflict::Ask,
                answers: Vec::new(),
                asked: Vec::new(),
                flat: None,
            });
        }
        for work in works {
            let moves = matches!(
                work,
                Work::Transfer {
                    mode: Mode::Move,
                    ..
                }
            );
            let id = self.start_op(work, tab, Origin::New, false, &mut fx);
            if moves {
                self.clears_clipboard(id);
            }
        }
        self.tick_ops();
        fx
    }

    /// What the clipboard held for a Ctrl V in tab `tab` that found no files on it, read at
    /// `at_ms` (Unix milliseconds): a text or a picture is written as a new file in the tab's
    /// folder, « Texte collé 2026-12-25 11-40.txt » at that local time (`nom (2).ext` if taken,
    /// which the engine finds as it writes), whose rename in place opens once the list shows it;
    /// Ctrl Z sends it to the bin. In an archive or a search's results: « Pas de collage ici. »;
    /// among a server's shares, what they always say. An empty clipboard, or one with formats Hold
    /// does not write, says so.
    pub fn on_clipped(&mut self, tab: TabId, clipped: Clipped, at_ms: i64) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        let content = match clipped {
            // (a text of spaces only is no text: the engine gives none, the rule is kept here too)
            Clipped::Content(Pasted::Text(text)) if text.trim().is_empty() => {
                self.say(p, t, messages::CLIPBOARD_UNKNOWN);
                return fx;
            }
            Clipped::Content(content) => content,
            Clipped::Empty => {
                self.say(p, t, messages::CLIPBOARD_EMPTY);
                return fx;
            }
            Clipped::Unknown => {
                self.say(p, t, messages::CLIPBOARD_UNKNOWN);
                return fx;
            }
        };
        if self.on_server(p, t) {
            self.refused_inside(p, t);
            return fx;
        }
        let shown = self.tab(p, t);
        if shown.inside() || shown.shows_results() {
            self.say(p, t, messages::NO_PASTE_HERE);
            return fx;
        }
        let dir = shown.path().to_path_buf();
        self.write_pasted(p, t, &dir, content, at_ms, &mut fx);
        fx
    }

    /// A text or a picture dropped onto tab `tab` from a program that gives no files (a
    /// browser: decisions 184, 212), or onto `into` (a folder of its list or of the sidebar),
    /// read at `at_ms`: written as Ctrl V writes it, « Texte collé … » or « Image collée … »,
    /// in that folder. Its rename in place opens only when that folder is the tab's. Where a drop
    /// of files is refused (a server's shares, an archive, a search's results) it does nothing:
    /// the drag picture said why ([`content_hint`](Self::content_hint)).
    pub fn on_dropped_content(
        &mut self,
        tab: TabId,
        into: Option<PathBuf>,
        content: Pasted,
        at_ms: i64,
    ) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        if let Some(DropTarget::Folder(dir)) = self.drop_target(tab, into.as_deref()) {
            self.write_pasted(p, t, &dir, content, at_ms, &mut fx);
        }
        fx
    }

    /// Writes `content` as a new file in `dir`, for tab `t`.
    fn write_pasted(
        &mut self,
        p: usize,
        t: usize,
        dir: &Path,
        content: Pasted,
        at_ms: i64,
        fx: &mut Effects,
    ) {
        let tab = self.tab(p, t).id;
        let name = paste::file_name(&content, at_ms, &*self.env.tz);
        let path = path::join(dir, &name);
        self.start_op(Work::Paste { path, content }, tab, Origin::New, false, fx);
        self.tick_ops();
    }

    /// The rename in place of the file a paste made in tab `t` opens, if the list shows it now
    /// (else it waits for the watch to bring it). Another folder shown since, or a field or a
    /// window open there, and it is given up.
    pub(super) fn rename_made(&mut self, p: usize, t: usize) {
        let tab = self.tab(p, t);
        let Some((dir, name)) = tab.rename_made.clone() else {
            return;
        };
        if !path::same(&dir, tab.path()) || tab.rename.is_some() || self.has_own_window() {
            self.tab_mut(p, t).rename_made = None;
            return;
        }
        let shown = (tab.list.order.iter())
            .any(|&i| (tab.list.entries.get(i as usize)).is_some_and(|e| *e.name == *name));
        if !shown {
            return;
        }
        self.tab_mut(p, t).rename_made = None;
        if self.cursor_on_name(p, t, &name) {
            self.rename_begin(p, t);
        }
    }

    /// The cursor of tab `t` on the entry named `name`; false when the list has it no more.
    fn cursor_on_name(&mut self, p: usize, t: usize, name: &str) -> bool {
        let tab = self.tab_mut(p, t);
        tab.cursor = Cursor::on(Target::Entry(Arc::from(name)));
        tab.find_cursor();
        let there = tab.list.entry_at(tab.cursor.row, tab.up());
        there.is_some_and(|e| *e.name == *name)
    }
}

/// Ctrl Shift C's text: the selection's full paths, a line each; the folder on `..`.
fn paths_text(sources: &[Source], dir: &Path) -> String {
    if sources.is_empty() {
        return dir.to_string_lossy().into_owned();
    }
    sources
        .iter()
        .map(|s| s.path.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Ctrl Alt C's text: the selection's names, a line each; the folder's name on `..`.
fn names_text(sources: &[Source], dir: &Path) -> String {
    if sources.is_empty() {
        return path::file_name(dir)
            .map_or_else(|| dir.to_string_lossy().into_owned(), str::to_string);
    }
    sources
        .iter()
        .map(|s| s.name.clone())
        .collect::<Vec<_>>()
        .join("\n")
}
