//! Decision 209: the paths a repository's files give, read without git, and the shares they
//! lead to. No share is needed: the text of the path tells where it leads.

use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(unix)]
use super::submodules;
use super::{Place, entries, gitlinks, place};

/// The guard as the engine runs it: all but the index; then the index, at the size of names
/// git tells for the repository (20 when git does not take the folder for one, as the bare
/// `.git` folders of these tests: its index is not there to read).
fn leaves(dir: &Path, root: &Path) -> bool {
    if super::leaves(dir, root, None) {
        return true;
    }
    let told = Command::new("git")
        .args(["rev-parse", "--show-object-format"])
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| o.stdout);
    let hash = if told.as_deref().map(<[u8]>::trim_ascii) == Some(b"sha256".as_slice()) {
        32
    } else {
        20
    };
    super::leaves(dir, root, Some(hash))
}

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
[core \"x\"]
\tattributesfile = elsewhere
[Extensions \"Z\\\"q\"]
\tobjectformat = sha256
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
    assert_eq!(find("includeif.gitdir:~/w/", "path"), Some("a b"));
    assert_eq!(find("include", "path"), Some(""));
    // (a subsection is part of the name, as written: `[core "x"]` is not `core`)
    assert_eq!(find("core", "attributesfile"), None);
    assert_eq!(find("core.x", "attributesfile"), Some("elsewhere"));
    assert_eq!(find("extensions.Z\"q", "objectformat"), Some("sha256"));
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
    assert_eq!(gitlinks(&index_of(&dir), 20), Some(vec![b"sub".to_vec()]));
    // (an entry added with intent: extended flags, version 3)
    write(&dir, "later.txt", "b");
    git(&dir, &["add", "--intent-to-add", "later.txt"]);
    assert_eq!(
        u32::from_be_bytes(index_of(&dir)[4..8].try_into().unwrap()),
        3
    );
    assert_eq!(gitlinks(&index_of(&dir), 20), Some(vec![b"sub".to_vec()]));
    git(&dir, &["update-index", "--index-version", "4"]);
    assert_eq!(gitlinks(&index_of(&dir), 20), Some(vec![b"sub".to_vec()]));
    // (asked with --index-version in the same call, git writes no shared index)
    git(&dir, &["update-index", "--split-index"]);
    let shared: Vec<_> = std::fs::read_dir(dir.join(".git"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("sharedindex."))
        .collect();
    assert_eq!(shared.len(), 1, "a split index");
    let bytes = std::fs::read(shared[0].path()).unwrap();
    assert_eq!(gitlinks(&bytes, 20), Some(vec![b"sub".to_vec()]));
    assert!(gitlinks(&index_of(&dir), 20).is_some());
    let _ = std::fs::remove_dir_all(&dir);

    let dir = with_submodule("index256", "sha256");
    assert_eq!(gitlinks(&index_of(&dir), 32), Some(vec![b"sub".to_vec()]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// An index from a folder someone else wrote: anything git would not read gives `None`, never
/// a panic nor an endless walk.
#[test]
fn a_hostile_index_is_not_read() {
    let dir = with_submodule("hostile", "sha1");
    let good = index_of(&dir);
    // (git's own reading of an index: it lists it or refuses it)
    let git_reads = |index: &[u8]| {
        std::fs::write(dir.join(".git/index"), index).unwrap();
        Command::new("git")
            .args(["ls-files", "-s"])
            .current_dir(&dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap()
            .status
            .success()
    };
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
    // an extension git must know and does not, before the checksum: not starting with a
    // capital (git: « index uses zzzz extension, which we do not understand »)
    let ext = |bytes: &[u8]| with_checksum([&good[..good.len() - 20], bytes].concat());
    let unknown = ext(b"zzzz\0\0\0\0");
    assert_eq!(gitlinks(&unknown, 20), None);
    assert!(!git_reads(&unknown), "git refuses it too");
    // an optional one, starting with a capital, is passed over (git: « ignoring ZZZZ
    // extension »); a size past the end is not
    let optional = ext(b"ZZZZ\0\0\0\x02ab");
    assert_eq!(gitlinks(&optional, 20), Some(vec![b"sub".to_vec()]));
    assert!(git_reads(&optional), "git reads it too");
    let huge = ext(b"ZZZZ\xff\xff\xff\xff");
    assert_eq!(gitlinks(&huge, 20), None);
    let _ = std::fs::remove_dir_all(&dir);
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

/// The fixed part of an index entry (version 2): times, ids and sizes at zero, then the hash
/// and the flags.
#[cfg(unix)]
fn entry(mode: u32, hash: &[u8], flags: u16) -> Vec<u8> {
    let mut e = vec![0; 24];
    e.extend_from_slice(&mode.to_be_bytes());
    e.extend_from_slice(&[0; 12]);
    e.extend_from_slice(hash);
    e.extend_from_slice(&flags.to_be_bytes());
    e
}

/// `body` with its SHA-1 after it, as git writes it.
fn with_checksum(mut body: Vec<u8>) -> Vec<u8> {
    use sha1::Digest;
    let sum = sha1::Sha1::digest(&body);
    body.extend_from_slice(&sum);
    body
}

/// `body` with its SHA-256 after it.
#[cfg(unix)]
fn with_sha256(mut body: Vec<u8>) -> Vec<u8> {
    use sha1::Digest;
    let sum = sha2::Sha256::digest(&body);
    body.extend_from_slice(&sum);
    body
}

#[cfg(unix)]
fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

/// Review-qa's index (M1, 9a73bff0): git reads its first name by the length its flags give,
/// 100 bytes holding a NUL; read up to that NUL, the rest looks like an ordinary entry and an
/// optional extension, and the submodule `sub` git sees after it is not seen.
#[cfg(unix)]
fn out_of_step(head: &[u8]) -> Vec<u8> {
    let mut out = b"DIRC\0\0\0\x02\0\0\0\x02".to_vec();
    let mut first = entry(0o100644, &[0x11; 20], 100);
    let mut name = vec![0u8; 100];
    name[0] = b'a';
    // (where a reader stopping at the NUL would take the next entry: 2 bytes into the name)
    name[2 + 24..2 + 28].copy_from_slice(&0o100644u32.to_be_bytes());
    name[2 + 60..2 + 62].copy_from_slice(&1u16.to_be_bytes());
    name[2 + 62] = b'x';
    // (and, past it, an optional extension running up to git's end of the entries)
    name[66..70].copy_from_slice(b"ZZZZ");
    name[70..74].copy_from_slice(&104u32.to_be_bytes());
    first.extend_from_slice(&name);
    first.resize(168, 0);
    out.extend_from_slice(&first);
    let mut sub = entry(0o160000, head, 3);
    sub.extend_from_slice(b"sub");
    sub.resize(72, 0);
    out.extend_from_slice(&sub);
    assert_eq!(out.len(), 252);
    with_checksum(out)
}

/// An index of one submodule entry named `name`, as git would lay it out.
#[cfg(unix)]
fn one_submodule(head: &[u8], name: &[u8]) -> Vec<u8> {
    let mut out = b"DIRC\0\0\0\x02\0\0\0\x01".to_vec();
    let mut e = entry(0o160000, head, u16::try_from(name.len()).unwrap());
    e.extend_from_slice(name);
    e.resize((62 + name.len() + 8) & !7, 0);
    out.extend_from_slice(&e);
    with_checksum(out)
}

/// Review-qa's second index (M1, 2cf23639): read with names of objects of 20 bytes, as git
/// reads it in a SHA-1 repository, a file then the submodule `sub`; read with 32, two other
/// files and an optional extension running to the end, all inside the first name.
#[cfg(unix)]
fn out_of_step_by_hash(head: &[u8]) -> Vec<u8> {
    with_checksum(by_hash_entries(head, 156))
}

/// The same, with `junk` bytes (fewer than 8) after the entries, before the checksum: git lets
/// them go (review-qa's `hashjunk`); read with 32, the extension runs over them.
#[cfg(unix)]
fn out_of_step_by_hash_then(head: &[u8], junk: usize) -> Vec<u8> {
    let mut out = by_hash_entries(head, u32::try_from(156 + junk).unwrap());
    out.extend(std::iter::repeat_n(0xab, junk));
    with_checksum(out)
}

/// Review-qa's `sha256sum` (M1 of b64911ba): the same entries in a SHA-1 repository, then an
/// optional extension git passes over, running into the end; the file ends with the SHA-256 of
/// what comes before, so that read with 32 it is whole: two files and an extension, no
/// submodule. git does not check the checksum: it reads with 20 and sees `sub`.
#[cfg(unix)]
fn sha256_ended(head: &[u8]) -> Vec<u8> {
    let mut out = by_hash_entries(head, 180);
    out.extend_from_slice(b"ZZZZ");
    out.extend_from_slice(&16u32.to_be_bytes());
    out.resize(360, 0);
    with_sha256(out)
}

/// The 348 bytes of entries of [`out_of_step_by_hash`], its extension read with 32 being
/// `size` bytes long.
#[cfg(unix)]
fn by_hash_entries(head: &[u8], size: u32) -> Vec<u8> {
    let mut out = b"DIRC\0\0\0\x02\0\0\0\x02".to_vec();
    let mut first = entry(0o100644, &[0x11; 20], 200);
    let mut name = vec![b'q'; 200];
    // (offsets in the name, which starts at 74 in the file)
    name[10..12].copy_from_slice(&4u16.to_be_bytes());
    name[12..16].copy_from_slice(b"abcd");
    name[16] = 0;
    name[18..90].fill(0);
    name[18 + 24..18 + 28].copy_from_slice(&0o100644u32.to_be_bytes());
    name[18 + 72..18 + 74].copy_from_slice(&1u16.to_be_bytes());
    name[18 + 74] = b'x';
    name[18 + 75] = 0;
    name[98..102].copy_from_slice(b"ZZZZ");
    name[102..106].copy_from_slice(&size.to_be_bytes());
    first.extend_from_slice(&name);
    first.resize(264, 0);
    out.extend_from_slice(&first);
    let mut sub = entry(0o160000, head, 3);
    sub.extend_from_slice(b"sub");
    sub.resize(72, 0);
    out.extend_from_slice(&sub);
    assert_eq!(out.len(), 348);
    out
}

/// The size of names is the one git reads the index with, which it takes from the
/// repository's format, not from the index's checksum (git does not check it): an index of a
/// SHA-1 repository ending with a SHA-256 (review-qa's `sha256sum`, M1 of b64911ba) is read
/// with 20, its checksum is not one of that size, and it is refused, its submodule never
/// hidden by a read with 32.
#[cfg(unix)]
#[test]
fn the_size_of_names_is_git_s_and_a_checksum_of_another_size_refuses() {
    let dir = with_submodule("sha256sum", "sha1");
    let head = hex(&git(&dir, &["rev-parse", "HEAD"]));
    let index = sha256_ended(&head);
    // (read with 32, whole and without a submodule: what a size taken from the checksum read)
    assert_eq!(gitlinks(&index, 32), Some(vec![]));
    assert_eq!(gitlinks(&index, 20), Some(vec![b"sub".to_vec()]));
    std::fs::write(dir.join(".git/index"), &index).unwrap();
    assert!(
        git(&dir, &["ls-files", "-s"]).contains("160000"),
        "git sees the submodule"
    );
    assert_eq!(git(&dir, &["rev-parse", "--show-object-format"]), "sha1");
    assert_eq!(submodules(&index, 20), None);
    write(&dir, "sub/.git", "gitdir: //srv/partage/sub.git\n");
    assert!(leaves(&dir, &dir), "its .git on a share");
    std::fs::remove_file(dir.join("sub/.git")).unwrap();
    assert!(leaves(&dir, &dir), "refused, whatever lies there");
    // (bytes git lets go before its checksum, review-qa's `hashjunk`: the read fails, refused)
    let junk = out_of_step_by_hash_then(&head, 4);
    assert_eq!(gitlinks(&junk, 20), None);
    assert_eq!(submodules(&junk, 20), None);
    // (a checksum of the right size, but wrong: refused too)
    let mut wrong = out_of_step_by_hash(&head);
    assert_eq!(submodules(&wrong, 20), Some(vec!["sub".to_string()]));
    let last = wrong.len() - 1;
    wrong[last] ^= 1;
    assert_eq!(submodules(&wrong, 20), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A SHA-256 repository: git tells 32, and a submodule whose `.git` leads to a share is seen
/// (review-qa's m1 of 9a65b1ee: no test held the read with 32).
#[cfg(unix)]
#[test]
fn a_submodule_of_a_sha256_repository_on_a_share_leads_out() {
    let dir = with_submodule("sha256-sub", "sha256");
    assert_eq!(gitlinks(&index_of(&dir), 20), None);
    assert_eq!(
        submodules(&index_of(&dir), 32),
        Some(vec!["sub".to_string()])
    );
    assert!(!leaves(&dir, &dir), "a submodule without its folder's .git");
    write(&dir, "sub/.git", "gitdir: //srv/partage/sub.git\n");
    assert!(leaves(&dir, &dir), "its .git on a share");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `index.skipHash`: git writes a checksum of zeros; the index is read at git's size.
#[cfg(unix)]
#[test]
fn an_index_without_its_checksum_is_read_at_git_s_size() {
    let dir = with_submodule("skiphash", "sha1");
    git(
        &dir,
        &[
            "-c",
            "index.skipHash=true",
            "update-index",
            "--force-write-index",
        ],
    );
    let index = index_of(&dir);
    assert!(
        index[index.len() - 20..].iter().all(|&b| b == 0),
        "git skips it"
    );
    assert!(git(&dir, &["ls-files", "-s"]).contains("160000"));
    assert_eq!(submodules(&index, 20), Some(vec!["sub".to_string()]));
    write(&dir, "sub/.git", "gitdir: //srv/partage/sub.git\n");
    assert!(leaves(&dir, &dir), "its .git on a share");
    std::fs::remove_file(dir.join("sub/.git")).unwrap();
    assert!(!leaves(&dir, &dir), "read: a submodule without its .git");
    // (review-qa's `hashjunk`, its checksum zeroed: the read fails, refused)
    let head = hex(&git(&dir, &["rev-parse", "HEAD"]));
    let mut junk = out_of_step_by_hash_then(&head, 4);
    let at = junk.len() - 20;
    junk[at..].fill(0);
    assert_eq!(submodules(&junk, 20), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An index is cut where git cuts it, by the lengths its flags tell (a NUL within a name is
/// git's to keep), and read with names of objects of the size git tells: the submodules git
/// sees are seen, whatever is written in the config that git does not take for the size
/// (review-qa's two indexes made to be read otherwise than git).
#[cfg(unix)]
#[test]
fn an_index_is_read_where_git_cuts_it_whatever_the_size_of_names() {
    for (name, index) in [
        ("by-length", out_of_step as fn(&[u8]) -> Vec<u8>),
        ("by-hash", out_of_step_by_hash),
    ] {
        let dir = with_submodule(name, "sha1");
        let head = hex(&git(&dir, &["rev-parse", "HEAD"]));
        std::fs::write(dir.join(".git/index"), index(&head)).unwrap();
        assert!(
            git(&dir, &["ls-files", "-s"]).contains("160000"),
            "{name}: git sees the submodule"
        );
        assert!(
            submodules(&index_of(&dir), 20).is_some_and(|s| s.contains(&"sub".to_string())),
            "{name}: and so does Hold"
        );
        // (whatever the config says of the names' size, in a subsection or not)
        let config = std::fs::read_to_string(dir.join(".git/config")).unwrap();
        for extra in ["", "[extensions \"z\"]\n\tobjectformat = sha256\n"] {
            write(&dir, ".git/config", &format!("{config}{extra}"));
            write(&dir, "sub/.git", "gitdir: //srv/partage/sub.git\n");
            assert!(leaves(&dir, &dir), "{name}: the submodule leads out");
            std::fs::remove_file(dir.join("sub/.git")).unwrap();
            assert!(!leaves(&dir, &dir), "{name}: one without its .git");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    // (0xFFF: the name up to its NUL; a submodule's name holding a NUL: not one git writes)
    let head = [0x22; 20];
    let mut long = one_submodule(&head, b"sub");
    long[72..74].copy_from_slice(&0xFFFu16.to_be_bytes());
    assert_eq!(gitlinks(&long, 20), Some(vec![b"sub".to_vec()]));
    assert_eq!(submodules(&one_submodule(&head, b"s\0b"), 20), None);
}

/// M2: a submodule's path git would never write (absolute, on a share, through `..`, with a
/// drive, `\` or `.git`) refuses the index before anything is looked at; the place it names is
/// never touched, whatever lies there.
#[cfg(unix)]
#[test]
fn a_submodule_path_git_would_not_write_is_refused_unread() {
    let dir = with_submodule("bad-path", "sha1");
    let head = hex(&git(&dir, &["rev-parse", "HEAD"]));
    let far = std::env::temp_dir().join(format!("hold-reach-far-{}", std::process::id()));
    std::fs::create_dir_all(far.join("sub")).unwrap();
    let shared = format!("/{}/sub", far.display());
    let absolute = format!("{}/sub", far.display());
    for name in [
        shared.as_str(),
        absolute.as_str(),
        "../sub",
        "a/../sub",
        "./sub",
        "a//sub",
        "C:/sub",
        r"a\sub",
        ".git/sub",
        "a/.GIT",
    ] {
        let index = one_submodule(&head, name.as_bytes());
        assert_eq!(submodules(&index, 20), None, "{name}");
        std::fs::write(dir.join(".git/index"), &index).unwrap();
        // (with a .git there or none: the same answer, so it was not looked at)
        std::fs::write(far.join("sub/.git"), "nothing\n").unwrap();
        assert!(leaves(&dir, &dir), "{name}, a .git there");
        std::fs::remove_file(far.join("sub/.git")).unwrap();
        assert!(leaves(&dir, &dir), "{name}, none there");
    }
    // (the negative control: a path git writes)
    std::fs::write(dir.join(".git/index"), one_submodule(&head, b"deps/sub")).unwrap();
    assert!(!leaves(&dir, &dir));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&far);
}

/// What git itself makes inside a repository's folder (branches with /, a linked worktree, a
/// submodule's repository in modules/, packed refs, logs) holds no link: the guard lets it be.
#[test]
fn what_git_makes_in_a_repository_leads_nowhere() {
    let dir = with_submodule("made", "sha1");
    git(&dir, &["branch", "a/b/c/d"]);
    git(&dir, &["pack-refs", "--all"]);
    git(&dir, &["branch", "e/f"]);
    let tree = dir.with_file_name(format!(
        "{}-tree",
        dir.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_dir_all(&tree);
    git(
        &dir,
        &["worktree", "add", "-q", &tree.to_string_lossy(), "e/f"],
    );
    std::fs::create_dir_all(dir.join(".git/modules/sub/refs/heads")).unwrap();
    write(&dir, ".git/modules/sub/HEAD", "ref: refs/heads/main\n");
    assert!(!leaves(&dir, &dir), "the repository");
    assert!(!leaves(&tree, &tree), "its linked worktree");
    git(
        &dir,
        &["worktree", "remove", "--force", &tree.to_string_lossy()],
    );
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
    // what git reads besides (review e0edf02b): HEAD, refs, packed-refs, logs, info/exclude, a
    // branch deep in refs; linked to a share or not, a link inside the repository's folder
    // leads out (git makes none there)
    for (name, linked) in [
        ("HEAD", "HEAD"),
        ("refs", "refs"),
        ("packed-refs", "packed-refs"),
        ("logs", "logs"),
        ("exclude", "info/exclude"),
        ("deep", "refs/heads/a/b/c"),
    ] {
        for to_a_share in [true, false] {
            let dir = repo(&format!("links-{name}-{to_a_share}"));
            write(&dir, ".git/HEAD", "ref: refs/heads/main\n");
            write(&dir, ".git/refs/heads/a/b/keep", "0\n");
            write(&dir, ".git/info/keep", "");
            write(&dir, ".git/logs/HEAD", "");
            assert!(!leaves(&dir, &dir), "{name}: before");
            let at = dir.join(".git").join(linked);
            let _ = std::fs::remove_file(&at);
            let _ = std::fs::remove_dir_all(&at);
            let target = base.join("elsewhere").join(name);
            std::fs::create_dir_all(&target).unwrap();
            let target = if to_a_share {
                on_a_share(&target)
            } else {
                target
            };
            symlink(&target, &at).unwrap();
            assert!(
                leaves(&dir, &dir),
                "{linked} linked (to a share: {to_a_share})"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    // a loop
    std::fs::remove_file(root.join(".git")).unwrap();
    symlink("a", root.join("b")).unwrap();
    symlink("b", root.join("a")).unwrap();
    symlink("a", root.join(".git")).unwrap();
    assert!(leaves(&root, &root), "a loop of links");
    let _ = std::fs::remove_dir_all(&base);
}
