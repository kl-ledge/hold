//! Where git would go before it runs (decision 209): a folder someone else wrote may send git
//! to a network share, and on Windows a share asked for receives the person's NTLM hash. Git
//! is not run when the repository's `.git` file (`gitdir:`, then `commondir`), its
//! `core.worktree`, `core.excludesFile` or `core.attributesFile`, a file its settings include
//! (`include.path`, `includeIf.*.path`, followed) or its `objects/info/alternates` (followed)
//! lead to a UNC path (`\\serveur\…`, `//serveur/…`, `\\?\UNC\…`) or, on Windows, to a network
//! drive; unless that share is the one the folder itself is on: the person is there already.
//! The submodules of the index (read here too, as a file someone else wrote) are checked the
//! same way, and so is every link on the way to a file read.
//!
//! Read here from the files, never by git: `git config` already goes to `core.worktree`. Only
//! the repository's own files are read; the person's global settings are theirs.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// How deep includes and alternates are followed; deeper: taken as leading out.
const DEPTH: usize = 8;

/// How deep the folders inside a repository's `.git` are looked at for links.
const TREE_DEPTH: usize = 64;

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
///
/// Twice: with `hash` `None`, all but the index (the `.git`, its config and the files it
/// includes, the objects: what `git rev-parse --show-object-format` reads is then known to
/// stay here); then with the size of names of objects git told, the index and its submodules
/// too, read at that size only.
pub(super) fn leaves(dir: &Path, root: &Path, hash: Option<usize>) -> bool {
    let here = place(&dir.to_string_lossy());
    let mut walk = Walk {
        here,
        hash,
        seen: HashSet::new(),
    };
    walk.repository(root, true).is_none()
}

/// The checks of one folder; `None` as soon as something leads out.
struct Walk {
    here: Place,
    /// The size of names of objects git reads the index with; `None`: the index is not read.
    hash: Option<usize>,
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
        self.allowed(&at)?;
        self.links(&at, 0)?;
        Some(at)
    }

    /// `path` lies here or on the folder's own share.
    fn allowed(&self, path: &Path) -> Option<()> {
        match place(&path.to_string_lossy()) {
            Place::Local => Some(()),
            there if there == self.here => Some(()),
            Place::Share(_) => None,
        }
    }

    /// No link on the way to `path` (a symbolic link, or on Windows a junction) leads out:
    /// each folder of it and itself are looked at without following them, and a link's target
    /// is checked the same way, so deep. Never `canonicalize`: on Windows it opens the share.
    fn links(&self, path: &Path, depth: usize) -> Option<()> {
        for at in path.ancestors() {
            let Ok(meta) = std::fs::symlink_metadata(at) else {
                continue;
            };
            if !meta.file_type().is_symlink() {
                continue;
            }
            if depth >= DEPTH {
                return None;
            }
            let target = std::fs::read_link(at).ok()?;
            let target = match at.parent() {
                Some(parent) if !is_rooted(&target.to_string_lossy()) => parent.join(target),
                _ => target,
            };
            self.allowed(&target)?;
            self.links(&target, depth + 1)?;
        }
        Some(())
    }

    /// The bytes of a file of the repository, `Ok(None)` when it is not there; `Err` when a
    /// link leads it out or it is there and cannot be read.
    fn read(&self, file: &Path) -> Result<Option<Vec<u8>>, ()> {
        self.links(file, 0).ok_or(())?;
        match std::fs::read(file) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(()),
        }
    }

    fn repository(&mut self, root: &Path, submodules: bool) -> Option<()> {
        let dot = root.join(".git");
        self.links(&dot, 0)?;
        let git_dir = if dot.is_file() {
            let text = String::from_utf8(self.read(&dot).ok()??).ok()?;
            let line = text
                .lines()
                .find_map(|l| l.trim_start().strip_prefix("gitdir:"))?;
            self.follow(root, line)?
        } else {
            dot
        };
        let common = match self.read(&git_dir.join("commondir")).ok()? {
            Some(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                self.follow(&git_dir, text.lines().next().unwrap_or_default())?
            }
            None => git_dir.clone(),
        };
        // (git reads HEAD, refs, packed-refs, logs, info/exclude… through any link; it makes
        // none there itself)
        Self::no_link_inside(&common, 0)?;
        if !git_dir.starts_with(&common) {
            Self::no_link_inside(&git_dir, 0)?;
        }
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
        self.alternates(&common.join("objects"), 0)?;
        if let (true, Some(hash)) = (submodules, self.hash) {
            // (git reads a submodule's HEAD to refresh the index, whatever --ignore-submodules
            // says, and the index is the repository's: each submodule is checked the same way;
            // theirs are not read)
            for path in self.index_gitlinks(&git_dir, &common, hash)? {
                let sub = root.join(&path);
                self.allowed(&sub)?;
                self.links(&sub, 0)?;
                if sub.join(".git").symlink_metadata().is_ok() {
                    self.repository(&sub, false)?;
                }
            }
        }
        Some(())
    }

    /// No link (a symbolic link, or on Windows a junction) anywhere inside the folder `dir` of
    /// the repository, whatever it leads to: entries are looked at without following them (a
    /// folder's entry type comes with its listing). `None` on the first one, or when a folder
    /// is there and cannot be listed.
    fn no_link_inside(dir: &Path, depth: usize) -> Option<()> {
        let read = match std::fs::read_dir(dir) {
            Ok(read) => read,
            Err(e) if depth == 0 && e.kind() == std::io::ErrorKind::NotFound => return Some(()),
            Err(_) => return None,
        };
        for entry in read {
            let entry = entry.ok()?;
            let kind = entry.file_type().ok()?;
            if kind.is_symlink() {
                return None;
            }
            if kind.is_dir() {
                // (a branch's name can hold many /, a submodule's repository sits in modules/;
                // past this, something odd: no git)
                if depth >= TREE_DEPTH {
                    return None;
                }
                Self::no_link_inside(&entry.path(), depth + 1)?;
            }
        }
        Some(())
    }

    /// The settings of `file` that lead somewhere, and the files it includes.
    fn config(&mut self, file: &Path, git_dir: &Path, root: &Path, depth: usize) -> Option<()> {
        if !self.seen.insert(file.to_path_buf()) {
            return Some(());
        }
        let Some(bytes) = self.read(file).ok()? else {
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
                (s, "path") if s == "include" || s.starts_with("includeif.") => {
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
        let Some(bytes) = self.read(&file).ok()? else {
            return Some(());
        };
        if depth > DEPTH {
            return None;
        }
        for line in String::from_utf8_lossy(&bytes).lines() {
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

    /// The submodules' paths in the index of `git_dir` and in the shared indexes a split
    /// index keeps beside it (`sharedindex.*`, all read: a superset). `None` when an index
    /// cannot be read as one (or is there and cannot be read at all): git is not to run on it.
    /// Each is read by [`submodules`].
    fn index_gitlinks(&self, git_dir: &Path, common: &Path, hash: usize) -> Option<Vec<String>> {
        let mut files = vec![git_dir.join("index")];
        for dir in [git_dir, common] {
            if let Ok(read) = std::fs::read_dir(dir) {
                files.extend(read.flatten().map(|e| e.path()).filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("sharedindex."))
                }));
            }
        }
        let mut out = Vec::new();
        for file in files {
            if let Some(bytes) = self.read(&file).ok()? {
                out.extend(submodules(&bytes, hash)?);
            }
        }
        Some(out)
    }
}

/// The submodules of an index file, to be looked at: what [`gitlinks`] finds with names of
/// objects of `hash` bytes, the size git told (its repository's format: git does not read it
/// from the index). `None` when the checksum is not one of that size (see [`checksum_ok`]),
/// when the read fails, or when one of the paths is not one git writes: the index is not read,
/// and nothing is looked at where such a path leads.
pub(super) fn submodules(index: &[u8], hash: usize) -> Option<Vec<String>> {
    if !checksum_ok(index, hash) {
        return None;
    }
    gitlinks(index, hash)?
        .into_iter()
        .map(|name| {
            path_ok(&name)
                .then_some(name)
                .and_then(|n| String::from_utf8(n).ok())
        })
        .collect()
}

/// The last `hash` bytes of an index file are the SHA-1 (20) or SHA-256 (32) of all before
/// them, as git writes them, or zeros (`index.skipHash`). git does not check it when it reads
/// the index; an index ending otherwise was not written by git, and is not read here.
fn checksum_ok(index: &[u8], hash: usize) -> bool {
    use sha1::Digest;
    let Some((body, sum)) = index.len().checked_sub(hash).map(|at| index.split_at(at)) else {
        return false;
    };
    sum.iter().all(|&b| b == 0)
        || match hash {
            20 => sha1::Sha1::digest(body).as_slice() == sum,
            32 => sha2::Sha256::digest(body).as_slice() == sum,
            _ => false,
        }
}

/// The paths of the submodule entries (mode 160000) of an index file, versions 2 to 4, read
/// with names of objects of `hash` bytes. The file comes from a folder someone else wrote:
/// every length and count is checked against the bytes there are, and `None` for anything git
/// itself would refuse: another version, a cut entry or name, an extension git must know and
/// is not one of its own.
pub(super) fn gitlinks(index: &[u8], hash: usize) -> Option<Vec<Vec<u8>>> {
    let u32_at = |at: usize| {
        index
            .get(at..at + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    if index.get(..4)? != b"DIRC" {
        return None;
    }
    let version = u32_at(4)?;
    if !(2..=4).contains(&version) {
        return None;
    }
    let count = u32_at(8)?;
    let mut at = 12;
    let mut name: Vec<u8> = Vec::new();
    let mut out = Vec::new();
    for _ in 0..count {
        let mode = u32_at(at + 24)?;
        let flags_at = at + 40 + hash;
        let flags = u16::from_be_bytes(index.get(flags_at..flags_at + 2)?.try_into().ok()?);
        let mut p = flags_at + 2;
        if version >= 3 && flags & 0x4000 != 0 {
            p += 2;
        }
        // the name, cut where git cuts it: so many bytes as the flags tell (the whole name, in
        // version 4 too), up to the NUL only when they tell 0xFFF, too long to be told; a NUL
        // within is git's to keep (a submodule's path holding one is refused afterwards)
        let told = usize::from(flags & 0xFFF);
        if version == 4 {
            // (so many bytes cut from the previous name, then the rest)
            let mut c = *index.get(p)?;
            p += 1;
            let mut cut = usize::from(c & 127);
            while c & 128 != 0 {
                c = *index.get(p)?;
                p += 1;
                cut = cut
                    .checked_add(1)?
                    .checked_mul(128)?
                    .checked_add(usize::from(c & 127))?;
            }
            name.truncate(name.len().checked_sub(cut)?);
            let rest = if told == 0xFFF {
                None
            } else {
                Some(told.checked_sub(name.len())?)
            };
            let end = name_end(index, p, rest)?;
            name.extend_from_slice(&index[p..end]);
            at = end + 1;
        } else {
            let end = name_end(index, p, (told != 0xFFF).then_some(told))?;
            name = index[p..end].to_vec();
            // (entries are padded with NULs to a multiple of 8 bytes)
            at += (end - at + 8) & !7;
        }
        if mode == 0o160000 {
            out.push(name.clone());
        }
    }
    // the extensions, up to the checksum: an unknown one is optional when it starts with a
    // capital (git says « ignoring ZZZZ extension »), one git must know otherwise (git: « index
    // file corrupt »); and they end on it (git lets up to 7 bytes go before it: never written,
    // here refused, and the index is read at git's size only, so refusing hides nothing)
    let end = index.len().checked_sub(hash)?;
    while at < end {
        let signature = index.get(at..at + 4)?;
        let size = usize::try_from(u32_at(at + 4)?).ok()?;
        let known = [
            b"TREE", b"REUC", b"link", b"UNTR", b"FSMN", b"EOIE", b"IEOT", b"sdir",
        ]
        .iter()
        .any(|k| k.as_slice() == signature);
        if !known && !signature[0].is_ascii_uppercase() {
            return None;
        }
        at = at.checked_add(8)?.checked_add(size)?;
    }
    (at == end).then_some(out)
}

/// Where a name starting at `p` ends, as git reads it: `len` bytes on when told (the byte
/// after it there, as git copies it), else at the first NUL.
fn name_end(index: &[u8], p: usize, len: Option<usize>) -> Option<usize> {
    match len {
        Some(len) => {
            let end = p.checked_add(len)?;
            index.get(end)?;
            Some(end)
        }
        None => Some(p + index.get(p..)?.iter().position(|&b| b == 0)?),
    }
}

/// A path git itself would write in an index (`verify_path`): relative, its parts separated by
/// `/`, none empty, `.`, `..` or `.git`, no `\` and no `:` (a drive, a stream, a device on
/// Windows). Anything else: the index was not written by git, and is not read.
fn path_ok(name: &[u8]) -> bool {
    !name.is_empty()
        && !name.contains(&0)
        && !name.contains(&b'\\')
        && !name.contains(&b':')
        && name.split(|&b| b == b'/').all(|part| {
            !part.is_empty() && part != b"." && part != b".." && !part.eq_ignore_ascii_case(b".git")
        })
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

/// The settings of a git config file: (section, key, value), section and key in lower case,
/// as git names them: `[includeIf "x"]` is `includeif.x` (the subsection as written), and
/// `[core "x"]` is not `core`; the value as git reads it (quotes, escapes, `\` at the end of a line,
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
                let mut sub = None;
                while let Some(c) = chars.next() {
                    match c {
                        ']' | '\n' => break,
                        '"' => {
                            // (the subsection, as written, escapes taken)
                            let mut text = String::new();
                            while let Some(c) = chars.next() {
                                match c {
                                    '\\' => text.extend(chars.next()),
                                    '"' | '\n' => break,
                                    c => text.push(c),
                                }
                            }
                            sub = Some(text);
                        }
                        c if c.is_whitespace() => {}
                        c => name.push(c),
                    }
                }
                section = name.to_lowercase();
                if let Some(sub) = sub {
                    section.push('.');
                    section.push_str(&sub);
                }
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
