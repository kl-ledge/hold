//! What `~/.ssh/config` says of a host, as `ssh` reads it (plan, PR 7: « `~/.ssh/config` lu pour
//! l'hôte »): `HostName`, `Port`, `User`, `IdentityFile`, `ProxyJump` and `ProxyCommand` under the
//! `Host` blocks whose patterns take the name typed. The first value given wins, as in `ssh`, and
//! the first of `ProxyJump` and `ProxyCommand`; every `IdentityFile` counts. `Match` blocks and
//! `Include` are left out.

use std::path::{Path, PathBuf};

use super::Bastion;
use super::proxy_command::{self, Place, ProxyCommand, Unread};

/// The settings of `~/.ssh/config` for one host.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct HostConfig {
    /// `HostName`, `%h` replaced by the name typed.
    pub host_name: Option<String>,
    /// `Port`.
    pub port: Option<u16>,
    /// `User`.
    pub user: Option<String>,
    /// The `IdentityFile`s, `~` not yet expanded.
    pub identity_files: Vec<String>,
    /// `ProxyJump`; `None` without the line, or after a `ProxyCommand`.
    pub proxy_jump: Option<Jump>,
    /// `ProxyCommand` as written, `none` included; `None` without the line, or after a
    /// `ProxyJump`. It may hold the password of a proxy: [`Self::proxy`] reads it.
    proxy_command: Option<Written>,
}

/// A `ProxyCommand` line, never written by `Debug`: it may hold the password of a proxy.
#[derive(Clone, PartialEq, Eq)]
struct Written(String);

impl std::fmt::Debug for Written {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ProxyCommand(…)")
    }
}

impl HostConfig {
    /// Where `host` and `port`, as typed, lead: `HostName`, and `Port` when 22 was typed.
    pub fn place(&self, host: &str, port: u16) -> (String, u16) {
        let port = match port {
            22 => self.port.unwrap_or(22),
            _ => port,
        };
        let host = self.host_name.as_deref().unwrap_or(host);
        (host.to_string(), port)
    }

    /// The program that reaches `typed`:`port`, as typed, for `user`; `None`: a direct
    /// connection.
    ///
    /// # Errors
    ///
    /// [`Unread`]: never to be answered by a direct connection.
    pub fn proxy(
        &self,
        typed: &str,
        port: u16,
        user: &str,
    ) -> Result<Option<ProxyCommand>, Unread> {
        let Some(Written(line)) = &self.proxy_command else {
            return Ok(None);
        };
        if line.eq_ignore_ascii_case("none") {
            return Ok(None);
        }
        let (host, port) = self.place(typed, port);
        let place = Place {
            typed,
            host: &host,
            port,
            user,
        };
        proxy_command::read(line, &place).map(Some)
    }
}

/// What a `ProxyJump` line says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Jump {
    /// `none`: no jump.
    Direct,
    /// Through one host: `hôte`, `utilisateur@hôte:port`, `ssh://…`, or a name of the file.
    One {
        /// The user written.
        user: Option<String>,
        /// The host or name written; an IPv6 address without its brackets.
        host: String,
        /// The port written.
        port: Option<u16>,
    },
    /// Through several, separated by commas.
    Many,
    /// A value that does not read, or that `ssh` or a shell would take otherwise (the rules
    /// of a bastion's address): to be refused, never dropped.
    Unreadable,
}

/// The `~/.ssh/config` of `home`, empty when missing or unreadable. A byte that is not UTF-8
/// (a Windows-1252 accent in a comment) is replaced, never a reason to drop the file: its
/// `ProxyJump` would be lost, and the connection made directly. Nor is the byte order mark some
/// Windows editors put first, which would hide the first line.
pub fn read(home: &Path) -> String {
    std::fs::read(home.join(".ssh").join("config"))
        .map(|bytes| {
            let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
            String::from_utf8_lossy(bytes).into_owned()
        })
        .unwrap_or_default()
}

/// What `text` (a `~/.ssh/config`) says of `host`.
pub fn host_config(text: &str, host: &str) -> HostConfig {
    let mut out = HostConfig::default();
    // the lines before the first `Host` apply to every host
    let mut applies = true;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = split_line(line);
        let written = value;
        let value = unquote(value);
        match key.to_ascii_lowercase().as_str() {
            "host" => applies = host_matches(value, host),
            "match" => applies = false,
            _ if !applies => {}
            "hostname" => {
                if out.host_name.is_none() {
                    out.host_name = Some(value.replace("%h", host));
                }
            }
            "port" => {
                if out.port.is_none() {
                    out.port = value.parse().ok();
                }
            }
            "user" => {
                if out.user.is_none() {
                    out.user = Some(value.to_string());
                }
            }
            "identityfile" => out.identity_files.push(value.to_string()),
            // (the first of the two alone, as `ssh`: `ProxyCommand none` hides a jump, but
            // `ProxyJump none` hides no program)
            "proxyjump" if out.proxy_jump.is_none() && out.proxy_command.is_none() => {
                out.proxy_jump = Some(jump(value));
            }
            "proxycommand"
                if out.proxy_command.is_none()
                    && matches!(out.proxy_jump, None | Some(Jump::Direct)) =>
            {
                out.proxy_command = Some(Written(written.to_string()));
            }
            _ => {}
        }
    }
    out
}

/// The value of a `ProxyJump` line; as `ssh` reads it, a `#` that starts a word ends it.
fn jump(value: &str) -> Jump {
    let comment = value
        .match_indices('#')
        .find(|&(at, _)| at == 0 || value[..at].ends_with(char::is_whitespace));
    let value = comment.map_or(value, |(at, _)| &value[..at]);
    let value = unquote(value.trim_end());
    if value.eq_ignore_ascii_case("none") {
        return Jump::Direct;
    }
    if value.contains(',') {
        return Jump::Many;
    }
    let place = match value.strip_prefix("ssh://") {
        Some(url) => url.strip_suffix('/').unwrap_or(url),
        None => value,
    };
    let Ok((user, host, port)) = Bastion::parse_place(place) else {
        return Jump::Unreadable;
    };
    Jump::One {
        user: (!user.is_empty()).then_some(user),
        host,
        port,
    }
}

/// `~/x` and `~\x` under `home`; any other path as it is.
pub fn expand(path: &str, home: &Path) -> PathBuf {
    match path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        Some(rest) => home.join(rest),
        None if path == "~" => home.to_path_buf(),
        None => PathBuf::from(path),
    }
}

/// `Key value`, `Key=value` or `Key = value`.
fn split_line(line: &str) -> (&str, &str) {
    let end = line
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(line.len());
    let (key, rest) = line.split_at(end);
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest).trim();
    (key, rest)
}

fn unquote(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value)
}

/// Whether the patterns of a `Host` line take `host`: one that matches and none negated
/// (`!pattern`) that does.
fn host_matches(patterns: &str, host: &str) -> bool {
    let mut taken = false;
    for pattern in patterns.split_whitespace() {
        match pattern.strip_prefix('!') {
            Some(negated) if glob(negated, host) => return false,
            Some(_) => {}
            None => taken |= glob(pattern, host),
        }
    }
    taken
}

/// `*` and `?` as `ssh` takes them, without case.
fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        match p.get(pi) {
            Some('*') => {
                star = Some((pi, ti));
                pi += 1;
            }
            Some(&c) if c == '?' || c == t[ti] => {
                pi += 1;
                ti += 1;
            }
            _ => match star {
                Some((sp, st)) => {
                    pi = sp + 1;
                    ti = st + 1;
                    star = Some((sp, st + 1));
                }
                None => return false,
            },
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "\
# my servers
User everyone

Host vps-prod prod-*
    HostName %h.exemple.fr
    Port 2222
    IdentityFile ~/.ssh/id_prod

Host !prod-old *
    IdentityFile=~/.ssh/id_ed25519
    User = deploy

Match host other
    User nobody
";

    #[test]
    fn a_host_takes_its_block_and_the_lines_for_all() {
        let c = host_config(CONFIG, "vps-prod");
        assert_eq!(c.host_name.as_deref(), Some("vps-prod.exemple.fr"));
        assert_eq!(c.port, Some(2222));
        // the first value given wins, as in ssh
        assert_eq!(c.user.as_deref(), Some("everyone"));
        assert_eq!(c.identity_files, ["~/.ssh/id_prod", "~/.ssh/id_ed25519"]);
    }

    #[test]
    fn a_negated_pattern_leaves_its_host_out() {
        let c = host_config(CONFIG, "prod-old");
        assert_eq!(c.identity_files, ["~/.ssh/id_prod"]);
        assert_eq!(c.host_name.as_deref(), Some("prod-old.exemple.fr"));
    }

    #[test]
    fn another_host_takes_only_what_matches_it() {
        let c = host_config(CONFIG, "nas.local");
        assert_eq!(c.host_name, None);
        assert_eq!(c.port, None);
        assert_eq!(c.identity_files, ["~/.ssh/id_ed25519"]);
    }

    #[test]
    fn a_match_block_is_left_out() {
        let c = host_config("Match all\n  Port 9\n", "x");
        assert_eq!(c, HostConfig::default());
    }

    #[test]
    fn the_program_that_reaches_a_host() {
        let text = "Host b-*\n HostName %h.exemple.fr\n Port 2200\n \
            ProxyCommand \"C:\\Program Files\\connect.exe\" -H p:3128 %h %p %r %n\n";
        let found = host_config(text, "b-prod").proxy("b-prod", 22, "alice");
        let command = found.unwrap().unwrap();
        assert_eq!(command.program, r"C:\Program Files\connect.exe");
        assert_eq!(
            command.args,
            [
                "-H",
                "p:3128",
                "b-prod.exemple.fr",
                "2200",
                "alice",
                "b-prod"
            ]
        );
        let of = |text: &str, host: &str| host_config(text, host).proxy(host, 22, "alice");
        assert_eq!(of(text, "autre"), Ok(None));
        assert_eq!(of("ProxyCommand none\nProxyCommand nc\n", "x"), Ok(None));
        assert_eq!(of("ProxyCommand\n", "x"), Err(Unread));
        assert_eq!(of("ProxyCommand nc %h | tee\n", "x"), Err(Unread));
    }

    #[test]
    fn the_first_of_proxy_jump_and_proxy_command_wins() {
        let (jump, command) = ("ProxyJump j\n", "ProxyCommand nc %h\n");
        let of = |text: &str| {
            let c = host_config(text, "x");
            (
                c.proxy_jump.is_some(),
                c.proxy("x", 22, "").unwrap().is_some(),
            )
        };
        assert_eq!(of(&format!("{jump}{command}")), (true, false));
        assert_eq!(of(&format!("{command}{jump}")), (false, true));
        assert_eq!(of(&format!("ProxyCommand none\n{jump}")), (false, false));
        // (`ProxyJump none` gives no jump: `ssh` still takes the program after it)
        assert_eq!(of(&format!("ProxyJump none\n{command}")), (true, true));
        let c = host_config("ProxyCommand nc --auth secret\n", "x");
        assert!(!format!("{c:?}").contains("secret"));
    }

    #[test]
    fn patterns_work_as_in_ssh() {
        assert!(glob("*", "anything"));
        assert!(glob("prod-?", "PROD-1"));
        assert!(!glob("prod-?", "prod-12"));
        assert!(glob("*.exemple.fr", "a.b.exemple.fr"));
        assert!(!glob("*.exemple.fr", "exemple.fr"));
    }

    #[test]
    fn a_tilde_is_the_home() {
        let home = Path::new("/home/moi");
        assert_eq!(
            expand("~/.ssh/id_rsa", home),
            Path::new("/home/moi/.ssh/id_rsa")
        );
        assert_eq!(expand("/etc/key", home), Path::new("/etc/key"));
    }

    #[test]
    fn a_byte_that_is_not_utf_8_does_not_empty_the_file() {
        let home = std::env::temp_dir().join(format!("hold-ssh-config-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".ssh")).unwrap();
        // « é » as Windows-1252 writes it
        std::fs::write(
            home.join(".ssh").join("config"),
            b"# acc\xe8s priv\xe9\nProxyJump rebond.exemple.fr\n",
        )
        .unwrap();
        let text = read(&home);
        std::fs::remove_dir_all(&home).unwrap();
        assert!(matches!(
            host_config(&text, "srv").proxy_jump,
            Some(Jump::One { .. })
        ));
        assert_eq!(read(&home), "", "missing: empty");
    }

    #[test]
    fn a_byte_order_mark_does_not_hide_the_first_line() {
        let home = std::env::temp_dir().join(format!("hold-ssh-config-bom-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".ssh")).unwrap();
        std::fs::write(
            home.join(".ssh").join("config"),
            "\u{feff}ProxyJump rebond.exemple.fr\n",
        )
        .unwrap();
        let text = read(&home);
        std::fs::remove_dir_all(&home).unwrap();
        assert!(matches!(
            host_config(&text, "srv").proxy_jump,
            Some(Jump::One { .. })
        ));
    }

    #[test]
    fn proxy_jump_forms() {
        let of = |value: &str| host_config(&format!("ProxyJump {value}\n"), "srv").proxy_jump;
        let one = |user: Option<&str>, host: &str, port| {
            Some(Jump::One {
                user: user.map(str::to_string),
                host: host.into(),
                port,
            })
        };
        assert_eq!(
            of("rebond.exemple.fr"),
            one(None, "rebond.exemple.fr", None)
        );
        assert_eq!(
            of("alice@rebond.exemple.fr:2222"),
            one(Some("alice"), "rebond.exemple.fr", Some(2222))
        );
        assert_eq!(
            of("ssh://alice@[2001:db8::1]:2222"),
            one(Some("alice"), "2001:db8::1", Some(2222))
        );
        assert_eq!(
            of("ssh://rebond.exemple.fr/"),
            one(None, "rebond.exemple.fr", None)
        );
        assert_eq!(of("2001:db8::1"), one(None, "2001:db8::1", None));
        assert_eq!(of("none"), Some(Jump::Direct));
        // a comment at the end of the line is not part of the value, as ssh reads it
        assert_eq!(
            of("rebond.exemple.fr # prod, test"),
            one(None, "rebond.exemple.fr", None)
        );
        assert_eq!(of("none\t# direct"), Some(Jump::Direct));
        assert_eq!(of("a.exemple.fr,b.exemple.fr"), Some(Jump::Many));
        // neither read nor safe: said, never dropped
        for bad in [
            "",
            "-oProxyCommand=x",
            "-l@rebond.exemple.fr",
            "a b",
            "%h.exemple.fr",
            "alice:secret@rebond.exemple.fr",
            "rebond.exemple.fr:99999",
        ] {
            assert_eq!(of(bad), Some(Jump::Unreadable), "{bad}");
        }
        // the first line that applies wins, as in ssh
        let text = "Host other\n ProxyJump no.exemple.fr\nHost srv\n ProxyJump=none\nHost *\n ProxyJump late.exemple.fr\n";
        assert_eq!(host_config(text, "srv").proxy_jump, Some(Jump::Direct));
        assert_eq!(host_config("Port 22\n", "srv").proxy_jump, None);
    }
}
