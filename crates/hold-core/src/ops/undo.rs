//! Undo and redo (Ctrl Z, Ctrl Y; spec, « Annuler et rétablir »). An operation done is kept
//! with what it did ([`Done`], in order); its undo is built on that alone, and never deletes
//! for good: what it takes away goes to the recycle bin. Redoing does the operation again as
//! it was asked, its conflict answers given again. 100 operations, in memory.
//!
//! Hold writes this itself: rustyfiles' undo lives in its app, not copied (spec, « Ce que le
//! lot reprend de rustyfiles »).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::request::{Done, Made, Outcome, Stamp, Step, Work};
use crate::path;

/// How many operations the history keeps.
pub const MAX_UNDO: usize = 100;

/// An operation done, as the history keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    /// What was asked: done again by a redo.
    pub work: Work,
    /// Its card's title, for its undo's (`Annuler : …`).
    pub title: String,
    /// What it did, in order.
    pub done: Vec<Done>,
    /// What it left at each result ([`Outcome::seen`](super::Outcome::seen)).
    pub seen: Vec<(PathBuf, Stamp)>,
    /// Its place in the list it is on, or was taken from: the history sets it.
    pub order: u64,
}

/// The steps that undo `done`: the last thing done is undone first. A copy goes to the
/// recycle bin before the file it replaced comes back from there. Each step carries what
/// the operation left (`seen`): an item changed since is left alone.
pub fn inverse(done: &[Done], seen: &[(PathBuf, Stamp)]) -> Vec<Step> {
    // (the last one counts; an extraction can leave a great many. A place taken twice, the second
    // file replacing the first, has a stamp for each: from the last, each thing done there has its
    // own, and those without one the last)
    let mut stamps: HashMap<&Path, Vec<Stamp>> = HashMap::new();
    for (p, s) in seen {
        stamps.entry(p.as_path()).or_default().push(*s);
    }
    let last: HashMap<&Path, Stamp> = (stamps.iter())
        .filter_map(|(p, its)| its.last().map(|s| (*p, *s)))
        .collect();
    let stamps = std::cell::RefCell::new(stamps);
    let at = |p: &Path| {
        let own = stamps.borrow_mut().get_mut(p).and_then(Vec::pop);
        own.or_else(|| last.get(p).copied())
    };
    done.iter()
        .rev()
        .map(|d| match d {
            Done::Copied {
                to: path,
                made: Some(made),
                ..
            }
            | Done::Unpacked { path, made } => Step::RecycleMade {
                path: path.clone(),
                seen: at(path),
                made: made.clone(),
            },
            Done::Copied { to, .. } => Step::Recycle(to.clone(), at(to)),
            Done::Stayed { from, to } => Step::RecycleCopy {
                path: to.clone(),
                seen: at(to),
                original: from.clone(),
            },
            Done::Moved { from, to } => Step::Move {
                from: to.clone(),
                to: from.clone(),
                seen: at(to),
            },
            Done::Renamed { from, to } => Step::Rename {
                from: to.clone(),
                to: from.clone(),
                seen: at(to),
            },
            Done::RenamedAll { dir, names } => Step::RenameAll {
                dir: dir.clone(),
                names: (names.iter())
                    .map(|(f, t)| (t.clone(), f.clone()))
                    .collect(),
                seen: (names.iter())
                    .map(|(_, t)| at(&path::join(dir, t)))
                    .collect(),
            },
            Done::Binned { from, bin } => Step::Restore {
                bin: bin.clone(),
                to: from.clone(),
            },
            Done::Restored { to, .. } => Step::Recycle(to.clone(), at(to)),
            Done::Created { path } => Step::Recycle(path.clone(), at(path)),
        })
        .collect()
}

/// What an undo left to do of an operation: [`left_to_undo`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Left {
    /// What another undo can still bring back, each thing where it is now.
    pub done: Vec<Done>,
    /// What is known of it there.
    pub seen: Vec<(PathBuf, Stamp)>,
    /// Something else is not back and cannot be any more: the operation will never be wholly
    /// undone.
    pub lost: bool,
}

/// Paths looked up as Windows compares them.
#[derive(Default)]
struct Paths(HashSet<String>);

impl Paths {
    fn add(&mut self, path: &Path) {
        self.0.insert(path::key(path));
    }

    /// Whether `path` is one of them, or in one of them.
    fn hold(&self, path: &Path) -> bool {
        !self.0.is_empty() && with_parents(path).any(|p| self.0.contains(&path::key(&p)))
    }
}

/// `path` and the folders above it.
fn with_parents(path: &Path) -> impl Iterator<Item = PathBuf> {
    std::iter::successors(Some(path.to_path_buf()), |p| {
        path::parent(p).filter(|up| up != p)
    })
}

/// What an undo did, to tell what it left.
struct Undone<'a> {
    /// What it sent to the bin.
    binned: Paths,
    /// Where it took items from, and where they are since.
    gone: HashMap<String, Cow<'a, Path>>,
    left: Paths,
    /// Where each item it took out of the bin is, by its place there.
    restored: HashMap<String, &'a Path>,
    /// Where it put something back, and the folders that hold it: all that is there is no longer
    /// the operation's.
    placed: Paths,
    around: Paths,
    /// What it left at each.
    seen: HashMap<String, Stamp>,
}

impl<'a> Undone<'a> {
    fn of(undo: &'a Outcome) -> Self {
        let mut all = Self {
            binned: Paths::default(),
            gone: HashMap::new(),
            left: Paths::default(),
            restored: HashMap::new(),
            placed: Paths::default(),
            around: Paths::default(),
            seen: (undo.seen.iter())
                .map(|(p, stamp)| (path::key(p), *stamp))
                .collect(),
        };
        for d in &undo.done {
            let to = match d {
                Done::Binned { from, .. } => {
                    all.binned.add(from);
                    continue;
                }
                Done::Moved { from, to } | Done::Renamed { from, to } => {
                    all.gone
                        .insert(path::key(from), Cow::Borrowed(to.as_path()));
                    all.left.add(from);
                    to
                }
                Done::RenamedAll { dir, names } => {
                    for (from, to) in names {
                        let (from, to) = (path::join(dir, from), path::join(dir, to));
                        all.left.add(&from);
                        all.placed.add(&to);
                        all.gone.insert(path::key(&from), Cow::Owned(to));
                    }
                    for folder in with_parents(dir) {
                        all.around.add(&folder);
                    }
                    continue;
                }
                Done::Restored { bin, to } => {
                    all.restored.insert(path::key(bin), to);
                    to
                }
                // (no step of an undo copies or creates)
                Done::Copied { .. }
                | Done::Stayed { .. }
                | Done::Created { .. }
                | Done::Unpacked { .. } => continue,
            };
            all.placed.add(to);
            for folder in with_parents(to).skip(1) {
                all.around.add(&folder);
            }
        }
        all
    }
}

/// What became of one thing done.
enum Fate {
    Undone,
    /// Another undo can bring it back: as it was done, or as it is now.
    Left(Done),
    /// Nothing can be done of it without risk for something else.
    Lost,
}

/// What is left to undo of `done`, which left `seen`, once its undo ended with `undo`. A thing is
/// undone only if it is back where it was: one that stopped on its way is followed to where it is.
/// Where the undo put something back, nothing is left to do: what is there now is not what the
/// operation made. Nor is it where nothing says what the operation had left (it was gone by its
/// end): what is there came since.
pub fn left_to_undo(done: &[Done], seen: &[(PathBuf, Stamp)], undo: &Outcome) -> Left {
    let mut left = Left {
        done: Vec::new(),
        seen: seen.to_vec(),
        lost: false,
    };
    let stopped = undo.fatal.is_some() || undo.cancelled;
    if stopped && undo.done.is_empty() && undo.failed.is_empty() && undo.changed == 0 {
        // (it did not begin)
        left.done = done.to_vec();
        return left;
    }
    let undone = Undone::of(undo);
    let known: HashSet<&Path> = seen.iter().map(|(p, _)| p.as_path()).collect();
    // what is still at `path`, where the operation left it
    let still = |d: &Done, path: &Path| {
        if !known.contains(path) || undone.left.hold(path) || undone.placed.hold(path) {
            return Fate::Lost;
        }
        if !undone.around.0.contains(&path::key(path)) {
            return Fate::Left(d.clone());
        }
        // (only what it made there goes: not what the undo put back beside it)
        let ours = |made: &Made| {
            (made.iter())
                .filter(|(rel, _)| {
                    let at = path::join(path, &rel.to_string_lossy());
                    !undone.placed.hold(&at)
                })
                .cloned()
                .collect()
        };
        match d {
            Done::Unpacked { path, made } => Fate::Left(Done::Unpacked {
                path: path.clone(),
                made: ours(made),
            }),
            Done::Copied {
                from,
                to,
                made: Some(made),
            } => Fate::Left(Done::Copied {
                from: from.clone(),
                to: to.clone(),
                made: Some(ours(made)),
            }),
            _ => Fate::Lost,
        }
    };
    for d in done {
        let fate = match d {
            Done::Moved { from, to } | Done::Renamed { from, to } => {
                match undone.gone.get(&path::key(to)) {
                    Some(now) if path::same(now, from) => Fate::Undone,
                    Some(now) => match undone.seen.get(&path::key(now)) {
                        Some(stamp) => {
                            left.seen.push((now.to_path_buf(), *stamp));
                            Fate::Left(Done::Moved {
                                from: from.clone(),
                                to: now.to_path_buf(),
                            })
                        }
                        None => Fate::Lost,
                    },
                    None if undone.binned.hold(to) => Fate::Lost,
                    None => still(d, to),
                }
            }
            // (all or nothing: what the undo did not bring back stays together, if all of it is
            // still where the operation left it)
            Done::RenamedAll { dir, names } => {
                let back = |(from, to): &&(String, String)| {
                    (undone.gone.get(&path::key(&path::join(dir, to))))
                        .is_some_and(|now| path::same(now, &path::join(dir, from)))
                };
                let rest: Vec<(String, String)> =
                    names.iter().filter(|n| !back(n)).cloned().collect();
                let here = |(_, to): &(String, String)| {
                    let to = path::join(dir, to);
                    !undone.gone.contains_key(&path::key(&to))
                        && !undone.binned.hold(&to)
                        && matches!(still(d, &to), Fate::Left(_))
                };
                match rest.is_empty() {
                    true => Fate::Undone,
                    false if rest.iter().all(here) => Fate::Left(Done::RenamedAll {
                        dir: dir.clone(),
                        names: rest,
                    }),
                    false => Fate::Lost,
                }
            }
            Done::Copied { to: path, .. }
            | Done::Stayed { to: path, .. }
            | Done::Restored { to: path, .. }
            | Done::Created { path }
            | Done::Unpacked { path, .. } => match undone.binned.hold(path) {
                true => Fate::Undone,
                false => still(d, path),
            },
            Done::Binned { from, bin } => match undone.restored.get(&path::key(bin)) {
                Some(now) if path::same(now, from) => Fate::Undone,
                Some(_) => Fate::Lost,
                // (never put over what took its place)
                None => Fate::Left(d.clone()),
            },
        };
        match fate {
            Fate::Undone => {}
            Fate::Left(d) => left.done.push(d),
            Fate::Lost => left.lost = true,
        }
    }
    left
}

/// What the operations of the session can undo and redo.
#[derive(Debug, Clone, Default)]
pub struct History {
    undo: Vec<Record>,
    /// What an undo undid: done again by Ctrl Y.
    redo: Vec<Record>,
    /// How many times what could be redone was forgotten.
    forgotten: u64,
    /// The place of the last record that came on a list: each new one comes after all the others.
    last: u64,
}

/// Puts `record` on `list` at its place, the oldest going when there are too many.
fn place(list: &mut Vec<Record>, record: Record) {
    let at = list.partition_point(|r| r.order < record.order);
    list.insert(at, record);
    if list.len() > MAX_UNDO {
        list.remove(0);
    }
}

impl History {
    /// A new operation starts: what could be redone is forgotten.
    pub fn new_op(&mut self) {
        self.redo.clear();
        self.forgotten += 1;
    }

    /// An operation is done: it can be undone. Nothing is kept for one that did nothing.
    pub fn push(&mut self, mut record: Record) {
        if record.done.is_empty() {
            return;
        }
        self.last += 1;
        record.order = self.last;
        place(&mut self.undo, record);
    }

    /// The last operation to undo, taken off the history.
    pub fn take_undo(&mut self) -> Option<Record> {
        self.undo.pop()
    }

    /// The undo of `record` did nothing: it can be asked again, at the place it had, whatever was
    /// done or given back since.
    pub fn give_back_undo(&mut self, record: Record) {
        place(&mut self.undo, record);
    }

    /// An undo of `record` is done: it can be redone.
    pub fn push_redo(&mut self, mut record: Record) {
        self.last += 1;
        record.order = self.last;
        place(&mut self.redo, record);
    }

    /// The last operation undone, to do again, taken off; with what
    /// [`give_back_redo`](Self::give_back_redo) asks for.
    pub fn take_redo(&mut self) -> Option<(Record, u64)> {
        self.redo.pop().map(|record| (record, self.forgotten))
    }

    /// The redo of `record` did nothing: it can be asked again, at the place it had, unless what
    /// could be redone was forgotten since it was taken.
    pub fn give_back_redo(&mut self, record: Record, taken: u64) {
        if taken == self.forgotten {
            place(&mut self.redo, record);
        }
    }

    /// Whether Ctrl Z does something.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether Ctrl Y does something.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// How many operations can be undone.
    pub fn len(&self) -> usize {
        self.undo.len()
    }

    /// Whether nothing can be undone.
    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn inv(done: &[Done]) -> Vec<Step> {
        inverse(done, &[])
    }

    fn record(done: Vec<Done>) -> Record {
        Record {
            seen: Vec::new(),
            work: Work::Steps(Vec::new()),
            title: "x".into(),
            done,
            order: 0,
        }
    }

    #[test]
    fn undo_redo_each_kind() {
        // rename: the old name back
        assert_eq!(
            inv(&[Done::Renamed {
                from: p(r"D:\a.txt"),
                to: p(r"D:\b.txt")
            }]),
            [Step::Rename {
                from: p(r"D:\b.txt"),
                to: p(r"D:\a.txt"),
                seen: None
            }]
        );
        // a new folder, a new file: to the bin
        assert_eq!(
            inv(&[Done::Created {
                path: p(r"D:\neuf")
            }]),
            [Step::Recycle(p(r"D:\neuf"), None)]
        );
        // a copy that replaced a file: the copy to the bin, then the old file back
        assert_eq!(
            inv(&[
                Done::Binned {
                    from: p(r"E:\r.pdf"),
                    bin: p(r"E:\$Recycle.Bin\S\$R1.pdf")
                },
                Done::Copied {
                    from: p(r"D:\r.pdf"),
                    to: p(r"E:\r.pdf"),
                    made: None,
                },
                Done::Copied {
                    from: p(r"D:\s.pdf"),
                    to: p(r"E:\s.pdf"),
                    made: None,
                },
            ]),
            [
                Step::Recycle(p(r"E:\s.pdf"), None),
                Step::Recycle(p(r"E:\r.pdf"), None),
                Step::Restore {
                    bin: p(r"E:\$Recycle.Bin\S\$R1.pdf"),
                    to: p(r"E:\r.pdf")
                },
            ]
        );
        // a move: each back where it was
        assert_eq!(
            inv(&[Done::Moved {
                from: p(r"D:\a"),
                to: p(r"E:\a")
            }]),
            [Step::Move {
                from: p(r"E:\a"),
                to: p(r"D:\a"),
                seen: None
            }]
        );
        // the bin: back from it
        assert_eq!(
            inv(&[Done::Binned {
                from: p(r"D:\a"),
                bin: p(r"D:\$R")
            }]),
            [Step::Restore {
                bin: p(r"D:\$R"),
                to: p(r"D:\a")
            }]
        );
        // an undo that restored: the redo of an undo of an undo sends it back
        assert_eq!(
            inv(&[Done::Restored {
                bin: p(r"D:\$R"),
                to: p(r"D:\a")
            }]),
            [Step::Recycle(p(r"D:\a"), None)]
        );
    }

    /// The copy of what a move left where it was goes only while its original is there.
    /// Two files of a flat view to one place, the second replacing the first: each is known by its
    /// own stamp, or the first would stay there as « changed ».
    #[test]
    fn a_place_taken_twice_is_undone_with_the_stamp_of_each() {
        let stamp = |size| Stamp {
            dir: false,
            size,
            modified_ms: 1,
            id: None,
        };
        let moved = |from: &str| Done::Moved {
            from: p(from),
            to: p(r"E:\x.txt"),
        };
        let done = [moved(r"D:\a\x.txt"), moved(r"D:\c\x.txt")];
        let seen = [(p(r"E:\x.txt"), stamp(1)), (p(r"E:\x.txt"), stamp(2))];
        let sizes = |seen: &[(PathBuf, Stamp)]| {
            (inverse(&done, seen).iter())
                .map(|s| match s {
                    Step::Move { seen, .. } => seen.map(|s| s.size),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(sizes(&seen), [Some(2), Some(1)]);
        assert_eq!(sizes(&seen[1..]), [Some(2), Some(2)]);
    }

    #[test]
    fn a_copy_whose_original_stayed_knows_it() {
        let done = [Done::Stayed {
            from: p(r"D:\d\a.txt"),
            to: p(r"E:\d\a.txt"),
        }];
        assert_eq!(
            inv(&done),
            [Step::RecycleCopy {
                path: p(r"E:\d\a.txt"),
                seen: None,
                original: p(r"D:\d\a.txt"),
            }]
        );
    }

    #[test]
    fn undo_never_permanent() {
        // every kind of thing done is undone by a step that keeps it (Step has no deletion)
        let all = [
            Done::Copied {
                from: p("a"),
                to: p("b"),
                made: None,
            },
            Done::Moved {
                from: p("a"),
                to: p("b"),
            },
            Done::Renamed {
                from: p("a"),
                to: p("b"),
            },
            Done::Binned {
                from: p("a"),
                bin: p("b"),
            },
            Done::Restored {
                bin: p("a"),
                to: p("b"),
            },
            Done::Created { path: p("a") },
            Done::Unpacked {
                path: p("a"),
                made: [].into(),
            },
        ];
        for step in inv(&all) {
            assert!(
                matches!(
                    step,
                    Step::Recycle(..)
                        | Step::RecycleMade { .. }
                        | Step::Restore { .. }
                        | Step::Move { .. }
                        | Step::Rename { .. }
                ),
                "{step:?}"
            );
        }
    }

    fn bin(from: &str, bin: &str) -> Done {
        Done::Binned {
            from: p(from),
            bin: p(bin),
        }
    }

    fn copied(to: &str) -> Done {
        Done::Copied {
            from: p(r"D:\from"),
            to: p(to),
            made: None,
        }
    }

    fn moved(from: &str, to: &str) -> Done {
        Done::Moved {
            from: p(from),
            to: p(to),
        }
    }

    fn renamed(from: &str, to: &str) -> Done {
        Done::Renamed {
            from: p(from),
            to: p(to),
        }
    }

    fn restored(bin: &str, to: &str) -> Done {
        Done::Restored {
            bin: p(bin),
            to: p(to),
        }
    }

    fn unpacked(path: &str, made: &[&str]) -> Done {
        let made = made.iter().map(|m| (p(m), stamp(false, 1, 1, None)));
        Done::Unpacked {
            path: p(path),
            made: made.collect(),
        }
    }

    /// What is left of `done` after an undo that did `undo`, every result known; whether it is
    /// whole.
    fn left(done: &[Done], undo: &[Done]) -> (Vec<Done>, bool) {
        let seen: Vec<_> = (done.iter())
            .flat_map(|d| match d {
                Done::Binned { .. } => vec![],
                Done::Copied { to, .. }
                | Done::Stayed { to, .. }
                | Done::Moved { to, .. }
                | Done::Renamed { to, .. }
                | Done::Restored { to, .. } => vec![to.clone()],
                Done::Created { path } | Done::Unpacked { path, .. } => vec![path.clone()],
                Done::RenamedAll { dir, names } => {
                    (names.iter()).map(|(_, to)| path::join(dir, to)).collect()
                }
            })
            .map(|p| (p, stamp(false, 1, 1, None)))
            .collect();
        let undo = Outcome {
            done: undo.to_vec(),
            ..Outcome::default()
        };
        let left = left_to_undo(done, &seen, &undo);
        let whole = left.done.is_empty() && !left.lost;
        (left.done, whole)
    }

    fn all(dir: &str, names: &[(&str, &str)]) -> Done {
        Done::RenamedAll {
            dir: p(dir),
            names: (names.iter())
                .map(|(f, t)| (f.to_string(), t.to_string()))
                .collect(),
        }
    }

    #[test]
    fn a_multi_rename_is_undone_together() {
        let done = [all(r"E:\d", &[("a", "b"), ("b", "a"), ("c", "x")])];
        let seen = [(p(r"E:\d\b"), stamp(false, 1, 1, None))];
        // one step, the names back in the other way, each with what the operation left
        let names = [("b", "a"), ("a", "b"), ("x", "c")];
        assert_eq!(
            inverse(&done, &seen),
            vec![Step::RenameAll {
                dir: p(r"E:\d"),
                names: (names.iter())
                    .map(|(f, t)| (f.to_string(), t.to_string()))
                    .collect(),
                seen: vec![Some(stamp(false, 1, 1, None)), None, None],
            }]
        );
        // undone by its inverse; left whole when the undo did nothing
        assert_eq!(left(&done, &[all(r"E:\d", &names)]), (vec![], true));
        assert_eq!(left(&done, &[]), (done.to_vec(), false));
        // a rollback that failed brought back a part only: the rest stays together
        let part = [renamed(r"E:\d\x", r"E:\d\c")];
        let rest = all(r"E:\d", &[("a", "b"), ("b", "a")]);
        assert_eq!(left(&done, &part), (vec![rest], false));
        // one of them moved since by another undo: the rest can no longer be brought back
        let elsewhere = [moved(r"E:\d\b", r"E:\e\b")];
        assert_eq!(left(&done, &elsewhere), (vec![], false));
    }

    #[test]
    fn what_an_undo_did_not_bring_back_is_left() {
        // a copy that replaced a file, a move, a rename, a folder made
        let done = [
            bin(r"E:\b", r"E:\$1"),
            copied(r"E:\b"),
            moved(r"D:\m", r"E:\n"),
            renamed(r"E:\r", r"E:\s"),
            unpacked(r"E:\u", &["x"]),
        ];
        assert_eq!(left(&done, &[]), (done.to_vec(), false));
        // the copy gone, the file it replaced not back; a file of the folder gone, not the folder
        let some = [
            bin(r"E:\b", r"E:\$2"),
            moved(r"E:\n", r"D:\m"),
            bin(r"E:\u\x", r"E:\$3"),
        ];
        let rest = vec![done[0].clone(), done[3].clone(), done[4].clone()];
        assert_eq!(left(&done, &some), (rest, false));
        // all of it, in the case Windows gives
        let all = [
            bin(r"e:\U", r"E:\$4"),
            renamed(r"E:\S", r"E:\R"),
            moved(r"E:\N", r"D:\M"),
            bin(r"E:\B", r"E:\$2"),
            restored(r"E:\$1", r"E:\B"),
        ];
        assert_eq!(left(&done, &all), (vec![], true));
    }

    #[test]
    fn an_undo_that_did_not_begin_leaves_all() {
        let done = [copied(r"E:\b")];
        let undo = Outcome {
            cancelled: true,
            ..Outcome::default()
        };
        let all = left_to_undo(&done, &[], &undo);
        assert_eq!((all.done.as_slice(), all.lost), (&done[..], false));
        // begun, nothing says what was at `E:\b`: what comes there since is not the copy
        let undo = Outcome {
            changed: 1,
            ..Outcome::default()
        };
        let rest = left_to_undo(&done, &[], &undo);
        assert_eq!((rest.done, rest.lost), (vec![], true));
    }

    /// The folders around what an undo put back, and what is in it.
    #[test]
    fn nothing_around_what_is_back_is_taken_away() {
        let none = (vec![], false);
        // a folder of the operation holds it
        let old = r"E:\d\old";
        let back = [restored(r"E:\$1", old)];
        for d in [
            copied(r"E:\d"),
            moved(r"D:\d", r"E:\d"),
            Done::Created { path: p(r"E:\D") },
        ] {
            let done = [bin(old, r"E:\$1"), d];
            assert_eq!(left(&done, &back), none, "{done:?}");
        }
        // one made: what it made there goes still, but not what is back, nor what is in that
        let done = [
            bin(old, r"E:\$1"),
            unpacked(r"E:\d", &["new", "Old", r"old\in"]),
        ];
        assert_eq!(
            left(&done, &back),
            (vec![unpacked(r"E:\d", &["new"])], false)
        );
        // a folder is back, where the operation had put files of its own
        let done = [bin(r"E:\d", r"E:\$1"), copied(r"E:\d\f")];
        assert_eq!(left(&done, &[restored(r"E:\$1", r"E:\d")]), none);
        // one beside it is not concerned
        let done = [bin(r"E:\d", r"E:\$1"), copied(r"E:\d2")];
        assert_eq!(
            left(&done, &[restored(r"E:\$1", r"E:\d")]),
            (vec![copied(r"E:\d2")], false)
        );
    }

    /// In a folder the undo took away: a copy went with it to the bin, a move did not go home,
    /// and nothing is where it was.
    #[test]
    fn what_was_in_a_folder_taken_away_is_not_looked_for_there() {
        let gone = [bin(r"E:\d", r"E:\$1")];
        let made = unpacked(r"E:\d", &[]);
        let done = [made.clone(), copied(r"E:\d\f")];
        assert_eq!(left(&done, &gone), (vec![], true));
        let done = [made, moved(r"D:\f", r"E:\d\f")];
        assert_eq!(left(&done, &gone), (vec![], false));
        let done = [moved(r"D:\d", r"E:\d"), copied(r"E:\d\f")];
        assert_eq!(
            left(&done, &[moved(r"E:\d", r"D:\d")]),
            (vec![], false),
            "it is in D:\\d now"
        );
    }

    #[test]
    fn new_op_clears_redo() {
        let mut h = History::default();
        h.push(record(vec![Done::Created { path: p("a") }]));
        let r = h.take_undo().unwrap();
        h.push_redo(r);
        assert!(h.can_redo());
        h.new_op();
        assert!(!h.can_redo());
        assert!(!h.can_undo());
    }

    #[test]
    fn undo_keeps_100() {
        let mut h = History::default();
        for i in 0..150 {
            h.push(record(vec![Done::Created {
                path: p(&format!("{i}")),
            }]));
        }
        assert_eq!(h.len(), MAX_UNDO);
        let last = h.take_undo().unwrap();
        assert_eq!(last.done, [Done::Created { path: p("149") }]);
        let mut oldest = None;
        while let Some(r) = h.take_undo() {
            oldest = Some(r);
        }
        assert_eq!(oldest.unwrap().done, [Done::Created { path: p("50") }]);
    }

    #[test]
    fn nothing_done_is_not_kept() {
        let mut h = History::default();
        h.push(record(Vec::new()));
        assert!(h.is_empty());
        assert!(h.take_undo().is_none());
        assert!(h.take_redo().is_none());
    }

    fn stamp(dir: bool, size: u64, modified_ms: i64, id: Option<u128>) -> Stamp {
        Stamp {
            dir,
            size,
            modified_ms,
            id,
        }
    }

    #[test]
    fn each_step_carries_what_the_operation_left() {
        let (copy, moved) = (stamp(false, 4, 10, Some(1)), stamp(true, 0, 20, Some(2)));
        let steps = inverse(
            &[
                Done::Copied {
                    from: p(r"D:\a.txt"),
                    to: p(r"E:\a.txt"),
                    made: None,
                },
                Done::Moved {
                    from: p(r"D:\d"),
                    to: p(r"E:\d"),
                },
                Done::Created { path: p(r"E:\n") },
            ],
            &[(p(r"E:\a.txt"), copy), (p(r"E:\d"), moved)],
        );
        assert_eq!(
            steps,
            [
                Step::Recycle(p(r"E:\n"), None),
                Step::Move {
                    from: p(r"E:\d"),
                    to: p(r"D:\d"),
                    seen: Some(moved)
                },
                Step::Recycle(p(r"E:\a.txt"), Some(copy)),
            ]
        );
    }

    #[test]
    fn a_folder_unpacked_is_undone_with_what_was_made_in_it() {
        let (root, file) = (stamp(true, 0, 10, Some(1)), stamp(false, 4, 20, Some(2)));
        let made: super::super::Made = [(p("a.txt"), file)].into();
        let steps = inverse(
            &[Done::Unpacked {
                path: p(r"E:\x"),
                made: made.clone(),
            }],
            &[(p(r"E:\x"), root)],
        );
        assert_eq!(
            steps,
            [Step::RecycleMade {
                path: p(r"E:\x"),
                seen: Some(root),
                made
            }]
        );
    }

    #[test]
    fn a_folder_copied_is_undone_as_one_unpacked() {
        let (root, file) = (stamp(true, 0, 10, Some(1)), stamp(false, 4, 20, Some(2)));
        let copied = |made: &[&str]| Done::Copied {
            from: p(r"D:\d"),
            to: p(r"E:\d"),
            made: Some(made.iter().map(|m| (p(m), file)).collect()),
        };
        let done = [copied(&["new", "Old"])];
        let steps = inverse(&done, &[(p(r"E:\d"), root)]);
        let [Step::RecycleMade { path, seen, made }] = steps.as_slice() else {
            panic!("{steps:?}");
        };
        assert_eq!((path, seen), (&p(r"E:\d"), &Some(root)));
        assert_eq!(made.len(), 2);
        // whole in the bin; in part: what is left can still go; not what the undo put back there
        let binned = |path: &str| Done::Binned {
            from: p(path),
            bin: p(r"C:\$R1"),
        };
        assert_eq!(left(&done, &[binned(r"E:\d")]), (vec![], true));
        assert_eq!(left(&done, &[binned(r"E:\d\new")]), (done.to_vec(), false));
        let back = Done::Restored {
            bin: p(r"C:\$R2"),
            to: p(r"E:\d\old"),
        };
        assert_eq!(left(&done, &[back]), (vec![copied(&["new"])], false));
    }

    #[test]
    fn an_item_changed_since_is_not_the_one_stamped() {
        let file = stamp(false, 4, 10, Some(1));
        assert!(file.same_item(&file));
        // written to since, or another file under its name
        assert!(!file.same_item(&stamp(false, 5, 10, Some(1))));
        assert!(!file.same_item(&stamp(false, 4, 11, Some(1))));
        assert!(!file.same_item(&stamp(false, 4, 10, Some(9))));
        assert!(!file.same_item(&stamp(true, 4, 10, Some(1))));
        // no number from this file system: size and time alone
        assert!(file.same_item(&stamp(false, 4, 10, None)));
        // a folder's time changes with what it holds: its number alone counts
        let dir = stamp(true, 0, 10, Some(2));
        assert!(dir.same_item(&stamp(true, 0, 99, Some(2))));
        assert!(!dir.same_item(&stamp(true, 0, 10, Some(3))));
        // for good, nothing in doubt
        assert!(file.surely(&file) && dir.surely(&stamp(true, 0, 99, Some(2))));
        assert!(!file.surely(&stamp(false, 4, 10, None)) && !dir.surely(&stamp(true, 0, 10, None)));
        assert!(!dir.surely(&stamp(true, 0, 10, Some(3))));
        assert!(!file.surely(&stamp(false, 5, 10, Some(1))));
        let (file, dir) = (stamp(false, 4, 10, None), stamp(true, 0, 10, None));
        assert!(file.surely(&file) && !dir.surely(&dir));
        assert!(!dir.surely(&stamp(true, 0, 10, Some(2))));
    }
}
