//! Undo and redo (Ctrl Z, Ctrl Y; spec, « Annuler et rétablir »). An operation done is kept
//! with what it did ([`Done`], in order); its undo is built on that alone, and never deletes
//! for good: what it takes away goes to the recycle bin. Redoing does the operation again as
//! it was asked, its conflict answers given again. 100 operations, in memory.
//!
//! Hold writes this itself: rustyfiles' undo lives in its app, not copied (spec, « Ce que le
//! lot reprend de rustyfiles »).

use super::request::{Done, Step, Work};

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
}

/// The steps that undo `done`: the last thing done is undone first. A copy goes to the
/// recycle bin before the file it replaced comes back from there.
pub fn inverse(done: &[Done]) -> Vec<Step> {
    done.iter()
        .rev()
        .map(|d| match d {
            Done::Copied { to, .. } => Step::Recycle(to.clone()),
            Done::Moved { from, to } => Step::Move {
                from: to.clone(),
                to: from.clone(),
            },
            Done::Renamed { from, to } => Step::Rename {
                from: to.clone(),
                to: from.clone(),
            },
            Done::Binned { from, bin } => Step::Restore {
                bin: bin.clone(),
                to: from.clone(),
            },
            Done::Restored { to, .. } => Step::Recycle(to.clone()),
            Done::Created { path } => Step::Recycle(path.clone()),
        })
        .collect()
}

/// What the operations of the session can undo and redo.
#[derive(Debug, Clone, Default)]
pub struct History {
    undo: Vec<Record>,
    /// What an undo undid: done again by Ctrl Y.
    redo: Vec<Record>,
}

impl History {
    /// A new operation starts: what could be redone is forgotten.
    pub fn new_op(&mut self) {
        self.redo.clear();
    }

    /// An operation is done: it can be undone. Nothing is kept for one that did nothing.
    pub fn push(&mut self, record: Record) {
        if record.done.is_empty() {
            return;
        }
        self.undo.push(record);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
    }

    /// The last operation to undo, taken off the history.
    pub fn take_undo(&mut self) -> Option<Record> {
        self.undo.pop()
    }

    /// An undo of `record` is done: it can be redone.
    pub fn push_redo(&mut self, record: Record) {
        self.redo.push(record);
        if self.redo.len() > MAX_UNDO {
            self.redo.remove(0);
        }
    }

    /// The last operation undone, to do again, taken off.
    pub fn take_redo(&mut self) -> Option<Record> {
        self.redo.pop()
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

    fn record(done: Vec<Done>) -> Record {
        Record {
            work: Work::Steps(Vec::new()),
            title: "x".into(),
            done,
        }
    }

    #[test]
    fn undo_redo_each_kind() {
        // rename: the old name back
        assert_eq!(
            inverse(&[Done::Renamed {
                from: p(r"D:\a.txt"),
                to: p(r"D:\b.txt")
            }]),
            [Step::Rename {
                from: p(r"D:\b.txt"),
                to: p(r"D:\a.txt")
            }]
        );
        // a new folder, a new file: to the bin
        assert_eq!(
            inverse(&[Done::Created {
                path: p(r"D:\neuf")
            }]),
            [Step::Recycle(p(r"D:\neuf"))]
        );
        // a copy that replaced a file: the copy to the bin, then the old file back
        assert_eq!(
            inverse(&[
                Done::Binned {
                    from: p(r"E:\r.pdf"),
                    bin: p(r"E:\$Recycle.Bin\S\$R1.pdf")
                },
                Done::Copied {
                    from: p(r"D:\r.pdf"),
                    to: p(r"E:\r.pdf")
                },
                Done::Copied {
                    from: p(r"D:\s.pdf"),
                    to: p(r"E:\s.pdf")
                },
            ]),
            [
                Step::Recycle(p(r"E:\s.pdf")),
                Step::Recycle(p(r"E:\r.pdf")),
                Step::Restore {
                    bin: p(r"E:\$Recycle.Bin\S\$R1.pdf"),
                    to: p(r"E:\r.pdf")
                },
            ]
        );
        // a move: each back where it was
        assert_eq!(
            inverse(&[Done::Moved {
                from: p(r"D:\a"),
                to: p(r"E:\a")
            }]),
            [Step::Move {
                from: p(r"E:\a"),
                to: p(r"D:\a")
            }]
        );
        // the bin: back from it
        assert_eq!(
            inverse(&[Done::Binned {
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
            inverse(&[Done::Restored {
                bin: p(r"D:\$R"),
                to: p(r"D:\a")
            }]),
            [Step::Recycle(p(r"D:\a"))]
        );
    }

    #[test]
    fn undo_never_permanent() {
        // every kind of thing done is undone by a step that keeps it (Step has no deletion)
        let all = [
            Done::Copied {
                from: p("a"),
                to: p("b"),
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
        ];
        for step in inverse(&all) {
            assert!(
                matches!(
                    step,
                    Step::Recycle(_)
                        | Step::Restore { .. }
                        | Step::Move { .. }
                        | Step::Rename { .. }
                ),
                "{step:?}"
            );
        }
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
}
