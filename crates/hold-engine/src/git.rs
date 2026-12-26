//! The Git state of a folder (lot 8, PR 30): the person's own `git`, found in the PATH and
//! nowhere else, runs `status --porcelain=v2` on a thread of its own, never on the window's
//! nor under the state's lock. Taken from rustyfiles (`rf-win/src/git.rs`) for `status` alone,
//! with its guards: a repository is a folder someone else may have written, and none of its
//! settings may start a program (file monitor, filters, a fetch of a partial clone, a
//! signature's program). Nothing here writes to a repository.
//!
//! Without Git, outside a repository, or when git fails: nothing, without a message. Past
//! [`LIMIT`] (both runs together): « trop lent » (decision 109).

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use hold_core::git::{Outcome, parse_porcelain_v2};

/// How long git may take for a folder before « Git trop lent ici » (spec, decision 109).
pub const LIMIT: Duration = Duration::from_secs(3);

/// Where a folder's Git state is read: the person's `git`, a fake in tests.
pub trait GitSource: Send + Sync + 'static {
    /// The Git state of folder `dir`. Blocks, at most about [`LIMIT`] for the real one.
    fn status(&self, dir: &Path) -> Outcome;
}

/// The person's `git`: the first one of the PATH.
pub struct GitCommand {
    /// The PATH to look in; `None`: the process's.
    path: Option<OsString>,
    limit: Duration,
}

impl Default for GitCommand {
    fn default() -> Self {
        Self {
            path: None,
            limit: LIMIT,
        }
    }
}

impl GitCommand {
    /// Looks for `git` in `path` instead of the process's PATH, and gives it `limit`: for
    /// tests.
    pub fn with(path: Option<OsString>, limit: Duration) -> Self {
        Self { path, limit }
    }

    /// The first `git` of the PATH, by its whole path: a relative entry of the PATH (the
    /// folder browsed, which may hold a `git.exe`) is never looked in.
    fn program(&self) -> Option<PathBuf> {
        let path = self.path.clone().or_else(|| std::env::var_os("PATH"))?;
        let name = if cfg!(windows) { "git.exe" } else { "git" };
        std::env::split_paths(&path)
            .filter(|d| d.is_absolute())
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    }
}

impl GitSource for GitCommand {
    fn status(&self, dir: &Path) -> Outcome {
        let Some(root) = repo_root(dir) else {
            return Outcome::Nothing;
        };
        // (decision 209: before git runs, no share it would reach that the folder is not on;
        // the index last, read at the size of names git itself tells)
        if reach::leaves(dir, &root, None) {
            return Outcome::Nothing;
        }
        let Some(program) = self.program() else {
            return Outcome::Nothing;
        };
        let Some(rel) = rel_dir(&root, dir) else {
            return Outcome::Nothing;
        };
        let deadline = Instant::now() + self.limit;
        let hash = match object_format(&program, &root, deadline) {
            Ran::Done(Some(hash)) => hash,
            Ran::Done(None) => return Outcome::Nothing,
            Ran::Late => return Outcome::Slow,
        };
        if reach::leaves(dir, &root, Some(hash)) {
            return Outcome::Nothing;
        }
        let overrides = match repo_overrides(&program, &root, deadline) {
            Ran::Done(Some(o)) => o,
            Ran::Done(None) => return Outcome::Nothing,
            Ran::Late => return Outcome::Slow,
        };
        let mut c = git_read(&program, &root);
        c.args(&overrides.args).args(STATUS);
        if overrides.partial {
            // (telling a file renamed and changed needs contents a partial clone may lack)
            c.arg(EXACT_RENAMES);
        }
        match run(&mut c, deadline) {
            Ran::Late => Outcome::Slow,
            Ran::Done(Some((status, out))) if status.success() => Outcome::Repo {
                dir: rel,
                status: parse_porcelain_v2(&out),
            },
            Ran::Done(_) => Outcome::Nothing,
        }
    }
}

/// The repository `dir` is in: the first folder up from it that holds a `.git` (a folder,
/// or a file for a worktree or a submodule).
fn repo_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|a| a.join(".git").exists())
        .map(Path::to_path_buf)
}

/// `dir`'s path from `root`, `/` between names; `""` for the root.
fn rel_dir(root: &Path, dir: &Path) -> Option<String> {
    let rel = dir.strip_prefix(root).ok()?;
    let names: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
    Some(names?.join("/"))
}

/// What git was given to switch the repository's own filters off.
struct Overrides {
    args: Vec<String>,
    /// A partial clone: objects may be missing, and git would fetch them.
    partial: bool,
}

/// A run of git: over (`Some` when it could start), or past the deadline (killed).
enum Ran<T> {
    Done(Option<T>),
    Late,
}

/// The status asked: matching lists an ignored folder without walking all it holds.
const STATUS: [&str; 7] = [
    "status",
    "--porcelain=v2",
    "--branch",
    "-z",
    "--untracked-files=normal",
    "--ignored=matching",
    // (decision 209: a submodule's state is not shown; git still reads its HEAD, which
    // reach::leaves checks first)
    "--ignore-submodules=all",
];

/// Added to [`STATUS`] in a partial clone: identical contents only.
const EXACT_RENAMES: &str = "--find-renames=1.0";

/// A git command in `root`, without the file monitor the repository may name (a program
/// too), nor its optional locks; nothing reaches git through the environment that would
/// point it elsewhere.
fn git_base(program: &Path, root: &Path) -> Command {
    let mut c = Command::new(program);
    c.args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.untrackedCache=false",
        "--no-optional-locks",
        "-c",
        "status.submoduleSummary=false",
        "-c",
        "submodule.recurse=false",
        "-c",
        "diff.ignoreSubmodules=all",
    ])
    .current_dir(root)
    .env("GIT_OPTIONAL_LOCKS", "0")
    .env("GIT_TERMINAL_PROMPT", "0")
    // (`git config` would list this file instead of the settings in effect)
    .env_remove("GIT_CONFIG")
    // (the repository is the folder's, not one the environment names)
    .env_remove("GIT_DIR")
    .env_remove("GIT_WORK_TREE")
    .env_remove("GIT_INDEX_FILE")
    .env_remove("GIT_COMMON_DIR")
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // (no console window flashes up)
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// [`git_base`] for reading while browsing: no fetch of a missing object (with the program
/// the repository names), no signature's program, no protocol at all.
fn git_read(program: &Path, root: &Path) -> Command {
    let mut c = git_base(program, root);
    c.args([
        "-c",
        "log.showSignature=false",
        "-c",
        "protocol.allow=never",
    ]);
    for p in ["file", "ssh", "git", "http", "https", "ext", "fd"] {
        c.args(["-c", &format!("protocol.{p}.allow=never")]);
    }
    c.env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "none");
    c
}

/// Runs `c` until it ends or `deadline` passes (then kills it): its status and what it wrote.
fn run(c: &mut Command, deadline: Instant) -> Ran<(ExitStatus, Vec<u8>)> {
    let Ok(mut child) = c.spawn() else {
        return Ran::Done(None);
    };
    let Some(mut out) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Ran::Done(None);
    };
    // (read as it writes: a full pipe would stop git)
    let reader = std::thread::Builder::new()
        .name("hold-git-out".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let _ = out.read_to_end(&mut bytes);
            bytes
        });
    let Ok(reader) = reader else {
        let _ = child.kill();
        let _ = child.wait();
        return Ran::Done(None);
    };
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return match reader.join() {
                    Ok(bytes) => Ran::Done(Some((status, bytes))),
                    Err(_) => Ran::Done(None),
                };
            }
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                // (the reader ends when the pipe closes; a program git started may hold it)
                return Ran::Late;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Ran::Done(None);
            }
        }
    }
}

/// The repository's filters, to switch off: git's own list of the settings in effect, with
/// their scope (git 2.26 on), or without (then all are taken for the repository's). `None`:
/// git failed, or a filter cannot be switched off safely; nothing that reads files may run.
/// The size of names of objects of the repository at `root`, as git reads it (its format: 20
/// for SHA-1, 32 for SHA-256): the size git reads its index with. `git rev-parse` reads only
/// the `.git`, the config and the files it includes, and `HEAD`, already checked to stay here
/// (decision 209). `None` for anything else, git older than 2.29 included: no Git state.
fn object_format(program: &Path, root: &Path, deadline: Instant) -> Ran<usize> {
    let mut c = git_base(program, root);
    c.args(["rev-parse", "--show-object-format"]);
    match run(&mut c, deadline) {
        Ran::Late => Ran::Late,
        Ran::Done(Some((status, out))) if status.success() => Ran::Done(match out.trim_ascii() {
            b"sha1" => Some(20),
            b"sha256" => Some(32),
            _ => None,
        }),
        Ran::Done(_) => Ran::Done(None),
    }
}

fn repo_overrides(program: &Path, root: &Path, deadline: Instant) -> Ran<Overrides> {
    let list = |scoped: bool| {
        let mut c = git_base(program, root);
        c.args(["config", "--list", "-z", "--name-only"]);
        if scoped {
            c.arg("--show-scope");
        }
        run(&mut c, deadline)
    };
    for scoped in [true, false] {
        match list(scoped) {
            Ran::Late => return Ran::Late,
            Ran::Done(Some((status, out))) if status.success() => {
                return Ran::Done(
                    whole(&out, scoped).and_then(|listing| overrides_from(listing, scoped)),
                );
            }
            Ran::Done(None) => return Ran::Done(None),
            // (git before 2.26 has no --show-scope)
            Ran::Done(Some(_)) => {}
        }
    }
    Ran::Done(None)
}

/// `listing` if git came to its end: the last settings it lists are those [`git_base`] gives.
fn whole(listing: &[u8], scoped: bool) -> Option<&[u8]> {
    let ours: &[u8] = if scoped {
        b"command\0core.untrackedcache\0"
    } else {
        b"core.untrackedcache\0"
    };
    listing
        .windows(ours.len())
        .any(|w| w == ours)
        .then_some(listing)
}

/// A clean, smudge or process filter is a program git runs to compare files: those the
/// repository defines are switched off, the person's own (Git LFS…) stay. When the
/// repository names a Git LFS extension, which the person's filter would run, every filter
/// is switched off. `None` when a filter's name cannot reach git safely on a command line.
fn overrides_from(listing: &[u8], scoped: bool) -> Option<Overrides> {
    let mut fields: Vec<&[u8]> = listing.split(|&b| b == 0).collect();
    // (after the last NUL)
    fields.pop();
    if let Some(first) = fields.first_mut() {
        // (a git started by a shell that greets first: the greeting stands before the first field)
        *first = first.rsplit(|&b| b == b'\n').next().unwrap_or_default();
        if !scoped
            && first
                .windows(7)
                .skip(1)
                .any(|w| w.eq_ignore_ascii_case(b"filter."))
        {
            return None;
        }
    }
    if scoped && !fields.len().is_multiple_of(2) {
        return None;
    }
    let entries: Vec<(bool, &[u8])> = if scoped {
        fields
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[scope, key]| (!matches!(*scope, b"system" | b"global" | b"command"), *key))
            .collect()
    } else {
        fields.into_iter().map(|k| (true, k)).collect()
    };
    let starts = |key: &[u8], prefix: &str| {
        key.get(..prefix.len())
            .is_some_and(|k| k.eq_ignore_ascii_case(prefix.as_bytes()))
    };
    let ends = |key: &[u8], suffix: &str| {
        key.len()
            .checked_sub(suffix.len())
            .is_some_and(|at| key[at..].eq_ignore_ascii_case(suffix.as_bytes()))
    };
    let every = entries
        .iter()
        .any(|&(repo, key)| repo && starts(key, "lfs.extension."));
    let mut names = std::collections::BTreeSet::new();
    let mut partial = false;
    for (repo, key) in entries {
        partial |= ends(key, ".promisor")
            || ends(key, ".partialclonefilter")
            || ends(key, "extensions.partialclone");
        if (!repo && !every) || !starts(key, "filter.") {
            continue;
        }
        // filter.<name>.<variable>; the name may be empty (`* filter=` uses it)
        let rest = &key["filter.".len()..];
        let Some(dot) = rest.iter().rposition(|&b| b == b'.') else {
            continue;
        };
        let name = &rest[..dot];
        if !name
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b"-_. ".contains(b))
        {
            return None;
        }
        names.insert(String::from_utf8_lossy(name).into_owned());
    }
    let mut args = Vec::new();
    for name in names {
        for setting in ["clean=", "smudge=", "process=", "required=false"] {
            args.extend(["-c".to_string(), format!("filter.{name}.{setting}")]);
        }
    }
    Some(Overrides { args, partial })
}

mod reach;

#[cfg(test)]
mod tests;
