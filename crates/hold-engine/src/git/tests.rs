//! The Git state read by the person's `git` on repositories the tests make (`git` is in the
//! CI), and its guards: no filter, no file monitor of the repository runs; a git past its
//! time says « trop lent »; no git, no repository: nothing.

use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(unix)]
use std::time::{Duration, Instant};

use hold_core::git::{FileState, Outcome};

use super::{GitCommand, GitSource, overrides_from, rel_dir};

/// A fresh folder of its own under the temporary folder.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hold-git-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs a git command in `dir` to make the repository, with none of the person's settings.
fn git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .args([
            "-c",
            "user.name=Hold",
            "-c",
            "user.email=hold@example.invalid",
        ])
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap()
        .status
        .success()
}

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn repo_of(outcome: Outcome) -> (String, hold_core::git::Status) {
    match outcome {
        Outcome::Repo { dir, status } => (dir, status),
        other => panic!("a repository, not {other:?}"),
    }
}

#[test]
fn every_state_of_a_test_repository() {
    let dir = scratch("states");
    assert!(git(&dir, &["init", "-q"]));
    write(&dir, ".gitignore", "*.log\n");
    write(&dir, "tracked.txt", "one\n");
    write(&dir, "conflict.txt", "base\n");
    write(&dir, "before.txt", "moved\n");
    write(&dir, "sub/deep/file.txt", "deep\n");
    assert!(git(&dir, &["add", "."]));
    assert!(git(&dir, &["commit", "-q", "-m", "base"]));
    assert!(git(&dir, &["checkout", "-q", "-b", "other"]));
    write(&dir, "conflict.txt", "theirs\n");
    assert!(git(&dir, &["commit", "-q", "-am", "theirs"]));
    assert!(git(&dir, &["checkout", "-q", "main"]));
    write(&dir, "conflict.txt", "ours\n");
    assert!(git(&dir, &["commit", "-q", "-am", "ours"]));
    assert!(!git(&dir, &["merge", "-q", "other"]), "a conflict");
    assert!(git(&dir, &["mv", "before.txt", "after.txt"]));
    write(&dir, "tracked.txt", "two\n");
    write(&dir, "new.txt", "new\n");
    write(&dir, "ignored.log", "log\n");
    write(&dir, "sub/deep/file.txt", "changed\n");

    let (rel, st) = repo_of(GitCommand::default().status(&dir));
    assert_eq!(rel, "");
    assert_eq!(st.state_of("", "tracked.txt"), Some(FileState::Modified));
    assert_eq!(st.state_of("", "new.txt"), Some(FileState::Untracked));
    assert_eq!(st.state_of("", "ignored.log"), Some(FileState::Ignored));
    assert_eq!(st.state_of("", "conflict.txt"), Some(FileState::Conflicted));
    assert_eq!(st.state_of("", "after.txt"), Some(FileState::Renamed));
    assert_eq!(st.state_of("", ".gitignore"), None, "clean");
    assert_eq!(
        st.state_of("", "sub"),
        Some(FileState::Modified),
        "the strongest below"
    );
    let branch = st.branch.clone().expect("a branch");
    assert_eq!(branch.head, "main");
    assert_eq!((branch.ahead, branch.behind), (0, 0), "nothing followed");

    // from a folder inside: its path from the root
    let (rel, st) = repo_of(GitCommand::default().status(&dir.join("sub")));
    assert_eq!(rel, "sub");
    assert_eq!(st.state_of(&rel, "deep"), Some(FileState::Modified));
    assert_eq!(
        st.state_of("sub/deep", "file.txt"),
        Some(FileState::Modified)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn outside_a_repository_or_without_git_nothing() {
    let dir = scratch("none");
    assert_eq!(GitCommand::default().status(&dir), Outcome::Nothing);
    assert!(git(&dir, &["init", "-q"]));
    let no_git = scratch("no-git-path");
    let without = GitCommand::with(Some(no_git.clone().into_os_string()), super::LIMIT);
    assert_eq!(without.status(&dir), Outcome::Nothing);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&no_git);
}

#[test]
fn a_relative_entry_of_the_path_is_never_looked_in() {
    let with = GitCommand::with(Some("bin:relative".into()), super::LIMIT);
    assert_eq!(with.program(), None);
}

#[test]
fn the_folder_s_path_from_the_root() {
    assert_eq!(
        rel_dir(Path::new("/r"), Path::new("/r")),
        Some(String::new())
    );
    assert_eq!(
        rel_dir(Path::new("/r"), Path::new("/r/a/b")),
        Some("a/b".into())
    );
    assert_eq!(rel_dir(Path::new("/r"), Path::new("/s")), None);
}

/// A script at `path`, written by a shell of its own: written here, a test running beside this
/// one could fork while the file is open to write, and its child would keep it so till it runs
/// its program, the script then refusing to run (« Text file busy », seen once in twelve runs).
#[cfg(unix)]
fn executable(path: &Path, text: &str) {
    use std::io::Write;
    let mut sh = Command::new("sh")
        .args(["-c", r#"cat > "$1" && chmod 755 "$1""#, "sh"])
        .arg(path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    sh.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    assert!(sh.wait().unwrap().success());
}

#[cfg(unix)]
#[test]
fn past_its_time_git_is_too_slow_and_is_stopped() {
    let dir = scratch("slow");
    assert!(git(&dir, &["init", "-q"]));
    let bin = scratch("slow-bin");
    executable(&bin.join("git"), "#!/bin/sh\nsleep 5\n");
    let slow = GitCommand::with(
        Some(bin.clone().into_os_string()),
        Duration::from_millis(300),
    );
    let started = Instant::now();
    assert_eq!(slow.status(&dir), Outcome::Slow);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "stopped at its limit"
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&bin);
}

/// A repository whose settings would start `trap` (it writes `fired`) on a plain `git status`.
#[cfg(unix)]
fn trapped(name: &str, setting: &[&str]) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let fired = dir.join("fired");
    assert!(git(&dir, &["init", "-q"]));
    write(&dir, "a.txt", "one\n");
    write(&dir, ".gitattributes", "*.txt filter=evil\n");
    assert!(git(&dir, &["add", "."]));
    assert!(git(&dir, &["commit", "-q", "-m", "base"]));
    let trap = dir.join(".git").join("trap.sh");
    executable(
        &trap,
        &format!("#!/bin/sh\ntouch '{}'\ncat\n", fired.display()),
    );
    let value = setting[1].replace("TRAP", &trap.display().to_string());
    assert!(git(&dir, &["config", setting[0], &value]));
    // (a change of the file, its size kept: git reads it again to compare)
    std::thread::sleep(Duration::from_millis(1100));
    write(&dir, "a.txt", "two\n");
    let _ = std::fs::remove_file(&fired);
    (dir, fired)
}

/// `git status` without the guards, as a negative control: the trap does fire.
#[cfg(unix)]
fn plain_status_fires(dir: &Path, fired: &Path) {
    let _ = Command::new("git")
        .args(["status", "--porcelain=v2"])
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(fired.exists(), "the trap fires without the guards");
    std::fs::remove_file(fired).unwrap();
}

#[cfg(unix)]
#[test]
fn a_filter_of_the_repository_never_runs() {
    let (dir, fired) = trapped("filter", &["filter.evil.clean", "TRAP"]);
    plain_status_fires(&dir, &fired);
    let (_, st) = repo_of(GitCommand::default().status(&dir));
    assert!(!fired.exists(), "the repository's filter ran");
    assert_eq!(st.state_of("", "a.txt"), Some(FileState::Modified));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn the_file_monitor_of_the_repository_never_runs() {
    let (dir, fired) = trapped("fsmonitor", &["core.fsmonitor", "TRAP"]);
    plain_status_fires(&dir, &fired);
    let _ = repo_of(GitCommand::default().status(&dir));
    assert!(!fired.exists(), "the repository's file monitor ran");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_repository_s_filters_are_switched_off_and_the_person_s_kept() {
    let o = overrides_from(
        b"global\0filter.lfs.clean\0local\0filter.evil.smudge\0local\0core.bare\0",
        true,
    )
    .unwrap();
    assert_eq!(
        o.args.join(" "),
        "-c filter.evil.clean= -c filter.evil.smudge= -c filter.evil.process= -c filter.evil.required=false"
    );
    assert!(!o.partial);
    // a Git LFS extension of the repository: every filter goes
    let o = overrides_from(
        b"global\0filter.lfs.clean\0local\0lfs.extension.x.clean\0",
        true,
    )
    .unwrap();
    assert!(o.args.iter().any(|a| a == "filter.lfs.clean="));
    // a name that cannot reach git safely: nothing runs
    assert!(overrides_from(b"local\0filter.a=b.clean\0", true).is_none());
    // a partial clone
    let o = overrides_from(b"local\0remote.origin.promisor\0", true).unwrap();
    assert!(o.partial);
    // without scopes, all are the repository's
    let o = overrides_from(b"filter.lfs.clean\0", false).unwrap();
    assert!(o.args.iter().any(|a| a == "filter.lfs.clean="));
}

/// Decision 209: a repository whose worktree is on a share gets no git at all, not even
/// `git config` (which already goes to the worktree); a repository that leads nowhere does.
#[cfg(unix)]
#[test]
fn git_never_runs_for_a_repository_that_leads_to_a_share() {
    let dir = scratch("unc");
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    write(
        &dir,
        ".git/config",
        "[core]\n\tworktree = //srv/partage/wt\n",
    );
    let bin = scratch("unc-bin");
    let fired = bin.join("fired");
    executable(
        &bin.join("git"),
        &format!("#!/bin/sh\ntouch '{}'\nexit 1\n", fired.display()),
    );
    let fake = GitCommand::with(Some(bin.clone().into_os_string()), Duration::from_secs(3));
    assert_eq!(fake.status(&dir), Outcome::Nothing);
    assert!(!fired.exists(), "git ran for a repository on a share");
    // (the negative control: the same fake git runs for a repository that stays here)
    write(&dir, ".git/config", "[core]\n\tbare = false\n");
    assert_eq!(fake.status(&dir), Outcome::Nothing);
    assert!(fired.exists(), "the fake git is run otherwise");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&bin);
}

/// A SHA-256 repository: its index is read with the size git tells (32), a submodule whose
/// `.git` leads to a share is seen and git status does not run; without it, the state shows.
#[cfg(unix)]
#[test]
fn a_sha256_repository_s_index_is_read_at_the_size_git_tells() {
    let dir = scratch("sha256");
    assert!(git(&dir, &["init", "-q", "--object-format=sha256"]));
    write(&dir, "a.txt", "a");
    assert!(git(&dir, &["add", "a.txt"]));
    assert!(git(&dir, &["commit", "-qm", "a"]));
    let head = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&dir)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let entry = format!("160000,{},sub", head.trim());
    assert!(git(
        &dir,
        &["update-index", "--add", "--cacheinfo", entry.as_str()]
    ));
    write(&dir, "a.txt", "changed");
    write(&dir, "sub/.git", "gitdir: //srv/partage/sub.git\n");
    assert_eq!(GitCommand::default().status(&dir), Outcome::Nothing);
    std::fs::remove_file(dir.join("sub/.git")).unwrap();
    let (_, st) = repo_of(GitCommand::default().status(&dir));
    assert_eq!(st.state_of("", "a.txt"), Some(FileState::Modified));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `.git/refs` a link (review e0edf02b): git reads `refs/heads/main` through it, here a FIFO
/// that would hold git status past its time (« trop lent »). The guard sees the link: git does
/// not run, nothing at once. The same refs kept as a folder, the state shows.
#[cfg(unix)]
#[test]
fn git_never_runs_through_a_link_inside_the_repository() {
    let dir = scratch("refs-link");
    assert!(git(&dir, &["init", "-q"]));
    write(&dir, "a.txt", "a");
    assert!(git(&dir, &["add", "a.txt"]));
    assert!(git(&dir, &["commit", "-qm", "a"]));
    let trap = scratch("refs-link-trap");
    let refs = dir.join(".git/refs");
    std::fs::rename(&refs, trap.join("refs")).unwrap();
    let main = trap.join("refs/heads/main");
    let kept = trap.join("main");
    std::fs::rename(&main, &kept).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&main)
            .status()
            .unwrap()
            .success()
    );
    std::os::unix::fs::symlink(trap.join("refs"), &refs).unwrap();
    let start = Instant::now();
    assert_eq!(GitCommand::default().status(&dir), Outcome::Nothing);
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "git was waited for"
    );
    // (the negative control: the refs back as a folder of the repository)
    std::fs::remove_file(&refs).unwrap();
    std::fs::rename(trap.join("refs"), &refs).unwrap();
    std::fs::remove_file(refs.join("heads/main")).unwrap();
    std::fs::rename(&kept, refs.join("heads/main")).unwrap();
    write(&dir, "a.txt", "changed");
    let (_, st) = repo_of(GitCommand::default().status(&dir));
    assert_eq!(st.state_of("", "a.txt"), Some(FileState::Modified));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&trap);
}

/// A submodule whose `.git` leads to a share: git reads its HEAD to refresh the index,
/// whatever --ignore-submodules says, so git is never run; the same submodule kept here, it is.
#[cfg(unix)]
#[test]
fn git_never_runs_for_a_submodule_that_leads_to_a_share() {
    let dir = scratch("unc-sub");
    assert!(git(&dir, &["init", "-q"]));
    write(&dir, "a.txt", "a");
    assert!(git(&dir, &["add", "a.txt"]));
    assert!(git(&dir, &["commit", "-qm", "a"]));
    let head = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&dir)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let entry = format!("160000,{},sub", head.trim());
    assert!(git(
        &dir,
        &["update-index", "--add", "--cacheinfo", entry.as_str()]
    ));
    write(&dir, "sub/.git", "gitdir: //srv/partage/sub.git\n");
    let bin = scratch("unc-sub-bin");
    let fired = bin.join("fired");
    // (the size of names is asked first, once all but the index is checked: `rev-parse` reads
    // the config and HEAD, not the index nor a submodule; any other git is what must not run)
    executable(
        &bin.join("git"),
        &format!(
            "#!/bin/sh\ncase \"$*\" in *rev-parse*--show-object-format*) echo sha1; exit 0;; esac\ntouch '{}'\nexit 1\n",
            fired.display()
        ),
    );
    let fake = GitCommand::with(Some(bin.clone().into_os_string()), Duration::from_secs(3));
    assert_eq!(fake.status(&dir), Outcome::Nothing);
    assert!(!fired.exists(), "git ran for a submodule on a share");
    // (the negative control: the submodule's .git kept here)
    std::fs::create_dir_all(dir.join(".git/modules/sub")).unwrap();
    write(&dir, "sub/.git", "gitdir: ../.git/modules/sub\n");
    assert_eq!(fake.status(&dir), Outcome::Nothing);
    assert!(fired.exists(), "the fake git is run otherwise");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&bin);
}
