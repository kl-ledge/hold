//! What an operation is asked to do ([`Work`]), what the engine says it did ([`Outcome`],
//! [`Done`]), and the choices around it (the rule when a file exists, the answers to a
//! conflict). Plain data: the engine (`hold-engine`, `hold-win`) carries it out.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::flat_copy::FromFlat;
use super::pack::PackFormat;
use crate::path;

/// An operation's number, the same for its whole life; never given twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OpId(pub u64);

/// « Si un fichier existe » in the Copy and Move windows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OnConflict {
    /// « demander », every time: the default.
    #[default]
    Ask,
    /// « remplacer »: the old file goes to the recycle bin when it takes it.
    Replace,
    /// « ignorer ».
    Skip,
    /// « garder les deux »: the copy takes a free name.
    KeepBoth,
    /// « remplacer » done again: what it had replaced ([`Work::undone`]); it asks about any other.
    /// Never chosen in a window.
    #[serde(skip)]
    ReplaceSame,
}

/// The answer to one conflict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Resolve {
    /// « Remplacer ».
    Replace,
    /// « Ignorer ».
    Skip,
    /// « Garder les deux »: `rapport (2).pdf`.
    KeepBoth,
    /// « Renommer… »: the copy takes this name.
    As(String),
}

/// An entry an operation acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// Its full path.
    pub path: PathBuf,
    /// Its name, as the list shows it.
    pub name: String,
    /// A folder.
    pub is_dir: bool,
}

impl Source {
    /// The entry `name` of folder `dir`.
    pub fn new(dir: &Path, name: &str, is_dir: bool) -> Self {
        Self {
            path: path::join(dir, name),
            name: name.to_string(),
            is_dir,
        }
    }
}

/// A file or a folder of an archive an operation reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// Its path in the archive, `/` separated.
    pub path: String,
    /// A folder: all that is in it.
    pub is_dir: bool,
    /// Its size, as the archive says it; 0 for a folder.
    pub size: u64,
}

impl Member {
    /// Its name.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or_default()
    }
}

/// Copy or move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The sources stay.
    Copy,
    /// Each source goes once its copy is checked (a rename on the same volume).
    Move,
}

/// What an operation does: what the engine is handed.
#[derive(Debug, Clone, PartialEq)]
pub enum Work {
    /// Copy or move `sources` to `dest`, as typed in the window: the engine reads it with
    /// [`super::dest::target`] once it knows what is on the disk.
    Transfer {
        /// Copy or move.
        mode: Mode,
        /// The entries.
        sources: Vec<Source>,
        /// The destination, a folder or (one entry, its folder there) the copy's new path.
        dest: PathBuf,
        /// `dest` can only be a folder: typed with a final `\\`, or the other pane's. A file
        /// there is then no name to take: the operation is refused.
        folder: bool,
        /// The flat view the sources come from: each goes to the folder it says, and the second of
        /// a name asks ([`FromFlat::parts`]). `dest` is then always a folder.
        flat: Option<FromFlat>,
        /// The rule when a file exists.
        on_conflict: OnConflict,
        /// The conflicts answered, by the path of the file that existed: given again when
        /// the operation is redone (Ctrl Y), « avec les mêmes choix de conflit ».
        answers: Vec<(PathBuf, Resolve)>,
        /// What each of `answers` was given for, in their order: several files can go to one place,
        /// and an answer serves no other.
        asked: Vec<About>,
    },
    /// Copies of `sources` in their own folder, each under its free name (`nom (2).ext`), or
    /// `name` for a single one (Shift F5's window).
    Duplicate {
        /// The entries.
        sources: Vec<Source>,
        /// The name of the copy of a single entry.
        name: Option<String>,
    },
    /// To the recycle bin.
    Recycle {
        /// The entries.
        sources: Vec<Source>,
    },
    /// Deleted for good (Shift Delete, or what the bin does not take).
    Delete {
        /// The entries.
        sources: Vec<Source>,
        /// What each was when an agent asked for it: another item under its name since is left.
        /// Empty when the person deletes: what is there goes.
        seen: Vec<(PathBuf, Stamp)>,
    },
    /// A new name in the same folder.
    Rename {
        /// The entry.
        from: PathBuf,
        /// Its new path.
        to: PathBuf,
    },
    /// Several entries of one folder renamed at once (Ctrl M): all of them, or none. The
    /// engine orders them so that names can be swapped
    /// ([`plan`](crate::multi_rename::plan)), and puts back what it renamed if Windows refuses
    /// one on the way.
    MultiRename {
        /// The folder.
        dir: PathBuf,
        /// Each entry's name and its new one, in the same folder; only names that change. From a
        /// flat view, with its subfolder in front: `2025\\a.pdf`, `2025\\b.pdf`.
        names: Vec<(String, String)>,
    },
    /// Ctrl Maj F5 (lot 8): links of one kind in `dest`, each to its original. A name taken
    /// meanwhile is not replaced: that link fails. Ctrl Z sends the links to the recycle bin.
    CreateLinks {
        /// The kind.
        kind: crate::links::LinkKind,
        /// The folder of the links.
        dest: PathBuf,
        /// Each original and its link's name.
        links: Vec<(Source, String)>,
    },
    /// A new folder; with `\` in its name, the folders between made at once.
    NewFolder {
        /// The folder.
        path: PathBuf,
    },
    /// A new empty file.
    NewFile {
        /// The file.
        path: PathBuf,
    },
    /// A text or a picture of the clipboard written as a new file (Ctrl V without files, lot 8).
    /// Nothing that is there is replaced: when `path` is taken, the engine writes the first free
    /// one of `nom (2).ext`, `nom (3).ext`… as it writes, and says which ([`Done::Created`]).
    Paste {
        /// The file wanted: « Texte collé 2026-12-25 11-40.txt » in the folder pasted into.
        path: PathBuf,
        /// What it holds.
        content: crate::paste::Pasted,
    },
    /// Copies `members` out of an archive to `dest`, read as [`Work::Transfer`]'s.
    Extract {
        /// The archive.
        archive: PathBuf,
        /// What to extract.
        members: Vec<Member>,
        /// The folder of the archive the paths start from: `photos/a.jpg` from `photos` is
        /// written as `a.jpg`. `""` for its root.
        base: String,
        /// The destination, a folder or (one member, its folder there) the copy's new path.
        dest: PathBuf,
        /// `dest` can only be a folder.
        folder: bool,
        /// The rule when a file exists.
        on_conflict: OnConflict,
        /// The conflicts answered, by the path of the file that existed.
        answers: Vec<(PathBuf, Resolve)>,
        /// What each of `answers` was given for; the file's path in its archive is after the archive's.
        asked: Vec<About>,
    },
    /// Extracts a file of an archive to a read-only temporary copy, which is then opened with its
    /// default program ([`Outcome::copy`]). Not undone: it leaves nothing of the person's.
    OpenMember {
        /// The archive.
        archive: PathBuf,
        /// The file.
        member: Member,
    },
    /// Receives a file of a server (SFTP, FTP, S3) in a read-only temporary copy, which is then
    /// opened with its default program ([`Outcome::copy`]). Not undone: it leaves nothing of the
    /// person's.
    Receive {
        /// The file, `<sftp c1>/…`.
        file: PathBuf,
        /// Its size, as listed.
        size: u64,
    },
    /// F4 on a file of a server (SFTP, FTP, S3): it is received in a copy of its own edition
    /// folder, with its journal written before the editor opens ([`Outcome::copy`]). Not undone.
    ReceiveToEdit {
        /// The file, `<sftp c1>/…`.
        file: PathBuf,
        /// Its size, as listed.
        size: u64,
    },
    /// The copy of an edition, saved, goes back to its server: one at a time, the copy as it is
    /// when its turn comes, after the server was checked; when the file may have changed there,
    /// it asks first and waits ([`Outcome::send_back`]). Not undone: the old file stays aside on
    /// the server.
    SendBack {
        /// The edition's folder.
        edition: PathBuf,
        /// The file it goes to, `<sftp c1>/…`.
        file: PathBuf,
    },
    /// A new archive of `sources` (Alt F5). Nothing that is there is replaced: a name taken gives
    /// `photos (2).zip`.
    Compress {
        /// The entries.
        sources: Vec<Source>,
        /// The archive.
        dest: PathBuf,
        /// What it is, whatever its name.
        format: PackFormat,
        /// How hard (`archives.level`).
        level: crate::settings::PackLevel,
        /// The sources go to the bin once it is made, without failure (`archives.deleteAfter`).
        delete_after: bool,
    },
    /// Extracts all of `archives` to the folder `dest` (Alt F9), one after the other: one that has
    /// several items at its root goes to a folder of its name there.
    Unpack {
        /// The archives.
        archives: Vec<PathBuf>,
        /// The destination: always a folder.
        dest: PathBuf,
        /// The rule when a file exists.
        on_conflict: OnConflict,
        /// The conflicts answered, by the path of the file that existed.
        answers: Vec<(PathBuf, Resolve)>,
        /// What each of `answers` was given for; the file's path in its archive is after the archive's.
        asked: Vec<About>,
    },
    /// Changes an archive Hold can change (lot 8): F5 or a drop into it, F7, F2, F8 there. It is
    /// written again beside itself, read back, and put in its place at once; not undone (decision
    /// 32): nothing goes to the recycle bin.
    EditArchive {
        /// The archive.
        archive: PathBuf,
        /// What changes in it.
        edit: ArchiveEdit,
    },
    /// Reads all of `archives` and compares it with what was packed, writing nothing (Alt Shift F9).
    /// Not undone: there is nothing to undo.
    Check {
        /// The archives.
        archives: Vec<PathBuf>,
    },
    /// « Synchroniser » of « Comparer les dossiers » (lot 8): copies both ways, each to its own
    /// folder, then items of the right side to the recycle bin, as one operation that one Ctrl Z
    /// undoes. A file each copy replaces goes to the bin first, as « Remplacer » (lot 3): each
    /// is answered beforehand for the file the comparison saw ([`OnConflict::ReplaceSame`]); one
    /// that changed since, or a name taken since, is asked about.
    Sync {
        /// The left folder compared.
        left: PathBuf,
        /// The right folder compared.
        right: PathBuf,
        /// The copies, in order.
        copies: Vec<SyncCopy>,
        /// To the recycle bin on the right (« Asymétrique »), each with what the comparison saw: one
        /// that changed since stays. Never deleted for good: what the bin refuses stays.
        bin: Vec<(Source, Stamp)>,
        /// The rule when a file exists: [`OnConflict::ReplaceSame`].
        on_conflict: OnConflict,
        /// The conflicts answered, by the path of the file that existed: at first one
        /// « Remplacer » for each file the comparison saw at a copy's place.
        answers: Vec<(PathBuf, Resolve)>,
        /// What each of `answers` was given for.
        asked: Vec<About>,
        /// For an agent's, what the person was shown and allowed.
        allowed: Option<SyncAllowed>,
    },
    /// The steps that undo an operation (Ctrl Z), in order.
    Steps(Vec<Step>),
    /// Carries on a copy or a move that Hold's end cut off (lot 8), from the journal the engine
    /// found at the start: nothing is asked again, and it is not undone (decision 130).
    Resume {
        /// Its journal, which names it to the engine.
        journal: PathBuf,
        /// Copy or move.
        mode: Mode,
        /// The entries, as the journal names them.
        sources: Vec<Source>,
        /// The folder they go into.
        dest: PathBuf,
        /// Each copy is read back and compared, as when it started.
        verify: bool,
    },
}

/// A copy or a move an earlier Hold left cut off, as the engine found its journal at the start
/// (lot 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutCopy {
    /// Its journal, which names it to the engine.
    pub journal: PathBuf,
    /// Copy or move.
    pub mode: Mode,
    /// What it copies or moves.
    pub sources: Vec<PathBuf>,
    /// The folder they go into.
    pub dest: PathBuf,
    /// The files and items of its plan.
    pub files: usize,
    /// How many of them were done.
    pub done: usize,
    /// When it was cut, in milliseconds since 1970; 0 when unknown.
    pub cut_ms: i64,
    /// Each copy is read back and compared.
    pub verify: bool,
}

/// What a [`Work::EditArchive`] changes. A path in the archive has `/` between its parts, `""`
/// for its top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveEdit {
    /// Files and folders of the disk copied into the folder `inner`: a name taken there gets a
    /// number (`a (2).txt`).
    Add {
        /// The entries.
        sources: Vec<Source>,
        /// The folder of the archive.
        inner: String,
    },
    /// An empty folder `name` made in the folder `inner`.
    NewFolder {
        /// The folder of the archive.
        inner: String,
        /// The new folder's name.
        name: String,
    },
    /// The member `from` given the name `name`, in its folder; a folder's members follow it.
    Rename {
        /// The member.
        from: String,
        /// Its new name.
        name: String,
    },
    /// Members removed, a folder with all it holds: never to the recycle bin.
    Delete {
        /// The members.
        members: Vec<String>,
    },
}

/// What the person allowed of an agent's synchronisation, looked at again before it starts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncAllowed {
    /// The files replaced that no recycle bin takes: no other may be erased.
    pub erased: Vec<PathBuf>,
    /// What each folder thrown away held, files and bytes: one that has changed since stays.
    pub folders: Vec<(PathBuf, u64, u64)>,
}

/// One copy of a synchronisation ([`Work::Sync`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncCopy {
    /// The item copied.
    pub source: Source,
    /// The folder it is copied into, under the same name.
    pub dest: PathBuf,
}

/// What the answer to a conflict was about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// The file copied. For [`OnConflict::ReplaceSame`], the place itself: whichever file comes there.
    pub source: PathBuf,
    /// What was there: « Remplacer » is for it, and a redo asks again about anything else.
    pub there: Stamp,
}

/// Answers to conflicts, each with the path of the file that existed.
type Answers = Vec<(PathBuf, Resolve)>;

impl Work {
    /// The answers kept for a redo, with what each was given for; `None` for a work that has none.
    fn kept(&mut self) -> Option<(&mut Vec<About>, &mut Answers)> {
        match self {
            Work::Transfer { answers, asked, .. }
            | Work::Extract { answers, asked, .. }
            | Work::Unpack { answers, asked, .. }
            | Work::Sync { answers, asked, .. } => Some((asked, answers)),
            _ => None,
        }
    }

    /// These (file, place) are asked about: the answers they had, if the files changed since, count
    /// no more, whatever becomes of the question (cancelled, a redo asks it).
    pub fn asking(&mut self, about: &[(PathBuf, PathBuf)]) {
        let Some((asked, answers)) = self.kept() else {
            return;
        };
        let pair = |src: &Path, dst: &Path| (path::key(src), path::key(dst));
        let about: HashSet<(String, String)> = about.iter().map(|(s, d)| pair(s, d)).collect();
        let before = std::mem::take(asked)
            .into_iter()
            .zip(std::mem::take(answers));
        (*asked, *answers) = before
            .filter(|(it, (dst, _))| !about.contains(&pair(&it.source, dst)))
            .unzip();
    }

    /// Its operation is undone by `undo`: « remplacer » chosen beforehand is from now on for the files
    /// it had replaced, as they came back to their places. A redo asks about any other: changed or
    /// come since, or a result of its own that the undo left (what is known of those was noted at the
    /// end, when the person may have changed one already).
    pub fn undone(&mut self, undo: &Outcome) {
        let (Work::Transfer { on_conflict, .. }
        | Work::Extract { on_conflict, .. }
        | Work::Unpack { on_conflict, .. }
        | Work::Sync { on_conflict, .. }) = self
        else {
            return;
        };
        if !matches!(on_conflict, OnConflict::Replace | OnConflict::ReplaceSame) {
            return;
        }
        *on_conflict = OnConflict::ReplaceSame;
        let back = undo.done.iter().filter_map(|d| match d {
            Done::Restored { to, .. } => Some(path::key(to)),
            _ => None,
        });
        let back: HashSet<String> = back.collect();
        let known: Vec<(PathBuf, Stamp)> = (undo.seen.iter())
            .filter(|(p, stamp)| !stamp.dir && back.contains(&path::key(p)))
            .cloned()
            .collect();
        let Some((asked, answers)) = self.kept() else {
            return;
        };
        // (one undone again is known as it is now)
        let fresh: HashSet<String> = known.iter().map(|(p, _)| path::key(p)).collect();
        let before = (std::mem::take(asked).into_iter()).zip(std::mem::take(answers));
        (*asked, *answers) = before
            .filter(|(it, (dst, _))| {
                !(path::same(&it.source, dst) && fresh.contains(&path::key(dst)))
            })
            .unzip();
        for (place, there) in known {
            let about = About {
                source: place.clone(),
                there,
            };
            asked.push(about);
            answers.push((place, Resolve::Replace));
        }
    }

    /// Keeps the answers of one question ([`Work::asking`]), for a redo: `about` is what they
    /// were `given` for, in the same order.
    pub fn answered(&mut self, given: &[(PathBuf, Resolve)], about: Vec<About>) {
        if let Some((asked, answers)) = self.kept() {
            asked.extend(about);
            answers.extend(given.iter().cloned());
        }
    }

    /// Whether it starts at once on a worker, outside the queue: a rename, a creation, a move
    /// on the same volume (a rename too), and an undo made of those only.
    pub fn is_short(&self) -> bool {
        match self {
            Work::Rename { .. }
            | Work::MultiRename { .. }
            | Work::NewFolder { .. }
            | Work::NewFile { .. }
            | Work::Paste { .. }
            | Work::CreateLinks { .. } => true,
            Work::Transfer {
                mode: Mode::Move,
                sources,
                dest,
                ..
            } => sources.iter().all(|s| same_volume(&s.path, dest)),
            Work::Steps(steps) => steps.iter().all(|s| match s {
                Step::Rename { .. } | Step::RenameAll { .. } => true,
                Step::Move { from, to, .. } => same_volume(from, to),
                _ => false,
            }),
            _ => false,
        }
    }

    /// Whether it copies or moves, in the person's words: what waits for it says « après la copie
    /// en cours ».
    pub fn copies(&self) -> bool {
        matches!(
            self,
            Work::Transfer { .. }
                | Work::Duplicate { .. }
                | Work::Extract { .. }
                | Work::Sync { .. }
        )
    }

    /// The archive it reads, for what comes out of one. (An operation on several says itself which
    /// one asks for a password: [`Outcome::archive`].)
    pub fn archive(&self) -> Option<&Path> {
        match self {
            Work::Extract { archive, .. }
            | Work::OpenMember { archive, .. }
            | Work::EditArchive { archive, .. } => Some(archive),
            _ => None,
        }
    }

    /// The destination typed for it, and whether that can only be a folder.
    pub fn dest(&self) -> Option<(&Path, bool)> {
        match self {
            Work::Transfer { dest, folder, .. } | Work::Extract { dest, folder, .. } => {
                Some((dest, *folder))
            }
            Work::Unpack { dest, .. } => Some((dest, true)),
            _ => None,
        }
    }

    /// The folder it is about: its destination, else the one it acts in.
    pub fn place(&self) -> Option<PathBuf> {
        let of = |sources: &[Source]| path::parent(&sources.first()?.path);
        match self {
            // (without `folder`, it may be the copy's own path)
            Work::Transfer { dest, folder, .. } | Work::Extract { dest, folder, .. } => {
                match folder {
                    true => Some(dest.clone()),
                    false => path::parent(dest),
                }
            }
            Work::Unpack { dest, .. } | Work::Resume { dest, .. } => Some(dest.clone()),
            Work::Sync { right, .. } => Some(right.clone()),
            Work::Compress { dest, .. } => path::parent(dest),
            Work::Duplicate { sources, .. }
            | Work::Recycle { sources }
            | Work::Delete { sources, .. } => of(sources),
            Work::Rename { to, .. } => path::parent(to),
            Work::MultiRename { dir, .. } => Some(dir.clone()),
            Work::CreateLinks { dest, .. } => Some(dest.clone()),
            Work::NewFolder { path } | Work::NewFile { path } | Work::Paste { path, .. } => {
                path::parent(path)
            }
            Work::OpenMember { archive, .. } | Work::EditArchive { archive, .. } => {
                path::parent(archive)
            }
            Work::Receive { file, .. }
            | Work::ReceiveToEdit { file, .. }
            | Work::SendBack { file, .. } => path::parent(file),
            Work::Check { archives } => path::parent(archives.first()?),
            Work::Steps(steps) => path::parent(match steps.first()? {
                Step::Recycle(path, _)
                | Step::RecycleCopy { path, .. }
                | Step::RecycleMade { path, .. } => path,
                Step::Restore { to, .. } | Step::Move { to, .. } | Step::Rename { to, .. } => to,
                Step::RenameAll { dir, .. } => return Some(dir.clone()),
            }),
        }
    }

    /// The paths an operation reads or writes, for the queue's lanes: the sources, then the
    /// destination.
    pub fn paths(&self) -> Vec<PathBuf> {
        let of = |s: &[Source]| s.iter().map(|s| s.path.clone()).collect::<Vec<_>>();
        match self {
            Work::Transfer { sources, dest, .. } | Work::Resume { sources, dest, .. } => {
                let mut all = of(sources);
                all.push(dest.clone());
                all
            }
            Work::Duplicate { sources, .. }
            | Work::Recycle { sources }
            | Work::Delete { sources, .. } => of(sources),
            // (the members are no paths of the disk)
            Work::Extract { archive, dest, .. } => vec![archive.clone(), dest.clone()],
            Work::OpenMember { archive, .. } => vec![archive.clone()],
            Work::Receive { file, .. }
            | Work::ReceiveToEdit { file, .. }
            | Work::SendBack { file, .. } => vec![file.clone()],
            // (what is added, then the archive written)
            Work::EditArchive { archive, edit } => {
                let mut all = match edit {
                    ArchiveEdit::Add { sources, .. } => of(sources),
                    _ => Vec::new(),
                };
                all.push(archive.clone());
                all
            }
            Work::Compress { sources, dest, .. } => {
                let mut all = of(sources);
                all.push(dest.clone());
                all
            }
            Work::Unpack { archives, dest, .. } => {
                let mut all = archives.clone();
                all.push(dest.clone());
                all
            }
            Work::Check { archives } => archives.clone(),
            Work::Sync {
                left, right, bin, ..
            } => {
                let mut all = vec![left.clone(), right.clone()];
                all.extend(bin.iter().map(|(s, _)| s.path.clone()));
                all
            }
            Work::Rename { from, to } => vec![from.clone(), to.clone()],
            Work::MultiRename { dir, names } => both_names(dir, names),
            // (the originals, then the links)
            Work::CreateLinks { dest, links, .. } => (links.iter().map(|(s, _)| s.path.clone()))
                .chain(links.iter().map(|(_, name)| dest.join(name)))
                .collect(),
            Work::NewFolder { path } | Work::NewFile { path } | Work::Paste { path, .. } => {
                vec![path.clone()]
            }
            Work::Steps(steps) => steps
                .iter()
                .flat_map(|s| match s {
                    Step::Recycle(path, _) | Step::RecycleMade { path, .. } => vec![path.clone()],
                    Step::RecycleCopy { path, original, .. } => {
                        vec![path.clone(), original.clone()]
                    }
                    Step::Restore { bin, to } => vec![bin.clone(), to.clone()],
                    Step::Move { from, to, .. } | Step::Rename { from, to, .. } => {
                        vec![from.clone(), to.clone()]
                    }
                    Step::RenameAll { dir, names, .. } => both_names(dir, names),
                })
                .collect(),
        }
    }
}

/// The paths of `names`' old and new names in `dir`.
fn both_names(dir: &Path, names: &[(String, String)]) -> Vec<PathBuf> {
    (names.iter())
        .flat_map(|(from, to)| [path::join(dir, from), path::join(dir, to)])
        .collect()
}

/// Whether two paths are on the same volume, as far as their text tells: the same drive or
/// the same share.
pub fn same_volume(a: &Path, b: &Path) -> bool {
    match (path::root(a), path::root(b)) {
        (Some(a), Some(b)) => path::same(&a, &b),
        _ => false,
    }
}

/// What an item an operation left looked like then: an undo leaves alone an item that is
/// no longer it (spec, « Annuler et rétablir » : « un élément changé depuis »).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    /// A folder.
    pub dir: bool,
    /// Its size (a file's).
    pub size: u64,
    /// Its modification time, in milliseconds since 1970 (a file's).
    pub modified_ms: i64,
    /// Its volume and file number, where the file system gives one.
    pub id: Option<u128>,
}

impl Stamp {
    /// Whether `now` is still the item stamped: the same file number when both have one,
    /// and for a file the same size and time. A folder's time changes with what it holds:
    /// only its number counts.
    pub fn same_item(&self, now: &Stamp) -> bool {
        if self.dir != now.dir {
            return false;
        }
        if let (Some(a), Some(b)) = (self.id, now.id)
            && a != b
        {
            return false;
        }
        self.dir || (self.size == now.size && self.modified_ms == now.modified_ms)
    }

    /// [`same_item`](Self::same_item) with no doubt left, for what is deleted for good: a number
    /// known then is known now, and a folder, which nothing else tells, has one.
    pub fn surely(&self, now: &Stamp) -> bool {
        let known = match self.id {
            Some(_) => now.id.is_some(),
            None => !self.dir,
        };
        known && self.same_item(now)
    }
}

/// One step of an undo. None deletes for good: what an undo takes away goes to the recycle
/// bin (spec, « Ne rien perdre », rule 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// To the recycle bin (a copy made, a folder created, an item restored), unless the item
    /// is no longer the one stamped.
    Recycle(PathBuf, Option<Stamp>),
    /// To the recycle bin, a copy a move made of what then stayed where it was: only while that is
    /// still there and reads, for the copy may be all that is left of it.
    RecycleCopy {
        /// The copy.
        path: PathBuf,
        /// What the move left there.
        seen: Option<Stamp>,
        /// What it is a copy of.
        original: PathBuf,
    },
    /// To the recycle bin, a folder an operation made: only what it put in it and that has not
    /// changed since. A folder that holds anything else stays, with it.
    RecycleMade {
        /// The folder.
        path: PathBuf,
        /// What the operation left there.
        seen: Option<Stamp>,
        /// What it made in it ([`Done::Unpacked`], [`Done::Copied`]).
        made: Made,
    },
    /// Back from the recycle bin: `bin` is where it lies there, `to` where it goes.
    Restore {
        /// Its place in the bin.
        bin: PathBuf,
        /// Its place before.
        to: PathBuf,
    },
    /// Back where it was, after a move.
    Move {
        /// Where it is.
        from: PathBuf,
        /// Where it was.
        to: PathBuf,
        /// What the move left at `from`.
        seen: Option<Stamp>,
    },
    /// Its old name back.
    Rename {
        /// Its name now.
        from: PathBuf,
        /// Its old name.
        to: PathBuf,
        /// What the rename left at `from`.
        seen: Option<Stamp>,
    },
    /// The old names of a multi-rename back, all of them or none, in the order that lets
    /// names be swapped. Nothing is done when one of them changed since, or another item took
    /// an old name.
    RenameAll {
        /// The folder.
        dir: PathBuf,
        /// Each name now and its old one.
        names: Vec<(String, String)>,
        /// What the multi-rename left at each name now, in the same order.
        seen: Vec<Option<Stamp>>,
    },
}

/// One thing an operation did, in the order it happened: what the undo is built on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Done {
    /// A copy made (copy, duplicate, paste): `to` is the copy.
    Copied {
        /// The source.
        from: PathBuf,
        /// The copy.
        to: PathBuf,
        /// All that was made in it, for a folder.
        made: Option<Made>,
    },
    /// An item moved.
    Moved {
        /// Where it was.
        from: PathBuf,
        /// Where it is.
        to: PathBuf,
    },
    /// A copy a move made of what then stayed where it was (changed meanwhile, or that Windows
    /// would not remove).
    Stayed {
        /// Where it was, and still is.
        from: PathBuf,
        /// The copy.
        to: PathBuf,
    },
    /// An item renamed.
    Renamed {
        /// Its old path.
        from: PathBuf,
        /// Its new one.
        to: PathBuf,
    },
    /// Entries of one folder renamed together (a multi-rename, or its undo): undone together.
    RenamedAll {
        /// The folder.
        dir: PathBuf,
        /// Each old name and its new one.
        names: Vec<(String, String)>,
    },
    /// An item sent to the recycle bin; also a file a copy replaced (it went there first).
    Binned {
        /// Where it was.
        from: PathBuf,
        /// Where it lies in the bin.
        bin: PathBuf,
    },
    /// An item brought back from the recycle bin.
    Restored {
        /// Where it lay in the bin.
        bin: PathBuf,
        /// Where it is now.
        to: PathBuf,
    },
    /// An item created.
    Created {
        /// The item.
        path: PathBuf,
    },
    /// A folder made, with what the operation put in it: an extraction its files, a new folder
    /// `a\b\c` the folders under the highest one made.
    Unpacked {
        /// The highest folder made.
        path: PathBuf,
        /// All that was made in it.
        made: Made,
    },
}

/// The files and the folders an extraction, or a copy, made in a folder: their path from it, and
/// what they were as they were made. There can be a great many: they are never copied.
pub type Made = Arc<[(PathBuf, Stamp)]>;

/// An item an operation could not do, for the card's « Détails ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    /// The item's name.
    pub name: String,
    /// Windows' message; empty for a check that failed, said by the view from `check`.
    pub message: String,
    /// The copy did not pass the check after it (`copies.verify`); a copy stays where it
    /// is, a move's original stays too.
    #[serde(default)]
    pub check: Option<CheckFailed>,
}

/// How a copy failed its check (`copies.verify`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CheckFailed {
    /// Its bytes are not the original's.
    Differs,
    /// It could not be read back (gone, locked, the drive taken out).
    Unreadable,
}

/// How an operation ended, as the engine says it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// What it did, in order.
    pub done: Vec<Done>,
    /// The items it could not do.
    pub failed: Vec<Failure>,
    /// It was cancelled (its button, « Annuler la copie », or quitting).
    pub cancelled: bool,
    /// Nothing could be done (the destination is gone): Windows' message.
    pub fatal: Option<String>,
    /// An undo skipped this many items, changed since (a name taken, an item gone).
    pub changed: u32,
    /// What it left at each result (a copy, an item moved, renamed, brought back or made),
    /// for its undo.
    pub seen: Vec<(PathBuf, Stamp)>,
    /// It did nothing, for want of its archive's password: none is known, or (`true`) the one
    /// known is wrong. It is asked for, and the operation starts again.
    pub locked: Option<bool>,
    /// The archive `locked` is about, when the operation has several.
    pub archive: Option<PathBuf>,
    /// It did nothing: the SMB share it goes into (`\\nas\photos`) refuses the session's
    /// account. Another account is asked for, and the operation starts again.
    pub account: Option<PathBuf>,
    /// Files a test read, damaged or not ([`Work::Check`]).
    pub files: u64,
    /// The format of one of the archives tested keeps no checksum: it was read, and nothing says
    /// that its files are those that were packed.
    pub unverified: bool,
    /// One of the archives tested does not say where it ends: files may be missing after the last.
    pub open_ended: bool,
    /// What the archives tested have and Hold does not read: links, unsafe names.
    pub unread: u64,
    /// Links of the archive left out, or that a new archive has not.
    pub links: u64,
    /// The names of the first of them.
    pub links_named: Vec<String>,
    /// Items left where they were, their name being taken: « Ignorer », or the rule.
    pub skipped: u64,
    /// Files copied to a disk that cannot keep the extra data they have
    /// ([`streams_not_copied`](super::messages::streams_not_copied)).
    pub no_streams: Option<String>,
    /// The temporary copy to open ([`Work::OpenMember`]).
    pub copy: Option<PathBuf>,
    /// Refused: what it would open is a program, by Windows' own word.
    pub program: bool,
    /// A resume that did not happen ([`Work::Resume`]): its journal stays, and the cut copy is
    /// offered again.
    pub cut_kept: bool,
    /// A copy to or from a server: each file was compared with its source by a hash (SFTP's
    /// `check-file`), and the card says « vérifié »; otherwise by its size, and it says « copié ».
    pub verified: bool,
    /// The sources a move copied and left on a server that cannot delete on condition
    /// (decision 13): the card offers to delete them.
    pub kept_sources: Vec<PathBuf>,
    /// The old files a replacement on a server put aside (`.<nom>.hold-<copie>-ancien`), never
    /// deleted without the person: the card offers to.
    pub kept_old: Vec<PathBuf>,
    /// The files sent again from their start after a cut (« repris depuis le début »).
    pub restarted: u64,
    /// What a deletion on a server found already gone: also in `failed`, as before; the
    /// deletions of what a copy kept there take them as done (PR 8b3).
    pub absent: Vec<PathBuf>,
    /// How a send back of an edition ended ([`Work::SendBack`]).
    pub send_back: Option<SendBackEnd>,
}

/// How a send back ([`Work::SendBack`]) ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendBackEnd {
    /// The copy is as it last went, or as received: nothing to send.
    Nothing,
    /// It went, to `to` (`<sftp c1>/…`; another name after « Garder les deux »).
    Sent {
        /// Where it went.
        to: PathBuf,
    },
    /// Nothing went: asked first (« Renvoyer nginx.conf → vps-prod »), the person answered
    /// « Annuler ». The journal says « à renvoyer »; the next save asks again.
    Declined,
}

/// Why a send back asks before it goes ([`Work::SendBack`]), and waits for the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SendBackQuestion {
    /// « nginx.conf a changé sur vps-prod depuis que vous l'avez ouvert. »
    Changed,
    /// « Hold ne peut pas savoir si nginx.conf a changé sur vps-prod. »: more than 16 MB, and no
    /// hash from the server.
    CannotKnow,
}

/// What a test of an archive ([`Work::Check`]) read: without an error it is a proof only of what it
/// could compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tested {
    /// The files read, damaged or not.
    pub files: u64,
    /// The format of one keeps no checksum.
    pub unverified: bool,
    /// One does not say where it ends.
    pub open_ended: bool,
    /// How many links and unsafe names were not read.
    pub unread: u64,
}

/// What an operation left out without an error, for who would take it for whole.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftOut {
    /// Links that are not in the archive made, or that did not come out of one.
    pub links: u64,
    /// The names of the first of them.
    pub links_named: Vec<String>,
    /// Items skipped, their name being taken.
    pub skipped: u64,
    /// Files copied without the extra data they have, in a sentence.
    #[serde(default)]
    pub no_streams: Option<String>,
}

impl From<&Outcome> for LeftOut {
    fn from(outcome: &Outcome) -> Self {
        Self {
            links: outcome.links,
            links_named: outcome.links_named.clone(),
            skipped: outcome.skipped,
            no_streams: outcome.no_streams.clone(),
        }
    }
}

/// Where an operation stands, as the engine reports it while it runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    /// The plan is being made: nothing counted yet.
    pub planning: bool,
    /// Bytes done.
    pub bytes: u64,
    /// Bytes in all.
    pub total_bytes: u64,
    /// Items done (a deletion counts these).
    pub items: u64,
    /// Items in all.
    pub total_items: u64,
    /// The copies are being read back and compared (`copies.verify`): how far, 0 to 1000.
    pub verifying: Option<u16>,
}

impl Progress {
    /// Done, from 0 to 1: by bytes when there are some, else by items.
    pub fn fraction(&self) -> f64 {
        if self.total_bytes > 0 {
            (self.bytes as f64 / self.total_bytes as f64).min(1.0)
        } else if self.total_items > 0 {
            (self.items as f64 / self.total_items as f64).min(1.0)
        } else {
            0.0
        }
    }
}
