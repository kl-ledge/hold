//! The saved SSH bastions (spec `2026-12-29-hold-bastions-design.md`): a server reached only
//! through another one names its bastion in its connection ([`Connection::bastion`]). Here: a
//! bastion, its `utilisateur@hôte:port` address, the list and its rules.
//!
//! In `settings.json`: `bastions`, in the order they were added, and `nextBastionId`, so that an
//! identifier is never reused. Entries this Hold cannot read are kept as written, at the end.
//! Never a secret.
//!
//! [`Connection::bastion`]: super::Connection::bastion

use std::fmt;
use std::net::Ipv6Addr;

use serde_json::{Map, Value};

use super::address::split_port;
use super::connection::{Field, FieldError, PORT, SftpAuth, check_name, mended_name, name_refusal};
use super::{AddressError, BookError};
use crate::settings::Settings;

/// « Donnez-lui un nom. »
const NAME_EMPTY: &str = "Donnez-lui un nom.";
/// Another bastion has it, whatever the case.
const NAME_TAKEN: &str = "Un bastion porte déjà ce nom.";
/// With `/`, `:` or `@`, as for a connection's name.
const NAME_CHARACTERS: &str = "Un nom de bastion ne peut pas contenir / : @";
/// No address.
const ADDRESS_EMPTY: &str = "Indiquez son adresse.";
/// An address that is not `utilisateur@hôte:port`.
const ADDRESS_INVALID: &str = "Cette adresse n'est pas valide.";

/// The keys [`Bastion::read`] takes; any other is kept in [`Bastion::extra`].
const KNOWN: &[&str] = &[
    "id", "name", "host", "port", "user", "auth", "key", "remember",
];

/// The identifier of a bastion: `b1`, `b2`…, created once, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BastionId(u32);

impl BastionId {
    /// The identifier written as `text` (`b3`); `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        text.strip_prefix('b').and_then(super::id::number).map(Self)
    }
}

impl fmt::Display for BastionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "b{}", self.0)
    }
}

impl serde::Serialize for BastionId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for BastionId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("not a bastion id"))
    }
}

/// A saved bastion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bastion {
    /// Its stable identifier.
    pub id: BastionId,
    /// Its name: unique without case, with the rules of a connection's ([`check_name`]).
    pub name: String,
    /// The host, or a name of `~/.ssh/config`; an IPv6 address without its brackets.
    pub host: String,
    /// 22 by default.
    pub port: u16,
    /// The user; empty: the one `ssh` would take.
    pub user: String,
    /// How it signs in.
    pub auth: SftpAuth,
    /// The key file, with [`SftpAuth::Key`].
    pub key: String,
    /// « Retenir » its secret in the Credential Manager.
    pub remember: bool,
    /// The fields this Hold does not know, kept in their order.
    pub extra: Map<String, Value>,
}

impl Bastion {
    /// Reads a bastion written in `settings.json`; `None` without a readable id, which the
    /// list then keeps as written.
    pub fn read(value: &Value) -> Option<Self> {
        let o = value.as_object()?;
        let id = BastionId::parse(o.get("id")?.as_str()?)?;
        let text = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        Some(Self {
            id,
            name: text("name"),
            host: text("host"),
            port: o
                .get("port")
                .and_then(Value::as_u64)
                .and_then(|p| u16::try_from(p).ok())
                .filter(|p| *p > 0)
                .unwrap_or(22),
            user: text("user"),
            auth: SftpAuth::from_written(&text("auth")),
            key: text("key"),
            remember: o.get("remember").and_then(Value::as_bool).unwrap_or(true),
            extra: o
                .iter()
                .filter(|(k, _)| !KNOWN.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        })
    }

    /// Writes it for `settings.json`: never a secret.
    pub fn write(&self) -> Value {
        let mut o = Map::new();
        let mut put = |k: &str, v: Value| {
            o.insert(k.to_string(), v);
        };
        put("id", self.id.to_string().into());
        put("name", self.name.clone().into());
        put("host", self.host.clone().into());
        put("port", self.port.into());
        put("user", self.user.clone().into());
        put("auth", self.auth.written().into());
        put("key", self.key.clone().into());
        put("remember", self.remember.into());
        for (k, v) in &self.extra {
            put(k, v.clone());
        }
        Value::Object(o)
    }

    /// Whether its host and user can be handed to `ssh` and to a shell: what
    /// [`Self::parse_address`] takes. An entry of `settings.json` written by hand is read
    /// without this check.
    pub fn is_safe(&self) -> bool {
        is_safe(&self.user, &self.host)
    }

    /// `alice@bastion.exemple.fr`, `:2222` when not 22, an IPv6 host in brackets.
    pub fn address(&self) -> String {
        address(&self.user, &self.host, self.port)
    }

    /// The user, host and port of `utilisateur@hôte:port` as typed; no user: empty; no port:
    /// 22. The last `@` ends the user, which may hold one.
    ///
    /// # Errors
    ///
    /// The refusal under « Adresse » (or « Port »). A password written in the address is
    /// refused, so that it never reaches `settings.json`.
    pub fn parse_address(text: &str) -> Result<(String, String, u16), FieldError> {
        let (user, host, port) = Self::parse_place(text)?;
        Ok((user, host, port.unwrap_or(22)))
    }

    /// [`Self::parse_address`], the port only when written.
    pub(super) fn parse_place(text: &str) -> Result<(String, String, Option<u16>), FieldError> {
        let text = text.trim();
        // an URL (`ssh://…`), not an address: its `:` is no password's
        if text.contains("://") {
            return Err(refuse(ADDRESS_INVALID));
        }
        let (user, place) = match text.rsplit_once('@') {
            Some(("", _)) => return Err(refuse(ADDRESS_INVALID)),
            Some((user, _)) if user.contains(':') => {
                return Err(refuse(AddressError::Password.text()));
            }
            Some((user, place)) => (user, place),
            None => ("", text),
        };
        let (host, port) = if place.parse::<Ipv6Addr>().is_ok() {
            (place, None)
        } else {
            let (host, port) = split_port(place).map_err(|e| match e {
                AddressError::BadPort => FieldError {
                    field: Field::Port,
                    text: PORT.to_string(),
                },
                _ => refuse(ADDRESS_INVALID),
            })?;
            // brackets hold an IPv6 address, and only they may hold one
            let wrong = match place.starts_with('[') {
                true => host.parse::<Ipv6Addr>().is_err(),
                false => host.contains(':'),
            };
            if wrong {
                return Err(refuse(ADDRESS_INVALID));
            }
            (host, port)
        };
        match address_refusal(user, host, port.unwrap_or(22)) {
            Some(e) => Err(e),
            None => Ok((user.to_string(), host.to_string(), port)),
        }
    }
}

/// `user@host:port` as `ssh -J` reads it: no user, no `@`; port 22 not written; an IPv6 host
/// in brackets. `hold_remote::ssh::address` always writes the port, on purpose: a refusal says
/// where it knocked; here, `~/.ssh/config` may still give another port than 22.
pub(crate) fn address(user: &str, host: &str, port: u16) -> String {
    let mut out = String::new();
    if !user.is_empty() {
        out = format!("{user}@");
    }
    match host.contains(':') {
        true => out.push_str(&format!("[{host}]")),
        false => out.push_str(host),
    }
    if port != 22 {
        out.push_str(&format!(":{port}"));
    }
    out
}

/// A refusal under « Adresse ».
fn refuse(text: &str) -> FieldError {
    FieldError {
        field: Field::Host,
        text: text.to_string(),
    }
}

/// Whether neither `user` nor `host` would be read as something else: a leading `-` by `ssh`
/// as an option; a space, a control character (line breaks included) or a shell's character by
/// a shell. A user keeps the backslash (`DOMAINE\alice`); a host has none, nor `/` or `@`.
fn is_safe(user: &str, host: &str) -> bool {
    let safe = |s: &str| {
        !s.starts_with('-')
            && !s
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || "\"'`$;|&<>()^%!".contains(c))
    };
    safe(user) && safe(host) && !host.contains(['\\', '/', '@'])
}

/// Why this user, host and port are not a bastion's.
fn address_refusal(user: &str, host: &str, port: u16) -> Option<FieldError> {
    if host.is_empty() {
        Some(refuse(ADDRESS_EMPTY))
    } else if !is_safe(user, host) {
        Some(refuse(ADDRESS_INVALID))
    } else if user.contains(':') {
        Some(refuse(AddressError::Password.text()))
    } else if port == 0 {
        Some(FieldError {
            field: Field::Port,
            text: PORT.to_string(),
        })
    } else {
        None
    }
}

/// The saved bastions, in the order they were added.
#[derive(Debug, Clone, PartialEq)]
pub struct Bastions {
    list: Vec<Bastion>,
    /// The number of the next identifier: above every one ever given.
    next: u32,
    /// Entries this Hold cannot read, kept as written.
    unread: Vec<Value>,
}

impl Default for Bastions {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            next: 1,
            unread: Vec::new(),
        }
    }
}

impl Bastions {
    /// The bastions `settings` keeps, mended as the connections are: an entry without a
    /// readable id is kept as written; a second entry with the same id gets a new one; a name
    /// that breaks the rules or repeats another is mended; the next identifier is above every
    /// one written.
    pub fn read(settings: &Settings) -> Self {
        let mut bastions = Self {
            next: settings
                .next_bastion_id
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(1)
                .max(1),
            ..Self::default()
        };
        let entries = settings.bastions.as_array().cloned().unwrap_or_default();
        // every id written, readable or not, so that none is given again
        for e in &entries {
            if let Some(id) = e
                .get("id")
                .and_then(Value::as_str)
                .and_then(BastionId::parse)
            {
                bastions.next = bastions.next.max(id.0.saturating_add(1));
            }
        }
        for e in entries {
            let Some(mut b) = Bastion::read(&e) else {
                bastions.unread.push(e);
                continue;
            };
            if bastions.list.iter().any(|o| o.id == b.id) {
                b.id = bastions.new_id();
            }
            b.name = mended_name(&b.name, b.id.to_string(), bastions.names(None));
            bastions.list.push(b);
        }
        bastions
    }

    /// Writes them into `settings`. An empty list that was never written leaves both keys out.
    pub fn write(&self, settings: &mut Settings) {
        if self.list.is_empty() && self.unread.is_empty() && self.next <= 1 {
            settings.bastions = Value::Null;
            settings.next_bastion_id = Value::Null;
            return;
        }
        let mut list: Vec<Value> = self.list.iter().map(Bastion::write).collect();
        list.extend(self.unread.iter().cloned());
        settings.bastions = Value::Array(list);
        settings.next_bastion_id = self.next.into();
    }

    /// The bastions, in their order.
    pub fn all(&self) -> &[Bastion] {
        &self.list
    }

    /// The bastion written `id` in a connection; `None` when there is none, or when the text is
    /// no identifier.
    pub fn find(&self, id: &str) -> Option<&Bastion> {
        let id = BastionId::parse(id)?;
        self.list.iter().find(|b| b.id == id)
    }

    /// [`Self::find`], when a connection can go through it: not one written by hand without a
    /// host or with an address Hold would not take.
    pub fn usable(&self, id: &str) -> Option<&Bastion> {
        self.find(id).filter(|b| !b.host.is_empty() && b.is_safe())
    }

    /// The refusals under the fields of `draft`, for the bastion `me` or a new one; saves
    /// nothing.
    pub fn refusals(&self, draft: &Bastion, me: Option<BastionId>) -> Vec<FieldError> {
        match self.check(&mut draft.clone(), me) {
            Err(BookError::Fields(refusals)) => refusals,
            _ => Vec::new(),
        }
    }

    /// Saves `draft` as a new bastion (« Ajouter »), at the end, with a new identifier.
    ///
    /// # Errors
    ///
    /// The refusals under the fields.
    pub fn create(&mut self, mut draft: Bastion) -> Result<BastionId, BookError> {
        self.check(&mut draft, None)?;
        draft.id = self.new_id();
        let id = draft.id;
        self.list.push(draft);
        Ok(id)
    }

    /// Applies `draft` to the bastion `id` (« Appliquer »).
    ///
    /// # Errors
    ///
    /// [`BookError::Unknown`], or the refusals under the fields.
    pub fn apply(&mut self, id: BastionId, mut draft: Bastion) -> Result<(), BookError> {
        let at = (self.list.iter().position(|b| b.id == id)).ok_or(BookError::Unknown)?;
        self.check(&mut draft, Some(id))?;
        draft.id = id;
        // what this Hold does not know stays
        draft.extra = self.list[at].extra.clone();
        self.list[at] = draft;
        Ok(())
    }

    /// Removes `id`; its identifier is never given again. Returns it. Its secrets are the
    /// caller's to forget, and whether a connection uses it the caller's to check.
    pub fn delete(&mut self, id: BastionId) -> Option<Bastion> {
        let at = self.list.iter().position(|b| b.id == id)?;
        Some(self.list.remove(at))
    }

    fn new_id(&mut self) -> BastionId {
        let id = BastionId(self.next);
        self.next = self.next.saturating_add(1);
        id
    }

    /// The name of a new bastion made from its address alone: `host`, its characters allowed,
    /// numbered when taken.
    pub fn free_name(&self, host: &str) -> String {
        // (no host: the address is refused, and the name with nothing to say)
        mended_name(host, "bastion".to_string(), self.names(None))
    }

    fn names(&self, except: Option<BastionId>) -> impl Iterator<Item = &str> {
        (self.list.iter())
            .filter(move |b| Some(b.id) != except)
            .map(|b| b.name.as_str())
    }

    /// Checks `draft`'s name and address, its name trimmed.
    fn check(&self, draft: &mut Bastion, me: Option<BastionId>) -> Result<(), BookError> {
        let mut errors = Vec::new();
        match check_name(&draft.name, self.names(me)) {
            Ok(name) => draft.name = name,
            Err(mut e) => {
                // (a connection's rules, said of a bastion)
                let said = match e.text.as_str() {
                    name_refusal::EMPTY => Some(NAME_EMPTY),
                    name_refusal::TAKEN => Some(NAME_TAKEN),
                    name_refusal::CHARACTERS => Some(NAME_CHARACTERS),
                    _ => None,
                };
                if let Some(said) = said {
                    e.text = said.to_string();
                }
                errors.push(e);
            }
        }
        errors.extend(address_refusal(&draft.user, &draft.host, draft.port));
        match errors.is_empty() {
            true => Ok(()),
            false => Err(BookError::Fields(errors)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::connection::PORT;
    use crate::settings::{Settings, lenient_notes};
    use serde_json::json;

    fn spec_example() -> Value {
        json!({ "id": "b1", "name": "Bastion prod", "host": "bastion.exemple.fr", "port": 22,
            "user": "alice", "auth": "key", "key": "~/.ssh/id_bastion", "remember": true })
    }

    fn bastion(name: &str) -> Bastion {
        let mut b = Bastion::read(&spec_example()).unwrap();
        b.name = name.into();
        b
    }

    fn refusals(refused: Result<impl std::fmt::Debug, BookError>) -> Vec<(Field, String)> {
        let Err(BookError::Fields(errors)) = refused else {
            panic!("refused under the fields: {refused:?}")
        };
        errors.into_iter().map(|e| (e.field, e.text)).collect()
    }

    #[test]
    fn the_spec_example_reads_and_writes_back() {
        let b = Bastion::read(&spec_example()).unwrap();
        assert_eq!(b.id.to_string(), "b1");
        assert_eq!(b.auth, SftpAuth::Key);
        assert_eq!(b.write(), spec_example());
        let mut newer = spec_example();
        newer["future"] = json!({"a": 1});
        let b = Bastion::read(&newer).unwrap();
        assert_eq!(b.extra.get("future"), Some(&json!({"a": 1})));
        assert_eq!(b.write(), newer);
    }

    #[test]
    fn an_entry_not_understood_is_kept() {
        let no_id = json!({"name": "sans id", "host": "h.exemple.fr"});
        let settings: Settings = serde_json::from_value(json!({
            "bastions": [no_id, spec_example(), {"id": "b7", "name": "autre"}, "b9"],
            "nextBastionId": 1
        }))
        .unwrap();
        let mut list = Bastions::read(&settings);
        assert_eq!(list.all().len(), 2);
        assert!(list.find("b1").is_some());
        assert!(list.find("zz9").is_none() && list.find("b01").is_none());
        let added = list.create(bastion("Nouveau")).unwrap();
        assert_eq!(added.to_string(), "b8");
        assert_eq!(list.delete(added).unwrap().name, "Nouveau");
        assert!(list.delete(added).is_none());
        let mut out = Settings::default();
        list.write(&mut out);
        assert_eq!(out.bastions[2], no_id);
        assert_eq!(out.bastions[3], json!("b9"));
        assert_eq!(out.next_bastion_id, json!(9));
        // and after a save and a read
        let mut again = Bastions::read(&out);
        assert_eq!(again.create(bastion("Encore")).unwrap().to_string(), "b9");
    }

    #[test]
    fn entries_written_by_hand_are_mended() {
        let settings = Settings {
            bastions: json!([
                {"id": "b2", "name": "Bastion"},
                {"id": "b2", "name": "BASTION"},
                {"id": "b3", "name": " "}
            ]),
            ..Settings::default()
        };
        let seen: Vec<(String, String)> = (Bastions::read(&settings).all().iter())
            .map(|b| (b.id.to_string(), b.name.clone()))
            .collect();
        let want = [("b2", "Bastion"), ("b4", "BASTION (2)"), ("b3", "b3")];
        assert_eq!(seen, want.map(|(a, b)| (a.to_string(), b.to_string())));
    }

    #[test]
    fn no_bastion_writes_no_key() {
        let mut settings = Settings::default();
        Bastions::default().write(&mut settings);
        let file = serde_json::to_value(&settings).unwrap();
        for key in ["bastions", "nextBastionId"] {
            assert!(file.get(key).is_none(), "{key}");
        }
        assert_eq!(file["bastionsFolded"], json!(false));
        // the last one removed: the list stays, so that its identifier is not given again
        let mut list = Bastions::default();
        let id = list.create(bastion("x")).unwrap();
        list.delete(id);
        list.write(&mut settings);
        assert_eq!(settings.bastions, json!([]));
        assert_eq!(settings.next_bastion_id, json!(2));
    }

    #[test]
    fn a_typo_in_the_fold_does_not_lose_the_file() {
        let document = json!({"bastionsFolded": "yes", "showHidden": true});
        assert_eq!(
            lenient_notes(&document),
            [r#"bastionsFolded: "yes" not understood, default used"#]
        );
        let s: Settings = serde_json::from_value(document).unwrap();
        assert!(!s.bastions_folded && s.show_hidden);
    }

    #[test]
    fn addresses() {
        let cases = [
            (
                "alice@bastion.exemple.fr",
                "alice",
                "bastion.exemple.fr",
                22,
            ),
            ("alice@198.51.100.7:2222", "alice", "198.51.100.7", 2222),
            ("alice@[2001:db8::1]:2222", "alice", "2001:db8::1", 2222),
            ("[2001:db8::1]", "", "2001:db8::1", 22),
            ("bastion", "", "bastion", 22),
            (
                "alice@exemple.fr@bastion",
                "alice@exemple.fr",
                "bastion",
                22,
            ),
        ];
        for (text, user, host, port) in cases {
            let parsed = Bastion::parse_address(text).unwrap();
            assert_eq!(parsed, (user.into(), host.into(), port), "{text}");
            let mut b = bastion("x");
            (b.user, b.host, b.port) = parsed;
            assert_eq!(b.address(), text);
        }
        // an IPv6 address without its brackets is no host and port
        assert_eq!(
            Bastion::parse_address(" 2001:db8::1 ").unwrap(),
            (String::new(), "2001:db8::1".into(), 22)
        );
        let refused = |t: &str| Bastion::parse_address(t).unwrap_err();
        for empty in ["", "  ", "alice@", "alice@:22"] {
            assert_eq!(refused(empty).text, "Indiquez son adresse.", "{empty}");
        }
        for port in ["a@h:0", "a@h:70000", "a@h:x", "a@[2001:db8::1]:"] {
            assert_eq!(
                refused(port),
                FieldError {
                    field: Field::Port,
                    text: PORT.into()
                }
            );
        }
        for bad in [
            "-oProxyCommand=x",
            "-l@h",
            "a@-h",
            "a b@h",
            "a@h x",
            "a\"@h",
            "a@h'",
            "a\u{7}@h",
            "a@h\ty",
            "@h",
            "a@h/dossier",
            "a@h:1:2",
            "a@[2001:db8::1",
        ] {
            assert_eq!(
                refused(bad).text,
                "Cette adresse n'est pas valide.",
                "{bad:?}"
            );
        }
        // a password typed in the address never reaches settings.json
        assert_eq!(
            refused("alice:hunter2@h").text,
            crate::remote::AddressError::Password.text()
        );
    }

    #[test]
    fn what_a_shell_or_ssh_would_read_is_refused() {
        let invalid = "Cette adresse n'est pas valide.";
        let refused = |t: &str| Bastion::parse_address(t).unwrap_err().text;
        for c in "`$;|&<>()^%!\n\r\"'".chars() {
            for text in [format!("a{c}b@h"), format!("a@h{c}x")] {
                assert_eq!(refused(&text), invalid, "{text:?}");
            }
        }
        // the backslash: a domain's in the user, nothing in a host
        assert_eq!(refused("alice@h\\x"), invalid);
        assert_eq!(
            Bastion::parse_address("DOMAINE\\alice@h").unwrap().0,
            "DOMAINE\\alice"
        );
        // between brackets, an IPv6 address and nothing else, without a zone
        for text in [
            "a@[h]",
            "a@[198.51.100.7]",
            "a@[fe80::1%eth0]",
            "[2001:db8::g]:22",
        ] {
            assert_eq!(refused(text), invalid, "{text}");
        }
        // an URL is no address, and no password either
        for text in ["ssh://alice@h", "ssh://h", "ssh://alice@h:22"] {
            assert_eq!(refused(text), invalid, "{text}");
        }
    }

    #[test]
    fn an_entry_written_by_hand_says_whether_it_is_safe() {
        let safe = |user: &str, host: &str| {
            let mut b = bastion("x");
            (b.user, b.host) = (user.into(), host.into());
            b.is_safe()
        };
        assert!(safe("alice", "bastion.exemple.fr"));
        assert!(safe("", "2001:db8::1"));
        assert!(safe("DOMAINE\\alice", "h"));
        for (user, host) in [
            ("-l", "h"),
            ("a", "-oProxyCommand=x"),
            ("a;b", "h"),
            ("a", "h$(x)"),
            ("a", "h\\x"),
            ("a b", "h"),
        ] {
            assert!(!safe(user, host), "{user:?} {host:?}");
        }
    }

    #[test]
    fn names() {
        let mut list = Bastions::default();
        assert_eq!(
            refusals(list.create(bastion("  "))),
            [(Field::Name, "Donnez-lui un nom.".into())]
        );
        let id = list.create(bastion(" Bastion prod ")).unwrap();
        assert_eq!(list.all()[0].name, "Bastion prod");
        assert_eq!(
            refusals(list.create(bastion("BASTION PROD"))),
            [(Field::Name, "Un bastion porte déjà ce nom.".into())]
        );
        assert_eq!(
            refusals(list.create(bastion("a/b"))),
            [(
                Field::Name,
                "Un nom de bastion ne peut pas contenir / : @".into()
            )]
        );
        // its own name is not taken
        list.apply(id, bastion("BASTION prod")).unwrap();
        assert_eq!(list.all()[0].name, "BASTION prod");
    }

    #[test]
    fn create_and_apply_check_the_address() {
        let mut list = Bastions::default();
        let mut draft = bastion("x");
        draft.host = String::new();
        draft.port = 0;
        assert_eq!(
            refusals(list.create(draft.clone())),
            [(Field::Host, "Indiquez son adresse.".into())]
        );
        draft.host = "-oProxyCommand=x".into();
        assert_eq!(refusals(list.create(draft.clone()))[0].0, Field::Host);
        draft.host = "h".into();
        assert_eq!(refusals(list.create(draft)), [(Field::Port, PORT.into())]);
        assert!(list.all().is_empty());
    }

    #[test]
    fn apply_keeps_the_identifier_and_the_unknown_fields() {
        let mut newer = spec_example();
        newer["future"] = json!(1);
        let settings = Settings {
            bastions: json!([newer]),
            ..Settings::default()
        };
        let mut list = Bastions::read(&settings);
        let id = list.all()[0].id;
        let mut draft = bastion("autre");
        draft.id = BastionId::parse("b5").unwrap();
        list.apply(id, draft).unwrap();
        let b = list.find("b1").unwrap();
        assert_eq!(
            (b.name.as_str(), b.extra.get("future")),
            ("autre", Some(&json!(1)))
        );
        assert_eq!(
            list.apply(BastionId::parse("b9").unwrap(), bastion("y")),
            Err(BookError::Unknown)
        );
    }
}
