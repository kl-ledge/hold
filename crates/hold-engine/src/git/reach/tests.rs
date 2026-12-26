//! Decision 209: the paths a repository's files give, read without git, and the shares they
//! lead to. No share is needed: the text of the path tells where it leads.

use std::path::{Path, PathBuf};

use super::{Place, entries, leaves, place};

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
