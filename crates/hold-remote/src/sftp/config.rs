//! What `~/.ssh/config` says of a host, as `ssh` reads it (plan, PR 7: « `~/.ssh/config` lu pour
//! l'hôte »): `HostName`, `Port`, `User` and `IdentityFile` under the `Host` blocks whose
//! patterns take the name typed. The first value given wins, as in `ssh`; every `IdentityFile`
//! counts. `Match` blocks and `Include` are left out.

use std::path::{Path, PathBuf};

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
            _ => {}
        }
    }
    out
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
}
