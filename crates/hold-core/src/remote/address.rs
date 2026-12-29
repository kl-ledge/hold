//! Writing and reading a remote address (spec, « Adresses, noms et identifiants »):
//! `type://nom/chemin` for a connection, `type://utilisateur@hôte[:port]/chemin` for an address
//! typed without one. After the authority, the path is taken **as is**, without any decoding:
//! `%20` stays the three characters `%20`, a space is written as a space, so a path is written
//! and read back identically. A control character is not typable: such a path has no address.
//! SMB has no address of its own: it keeps UNC paths.
//!
//! Only the grammar lives here; which connection an address names is the book's
//! ([`super::Book::resolve`]).

use std::fmt;

use super::RemoteKind;

/// Who and where: a connection's name, or a user, a host and a port.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Authority {
    /// The user before `@`.
    pub user: Option<String>,
    /// The host, or the name of a connection; an IPv6 address without its brackets.
    pub host: String,
    /// The port after `:`.
    pub port: Option<u16>,
}

/// An address, as typed or as written.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Address {
    /// The kind of source.
    pub kind: RemoteKind,
    /// `ftps://`: TLS asked for in the address (FTP only).
    pub tls: bool,
    /// Who and where.
    pub authority: Authority,
    /// The path, starting with `/`; `/` when the address has none.
    pub path: String,
}

/// Why a text is not an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressError {
    /// No known scheme: an ordinary path, read as before.
    NotAnAddress,
    /// No host nor name after `://`.
    NoHost,
    /// A port that is not a number from 1 to 65535.
    BadPort,
    /// A control character.
    Control,
    /// A password written in the address (`user:password@host`): refused, so it never lands in
    /// a tab's path, the history or the snapshot (decision 160).
    Password,
}

impl AddressError {
    /// The refusal, word for word from the spec where it has one.
    pub fn text(&self) -> &'static str {
        match self {
            Self::NotAnAddress => "Ce n'est pas une adresse.",
            Self::NoHost => "Indiquez un hôte.",
            Self::BadPort => "Le port est un nombre de 1 à 65535.",
            Self::Control => {
                "L'adresse contient un caractère invisible (tabulation ou retour à la ligne) : retirez-le."
            }
            Self::Password => {
                "Retirez le mot de passe de l'adresse : Hold le demande à la connexion s'il le faut."
            }
        }
    }
}

impl Address {
    /// The address of `path` on the connection named `name`: `sftp://vps-prod/var/www`.
    pub fn named(kind: RemoteKind, name: &str, path: &str) -> Self {
        Self {
            kind,
            tls: false,
            authority: Authority {
                user: None,
                host: name.to_string(),
                port: None,
            },
            path: path.to_string(),
        }
    }

    /// Reads `text` as an address.
    ///
    /// # Errors
    ///
    /// [`AddressError::NotAnAddress`] when it has no scheme Hold knows (an ordinary path), or
    /// what makes it a wrong address.
    pub fn parse(text: &str) -> Result<Self, AddressError> {
        let (scheme, rest) = text.split_once("://").ok_or(AddressError::NotAnAddress)?;
        let (kind, tls) = RemoteKind::from_scheme(scheme).ok_or(AddressError::NotAnAddress)?;
        if text.chars().any(char::is_control) {
            return Err(AddressError::Control);
        }
        let (authority, path) = match rest.find('/') {
            Some(at) => rest.split_at(at),
            None => (rest, "/"),
        };
        let (user, place) = match authority.rsplit_once('@') {
            Some((user, _)) if user.contains(':') => return Err(AddressError::Password),
            Some((user, place)) => (Some(user.to_string()), place),
            None => (None, authority),
        };
        let (host, port) = split_port(place)?;
        if host.is_empty() {
            return Err(AddressError::NoHost);
        }
        Ok(Self {
            kind,
            tls,
            authority: Authority {
                user,
                host: host.to_string(),
                port,
            },
            path: path.to_string(),
        })
    }
}

/// `host[:port]`, an IPv6 host in brackets.
pub(super) fn split_port(place: &str) -> Result<(&str, Option<u16>), AddressError> {
    let (host, port) = if let Some(inner) = place.strip_prefix('[') {
        let (host, after) = inner.split_once(']').ok_or(AddressError::NoHost)?;
        match after {
            "" => (host, None),
            _ => (
                host,
                Some(after.strip_prefix(':').ok_or(AddressError::BadPort)?),
            ),
        }
    } else {
        match place.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (place, None),
        }
    };
    let port = match port {
        None => None,
        Some(digits) => {
            let ok = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
            match digits.parse::<u16>() {
                Ok(n) if ok && n > 0 => Some(n),
                _ => return Err(AddressError::BadPort),
            }
        }
    };
    Ok((host, port))
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = match (self.kind, self.tls) {
            (RemoteKind::Ftp, true) => "ftps",
            (kind, _) => kind.scheme().unwrap_or("smb"),
        };
        write!(f, "{scheme}://")?;
        let Authority { user, host, port } = &self.authority;
        if let Some(user) = user {
            write!(f, "{user}@")?;
        }
        match host.contains(':') {
            true => write!(f, "[{host}]")?,
            false => f.write_str(host)?,
        }
        if let Some(port) = port {
            write!(f, ":{port}")?;
        }
        f.write_str(&self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn at(text: &str) -> Address {
        Address::parse(text).unwrap()
    }

    #[test]
    fn a_named_address() {
        let a = at("sftp://vps-prod/var/www/site");
        assert_eq!(
            a,
            Address::named(RemoteKind::Sftp, "vps-prod", "/var/www/site")
        );
        assert_eq!(a.to_string(), "sftp://vps-prod/var/www/site");
    }

    #[test]
    fn a_password_in_the_address_is_refused_never_kept() {
        for typed in [
            "sftp://deploy:hunter2@203.0.113.10/var",
            "ftp://u:@h/",
            "s3://AKIA:x@bucket/",
        ] {
            assert_eq!(
                Address::parse(typed),
                Err(AddressError::Password),
                "{typed}"
            );
        }
        assert_eq!(
            AddressError::Password.text(),
            "Retirez le mot de passe de l'adresse : Hold le demande à la connexion s'il le faut."
        );
        // a port is still read after the host
        assert_eq!(
            Address::parse("sftp://deploy@h:2222/")
                .unwrap()
                .authority
                .port,
            Some(2222)
        );
    }

    #[test]
    fn an_address_with_user_host_and_port() {
        let a = at("sftp://deploy@203.0.113.10:2222/var");
        assert_eq!(a.authority.user.as_deref(), Some("deploy"));
        assert_eq!(a.authority.host, "203.0.113.10");
        assert_eq!(a.authority.port, Some(2222));
        assert_eq!(a.path, "/var");
        // a user with an @ (a mail address): the host is after the last one
        let b = at("ftp://jdupont@exemple.fr@ftp.exemple.fr/www");
        assert_eq!(b.authority.user.as_deref(), Some("jdupont@exemple.fr"));
        assert_eq!(b.authority.host, "ftp.exemple.fr");
        // IPv6
        let c = at("sftp://root@[2001:db8::1]:22/");
        assert_eq!(c.authority.host, "2001:db8::1");
        assert_eq!(c.to_string(), "sftp://root@[2001:db8::1]:22/");
    }

    #[test]
    fn no_path_is_the_root() {
        assert_eq!(at("s3://photos-famille").path, "/");
        assert_eq!(
            at("s3://photos-famille").to_string(),
            "s3://photos-famille/"
        );
    }

    #[test]
    fn ftps_is_ftp_with_tls() {
        let a = at("ftps://ftp.exemple.fr/www");
        assert_eq!((a.kind, a.tls), (RemoteKind::Ftp, true));
        assert_eq!(a.to_string(), "ftps://ftp.exemple.fr/www");
    }

    #[test]
    fn the_path_is_taken_as_is() {
        let a = at("s3://aws-perso/docs/rapport%20final.pdf");
        assert_eq!(a.path, "/docs/rapport%20final.pdf");
        let b = at("s3://aws-perso/photos-famille/2026/Noël 01.jpg");
        assert_eq!(b.path, "/photos-famille/2026/Noël 01.jpg");
        // a colon or an @ in the path is the path's
        let c = at("sftp://vps-prod/a:b/c@d");
        assert_eq!(
            (c.authority.host.as_str(), c.path.as_str()),
            ("vps-prod", "/a:b/c@d")
        );
    }

    #[test]
    fn what_is_not_an_address() {
        assert_eq!(Address::parse(r"C:\Users"), Err(AddressError::NotAnAddress));
        assert_eq!(
            Address::parse(r"\\nas\photos"),
            Err(AddressError::NotAnAddress)
        );
        assert_eq!(
            Address::parse("http://exemple.fr/"),
            Err(AddressError::NotAnAddress)
        );
        assert_eq!(
            Address::parse("SFTP://vps/"),
            Err(AddressError::NotAnAddress)
        );
        assert_eq!(Address::parse("sftp:///var"), Err(AddressError::NoHost));
        assert_eq!(
            Address::parse("sftp://deploy@/var"),
            Err(AddressError::NoHost)
        );
        for port in ["0", "65536", "", "2a", "+22"] {
            let text = format!("sftp://h:{port}/");
            assert_eq!(Address::parse(&text), Err(AddressError::BadPort), "{text}");
        }
        assert_eq!(Address::parse("sftp://h/a\tb"), Err(AddressError::Control));
        assert_eq!(
            AddressError::BadPort.text(),
            "Le port est un nombre de 1 à 65535."
        );
        assert_eq!(AddressError::NoHost.text(), "Indiquez un hôte.");
    }

    fn address() -> impl Strategy<Value = Address> {
        let kind = prop_oneof![
            Just((RemoteKind::Sftp, false)),
            Just((RemoteKind::Ftp, false)),
            Just((RemoteKind::Ftp, true)),
            Just((RemoteKind::S3, false)),
        ];
        let user = proptest::option::of("[^/:\\p{Cc}]{1,12}");
        let host = prop_oneof![
            "[^/@:\\[\\]\\p{Cc}]{1,16}",
            "[0-9a-f]{1,4}(:[0-9a-f]{0,4}){2,5}"
        ];
        let port = proptest::option::of(1u16..);
        let path = "(/[^/\\p{Cc}]{0,10}){1,5}";
        (kind, user, host, port, path).prop_map(|((kind, tls), user, host, port, path)| Address {
            kind,
            tls,
            authority: Authority { user, host, port },
            path,
        })
    }

    proptest! {
        #[test]
        fn an_address_reads_back_as_written(a in address()) {
            prop_assert_eq!(Address::parse(&a.to_string()), Ok(a));
        }

        #[test]
        fn a_path_is_never_decoded(name in "[a-z][a-z0-9-]{0,10}", path in "(/[^/\\p{Cc}]{0,10}){1,5}") {
            let written = Address::named(RemoteKind::Sftp, &name, &path).to_string();
            prop_assert_eq!(&written, &format!("sftp://{name}{path}"));
            prop_assert_eq!(Address::parse(&written).unwrap().path, path);
        }
    }
}
