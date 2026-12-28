//! Inside archives (lot 4): where a tab is, how one is entered, and what is not done there.
//!
//! A tab's place is what its listing says ([`Core::on_place`]). Before that the state keeps what
//! it knows itself: the file it just entered, or an archive a tab is in already.
//!
//! Nothing is written inside an archive, and no path of one is handed to Windows, whose shell
//! would go into a zip and change it. The keys are refused by [`Core::refused_key`], every other
//! way to write by [`Core::refused_inside`], both before anything is done.
//! What the state cannot know (a destination typed, a hidden pane's folder), the operation's
//! worker looks at on the disk before it starts (`hold-engine`).

use std::path::{Path, PathBuf};

use super::intents::Step;
use super::tab::{Cursor, Fallback, ListState, Target};
use super::{Core, Effects, LookJob};
use crate::archive::{ArchivePlace, Place, opens_on_enter, results_id};
use crate::entry::Entry;
use crate::keymap::Action;
use crate::listing::TabId;
use crate::messages::{self, Alert};
use crate::ops::{Member, Mode, Source, Work};
use crate::path;
use crate::programs::is_program;
use crate::search::messages as search_text;

impl Core {
    /// Where the folder of tab `tab`'s listing `generation` is: told before the entries, and
    /// again when more is known (an archive's kind, once it is read). Returns whether the state
    /// changed; dropped when late.
    pub fn on_place(&mut self, tab: TabId, generation: u64, mut place: Place) -> bool {
        let Some((p, t)) = self.locate(tab) else {
            return false;
        };
        let tab = self.tab_mut(p, t);
        // (a search's results are where the state says: the listing knows no more of them)
        if crate::archive::results_id(tab.path()).is_some() {
            return false;
        }
        // (read again: it is still called what it was)
        if let (Place::Archive(new), Some(old)) = (&mut place, tab.place.archive())
            && new.kind.is_empty()
            && path::same(&new.file, &old.file)
        {
            new.kind.clone_from(&old.kind);
        }
        if tab.awaiting != generation {
            return false;
        }
        // (the folder opened: no more steps on the way to its server)
        tab.step = None;
        // (a folder of the disk the tab arrives in: first of the recent folders)
        let mut arrived = None;
        match &place {
            Place::Results(_) => tab.reached = None,
            Place::Disk => {
                let here = tab.path().to_path_buf();
                if !(tab.reached.as_ref()).is_some_and(|r| path::same(r, &here)) {
                    tab.reached = Some(here.clone());
                    arrived = Some(here.clone());
                }
                tab.on_disk = Some(here);
            }
            // (what is told to be the archive, or in it, is no folder of the disk any more)
            Place::Archive(a) => {
                tab.reached = None;
                let within = |d: &PathBuf| path::below(&a.file, d).is_some();
                if tab.on_disk.as_ref().is_some_and(within) {
                    tab.on_disk = None;
                }
            }
        }
        let moved = tab.place != place;
        if moved {
            tab.place = place;
        }
        let noted = arrived.is_some_and(|d| crate::recents::note(&mut self.recent_folders, &d));
        moved || noted
    }

    /// Whether the archives' passwords the engine keeps are to be forgotten now:
    /// « Jamais retenus » (`archives.rememberPasswords`), and nothing uses an archive any more:
    /// no tab inside one, no operation running or waiting, no password asked.
    pub fn forgets_passwords(&self) -> bool {
        self.prefs.archives.remember_passwords == crate::settings::RememberPasswords::Never
            && !self.in_archives()
            && self.asks.is_empty()
            && self.ops_idle()
    }

    /// Whether a tab is inside an archive: the tables read are worth keeping.
    pub fn in_archives(&self) -> bool {
        self.panes
            .iter()
            .flat_map(|pane| &pane.tabs)
            .any(|t| matches!(t.place, Place::Archive(_)))
    }

    /// Where tab `t`'s folder is, before its listing says: in the archive it is in already, or
    /// one another tab is in (of a pane shown: a hidden one is not kept up to date).
    pub(super) fn place_known(&self, p: usize, t: usize) -> Place {
        if let Some(place) = self.results_known(p, t) {
            return place;
        }
        let tab = self.tab(p, t);
        let others = self.panes[..self.shown()].iter().flat_map(|p| &p.tabs);
        let known: Vec<ArchivePlace> = std::iter::once(&tab.place)
            .chain(others.map(|t| &t.place))
            .filter_map(|place| place.at(tab.path()))
            .collect();
        // (one whose kind is read, rather)
        let best = known.iter().find(|a| !a.kind.is_empty()).or(known.first());
        best.map_or(Place::Disk, |a| Place::Archive(a.clone()))
    }

    /// Ctrl PgDn: into the folder under the cursor, or the archive; for a file whose name is not
    /// one that Enter enters, its content is looked at first ([`on_looked`](Self::on_looked)).
    pub(super) fn enter_cursor(&mut self, p: usize, t: usize, fx: &mut Effects) {
        let tab = self.tab(p, t);
        let Some(entry) = tab.list.entry_at(tab.cursor.row, tab.up()) else {
            return;
        };
        let at = path::join(tab.path(), &entry.name);
        if entry.is_dir() {
            self.go(p, t, Step::To(at), fx);
        } else if tab.inside() || tab.result_member(&entry.name).is_some() {
            // (an archive in an archive is a file like another)
        } else if opens_on_enter(&entry.name) {
            self.go(p, t, Step::Into(at), fx);
        } else {
            fx.look.push(LookJob {
                tab: tab.id,
                path: at,
            });
        }
    }

    /// The content of the file at `path` was looked at for tab `tab` (Ctrl PgDn): the tab enters
    /// it if it is an archive. Nothing when the cursor has left it since, or the tab is not
    /// shown any more.
    pub fn on_looked(&mut self, tab: TabId, path: PathBuf, is_archive: bool) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab).filter(|&(p, _)| p < self.shown()) else {
            return fx;
        };
        let tab = self.tab(p, t);
        let still = tab.list.state == ListState::Ready
            && matches!(&tab.cursor.target,
                Target::Entry(name) if path::same(&path::join(tab.path(), name), &path));
        if is_archive && still {
            // (as any action: a rename begun meanwhile closes, the alert goes)
            let tab = self.tab_mut(p, t);
            tab.rename = None;
            tab.alert = None;
            self.go(p, t, Step::Into(path), &mut fx);
            self.follow_preview(&mut fx);
        }
        fx
    }

    /// Whether tab `t` lists a server's shares (or WSL's distributions).
    pub(super) fn on_server(&self, p: usize, t: usize) -> bool {
        path::server(self.tab(p, t).path()).is_some()
    }

    /// Whether tab `t` is inside an archive or on a server's shares, where the command asked is
    /// not done, and the alert line says so. Every command that writes asks this first.
    pub(super) fn refused_inside(&mut self, p: usize, t: usize) -> bool {
        if self.on_server(p, t) {
            let wsl = path::is_wsl(self.tab(p, t).path());
            let text = match wsl {
                true => messages::DISTRIBUTIONS_READ_ONLY,
                false => messages::SHARES_READ_ONLY,
            };
            self.say(p, t, text);
            return true;
        }
        let inside = self.in_archive(p, t);
        if inside {
            let text = match self.editing(p, t) {
                Some(_) => messages::NOT_IN_ARCHIVE,
                None => messages::ARCHIVE_READ_ONLY,
            };
            self.say(p, t, text);
        }
        inside
    }

    /// The archive Hold changes that tab `t` is in (lot 8), its folder there: its keys F7, F2,
    /// Shift F6, F8 and Shift Delete change it. `None` elsewhere, in one it does not change, and
    /// for results found in archives.
    pub(super) fn editing(&self, p: usize, t: usize) -> Option<ArchivePlace> {
        let tab = self.tab(p, t);
        let place = tab.place.archive().filter(|a| a.editable && tab.inside())?;
        (!self.selects_members(p, t, &self.selection(p, t))).then(|| place.clone())
    }

    /// Whether what tab `t`'s keys act on is inside an archive: the tab is, or a result selected
    /// was found in one (with results of the disk too: what is refused in an archive is
    /// refused for all of them).
    pub(super) fn in_archive(&self, p: usize, t: usize) -> bool {
        let tab = self.tab(p, t);
        // (only results are found in archives: the entries marked elsewhere are not gone through)
        tab.inside() || (tab.shows_results() && self.selects_members(p, t, &self.selection(p, t)))
    }

    /// Whether some of `sources`, entries of tab `t`, are results found in an archive.
    pub(super) fn selects_members(&self, p: usize, t: usize, sources: &[Source]) -> bool {
        let tab = self.tab(p, t);
        sources.iter().any(|s| tab.result_member(&s.name).is_some())
    }

    /// Whether `action` is not done because tab `t` is inside an archive, said in the alert line;
    /// Alt Enter does nothing, without a word.
    pub(super) fn refused_key(&mut self, p: usize, t: usize, action: Action) -> bool {
        // (Ctrl C, Ctrl X from SFTP, FTP or S3: no other program could take the files; spec,
        // « Ce qui change selon le type », recette 3.8)
        if matches!(action, Action::ClipCopy | Action::ClipCut)
            && let Some(text) = self.clipboard_refusal(self.tab(p, t).path())
        {
            self.say(p, t, &text);
            return true;
        }
        match action {
            // (the gestures of folders in an archive Hold changes, lot 8)
            Action::NewFolder
            | Action::Delete
            | Action::DeletePermanent
            | Action::RenameInPlace
                if self.editing(p, t).is_some() =>
            {
                false
            }
            Action::Compress
            | Action::MoveToOther
            | Action::NewFolder
            | Action::NewFile
            | Action::Delete
            | Action::DeletePermanent
            | Action::Duplicate
            | Action::RenameInPlace
            | Action::ClipCut => self.refused_inside(p, t),
            // (in an archive, what the clipboard holds says what is refused, once it is read:
            // files, read only; a text or a picture, « Pas de collage ici. »)
            Action::ClipPaste => self.on_server(p, t) && self.refused_inside(p, t),
            // (out of an archive, F5 copies; a share is copied from inside it)
            Action::CopyToOther | Action::ClipCopy if self.on_server(p, t) => {
                self.refused_inside(p, t)
            }
            Action::Properties | Action::ContextMenu if self.on_server(p, t) => true,
            Action::ClipCopy if self.in_archive(p, t) => {
                self.say(p, t, messages::COPY_OUT_INSTEAD);
                true
            }
            Action::Properties => self.in_archive(p, t),
            _ => false,
        }
    }

    /// F5 inside an archive, and its menu's « Copier vers l'autre volet »: the Copy window for
    /// `sources`, entries of tab `t`'s folder, which come out of it. Results found in more than
    /// one folder of an archive, or with results of the disk, come out of none: nothing opens.
    pub(super) fn copy_out(&mut self, p: usize, t: usize, sources: Vec<Source>) {
        if self.selects_members(p, t, &sources) && self.members(p, t, &sources).is_none() {
            // (results of two archives, or of an archive and the disk; or of two folders of one
            // archive: one extraction has one folder to start from)
            let tab = self.tab(p, t);
            let files: Vec<_> = sources
                .iter()
                .map(|s| tab.result_member(&s.name).map(|a| a.file.clone()))
                .collect();
            let one_archive = files
                .iter()
                .all(|f| matches!((f, &files[0]), (Some(a), Some(b)) if path::same(a, b)));
            let text = if one_archive {
                search_text::ONE_ARCHIVE_FOLDER_AT_A_TIME
            } else {
                search_text::ONE_ARCHIVE_AT_A_TIME
            };
            self.say(p, t, text);
            return;
        }
        self.open_transfer_of(p, t, Mode::Copy, sources);
    }

    /// What comes out of the archive tab `t` is in, for `sources`, entries of its folder; or of
    /// the folder of an archive results selected were found in. `None` on the disk, and for
    /// sources of more than one such folder.
    pub(super) fn members(&self, p: usize, t: usize, sources: &[Source]) -> Option<Out> {
        let tab = self.tab(p, t);
        let mut places = Vec::with_capacity(sources.len());
        for s in sources {
            places.push(tab.archive_of(&s.name)?);
        }
        let (place, _) = places.first()?;
        let one = |a: &ArchivePlace| path::same(&a.file, &place.file) && a.inner == place.inner;
        if !places.iter().all(|(a, _)| one(a)) {
            return None;
        }
        let members = sources.iter().zip(&places).map(|(s, (_, name))| {
            let entries = tab.list.entries.iter();
            let entry = entries.into_iter().find(|e| *e.name == *s.name);
            let size = entry.filter(|e| !e.is_dir()).map_or(0, |e| e.size);
            member(place, name, s.is_dir, size)
        });
        Some(Out {
            members: members.collect(),
            archive: place.file.clone(),
            base: place.inner.clone(),
        })
    }

    /// Enter on the file `entry` of an archive (the viewer's button, the menu's « Ouvrir »): a
    /// temporary copy of it, opened with its program. A program is never run from there (the
    /// owner's decision of 2026-12-22): nothing is extracted, and the alert line says so.
    pub(super) fn open_member(&mut self, p: usize, t: usize, entry: &Entry, fx: &mut Effects) {
        if is_program(entry.shown_name(), &self.env.vars.expand("%PATHEXT%")) {
            self.say(p, t, messages::PROGRAM_NOT_RUN);
            return;
        }
        let tab = self.tab(p, t);
        let (id, Some((place, name))) = (tab.id, tab.archive_of(&entry.name)) else {
            return;
        };
        let work = Work::OpenMember {
            member: member(&place, name, false, entry.size),
            archive: place.file,
        };
        self.start_once(work, id, fx);
    }

    /// Says `text` in tab `t`'s alert line.
    pub(super) fn say(&mut self, p: usize, t: usize, text: &str) {
        self.tab_mut(p, t).alert = Some(messages::sentence(text));
    }

    /// « Annuler » in the password window of `archive`, which tab `t` was entering: the tab goes
    /// back to where it was, or to the archive's folder when it was nowhere (the session, a
    /// folder passed in). No alert.
    pub(super) fn leave_unread(&mut self, p: usize, t: usize, archive: &Path, fx: &mut Effects) {
        let dir = self.tab(p, t).path().to_path_buf();
        if self.goes_back(p, t) && self.stuck_in(p, t, &dir).is_none() {
            self.go_back(p, t, dir, None, fx);
            return;
        }
        self.leave_archive(p, t, archive, None, fx);
    }

    /// The archive tab `t` cannot be left from, one folder up after another: its folder `dir` could
    /// not be read, and there is nowhere good to go back to. That is nowhere at all, a list that
    /// itself failed, or a folder under `dir`, which every try to go up would bring back.
    pub(super) fn stuck_in(&self, p: usize, t: usize, dir: &Path) -> Option<PathBuf> {
        let tab = self.tab(p, t);
        let archive = &tab.place.archive()?.file;
        path::below(archive, dir)?;
        let good = match &tab.fallback {
            Some(Fallback::Restore(saved)) => {
                let under = path::below(dir, saved.history.current());
                saved.list.state != ListState::Failed && under.is_none_or(|rest| rest.is_empty())
            }
            _ => self.goes_back(p, t),
        };
        (!good).then(|| archive.clone())
    }

    /// Tab `t` goes to the folder of `archive`, the cursor on it, with `alert`.
    pub(super) fn leave_archive(
        &mut self,
        p: usize,
        t: usize,
        archive: &Path,
        alert: Option<Alert>,
        fx: &mut Effects,
    ) {
        let (Some(up), Some(name)) = (path::parent(archive), path::file_name(archive)) else {
            return;
        };
        let tab = self.tab_mut(p, t);
        tab.fallback = None;
        tab.history.replace_current(up);
        tab.cursor = Cursor::on(Target::Entry(name.into()));
        tab.marks.clear();
        tab.filter = None;
        tab.filter_first = false;
        tab.unfiltered = None;
        if alert.is_some() {
            tab.alert = alert;
        }
        self.list(p, t, fx);
    }

    /// The folder of the disk tab `t` is in: inside an archive, the archive's; for results, the
    /// folder the tab was on before the search, which it is on again closed or restarted.
    pub(super) fn disk_folder(&self, p: usize, t: usize) -> PathBuf {
        let tab = self.tab(p, t);
        if results_id(tab.path()).is_some() {
            return tab.kept_path().to_path_buf();
        }
        folder_on_disk(&tab.place, tab.path())
    }
}

/// What an operation takes out of an archive.
#[derive(Debug, Clone)]
pub(super) struct Out {
    pub archive: PathBuf,
    pub members: Vec<Member>,
    /// The folder they are in.
    pub base: String,
}

/// The entry `name` of the folder `place` of an archive.
pub(super) fn member(place: &ArchivePlace, name: &str, is_dir: bool, size: u64) -> Member {
    Member {
        path: match place.inner.as_str() {
            "" => name.to_string(),
            inner => format!("{inner}/{name}"),
        },
        is_dir,
        size,
    }
}

/// The folder of the disk that shows `path`, which is at `place`: itself, or its archive's.
pub(super) fn folder_on_disk(place: &Place, path: &Path) -> PathBuf {
    place
        .archive()
        .and_then(|a| path::parent(&a.file))
        .unwrap_or_else(|| path.to_path_buf())
}
