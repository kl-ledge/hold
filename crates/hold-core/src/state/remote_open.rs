//! A connection chosen in the drives' window (sources distantes, PR 4): it opens in the pane,
//! at its start folder (spec, « Lecteurs et connexions »).

use std::path::PathBuf;

use crate::listing::TabId;
use crate::path;
use crate::remote::connection::ConnectionSettings;
use crate::remote::kind::is_offered;
use crate::remote::session::{self, Refusal};
use crate::remote::{Connection, ConnectionId, RemoteLocation};

use super::tab::Tab;
use super::{Core, Effects, ListJob};

/// Where connection `c` opens: its start folder (decision 64). SFTP and FTP without one open
/// at `/`; S3 at its bucket, or at the list of the buckets; SMB at its share. The start folder
/// is written as the path of the address, `/` separated (`var/www` is `/var/www`).
pub fn start_path(c: &Connection) -> String {
    let start = c.start.trim().trim_matches(['/', '\\']);
    match &c.settings {
        ConnectionSettings::Smb { share, .. } => {
            let share = share.trim_end_matches('\\');
            if start.is_empty() {
                share.to_string()
            } else {
                format!(r"{share}\{}", start.replace('/', r"\"))
            }
        }
        // (a start folder in the bucket: `/{bucket}/{start}`)
        ConnectionSettings::S3 { bucket, .. } if !bucket.is_empty() => match start.is_empty() {
            true => format!("/{bucket}"),
            false => format!("/{bucket}/{start}"),
        },
        _ => format!("/{start}"),
    }
}

/// The folders the tabs that waited for a connection were going to, when it did not open
/// because the host (or its bastion) does not answer or its name is not found, or the bastion
/// does not reach it: « Réessayer » goes there again
/// (spec, « États »). None for another refusal.
pub(super) fn retries(refusal: &Refusal, waiting: &[ListJob]) -> Vec<(TabId, PathBuf)> {
    let silent = |r: &Refusal| matches!(r, Refusal::Unreachable | Refusal::NameNotFound);
    let again = match refusal {
        Refusal::AtBastion { refusal, .. } => silent(refusal),
        Refusal::BastionCannotReach { .. } => true,
        refusal => silent(refusal),
    };
    match again {
        true => (waiting.iter()).map(|j| (j.tab, j.dir.clone())).collect(),
        false => Vec::new(),
    }
}

impl Core {
    /// Each tab of `retry` that shows the alert of its connection keeps where it was going,
    /// for « Réessayer ». A locked tab's alert is in the tab it came from (its new tab
    /// closed): that one keeps it, in `panes`, those of the tabs that waited; an alert in
    /// another pane gets no « Réessayer ».
    pub(super) fn offer_retry(&mut self, retry: Vec<(TabId, PathBuf)>, panes: &[usize]) {
        let Some(first) = retry.first().map(|(_, dir)| dir.clone()) else {
            return;
        };
        let mut done = false;
        for (tab, dir) in retry {
            if let Some((p, t)) = self.locate(tab) {
                let tab = self.tab_mut(p, t);
                if let Some(alert) = tab.alert.clone() {
                    tab.retry = Some((dir, alert));
                    done = true;
                }
            }
        }
        if done {
            return;
        }
        // (the tab that waited is gone: the alert is in the active tab of its pane)
        for &p in panes {
            let Some(t) = self.panes.get(p).map(|pane| pane.active) else {
                continue;
            };
            let tab = self.tab_mut(p, t);
            if let Some(alert) = tab.alert.clone()
                && tab.retry.is_none()
            {
                tab.retry = Some((first.clone(), alert));
            }
        }
    }

    /// « Réessayer », the button of the alert line of tab `tab`'s connection that did not
    /// open: the tab goes to that remote folder again. Nothing once the alert has gone.
    pub fn alert_retry(&mut self, tab: TabId) -> Effects {
        let Some((p, t)) = self.locate(tab) else {
            return Effects::default();
        };
        let tab = self.tab_mut(p, t);
        let Some((dir, alert)) = tab.retry.take() else {
            return Effects::default();
        };
        if tab.alert.as_ref() != Some(&alert) {
            return Effects::default();
        }
        tab.alert = None;
        let id = tab.id;
        self.navigate(id, &dir.to_string_lossy())
    }

    /// « Réessayer » in the snapshot, while the alert of the connection shows.
    pub(crate) fn retry_button(tab: &Tab) -> Option<String> {
        let (_, alert) = tab.retry.as_ref()?;
        (tab.alert.as_ref() == Some(alert)).then(|| session::RETRY.to_string())
    }

    /// A connection of the drives' window, by its digit, a click or Entrée: it opens in the
    /// pane whose active tab is `tab`, at its start folder ([`start_path`]); a locked tab opens
    /// it in a new tab, as a drive does. An SMB connection with a drive letter has it given for
    /// the session once its share is read (decision 28, [`letter_after`](Self::letter_after); the
    /// share still opens by its address). Nothing for a connection gone or of a kind not offered.
    pub fn connection_open(&mut self, tab: TabId, id: ConnectionId) -> Effects {
        let Some(text) = self.connection_start(id) else {
            return Effects::default();
        };
        self.letter_waits(id);
        self.navigate(tab, &text)
    }

    /// Ctrl click, the middle button or « Ouvrir dans un nouvel onglet » on a connection of the
    /// sidebar (spec of the sidebar l.54, review PR 6): as [`connection_open`](Self::connection_open),
    /// in a new tab after `tab`.
    pub fn connection_open_tab(&mut self, tab: TabId, id: ConnectionId) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        let Some(text) = self.connection_start(id) else {
            return fx;
        };
        // (a server's path, or an SMB share's UNC path)
        let dir = RemoteLocation::from_path(std::path::Path::new(&text))
            .and_then(|at| at.to_path())
            .or_else(|| path::clean(&text));
        let Some(dir) = dir else {
            return fx;
        };
        // (a letter waits only for a share that opens, review-qa2)
        self.letter_waits(id);
        self.focus(p, t, &mut fx);
        self.begin();
        self.open_dir_in_new_tab(p, t, dir, &mut fx);
        self.follow_preview(&mut fx);
        fx
    }

    /// Where connection `id` opens; `None` for a connection gone or of a kind not offered.
    fn connection_start(&self, id: ConnectionId) -> Option<String> {
        let c = self.connection(id)?;
        if !is_offered(self.env.offered, c.kind()) {
            return None;
        }
        let path = start_path(c);
        let at = RemoteLocation {
            kind: c.kind(),
            connection: id,
            path: path.clone(),
        };
        // (SMB has no such path: its share is a UNC path)
        let text = match at.to_path() {
            Some(p) => p.to_string_lossy().into_owned(),
            None => path,
        };
        Some(text)
    }

    /// Connection `id`'s letter waits for its share's first reading ([`letter_after`](Self::letter_after)).
    fn letter_waits(&mut self, id: ConnectionId) {
        if let Some(job) = self.connection_letter(id) {
            self.letters_after
                .retain(|j| !path::same(&j.share, &job.share));
            self.letters_after.push(job);
        }
    }

    /// Tab `tab` has read its folder: a letter waiting for the share of that folder is given
    /// ([`Effects::letters`]). Never with the connection: a share that asks for an account has
    /// its letter given by [`on_account`](Self::on_account), once connected; one that does not
    /// answer gets none, its alert stays the listing's, and the letter waits for the share's
    /// next reading (F5, or going back to it) (review-qa2, PR 4).
    pub(super) fn letter_after(&mut self, tab: TabId, fx: &mut Effects) {
        let Some((p, t)) = self.locate(tab) else {
            return;
        };
        let here = self.tab(p, t).path().to_path_buf();
        let under = |share: &std::path::Path| {
            path::same(share, &here) || path::below(share, &here).is_some()
        };
        let Some(at) = self.letters_after.iter().position(|j| under(&j.share)) else {
            return;
        };
        if self.tab(p, t).list.state == super::tab::ListState::Ready {
            fx.letters.push(self.letters_after.remove(at));
        }
    }
}
