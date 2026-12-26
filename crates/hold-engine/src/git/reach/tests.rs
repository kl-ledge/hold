//! Decision 209: the paths a repository's files give, read without git, and the shares they
//! lead to. No share is needed: the text of the path tells where it leads.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Place, entries, gitlinks, leaves, place};

/// Runs the test machine's git in `dir`, without the person's settings.
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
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
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// A repository with a file and a submodule entry `sub` (its folder made, without `.git`),
/// in the given object format.
fn with_submodule(name: &str, format: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hold-reach-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", &format!("--object-format={format}")]);
    write(&dir, "a.txt", "a");
    git(&dir, &["add", "a.txt"]);
    git(&dir, &["commit", "-qm", "a"]);
    let head = git(&dir, &["rev-parse", "HEAD"]);
    git(
        &dir,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{head},sub"),
        ],
    );
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    dir
}

fn index_of(dir: &Path) -> Vec<u8> {
    std::fs::read(dir.join(".git/index")).unwrap()
}

/// A fresh folder of its own under the temporary folder, holding an empty `.git` folder.
fn repo(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hold-reach-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    dir
}

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn share(s: &str) -> Place {
    Place::Share(s.into())
}

#[test]
fn the_place_of_each_form_of_path() {
    assert_eq!(place(r"\\srv\partage\dépôt"), share(r"\\srv\partage"));
    assert_eq!(place("//srv/partage/dépôt"), share(r"\\srv\partage"));
    assert_eq!(place(r"\\?\UNC\SRV\Partage\x"), share(r"\\srv\partage"));
    assert_eq!(place(r"\\.\UNC\srv\partage"), share(r"\\srv\partage"));
    assert_eq!(place(r"\\srv"), share(r"\\srv\"));
    // (a device path other than a drive's: a place of its own, never this machine's)
    assert_eq!(place(r"\\.\pipe\x"), share(r"\\.\pipe\x"));
    assert_eq!(place(r"\\?\C:\Users"), Place::Local);
    assert_eq!(place(r"C:\Users"), Place::Local);
    assert_eq!(place("/home/moi"), Place::Local);
    assert_eq!(place("objects"), Place::Local);
    assert_eq!(place("../autre/.git"), Place::Local);
}

#[test]
fn a_config_file_read_as_git_reads_it() {
    let text = "\
# a comment
[core]
\tbare = false ; another
\tworktree = \"\\\\\\\\srv\\\\partage\\\\wt\"
[Core]
\tExcludesFile = //srv/\\
partage/x # comment
[includeIf \"gitdir:~/w/\"]
\tpath = \"a b\"
[include]
\tpath
";
    let got = entries(text);
    let find = |s: &str, k: &str| {
        got.iter()
            .find(|(gs, gk, _)| gs == s && gk == k)
            .map(|(_, _, v)| v.as_str())
    };
    assert_eq!(find("core", "bare"), Some("false"));
    assert_eq!(find("core", "worktree"), Some(r"\\srv\partage\wt"));
    assert_eq!(find("core", "excludesfile"), Some("//srv/partage/x"));
    assert_eq!(find("includeif", "path"), Some("a b"));
    assert_eq!(find("include", "path"), Some(""));
}

#[test]
fn a_plain_repository_leads_nowhere() {
    let dir = repo("plain");
    write(&dir, ".git/config", "[core]\n\tbare = false\n");
    assert!(!leaves(&dir, &dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_git_file_to_a_share_leads_out_a_local_one_does_not() {
    let dir = repo("gitdir");
    std::fs::remove_dir(dir.join(".git")).unwrap();
    write(&dir, ".git", "gitdir: //srv/partage/r.git\n");
    assert!(leaves(&dir, &dir));
    write(&dir, ".git", "gitdir: \\\\srv\\partage\\r.git\n");
    assert!(leaves(&dir, &dir));
    std::fs::create_dir_all(dir.join("ailleurs.git")).unwrap();
    write(&dir, ".git", "gitdir: ailleurs.git\n");
    assert!(!leaves(&dir, &dir));
    // (a linked worktree's common folder too)
    write(&dir, "ailleurs.git/commondir", "//srv/partage/commun.git\n");
    assert!(leaves(&dir, &dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_worktree_on_a_share_leads_out() {
    let dir = repo("worktree");
    write(
        &dir,
        ".git/config",
        "[core]\n\tworktree = //srv/partage/wt\n",
    );
    assert!(leaves(&dir, &dir));
    write(&dir, ".git/config", "[core]\n\tworktree = ../wt\n");
    assert!(!leaves(&dir, &dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_excludes_or_attributes_file_on_a_share_leads_out() {
    let dir = repo("excludes");
    write(
        &dir,
        ".git/config",
        "[core]\n\texcludesFile = \\\\\\\\srv\\\\partage\\\\x\n",
    );
    assert!(leaves(&dir, &dir));
    write(
        &dir,
        ".git/config",
        "[core]\n\tattributesFile = //srv/partage/a\n",
    );
    assert!(leaves(&dir, &dir));
    write(
        &dir,
        ".git/config",
        "[core]\n\texcludesFile = ~/.gitignore\n",
    );
    assert!(!leaves(&dir, &dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn alternates_on_a_share_lead_out_even_through_a_local_one() {
    let dir = repo("alternates");
    write(
        &dir,
        ".git/objects/info/alternates",
        "//srv/partage/objects\n",
    );
    assert!(leaves(&dir, &dir));
    write(
        &dir,
        ".git/objects/info/alternates",
        "\"\\\\\\\\srv\\\\partage\\\\objects\"\n",
    );
    assert!(leaves(&dir, &dir));
    // a local folder of objects, which borrows from a share in turn
    write(
        &dir,
        ".git/objects/info/alternates",
        "# comment\n../../autre/objects\n",
    );
    assert!(!leaves(&dir, &dir));
    write(
        &dir,
        "autre/objects/info/alternates",
        "//srv/partage/objects\n",
    );
    assert!(leaves(&dir, &dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_included_file_on_a_share_leads_out_and_a_local_one_is_read() {
    let dir = repo("include");
    write(
        &dir,
        ".git/config",
        "[include]\n\tpath = //srv/partage/cfg\n",
    );
    assert!(leaves(&dir, &dir));
    write(
        &dir,
        ".git/config",
        "[includeIf \"onbranch:main\"]\n\tpath = //srv/partage/cfg\n",
    );
    assert!(leaves(&dir, &dir));
    write(&dir, ".git/config", "[include]\n\tpath = local.cfg\n");
    write(&dir, ".git/local.cfg", "[core]\n\tbare = false\n");
    assert!(!leaves(&dir, &dir));
    write(
        &dir,
        ".git/local.cfg",
        "[core]\n\tworktree = //srv/partage/wt\n",
    );
    assert!(leaves(&dir, &dir));
    // (a loop of includes ends)
    write(&dir, ".git/local.cfg", "[include]\n\tpath = config\n");
    assert!(!leaves(&dir, &dir));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The folder itself on a share: what leads to that share is allowed, another share is not. On
/// Linux, `//tmp/…` is `/tmp/…`, and reads as the share `\\tmp\<folder>`.
#[cfg(unix)]
#[test]
fn on_a_share_the_same_share_is_allowed() {
    let dir = repo("same");
    let text = dir.to_string_lossy().into_owned();
    let mut names = text.trim_start_matches('/').splitn(3, '/');
    let (server, folder) = (names.next().unwrap(), names.next().unwrap());
    let on_share = PathBuf::from(format!("/{text}"));
    assert!(on_share.join(".git").is_dir(), "//… is the same folder");
    write(
        &dir,
        ".git/objects/info/alternates",
        &format!("//{server}/{folder}/autre/objects\n"),
    );
    assert!(!leaves(&on_share, &on_share));
    // (the same folder read as a local one: that share is another place)
    assert!(leaves(&dir, &dir));
    write(
        &dir,
        ".git/objects/info/alternates",
        "//srv/partage/objects\n",
    );
    assert!(leaves(&on_share, &on_share));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every index git writes, read: versions 2, 3 (an entry with extended flags) and 4 (names
/// cut against the one before), a split index, SHA-256 names.
#[test]
fn the_submodule_entries_of_every_index_git_writes() {
    let dir = with_submodule("index", "sha1");
    assert_eq!(gitlinks(&index_of(&dir), 20), Some(vec!["sub".to_string()]));
    // (an entry added with intent: extended flags, version 3)
    write(&dir, "later.txt", "b");
    git(&dir, &["add", "--intent-to-add", "later.txt"]);
    assert_eq!(
        u32::from_be_bytes(index_of(&dir)[4..8].try_into().unwrap()),
        3
    );
    assert_eq!(gitlinks(&index_of(&dir), 20), Some(vec!["sub".to_string()]));
    git(&dir, &["update-index", "--index-version", "4"]);
    assert_eq!(gitlinks(&index_of(&dir), 20), Some(vec!["sub".to_string()]));
    // (asked with --index-version in the same call, git writes no shared index)
    git(&dir, &["update-index", "--split-index"]);
    let shared: Vec<_> = std::fs::read_dir(dir.join(".git"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("sharedindex."))
        .collect();
    assert_eq!(shared.len(), 1, "a split index");
    let bytes = std::fs::read(shared[0].path()).unwrap();
    assert_eq!(gitlinks(&bytes, 20), Some(vec!["sub".to_string()]));
    assert!(gitlinks(&index_of(&dir), 20).is_some());
    let _ = std::fs::remove_dir_all(&dir);

    let dir = with_submodule("index256", "sha256");
    assert_eq!(gitlinks(&index_of(&dir), 32), Some(vec!["sub".to_string()]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// An index from a folder someone else wrote: anything git would not read gives `None`, never
/// a panic nor an endless walk.
#[test]
fn a_hostile_index_is_not_read() {
    let dir = with_submodule("hostile", "sha1");
    let good = index_of(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    let with = |at: usize, bytes: &[u8]| {
        let mut i = good.clone();
        i[at..at + bytes.len()].copy_from_slice(bytes);
        i
    };
    // cut anywhere
    for len in [0, 3, 11, 12, 40, 70, good.len() / 2, good.len() - 21] {
        assert_eq!(gitlinks(&good[..len], 20), None, "cut at {len}");
    }
    assert_eq!(gitlinks(&with(0, b"DIRX"), 20), None);
    for version in [0u32, 1, 5, u32::MAX] {
        assert_eq!(gitlinks(&with(4, &version.to_be_bytes()), 20), None);
    }
    assert_eq!(
        gitlinks(&with(8, &u32::MAX.to_be_bytes()), 20),
        None,
        "a count too large"
    );
    // an extension git must know and does not, before the checksum
    let mut unknown = good[..good.len() - 20].to_vec();
    unknown.extend_from_slice(b"ZZZZ\0\0\0\0");
    unknown.extend_from_slice(&good[good.len() - 20..]);
    assert_eq!(gitlinks(&unknown, 20), None);
    // an optional one is passed over; a size past the end is not
    let mut optional = good[..good.len() - 20].to_vec();
    optional.extend_from_slice(b"zzzz\0\0\0\x02ab");
    optional.extend_from_slice(&good[good.len() - 20..]);
    assert!(gitlinks(&optional, 20).is_some());
    let mut huge = good[..good.len() - 20].to_vec();
    huge.extend_from_slice(b"zzzz\xff\xff\xff\xff");
    huge.extend_from_slice(&good[good.len() - 20..]);
    assert_eq!(gitlinks(&huge, 20), None);
    // version 4: a cut longer than the name before, a length that never ends
    let mut v4 = b"DIRC\0\0\0\x04\0\0\0\x01".to_vec();
    v4.extend_from_slice(&[0; 62]);
    let long_cut = [v4.clone(), vec![5], b"x\0".to_vec(), vec![0; 20]].concat();
    assert_eq!(gitlinks(&long_cut, 20), None);
    let endless = [v4, vec![0xff; 64]].concat();
    assert_eq!(gitlinks(&endless, 20), None);
}

/// A submodule whose `.git` leads to a share: git is not run, though git would read it
/// whatever --ignore-submodules says; a submodule that stays here does not stop it.
#[test]
fn a_submodule_on_a_share_leads_out() {
    let dir = with_submodule("submodule", "sha1");
    assert!(!leaves(&dir, &dir), "a submodule without its folder's .git");
    write(&dir, "sub/.git", "gitdir: //srv/partage/sub.git\n");
    assert!(leaves(&dir, &dir));
    std::fs::create_dir_all(dir.join(".git/modules/sub")).unwrap();
    write(&dir, "sub/.git", "gitdir: ../.git/modules/sub\n");
    assert!(!leaves(&dir, &dir));
    write(
        &dir,
        ".git/modules/sub/objects/info/alternates",
        "//srv/partage/objects\n",
    );
    assert!(leaves(&dir, &dir));
    // an index git cannot read: no git
    std::fs::write(dir.join(".git/index"), b"DIRC\0\0\0\x09").unwrap();
    std::fs::remove_file(dir.join(".git/modules/sub/objects/info/alternates")).unwrap();
    assert!(leaves(&dir, &dir));
    let _ = std::fs::remove_dir_all(&dir);
}

/// On Linux, `//tmp/…` is `/tmp/…` and reads as a share: a link to it is a link to a share.
#[cfg(unix)]
fn on_a_share(path: &Path) -> PathBuf {
    let shared = PathBuf::from(format!("/{}", path.display()));
    assert!(matches!(place(&shared.to_string_lossy()), Place::Share(_)));
    shared
}

/// Links (review-qa's probe): the text of a path is not where it leads. A `.git`, a config,
/// the objects, an included file or an index linked to a share lead out; a link that stays
/// here does not; a loop of links ends.
#[cfg(unix)]
#[test]
fn a_link_to_a_share_leads_out() {
    use std::os::unix::fs::symlink;
    let base = repo("links");
    let _ = std::fs::remove_dir_all(base.join(".git"));
    let real = base.join("elsewhere/real.git");
    write(&real, "config", "[core]\n\tbare = false\n");
    let root = base.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    // the .git itself
    symlink(on_a_share(&real), root.join(".git")).unwrap();
    assert!(leaves(&root, &root), "a .git linked to a share");
    // the same, through a link that stays here: allowed
    std::fs::remove_file(root.join(".git")).unwrap();
    symlink("../elsewhere/real.git", root.join(".git")).unwrap();
    assert!(!leaves(&root, &root), "a .git linked here");
    // a config, an included file, the objects, the index
    let shared_cfg = base.join("elsewhere/shared.cfg");
    write(&base, "elsewhere/shared.cfg", "[core]\n\tbare = false\n");
    for name in ["config", "local.cfg", "objects", "index"] {
        let dir = repo(&format!("links-{name}"));
        write(&dir, ".git/config", "[include]\n\tpath = local.cfg\n");
        write(&dir, ".git/local.cfg", "[core]\n\tbare = false\n");
        assert!(!leaves(&dir, &dir), "{name}: before");
        let at = dir.join(".git").join(name);
        let _ = std::fs::remove_file(&at);
        symlink(on_a_share(&shared_cfg), &at).unwrap();
        assert!(leaves(&dir, &dir), "{name} linked to a share");
        let _ = std::fs::remove_dir_all(&dir);
    }
    // a folder on the way
    let dir = repo("links-folder");
    std::fs::create_dir_all(base.join("elsewhere/info")).unwrap();
    write(&base, "elsewhere/info/alternates", "# none\n");
    std::fs::create_dir_all(dir.join(".git/objects")).unwrap();
    symlink(
        on_a_share(&base.join("elsewhere/info")),
        dir.join(".git/objects/info"),
    )
    .unwrap();
    assert!(leaves(&dir, &dir), "objects/info linked to a share");
    let _ = std::fs::remove_dir_all(&dir);
    // a loop
    std::fs::remove_file(root.join(".git")).unwrap();
    symlink("a", root.join("b")).unwrap();
    symlink("b", root.join("a")).unwrap();
    symlink("a", root.join(".git")).unwrap();
    assert!(leaves(&root, &root), "a loop of links");
    let _ = std::fs::remove_dir_all(&base);
}
