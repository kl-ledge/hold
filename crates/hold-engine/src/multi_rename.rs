//! The run of a multi-rename (lot 8): all of it, or nothing. The renames go in the order that
//! lets names be swapped ([`plan`]), through temporary names that nothing in the folder has;
//! when one is refused, what was renamed is put back, the last first. The disk is behind a
//! function, so that it is tested on Linux; Windows' is `windows::ops`.

use std::collections::{HashMap, HashSet};

use hold_core::multi_rename::plan;

/// A multi-rename stopped on its way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stuck<E> {
    /// The name, before, of the entry that could not be renamed.
    pub name: String,
    /// Why.
    pub error: E,
    /// What could not be put back either: each entry's name before and its name now, which
    /// may be a temporary one. Empty: the folder is as it was.
    pub left: Vec<(String, String)>,
}

/// Renames each `(old, new)`, in the same folder: all of them, or none. `taken` says whether a
/// name is in the folder, case ignored (for the temporary names); `rename` renames one entry
/// and never replaces an item.
///
/// # Errors
///
/// The first refusal, and what could not be put back.
pub fn rename_all<E>(
    names: &[(String, String)],
    taken: impl Fn(&str) -> bool,
    mut rename: impl FnMut(&str, &str) -> Result<(), E>,
) -> Result<(), Stuck<E>> {
    let salt = free_salt(names, &taken);
    let steps = plan(names, |i| beside(&names[i].0, &temporary(salt, i)));
    // each name now, and the entry's name before
    let mut before: HashMap<String, String> = (names.iter())
        .map(|(old, _)| (old.clone(), old.clone()))
        .collect();
    let moved = |before: &mut HashMap<String, String>, from: &str, to: &str| {
        if let Some(was) = before.remove(from) {
            before.insert(to.to_string(), was);
        }
    };
    for (i, step) in steps.iter().enumerate() {
        let Err(error) = rename(&step.from, &step.to) else {
            moved(&mut before, &step.from, &step.to);
            continue;
        };
        let name = before.get(&step.from).cloned().unwrap_or_default();
        for back in steps[..i].iter().rev() {
            if rename(&back.to, &back.from).is_ok() {
                moved(&mut before, &back.to, &back.from);
            }
        }
        let mut left: Vec<(String, String)> = (before.into_iter())
            .filter(|(now, was)| now != was)
            .map(|(now, was)| (was, now))
            .collect();
        left.sort();
        return Err(Stuck { name, error, left });
    }
    Ok(())
}

/// `name` in the folder of `old`, which has its subfolder in front in a flat view.
fn beside(old: &str, name: &str) -> String {
    match old.rsplit_once('\\') {
        Some((folder, _)) => format!("{folder}\\{name}"),
        None => name.to_string(),
    }
}

/// A temporary name: `~hold-<salt>-<i>.tmp`.
fn temporary(salt: u32, i: usize) -> String {
    format!("~hold-{salt}-{i}.tmp")
}

/// A salt that gives temporary names nothing in the folder has, nor any name of the batch.
fn free_salt(names: &[(String, String)], taken: &impl Fn(&str) -> bool) -> u32 {
    let ours: HashSet<String> = (names.iter())
        .flat_map(|(a, b)| [a.to_lowercase(), b.to_lowercase()])
        .collect();
    let free = |salt: u32| {
        (0..names.len()).all(|i| {
            let t = beside(&names[i].0, &temporary(salt, i));
            !ours.contains(&t.to_lowercase()) && !taken(&t)
        })
    };
    (std::process::id()..).find(|s| free(*s)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// A folder: its names, and those it refuses to rename (from).
    struct Folder {
        names: RefCell<Vec<String>>,
        refuses: Vec<String>,
        /// Refuses also to put this one back (from).
        refuses_back: Vec<String>,
        renamed: RefCell<Vec<(String, String)>>,
    }

    impl Folder {
        fn new(names: &[&str]) -> Self {
            Folder {
                names: RefCell::new(names.iter().map(|s| s.to_string()).collect()),
                refuses: Vec::new(),
                refuses_back: Vec::new(),
                renamed: RefCell::new(Vec::new()),
            }
        }

        fn has(&self, name: &str) -> bool {
            let name = name.to_lowercase();
            self.names.borrow().iter().any(|n| n.to_lowercase() == name)
        }

        fn rename(&self, from: &str, to: &str) -> Result<(), String> {
            let back = self.renamed.borrow().iter().any(|(_, t)| t == from);
            if self.refuses.iter().any(|r| r == from) && !back {
                return Err(format!("refused {from}"));
            }
            if back && self.refuses_back.iter().any(|r| r == from) {
                return Err(format!("refused back {from}"));
            }
            let case_only = from.to_lowercase() == to.to_lowercase();
            if !self.has(from) || (self.has(to) && !case_only) {
                return Err(format!("{from} → {to}"));
            }
            let mut names = self.names.borrow_mut();
            let at = names.iter().position(|n| n == from).unwrap();
            names[at] = to.to_string();
            self.renamed.borrow_mut().push((from.into(), to.into()));
            Ok(())
        }

        fn sorted(&self) -> Vec<String> {
            let mut names = self.names.borrow().clone();
            names.sort();
            names
        }
    }

    fn pairs(p: &[(&str, &str)]) -> Vec<(String, String)> {
        p.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    fn run(folder: &Folder, names: &[(&str, &str)]) -> Result<(), Stuck<String>> {
        rename_all(&pairs(names), |n| folder.has(n), |a, b| folder.rename(a, b))
    }

    /// The files of a flat view: each stays in its folder, through a temporary name of it.
    #[test]
    fn names_swapped_in_subfolders_go_through_their_own() {
        let disk = Folder::new(&["a\\x", "a\\y", "b\\x"]);
        let names: Vec<(String, String)> = [("a\\x", "a\\y"), ("a\\y", "a\\x"), ("b\\x", "b\\y")]
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .to_vec();
        rename_all(&names, |n| disk.has(n), |a, b| disk.rename(a, b)).unwrap();
        for (from, to) in disk.renamed.borrow().iter() {
            let folder = |n: &str| n.rsplit_once('\\').map(|(f, _)| f.to_string());
            assert!(
                folder(from).is_some() && folder(from) == folder(to),
                "{from} {to}"
            );
        }
        assert!(disk.has("b\\y") && !disk.has("b\\x"));
    }

    #[test]
    fn swaps_and_chains() {
        let folder = Folder::new(&["a", "b", "c", "x"]);
        assert_eq!(run(&folder, &[("a", "b"), ("b", "a"), ("c", "d")]), Ok(()));
        assert_eq!(folder.sorted(), ["a", "b", "d", "x"]);
        // a case-only rename goes direct
        let folder = Folder::new(&["a.txt"]);
        assert_eq!(run(&folder, &[("a.txt", "A.txt")]), Ok(()));
        assert_eq!(folder.sorted(), ["A.txt"]);
    }

    #[test]
    fn temporary_names_are_free() {
        // the folder has the first temporary name already
        let salt = std::process::id();
        let first = temporary(salt, 0);
        let folder = Folder::new(&["a", "b", &first]);
        assert_eq!(run(&folder, &[("a", "b"), ("b", "a")]), Ok(()));
        assert!(folder.has(&first));
        let used: Vec<String> = (folder.renamed.borrow().iter())
            .map(|(_, to)| to.clone())
            .filter(|t| t.starts_with("~hold-"))
            .collect();
        assert!(!used.is_empty() && used.iter().all(|t| *t != first));
    }

    #[test]
    fn a_refusal_puts_all_back() {
        let mut folder = Folder::new(&["a", "b", "c", "d"]);
        folder.refuses = vec!["d".into()];
        let out = run(&folder, &[("a", "b"), ("b", "a"), ("c", "e"), ("d", "f")]);
        assert_eq!(
            out,
            Err(Stuck {
                name: "d".into(),
                error: "refused d".into(),
                left: vec![],
            })
        );
        assert_eq!(folder.sorted(), ["a", "b", "c", "d"]);
    }

    #[test]
    fn what_cannot_be_put_back_is_told() {
        let mut folder = Folder::new(&["a", "b", "c"]);
        folder.refuses = vec!["c".into()];
        folder.refuses_back = vec!["e".into()];
        let out = run(&folder, &[("a", "e"), ("b", "f"), ("c", "g")]);
        assert_eq!(
            out,
            Err(Stuck {
                name: "c".into(),
                error: "refused c".into(),
                left: pairs(&[("a", "e")]),
            })
        );
        assert_eq!(folder.sorted(), ["b", "c", "e"]);
    }
}
