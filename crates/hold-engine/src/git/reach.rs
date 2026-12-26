//! Where git would go before it runs (decision 209): a folder someone else wrote may send git
//! to a network share, and on Windows a share asked for receives the person's NTLM hash. Git
//! is not run when the repository's `.git` file (`gitdir:`, then `commondir`), its
//! `core.worktree`, `core.excludesFile` or `core.attributesFile`, a file its settings include
//! (`include.path`, `includeIf.*.path`, followed) or its `objects/info/alternates` (followed)
//! lead to a UNC path (`\\serveur\…`, `//serveur/…`, `\\?\UNC\…`) or, on Windows, to a network
//! drive; unless that share is the one the folder itself is on: the person is there already.
//!
//! Read here from the files, never by git: `git config` already goes to `core.worktree`. Only
//! the repository's own files are read; the person's global settings are theirs.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// How deep includes and alternates are followed; deeper: taken as leading out.
const DEPTH: usize = 8;

/// Where a path lies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Place {
    /// On this machine.
    Local,
    /// On a share, `\\serveur\partage` in lower case, or a network drive's `z:`; a device path
    /// other than a drive's is one too, of its own.
    Share(String),
}

/// Where `path` lies, from its text alone (and, on Windows, its drive's kind).
pub(super) fn place(path: &str) -> Place {
    let s = path.replace('/', "\\");
    let after = |prefix: &str| {
        s.get(..prefix.len())
            .filter(|p| p.eq_ignore_ascii_case(prefix))
            .map(|_| &s[prefix.len()..])
    };
    if let Some(rest) = after(r"\\?\UNC\").or_else(|| after(r"\\.\UNC\")) {
        return share(rest);
    }
    if let Some(rest) = after(r"\\?\").or_else(|| after(r"\\.\")) {
        return match drive(rest) {
            Some(letter) => drive_place(letter),
            None => Place::Share(s.to_lowercase()),
        };
    }
    if let Some(rest) = s.strip_prefix(r"\\") {
        return share(rest);
    }
    match drive(&s) {
        Some(letter) => drive_place(letter),
        None => Place::Local,
    }
}

/// `serveur\partage\…` → `\\serveur\partage`.
fn share(rest: &str) -> Place {
    let mut names = rest.split('\\');
    let server = names.next().unwrap_or_default();
    let share = names.next().unwrap_or_default();
    Place::Share(format!(r"\\{server}\{share}").to_lowercase())
}

/// The letter of `X:` or `X:\…`.
fn drive(s: &str) -> Option<char> {
    let mut c = s.chars();
    let letter = c.next().filter(char::is_ascii_alphabetic)?;
    (c.next() == Some(':') && matches!(c.next(), None | Some('\\'))).then_some(letter)
}

#[cfg(windows)]
fn drive_place(letter: char) -> Place {
    if hold_win::drives::kind_of(letter) == hold_win::drives::DriveKind::Network {
        Place::Share(format!("{}:", letter.to_ascii_lowercase()))
    } else {
        Place::Local
    }
}

#[cfg(not(windows))]
fn drive_place(_letter: char) -> Place {
    Place::Local
}

/// True when git, run for `dir` in the repository at `root`, would reach a share `dir` is not
/// on: git is not to run (decision 209).
pub(super) fn leaves(dir: &Path, root: &Path) -> bool {
    let here = place(&dir.to_string_lossy());
    let mut walk = Walk {
        here,
        seen: HashSet::new(),
    };
    walk.repository(root).is_none()
}

/// The checks of one folder; `None` as soon as something leads out.
struct Walk {
    here: Place,
    /// Files already read (includes, alternates), for loops.
    seen: HashSet<PathBuf>,
}

impl Walk {
    /// `target` read from a file in `base`: its path, or `None` when it leads out. A path from
    /// the person's home (`~`) stays theirs.
    fn follow(&self, base: &Path, target: &str) -> Option<PathBuf> {
        let target = target.trim();
        if target.starts_with('~') {
            return Some(PathBuf::from(target));
        }
        let at = if is_rooted(target) {
            PathBuf::from(target)
        } else {
            base.join(target)
        };
        // (a relative path from a base on a share is on that share)
        match place(&at.to_string_lossy()) {
            Place::Local => Some(at),
            there if there == self.here => Some(at),
            Place::Share(_) => None,
        }
    }

    fn repository(&mut self, root: &Path) -> Option<()> {
        let dot = root.join(".git");
        let git_dir = if dot.is_file() {
            let text = std::fs::read_to_string(&dot).ok()?;
            let line = text
                .lines()
                .find_map(|l| l.trim_start().strip_prefix("gitdir:"))?;
            self.follow(root, line)?
        } else {
            dot
        };
        let common = match std::fs::read_to_string(git_dir.join("commondir")) {
            Ok(text) => self.follow(&git_dir, text.lines().next().unwrap_or_default())?,
            Err(_) => git_dir.clone(),
        };
        let mut configs = vec![
            common.join("config"),
            common.join("config.worktree"),
            git_dir.join("config"),
            git_dir.join("config.worktree"),
        ];
        configs.dedup();
        for file in configs {
            self.config(&file, &git_dir, root, 0)?;
        }
        self.alternates(&common.join("objects"), 0)
    }

    /// The settings of `file` that lead somewhere, and the files it includes.
    fn config(&mut self, file: &Path, git_dir: &Path, root: &Path, depth: usize) -> Option<()> {
        if !self.seen.insert(file.to_path_buf()) {
            return Some(());
        }
        let Ok(bytes) = std::fs::read(file) else {
            return Some(());
        };
        if depth > DEPTH {
            return None;
        }
        let text = String::from_utf8_lossy(&bytes);
        let here = file.parent().unwrap_or(Path::new(""));
        for (section, key, value) in entries(&text) {
            match (section.as_str(), key.as_str()) {
                ("core", "worktree") => {
                    self.follow(git_dir, &value)?;
                }
                ("core", "excludesfile" | "attributesfile") => {
                    self.follow(root, &value)?;
                }
                ("include" | "includeif", "path") => {
                    let included = self.follow(here, &value)?;
                    if !value.trim().starts_with('~') {
                        self.config(&included, git_dir, root, depth + 1)?;
                    }
                }
                _ => {}
            }
        }
        Some(())
    }

    /// The object folders `objects` borrows from (`info/alternates`), and theirs.
    fn alternates(&mut self, objects: &Path, depth: usize) -> Option<()> {
        let file = objects.join("info").join("alternates");
        if !self.seen.insert(file.clone()) {
            return Some(());
        }
        let Ok(text) = std::fs::read_to_string(&file) else {
            return Some(());
        };
        if depth > DEPTH {
            return None;
        }
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let line = unquote(line);
            let other = self.follow(objects, &line)?;
            self.alternates(&other, depth + 1)?;
        }
        Some(())
    }
}

/// `/…`, `\…` or `X:…`: not to be joined to a folder.
fn is_rooted(s: &str) -> bool {
    s.starts_with(['/', '\\']) || s.get(1..2) == Some(":")
}

/// A line of `alternates` git wrote between quotes, C-style.
fn unquote(line: &str) -> String {
    let Some(inner) = line.strip_prefix('"').and_then(|l| l.strip_suffix('"')) else {
        return line.to_string();
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The settings of a git config file: (section, key, value), section and key in lower case, the
/// subsection left out; the value as git reads it (quotes, escapes, `\` at the end of a line,
/// comments).
pub(super) fn entries(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut section = String::new();
    let mut chars = text.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let Some(&first) = chars.peek() else {
            break;
        };
        match first {
            '#' | ';' => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '[' => {
                chars.next();
                let mut name = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        ']' | '\n' => break,
                        '"' => {
                            // (the subsection: read past, escapes and all)
                            while let Some(c) = chars.next() {
                                match c {
                                    '\\' => {
                                        chars.next();
                                    }
                                    '"' | '\n' => break,
                                    _ => {}
                                }
                            }
                        }
                        c if c.is_whitespace() => {}
                        c => name.push(c),
                    }
                }
                section = name.to_lowercase();
            }
            _ => {
                let mut key = String::new();
                while let Some(&c) = chars.peek() {
                    if matches!(c, '=' | '\n' | '#' | ';') {
                        break;
                    }
                    key.push(c);
                    chars.next();
                }
                let key = key.trim().to_lowercase();
                let mut value = String::new();
                if chars.peek() == Some(&'=') {
                    chars.next();
                    value = read_value(&mut chars);
                }
                if !key.is_empty() {
                    out.push((section.clone(), key, value));
                }
            }
        }
    }
    out
}

/// The value after `=`, up to the end of its line.
fn read_value(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut value = String::new();
    let mut spaces = String::new();
    let mut quoted = false;
    while chars.peek().is_some_and(|&c| c == ' ' || c == '\t') {
        chars.next();
    }
    while let Some(c) = chars.next() {
        match c {
            '\n' => break,
            '\\' => {
                let escaped = match chars.next() {
                    // (the value goes on on the next line)
                    Some('\n') => continue,
                    Some('\r') if chars.peek() == Some(&'\n') => {
                        chars.next();
                        continue;
                    }
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some('b') => '\u{8}',
                    Some(o) => o,
                    None => break,
                };
                value.push_str(&spaces);
                spaces.clear();
                value.push(escaped);
            }
            '"' => {
                value.push_str(&spaces);
                spaces.clear();
                quoted = !quoted;
            }
            '#' | ';' if !quoted => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
                break;
            }
            ' ' | '\t' if !quoted => spaces.push(c),
            '\r' if !quoted => {}
            c => {
                value.push_str(&spaces);
                spaces.clear();
                value.push(c);
            }
        }
    }
    value
}

#[cfg(test)]
mod tests;
