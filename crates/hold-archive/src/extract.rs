//! Extraction: what of an archive goes where, decided on its table before anything is written.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use crate::disk::{Aim, Job};
use crate::error::{ArchiveError, Result, guarded};
use crate::list::mtime_ms;
use crate::names_on_disk::{on_disk, parts};
use crate::table::{Paths, normal, not_there, numbered};
use crate::{Clash, Failure, Secret, Table, Taken, Watcher, fs};

/// An extraction to make.
#[derive(Debug, Clone, Copy)]
pub struct Extract<'a> {
    /// The archive.
    pub file: &'a Path,
    /// The files and folders to extract, by their path in the table (`/`-separated); a folder
    /// brings all that is under it. Empty: everything in [`strip`](Self::strip).
    pub only: &'a [String],
    /// The folder of the archive the paths start from: `photos/a.jpg` from `photos` is written as
    /// `a.jpg`. `""` for the root. What is not under it keeps its whole path.
    pub strip: &'a str,
    /// Where to; made when missing. Absolute.
    pub dest: &'a Path,
    /// What becomes of the files whose name is taken, by the path of the file that is there
    /// ([`Clash::there`]). Both are kept where nothing is said.
    pub taken: &'a HashMap<PathBuf, Taken>,
    /// The archive's password.
    pub password: Option<&'a Secret>,
    /// For a single compressed file, whose size is not known beforehand: the bytes that stay free
    /// on the disk. The extraction stops before. (The others say their size: one that cannot fit is
    /// not begun, unless [`anyway`](Self::anyway).)
    pub keep_free: u64,
    /// Begun even when its files say they do not fit; it then stops before
    /// [`keep_free`](Self::keep_free) is reached, whatever the archive.
    pub anyway: bool,
}

/// The most links left out that are named.
pub const LINKS_NAMED: usize = 20;

/// What an extraction did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    /// Files written.
    pub files: u64,
    /// Their bytes.
    pub bytes: u64,
    /// Those that have a free name because their own was taken.
    pub renamed: u64,
    /// Links left out.
    pub skipped_links: u64,
    /// The names of the first of them, [`LINKS_NAMED`] at most.
    pub links_named: Vec<String>,
    /// Members that could not be read or written, in the archive's order.
    pub failed: Vec<Failure>,
}

/// Where a member goes.
#[derive(Debug)]
pub(crate) struct Target {
    /// From the destination.
    pub rel: PathBuf,
    pub folder: bool,
    pub how: How,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum How {
    /// Under its name or the next free one.
    New,
    /// Under this one or the next free one.
    As(String),
    /// In the place of the file that has its name.
    Replace,
}

/// What an extraction writes, by the number of the member. No two files have one name, whatever the
/// case: the second would replace the first where a replacement was asked.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    pub targets: Vec<Option<Target>>,
    pub links: u64,
    pub links_named: Vec<String>,
    /// A file that is there is to be replaced.
    pub replaces: bool,
    /// A dangerous name is part of it.
    dangerous: bool,
    /// Something asked for that the archive does not hold.
    missing: Option<String>,
}

fn plan(x: &Extract, table: &Table, go_on: &dyn Fn() -> Result<()>) -> Result<Plan> {
    let mut plan = Plan {
        targets: table.members.iter().map(|_| None).collect(),
        ..Plan::default()
    };
    let all = [x.strip.to_string()];
    let only = if x.only.is_empty() { &all } else { x.only };
    let mut asked = 0u32;
    let mut go_on = || {
        asked = asked.wrapping_add(1);
        if asked.is_multiple_of(256) {
            go_on()
        } else {
            Ok(())
        }
    };

    let mut chosen = Paths::default();
    only.iter().for_each(|s| chosen.insert(&normal(s)));
    // what was chosen may be, or hold, only what does not show
    let mut hidden = Paths::default();
    for h in &table.hidden {
        go_on()?;
        if chosen.covers(&h.path) {
            match h.link {
                true => {
                    plan.links += 1;
                    if plan.links_named.len() < LINKS_NAMED {
                        plan.links_named.push(h.name.to_string());
                    }
                }
                false => plan.dangerous = true,
            }
            hidden.insert_all(&h.path);
        }
    }

    let strip = table.find(x.strip);
    let mut seen = HashSet::new();
    let mut names = Names::default();
    for path in only {
        let Some(top) = table.find(path) else {
            let path = normal(path);
            if plan.missing.is_none() && !hidden.contains(&path) {
                plan.missing = Some(path);
            }
            continue;
        };
        // the folder of the item at hand: one path that grows and shrinks, however deep it goes
        let mut dir = folder_of(table, top, strip);
        let mut left = vec![Step::In(top)];
        while let Some(step) = left.pop() {
            go_on()?;
            let n = match step {
                Step::In(n) => n,
                Step::Out => {
                    dir.pop();
                    continue;
                }
            };
            if !seen.insert(n) {
                continue;
            }
            let Some(inside) = table.inside(n) else {
                if let Some(i) = table.member(n) {
                    let rel = names.free(&dir, &on_disk(table.name(n)));
                    plan.targets[i] = target(x, rel);
                }
                continue;
            };
            if Some(n) != strip && table.parent(n).is_some() {
                dir.push(on_disk(table.name(n)));
                left.push(Step::Out);
                if let Some(i) = table.member(n) {
                    plan.targets[i] = Some(Target {
                        rel: dir.clone(),
                        folder: true,
                        how: How::New,
                    });
                }
            }
            left.extend(inside.iter().rev().map(|&c| Step::In(c)));
        }
    }
    plan.replaces = plan.targets.iter().flatten().any(|t| t.how == How::Replace);
    Ok(plan)
}

/// One step of the way through a tree.
enum Step {
    In(u32),
    /// Back to the folder above.
    Out,
}

/// The folder the item `top` is written in: the way to it from `strip`, or from the root when it is
/// not under it.
fn folder_of(table: &Table, top: u32, strip: Option<u32>) -> PathBuf {
    let mut names = Vec::new();
    let mut at = top;
    while Some(at) != strip
        && let Some(parent) = table.parent(at)
    {
        if at != top {
            names.push(on_disk(table.name(at)));
        }
        at = parent;
    }
    names.iter().rev().collect()
}

/// The names given to files so far.
#[derive(Default)]
struct Names {
    used: HashSet<String>,
    next: HashMap<String, u32>,
}

impl Names {
    fn free(&mut self, dir: &Path, name: &str) -> PathBuf {
        let lower = |p: &Path| p.to_string_lossy().to_lowercase();
        let mut rel = dir.join(name);
        let first = lower(&rel);
        if !self.used.insert(first.clone()) {
            let next = self.next.entry(first).or_insert(2);
            loop {
                rel = dir.join(numbered(name, *next, false));
                *next += 1;
                if self.used.insert(lower(&rel)) {
                    break;
                }
            }
        }
        rel
    }
}

/// A file at `rel`, by the answer given for the one that is there; `None` when it stays out.
fn target(x: &Extract, rel: PathBuf) -> Option<Target> {
    let how = match x.taken.get(&x.dest.join(&rel)) {
        Some(Taken::Skip) => return None,
        Some(Taken::Replace) => How::Replace,
        // (a name that is a path is not taken)
        Some(Taken::As(name)) => match parts(name).as_deref() {
            Some(&[name]) => How::As(on_disk(name)),
            _ => How::New,
        },
        Some(Taken::KeepBoth) | None => How::New,
    };
    Some(Target {
        rel,
        folder: false,
        how,
    })
}

/// The files of `x` whose name the destination has already, to be asked about: a file there, not
/// behind a link, which is never written through. Reads the disk: off the window's thread.
/// [`Extract::taken`] is not looked at.
pub fn clashes(x: &Extract, table: &Table) -> Vec<Clash> {
    let none = HashMap::new();
    let x = &Extract { taken: &none, ..*x };
    let Ok(plan) = plan(x, table, &|| Ok(())) else {
        return Vec::new();
    };
    let mut real = HashMap::new();
    let mut found = Vec::new();
    for (i, target) in plan.targets.iter().enumerate() {
        let Some(target) = target.as_ref().filter(|t| !t.folder) else {
            continue;
        };
        let dir = target.rel.parent().unwrap_or(Path::new(""));
        if !is_real(x.dest, dir, &mut real) {
            continue;
        }
        let there = x.dest.join(&target.rel);
        if fs::symlink_metadata(&there).is_ok_and(|m| m.is_file()) {
            let member = &table.members[i];
            found.push(Clash {
                name: table.path_of(i).unwrap_or_default(),
                size: member.size,
                modified_ms: member.modified.map_or(0, mtime_ms),
                there,
            });
        }
    }
    found
}

/// Whether `dir` is a folder of `dest`, no part of it being a link. From the top: most often the
/// first part that is not there answers for all below.
fn is_real(dest: &Path, dir: &Path, seen: &mut HashMap<PathBuf, bool>) -> bool {
    let mut at = PathBuf::new();
    dir.components().all(|part| {
        at.push(part);
        if let Some(&real) = seen.get(&at) {
            return real;
        }
        let real = fs::symlink_metadata(dest.join(&at)).is_ok_and(|m| m.is_dir());
        seen.insert(at.clone(), real);
        real
    })
}

/// Extracts what `x` says, by the table read from the same archive. Blocks: the work is done on
/// threads of its own, all ended when it returns but, after a stop in a big 7z, some that decode
/// ahead in memory: those end by themselves at their next piece, and write nothing.
///
/// Nothing is written when a dangerous name is part of what is extracted, when the password is
/// wrong, or when the files cannot fit on the disk. A member that cannot be read or written is in
/// [`Stats::failed`] and the others go on; in a tar, a broken member ends the reading.
///
/// # Errors
///
/// What ended it before its end. The files finished until then stay, each told to
/// [`Watcher::wrote`]; no half-written file does, and no folder made for a file that did not come.
pub fn extract(x: &Extract, table: &Table, w: &dyn Watcher) -> Result<Stats> {
    guarded(|| {
        let plan = plan(x, table, &|| w.check())?;
        // (every part of a target was made valid: a second look costs little)
        let leaves = |t: &Target| {
            t.rel
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        };
        if plan.dangerous || plan.targets.iter().flatten().any(leaves) {
            return Err(ArchiveError::DangerousName);
        }
        if let Some(path) = plan.missing {
            return Err(not_there(&path));
        }
        let aim = Aim::Write {
            plan,
            dest: x.dest,
            keep_free: x.keep_free,
            anyway: x.anyway,
        };
        Job::new(x.file, table, x.password, w, aim).run()
    })
}
