//! A synchronisation an agent asks (`docs/specs/2026-12-29-hold-agents-synchroniser-design.md`): what
//! it would do, made from the comparison's lines, and what the person is shown before it does.

use std::path::{Path, PathBuf};

use crate::agents::protocol::{Aside, AsideWhy, SyncMode};
use crate::compare::{Line, Sign, Why};
use crate::format::size_fr;
use crate::ops::view::{ApprovalItem, SyncAskPart, SyncAskView};
use crate::ops::{OpId, Source, Stamp, SyncAllowed, Work};
use crate::path;
use crate::plain;

use super::compare::{Planned, by_drive, stamp, sync_work};

/// The copies the person is shown by name.
const COPIES_SHOWN: usize = 100;

/// One copy, and the folder or file it is about.
#[derive(Debug, Clone)]
pub struct AgentCopy {
    planned: Planned,
    /// Its path under the two folders.
    inner: String,
    /// The files it copies, and their bytes: one for a file, those within for a folder.
    files: u64,
    bytes: u64,
}

impl AgentCopy {
    /// What is copied.
    pub fn source(&self) -> &Source {
        &self.planned.copy.source
    }

    /// The folder it goes into.
    pub fn dest(&self) -> &Path {
        &self.planned.copy.dest
    }

    /// The file it replaces.
    pub fn replaces(&self) -> Option<&PathBuf> {
        self.planned.replaces.as_ref().map(|(place, _)| place)
    }

    /// What a folder holds, once measured.
    pub fn measured(&mut self, files: u64, bytes: u64) {
        (self.files, self.bytes) = (files, bytes);
    }

    fn aside(self, why: AsideWhy) -> Aside {
        Aside {
            is_dir: self.planned.copy.source.is_dir,
            path: self.inner,
            why,
        }
    }
}

/// One item to the recycle bin, on the right.
#[derive(Debug, Clone)]
pub struct AgentBin {
    source: Source,
    seen: Stamp,
    inner: String,
    /// As a copy's.
    files: u64,
    bytes: u64,
}

impl AgentBin {
    /// Where it is.
    pub fn path(&self) -> &PathBuf {
        &self.source.path
    }

    /// It is a folder.
    pub fn is_dir(&self) -> bool {
        self.source.is_dir
    }

    /// What a folder holds, once measured.
    pub fn measured(&mut self, files: u64, bytes: u64) {
        (self.files, self.bytes) = (files, bytes);
    }
}

/// What a synchronisation would do.
#[derive(Debug, Clone)]
pub struct AgentSync {
    left: PathBuf,
    right: PathBuf,
    mode: SyncMode,
    /// The copies to the right, and to the left.
    pub to_right: Vec<AgentCopy>,
    /// See [`to_right`](Self::to_right).
    pub to_left: Vec<AgentCopy>,
    /// To the recycle bin, on the right.
    pub bin: Vec<AgentBin>,
    /// The files replaced that no recycle bin takes: they would be lost.
    pub erased: Vec<PathBuf>,
    /// What it leaves as it is, though the two sides differ.
    pub aside: Vec<Aside>,
    /// It can be undone.
    pub undoable: bool,
}

impl AgentSync {
    /// Nothing yet, between `left` and `right`.
    pub fn new(left: PathBuf, right: PathBuf, mode: SyncMode) -> Self {
        Self {
            left,
            right,
            mode,
            to_right: Vec::new(),
            to_left: Vec::new(),
            bin: Vec::new(),
            erased: Vec::new(),
            aside: Vec::new(),
            undoable: true,
        }
    }

    /// Adds what is to be done of `line`, or why nothing is.
    pub fn add(&mut self, line: &Line) {
        let Some(either) = line.left.as_ref().or(line.right.as_ref()) else {
            return;
        };
        let inner = match line.folder.as_str() {
            "" => either.name.clone(),
            folder => format!(r"{folder}\{}", either.name),
        };
        let sides = [&line.left, &line.right].into_iter().flatten();
        let linked = sides.clone().any(|f| f.link);
        let is_dir = sides.clone().any(|f| f.dir);
        let copy = |from: &Path, to: &Path, src, there| AgentCopy {
            planned: Planned::new(from, to, line, src, there),
            inner: inner.clone(),
            files: u64::from(!src.dir),
            bytes: if src.dir { 0 } else { src.size },
        };
        let why = match (line.why, line.base, &line.left, &line.right) {
            (Some(Why::Unreadable), ..) => AsideWhy::Unreadable,
            (Some(Why::LinkDiffers), ..) => AsideWhy::Link,
            (Some(Why::KindDiffers), ..) => AsideWhy::FileAndFolder,
            (_, Sign::Equal | Sign::Nothing, ..) => return,
            _ if linked => AsideWhy::Link,
            (Some(Why::ContentDiffers), ..) => AsideWhy::Contents,
            (_, Sign::Right, Some(l), r) => {
                let made = copy(&self.left, &self.right, l, r.as_ref());
                self.to_right.push(made);
                return;
            }
            (_, Sign::Left, l, Some(r)) if self.mode == SyncMode::Both => {
                let made = copy(&self.right, &self.left, r, l.as_ref());
                self.to_left.push(made);
                return;
            }
            (_, _, None, Some(r)) if self.mode == SyncMode::Mirror => {
                let dir = match line.folder.as_str() {
                    "" => self.right.clone(),
                    folder => path::join(&self.right, folder),
                };
                self.bin.push(AgentBin {
                    source: Source::new(&dir, &r.name, r.dir),
                    seen: stamp(r),
                    inner,
                    files: u64::from(!r.dir),
                    bytes: if r.dir { 0 } else { r.size },
                });
                return;
            }
            (_, _, None, Some(_)) => AsideWhy::OnlyRight,
            (_, Sign::Left, ..) => AsideWhy::NewerRight,
            _ => AsideWhy::Size,
        };
        self.aside.push(Aside {
            path: inner,
            is_dir,
            why,
        });
    }

    /// Leaves aside the copies `why` gives a reason for.
    pub fn hold_copies(&mut self, mut why: impl FnMut(&mut AgentCopy) -> Option<AsideWhy>) {
        for copies in [&mut self.to_right, &mut self.to_left] {
            for mut copy in std::mem::take(copies) {
                match why(&mut copy) {
                    Some(why) => self.aside.push(copy.aside(why)),
                    None => copies.push(copy),
                }
            }
        }
    }

    /// Leaves aside, of what goes to the bin, what `why` gives a reason for.
    pub fn hold_bin(&mut self, mut why: impl FnMut(&mut AgentBin) -> Option<AsideWhy>) {
        for mut item in std::mem::take(&mut self.bin) {
            match why(&mut item) {
                Some(why) => self.aside.push(Aside {
                    path: item.inner,
                    is_dir: item.source.is_dir,
                    why,
                }),
                None => self.bin.push(item),
            }
        }
    }

    /// Nothing is to be done.
    pub fn is_empty(&self) -> bool {
        self.to_right.is_empty() && self.to_left.is_empty() && self.bin.is_empty()
    }

    /// The copies, both ways.
    pub fn copies(&self) -> impl Iterator<Item = &AgentCopy> {
        self.to_right.iter().chain(&self.to_left)
    }

    /// The files the copies replace.
    pub fn replaced(&self) -> impl Iterator<Item = &PathBuf> {
        self.copies().filter_map(AgentCopy::replaces)
    }

    /// The files copied, and their bytes.
    pub fn amount(copies: &[AgentCopy]) -> (u64, u64) {
        let sum = |(files, bytes): (u64, u64), c: &AgentCopy| (files + c.files, bytes + c.bytes);
        copies.iter().fold((0, 0), sum)
    }

    /// The operation.
    pub fn work(&self) -> Work {
        let bin = self.bin.iter().map(|b| (b.source.clone(), b.seen));
        let copies = self.copies().map(|c| &c.planned);
        let mut work = sync_work((&self.left, &self.right), copies, bin.collect());
        if let Work::Sync { allowed, .. } = &mut work {
            let folders = self.bin.iter().filter(|b| b.is_dir());
            *allowed = Some(SyncAllowed {
                erased: self.erased.clone(),
                folders: (folders.map(|b| (b.source.path.clone(), b.files, b.bytes))).collect(),
            });
        }
        work
    }

    /// The question's title: `Synchroniser Photos → Sauvegarde`.
    pub(super) fn title(&self) -> String {
        let name = |p: &Path| exact(path::file_name(p).unwrap_or(&p.to_string_lossy()));
        let arrow = if self.mode == SyncMode::Both {
            "↔"
        } else {
            "→"
        };
        format!(
            "Synchroniser {} {arrow} {}",
            name(&self.left),
            name(&self.right)
        )
    }

    /// The question, for the operation `op`.
    pub(super) fn view(&self, op: OpId) -> SyncAskView {
        let mut parts = Vec::new();
        for (way, copies) in [("droite", &self.to_right), ("gauche", &self.to_left)] {
            if copies.is_empty() {
                continue;
            }
            let (files, bytes) = Self::amount(copies);
            let dirs = copies.iter().filter(|c| c.source().is_dir).count();
            let new = copies.iter().filter(|c| c.replaces().is_none());
            let shown = new.clone().take(COPIES_SHOWN);
            let items: Vec<_> = shown.map(|c| item(c.source())).collect();
            parts.push(SyncAskPart {
                label: format!("Copier vers la {way}"),
                what: amount_fr(files, bytes, dirs),
                more: (new.count() - items.len()) as u32,
                items,
                lost: false,
            });
            let replaced: Vec<_> = (copies.iter().filter_map(AgentCopy::replaces))
                .map(|p| shown_at(p, false))
                .collect();
            if !replaced.is_empty() {
                parts.push(SyncAskPart {
                    label: format!("dont remplacer, à {way}"),
                    what: counted(replaced.len() as u64, "fichier"),
                    items: replaced,
                    more: 0,
                    lost: true,
                });
            }
        }
        if !self.bin.is_empty() {
            parts.push(SyncAskPart {
                label: "Envoyer à la corbeille, à droite".into(),
                what: amount_fr(
                    self.bin.iter().map(|b| b.files).sum(),
                    self.bin.iter().map(|b| b.bytes).sum(),
                    self.bin.iter().filter(|b| b.is_dir()).count(),
                ),
                items: self.bin.iter().map(|b| item(&b.source)).collect(),
                more: 0,
                lost: true,
            });
        }
        let erased = by_drive(&self.erased).into_iter().map(|(drive, n)| {
            let drive = exact(&drive);
            match n {
                1 => format!(
                    "Sur {drive}, la corbeille ne prend pas un fichier remplacé : il sera effacé, et rien ne le rendra."
                ),
                n => format!(
                    "Sur {drive}, la corbeille ne prend pas {n} fichiers remplacés : ils seront effacés, et rien ne les rendra."
                ),
            }
        });
        SyncAskView {
            op,
            left: exact(&self.left.to_string_lossy()),
            right: exact(&self.right.to_string_lossy()),
            parts,
            erased: erased.collect(),
            undoable: self.undoable,
        }
    }
}

/// `text` with what could disguise it written out.
fn exact(text: &str) -> String {
    plain::in_order(&plain::exact(text))
}

fn shown_at(path: &Path, folder: bool) -> ApprovalItem {
    ApprovalItem {
        path: exact(&path.to_string_lossy()),
        folder,
    }
}

fn item(source: &Source) -> ApprovalItem {
    shown_at(&source.path, source.is_dir)
}

/// `128 fichiers, 2,1 Go, dont 2 dossiers entiers`.
fn amount_fr(files: u64, bytes: u64, dirs: usize) -> String {
    let amount = format!("{}, {}", counted(files, "fichier"), size_fr(bytes));
    match dirs {
        0 => amount,
        1 => format!("{amount}, dont 1 dossier entier"),
        n => format!("{amount}, dont {n} dossiers entiers"),
    }
}

/// `1 fichier`, `1 204 fichiers`.
fn counted(n: u64, one: &str) -> String {
    let s = if n > 1 { "s" } else { "" };
    format!("{} {one}{s}", crate::messages::count_fr(n))
}
