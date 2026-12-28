//! What F4 left to send back (PR 8b2): the editions an earlier Hold kept, found at the start
//! ([`Core::on_unsent`]), and shown by the window « Modifications non renvoyées », one at a time,
//! and by the Settings section of the same name. Each is sent back ([`Core::unsent_send`]),
//! opened, kept for later, or abandoned after a confirmation ([`Core::unsent_abandon`]).
//! Texts of design-ux (qitem-20261227105132-a9b9aef0).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::ops::Origin;
use super::{Core, Effects};
use crate::format::datetime_fr;
use crate::ops::view::QuestionView;
use crate::ops::{SendBackEnd, Work};
use crate::path;
use crate::remote::{Address, RemoteLocation};

/// An edition's folder an earlier Hold kept, as the engine found it at the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsentFound {
    /// Its folder, `%LOCALAPPDATA%\dev.hold.app\Édition\<id>`.
    pub dir: PathBuf,
    /// What its journal says; `None` when it has none, or it does not read.
    pub edition: Option<UnsentEdition>,
    /// The files in it but Hold's own, each with its last change (ms since 1970), if known.
    pub files: Vec<(String, Option<u64>)>,
    /// What goes from it can go to the recycle bin; else it is deleted for good.
    pub bin: bool,
}

/// What an edition's journal says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsentEdition {
    /// The connection of the server's file it goes back to.
    pub connection: crate::remote::ConnectionId,
    /// That file's path on the server, `/etc/nginx/nginx.conf`.
    pub remote: String,
    /// The copy's name, in the folder.
    pub copy: String,
    /// The journal says « renvoi en cours »: the send may have happened.
    pub maybe_sent: bool,
}

/// An item of `unsent` as the state keeps it.
#[derive(Debug, Clone)]
pub(super) struct Unsent {
    id: String,
    found: UnsentFound,
}

/// The window « Modifications non renvoyées » and the confirmation it may ask.
#[derive(Debug, Clone, Default)]
pub(super) struct UnsentState {
    list: Vec<Unsent>,
    next: u64,
    /// When the start found them: today's changes say their hour only.
    found_at: i64,
    /// The window's items, as it opened: the counter counts them.
    window: Vec<String>,
    /// The one shown, in `window`.
    at: usize,
    /// The item whose abandon is asked.
    asking: Option<String>,
    /// The sends started from the window or the section: their edition's folder.
    sending: Vec<(crate::ops::OpId, String)>,
}

/// An item of « Modifications non renvoyées » (`Snapshot.unsent`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum UnsentView {
    /// An edition whose journal reads.
    #[serde(rename_all = "camelCase")]
    Edition {
        /// Its number, for the intents.
        id: String,
        /// `nginx.conf`.
        file: String,
        /// `09:41`, or `26/12/2026 09:41` if not today.
        modified: String,
        /// `sftp://vps-prod/etc/nginx/nginx.conf`.
        to: String,
        /// The copy's path.
        copy: String,
        /// The send may have happened (« renvoi en cours »).
        maybe_sent: bool,
        /// « Renvoyer… » started it and it is going: it cannot be abandoned until it ends.
        sending: bool,
        /// Its connection was deleted: Hold no longer knows where to send it, and does not.
        connection_gone: bool,
        /// The journal reads, but the copy is no longer in its folder: nothing to send.
        copy_missing: bool,
        /// The window's text.
        text: String,
    },
    /// A folder whose journal is missing or does not read.
    #[serde(rename_all = "camelCase")]
    Orphan {
        /// Its number, for the intents.
        id: String,
        /// The folder's path.
        folder: String,
        /// Five at most, newest first: `nginx.conf · modifié le 26/12/2026 à 09:41`.
        files: Vec<String>,
        /// `et 3 autres fichiers`, or `None`.
        more: Option<String>,
        /// The window's text.
        text: String,
    },
}

const EDITION_TEXT: &str =
    "Hold s'est fermé avant de renvoyer ce fichier modifié. Rien n'a été effacé.";
const MAYBE_SENT: &str =
    "Le renvoi a peut-être eu lieu : Hold compare avec le serveur avant de renvoyer.";
const ORPHAN_TEXT: &str = "Hold a gardé ce dossier d'édition, mais son journal manque ou ne se lit pas : Hold ne sait pas vers quel serveur renvoyer ces fichiers. Rien n'a été effacé.";
const FILES_SHOWN: usize = 5;

impl Core {
    /// The editions an earlier Hold kept, found at the start (`now`: when, in ms since 1970):
    /// with a journal first, the oldest change first, then those without. The window shows
    /// them, if there are any.
    pub fn on_unsent(&mut self, found: Vec<UnsentFound>, now: i64) -> Effects {
        let u = &mut self.ops.unsent;
        u.found_at = now;
        // (by the change shown: the copy's, for an edition; the newest file's, for a folder
        // without a journal — review d1)
        let shown = |f: &UnsentFound| match &f.edition {
            Some(e) => (f.files.iter().find(|(n, _)| *n == e.copy)).and_then(|(_, t)| *t),
            None => f.files.iter().filter_map(|(_, t)| *t).max(),
        };
        let mut found = found;
        found.sort_by_key(|f| (f.edition.is_none(), shown(f).unwrap_or(0)));
        for found in found {
            u.next += 1;
            let id = format!("u{}", u.next);
            u.window.push(id.clone());
            u.list.push(Unsent { id, found });
        }
        u.at = 0;
        Effects::default()
    }

    /// The items of « Modifications non renvoyées ».
    pub(crate) fn unsent_views(&self) -> Vec<UnsentView> {
        self.ops
            .unsent
            .list
            .iter()
            .map(|u| self.unsent_view(u))
            .collect()
    }

    /// The item the window shows, if it is open.
    pub(crate) fn unsent_current(&self) -> Option<&str> {
        let u = &self.ops.unsent;
        u.window.get(u.at).map(String::as_str)
    }

    /// The window's title, while it is open: `Modifications non renvoyées (1 sur 3)`.
    pub(crate) fn unsent_title(&self) -> Option<String> {
        let id = self.unsent_current()?;
        let item = self.unsent_item(id)?;
        let title = if item.found.edition.is_some() {
            "Modifications non renvoyées"
        } else {
            "Copie d'édition sans journal"
        };
        let u = &self.ops.unsent;
        Some(if u.window.len() > 1 {
            format!("{title} ({} sur {})", u.at + 1, u.window.len())
        } else {
            title.to_string()
        })
    }

    /// « Renvoyer… » started `id`, and its send has not ended.
    fn unsent_sending(&self, id: &str) -> bool {
        self.ops.unsent.sending.iter().any(|(_, s)| s == id)
    }

    fn unsent_item(&self, id: &str) -> Option<&Unsent> {
        self.ops.unsent.list.iter().find(|u| u.id == id)
    }

    fn unsent_view(&self, u: &Unsent) -> UnsentView {
        let tz = &*self.env.tz;
        let f = &u.found;
        let when = |ms: u64| datetime_fr(i64::try_from(ms).unwrap_or(0), tz);
        match &f.edition {
            Some(e) => {
                let modified = (f.files.iter().find(|(n, _)| *n == e.copy))
                    .and_then(|(_, t)| *t)
                    .map(|ms| {
                        let at = when(ms);
                        let today = datetime_fr(self.ops.unsent.found_at, tz);
                        match (at.split_once(' '), today.split_once(' ')) {
                            (Some((day, hour)), Some((now, _))) if day == now => hour.to_string(),
                            _ => at,
                        }
                    })
                    .unwrap_or_default();
                let mut text = EDITION_TEXT.to_string();
                if e.maybe_sent {
                    text = format!("{text} {MAYBE_SENT}");
                }
                UnsentView::Edition {
                    id: u.id.clone(),
                    file: last_name(&e.remote).to_string(),
                    modified,
                    to: self.unsent_address(e),
                    copy: path::join(&f.dir, &e.copy).to_string_lossy().into_owned(),
                    maybe_sent: e.maybe_sent,
                    sending: self.unsent_sending(&u.id),
                    connection_gone: self.any_connection(e.connection).is_none(),
                    copy_missing: !f.files.iter().any(|(n, _)| *n == e.copy),
                    text,
                }
            }
            None => {
                let mut files: Vec<&(String, Option<u64>)> = f.files.iter().collect();
                files.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
                let lines = files
                    .iter()
                    .take(FILES_SHOWN)
                    .map(|(name, t)| match t {
                        Some(ms) => {
                            let at = when(*ms);
                            let (day, hour) = at.split_once(' ').unwrap_or((&at, ""));
                            format!("{name} · modifié le {day} à {hour}")
                        }
                        None => name.clone(),
                    })
                    .collect();
                let rest = files.len().saturating_sub(FILES_SHOWN);
                UnsentView::Orphan {
                    id: u.id.clone(),
                    folder: f.dir.to_string_lossy().into_owned(),
                    files: lines,
                    more: (rest > 0).then(|| match rest {
                        1 => "et 1 autre fichier".to_string(),
                        n => format!("et {n} autres fichiers"),
                    }),
                    text: ORPHAN_TEXT.to_string(),
                }
            }
        }
    }

    /// The server's file an edition goes back to, `<sftp c1>/etc/nginx/nginx.conf`; `None` when
    /// its connection is no longer known.
    fn unsent_file(&self, e: &UnsentEdition) -> Option<PathBuf> {
        let c = self.any_connection(e.connection)?;
        RemoteLocation {
            kind: c.settings.kind(),
            connection: e.connection,
            path: e.remote.clone(),
        }
        .to_path()
    }

    /// Its address: `sftp://vps-prod/etc/nginx/nginx.conf`; its path alone when its connection
    /// is no longer known.
    fn unsent_address(&self, e: &UnsentEdition) -> String {
        match self.any_connection(e.connection) {
            Some(c) => Address::named(c.settings.kind(), &c.name, &e.remote).to_string(),
            None => e.remote.clone(),
        }
    }

    /// « Renvoyer… »: the edition goes back to its server, through the server's check of the
    /// 8b1 (a question `sendBack` may come); sent, it leaves the list.
    pub fn unsent_send(&mut self, id: &str) -> Effects {
        let mut fx = Effects::default();
        let Some(u) = self.unsent_item(id) else {
            return fx;
        };
        let Some(file) = u.found.edition.as_ref().and_then(|e| self.unsent_file(e)) else {
            return fx;
        };
        // (its copy is gone from its folder: nothing to send)
        if let Some(e) = &u.found.edition
            && !u.found.files.iter().any(|(n, _)| *n == e.copy)
        {
            return fx;
        }
        if self.unsent_sending(id) {
            return fx;
        }
        let work = Work::SendBack {
            edition: u.found.dir.clone(),
            file,
        };
        let (p, t) = self.active();
        let tab = self.tab(p, t).id;
        let op = self.start_op(work, tab, Origin::New, false, &mut fx);
        self.ops.unsent.sending.push((op, id.to_string()));
        self.unsent_next(id);
        self.tick_ops();
        fx
    }

    /// A send started here ended: sent, the edition leaves the list, and the engine removes its
    /// folder if it is settled; else it stays, to send again.
    pub(super) fn unsent_sent(
        &mut self,
        op: crate::ops::OpId,
        end: Option<&SendBackEnd>,
        fx: &mut Effects,
    ) {
        let u = &mut self.ops.unsent;
        let Some(at) = u.sending.iter().position(|(o, _)| *o == op) else {
            return;
        };
        let (_, id) = u.sending.remove(at);
        if let Some(SendBackEnd::Sent { .. } | SendBackEnd::Nothing) = end
            && let Some(at) = u.list.iter().position(|x| x.id == id)
        {
            let gone = u.list.remove(at);
            fx.unsent_settle.push(gone.found.dir);
            self.unsent_gone(&id);
        }
    }

    /// « Ouvrir la copie »: in the editor; for a folder without a journal, « Ouvrir le dossier ».
    pub fn unsent_open(&mut self, id: &str) -> Effects {
        let mut fx = Effects::default();
        let Some(u) = self.unsent_item(id) else {
            return fx;
        };
        let Some(e) = &u.found.edition else {
            return self.unsent_open_folder(id);
        };
        let copy = path::join(&u.found.dir, &e.copy);
        let (p, t) = self.active();
        let tab = self.tab(p, t).id;
        self.edit(tab, copy, &mut fx);
        fx
    }

    /// « Ouvrir le dossier »: the edition's folder in the active pane; the window stays.
    pub fn unsent_open_folder(&mut self, id: &str) -> Effects {
        let mut fx = Effects::default();
        let Some(dir) = self.unsent_item(id).map(|u| u.found.dir.clone()) else {
            return fx;
        };
        let (p, t) = self.active();
        self.go(p, t, super::intents::Step::To(dir), &mut fx);
        fx
    }

    /// « Abandonner… », « Supprimer le dossier… »: only the confirmation, which the back asks.
    /// Not while « Renvoyer… » sends it: its folder is being read and its journal written
    /// (review M1).
    pub fn unsent_abandon(&mut self, id: &str) -> Effects {
        if self.unsent_item(id).is_some() && !self.unsent_sending(id) {
            self.ops.unsent.asking = Some(id.to_string());
        }
        Effects::default()
    }

    /// The confirmation's answer: confirmed, the edition's folder goes to the recycle bin (or for
    /// good when it cannot), an operation with its card, and the window shows the next one; else
    /// back to the window.
    pub fn answer_unsent_abandon(&mut self, id: &str, confirmed: bool) -> Effects {
        let mut fx = Effects::default();
        if self.ops.unsent.asking.as_deref() != Some(id) {
            return fx;
        }
        self.ops.unsent.asking = None;
        if !confirmed || self.unsent_sending(id) {
            return fx;
        }
        let u = &mut self.ops.unsent;
        let Some(at) = u.list.iter().position(|x| x.id == id) else {
            return fx;
        };
        let gone = u.list.remove(at);
        let sources = vec![crate::ops::Source {
            name: path::file_name(&gone.found.dir)
                .unwrap_or_default()
                .to_string(),
            is_dir: true,
            path: gone.found.dir,
        }];
        let work = if gone.found.bin {
            Work::Recycle { sources }
        } else {
            Work::Delete {
                sources,
                seen: Vec::new(),
            }
        };
        self.unsent_gone(id);
        let (p, t) = self.active();
        let tab = self.tab(p, t).id;
        self.start_op(work, tab, Origin::New, false, &mut fx);
        self.tick_ops();
        fx
    }

    /// « Garder pour plus tard »: this one only; the window goes to the next one.
    pub fn unsent_later(&mut self, id: &str) -> Effects {
        self.unsent_next(id);
        Effects::default()
    }

    /// The cross, or Escape: this one and all the next ones, for later.
    pub fn unsent_later_all(&mut self) -> Effects {
        let u = &mut self.ops.unsent;
        u.window.clear();
        u.at = 0;
        u.asking = None;
        Effects::default()
    }

    /// The window leaves `id`, if it shows it, for the next one; past the last, it closes.
    fn unsent_next(&mut self, id: &str) {
        let u = &mut self.ops.unsent;
        if u.window.get(u.at).is_some_and(|w| w == id) {
            u.at += 1;
            if u.at >= u.window.len() {
                u.window.clear();
                u.at = 0;
            }
        }
    }

    /// `id` left the list: shown, the window goes to the next one, its counter unchanged; still
    /// to come, it leaves the window, which never comes to an item that no longer exists
    /// (review M2); already past, nothing.
    fn unsent_gone(&mut self, id: &str) {
        let u = &mut self.ops.unsent;
        let Some(at) = u.window.iter().position(|w| w == id) else {
            return;
        };
        if at > u.at {
            u.window.remove(at);
        } else if at == u.at {
            self.unsent_next(id);
        }
    }

    /// The confirmation asked, as the copies window shows its questions.
    pub(super) fn unsent_question(&self) -> Option<QuestionView> {
        let id = self.ops.unsent.asking.as_deref()?;
        let u = self.unsent_item(id)?;
        let f = &u.found;
        Some(match &f.edition {
            Some(e) => {
                let name = last_name(&e.remote);
                let to = self.unsent_address(e);
                let text = if f.bin {
                    format!("La copie modifiée va à la corbeille ; {to} ne change pas.")
                } else {
                    format!("La copie modifiée est supprimée définitivement ; {to} ne change pas.")
                };
                QuestionView::UnsentAbandon {
                    id: id.to_string(),
                    title: format!("Abandonner les modifications de {name} ?"),
                    text,
                    mono: Some(to),
                    confirm: "Abandonner".to_string(),
                }
            }
            None => {
                let n = f.files.len();
                let text = match (n, f.bin) {
                    (1, true) => "Son fichier va à la corbeille.".to_string(),
                    (1, false) => "Son fichier est supprimé définitivement.".to_string(),
                    (n, true) => format!("Ses {n} fichiers vont à la corbeille."),
                    (n, false) => format!("Ses {n} fichiers sont supprimés définitivement."),
                };
                QuestionView::UnsentAbandon {
                    id: id.to_string(),
                    title: "Supprimer ce dossier d'édition ?".to_string(),
                    text,
                    mono: None,
                    confirm: "Supprimer".to_string(),
                }
            }
        })
    }
}

/// The last name of a server's path.
fn last_name(remote: &str) -> &str {
    remote.rsplit('/').next().unwrap_or(remote)
}
