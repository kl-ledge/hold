//! The Git state of a folder's files (lot 8, PR 30, decision 33): what `git status
//! --porcelain=v2 --branch -z` says, read here, and the state each entry of a listed folder
//! shows. Taken from rustyfiles (`rf-win/src/git.rs`, `parse_porcelain_v2`, `reindex`,
//! `state_for_child`), for `status` alone; `hold-engine` runs `git` (its guards, its 3 s).
//!
//! Paths are git's: relative to the repository's root, with `/`. A folder shows the strongest
//! state below it (a conflict, then a change, then a new file); an ignored file does not
//! reach its folders, and every change folds to « modifié » there.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// The state of a file, or of a folder from what it holds. None: clean, or not in the
/// repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileState {
    /// « modifié »
    Modified,
    /// « ajouté » (to the index)
    Added,
    /// « supprimé »
    Deleted,
    /// « renommé »
    Renamed,
    /// « nouveau » (not followed)
    Untracked,
    /// « ignoré »
    Ignored,
    /// « en conflit »
    Conflicted,
}

impl FileState {
    /// Which wins when a folder folds what it holds.
    fn rank(self) -> u8 {
        match self {
            FileState::Conflicted => 4,
            FileState::Modified | FileState::Added | FileState::Deleted | FileState::Renamed => 3,
            FileState::Untracked => 2,
            FileState::Ignored => 1,
        }
    }
}

/// The branch and how far it is from the one it follows: « main · 2 ↑ 1 ↓ ».
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Branch {
    /// The branch's name, or `HEAD (abc1234)` when no branch is checked out.
    pub head: String,
    /// Commits the branch has that the one it follows has not.
    pub ahead: u32,
    /// Commits the one it follows has that the branch has not.
    pub behind: u32,
}

/// A repository's status, as read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Status {
    /// The branch; `None` when git said none.
    pub branch: Option<Branch>,
    /// By path from the root: a new or ignored folder is one entry for all it holds.
    files: HashMap<String, FileState>,
    /// By folder from the root: the state folded from what the folder holds.
    dirs: HashMap<String, FileState>,
}

impl Status {
    /// The state of entry `name` of folder `dir`, `dir` being the folder's path from the
    /// repository's root (`""` for the root itself, `/` between names). A file shows its own;
    /// a folder, the strongest of what it holds; anything inside a new or ignored folder,
    /// that folder's. `None`: clean.
    pub fn state_of(&self, dir: &str, name: &str) -> Option<FileState> {
        let child = match dir {
            "" => name.to_string(),
            dir => format!("{dir}/{name}"),
        };
        if let Some(&s) = self.files.get(&child) {
            return Some(s);
        }
        let mut at = child.as_str();
        while let Some(cut) = at.rfind('/') {
            at = &at[..cut];
            if let Some(&s @ (FileState::Untracked | FileState::Ignored)) = self.files.get(at) {
                return Some(s);
            }
        }
        self.dirs.get(&child).copied()
    }

    /// Nothing differs from the last commit (ignored files do not count).
    pub fn is_clean(&self) -> bool {
        self.files.values().all(|&s| s == FileState::Ignored)
    }

    /// Folds the files' states into their folders'.
    fn reindex(&mut self) {
        let mut dirs: HashMap<String, FileState> = HashMap::new();
        for (p, &st) in &self.files {
            let folded = match st {
                FileState::Ignored => continue,
                FileState::Conflicted | FileState::Untracked => st,
                _ => FileState::Modified,
            };
            let mut at = p.as_str();
            while let Some(cut) = at.rfind('/') {
                at = &at[..cut];
                dirs.entry(at.to_string())
                    .and_modify(|cur| {
                        if folded.rank() > cur.rank()
                            || (folded.rank() == cur.rank() && folded == FileState::Modified)
                        {
                            *cur = folded;
                        }
                    })
                    .or_insert(folded);
            }
        }
        self.dirs = dirs;
    }
}

fn map_xy(x: char, y: char) -> FileState {
    if x == 'D' || y == 'D' {
        FileState::Deleted
    } else if x == 'A' || y == 'A' {
        FileState::Added
    } else {
        FileState::Modified
    }
}

/// Reads what `git status --porcelain=v2 --branch -z` wrote. Records it does not know, or
/// cut short, are skipped.
pub fn parse_porcelain_v2(raw: &[u8]) -> Status {
    let text = String::from_utf8_lossy(raw);
    let mut st = Status::default();
    let mut oid = String::new();
    let mut head: Option<String> = None;
    let (mut ahead, mut behind) = (0, 0);
    let mut recs = text.split('\0');
    while let Some(rec) = recs.next() {
        if rec.is_empty() {
            continue;
        }
        if let Some(h) = rec.strip_prefix("# ") {
            if let Some(v) = h.strip_prefix("branch.oid ") {
                oid = v.to_string();
            } else if let Some(v) = h.strip_prefix("branch.head ") {
                head = Some(v.to_string());
            } else if let Some(v) = h.strip_prefix("branch.ab ") {
                for tok in v.split_whitespace() {
                    if let Some(n) = tok.strip_prefix('+') {
                        ahead = n.parse().unwrap_or(0);
                    } else if let Some(n) = tok.strip_prefix('-') {
                        behind = n.parse().unwrap_or(0);
                    }
                }
            }
            continue;
        }
        let (state, path) = match rec.chars().next().unwrap_or(' ') {
            '1' => {
                // 1 XY sub mH mI mW hH hI path (the path may hold spaces)
                let f: Vec<&str> = rec.splitn(9, ' ').collect();
                if f.len() < 9 {
                    continue;
                }
                let mut xy = f[1].chars();
                (
                    map_xy(xy.next().unwrap_or('.'), xy.next().unwrap_or('.')),
                    f[8],
                )
            }
            '2' => {
                // 2 XY sub mH mI mW hH hI Xscore path \0 origPath
                let f: Vec<&str> = rec.splitn(10, ' ').collect();
                // (the old path is the next record)
                let _ = recs.next();
                if f.len() < 10 {
                    continue;
                }
                (FileState::Renamed, f[9])
            }
            'u' => {
                // u XY sub m1 m2 m3 mW h1 h2 h3 path
                let f: Vec<&str> = rec.splitn(11, ' ').collect();
                if f.len() < 11 {
                    continue;
                }
                (FileState::Conflicted, f[10])
            }
            '?' => match rec.get(2..) {
                Some(p) => (FileState::Untracked, p),
                None => continue,
            },
            '!' => match rec.get(2..) {
                Some(p) => (FileState::Ignored, p),
                None => continue,
            },
            _ => continue,
        };
        let p = path.trim_end_matches('/');
        if !p.is_empty() {
            st.files.insert(p.to_string(), state);
        }
    }
    st.branch = head.map(|head| {
        let head = if head == "(detached)" {
            let short: String = oid.chars().take(7).collect();
            if short.is_empty() || short == "(initial)" {
                "HEAD".to_string()
            } else {
                format!("HEAD ({short})")
            }
        } else {
            head
        };
        Branch {
            head,
            ahead,
            behind,
        }
    });
    st.reindex();
    st
}

/// What the engine found for a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// No Git (not installed, it failed), or the folder is in no repository: nothing shows,
    /// without a message.
    Nothing,
    /// Git took more than 3 s: « Git trop lent ici : état non montré » (decision 109).
    Slow,
    /// The folder's repository.
    Repo {
        /// The folder's path from the repository's root, `/` between names (`""` for the root).
        dir: String,
        /// What git said.
        status: Status,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn z(records: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        for r in records {
            out.extend_from_slice(r.as_bytes());
            out.push(0);
        }
        out
    }

    const H: &str = "N... 100644 100644 100644 aaaaaaa bbbbbbb";

    #[test]
    fn reads_the_branch_and_how_far_it_is() {
        let st = parse_porcelain_v2(&z(&[
            "# branch.oid 1234567890abcdef",
            "# branch.head main",
            "# branch.upstream origin/main",
            "# branch.ab +2 -1",
        ]));
        assert_eq!(
            st.branch,
            Some(Branch {
                head: "main".into(),
                ahead: 2,
                behind: 1
            })
        );
        assert!(st.is_clean());
    }

    #[test]
    fn a_detached_head_shows_its_commit() {
        let st = parse_porcelain_v2(&z(&[
            "# branch.oid 1234567890abcdef",
            "# branch.head (detached)",
        ]));
        assert_eq!(st.branch.unwrap().head, "HEAD (1234567)");
        let st = parse_porcelain_v2(&z(&["# branch.oid (initial)", "# branch.head main"]));
        assert_eq!(st.branch.unwrap().head, "main");
        assert_eq!(parse_porcelain_v2(&z(&[])).branch, None);
    }

    #[test]
    fn reads_every_state() {
        let st = parse_porcelain_v2(&z(&[
            &format!("1 .M {H} src/a b.rs"),
            &format!("1 A. {H} added.txt"),
            &format!("1 .D {H} gone.txt"),
            &format!("2 R. {H} R100 new name.txt"),
            "old name.txt",
            "u UU N... 100644 100644 100644 100644 a b c both.txt",
            "? fresh.txt",
            "? newdir/",
            "! target/",
        ]));
        assert_eq!(st.state_of("src", "a b.rs"), Some(FileState::Modified));
        assert_eq!(st.state_of("", "added.txt"), Some(FileState::Added));
        assert_eq!(st.state_of("", "gone.txt"), Some(FileState::Deleted));
        assert_eq!(st.state_of("", "new name.txt"), Some(FileState::Renamed));
        // (the old path is no record of its own)
        assert_eq!(st.state_of("", "old name.txt"), None);
        assert_eq!(st.state_of("", "both.txt"), Some(FileState::Conflicted));
        assert_eq!(st.state_of("", "fresh.txt"), Some(FileState::Untracked));
        assert_eq!(st.state_of("", "newdir"), Some(FileState::Untracked));
        assert_eq!(st.state_of("", "target"), Some(FileState::Ignored));
        assert_eq!(st.state_of("", "clean.txt"), None);
        assert!(!st.is_clean());
    }

    #[test]
    fn a_folder_shows_the_strongest_state_below_it() {
        let st = parse_porcelain_v2(&z(&[
            &format!("1 A. {H} a/x/added.txt"),
            "? a/y/fresh.txt",
            "! a/ignored.log",
            "? b/fresh.txt",
            "u UU N... 100644 100644 100644 100644 a b c c/z/both.txt",
            &format!("1 .M {H} c/changed.txt"),
            "! d/only.log",
        ]));
        // a change below folds to « modifié », and beats a new file
        assert_eq!(st.state_of("", "a"), Some(FileState::Modified));
        assert_eq!(st.state_of("a", "x"), Some(FileState::Modified));
        assert_eq!(st.state_of("a", "y"), Some(FileState::Untracked));
        assert_eq!(st.state_of("", "b"), Some(FileState::Untracked));
        // a conflict beats everything
        assert_eq!(st.state_of("", "c"), Some(FileState::Conflicted));
        // an ignored file does not reach its folder
        assert_eq!(st.state_of("", "d"), None);
    }

    #[test]
    fn inside_a_new_or_ignored_folder_everything_is_so() {
        let st = parse_porcelain_v2(&z(&["? newdir/", "! target/"]));
        assert_eq!(st.state_of("newdir", "a.txt"), Some(FileState::Untracked));
        assert_eq!(st.state_of("newdir/deep", "b"), Some(FileState::Untracked));
        assert_eq!(
            st.state_of("target/debug", "hold"),
            Some(FileState::Ignored)
        );
        assert_eq!(st.state_of("src", "main.rs"), None);
    }

    #[test]
    fn records_cut_short_are_skipped() {
        let st = parse_porcelain_v2(&z(&[
            "1 .M short",
            "2 R. short",
            "u UU short",
            "?",
            "x unknown",
            "? ok.txt",
        ]));
        assert_eq!(st.state_of("", "ok.txt"), Some(FileState::Untracked));
        assert_eq!(st.files.len(), 1);
    }
}
