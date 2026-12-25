//! What an archive holds, as folders: made once from its list of members, then asked as often as
//! wanted without reading the archive again.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::path::Path;
use std::time::SystemTime;

use crate::error::{ArchiveError, At, Result, guarded};
use crate::format::{Kind, known_kind, split_name};
use crate::list::{End, Found, What, mtime_ms, scan};
use crate::names_on_disk::parts;
use crate::volume::source_len;
use crate::{Entry, Secret, fs, messages};

/// The most members a table holds, and the most folders and files. More is no archive anyone made
/// for a file manager. (A folder takes some 200 bytes: a few names can make a thousand each.)
pub(crate) const MAX_MEMBERS: usize = 2_000_000;
const MAX_NODES: usize = 3_000_000;
/// The most bytes of names: a small crafted archive can name terabytes.
pub(crate) const MAX_NAMES: usize = 256 << 20;
/// The most folders above a member, and the most UTF-16 units of its path (Windows takes no more).
const MAX_DEPTH: usize = 1000;
pub(crate) const MAX_PATH: usize = 32_000;

const ROOT: u32 = 0;
const NONE: u32 = u32::MAX;

/// The folders and files of an archive.
///
/// Every file has a name of its own: the second of two with one name, or with names Windows does
/// not tell apart, is `a (2).txt`, and that is the name [`read_member`](crate::read_member),
/// [`Extract::only`](crate::Extract::only) and the extracted file have too. Folders are one
/// whatever the case. A name that would leave the destination, and a link, do not show.
///
/// Paths in it are `/`-separated, `""` being the root.
#[derive(Debug)]
pub struct Table {
    /// The kind of archive, as its usual extension: `zip`, `tar.gz`…
    pub kind: &'static str,
    pub(crate) format: Kind,
    /// The archive's size and date when it was read.
    pub(crate) stamp: Stamp,
    /// In the archive's order: what the readers count.
    pub(crate) members: Vec<Member>,
    pub(crate) hidden: Vec<Hidden>,
    nodes: Vec<Node>,
    /// The nodes by parent, kind and name in lower case ([`Table::key`]).
    index: HashMap<u128, u32>,
    keys: [RandomState; 2],
    folders: u64,
    files: u64,
    /// Every file has a checksum.
    pub(crate) verified: bool,
    /// What the archive's end says.
    pub(crate) end: End,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stamp(u64, Option<SystemTime>);

impl Stamp {
    pub(crate) fn of(file: &Path) -> Result<Stamp> {
        let modified = fs::metadata(file).at(file)?.modified().ok();
        Ok(Stamp(source_len(file).at(file)?, modified))
    }
}

#[derive(Debug)]
pub(crate) struct Member {
    /// A hash of the name as stored, to know the member again.
    name: u64,
    pub size: u64,
    packed: u64,
    pub modified: Option<SystemTime>,
    pub encrypted: bool,
    /// Its folder or file, [`NONE`] for what does not show.
    node: u32,
}

/// A member that does not show.
#[derive(Debug)]
pub(crate) struct Hidden {
    /// Its name as [`normal`] gives it.
    pub path: String,
    /// A link's, as the archive has it.
    pub name: Box<str>,
    /// A link; else a dangerous name.
    pub link: bool,
}

#[derive(Debug)]
struct Node {
    name: Box<str>,
    parent: u32,
    /// The member that is this file or folder; none for a folder only implied by its files.
    member: u32,
    weight: u64,
    /// `None` for a file.
    children: Option<Vec<u32>>,
}

/// `name` with `/` only and without its empty and `.` parts, in lower case: two names Windows takes
/// for one are equal.
pub(crate) fn normal(name: &str) -> String {
    let parts: Vec<&str> = plain_parts(name).collect();
    parts.join("/").to_lowercase()
}

fn plain_parts(name: &str) -> impl Iterator<Item = &str> {
    name.split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
}

/// Paths, as [`normal`] gives them, and whether one is above another. All the folders of a path are
/// looked up in one pass over it, however deep it is.
#[derive(Default)]
pub(crate) struct Paths {
    keys: [RandomState; 2],
    held: HashSet<u128>,
}

impl Paths {
    /// A key for the root, for each folder of `path`, and for `path` itself.
    fn ends<'a>(&'a self, path: &'a str) -> impl Iterator<Item = u128> + 'a {
        let parts = path.split('/').filter(|p| !p.is_empty());
        std::iter::once(0).chain(parts.scan(0, |above, part| {
            *above = hash(&self.keys, (*above, part));
            Some(*above)
        }))
    }

    pub(crate) fn insert(&mut self, path: &str) {
        if let Some(end) = self.ends(path).last() {
            self.held.insert(end);
        }
    }

    /// Adds `path` and every folder above it.
    pub(crate) fn insert_all(&mut self, path: &str) {
        let ends: Vec<u128> = self.ends(path).collect();
        self.held.extend(ends);
    }

    pub(crate) fn contains(&self, path: &str) -> bool {
        let end = self.ends(path).last();
        end.is_some_and(|end| self.held.contains(&end))
    }

    /// Whether `path`, or a folder above it, is held.
    pub(crate) fn covers(&self, path: &str) -> bool {
        !self.held.is_empty() && self.ends(path).any(|end| self.held.contains(&end))
    }
}

/// 128 bits of a hash whose keys no archive can know: two values never share one, as long as they
/// give the hash different bytes. Those of a `Path` do not: `ab/c` and `a/bc` give the same letters,
/// and what tells them apart is weak. Its parts are to be hashed one by one, each with those above.
pub(crate) fn hash(keys: &[RandomState; 2], what: impl std::hash::Hash) -> u128 {
    u128::from(keys[0].hash_one(&what)) << 64 | u128::from(keys[1].hash_one(&what))
}

impl Table {
    /// Reads what `file` holds. Blocks: a zip, 7z, rar or iso reads only its directory, a
    /// compressed tar is decoded to its end. `cancelled` is asked between members, on this thread.
    ///
    /// # Errors
    ///
    /// [`PasswordNeeded`](ArchiveError::PasswordNeeded) and
    /// [`PasswordWrong`](ArchiveError::PasswordWrong) when the names themselves are encrypted;
    /// [`TooBig`](ArchiveError::TooBig) past two million members;
    /// [`Damaged`](ArchiveError::Damaged) for a member under more than a thousand folders, or whose
    /// path is longer than any Windows takes; what
    /// [`ArchiveError`] says for the rest.
    pub fn read(
        file: &Path,
        password: Option<&Secret>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Table> {
        guarded(|| {
            let (kind, stamp) = (known_kind(file)?, Stamp::of(file)?);
            let mut table = Table::empty(kind, stamp);
            let mut making = Making::default();
            table.end = scan(kind, file, password, cancelled, &mut |found| {
                table.add(&mut making, &found).map(|_| ())
            })?;
            table.weigh();
            Ok(table)
        })
    }

    pub(crate) fn empty(kind: Kind, stamp: Stamp) -> Table {
        Table {
            kind: kind.name(),
            format: kind,
            stamp,
            members: Vec::new(),
            hidden: Vec::new(),
            nodes: vec![Node {
                name: "".into(),
                parent: NONE,
                member: NONE,
                weight: 0,
                children: Some(Vec::new()),
            }],
            index: HashMap::new(),
            keys: [RandomState::new(), RandomState::new()],
            folders: 0,
            files: 0,
            verified: true,
            end: End::Whole,
        }
    }

    /// What is directly in the folder `inner`, in the archive's order; `None` when there is no
    /// such folder. Folders only implied by the files in them are there too.
    pub fn children(&self, inner: &str) -> Option<Vec<Entry>> {
        let at = self.find(inner)?;
        let children = self.nodes[at as usize].children.as_ref()?;
        let above = self.path(at);
        Some(children.iter().map(|&n| self.entry(n, &above)).collect())
    }

    /// Whether `inner` is a file.
    pub fn is_file(&self, inner: &str) -> bool {
        self.find(inner)
            .is_some_and(|n| self.nodes[n as usize].children.is_none())
    }

    /// The bytes of the file `inner`, or of all the files under the folder; 0 when there is none.
    pub fn weight(&self, inner: &str) -> u64 {
        self.find(inner)
            .map_or(0, |n| self.nodes[n as usize].weight)
    }

    /// How many folders and how many files show.
    pub fn counts(&self) -> (u64, u64) {
        (self.folders, self.files)
    }

    /// What there is to say of an archive that was not read to its end, or that has not all of it: cut
    /// between two files, or followed by another one. What it holds can be read all the same.
    pub fn cut(&self) -> Option<&'static str> {
        match self.end {
            End::Wrong(why) => Some(why),
            End::Whole | End::Unknown => None,
        }
    }

    /// Whether a file of it is encrypted.
    pub fn is_encrypted(&self) -> bool {
        self.members.iter().any(|m| m.encrypted)
    }

    /// The only item at the root, folder or file; `None` when there are several, or none.
    pub fn single_root(&self) -> Option<&str> {
        match self.nodes[0].children.as_deref() {
            Some(&[one]) => Some(&self.nodes[one as usize].name),
            _ => None,
        }
    }

    fn entry(&self, n: u32, above: &str) -> Entry {
        let node = &self.nodes[n as usize];
        let member = self.members.get(node.member as usize);
        Entry {
            path: match above {
                "" => node.name.to_string(),
                above => format!("{above}/{}", node.name),
            },
            size: if node.children.is_some() {
                0
            } else {
                node.weight
            },
            packed: member.map_or(0, |m| m.packed),
            is_dir: node.children.is_some(),
            modified_ms: member.and_then(|m| m.modified).map_or(0, mtime_ms),
            encrypted: member.is_some_and(|m| m.encrypted),
        }
    }

    // ------------------------------------------------------------ the crate's own questions

    /// The path of a node.
    pub(crate) fn path(&self, mut n: u32) -> String {
        let mut names = Vec::new();
        while n != ROOT {
            let node = &self.nodes[n as usize];
            names.push(&*node.name);
            n = node.parent;
        }
        names.reverse();
        names.join("/")
    }

    /// The path of the member `i`, for one that shows.
    pub(crate) fn path_of(&self, i: usize) -> Option<String> {
        let node = self.members.get(i)?.node;
        (node != NONE).then(|| self.path(node))
    }

    pub(crate) fn is_file_member(&self, i: usize) -> bool {
        let node = self.members[i].node;
        node != NONE && self.nodes[node as usize].children.is_none()
    }

    /// The node at a path; `None` when nothing is there.
    pub(crate) fn find(&self, inner: &str) -> Option<u32> {
        let mut at = ROOT;
        for part in inner.split('/').filter(|p| !p.is_empty()) {
            let name = part.to_lowercase();
            // (a file first: a folder may be known by a name that a file holds, see `folder`)
            at = [false, true].iter().find_map(|&folder| {
                let n = *self.index.get(&self.key(at, folder, &name))?;
                (self.nodes[n as usize].name.to_lowercase() == name).then_some(n)
            })?;
        }
        Some(at)
    }

    pub(crate) fn name(&self, n: u32) -> &str {
        &self.nodes[n as usize].name
    }

    pub(crate) fn parent(&self, n: u32) -> Option<u32> {
        let parent = self.nodes[n as usize].parent;
        (parent != NONE).then_some(parent)
    }

    /// The nodes in a folder; `None` for a file.
    pub(crate) fn inside(&self, n: u32) -> Option<&[u32]> {
        self.nodes[n as usize].children.as_deref()
    }

    /// The member that is this file or folder.
    pub(crate) fn member(&self, n: u32) -> Option<usize> {
        let member = self.nodes[n as usize].member;
        (member != NONE).then_some(member as usize)
    }

    /// Whether the member `i` was stored under this name: an archive changed since is not read by
    /// its old table.
    pub(crate) fn is(&self, i: usize, name: &str) -> bool {
        self.members
            .get(i)
            .is_some_and(|m| m.name == self.hash(name))
    }

    fn hash(&self, name: &str) -> u64 {
        // (the readers differ on `\` and on the `/` that ends a folder's name)
        let name = name.replace('\\', "/");
        self.keys[0].hash_one(name.trim_end_matches('/'))
    }

    #[cfg(test)]
    pub(crate) fn say_size(&mut self, inner: &str, size: u64) {
        let n = self.find(inner).unwrap();
        let member = self.member(n).unwrap();
        self.members[member].size = size;
    }

    // ------------------------------------------------------------ making it

    fn key(&self, parent: u32, folder: bool, name: &str) -> u128 {
        hash(&self.keys, (parent, folder, name))
    }

    /// Adds the archive's next member; gives its node when it shows. A member's name depends on
    /// those before it only, so a reading that stops early gives it the same.
    pub(crate) fn add(&mut self, making: &mut Making, found: &Found) -> Result<Option<u32>> {
        making.names += found.name.len();
        if self.members.len() >= MAX_MEMBERS || making.names > MAX_NAMES {
            return Err(ArchiveError::TooBig);
        }
        // (a name of so many units has at least as many bytes)
        let too_long = found.name.len() > MAX_PATH && found.name.encode_utf16().count() > MAX_PATH;
        let above = usize::from(found.what != What::Folder);
        if too_long || plain_parts(&found.name).count() > MAX_DEPTH + above {
            return Err(ArchiveError::Damaged(None));
        }
        let i = self.members.len() as u32;
        self.members.push(Member {
            name: self.hash(&found.name),
            size: found.size,
            packed: found.packed,
            modified: found.modified,
            encrypted: found.encrypted,
            node: NONE,
        });
        let link = found.what == What::Link;
        let parts = parts(&found.name).filter(|p| link || !making.behind_a_link(p));
        let Some(mut parts) = parts.filter(|_| !link) else {
            let path = normal(&found.name);
            if link {
                making.links.insert(&path);
            }
            let name = if link { &*found.name } else { "" };
            let name = plain_parts(name).collect::<Vec<_>>().join("/").into();
            self.hidden.push(Hidden { path, name, link });
            return Ok(None);
        };
        let file = match found.what {
            What::File => Some(parts.pop().unwrap_or(messages::UNNAMED_FILE)),
            _ => None,
        };
        let mut at = ROOT;
        for part in parts {
            at = self.folder(making, at, part)?;
        }
        if let Some(name) = file {
            self.verified &= found.checked;
            at = self.file(making, at, name)?;
            self.nodes[at as usize].weight = found.size;
        }
        // (a folder stored twice is the first one)
        if at != ROOT && self.nodes[at as usize].member == NONE {
            self.nodes[at as usize].member = i;
        }
        self.members[i as usize].node = at;
        Ok(Some(at))
    }

    /// The folder `name` of `parent`, made when it is new. Where a file has the name, the folder is
    /// `name (2)`, and stays known as `name` for the members to come.
    fn folder(&mut self, making: &mut Making, parent: u32, name: &str) -> Result<u32> {
        let lower = name.to_lowercase();
        let key = self.key(parent, true, &lower);
        if let Some(&n) = self.index.get(&key) {
            return Ok(n);
        }
        let n = if self.index.contains_key(&self.key(parent, false, &lower)) {
            let free = self.free(making, parent, name, true);
            let n = self.push(parent, &free, Some(Vec::new()))?;
            self.index
                .insert(self.key(parent, true, &free.to_lowercase()), n);
            n
        } else {
            self.push(parent, name, Some(Vec::new()))?
        };
        self.index.insert(key, n);
        self.folders += 1;
        Ok(n)
    }

    fn file(&mut self, making: &mut Making, parent: u32, name: &str) -> Result<u32> {
        let free;
        let name = if self.holds(parent, &name.to_lowercase()) {
            free = self.free(making, parent, name, false);
            &free
        } else {
            name
        };
        let n = self.push(parent, name, None)?;
        let key = self.key(parent, false, &name.to_lowercase());
        self.index.insert(key, n);
        self.files += 1;
        Ok(n)
    }

    fn holds(&self, parent: u32, lower: &str) -> bool {
        [false, true]
            .iter()
            .any(|&f| self.index.contains_key(&self.key(parent, f, lower)))
    }

    fn free(&self, making: &mut Making, parent: u32, name: &str, folder: bool) -> String {
        let next = making
            .next
            .entry(self.key(parent, folder, &name.to_lowercase()))
            .or_insert(2);
        loop {
            let name = numbered(name, *next, folder);
            *next += 1;
            if !self.holds(parent, &name.to_lowercase()) {
                return name;
            }
        }
    }

    fn push(&mut self, parent: u32, name: &str, children: Option<Vec<u32>>) -> Result<u32> {
        if self.nodes.len() >= MAX_NODES {
            return Err(ArchiveError::TooBig);
        }
        let n = self.nodes.len() as u32;
        self.nodes.push(Node {
            name: name.into(),
            parent,
            member: NONE,
            weight: 0,
            children,
        });
        if let Some(children) = &mut self.nodes[parent as usize].children {
            children.push(n);
        }
        Ok(n)
    }

    /// Adds the files' sizes up to the root. (A folder is always made before what it holds.)
    pub(crate) fn weigh(&mut self) {
        for n in (1..self.nodes.len()).rev() {
            let (weight, parent) = (self.nodes[n].weight, self.nodes[n].parent);
            let above = &mut self.nodes[parent as usize].weight;
            *above = above.saturating_add(weight);
        }
    }
}

/// `a.txt` as `a (2).txt`; a folder's number goes at the end.
pub(crate) fn numbered(name: &str, n: u32, folder: bool) -> String {
    let (stem, ext) = if folder { (name, "") } else { split_name(name) };
    format!("{stem} ({n}){ext}")
}

/// What is needed only while a table is made.
#[derive(Default)]
pub(crate) struct Making {
    names: usize,
    /// The next number to try for a name that is taken (one name a million times costs no more
    /// than a million names).
    next: HashMap<u128, u32>,
    links: Paths,
}

impl Making {
    /// Whether a link of the archive is one of the folders of this name.
    fn behind_a_link(&self, parts: &[&str]) -> bool {
        let above = parts.len().saturating_sub(1);
        !self.links.held.is_empty() && self.links.covers(&parts[..above].join("/").to_lowercase())
    }
}

/// The system's "no such file", about what an archive does not hold.
pub(crate) fn not_there(inner: &str) -> ArchiveError {
    // (ERROR_FILE_NOT_FOUND and ENOENT)
    match Err::<(), _>(io::Error::from_raw_os_error(2)).at(inner) {
        Err(e) => e,
        Ok(()) => ArchiveError::Damaged(None),
    }
}

#[cfg(test)]
#[path = "table_size_tests.rs"]
mod tests;
