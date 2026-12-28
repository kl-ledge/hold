//! The quick view (Ctrl Q), the viewer (F3) and the editor (F4) (lot 4). One request at a
//! time serves both views: the entry under the active pane's cursor. The state asks
//! ([`Effects::preview`]), the engine waits for the cursor to rest, reads, and answers
//! through [`Core::on_preview`]; the previous content stays, under its own name, until then.
//! Nothing here touches the disk, and [`Content`] describes: the text and the bytes never
//! enter the state.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::archives::member;
use super::passwords::Waiting;
use super::tab::{DirSize, ListState, Target};
use super::{Core, Effects, View};
use crate::entry::Entry;
use crate::format::{datetime_fr, size_fr};
use crate::icons;
use crate::keymap::Action;
use crate::listing::TabId;
use crate::messages;
use crate::ops::Member;
use crate::path;
use crate::preview::{MEMBER_QUICK_MAX, MEMBER_VIEWER_MAX, type_name};
use crate::snapshot::{PreviewView, ViewerView};

/// A preview asked for: its content is served under this token and no other, never by path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ViewToken(pub u64);

/// Reads an entry for the quick view or the viewer; what it is comes back through
/// [`Core::on_preview`] with `token`. Tokens only grow: a job of a smaller one is late.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewJob {
    /// Given back with the content.
    pub token: ViewToken,
    /// The file or the folder.
    pub path: PathBuf,
    /// Its entry in the list.
    pub entry: Entry,
    /// The archive it is in, and where: `path` is then no path of the disk.
    pub member: Option<(PathBuf, Member)>,
    /// The most bytes a member may have to be decoded.
    pub limit: u64,
    /// A text is read in this encoding (`viewer.encoding`); `None`: as it is found.
    pub encoding: Option<crate::preview::Encoding>,
}

/// Opens a file in the editor, without administrator rights (F4, Shift F4). A failure comes
/// back through [`Core::on_launch_failed`] with `tab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditJob {
    /// The tab it was asked from, where the alert goes.
    pub tab: TabId,
    /// The file.
    pub path: PathBuf,
    /// The settings' `editor`, a program's path; `None` for Notepad.
    pub editor: Option<String>,
}

/// What a preview shows. The view asks for the text and the bytes themselves with the token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Content {
    /// « Lecture… »: the reading takes more than 300 ms.
    Reading,
    /// Text.
    Text {
        /// `Début du fichier : 2 Mo sur 480 Mo`, when it is not whole.
        note: Option<String>,
    },
    /// An image.
    Image {
        /// Its width in pixels, when known.
        width: Option<u32>,
        /// Its height in pixels, when known.
        height: Option<u32>,
    },
    /// A PDF.
    Pdf {
        /// The width and height of each page.
        pages: Vec<[f32; 2]>,
    },
    /// A video or a sound (decisions 167 to 170): played from `hold-view://…/<token>/media`, by
    /// pieces; a sound's cover, if it has one, at `…/<token>/image`. Its duration, size and codecs
    /// are among the facts. The view asks the WebView whether it reads `mime`.
    Media {
        /// Its container's MIME type (`video/mp4`, `audio/flac`, `video/x-matroska`…).
        mime: String,
        /// A video; `false`: a sound.
        video: bool,
    },
    /// Only the details: the icon and the facts.
    Info {
        /// A sentence with them (`Ce fichier est en ligne seulement.`).
        line: Option<String>,
    },
    /// The file could not be read.
    Failed {
        /// The whole sentence.
        message: String,
    },
}

/// What a request is for, whichever view shows it: another one is asked when any of it changes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Subject {
    folder: PathBuf,
    entry: Entry,
    /// In an archive, and where: no path of the disk leads to it.
    member: Option<(PathBuf, Member)>,
}

/// What the views show.
#[derive(Debug, Clone)]
struct Shown {
    token: ViewToken,
    item: Item,
    content: Content,
    /// What the engine adds to the entry's own facts.
    facts: Vec<[String; 2]>,
}

#[derive(Debug, Clone)]
enum Item {
    Entry(Subject),
    /// The cursor is on `..`, or on nothing (an empty list without `..`, a folder whose
    /// entries have not come in).
    None {
        folder: PathBuf,
        parent: bool,
    },
}

/// The previews' part of the state.
#[derive(Debug, Default)]
pub(crate) struct Previews {
    /// The quick view is open, in the place of the inactive pane (of the second one with a
    /// single pane). Never saved.
    pub quick: bool,
    /// The viewer is open, above the panes, on an entry of this folder: it closes when the
    /// active tab leaves it.
    viewer: Option<PathBuf>,
    /// The viewer is open on files of its own, not on the cursor's entry: F3 in « Comparer les
    /// dossiers » (lot 8). Takes the place of `viewer`.
    forced: Option<Forced>,
    last_token: u64,
    /// The last request, answered or not.
    asked: Option<(ViewToken, Subject)>,
    /// Its limit ([`PreviewJob::limit`]).
    limit: u64,
    /// The last request that needed a password.
    locked: Option<ViewToken>,
    shown: Option<Shown>,
}

/// The files the viewer shows when no pane's cursor gives them ([`Previews::forced`]): one or
/// two, the one shown first. « Précédent » and « Suivant » go from one to the other.
#[derive(Debug, Clone)]
struct Forced {
    files: Vec<Subject>,
    on: usize,
}

/// Where the preview goes next.
enum Next {
    /// The cursor's entry has not come in yet: what is shown stays.
    Wait,
    /// On `..` or the root's row (`true`), or on nothing.
    Nothing(PathBuf, bool),
    Entry(Subject),
}

impl Core {
    /// What the engine read for `token`: shown if it is the last request, dropped if late.
    /// `facts` are those only the reading gives (`Dimensions`, `Pages`, a folder's counts):
    /// the type, the size and the date are the state's.
    pub fn on_preview(&mut self, token: ViewToken, content: Content, facts: Vec<[String; 2]>) {
        if let Some((asked, subject)) = &self.preview.asked
            && *asked == token
        {
            self.preview.shown = Some(Shown {
                token,
                item: Item::Entry(subject.clone()),
                content,
                facts,
            });
        }
    }

    /// The member asked for with `token` needs its archive's password; `wrong`: the one known is
    /// not its own. Comes before its content.
    /// The viewer asks for it; the quick view never does.
    pub fn on_preview_locked(&mut self, token: ViewToken, wrong: bool) {
        let Some((asked, subject)) = &self.preview.asked else {
            return;
        };
        let Some((archive, _)) = subject.member.as_ref().filter(|_| *asked == token) else {
            return;
        };
        let archive = archive.clone();
        self.preview.locked = Some(token);
        if self.viewing() {
            self.ask_password(archive, wrong, Waiting::Preview(token));
        }
    }

    /// Whether the quick view, open, is on a video or a sound.
    pub(super) fn quick_has_media(&self) -> bool {
        let shown = self.preview.shown.as_ref();
        self.preview.quick && shown.is_some_and(|s| matches!(s.content, Content::Media { .. }))
    }

    /// Whether the viewer still wants what was asked with `token`.
    pub(super) fn views_member(&self, token: ViewToken) -> bool {
        let asked = self.preview.asked.as_ref();
        self.viewing() && asked.is_some_and(|(t, _)| *t == token)
    }

    /// The password of `archive` is known: its member shown, which needed it, is read again by the
    /// next [`follow_preview`](Self::follow_preview).
    pub(super) fn unlock_preview(&mut self, archive: &Path) {
        let its = |(token, s): &(ViewToken, Subject)| {
            self.preview.locked == Some(*token)
                && s.member
                    .as_ref()
                    .is_some_and(|(a, _)| path::same(a, archive))
        };
        if self.preview.asked.as_ref().is_some_and(its) {
            self.preview.asked = None;
        }
    }

    /// What was asked with `token` cannot be read: `why`.
    pub(super) fn preview_failed(&mut self, token: ViewToken, why: &str) {
        let message = messages::read_failed(false, why);
        self.on_preview(token, Content::Failed { message }, Vec::new());
    }

    /// Whether what was asked for is worth asking again now that `limit` bytes may be decoded: not
    /// when it came whole.
    fn worth_more(&self, token: ViewToken, subject: &Subject, limit: u64) -> bool {
        let size = subject.entry.size;
        let shown = self.preview.shown.as_ref();
        let came = shown.is_some_and(|s| s.token == token && s.content != Content::Reading);
        subject.member.is_some()
            && !subject.entry.is_dir()
            && limit > self.preview.limit
            // (0: a compressed file too big for its size to be known)
            && (!came || size > self.preview.limit || size == 0 || self.preview.locked == Some(token))
    }

    /// The viewer goes `delta` files down the list (up when negative), folders skipped, as
    /// far as there are any; the pane's cursor goes with it.
    pub fn viewer_step(&mut self, delta: i32) -> Effects {
        let mut fx = Effects::default();
        if let Some(forced) = &mut self.preview.forced {
            // (two files at most: either way is the other one)
            if delta != 0 && forced.files.len() > 1 {
                forced.on = (forced.on + 1) % forced.files.len();
                self.follow_preview(&mut fx);
            }
            return fx;
        }
        if self.viewing()
            && let Some(row) = self.neighbour(delta)
        {
            self.begin();
            let (p, t) = self.active();
            // (a file renamed under the viewer, and left since, does not call the cursor back)
            self.tab_mut(p, t).expect = None;
            self.move_cursor(p, t, |_, _| row);
            self.follow_preview(&mut fx);
        }
        fx
    }

    /// The viewer closes; the cursor stays on the last file it showed.
    pub fn viewer_close(&mut self) -> Effects {
        let mut fx = Effects::default();
        self.preview.viewer = None;
        self.preview.forced = None;
        self.follow_preview(&mut fx);
        fx
    }

    /// Enter in the viewer, its « Ouvrir » button: the file opens with its default program,
    /// the viewer staying; a folder opens in its pane, the viewer closed. Nothing while the
    /// list is read again and the entry shown has not come back.
    pub fn viewer_open_file(&mut self) -> Effects {
        let mut fx = Effects::default();
        if let Some(path) = self.forced_file() {
            let (p, t) = self.active();
            fx.open.push(super::OpenJob {
                tab: self.tab(p, t).id,
                name: path::file_name(&path).unwrap_or_default().to_string(),
                path,
                from_archive: false,
            });
            return fx;
        }
        if !self.viewing() || !self.cursor_is_in() {
            return fx;
        }
        let (p, t) = self.active();
        let tab = self.tab(p, t);
        let row = tab.cursor.row;
        let entry = tab.list.entry_at(row, tab.up());
        let is_dir = entry.is_some_and(Entry::is_dir);
        // (a result found in an archive: its temporary copy, as in the archive)
        let member = entry.filter(|e| !e.is_dir() && tab.result_member(&e.name).is_some());
        let member = member.cloned();
        if is_dir {
            self.preview.viewer = None;
        }
        self.begin();
        match member {
            Some(e) => self.open_member(p, t, &e, &mut fx),
            None => self.open_at(p, t, row, &mut fx),
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// The file of the icon key the previews show, for the icon service, as
    /// [`RowsPage::paths`](crate::rows::RowsPage::paths) gives those of a page of rows; `None`
    /// for a type's icon, or without a preview.
    pub fn preview_icon(&self) -> Option<(String, PathBuf)> {
        let Item::Entry(s) = &self.preview.shown.as_ref()?.item else {
            return None;
        };
        let (key, path) = self.icon_of(s);
        Some((key, path?))
    }

    /// A key while the viewer is open: its own ones, and nothing reaches the panes.
    pub(super) fn viewer_action(&mut self, action: Action) -> Effects {
        let mut fx = Effects::default();
        match action {
            Action::ViewerPrevious => return self.viewer_step(-1),
            Action::ViewerNext => return self.viewer_step(1),
            Action::ViewerOpen => return self.viewer_open_file(),
            Action::ViewerClose | Action::View | Action::QuickView => return self.viewer_close(),
            Action::Edit => match self.forced_file() {
                Some(path) => {
                    let (p, t) = self.active();
                    self.edit(self.tab(p, t).id, path, &mut fx);
                }
                None => {
                    self.begin();
                    self.edit_cursor(&mut fx);
                }
            },
            Action::Quit => self.quit(&mut fx),
            // the zoom and the scroll are the view's
            _ => {}
        }
        fx
    }

    /// F3: the entry under the cursor, the marks not counting; nothing on `..`.
    pub(super) fn open_viewer(&mut self) {
        self.preview.forced = None;
        if let Next::Entry(subject) = self.next_preview() {
            self.preview.viewer = Some(subject.folder);
            // (what an operation made just before does not take the cursor from the viewer)
            let (p, t) = self.active();
            self.tab_mut(p, t).expect = None;
        }
    }

    /// The viewer opens on files of its own, `files[0]` first, the panes' cursors left where
    /// they are; another viewer closes. « Précédent » and « Suivant » go to the other file.
    pub(super) fn open_viewer_on(&mut self, files: Vec<(PathBuf, Entry)>, fx: &mut Effects) {
        if files.is_empty() {
            return;
        }
        let files = (files.into_iter())
            .map(|(folder, entry)| Subject {
                folder,
                entry,
                member: None,
            })
            .collect();
        self.preview.viewer = None;
        self.preview.forced = Some(Forced { files, on: 0 });
        self.follow_preview(fx);
    }

    /// The file the viewer shows when it is open on files of its own.
    fn forced_file(&self) -> Option<PathBuf> {
        let forced = self.preview.forced.as_ref()?;
        let s = &forced.files[forced.on];
        Some(path::join(&s.folder, &s.entry.name))
    }

    /// Whether the viewer is open.
    pub(super) fn viewing(&self) -> bool {
        self.preview.viewer.is_some() || self.preview.forced.is_some()
    }

    /// Whether the viewer is open on the active pane's cursor (not on files of its own).
    pub(super) fn viewing_cursor(&self) -> bool {
        self.preview.viewer.is_some()
    }

    /// The file or folder the viewer is on, while it is open.
    pub(super) fn viewed(&self) -> Option<PathBuf> {
        if let Some(path) = self.forced_file() {
            return Some(path);
        }
        let folder = self.preview.viewer.as_ref()?;
        let (p, t) = self.active();
        match &self.tab(p, t).cursor.target {
            Target::Entry(name) => Some(path::join(folder, name)),
            Target::Top | Target::Root | Target::Group(_) => None,
        }
    }

    /// The viewer's encoding changed: what it shows is read again.
    pub(super) fn reread_preview(&mut self, fx: &mut Effects) {
        if self.preview.asked.take().is_some() {
            self.follow_preview(fx);
        }
    }

    /// Ctrl R: a preview that failed is read again; any other is what the disk holds.
    pub(super) fn retry_preview(&mut self) {
        if self
            .preview
            .shown
            .as_ref()
            .is_some_and(|s| matches!(s.content, Content::Failed { .. }))
        {
            self.preview.asked = None;
        }
    }

    /// F4: the file under the cursor in the editor; nothing on a folder or `..`, nor while the
    /// cursor's entry has not come in. Refused in an archive, whatever is under the cursor.
    pub(super) fn edit_cursor(&mut self, fx: &mut Effects) {
        let (p, t) = self.active();
        if self.refused_inside(p, t) || !self.cursor_is_in() {
            return;
        }
        let tab = self.tab(p, t);
        if let Some(e) = tab.list.entry_at(tab.cursor.row, tab.up())
            && !e.is_dir()
        {
            let at = path::join(tab.path(), &e.name);
            let id = tab.id;
            // (a server's file: received in an edition's copy first, which then opens)
            if crate::remote::RemoteLocation::from_path(&at).is_some() {
                let size = e.size;
                let work = crate::ops::Work::ReceiveToEdit { file: at, size };
                self.start_once(work, id, fx);
                return;
            }
            self.edit(id, at, fx);
        }
    }

    /// Asks for `path` in the editor.
    pub(super) fn edit(&self, tab: TabId, path: PathBuf, fx: &mut Effects) {
        fx.edit.push(EditJob {
            tab,
            path,
            editor: self.editor.clone(),
        });
    }

    /// A command is for pane `to`: when the quick view or the measure hides it, it closes (a
    /// walk under way is stopped).
    pub(super) fn uncover(&mut self, to: usize, fx: &mut Effects) {
        if to != self.active_pane {
            self.preview.quick = false;
            self.disk_usage_close(fx);
        }
    }

    /// Asks for the entry now under the cursor, if a view is open and it is another one than
    /// the last asked for, or changed on the disk; stops the reading when no view needs it.
    /// To call at the end of whatever may move the cursor, change its entry, or open or
    /// close a view.
    pub(super) fn follow_preview(&mut self, fx: &mut Effects) {
        let (p, t) = self.active();
        let here = self.tab(p, t).path();
        if self
            .preview
            .viewer
            .as_ref()
            .is_some_and(|folder| !path::same(folder, here))
        {
            // its folder is gone, or the tab was sent elsewhere
            self.preview.viewer = None;
        }
        let mut next = None;
        if self.viewing() || self.preview.quick {
            next = Some(self.next_preview());
        }
        if matches!(next, Some(Next::Nothing(..))) {
            // its file is gone, and no entry took its row
            self.preview.viewer = None;
            if !self.preview.quick {
                next = None;
            }
        }
        match next {
            Some(Next::Wait) => {
                // opened while the folder is read: nothing to show yet
                if self.preview.shown.is_none() {
                    let (p, t) = self.active();
                    self.show_nothing(self.tab(p, t).path().to_path_buf(), false);
                }
            }
            Some(Next::Entry(subject)) => {
                let remote = crate::remote::RemoteLocation::from_path(&subject.folder).is_some();
                let limit = match (&subject.member, self.viewing()) {
                    (None, _) if remote => crate::preview::REMOTE_IMAGE_MAX,
                    (None, _) => u64::MAX,
                    (Some(_), false) => MEMBER_QUICK_MAX,
                    (Some(_), true) => MEMBER_VIEWER_MAX,
                };
                if let Some((token, asked)) = &self.preview.asked
                    && *asked == subject
                    && !self.worth_more(*token, &subject, limit)
                {
                    return;
                }
                self.preview.limit = limit;
                let token = self.new_token();
                fx.preview = Some(Some(PreviewJob {
                    token,
                    path: path::join(&subject.folder, &subject.entry.name),
                    entry: subject.entry.clone(),
                    member: subject.member.clone(),
                    limit,
                    encoding: crate::preview::forced(self.prefs.viewer.encoding),
                }));
                if self.preview.shown.is_none() {
                    // nothing to keep meanwhile: the entry's own details
                    self.preview.shown = Some(Shown {
                        token,
                        item: Item::Entry(subject.clone()),
                        content: Content::Info { line: None },
                        facts: Vec::new(),
                    });
                }
                self.preview.asked = Some((token, subject));
            }
            Some(Next::Nothing(folder, parent)) => {
                self.stop_preview(fx);
                self.show_nothing(folder, parent);
            }
            None => {
                self.stop_preview(fx);
                self.preview.shown = None;
            }
        }
    }

    fn show_nothing(&mut self, folder: PathBuf, parent: bool) {
        let same = matches!(
            self.preview.shown.as_ref().map(|s| &s.item),
            Some(Item::None { folder: f, parent: p }) if *f == folder && *p == parent
        );
        if !same {
            let root = parent && path::is_root(&folder);
            let line = parent.then(|| match root {
                true => messages::root_facts(&folder).1.to_string(),
                false => messages::PARENT_FOLDER.to_string(),
            });
            self.preview.shown = Some(Shown {
                token: self.new_token(),
                item: Item::None { folder, parent },
                content: Content::Info { line },
                facts: Vec::new(),
            });
        }
    }

    fn stop_preview(&mut self, fx: &mut Effects) {
        if self.preview.asked.take().is_some() {
            fx.preview = Some(None);
        }
    }

    fn new_token(&mut self) -> ViewToken {
        self.preview.last_token += 1;
        ViewToken(self.preview.last_token)
    }

    /// Whether the active cursor's row holds its entry: while entries come in, it is the top
    /// one until its own is there.
    fn cursor_is_in(&self) -> bool {
        let (p, t) = self.active();
        let tab = self.tab(p, t);
        match (tab.list.state, &tab.cursor.target) {
            (ListState::Ready | ListState::Failed, _) => true,
            (_, Target::Entry(name)) => tab
                .list
                .entry_at(tab.cursor.row, tab.up())
                .is_some_and(|e| e.name == *name),
            (_, Target::Top | Target::Root | Target::Group(_)) => false,
        }
    }

    fn next_preview(&self) -> Next {
        if let Some(forced) = &self.preview.forced {
            return Next::Entry(forced.files[forced.on].clone());
        }
        let (p, t) = self.active();
        let tab = self.tab(p, t);
        let up = tab.up();
        let entry = tab.list.entry_at(tab.cursor.row, up);
        let folder = tab.path().to_path_buf();
        match entry {
            _ if !self.cursor_is_in() => Next::Wait,
            Some(entry) => {
                let size = if entry.is_dir() { 0 } else { entry.size };
                let member = tab.archive_of(&entry.name).map(|(a, name)| {
                    let m = member(&a, name, entry.is_dir(), size);
                    (a.file, m)
                });
                Next::Entry(Subject {
                    member,
                    folder,
                    entry: entry.clone(),
                })
            }
            None => Next::Nothing(folder, up),
        }
    }

    /// The row `delta` files away from the cursor, or the last file that way.
    fn neighbour(&self, delta: i32) -> Option<u32> {
        if !self.cursor_is_in() {
            return None;
        }
        let (p, t) = self.active();
        let tab = self.tab(p, t);
        let up = tab.up();
        let row = tab.cursor.row;
        let is_file = |r: &u32| tab.list.entry_at(*r, up).is_some_and(|e| !e.is_dir());
        let steps = delta.unsigned_abs() as usize;
        if delta < 0 {
            (0..row).rev().filter(is_file).take(steps).last()
        } else {
            (row.saturating_add(1)..tab.list.rows(up))
                .filter(is_file)
                .take(steps)
                .last()
        }
    }

    /// The quick view, for the snapshot.
    pub(crate) fn quick_view(&self) -> Option<PreviewView> {
        self.preview.quick.then(|| self.preview_view()).flatten()
    }

    /// The viewer, for the snapshot. Its position and neighbours are the cursor's, ahead of
    /// the content while that one is read.
    pub(crate) fn viewer_view(&self) -> Option<ViewerView> {
        if !self.viewing() {
            return None;
        }
        let preview = self.preview_view()?;
        if let Some(forced) = &self.preview.forced {
            let other = forced.files.len() > 1;
            return Some(ViewerView {
                preview,
                position: None,
                can_previous: other,
                can_next: other,
                open_label: messages::OPEN.to_string(),
            });
        }
        let (p, t) = self.active();
        let tab = self.tab(p, t);
        let up = tab.up();
        let is_file = |r: u32| tab.list.entry_at(r, up).is_some_and(|e| !e.is_dir());
        let row = tab.cursor.row;
        let position = (is_file(row) && self.cursor_is_in()).then(|| {
            let at = (0..=row).filter(|&r| is_file(r)).count() as u64;
            messages::position(at, tab.list.files)
        });
        let on = tab.list.entry_at(row, up);
        let inside = |e: &Entry| tab.inside() || tab.result_member(&e.name).is_some();
        let extracts = on.is_some_and(|e| !e.is_dir() && inside(e));
        let open_label = if extracts {
            messages::EXTRACT_AND_OPEN
        } else {
            messages::OPEN
        };
        Some(ViewerView {
            preview,
            position,
            can_previous: self.neighbour(-1).is_some(),
            can_next: self.neighbour(1).is_some(),
            open_label: open_label.to_string(),
        })
    }

    fn preview_view(&self) -> Option<PreviewView> {
        let shown = self.preview.shown.as_ref()?;
        let view = |name: &str, folder: &Path, facts, icon| PreviewView {
            token: shown.token,
            name: name.to_string(),
            folder: folder.to_string_lossy().into_owned(),
            content: shown.content.clone(),
            facts,
            icon,
        };
        Some(match &shown.item {
            // (a search's result: its name, and the folder it is in, not the results' path)
            Item::Entry(s) if crate::archive::results_id(&s.folder).is_some() => {
                let whole = Path::new(&*s.entry.name);
                let folder = path::parent(whole).unwrap_or_else(|| s.folder.clone());
                view(
                    crate::entry::shown_name(&s.entry.name),
                    &folder,
                    self.facts_of(s, &shown.facts),
                    self.icon_of(s).0,
                )
            }
            Item::Entry(s) => view(
                &s.entry.name,
                &s.folder,
                self.facts_of(s, &shown.facts),
                self.icon_of(s).0,
            ),
            Item::None {
                folder,
                parent: true,
            } if path::is_root(folder) => view(
                &path::root_name(folder),
                folder,
                vec![[
                    "Type".to_string(),
                    messages::root_facts(folder).0.to_string(),
                ]],
                icons::folder_key(View::Icons).to_string(),
            ),
            Item::None { folder, parent } => view(
                if *parent { ".." } else { "" },
                // (no result under the cursor: the results' title, as the tab says)
                &self.results_title(folder).unwrap_or_else(|| folder.clone()),
                Vec::new(),
                icons::folder_key(View::Icons).to_string(),
            ),
        })
    }

    /// The title of the results whose path `folder` is (`Recherche : *.pdf`), as a path to show.
    fn results_title(&self, folder: &Path) -> Option<PathBuf> {
        let id = crate::archive::results_id(folder)?;
        let mut tabs = self.panes.iter().flat_map(|p| &p.tabs);
        let r = tabs.find_map(|t| t.results.as_ref().filter(|r| r.place.id == id))?;
        Some(PathBuf::from(&r.place.title))
    }

    fn icon_of(&self, s: &Subject) -> (String, Option<PathBuf>) {
        if s.member.is_some() {
            let key = icons::type_key(&s.entry, View::Icons, &*self.env.icons);
            return (key.to_string(), None);
        }
        let (key, path) = icons::key_for(&s.entry, &s.folder, View::Icons, &*self.env.icons);
        (key.to_string(), path)
    }

    /// Type, size (a folder's when the list knows it), what the reading gave, date.
    fn facts_of(&self, s: &Subject, read: &[[String; 2]]) -> Vec<[String; 2]> {
        let e = &s.entry;
        let size = if e.is_dir() {
            let (p, t) = self.active();
            let tab = self.tab(p, t);
            match tab.sizes.get(&e.name) {
                Some(DirSize::Known { bytes, partial }) if path::same(tab.path(), &s.folder) => {
                    let more = if partial { "+" } else { "" };
                    Some(format!("{}{more}", size_fr(bytes)))
                }
                _ => None,
            }
        } else {
            Some(size_fr(e.size))
        };
        let modified = datetime_fr(e.modified_ms, &*self.env.tz);
        let fact = |label: &str, value: String| [label.to_string(), value];
        let mut facts = vec![fact("Type", type_name(&e.name, e.is_dir()))];
        facts.extend(size.map(|s| fact("Taille", s)));
        facts.extend_from_slice(read);
        if !modified.is_empty() {
            facts.push(fact("Modifié", modified));
        }
        if s.member.is_some() {
            facts.push(messages::archive_fact());
        }
        facts
    }
}
