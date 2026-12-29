//! What an operation writes, moves or renames, compared with the items that wait to be deleted for
//! good ([`Work::touched`]): the person allowed those as they were shown, and nothing an agent does
//! meanwhile may put something else in them or take them away.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::request::{Mode, Source, Step, Work};
use crate::path;

/// The places an operation touches, by what it does there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Touched {
    /// Written in, or made: they matter in an item, or as an item.
    pub written: Vec<PathBuf>,
    /// Moved, renamed or made over: what they hold goes with them.
    pub moved: Vec<PathBuf>,
    /// Folders where something is made under a name not known yet.
    pub filled: Vec<PathBuf>,
}

/// The items waited for, to look places up among them.
pub struct Awaited<'a> {
    items: HashMap<String, &'a PathBuf>,
    /// The folders above them.
    above: HashMap<String, &'a PathBuf>,
    /// The folder of each.
    folders: HashMap<String, &'a PathBuf>,
}

impl<'a> Awaited<'a> {
    /// These items.
    pub fn new(items: impl IntoIterator<Item = &'a PathBuf>) -> Self {
        let mut all = Self {
            items: HashMap::new(),
            above: HashMap::new(),
            folders: HashMap::new(),
        };
        for item in items {
            all.items.insert(path::key(item), item);
            let mut up = path::parent(item);
            if let Some(folder) = &up {
                all.folders.insert(path::key(folder), item);
            }
            while let Some(folder) = up {
                if all.above.insert(path::key(&folder), item).is_some() {
                    break;
                }
                up = path::parent(&folder);
            }
        }
        all
    }
}

impl Touched {
    /// The items it moves, or makes by their name.
    pub fn moved(&self) -> &[PathBuf] {
        &self.moved
    }

    /// The first of the items `awaited` that is touched.
    pub fn hits<'a>(&self, awaited: &Awaited<'a>) -> Option<&'a PathBuf> {
        if awaited.items.is_empty() {
            return None;
        }
        // (thousands of files are in the same few folders)
        let mut seen = HashSet::new();
        for place in self.written.iter().chain(&self.moved) {
            let mut at = Some(place.clone());
            while let Some(p) = at {
                let key = path::key(&p);
                if let Some(item) = awaited.items.get(&key) {
                    return Some(item);
                }
                at = path::parent(&p);
                if !seen.insert(key) {
                    break;
                }
            }
        }
        let find = |places: &[PathBuf], among: &HashMap<String, &'a PathBuf>| {
            (places.iter()).find_map(|p| among.get(&path::key(p)).copied())
        };
        find(&self.moved, &awaited.above).or_else(|| find(&self.filled, &awaited.folders))
    }

    /// The same places, each where `real` says it really is, but for those that are there already.
    /// `real` is told whether to go through the place too when it is a link: what is written in it is
    /// where it leads, but it is the link that is moved.
    #[must_use]
    pub fn elsewhere(&self, mut real: impl FnMut(&Path, bool) -> PathBuf) -> Self {
        let mut map = |places: &[PathBuf], through: bool| {
            (places.iter())
                .filter_map(|p| Some(real(p, through)).filter(|r| !path::same(r, p)))
                .collect()
        };
        Self {
            written: map(&self.written, true),
            moved: map(&self.moved, false),
            filled: map(&self.filled, true),
        }
    }

    fn step(&mut self, step: &Step) {
        match step {
            Step::Recycle(path, _)
            | Step::RecycleCopy { path, .. }
            | Step::RecycleMade { path, .. } => self.moved.push(path.clone()),
            Step::Restore { to, .. } => self.moved.push(to.clone()),
            Step::Move { from, to, .. } | Step::Rename { from, to, .. } => {
                self.moved.extend([from.clone(), to.clone()]);
            }
            Step::RenameAll { dir, names, .. } => self.moved.extend(renamed(dir, names)),
        }
    }
}

/// The paths of `names`' old and new names in `dir`.
fn renamed<'a>(dir: &'a Path, names: &'a [(String, String)]) -> impl Iterator<Item = PathBuf> + 'a {
    (names.iter()).flat_map(move |(from, to)| [path::join(dir, from), path::join(dir, to)])
}

impl Work {
    /// What it writes, moves or renames. What it only reads is not there, nor what a deletion takes.
    pub fn touched(&self) -> Touched {
        let mut t = Touched::default();
        let paths = |s: &[Source]| s.iter().map(|s| s.path.clone()).collect::<Vec<_>>();
        match self {
            Work::Transfer {
                mode,
                sources,
                dest,
                flat: Some(from),
                ..
            } => {
                t.written.push(dest.clone());
                for s in sources {
                    t.moved
                        .push(path::join(&from.folder(dest, &s.path), &s.name));
                }
                if *mode == Mode::Move {
                    t.moved.extend(paths(sources));
                }
            }
            Work::Transfer {
                mode,
                sources,
                dest,
                ..
            }
            | Work::Resume {
                mode,
                sources,
                dest,
                ..
            } => {
                t.written.push(dest.clone());
                t.moved = sources.iter().map(|s| path::join(dest, &s.name)).collect();
                if *mode == Mode::Move {
                    t.moved.extend(paths(sources));
                }
            }
            Work::Duplicate { sources, .. } => {
                t.written = sources
                    .iter()
                    .filter_map(|s| path::parent(&s.path))
                    .collect();
            }
            Work::Recycle { sources } => t.moved = paths(sources),
            Work::Sync { copies, bin, .. } => {
                let mut into = HashSet::new();
                for c in copies {
                    if into.insert(path::key(&c.dest)) {
                        t.written.push(c.dest.clone());
                    }
                    t.moved.push(path::join(&c.dest, &c.source.name));
                }
                t.moved.extend(bin.iter().map(|(s, _)| s.path.clone()));
            }
            Work::Rename { from, to } => t.moved = vec![from.clone(), to.clone()],
            Work::MultiRename { dir, names } => t.moved = renamed(dir, names).collect(),
            Work::NewFolder { path } | Work::NewFile { path } => t.written.push(path.clone()),
            // (its name may become `nom (2).ext`: something is made in the folder)
            Work::Paste { path, .. } => {
                if let Some(dir) = path::parent(path) {
                    t.written.push(dir.clone());
                    t.filled.push(dir);
                }
            }
            Work::CreateLinks { dest, links, .. } => {
                t.written = links
                    .iter()
                    .map(|(_, name)| path::join(dest, name))
                    .collect();
            }
            Work::Extract { members, dest, .. } => {
                t.written.push(dest.clone());
                t.moved = members.iter().map(|m| path::join(dest, m.name())).collect();
            }
            Work::Unpack { dest, .. } => {
                t.written.push(dest.clone());
                t.filled.push(dest.clone());
            }
            Work::Compress {
                sources,
                dest,
                delete_after,
                ..
            } => {
                t.written.push(dest.clone());
                if *delete_after {
                    t.moved = paths(sources);
                }
            }
            // (put in its place at once: the archive is a file written)
            Work::EditArchive { archive, .. } => t.written.push(archive.clone()),
            Work::Steps(steps) => steps.iter().for_each(|s| t.step(s)),
            Work::Delete { .. }
            | Work::OpenMember { .. }
            | Work::Receive { .. }
            | Work::ReceiveToEdit { .. }
            | Work::Check { .. } => {}
            // (the file on the server, written again)
            Work::SendBack { file, .. } => t.written.push(file.clone()),
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::OnConflict;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn hit(work: &Work, items: &[&str]) -> bool {
        let items: Vec<PathBuf> = items.iter().map(|s| p(s)).collect();
        work.touched().hits(&Awaited::new(&items)).is_some()
    }

    fn transfer(mode: Mode, from: &str, dest: &str) -> Work {
        let from = p(from);
        let name = path::file_name(&from).unwrap().to_string();
        Work::Transfer {
            mode,
            sources: vec![Source::new(&path::parent(&from).unwrap(), &name, true)],
            dest: p(dest),
            folder: true,
            on_conflict: OnConflict::Ask,
            answers: Vec::new(),
            asked: Vec::new(),
            flat: None,
        }
    }

    #[test]
    fn writing_in_an_item_touches_it_and_beside_it_does_not() {
        let items = [r"D:\F\2019", r"D:\F\a.pdf"];
        let copy = |from, dest| transfer(Mode::Copy, from, dest);
        assert!(hit(&copy(r"C:\x\b", r"d:\f\2019"), &items), "without case");
        assert!(hit(&copy(r"C:\x\b", r"D:\F\2019\sous"), &items));
        assert!(!hit(&copy(r"C:\x\b", r"D:\F"), &items), "beside");
        assert!(!hit(&copy(r"C:\x\b", r"D:\F\2019 bis"), &items));
        assert!(hit(&copy(r"C:\x\2019", r"D:\F"), &items), "over it");
        assert!(
            hit(&copy(r"C:\x\F", r"D:\"), &items),
            "mixed with its folder"
        );
        assert!(!hit(&copy(r"D:\F\2019", r"C:\x"), &items), "only read");
        assert!(!hit(&copy(r"C:\x\b", r"D:\F"), &[]));
    }

    #[test]
    fn moving_an_item_what_is_in_it_or_what_holds_it_touches_it() {
        let items = [r"D:\F\2019"];
        for from in [r"D:\F\2019", r"D:\F\2019\a", r"D:\F"] {
            assert!(hit(&transfer(Mode::Move, from, r"E:\y"), &items), "{from}");
        }
        assert!(!hit(&transfer(Mode::Move, r"D:\F\b", r"E:\y"), &items));
        let rename = |from, to| Work::Rename {
            from: p(from),
            to: p(to),
        };
        assert!(hit(&rename(r"D:\F\2019", r"D:\F\x"), &items));
        assert!(hit(&rename(r"D:\F", r"D:\G"), &items));
        assert!(hit(&rename(r"D:\F\x", r"D:\F\2019"), &items));
        assert!(!hit(&rename(r"D:\F\x", r"D:\F\y"), &items));
        let recycle = Work::Recycle {
            sources: vec![Source::new(Path::new(r"D:\F"), "2019", true)],
        };
        assert!(hit(&recycle, &items));
    }

    #[test]
    fn what_is_made_in_an_item_touches_it() {
        let items = [r"D:\F\2019"];
        let folder = |path| Work::NewFolder { path: p(path) };
        assert!(hit(&folder(r"D:\F\2019\neuf\encore"), &items));
        assert!(!hit(&folder(r"D:\F\neuf"), &items));
        let duplicate = |up: &str| Work::Duplicate {
            sources: vec![Source::new(Path::new(up), "a", false)],
            name: None,
        };
        assert!(hit(&duplicate(r"D:\F\2019"), &items));
        assert!(!hit(&duplicate(r"D:\F"), &items));
        // (the folder an archive makes is not known before it is read)
        let unpack = |dest| Work::Unpack {
            archives: vec![p(r"C:\a.zip")],
            dest: p(dest),
            on_conflict: OnConflict::Ask,
            answers: Vec::new(),
            asked: Vec::new(),
        };
        assert!(hit(&unpack(r"D:\F\2019\sous"), &items));
        assert!(hit(&unpack(r"D:\F"), &items));
        assert!(!hit(&unpack(r"D:\"), &items));
        let undo = Work::Steps(vec![Step::Restore {
            bin: p(r"D:\$RECYCLE.BIN\x"),
            to: p(r"D:\F\2019\a"),
        }]);
        assert!(hit(&undo, &items));
    }

    #[test]
    fn a_place_reached_another_way_is_looked_up_where_it_is() {
        let given = transfer(Mode::Copy, r"C:\x\b", r"L:\lien").touched();
        let real = given.elsewhere(|p, through| {
            assert!(through || p.ends_with("b") || p.to_string_lossy().ends_with(r"\b"));
            p.to_string_lossy().replace(r"L:\lien", r"D:\F\2019").into()
        });
        assert_eq!(real.written, [p(r"D:\F\2019")]);
        let items = [p(r"D:\F\2019")];
        assert!(given.hits(&Awaited::new(&items)).is_none());
        assert!(real.hits(&Awaited::new(&items)).is_some());
        assert_eq!(given.elsewhere(|p, _| p.to_path_buf()), Touched::default());
    }
}
