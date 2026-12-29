//! The saved connections (spec, « Paramètres › Connexions »): their order and groups, the
//! next identifier, what managing them does (create, apply, duplicate, delete, arrange,
//! group), which connection a typed address names, and the texts these say.
//!
//! In `settings.json` (decision 35): `connections`, the list the spec shows, in the order of
//! the drives' window; `connectionGroups`, the groups in their order, empty ones included;
//! `nextConnectionId`, so that an identifier is never reused. Entries this Hold cannot read
//! are kept as written, at the end.

use serde_json::Value;

use super::address::Address;
use super::connection::{
    Connection, ConnectionSettings, Field, FieldError, SmbAccount, check_name, mended_name,
};
use super::kind::{is_offered, refusal};
use super::secret::{SecretSlot, SecretStore, StoreError, agreed, forget, named};
use super::{ConnectionId, RemoteKind, RemoteLocation, Secret};
use crate::settings::Settings;

/// The saved connections.
#[derive(Debug, Clone, PartialEq)]
pub struct Book {
    connections: Vec<Connection>,
    groups: Vec<String>,
    /// The number of the next identifier: above every one ever given.
    next: u32,
    /// Entries this Hold cannot read, kept as written.
    unread: Vec<Value>,
}

impl Default for Book {
    fn default() -> Self {
        Self {
            connections: Vec::new(),
            groups: Vec::new(),
            next: 1,
            unread: Vec::new(),
        }
    }
}

/// Why managing a connection was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookError {
    /// No such connection (removed meanwhile).
    Unknown,
    /// The refusals under the fields.
    Fields(Vec<FieldError>),
}

/// What a typed address names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// A saved connection, at this place.
    Saved(RemoteLocation),
    /// No connection of that host, port and user: opened directly as a connection of a day
    /// (« Nouvelle connexion » filled in comes from « Garder … comme connexion »).
    Typed(Address),
    /// Several connections of that host, port and user: the list of the candidates.
    Candidates(Vec<ConnectionId>),
}

impl Book {
    /// The book `settings` keeps, mended (decision 36): an entry without a readable id or
    /// kind is kept as written; a second entry with the same id gets a new one; a name that
    /// breaks the rules or repeats another is mended; a group not in the list is added; the
    /// next identifier is above every one written.
    pub fn read(settings: &Settings) -> Self {
        let mut book = Book {
            next: settings
                .next_connection_id
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(1)
                .max(1),
            groups: Vec::new(),
            ..Book::default()
        };
        if let Some(list) = settings.connection_groups.as_array() {
            for g in list.iter().filter_map(Value::as_str) {
                book.add_group_name(g);
            }
        }
        let entries = settings.connections.as_array().cloned().unwrap_or_default();
        // every id written, readable or not, so that none is given again
        for e in &entries {
            if let Some(ConnectionId::Saved(n)) = e
                .get("id")
                .and_then(Value::as_str)
                .and_then(ConnectionId::parse)
            {
                book.next = book.next.max(n.saturating_add(1));
            }
        }
        for e in entries {
            let Some(mut c) = Connection::read(&e) else {
                book.unread.push(e);
                continue;
            };
            if book.find(c.id).is_some() {
                c.id = book.new_id();
            }
            c.name = mended_name(&c.name, c.id.to_string(), book.names(None));
            if let Some(g) = &c.group {
                book.add_group_name(g);
            }
            book.connections.push(c);
        }
        book
    }

    /// Writes it into `settings` (never a secret). An empty book that was never written
    /// leaves the three keys out.
    pub fn write(&self, settings: &mut Settings) {
        let never = self.connections.is_empty() && self.groups.is_empty() && self.unread.is_empty();
        if never && self.next <= 1 {
            settings.connections = Value::Null;
            settings.connection_groups = Value::Null;
            settings.next_connection_id = Value::Null;
            return;
        }
        let mut list: Vec<Value> = self.connections.iter().map(Connection::write).collect();
        list.extend(self.unread.iter().cloned());
        settings.connections = Value::Array(list);
        settings.connection_groups = self.groups.clone().into();
        settings.next_connection_id = self.next.into();
    }

    /// The connections, in their saved order.
    pub fn connections(&self) -> &[Connection] {
        &self.connections
    }

    /// The groups, in their order.
    pub fn groups(&self) -> &[String] {
        &self.groups
    }

    /// The connection `id`.
    pub fn find(&self, id: ConnectionId) -> Option<&Connection> {
        self.connections.iter().find(|c| c.id == id)
    }

    /// The name of `id`, as everything shows it.
    pub fn name_of(&self, id: ConnectionId) -> Option<&str> {
        self.find(id).map(|c| c.name.as_str())
    }

    /// The connections as the drives' window and Paramètres show them (decision 38): those
    /// without a group first, then each group in its order; the digits 1 to 9 follow this.
    pub fn displayed(&self) -> Vec<&Connection> {
        let mut out: Vec<&Connection> = self
            .connections
            .iter()
            .filter(|c| c.group.is_none())
            .collect();
        for g in &self.groups {
            out.extend(
                self.connections
                    .iter()
                    .filter(|c| c.group.as_ref() == Some(g)),
            );
        }
        out
    }

    /// Saves `draft` as a new connection (« Créer »), with a new identifier, at the end of
    /// its group; a group it names that does not exist is made. Returns its identifier.
    ///
    /// # Errors
    ///
    /// The refusals under the fields.
    pub fn create(&mut self, mut draft: Connection) -> Result<ConnectionId, BookError> {
        self.check(&mut draft, None)?;
        draft.id = self.new_id();
        if let Some(g) = &draft.group {
            self.add_group_name(g);
        }
        let id = draft.id;
        self.connections.push(draft);
        Ok(id)
    }

    /// Applies `draft` to the connection `id` (« Appliquer »). The name and the group change
    /// everywhere at once; returns whether what a session uses changed, which an open
    /// session does not take until it is disconnected.
    ///
    /// # Errors
    ///
    /// [`BookError::Unknown`], or the refusals under the fields.
    pub fn apply(&mut self, id: ConnectionId, mut draft: Connection) -> Result<bool, BookError> {
        let at = self.at(id)?;
        self.check(&mut draft, Some(id))?;
        draft.id = id;
        // what this Hold does not know, and what Hold learnt of the server, stay
        draft.extra = self.connections[at].extra.clone();
        if draft.probed.is_none() {
            draft.probed = self.connections[at].probed.clone();
        }
        if let Some(g) = &draft.group {
            self.add_group_name(g);
        }
        let changed = self.connections[at].session_differs(&draft);
        self.connections[at] = draft;
        Ok(changed)
    }

    /// Duplicates `id` (« Dupliquer »): the same fields, a new identifier, the name followed
    /// by « (2) », « (3) »… (decision 39), just after it. Its secret is not copied: it is
    /// asked at the first connection.
    ///
    /// # Errors
    ///
    /// [`BookError::Unknown`].
    pub fn duplicate(&mut self, id: ConnectionId) -> Result<ConnectionId, BookError> {
        let at = self.at(id)?;
        let mut copy = self.connections[at].clone();
        copy.id = self.new_id();
        copy.probed = None;
        let base = copy.name.clone();
        copy.name = (2..)
            .map(|n| format!("{base} ({n})"))
            .find(|n| check_name(n, self.names(None)).is_ok())
            .expect("a free name");
        let new = copy.id;
        self.connections.insert(at + 1, copy);
        Ok(new)
    }

    /// Removes `id` and forgets its secrets in `store` (« Supprimer »); its identifier is
    /// never given again. Returns it, and the alert when Windows did not forget a secret.
    ///
    /// # Errors
    ///
    /// [`BookError::Unknown`].
    pub fn delete(
        &mut self,
        id: ConnectionId,
        store: &dyn SecretStore,
    ) -> Result<(Connection, Option<String>), BookError> {
        let at = self.at(id)?;
        let gone = self.connections.remove(at);
        let alert = forget(store, id)
            .err()
            .map(|(slots, e)| e.forgotten(&slots));
        Ok((gone, alert))
    }

    /// Moves `id` one place up (`Alt ↑`, `by` = -1) or down (`Alt ↓`, 1) among the
    /// connections of its group (decision 40). Returns whether it moved.
    pub fn move_by(&mut self, id: ConnectionId, by: i32) -> bool {
        let Ok(at) = self.at(id) else { return false };
        let group = self.connections[at].group.clone();
        let same: Vec<usize> = (0..self.connections.len())
            .filter(|i| self.connections[*i].group == group)
            .collect();
        let me = same.iter().position(|i| *i == at).expect("in its group");
        let Some(other) = me.checked_add_signed(by as isize).and_then(|j| same.get(j)) else {
            return false;
        };
        self.connections.swap(at, *other);
        true
    }

    /// Puts `id` in `group` (`None`: without a group) at `index` among its connections (a
    /// line dragged). Returns whether it is there.
    pub fn place(&mut self, id: ConnectionId, group: Option<&str>, index: usize) -> bool {
        let Ok(at) = self.at(id) else { return false };
        let group = group.map(|g| self.add_group_name(g));
        let mut c = self.connections.remove(at);
        c.group = group;
        let members: Vec<usize> = (0..self.connections.len())
            .filter(|i| self.connections[*i].group == c.group)
            .collect();
        let to = match members.get(index) {
            Some(i) => *i,
            None => members.last().map_or(self.connections.len(), |i| i + 1),
        };
        self.connections.insert(to, c);
        true
    }

    /// Makes a group (its menu « Nouveau groupe »), right after the group `after`, last when
    /// `after` is `None` or not a group; returns its name as kept. A name already taken is
    /// followed by the first free « (2) », « (3) »…, as « Dupliquer » names (design-ux,
    /// qitem-20261227020406-cc6dd0e1), so that the name given is never refused.
    ///
    /// # Errors
    ///
    /// The refusal under « Groupe » for an empty name (decision 41).
    pub fn add_group(&mut self, name: &str, after: Option<&str>) -> Result<String, FieldError> {
        let base = check_group(name, None)?;
        let taken = |n: &str| {
            self.groups
                .iter()
                .any(|g| g.to_lowercase() == n.to_lowercase())
        };
        let name = (1..)
            .map(|i| {
                if i == 1 {
                    base.clone()
                } else {
                    format!("{base} ({i})")
                }
            })
            .find(|n| !taken(n))
            .expect("a free number");
        let at = (after.and_then(|a| self.groups.iter().position(|g| g == a)))
            .map_or(self.groups.len(), |i| i + 1);
        self.groups.insert(at, name.clone());
        Ok(name)
    }

    /// Renames the group `old`, its connections with it.
    ///
    /// # Errors
    ///
    /// The refusal under « Groupe ».
    pub fn rename_group(&mut self, old: &str, new: &str) -> Result<(), FieldError> {
        let others = self.groups.iter().filter(|g| *g != old).map(String::as_str);
        let new = check_group(new, others)?;
        for g in self.groups.iter_mut().filter(|g| *g == old) {
            *g = new.clone();
        }
        for c in self
            .connections
            .iter_mut()
            .filter(|c| c.group.as_deref() == Some(old))
        {
            c.group = Some(new.clone());
        }
        Ok(())
    }

    /// Removes the group `name`; its connections stay, without a group.
    pub fn remove_group(&mut self, name: &str) {
        self.groups.retain(|g| g != name);
        for c in self
            .connections
            .iter_mut()
            .filter(|c| c.group.as_deref() == Some(name))
        {
            c.group = None;
        }
    }

    /// Which connection the typed `text` names. `None` when it is no address of an offered
    /// kind: the pane then reads it as a path, as before (while FTP is not in
    /// [`super::OFFERED_KINDS`], `ftp://…` gives the refusal of a path not found).
    pub fn resolve(&self, text: &str, offered: &[RemoteKind]) -> Option<Result<Resolved, String>> {
        let address = match Address::parse(text) {
            Ok(a) if is_offered(offered, a.kind) => a,
            Ok(_) | Err(super::AddressError::NotAnAddress) => return None,
            Err(e) => {
                // a wrong address of a kind not offered is no address either
                let offered_kind = text
                    .split_once("://")
                    .and_then(|(s, _)| RemoteKind::from_scheme(s))
                    .is_some_and(|(k, _)| is_offered(offered, k));
                return offered_kind.then(|| Err(e.text().to_string()));
            }
        };
        let Address {
            kind,
            authority,
            path,
            ..
        } = &address;
        if authority.user.is_none() && authority.port.is_none() {
            let folded = authority.host.to_lowercase();
            if let Some(c) = (self.connections.iter())
                .find(|c| c.kind() == *kind && c.name.to_lowercase() == folded)
            {
                let mut path = path.clone();
                if let ConnectionSettings::S3 { bucket, .. } = &c.settings {
                    let first = path.trim_start_matches('/').split('/').next().unwrap_or("");
                    if !bucket.is_empty() && first.is_empty() {
                        // (its root, s3://aws-perso/: where it opens, its bucket; recette 5.1)
                        path = format!("/{bucket}");
                    } else if !bucket.is_empty() && first != bucket {
                        return Some(Err(refusal::other_bucket(&c.name, bucket)));
                    }
                }
                return Some(Ok(Resolved::Saved(RemoteLocation {
                    kind: *kind,
                    connection: c.id,
                    path,
                })));
            }
        }
        let same: Vec<ConnectionId> = (self.connections.iter())
            .filter(|c| same_server(c, &address))
            .map(|c| c.id)
            .collect();
        Some(Ok(match same.as_slice() {
            [] => Resolved::Typed(address),
            [one] => Resolved::Saved(RemoteLocation {
                kind: *kind,
                connection: *one,
                path: path.clone(),
            }),
            _ => Resolved::Candidates(same),
        }))
    }

    fn at(&self, id: ConnectionId) -> Result<usize, BookError> {
        (self.connections.iter().position(|c| c.id == id)).ok_or(BookError::Unknown)
    }

    fn new_id(&mut self) -> ConnectionId {
        let id = ConnectionId::Saved(self.next);
        self.next = self.next.saturating_add(1);
        id
    }

    fn names(&self, except: Option<ConnectionId>) -> impl Iterator<Item = &str> {
        (self.connections.iter())
            .filter(move |c| Some(c.id) != except)
            .map(|c| c.name.as_str())
    }

    /// Checks `draft`'s name and fields, its name and group trimmed.
    fn check(&self, draft: &mut Connection, me: Option<ConnectionId>) -> Result<(), BookError> {
        let mut errors = Vec::new();
        match check_name(&draft.name, self.names(me)) {
            Ok(name) => draft.name = name,
            Err(e) => errors.push(e),
        }
        draft.group = draft
            .group
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .map(String::from);
        errors.extend(draft.field_errors());
        errors.extend(self.second_account(draft, me));
        match errors.is_empty() {
            true => Ok(()),
            false => Err(BookError::Fields(errors)),
        }
    }

    /// Windows takes one account a server: another SMB connection to `draft`'s server with
    /// another account is refused under the share (decision 50).
    fn second_account(&self, draft: &Connection, me: Option<ConnectionId>) -> Option<FieldError> {
        let (server, user) = smb_account(draft)?;
        let other = (self.connections.iter())
            .filter(|c| Some(c.id) != me)
            .filter_map(smb_account)
            .find(|(s, u)| s.eq_ignore_ascii_case(server) && !same_account(server, u, user))?;
        Some(FieldError {
            field: Field::Share,
            text: format!(
                r"\\{server} a déjà une connexion avec {} : Windows n'accepte qu'un compte par serveur.",
                other.1
            ),
        })
    }

    /// Adds the group `name` if no group has it (whatever the case); returns the one kept.
    fn add_group_name(&mut self, name: &str) -> String {
        let name = name.trim();
        if let Some(g) = self
            .groups
            .iter()
            .find(|g| g.to_lowercase() == name.to_lowercase())
        {
            return g.clone();
        }
        self.groups.push(name.to_string());
        name.to_string()
    }
}

/// Whether `c` is on the server `address` names: same kind, host (without case), port and user;
/// an address without a port is on `c`'s default one (990 for implicit FTPS).
fn same_server(c: &Connection, address: &Address) -> bool {
    let a = &address.authority;
    let (host, port, user, default) = match &c.settings {
        ConnectionSettings::Sftp {
            host, port, user, ..
        } => (host, *port, user, 22),
        ConnectionSettings::Ftp {
            host,
            port,
            user,
            tls,
            ..
        } => (host, tls.port(*port), user, tls.default_port()),
        ConnectionSettings::S3 { .. } | ConnectionSettings::Smb { .. } => return false,
    };
    c.kind() == address.kind
        && host.eq_ignore_ascii_case(&a.host)
        && port == a.port.unwrap_or(default)
        && a.user.as_ref().is_none_or(|u| u == user)
}

/// A group's name trimmed, or its refusal (decision 41).
fn check_group<'a>(
    name: &str,
    others: impl IntoIterator<Item = &'a str>,
) -> Result<String, FieldError> {
    let name = name.trim();
    let refuse = |text: &str| FieldError {
        field: Field::Group,
        text: text.to_string(),
    };
    if name.is_empty() {
        return Err(refuse("Indiquez un nom."));
    }
    if others
        .into_iter()
        .any(|o| o.to_lowercase() == name.to_lowercase())
    {
        return Err(refuse("Un groupe porte déjà ce nom."));
    }
    Ok(name.to_string())
}

/// Keeps `secret` of `connection` in `store` when the person asked to (« Retenir »), for
/// `server` ([`Connection::server_by`]). Never blocks the connection: on Windows' refusal, the secret stays in memory and
/// this gives the alert line of the spec. A connection of a day keeps nothing (decision 159).
pub fn remember(
    store: &dyn SecretStore,
    connection: &Connection,
    server: &str,
    slot: SecretSlot,
    secret: &Secret,
) -> Option<String> {
    let target = slot.target(connection.id)?;
    store
        .put(&target, server, secret)
        .err()
        .map(|e| e.alert(slot))
}

/// The secret `slot` kept for `connection`, if it was kept for `server`; `None` for a
/// connection of a day, or one never kept.
///
/// # Errors
///
/// What Windows answered (the secret is then asked).
pub fn recall(
    store: &dyn SecretStore,
    connection: &Connection,
    server: &str,
    slot: SecretSlot,
) -> Result<Option<Secret>, StoreError> {
    match slot.target(connection.id) {
        Some(target) => store.get(&target, server),
        None => Ok(None),
    }
}

/// The secret kept at `target` for `server`; `None` when there is none, when it was kept for
/// another server, or when Windows does not answer (the secret is then asked). Unlike
/// [`recall`], one kept for another server stays: it may be the newer settings'.
pub fn peek(store: &dyn SecretStore, target: &str, server: &str) -> Option<Secret> {
    let kept = store.holds(target, server).ok()?;
    kept.then(|| store.get(target, server).ok().flatten())?
}

/// « 2 onglets », « 1 copie »…
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The question before removing `name` (spec, « Changements non appliqués, sessions
/// ouvertes »; decision 42): the tabs open on it, the copies under way, the secret it keeps.
/// « Supprimer vps-prod ? 2 onglets y sont ouverts, 1 copie est en cours. Son mot de passe
/// retenu est effacé. »
pub fn delete_question(name: &str, tabs: usize, copies: usize, kept: &[SecretSlot]) -> String {
    let mut parts = Vec::new();
    if tabs > 0 {
        let verb = if tabs == 1 {
            "y est ouvert"
        } else {
            "y sont ouverts"
        };
        parts.push(format!("{} {verb}", count(tabs, "onglet", "onglets")));
    }
    if copies > 0 {
        let verb = if copies == 1 {
            "est en cours"
        } else {
            "sont en cours"
        };
        parts.push(format!("{} {verb}", count(copies, "copie", "copies")));
    }
    let mut out = format!("Supprimer {name} ?");
    if !parts.is_empty() {
        out.push(' ');
        out.push_str(&parts.join(", "));
        out.push('.');
    }
    if let Some(s) = kept_erased(kept) {
        out.push(' ');
        out.push_str(&s);
    }
    out
}

/// « Son mot de passe retenu est effacé. », the end of a deletion's question; `None` when no
/// secret is kept.
pub fn kept_erased(kept: &[SecretSlot]) -> Option<String> {
    (!kept.is_empty()).then(|| {
        let (words, plural, feminine) = named(kept, true);
        let verb = if plural { "sont" } else { "est" };
        format!(
            "{words} {} {verb} {}.",
            agreed("retenu", plural, feminine),
            agreed("effacé", plural, feminine)
        )
    })
}

/// The result line of « Appliquer » (spec): « Appliqué. » alone, or, when an open session
/// keeps its old settings, « Appliqué. La session ouverte garde les anciens réglages jusqu'à
/// la déconnexion · 1 copie en cours continue. »
pub fn applied_line(session_kept: bool, copies: usize) -> String {
    if !session_kept {
        return "Appliqué.".to_string();
    }
    let mut out = "Appliqué. La session ouverte garde les anciens réglages jusqu'à la déconnexion"
        .to_string();
    if copies > 0 {
        let verb = if copies == 1 {
            "en cours continue"
        } else {
            "en cours continuent"
        };
        out.push_str(&format!(" · {} {verb}", count(copies, "copie", "copies")));
    }
    out.push('.');
    out
}

/// The server and user of an SMB connection with « Un autre compte »; `None` for any other.
/// Whether `a` and `b` name the same account on `server` (review-qa, PR 3): « jdupont » is
/// « NAS\jdupont » on server « nas », as Windows writes a name without a domain;
/// « jdupont@dom.lan » is « DOM\jdupont ». Case is not compared.
fn same_account(server: &str, a: &str, b: &str) -> bool {
    let canonical = |user: &str| -> (String, String) {
        let user = user.trim().to_lowercase();
        if let Some((domain, name)) = user.split_once('\\') {
            return (domain.to_string(), name.to_string());
        }
        if let Some((name, domain)) = user.split_once('@') {
            let first = domain.split('.').next().unwrap_or(domain);
            return (first.to_string(), name.to_string());
        }
        (server.to_lowercase(), user)
    };
    canonical(a) == canonical(b)
}

pub(crate) fn smb_account(c: &Connection) -> Option<(&str, &str)> {
    let ConnectionSettings::Smb {
        share,
        account: SmbAccount::Other,
        user,
        ..
    } = &c.settings
    else {
        return None;
    };
    let server = share.strip_prefix(r"\\")?.split('\\').next()?;
    (!server.is_empty()).then(|| (server, user.trim()))
}

#[cfg(test)]
#[path = "book_tests.rs"]
mod tests;
