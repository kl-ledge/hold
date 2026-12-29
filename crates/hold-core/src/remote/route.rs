//! Which way a connection goes (spec `2026-12-29-hold-bastions-design.md`, « Se connecter »):
//! directly, through an SSH bastion, or nowhere. [`route`] is the one place that decides, before
//! anything touches the network or opens a terminal: a bastion chosen, gone or unusable never
//! becomes a direct connection.

use super::ssh_config::{Jump, host_config};
use super::{
    Bastion, BastionId, Bastions, Connection, ConnectionSettings, Refusal, SecretSlot, connection,
};
use connection::SftpAuth;

/// The bastion a connection goes through: one of the saved list, or the `ProxyJump` of
/// `~/.ssh/config`. Never a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hop {
    /// The saved bastion; `None` for a `ProxyJump`, which can keep no secret.
    pub id: Option<BastionId>,
    /// Its name in the texts; the host written, for a `ProxyJump`.
    pub name: String,
    /// The host, or a name of `~/.ssh/config`.
    pub host: String,
    /// 22 by default.
    pub port: u16,
    /// The user; empty: the one `ssh` would take.
    pub user: String,
    /// How it signs in.
    pub auth: SftpAuth,
    /// The key file, with [`SftpAuth::Key`].
    pub key: String,
    /// « Retenir » its secret.
    pub remember: bool,
}

impl Hop {
    /// The server its secrets are kept for, as [`Connection::server`] writes one:
    /// `ssh://alice@bastion.exemple.fr:22`.
    pub fn server(&self) -> String {
        connection::capped(format!("ssh://{}@{}:{}", self.user, self.host, self.port))
    }

    /// The key file it signs in with; `None` without « Clé », or with no path given: then it
    /// signs in as with the SSH agent.
    pub fn own_key(&self) -> Option<&str> {
        (self.auth == SftpAuth::Key && !self.key.is_empty()).then_some(self.key.as_str())
    }

    /// The secret it signs in with; `None` with the SSH agent, or a key without a path.
    pub fn secret_slot(&self) -> Option<SecretSlot> {
        match self.auth {
            SftpAuth::Agent => None,
            SftpAuth::Key => self.own_key().map(|_| SecretSlot::Passphrase),
            SftpAuth::Password => Some(SecretSlot::Password),
        }
    }

    /// `alice@bastion.exemple.fr`; the host alone without a user.
    pub fn user_at(&self) -> String {
        match self.user.is_empty() {
            true => self.host.clone(),
            false => format!("{}@{}", self.user, self.host),
        }
    }

    /// Whether `other` signs in elsewhere or otherwise (host, port, user, sign-in, key): a
    /// session open by one is then not by the other. The name and « Retenir » do not count.
    pub fn differs(&self, other: &Hop) -> bool {
        self.id != other.id || !self.signs_in_as(other)
    }

    /// Whether `other`, saved or not, has the same host, port, user, sign-in and key: a secret
    /// of one is then the other's.
    pub fn signs_in_as(&self, other: &Hop) -> bool {
        let way = |h: &Hop| (h.server(), h.auth, h.key.clone());
        way(self) == way(other)
    }
}

impl From<&Bastion> for Hop {
    fn from(b: &Bastion) -> Self {
        Self {
            id: Some(b.id),
            name: b.name.clone(),
            host: b.host.clone(),
            port: b.port,
            user: b.user.clone(),
            auth: b.auth,
            key: b.key.clone(),
            remember: b.remember,
        }
    }
}

/// Which way `c` goes: `None` directly, or through a [`Hop`]. The bastion chosen wins over
/// `ssh_config` (the text of `~/.ssh/config`), whose `ProxyJump` is for SFTP only: it is said of
/// SSH. A kind that goes through none ([`RemoteKind::goes_by_bastion`]) is direct.
///
/// # Errors
///
/// [`Refusal::BastionGone`] for a bastion chosen that is not in the list, or that was written
/// by hand without a host or with an address Hold would not take; [`Refusal::ManyBastions`]
/// for a chain; [`Refusal::ProxyJumpUnread`] for a `ProxyJump` that does not read. None of them
/// may be answered by a direct connection.
pub fn route(
    c: &Connection,
    bastions: &Bastions,
    ssh_config: &str,
) -> Result<Option<Hop>, Refusal> {
    if !c.kind().goes_by_bastion() {
        return Ok(None);
    }
    let Some(chosen) = &c.bastion else {
        return match &c.settings {
            ConnectionSettings::Sftp { host, .. } => jump_of(host, ssh_config),
            _ => Ok(None),
        };
    };
    let bastion = bastions.usable(chosen).ok_or(Refusal::BastionGone)?;
    alone(&bastion.host, ssh_config)?;
    Ok(Some(Hop::from(bastion)))
}

/// The hop `ssh_config` gives `host` by its `ProxyJump`, for a connection or an address typed
/// with no bastion chosen.
///
/// # Errors
///
/// As [`route`].
pub fn jump_of(host: &str, ssh_config: &str) -> Result<Option<Hop>, Refusal> {
    match host_config(ssh_config, host).proxy_jump {
        None | Some(Jump::Direct) => Ok(None),
        Some(Jump::Many) => Err(Refusal::ManyBastions),
        Some(Jump::Unreadable) => Err(Refusal::ProxyJumpUnread),
        Some(Jump::One { user, host, port }) => {
            alone(&host, ssh_config)?;
            Ok(Some(Hop {
                id: None,
                name: host.clone(),
                host,
                port: port.unwrap_or(22),
                user: user.unwrap_or_default(),
                auth: SftpAuth::Agent,
                key: String::new(),
                remember: false,
            }))
        }
    }
}

/// The name of the program by which `ssh_config` has `host` reached (`connect.exe`), for the
/// forms; `None` for a direct connection, or no host yet. `hold-remote` reads the line again when
/// it connects.
///
/// # Errors
///
/// [`Refusal::ProxyCommandUnread`].
pub fn program_to(
    host: &str,
    port: u16,
    user: &str,
    ssh_config: &str,
) -> Result<Option<String>, Refusal> {
    if host.is_empty() {
        return Ok(None);
    }
    let found = host_config(ssh_config, host);
    // (none given: the Windows account's, which is only known where it connects)
    let given = [Some(user), found.user.as_deref()];
    let user = (given.into_iter().flatten())
        .find(|u| !u.is_empty())
        .unwrap_or("moi");
    match found.proxy(host, port, user) {
        Ok(command) => Ok(command.map(|c| c.name().to_string())),
        Err(_) => Err(Refusal::ProxyCommandUnread),
    }
}

/// Refuses a bastion that `ssh_config` itself reaches through another: Hold follows one.
///
/// # Errors
///
/// [`Refusal::ManyBastions`], or [`Refusal::ProxyJumpUnread`].
pub(crate) fn alone(bastion: &str, ssh_config: &str) -> Result<(), Refusal> {
    match host_config(ssh_config, bastion).proxy_jump {
        None | Some(Jump::Direct) => Ok(()),
        Some(Jump::Unreadable) => Err(Refusal::ProxyJumpUnread),
        Some(Jump::One { .. } | Jump::Many) => Err(Refusal::ManyBastions),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{ConnectionId, RemoteKind, SERVER_MAX};
    use crate::settings::Settings;
    use serde_json::json;

    fn bastions() -> Bastions {
        let entry = |id: &str, name: &str, host: &str| {
            json!({ "id": id, "name": name, "host": host, "port": 2222, "user": "alice",
                "auth": "key", "key": "~/.ssh/id_bastion", "remember": true })
        };
        Bastions::read(&Settings {
            bastions: json!([
                entry("b1", "Bastion prod", "bastion.exemple.fr"),
                entry("b2", "Bastion client", "client.exemple.fr"),
                entry("b3", "À la main", "-oProxyCommand=calc"),
                entry("b4", "Sans hôte", ""),
            ]),
            ..Settings::default()
        })
    }

    fn sftp(host: &str, bastion: Option<&str>) -> Connection {
        let mut c = Connection::new(ConnectionId::Saved(1), "srv-interne", RemoteKind::Sftp);
        if let ConnectionSettings::Sftp { host: h, .. } = &mut c.settings {
            *h = host.into();
        }
        c.bastion = bastion.map(str::to_string);
        c
    }

    const HOST: &str = "srv-interne.exemple.lan";
    const JUMP: &str = "Host *.exemple.lan\n ProxyJump bob@rebond.exemple.fr:2200\n";

    fn via(config: &str, bastion: Option<&str>) -> Result<Option<Hop>, Refusal> {
        route(&sftp(HOST, bastion), &bastions(), config)
    }

    #[test]
    fn route_without_anything_is_direct() {
        assert_eq!(via("", None), Ok(None));
        assert_eq!(via("Host *\n ProxyJump none\n", None), Ok(None));
    }

    #[test]
    fn route_takes_the_bastion_chosen_over_the_file() {
        let all = bastions();
        let chosen: &Bastion = all.find("b1").unwrap();
        for config in ["", JUMP] {
            let hop = via(config, Some("b1")).unwrap().unwrap();
            assert_eq!(hop, Hop::from(chosen));
            assert_eq!(hop.id, Some(chosen.id));
            assert_eq!(hop.name, "Bastion prod");
            assert_eq!(hop.server(), "ssh://alice@bastion.exemple.fr:2222");
            assert_eq!(hop.secret_slot(), Some(SecretSlot::Passphrase));
            assert!(hop.remember);
        }
    }

    #[test]
    fn a_bastion_with_a_key_but_no_path_signs_in_as_with_the_agent() {
        let mut hop = Hop::from(bastions().find("b1").unwrap());
        assert_eq!(hop.secret_slot(), Some(SecretSlot::Passphrase));
        hop.key.clear();
        assert_eq!(hop.secret_slot(), None);
    }

    #[test]
    fn route_never_goes_direct_when_the_bastion_is_gone() {
        // gone, unreadable, empty, or written by hand with an address ssh would read otherwise
        for id in ["b9", "zz9", "", "b3", "b4"] {
            assert_eq!(via("", Some(id)), Err(Refusal::BastionGone), "{id}");
            assert_eq!(via(JUMP, Some(id)), Err(Refusal::BastionGone), "{id}");
        }
    }

    #[test]
    fn route_follows_proxy_jump() {
        let hop = via(JUMP, None).unwrap().unwrap();
        assert_eq!(
            hop,
            Hop {
                id: None,
                name: "rebond.exemple.fr".into(),
                host: "rebond.exemple.fr".into(),
                port: 2200,
                user: "bob".into(),
                auth: SftpAuth::Agent,
                key: String::new(),
                remember: false,
            }
        );
        assert_eq!(hop.secret_slot(), None);
        assert_eq!(jump_of(HOST, JUMP), Ok(Some(hop)));
        let bare = jump_of(
            HOST,
            "Host rebond\n ProxyJump none\nHost *\n ProxyJump rebond\n",
        );
        let bare = bare.unwrap().unwrap();
        assert_eq!((bare.user.as_str(), bare.port), ("", 22));
    }

    #[test]
    fn route_refuses_a_chain_of_bastions() {
        let two = "ProxyJump a.exemple.fr,b.exemple.fr\n";
        assert_eq!(via(two, None), Err(Refusal::ManyBastions));
        // a bastion, of the file or of the list, that itself has one
        let chain = "Host *.exemple.lan\n ProxyJump rebond\nHost rebond bastion.exemple.fr\n ProxyJump autre.exemple.fr\n";
        assert_eq!(via(chain, None), Err(Refusal::ManyBastions));
        assert_eq!(via(chain, Some("b1")), Err(Refusal::ManyBastions));
        let many = "Host bastion.exemple.fr\n ProxyJump a.exemple.fr,b.exemple.fr\n";
        assert_eq!(via(many, Some("b1")), Err(Refusal::ManyBastions));
        let none = "Host bastion.exemple.fr\n ProxyJump none\n";
        assert!(via(none, Some("b1")).unwrap().is_some());
    }

    #[test]
    fn route_refuses_a_proxy_jump_it_cannot_read() {
        let unread = || Err(Refusal::ProxyJumpUnread);
        assert_eq!(via("ProxyJump -oProxyCommand=calc\n", None), unread());
        let chained = "Host bastion.exemple.fr rebond\n ProxyJump a b\nHost *.exemple.lan\n ProxyJump rebond\n";
        assert_eq!(via(chained, Some("b1")), unread());
        assert_eq!(via(chained, None), unread());
    }

    #[test]
    fn route_ignores_the_bastion_of_another_kind() {
        let mut c = Connection::new(ConnectionId::Saved(1), "x", RemoteKind::Smb);
        assert_eq!(route(&c, &bastions(), JUMP), Ok(None));
        c.bastion = Some("b1".into());
        assert_eq!(route(&c, &bastions(), JUMP), Ok(None));
    }

    #[test]
    fn s3_and_ftp_go_by_the_bastion_chosen_and_by_no_proxy_jump() {
        for kind in [RemoteKind::S3, RemoteKind::Ftp] {
            let mut c = Connection::new(ConnectionId::Saved(1), "x", kind);
            assert_eq!(route(&c, &bastions(), JUMP), Ok(None));
            let every = "Host *\n ProxyJump rebond.exemple.fr\n";
            assert_eq!(route(&c, &bastions(), every), Ok(None));
            c.bastion = Some("b1".into());
            let hop = route(&c, &bastions(), "").unwrap().unwrap();
            assert_eq!(hop.name, "Bastion prod");
            // never directly, whatever is wrong with the bastion
            assert_eq!(route(&c, &bastions(), every), Err(Refusal::ManyBastions));
            c.bastion = Some("b9".into());
            assert_eq!(route(&c, &bastions(), ""), Err(Refusal::BastionGone));
        }
    }

    #[test]
    fn an_s3_key_is_kept_whatever_the_bastion() {
        let c = Connection::new(ConnectionId::Saved(1), "x", RemoteKind::S3);
        let hop = Hop::from(bastions().find("b1").unwrap());
        assert_eq!(c.server_by(Some(&hop)), c.server());
    }

    #[test]
    fn server_by_says_the_bastion_passed_through() {
        let all = bastions();
        let hop = |id| Hop::from(all.find(id).unwrap());
        for kind in [
            RemoteKind::Sftp,
            RemoteKind::Ftp,
            RemoteKind::Smb,
            RemoteKind::S3,
        ] {
            let c = Connection::new(ConnectionId::Saved(1), "x", kind);
            assert_eq!(c.server_by(None), c.server());
        }
        let c = sftp(HOST, Some("b1"));
        let prod = c.server_by(Some(&hop("b1")));
        assert_eq!(
            prod,
            format!("{} via ssh://alice@bastion.exemple.fr:2222", c.server())
        );
        assert_ne!(prod, c.server_by(Some(&hop("b2"))));
        // cut only once the bastion is said: still within the Credential Manager's room, and
        // still telling two bastions apart
        let long = sftp(&format!("{}.exemple.lan", "a".repeat(300)), None);
        let (one, two) = (
            long.server_by(Some(&hop("b1"))),
            long.server_by(Some(&hop("b2"))),
        );
        assert!(one.encode_utf16().count() <= SERVER_MAX);
        assert!(two.encode_utf16().count() <= SERVER_MAX);
        assert_ne!(one, two);
        assert_ne!(one, long.server());
    }
}
