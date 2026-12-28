//! F4 on a server's file (PR 8b1): the editions open, each sent back at its saves, one send at
//! a time; a save during a send waits for its end, and only the last state goes.

use std::path::{Path, PathBuf};

use super::ops::Origin;
use super::{Core, Effects};
use crate::listing::TabId;
use crate::ops::{OpId, SendBackEnd, Work};

/// An edition of a server's file, open in the editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Editing {
    /// Its folder, `%LOCALAPPDATA%\dev.hold.app\Édition\<id>`.
    pub dir: PathBuf,
    /// Where it goes back, `<sftp c1>/…`: « Garder les deux » moves it.
    pub file: PathBuf,
    /// The tab F4 was pressed in.
    pub tab: TabId,
    /// Its send under way.
    pub sending: Option<OpId>,
    /// Saved again during that send: sent again at its end.
    pub again: bool,
    /// The copy, on this PC.
    pub copy: PathBuf,
    /// When it was last saved (ms since 1970), for the question at closing.
    pub saved_at: Option<u64>,
    /// Its last send did not go (« Annuler » to its question, or a failure): the copy has
    /// changes the server does not (the question at closing, PR 8b3).
    pub unsent: bool,
}

impl Core {
    /// The copy of the server's `file`, received in `copy`, opens in the editor; its saves are
    /// watched from now on.
    pub(super) fn edition_opened(
        &mut self,
        tab: TabId,
        file: &Path,
        copy: &Path,
        fx: &mut Effects,
    ) {
        if let Some(dir) = copy.parent() {
            self.ops.editing.retain(|e| e.dir != dir);
            self.ops.editing.push(Editing {
                dir: dir.to_path_buf(),
                file: file.to_path_buf(),
                copy: copy.to_path_buf(),
                saved_at: None,
                tab,
                sending: None,
                again: false,
                unsent: false,
            });
            fx.watch_editions.push(copy.to_path_buf());
        }
        self.edit(tab, copy.to_path_buf(), fx);
    }

    /// The copy of the edition in `dir` was saved: it goes back to its server, now or once the
    /// send under way ends. An edition this Hold does not know is left alone.
    pub fn on_edition_saved(&mut self, dir: &Path) -> Effects {
        let mut fx = Effects::default();
        let Some(at) = self.ops.editing.iter().position(|e| e.dir == dir) else {
            return fx;
        };
        self.ops.editing[at].saved_at = Some(crate::sizes_cache::now_secs() * 1000);
        if self.ops.editing[at].sending.is_some() {
            self.ops.editing[at].again = true;
            return fx;
        }
        self.send_edition(at, &mut fx);
        fx
    }

    pub(super) fn send_edition(&mut self, at: usize, fx: &mut Effects) {
        let e = &self.ops.editing[at];
        let work = Work::SendBack {
            edition: e.dir.clone(),
            file: e.file.clone(),
        };
        let tab = e.tab;
        let id = self.start_op(work, tab, Origin::New, false, fx);
        let e = &mut self.ops.editing[at];
        e.sending = Some(id);
        e.again = false;
    }

    /// The send `id` ended, as `end` says: « Garder les deux » sent it under another name, where
    /// the next ones go; a save during it is sent now.
    pub(super) fn edition_sent(&mut self, id: OpId, end: Option<&SendBackEnd>, fx: &mut Effects) {
        let Some(at) = self.ops.editing.iter().position(|e| e.sending == Some(id)) else {
            return;
        };
        let e = &mut self.ops.editing[at];
        e.sending = None;
        e.unsent = !matches!(end, Some(SendBackEnd::Sent { .. } | SendBackEnd::Nothing));
        if let Some(SendBackEnd::Sent { to }) = end {
            e.file.clone_from(to);
        }
        if e.again {
            self.send_edition(at, fx);
        }
    }

    /// The editions open, for the tests.
    #[cfg(test)]
    pub(crate) fn editions_open(&self) -> &[Editing] {
        &self.ops.editing
    }
}
