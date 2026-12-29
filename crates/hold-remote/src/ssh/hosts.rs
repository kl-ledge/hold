// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/sftp.rs at 00303a5, adapted for Hold.

//! The servers' keys in `~/.ssh/known_hosts`, read and written as `ssh` does (spec,
//! « Empreintes SFTP »): known, unknown (the person is asked), changed (refused; replaced only
//! after the second confirmation, decision 5).

use std::path::Path;

use russh::keys::known_hosts::{check_known_hosts_path, known_host_keys_path};
use russh::keys::{Algorithm, HashAlg, PublicKey};

/// What `known_hosts` says of the key a server showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyCheck {
    /// The key trusted.
    Known,
    /// A host never met.
    Unknown,
    /// Another key was trusted for this host: its text.
    Changed {
        /// The key trusted, as [`key_text`] writes it.
        known: String,
    },
    /// `known_hosts` could not be read.
    Unreadable(String),
}

/// `ED25519 SHA256:k3J0…`, as `ssh` writes a key.
pub fn key_text(key: &PublicKey) -> String {
    let label = match key.algorithm() {
        Algorithm::Ed25519 => "ED25519".to_string(),
        Algorithm::Ecdsa { .. } => "ECDSA".to_string(),
        Algorithm::Rsa { .. } => "RSA".to_string(),
        other => other.as_str().to_uppercase(),
    };
    format!("{label} {}", key.fingerprint(HashAlg::Sha256))
}

/// How `ssh` names `host` in `known_hosts`: `[host]:port` off port 22.
pub fn host_port(host: &str, port: u16) -> String {
    if port == 22 {
        host.to_string()
    } else {
        format!("[{host}]:{port}")
    }
}

/// What `known_hosts` at `path` says of `key` for `host`:`port`.
pub fn check(host: &str, port: u16, key: &PublicKey, path: &Path) -> KeyCheck {
    match check_known_hosts_path(host, port, key, path) {
        Ok(true) => KeyCheck::Known,
        // a key of another kind than the one trusted: russh calls that no match, but the host
        // is known, and someone in the way would show just that; refused like a changed key
        Ok(false) => match known_host_keys_path(host, port, path) {
            Ok(keys) if !keys.is_empty() => KeyCheck::Changed {
                known: trusted_text(&keys, key),
            },
            Ok(_) => KeyCheck::Unknown,
            Err(e) => KeyCheck::Unreadable(e.to_string()),
        },
        Err(russh::keys::Error::KeyChanged { .. }) => {
            match known_host_keys_path(host, port, path) {
                Ok(keys) => KeyCheck::Changed {
                    known: trusted_text(&keys, key),
                },
                Err(e) => KeyCheck::Unreadable(e.to_string()),
            }
        }
        Err(e) => KeyCheck::Unreadable(e.to_string()),
    }
}

#[cfg(feature = "sftp")]
/// The key `known_hosts` at `path` trusts for `host`:`port`, as [`key_text`] writes it: the
/// ED25519 one of several, as Hold asks for it first; `None` when it has none, or when there is
/// no such file.
///
/// # Errors
///
/// Why the file could not be read.
pub fn known(host: &str, port: u16, path: &Path) -> std::io::Result<Option<String>> {
    // (russh takes a file it cannot open for an empty one)
    match std::fs::File::open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        opened => opened?,
    };
    let keys = known_host_keys_path(host, port, path).map_err(std::io::Error::other)?;
    Ok(text_of(&keys, &Algorithm::Ed25519))
}

/// The key trusted that `received` stands against: one of its kind, else the first.
fn trusted_text(keys: &[(usize, PublicKey)], received: &PublicKey) -> String {
    text_of(keys, &received.algorithm()).unwrap_or_default()
}

/// The first of `keys` of the kind `first`, else the first of all.
fn text_of(keys: &[(usize, PublicKey)], first: &Algorithm) -> Option<String> {
    keys.iter()
        .find(|(_, k)| k.algorithm() == *first)
        .or_else(|| keys.first())
        .map(|(_, k)| key_text(k))
}

/// The order in which to ask `host`:`port` for its key, from `default`: the kinds
/// `known_hosts` at `path` already trusts for it first, as `ssh` does. Else a server with a
/// key of each kind would show another than the one trusted, which reads as a changed key.
pub fn preferred(host: &str, port: u16, path: &Path, default: &[Algorithm]) -> Vec<Algorithm> {
    let known: Vec<Algorithm> = known_host_keys_path(host, port, path)
        .map(|keys| keys.into_iter().map(|(_, k)| k.algorithm()).collect())
        .unwrap_or_default();
    order(&known, default)
}

/// `default`, those of the same kind as one of `known` first. (An RSA key is trusted whatever
/// hash it signs with.)
fn order(known: &[Algorithm], default: &[Algorithm]) -> Vec<Algorithm> {
    let same = |a: &Algorithm, b: &Algorithm| match (a, b) {
        (Algorithm::Rsa { .. }, Algorithm::Rsa { .. }) => true,
        _ => a == b,
    };
    let (first, rest): (Vec<Algorithm>, Vec<Algorithm>) = default
        .iter()
        .cloned()
        .partition(|a| known.iter().any(|k| same(k, a)));
    first.into_iter().chain(rest).collect()
}

/// Adds `key` for `host`:`port` to `known_hosts` at `path`, after every other line.
///
/// # Errors
///
/// Why it could not be written.
pub fn learn(host: &str, port: u16, key: &PublicKey, path: &Path) -> std::io::Result<()> {
    russh::keys::known_hosts::learn_known_hosts_path(host, port, key, path)
        .map_err(std::io::Error::other)
}

/// Replaces the keys of `host`:`port` in `known_hosts` at `path` by `key` (« Remplacer
/// l'empreinte… », after the second confirmation): the file is written beside it, then put in
/// its place, so it is never half written.
///
/// # Errors
///
/// Why it could not be read or written.
pub fn replace(host: &str, port: u16, key: &PublicKey, path: &Path) -> std::io::Result<()> {
    let lines: Vec<usize> = known_host_keys_path(host, port, path)
        .map_err(std::io::Error::other)?
        .into_iter()
        .map(|(line, _)| line)
        .collect();
    let text = std::fs::read_to_string(path)?;
    let openssh = key.to_openssh().map_err(std::io::Error::other)?;
    let line = format!("{} {openssh}", host_port(host, port));
    let new = without_lines(&text, &lines, &line);
    let temp = path.with_extension("hold-new");
    std::fs::write(&temp, new)?;
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

/// `text` without its lines `drop`, numbered as russh numbers them (from 1, comment lines not
/// counted), and `add` at the end.
pub fn without_lines(text: &str, drop: &[usize], add: &str) -> String {
    let mut out = String::with_capacity(text.len() + add.len() + 1);
    let mut number = 1;
    for line in text.split_inclusive('\n') {
        if line.starts_with('#') {
            out.push_str(line);
            continue;
        }
        if !drop.contains(&number) {
            out.push_str(line);
        }
        number += 1;
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(add);
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ED25519: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
    const OTHER: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA6rWI3G1sz07DnfFlrouTcysQlj2P+jpNSOEWD9OJ3X";

    fn key(text: &str) -> PublicKey {
        PublicKey::from_openssh(text).expect("key")
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("hold-remote-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("dir");
        d
    }

    #[test]
    fn a_key_is_written_as_ssh_writes_it() {
        let text = key_text(&key(ED25519));
        assert!(text.starts_with("ED25519 SHA256:"), "{text}");
        assert_eq!(text, key_text(&key(ED25519)));
        assert_ne!(text, key_text(&key(OTHER)));
    }

    #[test]
    fn a_port_other_than_22_is_in_brackets() {
        assert_eq!(host_port("h", 22), "h");
        assert_eq!(host_port("h", 2222), "[h]:2222");
    }

    #[test]
    fn known_unknown_and_changed_keys() {
        let d = dir("check");
        let path = d.join("known_hosts");
        std::fs::write(&path, format!("# comment\nvps {ED25519}\n")).expect("write");
        assert_eq!(check("vps", 22, &key(ED25519), &path), KeyCheck::Known);
        assert_eq!(check("other", 22, &key(ED25519), &path), KeyCheck::Unknown);
        assert_eq!(
            check("vps", 22, &key(OTHER), &path),
            KeyCheck::Changed {
                known: key_text(&key(ED25519))
            }
        );
        // a file not there: every host is unknown
        assert_eq!(
            check("vps", 22, &key(ED25519), &d.join("none")),
            KeyCheck::Unknown
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn learning_adds_the_key() {
        let d = dir("learn");
        let path = d.join("known_hosts");
        learn("vps", 2222, &key(ED25519), &path).expect("learn");
        assert_eq!(check("vps", 2222, &key(ED25519), &path), KeyCheck::Known);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn replacing_drops_the_old_lines_and_keeps_the_rest() {
        let d = dir("replace");
        let path = d.join("known_hosts");
        let before = format!("# first\nnas {OTHER}\n# second\nvps {ED25519}\nweb {OTHER}\n");
        std::fs::write(&path, &before).expect("write");
        replace("vps", 22, &key(OTHER), &path).expect("replace");
        let after = std::fs::read_to_string(&path).expect("read");
        assert!(after.starts_with(&format!("# first\nnas {OTHER}\n# second\nweb {OTHER}\n")));
        assert!(!after.contains(ED25519));
        assert_eq!(check("vps", 22, &key(OTHER), &path), KeyCheck::Known);
        assert_eq!(check("nas", 22, &key(OTHER), &path), KeyCheck::Known);
        assert!(!d.join("known_hosts.hold-new").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn comment_lines_are_not_counted() {
        let text = "# a\nx 1\n# b\ny 2\nz 3";
        assert_eq!(
            without_lines(text, &[2], "w 4"),
            "# a\nx 1\n# b\nz 3\nw 4\n"
        );
        assert_eq!(without_lines("", &[], "w 4"), "w 4\n");
    }

    #[test]
    fn the_kinds_trusted_for_a_host_are_asked_first() {
        use russh::keys::EcdsaCurve;
        let p256 = Algorithm::Ecdsa {
            curve: EcdsaCurve::NistP256,
        };
        let rsa = |hash| Algorithm::Rsa { hash };
        let default = vec![
            Algorithm::Ed25519,
            p256.clone(),
            rsa(Some(HashAlg::Sha512)),
            rsa(None),
        ];
        // nothing known: as it was
        assert_eq!(order(&[], &default), default);
        // an ECDSA key trusted, as an old client left it: ECDSA first, the server's Ed25519
        // not asked before it (review-qa's C6)
        assert_eq!(
            order(std::slice::from_ref(&p256), &default),
            vec![
                p256.clone(),
                Algorithm::Ed25519,
                rsa(Some(HashAlg::Sha512)),
                rsa(None)
            ]
        );
        // an RSA key, whatever its hash
        assert_eq!(
            order(&[rsa(None)], &default)[..2],
            [rsa(Some(HashAlg::Sha512)), rsa(None)]
        );
        // from the file itself
        let dir = dir("preferred");
        let file = dir.join("known_hosts");
        std::fs::write(
            &file,
            "vps ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBEmKSENjQEezOmxkZMy7opKgwFB9nkt5YRrYMjNuG5N87uRgg6CLrbo5wAdT/y6v0mKV0U2w0WZ2YB/++Tpockg=\n",
        )
        .unwrap();
        assert_eq!(preferred("vps", 22, &file, &default)[0], p256);
        assert_eq!(preferred("other", 22, &file, &default), default);
    }

    #[test]
    fn a_file_that_does_not_read_is_no_host_never_met() {
        let dir = dir("unreadable");
        let file = dir.join("known_hosts");
        assert_eq!(known("vps", 22, &file).unwrap(), None, "no file yet");
        std::fs::write(&file, "autre ssh-ed25519 pas-une-cle\n").unwrap();
        assert_eq!(known("vps", 22, &file).unwrap(), None);
        assert!(
            known("autre", 22, &file).is_err(),
            "a key that does not read"
        );
        std::fs::write(&file, b"vps \xff\xfe\n").unwrap();
        assert!(known("vps", 22, &file).is_err(), "not text");
        // there, and not to be opened as a file
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(known("vps", 22, &file).is_err());
    }
}
