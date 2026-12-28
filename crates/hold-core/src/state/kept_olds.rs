//! Paramètres › « Anciens fichiers gardés » and the cards' buttons that delete what a copy with
//! a server kept there (PR 8b3; spec l.290, l.308, decisions 13 and 14; maquette `rubriques-f4`).
//! The list is Hold's own ([`crate::kept_olds`]): every old file a replacement puts aside joins
//! it, and leaves it once deleted, or found already gone, through « Supprimer… ».

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{Core, Effects};
use crate::format::datetime_fr;
use crate::kept_olds::{KeptOld, KeptOlds};
use crate::ops::view::KeptKind;
use crate::ops::{OpId, Outcome, Source};
use crate::remote::{Address, ConnectionId, RemoteLocation};

/// A server's group of Paramètres › « Anciens fichiers gardés » (`Snapshot.keptOld`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptOldGroup {
    /// Its connection's identifier, `c1`.
    pub connection: String,
    /// Its connection's name, the group's title: `vps-prod`.
    pub name: String,
    /// Its connection was deleted: Hold cannot reach the server any more, « Supprimer… » and
    /// « Ouvrir le dossier » do nothing (how it shows awaits a maquette).
    pub connection_gone: bool,
    /// The most recent first.
    pub items: Vec<KeptOldView>,
}

/// An old file of the section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptOldView {
    /// Its number, for `kept_old_delete` and `kept_old_open_folder`; the same from one launch
    /// to the next.
    pub id: String,
    /// `.nginx.conf.hold-3f9a-ancien`.
    pub name: String,
    /// What it replaced: `sftp://vps-prod/etc/nginx/nginx.conf`.
    pub replaced: String,
    /// When it was put aside: `27/12/2026 à 10:31`.
    pub at: String,
}

/// A « Supprimer définitivement » window opened for what a copy kept on a server.
#[derive(Debug, Clone)]
pub(super) struct KeptAsked {
    /// The window's number.
    pub(super) check: u64,
    /// The old files of the list it deletes, by number (none for sources).
    pub(super) ids: Vec<String>,
    /// The server's name, for « déjà absent de vps-prod ».
    pub(super) server: String,
}

/// The kept files' part of the state.
#[derive(Debug, Default)]
pub(super) struct KeptOldsState {
    pub(super) list: KeptOlds,
    /// The window asked, until it closes.
    pub(super) asked: Option<KeptAsked>,
    /// The deletions started from it.
    pub(super) deleting: Vec<(OpId, KeptAsked)>,
    /// `anciens.json` could not be read nor set aside: not written this launch.
    pub(super) unwritable: bool,
}

impl Core {
    /// The list read from `anciens.json`, once at start; what this launch already kept stays.
    pub fn set_kept_olds(&mut self, read: KeptOlds) {
        self.kept_olds.unwritable = read.unwritable;
        let mut list = read;
        for old in self.kept_olds.list.list() {
            list.add(old.clone());
        }
        self.kept_olds.list = list;
    }

    /// Changes each time the list does: the writer compares it.
    pub fn kept_olds_revision(&self) -> u64 {
        self.kept_olds.list.revision()
    }

    /// Whether `anciens.json` may be written: not when it could not be read nor set aside.
    pub fn kept_olds_writable(&self) -> bool {
        !self.kept_olds.unwritable
    }

    /// What `anciens.json` holds now.
    pub fn kept_olds_json(&self) -> Vec<u8> {
        self.kept_olds.list.to_json()
    }

    /// The old files an operation put aside join the list, with when (`now`, ms since 1970).
    pub(super) fn kept_olds_add(&mut self, outcome: &Outcome, now: u64) {
        for path in &outcome.kept_old {
            let Some(at) = RemoteLocation::from_path(path) else {
                continue;
            };
            if let Some(old) = KeptOld::aside(at.connection, &at.path, now) {
                self.kept_olds.list.add(old);
            }
        }
    }

    /// The section's groups, in the order of Paramètres › Connexions, the most recent first in
    /// each; a connection no longer known comes last, named by its identifier.
    pub(crate) fn kept_old_groups(&self) -> Vec<KeptOldGroup> {
        let mut groups: Vec<(ConnectionId, Vec<&KeptOld>)> = Vec::new();
        for old in self.kept_olds.list.list() {
            match groups.iter_mut().find(|(c, _)| *c == old.connection) {
                Some((_, items)) => items.push(old),
                None => groups.push((old.connection, vec![old])),
            }
        }
        let order = |c: &ConnectionId| {
            (self.book.displayed().into_iter())
                .position(|x| x.id == *c)
                .unwrap_or(usize::MAX)
        };
        groups.sort_by_key(|(c, _)| (order(c), *c));
        let tz = &*self.env.tz;
        (groups.into_iter())
            .map(|(c, mut items)| {
                items.sort_by_key(|o| std::cmp::Reverse(o.at));
                let found = self.any_connection(c);
                let replaced = |o: &KeptOld| match found {
                    Some(k) => Address::named(k.settings.kind(), &k.name, &o.replaced).to_string(),
                    None => o.replaced.clone(),
                };
                KeptOldGroup {
                    connection_gone: found.is_none(),
                    connection: c.to_string(),
                    name: found.map_or_else(|| c.to_string(), |k| k.name.clone()),
                    items: (items.into_iter())
                        .map(|o| KeptOldView {
                            id: o.id(),
                            name: o.name().to_string(),
                            replaced: replaced(o),
                            at: when(o.at, tz),
                        })
                        .collect(),
                }
            })
            .collect()
    }

    /// « Supprimer… », « Supprimer les 3 anciens… »: the « Supprimer définitivement » window
    /// with the server's limit, for the old files `ids` of one server (the others are left).
    pub fn kept_old_delete(&mut self, ids: &[String]) -> Effects {
        let mut fx = Effects::default();
        let olds: Vec<KeptOld> = (ids.iter())
            .filter_map(|id| self.kept_olds.list.find(id).cloned())
            .collect();
        let Some(first) = olds.first() else {
            return fx;
        };
        let connection = first.connection;
        let olds: Vec<KeptOld> = (olds.into_iter())
            .filter(|o| o.connection == connection)
            .collect();
        let paths: Vec<PathBuf> = olds.iter().filter_map(|o| self.kept_old_path(o)).collect();
        let ids = olds.iter().map(KeptOld::id).collect();
        self.open_kept_delete(paths, KeptKind::Olds, ids, &mut fx);
        fx
    }

    /// « Ouvrir le dossier »: the old file's folder on its server, in the active pane, the cursor
    /// on it once listed (if hidden files are shown).
    pub fn kept_old_open_folder(&mut self, id: &str) -> Effects {
        let mut fx = Effects::default();
        let Some(old) = self.kept_olds.list.find(id).cloned() else {
            return fx;
        };
        let Some(path) = self.kept_old_path(&old) else {
            return fx;
        };
        let Some(dir) = path.parent().map(PathBuf::from) else {
            return fx;
        };
        let (p, t) = self.active();
        self.go(p, t, super::intents::Step::To(dir), &mut fx);
        self.expect(p, t, old.name().into());
        fx
    }

    /// A finished card's button (`op_delete_kept`): « Supprimer les sources sur vps-prod… », or
    /// « Supprimer l'ancien… » / « Supprimer les 12 anciens… ».
    pub fn op_delete_kept(&mut self, op: OpId, kind: KeptKind) -> Effects {
        let mut fx = Effects::default();
        let Some(paths) = self.op_kept(op, kind) else {
            return fx;
        };
        let ids = match kind {
            KeptKind::Sources => Vec::new(),
            KeptKind::Olds => (paths.iter())
                .filter_map(|p| RemoteLocation::from_path(p))
                .filter_map(|at| KeptOld::aside(at.connection, &at.path, 0))
                .map(|o| o.id())
                .collect(),
        };
        self.open_kept_delete(paths, kind, ids, &mut fx);
        fx
    }

    /// The window for `paths`, all on one server, with its limit.
    fn open_kept_delete(
        &mut self,
        paths: Vec<PathBuf>,
        kind: KeptKind,
        ids: Vec<String>,
        fx: &mut Effects,
    ) {
        let Some(at) = paths.first().and_then(|p| RemoteLocation::from_path(p)) else {
            return;
        };
        let server = self
            .any_connection(at.connection)
            .map_or_else(|| at.connection.to_string(), |c| c.name.clone());
        let sources: Vec<Source> = (paths.iter())
            .map(|path| Source {
                name: crate::path::file_name(path).unwrap_or_default().to_string(),
                is_dir: false,
                path: path.clone(),
            })
            .collect();
        let (p, t) = self.active();
        self.open_delete_of(p, t, sources, true, fx);
        let limit = match kind {
            KeptKind::Sources => format!(
                "{server} ne permet pas de supprimer à condition. Une modification faite sur ces fichiers depuis la copie serait perdue."
            ),
            KeptKind::Olds => format!(
                "{server} ne permet pas de supprimer à condition : une modification faite sur l'ancien depuis le remplacement serait perdue."
            ),
        };
        if let Some(check) = self.kept_window(limit) {
            self.kept_olds.asked = Some(KeptAsked { check, ids, server });
        }
    }

    /// The window `check` was confirmed: its deletion starts, the list waiting for its end.
    pub(super) fn kept_delete_started(&mut self, check: u64, op: OpId) {
        if let Some(asked) = self.kept_olds.asked.take_if(|a| a.check == check) {
            self.kept_olds.deleting.push((op, asked));
        }
    }

    /// The window closed another way: nothing waits.
    pub(super) fn kept_window_closed(&mut self) {
        self.kept_olds.asked = None;
    }

    /// A deletion from the list ended: what went, or was already gone, leaves the list; what was
    /// already gone is no failure, and the card says so. `None` when it was none of these.
    pub(super) fn kept_delete_done(&mut self, op: OpId, outcome: &mut Outcome) -> Option<String> {
        let at = self.kept_olds.deleting.iter().position(|(o, _)| *o == op)?;
        let (_, asked) = self.kept_olds.deleting.remove(at);
        // (by its whole path: two old files of one copy share their name in two folders)
        let absent: Vec<RemoteLocation> = (outcome.absent.iter())
            .filter_map(|p| RemoteLocation::from_path(p))
            .collect();
        // one failure taken off per file already gone, of its name: another of that name
        // that failed stays failed
        for gone in &outcome.absent {
            let name = crate::path::file_name(gone).unwrap_or_default();
            if let Some(at) = outcome.failed.iter().position(|f| f.name == name) {
                outcome.failed.remove(at);
            }
        }
        let failed: Vec<&str> = outcome.failed.iter().map(|f| f.name.as_str()).collect();
        let stopped = outcome.cancelled || outcome.fatal.is_some();
        for id in &asked.ids {
            let Some(old) = self.kept_olds.list.find(id) else {
                continue;
            };
            let was_absent =
                (absent.iter()).any(|a| a.connection == old.connection && a.path == old.path);
            // (a failure of its name, though maybe another's: it stays, to be tried again)
            let gone = was_absent || (!stopped && !failed.contains(&old.name()));
            if gone {
                self.kept_olds.list.remove(id);
            }
        }
        (!absent.is_empty()).then(|| format!("déjà absent de {}", asked.server))
    }

    /// The server's path of `old`, `<sftp c1>/etc/nginx/.nginx.conf.hold-3f9a-ancien`.
    fn kept_old_path(&self, old: &KeptOld) -> Option<PathBuf> {
        RemoteLocation {
            kind: self.any_connection(old.connection)?.settings.kind(),
            connection: old.connection,
            path: old.path.clone(),
        }
        .to_path()
    }
}

/// `27/12/2026 à 10:31`.
fn when(ms: u64, tz: &dyn crate::format::LocalOffset) -> String {
    let at = datetime_fr(i64::try_from(ms).unwrap_or(0), tz);
    match at.split_once(' ') {
        Some((day, hour)) => format!("{day} à {hour}"),
        None => at,
    }
}
