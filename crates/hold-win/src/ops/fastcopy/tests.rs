// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/fastcopy.rs at 00303a5 (its tests), adapted for Hold.

//! The copy engine against real folders, each made by the test in the temp folder.

use super::*;
use std::os::windows::fs::MetadataExt;
use std::sync::atomic::AtomicBool;

/// A folder of the test's own, removed (read-only flags cleared first) when dropped.
struct Scratch(PathBuf);

impl Scratch {
    /// A folder no other test has, even one that gives the same `name`.
    fn new(name: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let b = std::env::temp_dir().join(format!("hold-copy-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        Scratch(b)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let mut stack = vec![self.0.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if let Ok(m) = std::fs::symlink_metadata(&p) {
                    let mut perm = m.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    perm.set_readonly(false);
                    let _ = std::fs::set_permissions(&p, perm);
                    if m.is_dir() {
                        stack.push(p);
                    }
                }
            }
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tracker() -> Tracker {
    Tracker::new(Box::new(|_, _, _| {}), Arc::new(AtomicBool::new(false)))
}

fn answering(r: Resolve) -> Tracker {
    let mut t = tracker();
    t.ask = Some(Box::new(move |c| Some(vec![r.clone(); c.len()])));
    t
}

/// An `ask` that fails the test: nothing may be asked.
fn never_asking() -> Tracker {
    let mut t = tracker();
    t.ask = Some(Box::new(|c| panic!("nothing should be asked: {c:?}")));
    t
}

fn tree(root: &Path) {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root.join("a/b/c")).unwrap();
    std::fs::create_dir_all(root.join("dossier vide")).unwrap();
    std::fs::write(root.join("racine.txt"), b"bonjour").unwrap();
    std::fs::write(root.join("a/vide.dat"), b"").unwrap();
    let big: Vec<u8> = (0..3_000_000u32).map(|i| (i * 31 % 251) as u8).collect();
    std::fs::write(root.join("a/b/gros.bin"), &big).unwrap();
    for i in 0..300 {
        std::fs::write(
            root.join(format!("a/b/c/f{i}.txt")),
            format!("fichier {i}").repeat(i + 1),
        )
        .unwrap();
    }
}

/// Same names, bytes and modification times, all the way down.
fn same(a: &Path, b: &Path) {
    let ma = std::fs::metadata(a).unwrap();
    let mb = std::fs::metadata(b).unwrap();
    assert_eq!(ma.is_dir(), mb.is_dir(), "{}", b.display());
    if ma.is_dir() {
        let names = |d: &Path| {
            let mut v: Vec<_> = std::fs::read_dir(d)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            v.sort();
            v
        };
        let na = names(a);
        assert_eq!(na, names(b), "{}", b.display());
        for n in na {
            same(&a.join(&n), &b.join(&n));
        }
    } else {
        assert_eq!(
            std::fs::read(a).unwrap(),
            std::fs::read(b).unwrap(),
            "{}",
            b.display()
        );
        assert_eq!(
            ma.modified().unwrap(),
            mb.modified().unwrap(),
            "{}",
            b.display()
        );
    }
}

/// Same names and bytes all the way down (two trees made apart: their times differ).
fn same_content(a: &Path, b: &Path) {
    if a.is_dir() {
        let names = |d: &Path| {
            let mut v: Vec<_> = std::fs::read_dir(d)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            v.sort();
            v
        };
        let na = names(a);
        assert_eq!(na, names(b), "{}", b.display());
        for n in na {
            same_content(&a.join(&n), &b.join(&n));
        }
    } else {
        assert_eq!(
            std::fs::read(a).unwrap(),
            std::fs::read(b).unwrap(),
            "{}",
            b.display()
        );
    }
}

fn parts_left(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".holdpart"))
        .count()
}

const HIDDEN: u32 = 0x2;
const READONLY: u32 = 0x1;

fn attrs(p: &Path) -> u32 {
    std::fs::symlink_metadata(p).unwrap().file_attributes() & (HIDDEN | READONLY)
}

#[test]
fn copies_tree_with_times_and_attributes() {
    let b = Scratch::new("attrs");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    tree(&src);
    std::fs::create_dir_all(&dst).unwrap();
    // a hidden file, a read-only file, a hidden folder, and an old modification time
    let hidden = src.join("a/caché.txt");
    std::fs::write(&hidden, b"h").unwrap();
    std::process::Command::new("attrib")
        .arg("+h")
        .arg(&hidden)
        .status()
        .unwrap();
    let ro = src.join("lecture seule.txt");
    std::fs::write(&ro, b"ro").unwrap();
    let mut perm = std::fs::metadata(&ro).unwrap().permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&ro, perm).unwrap();
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
    std::fs::File::options()
        .write(true)
        .open(src.join("racine.txt"))
        .unwrap()
        .set_modified(old)
        .unwrap();
    std::process::Command::new("attrib")
        .arg("+h")
        .arg(src.join("a/b"))
        .status()
        .unwrap();
    let t = Arc::new(tracker());
    assert!(transfer(Transfer::Copy, std::slice::from_ref(&src), &dst, t.clone()).unwrap());
    same(&src, &dst.join("source"));
    assert_eq!(
        std::fs::metadata(dst.join("source/racine.txt"))
            .unwrap()
            .modified()
            .unwrap(),
        old
    );
    assert_eq!(attrs(&dst.join("source/a/caché.txt")), HIDDEN);
    assert_eq!(attrs(&dst.join("source/lecture seule.txt")), READONLY);
    assert_eq!(
        attrs(&dst.join("source/a/b")) & HIDDEN,
        HIDDEN,
        "the folder's own"
    );
    assert_eq!(
        *lock(&t.results),
        vec![(src.clone(), dst.join("source"))],
        "one pair for the folder"
    );
    assert_eq!(
        t.bytes.get(),
        (0, 0),
        "the byte count is cleared at the end"
    );
}

#[test]
fn move_same_volume_is_rename() {
    let b = Scratch::new("rename");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    tree(&src);
    std::fs::create_dir_all(&dst).unwrap();
    let lone = b.0.join("seul.txt");
    std::fs::write(&lone, b"seul").unwrap();
    let (id_dir, id_file) = (file_id(&src).unwrap(), file_id(&lone).unwrap());
    let t = Arc::new(tracker());
    assert!(
        transfer(
            Transfer::Move,
            &[src.clone(), lone.clone()],
            &dst,
            t.clone()
        )
        .unwrap()
    );
    assert!(!src.exists() && !lone.exists());
    assert_eq!(
        file_id(&dst.join("source")),
        Some(id_dir),
        "the same folder, renamed"
    );
    assert_eq!(
        file_id(&dst.join("seul.txt")),
        Some(id_file),
        "the same file, renamed"
    );
    let mut res = lock(&t.results).clone();
    res.sort();
    let mut want = vec![(src, dst.join("source")), (lone, dst.join("seul.txt"))];
    want.sort();
    assert_eq!(res, want);
}

/// The way of a move onto another volume (copy, check, remove), taken on one volume: each
/// source goes only once its copy has its size and time.
#[test]
fn move_other_volume_deletes_source_after_check() {
    let b = Scratch::new("crossmove");
    let (src, keep, dst) = (b.0.join("source"), b.0.join("référence"), b.0.join("cible"));
    tree(&src);
    tree(&keep);
    std::fs::create_dir_all(&dst).unwrap();
    let t = Arc::new(tracker());
    let out = execute(
        std::slice::from_ref(&src),
        &dst,
        &t,
        8,
        false,
        HashSet::new(),
    );
    assert!(src.exists(), "nothing is removed before the check");
    assert!(finish(Transfer::Move, std::slice::from_ref(&src), &dst, &t, out).unwrap());
    assert!(!src.exists(), "the source and its emptied folders are gone");
    same_content(&keep, &dst.join("source"));

    // a copy that does not match: its source stays, the others go, and it is said
    tree(&src);
    let dst2 = b.0.join("cible 2");
    std::fs::create_dir_all(&dst2).unwrap();
    let out = execute(
        std::slice::from_ref(&src),
        &dst2,
        &t,
        8,
        false,
        HashSet::new(),
    );
    std::fs::write(dst2.join("source/racine.txt"), b"autre longueur").unwrap();
    let e = finish(Transfer::Move, std::slice::from_ref(&src), &dst2, &t, out)
        .expect_err("a copy did not match");
    assert_eq!(
        e.downcast_ref::<NotVerified>().map(|n| n
            .differs
            .iter()
            .map(|(s, _)| s.clone())
            .collect::<Vec<_>>()),
        Some(vec![src.join("racine.txt")])
    );
    assert_eq!(std::fs::read(src.join("racine.txt")).unwrap(), b"bonjour");
    assert!(!src.join("a").exists(), "the checked ones went");
}

/// The same with a real second volume: `HOLD_TEST_OTHER_VOLUME` names a folder there (by
/// hand: `set HOLD_TEST_OTHER_VOLUME=D:\temp`).
#[test]
fn move_to_a_real_second_volume() {
    let Some(other) = std::env::var_os("HOLD_TEST_OTHER_VOLUME").map(PathBuf::from) else {
        eprintln!("NOT RUN: set HOLD_TEST_OTHER_VOLUME to a folder on another volume");
        return;
    };
    let b = Scratch::new("othervolume");
    let src = b.0.join("source");
    tree(&src);
    let keep = b.0.join("référence");
    tree(&keep);
    let there = other.join(format!("hold-copy-othervolume-{}", std::process::id()));
    std::fs::create_dir_all(&there).unwrap();
    let there = Scratch(there);
    assert!(
        !same_volume(&src, &there.0),
        "HOLD_TEST_OTHER_VOLUME is on this volume"
    );
    assert!(
        transfer(
            Transfer::Move,
            std::slice::from_ref(&src),
            &there.0,
            Arc::new(tracker())
        )
        .unwrap()
    );
    assert!(!src.exists());
    same_content(&keep, &there.0.join("source"));
}

/// Two sources of one name moved together, one of them from another volume, « Replace » given for
/// all beforehand: the second is kept beside the first, as on one volume, and never replaces it.
#[test]
fn a_source_from_another_volume_does_not_replace_the_other() {
    let Some(other) = std::env::var_os("HOLD_TEST_OTHER_VOLUME").map(PathBuf::from) else {
        eprintln!("NOT RUN: set HOLD_TEST_OTHER_VOLUME to a folder on another volume");
        return;
    };
    let b = Scratch::new("two-volumes");
    let far = other.join(format!("hold-copy-two-volumes-{}", std::process::id()));
    let far = Scratch(far);
    let dst = b.0.join("cible");
    let dirs = [b.0.join("un"), far.0.join("deux"), dst.clone()];
    for there in [true, false] {
        for (dir, text) in dirs.iter().zip(["un", "deux", "ancien"]) {
            let _ = std::fs::remove_dir_all(dir);
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("a.txt"), text).unwrap();
        }
        if !there {
            std::fs::remove_file(dst.join("a.txt")).unwrap();
        }
        let sources = [dirs[0].join("a.txt"), dirs[1].join("a.txt")];
        assert!(!same_volume(&sources[0], &sources[1]));
        let t = Arc::new(answering(Resolve::Replace));
        assert!(transfer(Transfer::Move, &sources, &dst, t).unwrap());
        let text = |n: &str| std::fs::read_to_string(dst.join(n)).unwrap_or_default();
        assert_eq!(
            [text("a.txt"), text("a (2).txt")],
            ["un", "deux"],
            "{there}"
        );
        assert!(sources.iter().all(|s| !s.exists()));
    }
}

/// A move from two volumes is made in two parts. What the first has just moved is not there to be
/// replaced by the second: a file, or a folder, of the same name goes beside it, as on one volume.
/// (Both parts are run here on one disk; `hold-engine` has the same with a share.)
#[test]
fn the_second_part_of_a_move_goes_beside_the_first() {
    let b = Scratch::new("two-parts");
    let [un, deux, dst] = ["un", "deux", "cible"].map(|n| b.0.join(n));
    // the name taken before the move, or not
    for there in [true, false] {
        for dir in [&un, &deux, &dst] {
            let _ = std::fs::remove_dir_all(dir);
            std::fs::create_dir_all(dir.join("d")).unwrap();
            for name in ["a.txt", "d/b.txt"] {
                std::fs::write(dir.join(name), dir.file_name().unwrap().to_str().unwrap()).unwrap();
            }
        }
        if !there {
            std::fs::remove_dir_all(&dst).unwrap();
            std::fs::create_dir(&dst).unwrap();
        }
        let both = |dir: &Path| ["a.txt", "d"].map(|n| dir.join(n));
        let t = Arc::new(answering(Resolve::Replace));
        assert!(in_parts(Transfer::Move, &both(&un), &both(&deux), &dst, &t).unwrap());
        let text = |n: &str| std::fs::read_to_string(dst.join(n)).unwrap_or_default();
        assert_eq!(
            [text("a.txt"), text("a (2).txt")],
            ["un", "deux"],
            "{there}"
        );
        let beside = if there { "d/b (2).txt" } else { "d (2)/b.txt" };
        assert_eq!([text("d/b.txt"), text(beside)], ["un", "deux"], "{there}");
        assert!(both(&un).iter().chain(&both(&deux)).all(|p| !p.exists()));
    }
}

/// The first part's folder that holds a link goes whole through the shell's engine, and what that
/// one put over a file of the destination is not in the results: the second part does not replace
/// it either.
#[test]
fn a_folder_the_shell_moved_is_not_replaced_by_the_second_part() {
    if guard::not_run_without_shell("a_folder_the_shell_moved_is_not_replaced_by_the_second_part") {
        return;
    }
    let b = Scratch::new("two-parts-link");
    let [un, deux, dst] = ["un", "deux", "cible"].map(|n| b.0.join(n).join("d"));
    for (dir, text) in [(&un, "un"), (&deux, "deux"), (&dst, "ancien")] {
        std::fs::create_dir_all(dir.join("e")).unwrap();
        for name in ["b.txt", "e/c.txt"] {
            std::fs::write(dir.join(name), text).unwrap();
        }
    }
    std::fs::create_dir_all(b.0.join("ailleurs")).unwrap();
    std::fs::write(b.0.join("ailleurs/loin.txt"), "loin").unwrap();
    assert!(junction(&un.join("lien"), &b.0.join("ailleurs")));
    let t = Arc::new(answering(Resolve::Replace));
    fileops::SAYS_YES.set(windows::Win32::UI::Shell::FOF_NOCONFIRMATION.0);
    let r = in_parts(
        Transfer::Move,
        std::slice::from_ref(&un),
        std::slice::from_ref(&deux),
        &b.0.join("cible"),
        &t,
    );
    fileops::SAYS_YES.set(0);
    assert!(r.unwrap());
    let text = |n: &str| std::fs::read_to_string(dst.join(n)).unwrap_or_default();
    let names = ["b.txt", "b (2).txt", "e/c.txt", "e/c (2).txt"];
    assert_eq!(names.map(text), ["un", "deux", "un", "deux"]);
    assert!(!un.exists() && !deux.exists());
    assert_eq!(
        std::fs::read_to_string(b.0.join("ailleurs/loin.txt")).unwrap(),
        "loin"
    );
}

/// What the shell's engine moved of the first part counts too, what it left does not.
#[test]
fn the_first_part_s_leftovers_have_their_places() {
    let b = Scratch::new("leftovers");
    let (moved, left) = (b.0.join("un.txt"), b.0.join("deux.txt"));
    std::fs::write(&left, "x").unwrap();
    let dst = b.0.join("cible");
    let failed = [(moved, dst.join("un.txt")), (left, dst.join("deux.txt"))];
    let taken: HashSet<String> = moved_since(&failed).collect();
    assert_eq!(taken, HashSet::from([key(&dst.join("un.txt"))]));
    // a source going there is put beside it, nothing asked
    let new = b.0.join("autre").join("un.txt");
    std::fs::create_dir_all(b.0.join("autre")).unwrap();
    std::fs::write(&new, "x").unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(dst.join("un.txt"), "x").unwrap();
    let p = plan(&[new], &dst, false, taken);
    assert!(p.conflicts.is_empty());
    assert_eq!(p.jobs[0].dst, dst.join("un (2).txt"));
}

/// The files of a folder left whole to the shell's engine, before it runs: none behind a link.
#[test]
fn the_files_of_a_folder_with_a_link_have_their_places() {
    let b = Scratch::new("files-under");
    let (src, dst) = (b.0.join("un").join("d"), b.0.join("cible"));
    std::fs::create_dir_all(src.join("e")).unwrap();
    std::fs::create_dir_all(b.0.join("ailleurs")).unwrap();
    for f in [
        src.join("b.txt"),
        src.join("e/c.txt"),
        b.0.join("ailleurs/loin.txt"),
    ] {
        std::fs::write(f, "x").unwrap();
    }
    assert!(junction(&src.join("lien"), &b.0.join("ailleurs")));
    let mut files = Vec::new();
    files_under(&src, &dst, &mut files);
    files.sort();
    let want = ["b.txt", r"e\c.txt", "lien"].map(|n| (src.join(n), dst.join("d").join(n)));
    assert_eq!(files, want);
    // once the shell's engine has moved them
    std::fs::remove_file(src.join("b.txt")).unwrap();
    let taken: Vec<String> = moved_since(&files).collect();
    assert_eq!(taken, [key(&dst.join("d").join("b.txt"))]);
}

/// A file Hold's engine could not write goes to the shell's under the name it was given, not its
/// own: that one is of the file just moved.
#[test]
fn a_leftover_keeps_the_name_it_was_given() {
    if guard::not_run_without_shell("a_leftover_keeps_the_name_it_was_given") {
        return;
    }
    let b = Scratch::new("leftover-name");
    let (src, dst) = (b.0.join("deux").join("a.txt"), b.0.join("cible"));
    for (at, text) in [(&src, "deux"), (&dst.join("a.txt"), "un")] {
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
    let out = Outcome {
        failed: vec![Failed {
            src: src.clone(),
            dst: dst.join("a (2).txt"),
            only: None,
        }],
        ..Outcome::default()
    };
    let t = Arc::new(tracker());
    // (yes to the shell's window, if it had to ask)
    fileops::SAYS_YES.set(windows::Win32::UI::Shell::FOF_NOCONFIRMATION.0);
    let r = finish(Transfer::Move, std::slice::from_ref(&src), &dst, &t, out);
    fileops::SAYS_YES.set(0);
    assert!(r.unwrap());
    let text = |n: &str| std::fs::read_to_string(dst.join(n)).unwrap_or_default();
    assert_eq!([text("a.txt"), text("a (2).txt")], ["un", "deux"]);
    assert!(!src.exists());
    // (known as it came, for the undo of the folder it is in)
    let landed: Vec<_> = lock(&t.landed).iter().map(|(p, ..)| p.clone()).collect();
    assert_eq!(landed, [dst.join("a (2).txt")]);
}

#[test]
fn folders_merge_without_asking() {
    let b = Scratch::new("merge");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(src.join("photos/2026")).unwrap();
    std::fs::write(src.join("photos/2026/neuf.jpg"), b"neuf").unwrap();
    std::fs::create_dir_all(dst.join("source/photos/2026")).unwrap();
    std::fs::write(dst.join("source/photos/2026/ancien.jpg"), b"ancien").unwrap();
    std::fs::write(dst.join("source/là avant.txt"), b"reste").unwrap();
    let t = Arc::new(never_asking());
    assert!(transfer(Transfer::Copy, std::slice::from_ref(&src), &dst, t.clone()).unwrap());
    assert_eq!(
        std::fs::read(dst.join("source/photos/2026/neuf.jpg")).unwrap(),
        b"neuf"
    );
    assert_eq!(
        std::fs::read(dst.join("source/photos/2026/ancien.jpg")).unwrap(),
        b"ancien"
    );
    assert!(dst.join("source/là avant.txt").exists());
    let res = lock(&t.results).clone();
    assert!(
        !res.iter().any(|(_, d)| *d == dst.join("source")),
        "the merged folder is not something the copy made: {res:?}"
    );
}

#[test]
fn conflicts_asked_once_as_list() {
    let b = Scratch::new("asked");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(src.join("x/y")).unwrap();
    std::fs::create_dir_all(dst.join("source/x/y")).unwrap();
    for n in ["un.txt", "x/deux.txt", "x/y/trois.txt"] {
        std::fs::write(src.join(n), b"neuf").unwrap();
        std::fs::write(dst.join("source").join(n), b"ancien").unwrap();
    }
    std::fs::write(src.join("x/seul.txt"), b"seul").unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let mut t = tracker();
    t.ask = Some(Box::new(move |c| {
        lock(&seen).push(c.to_vec());
        Some(vec![Resolve::Skip; c.len()])
    }));
    assert!(
        transfer(
            Transfer::Copy,
            std::slice::from_ref(&src),
            &dst,
            Arc::new(t)
        )
        .unwrap()
    );
    let calls = lock(&calls).clone();
    assert_eq!(calls.len(), 1, "asked once");
    let mut asked: Vec<PathBuf> = calls[0].iter().map(|c| c.dst.clone()).collect();
    asked.sort();
    let mut want: Vec<PathBuf> = ["un.txt", "x/deux.txt", "x/y/trois.txt"]
        .iter()
        .map(|n| dst.join("source").join(n))
        .collect();
    want.sort();
    assert_eq!(asked, want);
    let c = calls[0].iter().find(|c| c.dst.ends_with("un.txt")).unwrap();
    assert_eq!(
        (c.src_size, c.dst_size, c.src_dir, c.dst_dir),
        (4, 6, false, false)
    );
    assert!(c.src_time.is_some() && c.dst_time.is_some());
    assert!(dst.join("source/x/seul.txt").exists(), "the rest arrived");
}

#[test]
fn replace_goes_through_temp_name() {
    let b = Scratch::new("replace");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(src.join("a.txt"), b"neuf").unwrap();
    std::fs::write(dst.join("a.txt"), b"ancien").unwrap();
    // read-only there: replaced all the same
    let mut perm = std::fs::metadata(dst.join("a.txt")).unwrap().permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(dst.join("a.txt"), perm).unwrap();
    // when the old one is let go, the new content is already whole beside it
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    let mut t = answering(Resolve::Replace);
    t.on_replaced = Some(Box::new(move |old| {
        let dir = old.parent().unwrap();
        let part = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().ends_with(".holdpart"))
            .map(|e| std::fs::read(e.path()).unwrap());
        lock(&s2).push((old.to_path_buf(), std::fs::read(old).unwrap(), part));
        fileops::Kept::No
    }));
    let t = Arc::new(t);
    assert!(transfer(Transfer::Copy, &[src.join("a.txt")], &dst, t.clone()).unwrap());
    assert_eq!(std::fs::read(dst.join("a.txt")).unwrap(), b"neuf");
    assert_eq!(
        *lock(&seen),
        vec![(
            dst.join("a.txt"),
            b"ancien".to_vec(),
            Some(b"neuf".to_vec())
        )]
    );
    assert_eq!(parts_left(&dst), 0);
    assert_eq!(
        *lock(&t.results),
        vec![(src.join("a.txt"), dst.join("a.txt"))]
    );

    // a copy that fails half-way (here: stopped at its first chunk) leaves the old file
    let big: Vec<u8> = (0..24_000_000u32).map(|i| (i % 253) as u8).collect();
    std::fs::write(src.join("gros.bin"), &big).unwrap();
    std::fs::write(dst.join("gros.bin"), b"ancien").unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let mut t = Tracker::new(
        // (stopped at the first report)
        Box::new(move |_, _, _| c2.store(true, Ordering::Relaxed)),
        cancel,
    );
    t.ask = Some(Box::new(|c| Some(vec![Resolve::Replace; c.len()])));
    t.on_replaced = Some(Box::new(|old| panic!("{} let go too early", old.display())));
    let t = Arc::new(t);
    assert!(!transfer(Transfer::Copy, &[src.join("gros.bin")], &dst, t.clone()).unwrap());
    assert_eq!(std::fs::read(dst.join("gros.bin")).unwrap(), b"ancien");
    assert_eq!(parts_left(&dst), 0, "no temporary file left behind");
    assert!(lock(&t.results).is_empty(), "nothing to undo");

    // kept elsewhere (the Recycle Bin, task 2): the name is free when the new one comes
    std::fs::write(dst.join("b.txt"), b"ancien b").unwrap();
    std::fs::write(src.join("b.txt"), b"neuf b").unwrap();
    let bin = b.0.join("corbeille");
    std::fs::create_dir_all(&bin).unwrap();
    let to = bin.clone();
    let mut t = answering(Resolve::Replace);
    t.on_replaced = Some(Box::new(move |old| {
        std::fs::rename(old, to.join(old.file_name().unwrap())).unwrap();
        fileops::Kept::Elsewhere
    }));
    assert!(transfer(Transfer::Copy, &[src.join("b.txt")], &dst, Arc::new(t)).unwrap());
    assert_eq!(std::fs::read(dst.join("b.txt")).unwrap(), b"neuf b");
    assert_eq!(std::fs::read(bin.join("b.txt")).unwrap(), b"ancien b");

    // a move on one volume that replaces offers the old one too
    std::fs::write(dst.join("c.txt"), b"ancien c").unwrap();
    std::fs::write(src.join("c.txt"), b"neuf c").unwrap();
    let to = bin.clone();
    let mut t = answering(Resolve::Replace);
    t.on_replaced = Some(Box::new(move |old| {
        std::fs::rename(old, to.join(old.file_name().unwrap())).unwrap();
        fileops::Kept::Elsewhere
    }));
    assert!(transfer(Transfer::Move, &[src.join("c.txt")], &dst, Arc::new(t)).unwrap());
    assert_eq!(std::fs::read(dst.join("c.txt")).unwrap(), b"neuf c");
    assert_eq!(std::fs::read(bin.join("c.txt")).unwrap(), b"ancien c");
    assert!(!src.join("c.txt").exists());
}

/// A « Replace » answered about one file replaces no other, whether the bin takes the old one or
/// not: the one there stays, and so does the source of a move. Gone meanwhile, its name is free.
#[test]
fn replace_only_the_file_seen() {
    let b = Scratch::new("only");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    let answer = |change: Option<&'static str>, bin: bool| {
        let mut t = tracker();
        // (after the answer: what the room question leaves time for)
        t.ask = Some(Box::new(move |list| {
            let c = &list[0];
            match change {
                Some("") => std::fs::remove_file(&c.dst).unwrap(),
                Some(text) => std::fs::write(&c.dst, text).unwrap(),
                None => {}
            }
            Some(vec![Resolve::ReplaceOnly(c.there())])
        }));
        Arc::new(if bin { t.keeping_replaced_in_bin() } else { t })
    };
    for kind in [Transfer::Copy, Transfer::Move] {
        for bin in [false, true] {
            for (change, want) in [
                (None, "neuf"),
                (Some(""), "neuf"),
                (Some("un autre"), "un autre"),
            ] {
                std::fs::create_dir_all(&src).unwrap();
                std::fs::create_dir_all(&dst).unwrap();
                let (from, to) = (src.join("a.txt"), dst.join("a.txt"));
                std::fs::write(&from, "neuf").unwrap();
                std::fs::write(&to, "ancien").unwrap();
                let t = answer(change, bin);
                let ok = transfer(kind, std::slice::from_ref(&from), &dst, t.clone());
                assert!(ok.unwrap());
                assert_eq!(std::fs::read_to_string(&to).unwrap(), want, "{change:?}");
                let stays = want != "neuf";
                assert_eq!(from.exists(), stays || kind == Transfer::Copy);
                assert_eq!(lock(&t.changed).len(), usize::from(stays));
                assert_eq!(lock(&t.results).len(), usize::from(!stays));
                assert_eq!(std::fs::read_dir(&dst).unwrap().count(), 1);
                for (_, at) in lock(&t.binned).drain(..) {
                    let _ = std::fs::remove_file(&at);
                    if let Some(info) = super::super::recycle::info_record_of(&at) {
                        let _ = std::fs::remove_file(info);
                    }
                }
            }
        }
    }
}

#[test]
fn skip_and_keep_both_and_as() {
    let b = Scratch::new("answers");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(src.join("rapport.pdf"), b"neuf").unwrap();
    std::fs::write(dst.join("rapport.pdf"), b"ancien").unwrap();
    std::fs::write(dst.join("pris.pdf"), b"pris").unwrap();
    let one = || vec![src.join("rapport.pdf")];
    // skip: nothing written
    let t = Arc::new(answering(Resolve::Skip));
    assert!(transfer(Transfer::Copy, &one(), &dst, t.clone()).unwrap());
    assert_eq!(std::fs::read(dst.join("rapport.pdf")).unwrap(), b"ancien");
    assert!(lock(&t.results).is_empty());
    // keep both
    let t = Arc::new(answering(Resolve::KeepBoth));
    assert!(transfer(Transfer::Copy, &one(), &dst, t.clone()).unwrap());
    assert_eq!(std::fs::read(dst.join("rapport (2).pdf")).unwrap(), b"neuf");
    assert_eq!(std::fs::read(dst.join("rapport.pdf")).unwrap(), b"ancien");
    assert_eq!(
        *lock(&t.results),
        vec![(src.join("rapport.pdf"), dst.join("rapport (2).pdf"))]
    );
    // another name
    assert!(
        transfer(
            Transfer::Copy,
            &one(),
            &dst,
            Arc::new(answering(Resolve::As("neuf.pdf".into())))
        )
        .unwrap()
    );
    assert_eq!(std::fs::read(dst.join("neuf.pdf")).unwrap(), b"neuf");
    // a name taken meanwhile: numbered from it, never replaced
    assert!(
        transfer(
            Transfer::Copy,
            &one(),
            &dst,
            Arc::new(answering(Resolve::As("pris.pdf".into())))
        )
        .unwrap()
    );
    assert_eq!(std::fs::read(dst.join("pris.pdf")).unwrap(), b"pris");
    assert_eq!(std::fs::read(dst.join("pris (2).pdf")).unwrap(), b"neuf");
    // not a plain name: it cannot leave the folder
    assert!(
        transfer(
            Transfer::Copy,
            &one(),
            &dst,
            Arc::new(answering(Resolve::As(r"..\dehors.pdf".into())))
        )
        .unwrap()
    );
    assert!(!b.0.join("dehors.pdf").exists());
    assert_eq!(std::fs::read(dst.join("rapport (3).pdf")).unwrap(), b"neuf");
    // a file against a folder is never replaced
    std::fs::create_dir_all(src.join("dossier")).unwrap();
    std::fs::write(dst.join("dossier"), b"un fichier").unwrap();
    assert!(
        transfer(
            Transfer::Copy,
            &[src.join("dossier")],
            &dst,
            Arc::new(answering(Resolve::Replace))
        )
        .unwrap()
    );
    assert_eq!(std::fs::read(dst.join("dossier")).unwrap(), b"un fichier");
    assert!(dst.join("dossier (2)").is_dir());
}

/// What closing Hold, installing its update and the end of Windows wait for: a big new file stopped
/// midway goes, and never had its name.
#[test]
fn a_big_file_cancelled_midway_leaves_nothing_under_its_name() {
    let b = Scratch::new("cancel-big");
    let (src, dst) = (b.0.join("gros.bin"), b.0.join("cible"));
    let long = 128 << 20;
    std::fs::File::create(&src).unwrap().set_len(long).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    let copy = dst.join("gros.bin");
    let (cancel, seen) = (
        Arc::new(AtomicBool::new(false)),
        Arc::<AtomicBool>::default(),
    );
    let (stop, there, at) = (cancel.clone(), seen.clone(), dst.clone());
    let t = Tracker::new(
        Box::new(move |_, _, _| {
            if parts_left(&at) > 0 {
                there.store(true, Ordering::Relaxed);
                stop.store(true, Ordering::Relaxed);
            }
        }),
        cancel,
    );
    // (slow enough to be stopped midway)
    t.limit.store(32 << 20, Ordering::Relaxed);
    let sources = std::slice::from_ref(&src);
    assert!(!transfer(Transfer::Copy, sources, &dst, Arc::new(t)).unwrap());
    assert!(seen.load(Ordering::Relaxed), "stopped before it began");
    assert!(!copy.exists(), "a part-written file has the name");
    assert_eq!(parts_left(&dst), 0, "a part-written file stays");
    assert_eq!(std::fs::metadata(&src).unwrap().len(), long);
}

#[test]
fn cancel_keeps_what_is_done() {
    let b = Scratch::new("cancel");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    tree(&src);
    std::fs::create_dir_all(&dst).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let t = Arc::new(Tracker::new(
        // (stopped at the first report)
        Box::new(move |_, _, _| c2.store(true, Ordering::Relaxed)),
        cancel,
    ));
    assert!(!transfer(Transfer::Copy, std::slice::from_ref(&src), &dst, t.clone()).unwrap());
    // whatever exists is complete: no file differs from its source
    let mut copied = 0;
    let mut stack = vec![dst.join("source")];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dst.join("source")).unwrap();
                assert_eq!(
                    std::fs::read(&p).unwrap(),
                    std::fs::read(src.join(rel)).unwrap()
                );
                copied += 1;
            }
        }
    }
    assert!(copied < 303, "cancelled before the end ({copied} files)");
    // the results name only what is there
    for (_, d) in lock(&t.results).iter() {
        assert!(d.exists(), "{}", d.display());
    }
    // a move cancelled half-way removes no source
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let t = Arc::new(Tracker::new(
        // (stopped at the first report)
        Box::new(move |_, _, _| c2.store(true, Ordering::Relaxed)),
        cancel,
    ));
    let dst2 = b.0.join("cible 2");
    std::fs::create_dir_all(&dst2).unwrap();
    let out = execute(
        std::slice::from_ref(&src),
        &dst2,
        &t,
        4,
        false,
        HashSet::new(),
    );
    assert!(!finish(Transfer::Move, std::slice::from_ref(&src), &dst2, &t, out).unwrap());
    assert_eq!(
        std::fs::read_dir(src.join("a/b/c")).unwrap().count(),
        300,
        "every source is still there"
    );
}

#[test]
fn pause_holds_then_resumes() {
    let b = Scratch::new("pause");
    let src = b.0.join("source");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(b.0.join("cible")).unwrap();
    std::fs::write(src.join("2mo.bin"), vec![1u8; 2 << 20]).unwrap();
    let t = Arc::new(tracker());
    t.paused.store(true, Ordering::Relaxed);
    let (t2, s2, d2) = (t.clone(), src.join("2mo.bin"), b.0.join("cible"));
    let h = std::thread::spawn(move || transfer(Transfer::Copy, &[s2], &d2, t2).unwrap());
    std::thread::sleep(Duration::from_millis(400));
    assert!(!h.is_finished(), "the copy waits");
    assert!(
        !b.0.join("cible/2mo.bin").exists(),
        "nothing copied while paused"
    );
    t.paused.store(false, Ordering::Relaxed);
    assert!(h.join().unwrap());
    assert!(b.0.join("cible/2mo.bin").exists());
    // a cancel while paused ends it
    let t = Arc::new(tracker());
    t.paused.store(true, Ordering::Relaxed);
    let (t2, s2, d2) = (t.clone(), src.join("2mo.bin"), b.0.join("cible 2"));
    std::fs::create_dir_all(&d2).unwrap();
    let h = std::thread::spawn(move || transfer(Transfer::Copy, &[s2], &d2, t2).unwrap());
    std::thread::sleep(Duration::from_millis(200));
    t.cancel.store(true, Ordering::Relaxed);
    assert!(!h.join().unwrap());
    assert!(!b.0.join("cible 2/2mo.bin").exists());
}

#[test]
fn refuses_folder_into_itself() {
    let b = Scratch::new("intoself");
    let a = b.0.join("a");
    std::fs::create_dir_all(a.join("sous")).unwrap();
    std::fs::write(a.join("f.txt"), b"x").unwrap();
    for (kind, dest) in [
        (Transfer::Copy, a.join("sous")),
        (Transfer::Copy, a.join("sous").join("neuf")),
        (Transfer::Move, a.join("sous")),
        (Transfer::Copy, a.clone()),
    ] {
        let e = transfer(
            kind,
            std::slice::from_ref(&a),
            &dest,
            Arc::new(never_asking()),
        )
        .expect_err("a folder into itself");
        assert!(e.downcast_ref::<fileops::IntoOwnFolder>().is_some(), "{e}");
    }
    assert!(!a.join("sous/neuf").exists() && !a.join("sous/a").exists());
    // a file can go to any folder, its own included
    assert!(fileops::refuse_into_own_folder(&[a.join("f.txt")], &a).is_ok());
}

#[test]
fn copy_into_same_folder_names_copy_2() {
    let b = Scratch::new("samefolder");
    let d = &b.0;
    std::fs::write(d.join("rapport.pdf"), b"r").unwrap();
    std::fs::write(d.join("rapport (2).pdf"), b"deja").unwrap();
    std::fs::create_dir_all(d.join("dossier/sous")).unwrap();
    std::fs::write(d.join("dossier/sous/f.txt"), b"f").unwrap();
    std::fs::write(d.join(".gitignore"), b"g").unwrap();
    let t = Arc::new(never_asking());
    let sources = [
        d.join("rapport.pdf"),
        d.join("dossier"),
        d.join(".gitignore"),
    ];
    assert!(transfer(Transfer::Copy, &sources, d, t.clone()).unwrap());
    assert_eq!(std::fs::read(d.join("rapport (3).pdf")).unwrap(), b"r");
    assert_eq!(std::fs::read(d.join("rapport (2).pdf")).unwrap(), b"deja");
    assert_eq!(
        std::fs::read(d.join("dossier (2)/sous/f.txt")).unwrap(),
        b"f"
    );
    assert_eq!(std::fs::read(d.join(".gitignore (2)")).unwrap(), b"g");
    let mut res = lock(&t.results).clone();
    res.sort();
    let mut want = vec![
        (d.join("rapport.pdf"), d.join("rapport (3).pdf")),
        (d.join("dossier"), d.join("dossier (2)")),
        (d.join(".gitignore"), d.join(".gitignore (2)")),
    ];
    want.sort();
    assert_eq!(res, want);
    // a move into its own folder changes nothing
    assert!(
        transfer(
            Transfer::Move,
            &[d.join("rapport.pdf")],
            d,
            Arc::new(never_asking())
        )
        .unwrap()
    );
    assert!(d.join("rapport.pdf").exists());
}

#[test]
fn long_paths_over_260() {
    let b = Scratch::new("long");
    let deep =
        b.0.join("a".repeat(100))
            .join("b".repeat(100))
            .join("c".repeat(100));
    let src = deep.join("source");
    std::fs::create_dir_all(src.join("d".repeat(80))).unwrap();
    std::fs::write(src.join("d".repeat(80)).join("f.txt"), b"loin").unwrap();
    std::fs::write(src.join("g.txt"), b"g").unwrap();
    let dst = deep.join("e".repeat(100));
    std::fs::create_dir_all(&dst).unwrap();
    assert!(
        dst.join("source")
            .join("d".repeat(80))
            .join("f.txt")
            .as_os_str()
            .len()
            > 260
    );
    // copy, then move on one volume, then the copy-and-remove way of a move
    assert!(
        transfer(
            Transfer::Copy,
            std::slice::from_ref(&src),
            &dst,
            Arc::new(tracker())
        )
        .unwrap()
    );
    same(&src, &dst.join("source"));
    let moved = deep.join("f".repeat(60));
    std::fs::create_dir_all(&moved).unwrap();
    assert!(
        transfer(
            Transfer::Move,
            &[dst.join("source")],
            &moved,
            Arc::new(tracker())
        )
        .unwrap()
    );
    same(&src, &moved.join("source"));
    let t = Arc::new(tracker());
    let out = execute(
        std::slice::from_ref(&src),
        &moved,
        &t,
        4,
        false,
        HashSet::new(),
    );
    assert!(finish(Transfer::Move, std::slice::from_ref(&src), &moved, &t, out).unwrap());
    assert!(!src.exists());
    assert_eq!(
        std::fs::read(moved.join("source").join("g (2).txt")).unwrap(),
        b"g"
    );
}

#[test]
fn access_denied_is_reported_not_lost() {
    let b = Scratch::new("denied");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(src.join("libre.txt"), b"libre").unwrap();
    let shut = src.join("fermé.txt");
    std::fs::write(&shut, b"secret").unwrap();
    let icacls = |args: &[&std::ffi::OsStr]| {
        std::process::Command::new("icacls")
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    // Everyone (S-1-1-0) denied reading the file's data
    if !icacls(&[shut.as_os_str(), "/deny".as_ref(), "*S-1-1-0:(RD)".as_ref()]) {
        eprintln!("icacls did not run here: skipped");
        return;
    }
    let t = Arc::new(tracker());
    let r = guard::with_no_shell(|| {
        transfer(
            Transfer::Copy,
            &[src.join("libre.txt"), shut.clone()],
            &dst,
            t.clone(),
        )
    });
    let _ = icacls(&[shut.as_os_str(), "/remove:d".as_ref(), "*S-1-1-0".as_ref()]);
    let e = r.expect_err("one file could not be copied");
    assert_eq!(
        e.downcast_ref::<PartlyDone>().map(|p| (p.op, p.left)),
        Some((guard::Op::Copy, Some(1))),
        "{e}"
    );
    assert_eq!(
        std::fs::read(dst.join("libre.txt")).unwrap(),
        b"libre",
        "the rest was done"
    );
    assert!(!dst.join("fermé.txt").exists());
    assert_eq!(
        std::fs::read(&shut).unwrap(),
        b"secret",
        "the source is kept"
    );
    assert_eq!(
        *lock(&t.results),
        vec![(src.join("libre.txt"), dst.join("libre.txt"))]
    );
}

#[test]
fn two_sources_of_one_name_are_never_planned_onto_one_destination() {
    let b = Scratch::new("twonames");
    let (x, y, dst) = (b.0.join("x"), b.0.join("y"), b.0.join("cible"));
    for d in [&x, &y, &dst] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(x.join("rapport.txt"), b"premier").unwrap();
    std::fs::write(y.join("rapport.txt"), b"second").unwrap();
    std::fs::write(dst.join("rapport.txt"), b"ancien").unwrap();
    assert!(
        transfer(
            Transfer::Move,
            &[x.join("rapport.txt"), y.join("rapport.txt")],
            &dst,
            Arc::new(answering(Resolve::Replace))
        )
        .unwrap()
    );
    assert_eq!(std::fs::read(dst.join("rapport.txt")).unwrap(), b"premier");
    assert_eq!(
        std::fs::read(dst.join("rapport (2).txt")).unwrap(),
        b"second"
    );
}

#[test]
fn a_copy_that_does_not_fit_is_asked_about_until_it_does() {
    let asked = Cell::new(0);
    let answer = |r: NoRoom| {
        let asked = &asked;
        move |free| {
            assert_eq!(free, 5);
            asked.set(asked.get() + 1);
            r
        }
    };
    assert!(settle_room(|| None, answer(NoRoom::Cancel)));
    assert_eq!(asked.get(), 0, "it fits: nothing is asked");
    assert!(!settle_room(|| Some(5), answer(NoRoom::Cancel)));
    assert!(settle_room(|| Some(5), answer(NoRoom::Anyway)));
    asked.set(0);
    assert!(settle_room(
        || (asked.get() < 2).then_some(5),
        answer(NoRoom::Retry)
    ));
    assert_eq!(asked.get(), 2);
    // (from another disk: on one ReFS disk a copy takes no room)
    let from = [PathBuf::from(r"\\server\share\a")];
    let here = std::env::temp_dir();
    assert_eq!(short_of_room(1, &from, &here), None);
    assert!(short_of_room(u64::MAX, &from, &here).is_some());
}

#[test]
fn order_spreads_small_files_over_folders() {
    let j = |d: &str, f: &str, size: u64| Job {
        src: PathBuf::from(format!("s/{d}/{f}")),
        dst: PathBuf::from(format!("d/{d}/{f}")),
        size,
        op: Op::Copy,
        replace: false,
        only: None,
    };
    let jobs = vec![
        j("a", "1", 10),
        j("a", "2", 10),
        j("a", "3", 10),
        j("b", "1", 10),
        j("b", "2", 10),
        j("c", "big", 100 << 20),
    ];
    let order: Vec<String> = order(jobs)
        .iter()
        .map(|j| j.dst.to_string_lossy().replace('\\', "/"))
        .collect();
    assert_eq!(
        order,
        ["d/c/big", "d/a/1", "d/b/1", "d/a/2", "d/b/2", "d/a/3"]
    );
}

#[test]
fn volumes_and_threads() {
    assert!(inside(Path::new(r"c:\a\alt"), Path::new(r"C:\A")));
    assert!(!inside(Path::new(r"C:\ab"), Path::new(r"C:\a")));
    assert!(same_volume(Path::new(r"C:\a"), Path::new(r"c:\b\c")));
    assert!(!same_volume(Path::new(r"C:\a"), Path::new(r"D:\a")));
    assert!(same_volume(
        Path::new(r"\\nas\part\a"),
        Path::new(r"\\NAS\part\b")
    ));
    assert!(!same_volume(
        Path::new(r"\\nas\a\x"),
        Path::new(r"\\nas\b\x")
    ));
    assert_eq!(threads_for_kind(DiskKind::Hdd, 16), 1);
    assert_eq!(threads_for_kind(DiskKind::Network, 16), 2);
    assert_eq!(threads_for_kind(DiskKind::NvmeSsd, 32), 16);
    assert_eq!(volume_key(Path::new(r"\\?\UNC\Nas\Part\x")), r"\\nas\part");
    assert_eq!(volume_key(Path::new(r"c:\x")), "C:");
}

/// By hand: `tools/win/hold-build cargo test -p hold-win --release bench_10k_small_files -- --ignored --nocapture`.
/// The spec's measure: 10,000 files of 4 KB on one NVMe disk in under 2 s.
#[test]
#[ignore = "a measure, run by hand"]
fn bench_10k_small_files() {
    let b = Scratch::new("bench");
    let src = b.0.join("source");
    for i in 0..10_000 {
        let d = src.join(format!("d{}", i / 500));
        if i % 500 == 0 {
            std::fs::create_dir_all(&d).unwrap();
        }
        std::fs::write(d.join(format!("f{i}.bin")), [7u8; 4096]).unwrap();
    }
    let dst = b.0.join("cible");
    std::fs::create_dir_all(&dst).unwrap();
    let start = Instant::now();
    assert!(
        transfer(
            Transfer::Copy,
            std::slice::from_ref(&src),
            &dst,
            Arc::new(tracker())
        )
        .unwrap()
    );
    let took = start.elapsed();
    println!(
        "10,000 files of 4 KB: {took:?} on {:?} with {} threads",
        disk_kind(&src),
        threads_for(std::slice::from_ref(&src), &dst)
    );
}

/// "Replace" keeps the old file in the real Recycle Bin (spec, decision 11): the copy writes
/// the new one, the old one is in the bin with its place noted, and the restore of the undo
/// puts it back once the copy is gone. Only the test's own item touches the bin.
#[test]
fn replaced_file_goes_to_bin() {
    use super::super::fastrecycle::testing::{hold_bin, not_run_without_fast_bin, take_out_of_bin};
    let _bin = hold_bin();
    let b = Scratch::new("tobin");
    if not_run_without_fast_bin("fastcopy::tests::replaced_file_goes_to_bin", &b.0) {
        return;
    }
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(src.join("a.txt"), b"neuf").unwrap();
    std::fs::write(dst.join("a.txt"), b"ancien").unwrap();
    let t = Arc::new(answering(Resolve::Replace).keeping_replaced_in_bin());
    let ok = transfer(Transfer::Copy, &[src.join("a.txt")], &dst, t.clone());
    let binned = lock(&t.binned).clone();
    let check = || {
        assert!(ok.as_ref().is_ok_and(|ok| *ok), "{ok:?}");
        assert_eq!(std::fs::read(dst.join("a.txt")).unwrap(), b"neuf");
        assert_eq!(binned.len(), 1, "{binned:?}");
        assert_eq!(binned[0].0, dst.join("a.txt"));
        assert_eq!(
            std::fs::read(&binned[0].1).unwrap(),
            b"ancien",
            "in the bin"
        );
        assert_eq!(parts_left(&dst), 0);
        // the undo: the copy goes, the old one comes back
        std::fs::remove_file(dst.join("a.txt")).unwrap();
        let back = super::super::recycle::restore_moved(&binned, &|| false);
        assert_eq!(back.done, 1);
        assert_eq!(std::fs::read(dst.join("a.txt")).unwrap(), b"ancien");
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
    take_out_of_bin(&binned);
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// A junction in `at` pointing at `to` (no rights needed); false when `mklink` did not run.
fn junction(at: &Path, to: &Path) -> bool {
    std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(at)
        .arg(to)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// A folder holding a link goes to the shell's engine whole; merged into a folder of its name
/// that was there, the results name only what the copy made: never the folder that was there
/// (the undo would send it, with everything it held before, to the bin).
#[test]
fn a_shell_merge_records_only_what_it_made() {
    if guard::not_run_without_shell("fastcopy::tests::a_shell_merge_records_only_what_it_made") {
        return;
    }
    let b = Scratch::new("shellmerge");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(src.join("sous")).unwrap();
    std::fs::write(src.join("neuf.txt"), b"neuf").unwrap();
    std::fs::write(src.join("sous/aussi.txt"), b"aussi").unwrap();
    std::fs::create_dir_all(b.0.join("ailleurs")).unwrap();
    if !junction(&src.join("lien"), &b.0.join("ailleurs")) {
        eprintln!("NOT RUN: mklink /J did not run here");
        return;
    }
    std::fs::create_dir_all(dst.join("source/sous")).unwrap();
    std::fs::write(dst.join("source/ancien.txt"), b"ancien").unwrap();
    std::fs::write(dst.join("source/sous/vieux.txt"), b"vieux").unwrap();
    let t = Arc::new(never_asking());
    let ok = transfer(Transfer::Copy, std::slice::from_ref(&src), &dst, t.clone());
    let results = lock(&t.results).clone();
    eprintln!("shell merge results: {results:#?} ({ok:?})");
    assert!(ok.is_ok_and(|ok| ok));
    assert_eq!(std::fs::read(dst.join("source/neuf.txt")).unwrap(), b"neuf");
    // (by file number: the temp folder may be named by its short name, as on CI)
    let there_before = [dst.join("source"), dst.join("source").join("sous")];
    for (_, to) in &results {
        assert!(
            !there_before.iter().any(|p| same_file(p, to)),
            "{} was there before the copy: {results:?}",
            to.display()
        );
    }
    assert!(
        results
            .iter()
            .any(|(_, to)| same_file(to, &dst.join("source").join("neuf.txt"))),
        "what the copy made is recorded: {results:?}"
    );
}

/// `p` opened for reading and writing but not deleting: a rename or move of it fails.
fn held_open(p: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1 | 2)
        .open(p)
        .unwrap()
}

/// A « Replace » whose move then fails (the source in use) leaves the file that was there:
/// put back from where the bin took it, or never let go when the bin did not take it.
#[test]
fn a_replace_that_fails_keeps_the_old_file() {
    let b = Scratch::new("replacefails");
    let (src, dst, bin) = (b.0.join("source"), b.0.join("cible"), b.0.join("corbeille"));
    for d in [&src, &dst, &bin] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(src.join("c.txt"), b"neuf").unwrap();
    std::fs::write(dst.join("c.txt"), b"ancien").unwrap();
    let _held = held_open(&src.join("c.txt"));
    for kept in [fileops::Kept::Elsewhere, fileops::Kept::No] {
        let mut t = answering(Resolve::Replace);
        let (to, binned) = (bin.clone(), t.binned.clone());
        t.on_replaced = Some(Box::new(move |old| {
            if kept == fileops::Kept::Elsewhere {
                let at = to.join(old.file_name().unwrap());
                std::fs::rename(old, &at).unwrap();
                lock(&binned).push((old.to_path_buf(), at));
            }
            kept
        }));
        let t = Arc::new(t);
        let r = guard::with_no_shell(|| {
            transfer(Transfer::Move, &[src.join("c.txt")], &dst, t.clone())
        });
        assert!(r.is_err(), "{kept:?}: the move failed: {r:?}");
        assert_eq!(
            std::fs::read(dst.join("c.txt")).unwrap(),
            b"ancien",
            "{kept:?}: the old file is there"
        );
        assert_eq!(std::fs::read(src.join("c.txt")).unwrap(), b"neuf");
        assert!(
            lock(&t.binned).is_empty(),
            "{kept:?}: nothing left in the bin"
        );
        assert!(lock(&t.results).is_empty(), "{kept:?}: nothing to undo");
    }
}

/// With the check (`copies.verify`), a copy whose bytes differ, size and time alike, is said
/// and stays; the others pass; the source is never touched. Without it, nothing is read back.
#[test]
fn a_copy_checked_byte_by_byte() {
    let b = Scratch::new("verify");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    tree(&src);
    std::fs::create_dir_all(&dst).unwrap();
    let mut t = tracker();
    t.verify = true;
    let told = Arc::new(Mutex::new(Vec::new()));
    let to = told.clone();
    t.on_verify = Some(Box::new(move |p| lock(&to).push(p)));
    let t = Arc::new(t);
    let out = execute(
        std::slice::from_ref(&src),
        &dst,
        &t,
        8,
        false,
        HashSet::new(),
    );
    assert!(finish(Transfer::Copy, std::slice::from_ref(&src), &dst, &t, out).unwrap());
    assert_eq!(lock(&told).last(), Some(&1000), "the check went to its end");
    // the same length, another byte, the same time
    let copy = dst.join("source/racine.txt");
    let when = std::fs::metadata(&copy).unwrap().modified().unwrap();
    std::fs::write(&copy, b"bonjouR").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&copy)
        .unwrap()
        .set_modified(when)
        .unwrap();
    let pairs = vec![(src.join("racine.txt"), copy.clone())];
    let n = check(&pairs, true, Transfer::Copy, &t);
    assert_eq!(n.differs, pairs);
    assert!(
        check(&pairs, false, Transfer::Move, &t).is_empty(),
        "size and time alike"
    );
    assert!(
        check(&pairs, false, Transfer::Copy, &t).is_empty(),
        "no check asked"
    );
    // gone: not read back
    std::fs::remove_file(&copy).unwrap();
    let n = check(&pairs, true, Transfer::Copy, &t);
    assert_eq!(n.unreadable.len(), 1);
    assert_eq!(std::fs::read(src.join("racine.txt")).unwrap(), b"bonjour");
}

/// The speed limit slows the bytes counted, and a change holds at once.
#[test]
fn the_speed_limit_slows_and_follows_its_setting() {
    let t = tracker();
    t.limit.store(4 << 20, Ordering::Relaxed);
    let run = Run::new(&t, 8 << 20);
    let from = Instant::now();
    for _ in 0..16 {
        run.add(128 << 10, None);
    }
    // 2 MB at 4 MB/s: about half a second
    assert!(
        from.elapsed() >= Duration::from_millis(400),
        "{:?}",
        from.elapsed()
    );
    t.limit.store(0, Ordering::Relaxed);
    let from = Instant::now();
    for _ in 0..16 {
        run.add(128 << 10, None);
    }
    assert!(
        from.elapsed() < Duration::from_millis(200),
        "{:?}",
        from.elapsed()
    );
}

/// The limit holds whatever the size of a chunk: a chunk that takes longer than half a second
/// at the limit is waited for whole (review M1).
#[test]
fn the_speed_limit_holds_for_big_chunks() {
    let t = tracker();
    t.limit.store(2 << 20, Ordering::Relaxed);
    let run = Run::new(&t, 6 << 20);
    let from = Instant::now();
    for _ in 0..3 {
        run.add(2 << 20, None);
    }
    // 6 MB at 2 MB/s: three seconds
    assert!(
        from.elapsed() >= Duration::from_millis(2700),
        "{:?}",
        from.elapsed()
    );
}

/// A wait for the limit lets go at once on Annuler.
#[test]
fn a_wait_for_the_speed_limit_lets_go_on_cancel() {
    let t = tracker();
    t.limit.store(1 << 20, Ordering::Relaxed);
    let run = Run::new(&t, 8 << 20);
    let from = Instant::now();
    std::thread::scope(|s| {
        s.spawn(|| run.add(8 << 20, None));
        std::thread::sleep(Duration::from_millis(100));
        t.cancel.store(true, Ordering::Relaxed);
    });
    assert!(
        from.elapsed() < Duration::from_millis(500),
        "{:?}",
        from.elapsed()
    );
}

/// After a pause that several threads waited out, the limit's clock is not ahead of now:
/// the copy goes on at the limit at once (review M2).
#[test]
fn a_pause_on_several_threads_does_not_push_the_clock_ahead() {
    let t = tracker();
    t.limit.store(4 << 20, Ordering::Relaxed);
    let run = Run::new(&t, 8 << 20);
    t.paused.store(true, Ordering::Relaxed);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| run.wait_if_paused());
        }
        std::thread::sleep(Duration::from_millis(500));
        t.paused.store(false, Ordering::Relaxed);
    });
    assert!(lock(&run.clock).0 <= Instant::now(), "the clock is ahead");
    let from = Instant::now();
    run.add(1 << 20, None);
    // 1 MB at 4 MB/s: a quarter of a second
    assert!(
        from.elapsed() < Duration::from_millis(400),
        "{:?}",
        from.elapsed()
    );
}

/// A limit changed counts from the change: the bytes before it, at the old limit, are not
/// counted at the new one (review M2).
#[test]
fn a_changed_limit_counts_from_the_change() {
    let t = tracker();
    t.limit.store(16 << 20, Ordering::Relaxed);
    let run = Run::new(&t, 8 << 20);
    run.add(4 << 20, None);
    t.limit.store(2 << 20, Ordering::Relaxed);
    let from = Instant::now();
    run.add(2 << 20, None);
    // 2 MB at 2 MB/s: a second, not the 4 MB before counted too
    let took = from.elapsed();
    assert!(
        took >= Duration::from_millis(800) && took < Duration::from_millis(1600),
        "{took:?}"
    );
}

/// A move on one volume is a rename: no limit (spec l. 447), and its progress still counts
/// (review M3).
#[test]
fn a_rename_is_not_slowed_by_the_limit() {
    let b = Scratch::new("rename-limit");
    let t = tracker();
    t.limit.store(1 << 20, Ordering::Relaxed);
    let jobs: Vec<Job> = (0..200)
        .map(|i| {
            let src = b.0.join(format!("{i}.txt"));
            std::fs::write(&src, b"x").unwrap();
            Job {
                src,
                dst: b.0.join(format!("{i}.moved")),
                size: RENAME_WEIGHT,
                op: Op::Rename,
                replace: false,
                only: None,
            }
        })
        .collect();
    let run = Run::new(&t, 200 * RENAME_WEIGHT);
    let from = Instant::now();
    for j in &jobs {
        run_job(j, &run.tag(None), &run).unwrap();
    }
    // slowed by the limit, it would take 12.5 s; a loaded CI runner took 3.95 s for the renames alone
    assert!(
        from.elapsed() < Duration::from_secs(8),
        "{:?}",
        from.elapsed()
    );
    assert_eq!(run.done.load(Ordering::Relaxed), 200 * RENAME_WEIGHT);
    assert!(b.0.join("199.moved").exists());
}

/// With the check, a source that cannot be read is still checked for size and time, as a
/// move without the check would be: a copy of another size is not let through (review M4).
#[test]
fn a_source_not_readable_is_still_checked_for_size_and_time() {
    use std::os::windows::fs::OpenOptionsExt;
    let b = Scratch::new("verify-locked");
    let (src, copy) = (b.0.join("source.txt"), b.0.join("copie.txt"));
    std::fs::write(&src, b"bonjour").unwrap();
    std::fs::write(&copy, b"bonjour, plus long").unwrap();
    // shared with no one: the check cannot open it to read
    let _locked = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&src)
        .unwrap();
    let pairs = vec![(src, copy)];
    let t = tracker();
    assert_eq!(check(&pairs, true, Transfer::Move, &t).differs, pairs);
    assert_eq!(check(&pairs, true, Transfer::Copy, &t).differs, pairs);
}

/// A copy that does not check out, in an operation whose leftovers the shell could not take:
/// what was left is said with the copies (review M5).
#[test]
fn a_copy_not_verified_carries_what_the_shell_left() {
    let b = Scratch::new("verify-left");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    let (a, copy) = (src.join("a.txt"), dst.join("a.txt"));
    std::fs::write(&a, b"bonjour").unwrap();
    std::fs::write(&copy, b"bonjouR").unwrap();
    let when = std::fs::metadata(&a).unwrap().modified().unwrap();
    std::fs::File::options()
        .write(true)
        .open(&copy)
        .unwrap()
        .set_modified(when)
        .unwrap();
    let mut t = tracker();
    t.verify = true;
    let t = Arc::new(t);
    let out = Outcome {
        failed: vec![Failed {
            src: src.join("refusé.txt"),
            dst: dst.join("refusé.txt"),
            only: None,
        }],
        copied: vec![(a.clone(), copy.clone())],
        ..Outcome::default()
    };
    let r =
        guard::with_no_shell(|| finish(Transfer::Copy, std::slice::from_ref(&src), &dst, &t, out));
    let e = r.expect_err("a copy differs");
    let n = e.downcast_ref::<NotVerified>().expect("not verified");
    assert_eq!(n.differs, vec![(a, copy)]);
    assert_eq!(n.left, 1, "the item the shell left");
}

/// Another program has the old file, or the new one, open for a moment (an antivirus): the « Replace »
/// waits for it, a little, before the old file goes to the bin, and the shell's engine, which would ask
/// again, is not called.
#[test]
fn a_replacement_held_for_a_moment_is_made_and_the_old_file_kept() {
    let b = Scratch::new("replace-held");
    let (src, dst, bin) = (b.0.join("source"), b.0.join("cible"), b.0.join("corbeille"));
    for d in [&src, &dst, &bin] {
        std::fs::create_dir_all(d).unwrap();
    }
    let (from, to, old) = (src.join("a.txt"), dst.join("a.txt"), bin.join("a.txt"));
    for (kind, held) in [
        (Transfer::Copy, &to),
        (Transfer::Move, &to),
        (Transfer::Move, &from),
    ] {
        std::fs::write(&from, "neuf").unwrap();
        std::fs::write(&to, "ancien").unwrap();
        let _ = std::fs::remove_file(&old);
        let mut t = answering(Resolve::Replace);
        // (held from the answer on)
        let at = held.clone();
        t.ask = Some(Box::new(move |_| {
            let file = held_open(&at);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                drop(file);
            });
            Some(vec![Resolve::Replace])
        }));
        let (binned, place) = (t.binned.clone(), old.clone());
        t.on_replaced = Some(Box::new(move |old| {
            std::fs::rename(old, &place).expect("the bin is offered a file nobody holds");
            lock(&binned).push((old.to_path_buf(), place.clone()));
            fileops::Kept::Elsewhere
        }));
        let t = Arc::new(t);
        let r =
            guard::with_no_shell(|| transfer(kind, std::slice::from_ref(&from), &dst, t.clone()));
        assert!(r.unwrap(), "{kind:?} {held:?}");
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "neuf");
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "ancien");
        assert_eq!(*lock(&t.binned), [(to.clone(), old.clone())]);
        assert_eq!(from.exists(), kind == Transfer::Copy);
        assert_eq!(std::fs::read_dir(&dst).unwrap().count(), 1);
    }
}

/// `p` read by another program that lets it be deleted, as an antivirus does.
fn read_by_another(p: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1 | 2 | 4)
        .open(p)
        .unwrap()
}

/// `dir` by its drive, and by this machine's own share of it where there is one.
fn near_and_far(dir: &Path) -> Vec<PathBuf> {
    let text = dir.to_str().unwrap();
    let far = PathBuf::from(format!(r"\\localhost\{}${}", &text[..1], &text[2..]));
    let mut dirs = vec![dir.to_path_buf()];
    if far.is_dir() {
        dirs.push(far);
    } else {
        eprintln!("not tried on a share: {} is not there", far.display());
    }
    dirs
}

/// Where there is no bin, an old file that another program reads (and lets go: an antivirus) is
/// replaced all the same, and the shell's engine, which would ask again, is not called (issue 167):
/// at once on a disk, once the reading ends on a share.
#[test]
fn an_old_file_being_read_is_replaced_without_a_bin() {
    let b = Scratch::new("replace-read");
    for (far, dir) in near_and_far(&b.0).into_iter().enumerate() {
        for kind in [Transfer::Copy, Transfer::Move] {
            let (src, dst) = (dir.join("source"), dir.join("cible"));
            for d in [&src, &dst] {
                std::fs::create_dir_all(d).unwrap();
            }
            let (from, to) = (src.join("a.txt"), dst.join("a.txt"));
            std::fs::write(&from, "neuf").unwrap();
            std::fs::write(&to, "ancien").unwrap();
            let mut t = answering(Resolve::Replace);
            let still = Arc::new(Mutex::new(None));
            let (at, keep) = (to.clone(), still.clone());
            // (read from the answer on)
            t.ask = Some(Box::new(move |_| {
                let file = read_by_another(&at);
                if far == 0 {
                    *lock(&keep) = Some(file);
                } else {
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(100));
                        drop(file);
                    });
                }
                Some(vec![Resolve::Replace])
            }));
            let r = guard::with_no_shell(|| {
                transfer(kind, std::slice::from_ref(&from), &dst, Arc::new(t))
            });
            assert!(r.unwrap(), "{kind:?} {}", dir.display());
            assert_eq!(std::fs::read_to_string(&to).unwrap(), "neuf");
            assert_eq!(from.exists(), kind == Transfer::Copy);
            if let Some(mut old) = lock(&still).take() {
                let mut text = String::new();
                std::io::Read::read_to_string(&mut old, &mut text).unwrap();
                assert_eq!(text, "ancien", "its reader keeps the old one");
            }
        }
    }
}

/// Where there is a bin, one that could not take the old file, open for now, is not gone round: the
/// old file would go for good as soon as it is let go.
#[test]
fn an_open_old_file_is_not_replaced_beside_a_bin() {
    let b = Scratch::new("replace-read-bin");
    let (from, to) = (b.0.join("neuf.txt"), b.0.join("a.txt"));
    if super::super::fastrecycle::bin_refuses_any(std::slice::from_ref(&to)) {
        eprintln!("not run: no bin for {}", to.display());
        return;
    }
    std::fs::write(&from, "neuf").unwrap();
    std::fs::write(&to, "ancien").unwrap();
    let _reader = read_by_another(&to);
    let mut t = tracker();
    t.on_replaced = Some(Box::new(|_| fileops::Kept::No));
    let r = replace_into(&from, &to, None, &t);
    assert!(matches!(r, Err(NotReplaced::Refused(_))), "{r:?}");
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "ancien");
    assert_eq!(std::fs::read_to_string(&from).unwrap(), "neuf");
}

/// An open old file stays, whole and under its name, when the new one does not come, when it is
/// being written, and when it is not the one that may be replaced any more.
#[test]
fn an_open_old_file_stays_when_it_cannot_be_replaced() {
    let b = Scratch::new("replace-read-fails");
    for (i, dir) in near_and_far(&b.0).into_iter().enumerate() {
        let dir = dir.join(i.to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("neuf.txt"), dir.join("a.txt"));
        let text = |p: &Path| std::fs::read_to_string(p).unwrap();
        std::fs::write(&to, "ancien").unwrap();
        let only = Seen::now(&to).unwrap();
        let t = tracker();
        let replace = || {
            let refused = ERROR_ACCESS_DENIED.to_hresult().into();
            replace_open(&from, &to, only, refused, &t)
        };
        let reader = read_by_another(&to);
        assert!(matches!(replace(), Err(NotReplaced::Refused(_))));
        assert_eq!(text(&to), "ancien");
        drop(reader);

        std::fs::write(&from, "neuf").unwrap();
        let writer = std::fs::OpenOptions::new().append(true).open(&to).unwrap();
        assert!(matches!(replace(), Err(NotReplaced::Refused(_))));
        assert_eq!((text(&to), text(&from)), ("ancien".into(), "neuf".into()));
        drop(writer);

        std::fs::write(&to, "changé par un autre").unwrap();
        let _reader = read_by_another(&to);
        assert!(matches!(replace(), Err(NotReplaced::Changed)));
        assert_eq!(text(&to), "changé par un autre");
        assert_eq!(text(&from), "neuf");
        assert_eq!(*lock(&t.changed), [to]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    }
}

/// Where every replacement is refused, the wait is that of the first ones: the others say so at once.
#[test]
fn replacements_refused_for_good_are_not_waited_for_one_by_one() {
    let b = Scratch::new("replace-refused");
    let (from, to) = (b.0.join("neuf.txt"), b.0.join("a.txt"));
    std::fs::write(&from, "neuf").unwrap();
    std::fs::write(&to, "ancien").unwrap();
    let _held = held_open(&to);
    let t = tracker();
    let took = || {
        let since = Instant::now();
        let r = replace_into(&from, &to, None, &t);
        assert!(matches!(r, Err(NotReplaced::Refused(_))), "{r:?}");
        since.elapsed()
    };
    assert!(took() >= REPLACE_WAIT);
    assert!(t.waits.load(Ordering::Relaxed) >= REPLACE_WAIT.as_millis() as u64);
    t.waits
        .store(REPLACE_WAIT_ALL.as_millis() as u64, Ordering::Relaxed);
    assert!(took() < REPLACE_WAIT);
}

/// A file changed while its replacement waits is not the one that may be replaced any more: it stays.
#[test]
fn a_file_changed_while_its_replacement_waits_stays() {
    let b = Scratch::new("replace-changed");
    let (from, to) = (b.0.join("neuf.txt"), b.0.join("a.txt"));
    std::fs::write(&from, "neuf").unwrap();
    std::fs::write(&to, "ancien").unwrap();
    let only = Seen::now(&to).unwrap();
    let open = held_open(&to);
    let at = to.clone();
    let changes = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        std::fs::write(&at, "un autre, plus long").unwrap();
        drop(open);
    });
    let t = tracker();
    let r = replace_into(&from, &to, only, &t);
    changes.join().unwrap();
    assert!(matches!(r, Err(NotReplaced::Changed)), "{r:?}");
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "un autre, plus long");
    assert!(from.exists());
    assert_eq!(*lock(&t.changed), [to]);
}

/// A replacement Windows refused goes to the shell's engine, which would replace whatever is there:
/// not once another file took the name.
#[test]
fn a_refused_replacement_is_looked_at_again_before_the_shell() {
    let b = Scratch::new("only-shell");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    let failed = ["a.txt", "b.txt"].map(|name| {
        std::fs::write(src.join(name), "neuf").unwrap();
        std::fs::write(dst.join(name), "ancien").unwrap();
        Failed {
            src: src.join(name),
            dst: dst.join(name),
            only: Seen::now(&dst.join(name)).unwrap(),
        }
    });
    std::fs::write(dst.join("b.txt"), "un autre").unwrap();
    let t = Arc::new(tracker());
    let out = Outcome {
        failed: failed.into(),
        ..Outcome::default()
    };
    let r =
        guard::with_no_shell(|| finish(Transfer::Copy, std::slice::from_ref(&src), &dst, &t, out));
    let e = r.expect_err("no shell");
    let left = e.downcast_ref::<PartlyDone>().expect("one left").left;
    assert_eq!(left, Some(1), "a.txt alone");
    assert_eq!(*lock(&t.changed), [dst.join("b.txt")]);
}

/// The check of a big file tells its progress as it reads, never going back, and lets go
/// on Annuler in the middle of the file (review M6).
#[test]
fn the_check_of_a_big_file_tells_its_progress_and_stops_inside_it() {
    let b = Scratch::new("verify-big");
    let (src, copy) = (b.0.join("gros.bin"), b.0.join("copie.bin"));
    let bytes: Vec<u8> = (0..64u32 << 20).map(|i| (i % 251) as u8).collect();
    std::fs::write(&src, &bytes).unwrap();
    std::fs::copy(&src, &copy).unwrap();
    let pairs = vec![(src, copy)];
    // to its end
    let mut t = tracker();
    let told = Arc::new(Mutex::new(Vec::new()));
    let to = told.clone();
    t.on_verify = Some(Box::new(move |p| lock(&to).push(p)));
    assert!(check(&pairs, true, Transfer::Copy, &t).is_empty());
    let told = lock(&told).clone();
    assert!(
        told.iter().any(|&p| p > 0 && p < 1000),
        "told inside the file: {told:?}"
    );
    assert!(
        told.windows(2).all(|w| w[0] <= w[1]),
        "never back: {told:?}"
    );
    assert_eq!(told.last(), Some(&1000));
    // Annuler at the first step inside the file
    let mut t = tracker();
    let cancel = t.cancel.clone();
    let told = Arc::new(Mutex::new(Vec::new()));
    let to = told.clone();
    t.on_verify = Some(Box::new(move |p| {
        lock(&to).push(p);
        if p > 0 {
            cancel.store(true, Ordering::Relaxed);
        }
    }));
    let _ = check(&pairs, true, Transfer::Copy, &t);
    let told = lock(&told).clone();
    assert!(
        told.last().is_some_and(|&p| p < 1000),
        "stopped inside the file: {told:?}"
    );
}

/// A read error without Windows' code is said as « cannot read from the device », never as
/// code 0, « the operation succeeded » (review F2).
#[test]
fn a_read_error_without_a_code_is_a_read_fault() {
    assert_eq!(read_error(&std::io::Error::other("x")), 30);
    assert_eq!(read_error(&std::io::Error::from_raw_os_error(5)), 5);
}

/// Several threads checking many files: the progress told never goes back, however long the
/// one told takes to hear it (review F3).
#[test]
fn the_check_s_progress_never_goes_back_on_several_threads() {
    let b = Scratch::new("verify-many");
    let pairs: Vec<(PathBuf, PathBuf)> = (0..64)
        .map(|i| {
            let (src, copy) = (b.0.join(format!("{i}.bin")), b.0.join(format!("{i}.copie")));
            std::fs::write(&src, vec![i as u8; 256 << 10]).unwrap();
            std::fs::copy(&src, &copy).unwrap();
            (src, copy)
        })
        .collect();
    let mut t = tracker();
    let told = Arc::new(Mutex::new(Vec::new()));
    let to = told.clone();
    t.on_verify = Some(Box::new(move |p| {
        // (a hearer slower on some values than on others: told out of order, it shows)
        if p % 2 == 0 {
            std::thread::sleep(Duration::from_millis(3));
        }
        lock(&to).push(p);
    }));
    assert!(check(&pairs, true, Transfer::Copy, &t).is_empty());
    let told = lock(&told).clone();
    assert!(
        told.windows(2).all(|w| w[0] <= w[1]),
        "never back: {told:?}"
    );
    assert_eq!(told.last(), Some(&1000));
}

/// The plan's measure: a file of 200 MB copied at a limit of 20 MB/s takes ten seconds,
/// within 15 %.
#[test]
fn a_file_of_200_mb_at_20_mb_s_takes_ten_seconds() {
    let b = Scratch::new("speed-measure");
    let (src, dst) = (b.0.join("gros.bin"), b.0.join("cible"));
    std::fs::create_dir_all(&dst).unwrap();
    let bytes: Vec<u8> = (0..200u32 << 20).map(|i| (i % 253) as u8).collect();
    std::fs::write(&src, &bytes).unwrap();
    drop(bytes);
    let t = tracker();
    t.limit.store(20 << 20, Ordering::Relaxed);
    let t = Arc::new(t);
    let from = Instant::now();
    assert!(transfer(Transfer::Copy, std::slice::from_ref(&src), &dst, t).unwrap());
    let took = from.elapsed();
    eprintln!("200 MB at 20 MB/s: {took:?}");
    assert!(
        took >= Duration::from_millis(8500) && took <= Duration::from_millis(11500),
        "{took:?}"
    );
    assert_eq!(
        std::fs::metadata(dst.join("gros.bin")).unwrap().len(),
        200 << 20
    );
}

/// Set for the process that [`a_copy_cut_by_the_end_of_its_process_never_looks_whole`] starts: the
/// folder it copies in.
const CUT: &str = "HOLD_TEST_CUT_COPY";

/// Not a test by itself: the copy that is cut, in a process of its own.
#[test]
fn copy_to_cut() {
    let Some(dir) = std::env::var_os(CUT).map(PathBuf::from) else {
        return;
    };
    let t = tracker();
    t.limit.store(8 << 20, Ordering::Relaxed);
    let _ = transfer(
        Transfer::Copy,
        &[dir.join("source")],
        &dir.join("cible"),
        Arc::new(t),
    );
}

/// Windows shutting down, the Task Manager: Hold ends in the middle of a file. What is there has not
/// the file's own name.
#[test]
fn a_copy_cut_by_the_end_of_its_process_never_looks_whole() {
    let b = Scratch::new("cut");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    let big: Vec<u8> = (0..48u32 << 20).map(|i| (i % 253) as u8 + 1).collect();
    std::fs::write(src.join("gros.bin"), &big).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "ops::fastcopy::tests::copy_to_cut"])
        .env(CUT, &b.0)
        .spawn()
        .unwrap();
    // (6 s at its speed limit: cut once it is under way)
    let begun =
        || std::fs::read_dir(dst.join("source")).is_ok_and(|d| d.flatten().next().is_some());
    let until = Instant::now() + Duration::from_secs(20);
    while !begun() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(1500));
    assert!(child.try_wait().unwrap().is_none(), "the copy is under way");
    child.kill().unwrap();
    child.wait().unwrap();
    let left: Vec<_> = std::fs::read_dir(dst.join("source"))
        .unwrap()
        .flatten()
        .map(|e| {
            let bytes = std::fs::read(e.path()).unwrap();
            let good = bytes.iter().zip(&big).take_while(|(a, b)| a == b).count();
            (e.file_name(), bytes.len(), good)
        })
        .collect();
    let [(name, _, good)] = &left[..] else {
        panic!("one file was begun: {left:?}");
    };
    assert!(name.to_string_lossy().ends_with(".holdpart"), "{left:?}");
    assert!(*good < big.len(), "it was cut before its end: {left:?}");
}

/// A name that has no room for the temporary one's additions is copied all the same, in bytes too
/// (three for each « 日 »).
#[test]
fn a_name_as_long_as_they_come_is_copied() {
    let b = Scratch::new("long");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    let names = [
        format!("{}1.txt", "a".repeat(250)),
        format!("{}2.txt", "a".repeat(250)),
        format!("{}.txt", "日".repeat(251)),
    ];
    for n in &names {
        let bytes = n.repeat(PART_MIN as usize / n.len() + 1);
        std::fs::write(long_path_buf(&src.join(n)), bytes).unwrap();
        let part = part_name(&dst.join(n), "1234-1700000000000-12-345");
        assert!(part.file_name().unwrap().len() <= PART_NAME_MAX);
    }
    let sources: Vec<_> = names.iter().map(|n| src.join(n)).collect();
    assert!(transfer(Transfer::Copy, &sources, &dst, Arc::new(tracker())).unwrap());
    for n in &names {
        let there = std::fs::read_to_string(long_path_buf(&dst.join(n))).unwrap();
        assert!(there.starts_with(n) && there.len() as u64 >= PART_MIN);
    }
    assert_eq!(parts_left(&dst), 0);
}

/// `p` for the standard library, however long.
fn long_path_buf(p: &Path) -> PathBuf {
    PathBuf::from(format!(r"\\?\{}", p.display()))
}

/// A file that takes the name while the copy is under way stays, and the copy leaves nothing, be its
/// source read-only.
#[test]
fn a_name_taken_during_the_copy_is_kept() {
    let b = Scratch::new("taken");
    let (src, dst) = (b.0.join("a.txt"), b.0.join("cible"));
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(&src, vec![b'n'; PART_MIN as usize]).unwrap();
    let mut perm = std::fs::metadata(&src).unwrap().permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&src, perm).unwrap();
    std::fs::write(dst.join("a.txt"), b"d'un autre").unwrap();
    let t = tracker();
    let run = Run::new(&t, PART_MIN);
    let job = Job {
        src: src.clone(),
        dst: dst.join("a.txt"),
        size: PART_MIN,
        op: Op::Copy,
        replace: false,
        only: None,
    };
    assert!(matches!(
        run_job(&job, &run.tag(None), &run),
        Err(NotReplaced::Refused(_))
    ));
    assert_eq!(std::fs::read(dst.join("a.txt")).unwrap(), b"d'un autre");
    assert_eq!(parts_left(&dst), 0);
}

/// Another program has the new file open as it is whole: the copy waits for it, a little.
#[test]
fn a_file_looked_at_as_it_is_whole_gets_its_name() {
    use std::os::windows::fs::OpenOptionsExt;
    let b = Scratch::new("looked");
    let (tmp, dst) = (b.0.join(".a.txt.1-1.holdpart"), b.0.join("a.txt"));
    std::fs::write(&tmp, b"neuf").unwrap();
    // (reading shared, not deleting nor renaming)
    let open = std::fs::File::options()
        .read(true)
        .share_mode(1)
        .open(&tmp)
        .unwrap();
    assert!(move_into_place(&tmp, &dst, false).is_err(), "it is held");
    let looks = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1200));
        drop(open);
    });
    give_name(&tmp, &dst, &|| false).unwrap();
    looks.join().unwrap();
    assert_eq!(std::fs::read(&dst).unwrap(), b"neuf");
}

/// A temporary file another program holds when it is to go goes at the end of the run, once let go;
/// one still held stays, and the run ends all the same.
#[test]
fn a_temporary_file_held_goes_at_the_end() {
    use std::os::windows::fs::OpenOptionsExt;
    let b = Scratch::new("held-part");
    let t = Tracker::new(Box::new(|_, _, _| {}), Arc::default());
    let run = Run::new(&t, 1);
    let held = |name: &str| {
        let tmp = b.0.join(name);
        std::fs::write(&tmp, b"en partie").unwrap();
        // (reading shared, not deleting)
        let open = std::fs::File::options().read(true).share_mode(1).open(&tmp);
        drop_part(&tmp, &run);
        assert!(tmp.exists(), "it is held");
        (tmp, open.unwrap())
    };
    let (soon, open) = held(".a.txt.1-1.holdpart");
    let (_late, _still) = held(".b.txt.1-2.holdpart");
    let lets_go = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        drop(open);
    });
    let since = Instant::now();
    drop_parts_left(&run);
    lets_go.join().unwrap();
    assert!(!soon.exists());
    assert_eq!(parts_left(&b.0), 1);
    assert!(since.elapsed() < PARTS_WAIT * 4, "{:?}", since.elapsed());
}

/// A share that lets files be added and none be renamed or deleted: the copy arrives all the same,
/// and only the first file (of each thread: one here) leaves its temporary one, which nobody may take
/// away.
#[test]
fn a_folder_that_lets_nothing_be_renamed_is_copied_into() {
    let b = Scratch::new("drop");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    let mut sources = Vec::new();
    for i in 0..3u8 {
        let p = src.join(format!("f{i}.bin"));
        std::fs::write(&p, vec![i + 1; PART_MIN as usize]).unwrap();
        sources.push(p);
    }
    let icacls = |args: &[&str]| {
        let out = std::process::Command::new("icacls")
            .arg(&dst)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    // (everyone: may not delete, here and in the files to come)
    icacls(&["/deny", "*S-1-1-0:(OI)(CI)(DE,DC)"]);
    let mut t = tracker();
    t.quiet = true;
    let t = Arc::new(t);
    let out = carry_out(&sources, &dst, &t, 1, (false, false), HashSet::new());
    let parts = parts_left(&dst);
    let arrived: Vec<_> = (0..3u8)
        .map(|i| std::fs::read(dst.join(format!("f{i}.bin"))).ok())
        .collect();
    icacls(&["/remove:d", "*S-1-1-0", "/T"]);
    assert!(out.failed.is_empty() && !out.cancelled, "{:?}", out.codes);
    for (i, bytes) in arrived.iter().enumerate() {
        assert_eq!(
            bytes.as_deref(),
            Some(&vec![i as u8 + 1; PART_MIN as usize][..])
        );
    }
    assert_eq!(parts, 1);
}

/// Onto another volume, the source of a move goes only once its copy has its name.
#[test]
fn a_move_whose_copy_gets_no_name_keeps_its_source() {
    let b = Scratch::new("move-part");
    let dst = b.0.join("cible");
    std::fs::create_dir_all(&dst).unwrap();
    let names = ["bon.bin", "pris.bin"];
    let sources: Vec<_> = names.iter().map(|n| b.0.join(n)).collect();
    for s in &sources {
        std::fs::write(s, vec![7; PART_MIN as usize]).unwrap();
    }
    // a file of that name comes once the plan is made, as the first copy is under way (the second
    // one after it: it could have its name before that file comes)
    ONE_AT_A_TIME.set(true);
    let (taken, once) = (dst.join("pris.bin"), AtomicBool::new(false));
    let mut t = Tracker::new(
        Box::new(move |_, _, _| {
            if !once.swap(true, Ordering::SeqCst) {
                std::fs::write(&taken, b"d'un autre").unwrap();
            }
        }),
        Arc::default(),
    );
    t.quiet = true;
    let t = Arc::new(t);
    let _ = across(Transfer::Move, &sources, &dst, &t);
    ONE_AT_A_TIME.set(false);
    assert!(!sources[0].exists() && sources[1].exists());
    assert_eq!(
        std::fs::read(dst.join("bon.bin")).unwrap().len(),
        PART_MIN as usize
    );
    assert_eq!(std::fs::read(dst.join("pris.bin")).unwrap(), b"d'un autre");
    assert_eq!(parts_left(&dst), 0);
}

/// The journals' folder of this test process ([`set_journal_dir`] takes one for the process).
fn journals() -> PathBuf {
    let d = std::env::temp_dir().join(format!("hold-journals-{}", std::process::id()));
    set_journal_dir(d.clone());
    d
}

/// The journals of the runs into `dest` (other tests journal into the same folder).
fn journals_into(dest: &Path) -> Vec<PathBuf> {
    let into = |p: &Path| {
        let records = crate::ops::journal::read(p).unwrap_or_default();
        records
            .first()
            .is_some_and(|h| h.len() >= 5 && h[0] == "B" && Path::new(&h[4]) == dest)
    };
    std::fs::read_dir(journals())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jrn") && into(p))
        .collect()
}

/// The temporary files under `dir`, all the way down.
fn parts_under(dir: &Path) -> usize {
    let mut n = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            if e.path().is_dir() {
                stack.push(e.path());
            } else if e.file_name().to_string_lossy().ends_with(".holdpart") {
                n += 1;
            }
        }
    }
    n
}

/// Hold ended in the middle of a copy (a crash, the end of Windows): files done (some not recorded),
/// one written in part under its name, temporary files torn. The next Hold finds it, and its resume
/// asks nothing, ends it as planned (the file the person chose to replace too), and leaves neither
/// journal nor temporary file.
#[test]
fn a_copy_cut_by_a_crash_is_found_then_resumed_without_asking() {
    let b = Scratch::new("resume");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    tree(&src);
    std::fs::create_dir_all(dst.join("source")).unwrap();
    std::fs::write(dst.join("source/racine.txt"), b"ancien").unwrap();
    journals();
    let mut p = plan(std::slice::from_ref(&src), &dst, false, HashSet::new());
    let n = p.conflicts.len();
    p.resolve(&vec![Resolve::Replace; n]);
    p.jobs = order(std::mem::take(&mut p.jobs));
    let sources = std::slice::from_ref(&src);
    let jr = journal_start((false, false), true, sources, &dst, &p).expect("journaled");
    for d in &p.dirs {
        let _ = std::fs::create_dir(d);
    }
    let t = tracker();
    let mut run = Run::new(&t, 1);
    run.stem = Some(jr.stem());
    let (n, mut partial) = (p.jobs.len(), false);
    for (i, j) in p.jobs.iter().enumerate() {
        let tag = run.tag(Some(i));
        if j.replace || j.size >= PART_MIN {
            // cut while written under its temporary name
            std::fs::write(part_name(&j.dst, &tag), b"moiti").unwrap();
        } else if i < n / 2 {
            run_job(j, &tag, &run).unwrap();
            if i % 4 != 0 {
                jr.done(i); // the record of every 4th is lost
            }
        } else if !partial {
            std::fs::write(&j.dst, b"moiti").unwrap();
            partial = true;
        }
    }
    assert!(partial && parts_under(&dst) >= 2);
    jr.sync();
    let journal = jr.path.clone();
    drop(jr); // Hold is gone: the journal stays
    let found = (interrupted().into_iter())
        .find(|i| i.journal == journal)
        .expect("the cut copy is found");
    assert_eq!(
        (found.kind, found.dest.as_path()),
        (Transfer::Copy, dst.as_path())
    );
    assert_eq!(found.sources, vec![src.clone()]);
    assert!(found.verify && found.cut.is_some());
    assert!(found.done > 0 && found.done < found.files, "{found:?}");
    let mut t = never_asking();
    t.verify = found.verify;
    // (what a « Remplacer » writes over is handed over as in any copy: to the bin in Hold — C1)
    let replaced = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
    let noted = replaced.clone();
    t.on_replaced = Some(Box::new(move |old: &Path| {
        noted.lock().unwrap().push(old.to_path_buf());
        crate::ops::fileops::Kept::No
    }));
    assert!(resume(&journal, Arc::new(t)).unwrap());
    same(&src, &dst.join("source"));
    assert!(!journal.exists(), "the journal goes once the copy is done");
    assert_eq!(parts_under(&dst), 0);
    let replaced = replaced.lock().unwrap();
    assert!(
        replaced.iter().any(|p| p.ends_with("racine.txt")),
        "{replaced:?}"
    );
}

/// A cut copy whose plan is two small files, nothing done; then `b.txt` put at its place by the
/// person, and `c.txt`, whole, its record lost. The journal, its source and its destination.
fn cut_with_a_file_come_since(b: &Scratch) -> (PathBuf, PathBuf, PathBuf) {
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(&src).unwrap();
    for n in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(src.join(n), format!("source {n}")).unwrap();
    }
    std::fs::create_dir_all(&dst).unwrap();
    journals();
    let sources = [src.join("a.txt"), src.join("b.txt"), src.join("c.txt")];
    let p = plan(&sources, &dst, false, HashSet::new());
    let jr = journal_start((false, false), false, &sources, &dst, &p).expect("journaled");
    jr.sync();
    let journal = jr.path.clone();
    drop(jr);
    // (an old file of the person's, come since the cut)
    std::fs::write(dst.join("b.txt"), b"a moi").unwrap();
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(978_307_200); // 2001
    let f = std::fs::File::options()
        .write(true)
        .open(dst.join("b.txt"))
        .unwrap();
    f.set_modified(old).unwrap();
    drop(f);
    // (copied whole before the cut, its record lost)
    std::fs::copy(src.join("c.txt"), dst.join("c.txt")).unwrap();
    (journal, src, dst)
}

/// A file come at a new file's place since the cut stays: the resume does not copy over it, and
/// names it; a whole copy whose record was lost is not copied again (review C2).
#[test]
fn a_file_that_came_there_since_the_cut_stays() {
    let b = Scratch::new("resume-came");
    let (journal, _src, dst) = cut_with_a_file_come_since(&b);
    let t = Arc::new(never_asking());
    resume(&journal, t.clone()).unwrap();
    assert_eq!(std::fs::read(dst.join("a.txt")).unwrap(), b"source a.txt");
    assert_eq!(
        std::fs::read(dst.join("b.txt")).unwrap(),
        b"a moi",
        "it stays"
    );
    assert_eq!(std::fs::read(dst.join("c.txt")).unwrap(), b"source c.txt");
    assert_eq!(*t.came.lock().unwrap(), vec![dst.join("b.txt")]);
    let mut resumed: Vec<_> = (t.resumed.lock().unwrap().iter())
        .map(|(_, to)| to.clone())
        .collect();
    resumed.sort();
    assert_eq!(resumed, [dst.join("a.txt"), dst.join("c.txt")]);
    assert!(!journal.exists());
}

/// A source or the destination not there: nothing is done, and the journal stays (review C3).
#[test]
fn a_resume_without_its_source_does_nothing_and_keeps_the_journal() {
    let b = Scratch::new("resume-gone");
    let (journal, src, dst) = cut_with_a_file_come_since(&b);
    let away = b.0.join("ailleurs");
    std::fs::rename(&src, &away).unwrap();
    let e = resume(&journal, Arc::new(never_asking())).unwrap_err();
    let why = e.downcast_ref::<NotResumed>().expect("not resumed");
    assert!(
        matches!(why, NotResumed::NotThere(_)) && why.kept(),
        "{why:?}"
    );
    assert!(journal.exists(), "the journal stays");
    assert!(!dst.join("a.txt").exists(), "nothing done");
    std::fs::rename(&away, &src).unwrap();
    std::fs::rename(&dst, b.0.join("cible-ailleurs")).unwrap();
    let e = resume(&journal, Arc::new(never_asking())).unwrap_err();
    assert!(e.downcast_ref::<NotResumed>().is_some_and(NotResumed::kept));
    discard(&journal);
}

/// A folder's move cut once its folders were made at the destination, its drive then gone: the
/// source is not taken for moved because its name is at the destination (review N1).
#[test]
fn a_move_whose_drive_is_gone_is_not_taken_for_done() {
    let b = Scratch::new("resume-drive-gone");
    let (key, dst) = (b.0.join("cle"), b.0.join("cible"));
    let src = key.join("Photos");
    std::fs::create_dir_all(&src).unwrap();
    for n in ["a.jpg", "b.jpg"] {
        std::fs::write(src.join(n), format!("photo {n}")).unwrap();
    }
    std::fs::create_dir_all(&dst).unwrap();
    journals();
    let sources = std::slice::from_ref(&src);
    let p = plan(sources, &dst, false, HashSet::new());
    let jr = journal_start((true, false), false, sources, &dst, &p).expect("journaled");
    for d in &p.dirs {
        let _ = std::fs::create_dir(d);
    }
    jr.sync();
    let journal = jr.path.clone();
    drop(jr);
    assert!(dst.join("Photos").is_dir(), "made before any file");
    // (the key pulled out: its folder, the source's parent, goes with it)
    let away = b.0.join("cle-ailleurs");
    std::fs::rename(&key, &away).unwrap();
    let e = resume(&journal, Arc::new(never_asking())).unwrap_err();
    let why = e.downcast_ref::<NotResumed>().expect("not resumed");
    assert_eq!(why, &NotResumed::NotThere(src.clone()));
    assert!(journal.exists(), "the journal stays");
    // plugged in again: resumed, the photos moved
    std::fs::rename(&away, &key).unwrap();
    assert!(resume(&journal, Arc::new(never_asking())).unwrap());
    assert_eq!(
        std::fs::read(dst.join("Photos").join("a.jpg")).unwrap(),
        b"photo a.jpg"
    );
    assert!(!src.exists(), "moved");
    assert!(!journal.exists(), "done");
}

/// Hold that does not close after all (an update put off): the journals its closing kept go, the
/// copies having been seen cancelled (review C4).
#[test]
fn a_closing_put_off_forgets_the_journals_it_kept() {
    let b = Scratch::new("resume-putoff");
    let (journal, ..) = cut_with_a_file_come_since(&b);
    let t = never_asking();
    t.exiting.store(true, Ordering::SeqCst);
    t.cancel.store(true, Ordering::SeqCst);
    let jr = Jr {
        w: Mutex::new((
            crate::ops::journal::rewrite(&journal, &[]).unwrap(),
            Instant::now(),
        )),
        path: journal.clone(),
    };
    end_journal(Some(jr), &t);
    assert!(journal.exists(), "kept by the closing");
    forget_kept();
    assert!(!journal.exists(), "forgotten once it does not close");
}

/// Abandonner: what was copied stays, the temporary files and the journal go.
#[test]
fn discarding_a_cut_copy_keeps_what_it_copied() {
    let b = Scratch::new("discard");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    tree(&src);
    std::fs::create_dir_all(&dst).unwrap();
    journals();
    let mut p = plan(std::slice::from_ref(&src), &dst, false, HashSet::new());
    p.jobs = order(std::mem::take(&mut p.jobs));
    let sources = std::slice::from_ref(&src);
    let jr = journal_start((false, false), false, sources, &dst, &p).expect("journaled");
    for d in &p.dirs {
        let _ = std::fs::create_dir(d);
    }
    let t = tracker();
    let mut run = Run::new(&t, 1);
    run.stem = Some(jr.stem());
    let mut done = Vec::new();
    for (i, j) in p.jobs.iter().enumerate() {
        let tag = run.tag(Some(i));
        if j.size >= PART_MIN {
            std::fs::write(part_name(&j.dst, &tag), b"moiti").unwrap();
        } else if done.len() < 10 {
            run_job(j, &tag, &run).unwrap();
            jr.done(i);
            done.push(j.dst.clone());
        }
    }
    assert!(parts_under(&dst) > 0);
    let journal = jr.path.clone();
    drop(jr);
    discard(&journal);
    assert!(!journal.exists());
    assert_eq!(parts_under(&dst), 0);
    assert!(done.iter().all(|d| d.exists()), "what was copied stays");
}

/// A copy that Hold's closing stops (decision 129) keeps its journal, and nothing of it is left
/// under a temporary name (smoke.ps1's « Windows shuts down » step); the next Hold carries it on.
#[test]
fn closing_hold_keeps_the_journal_of_the_copy_it_stops() {
    let b = Scratch::new("exit");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    tree(&src);
    std::fs::create_dir_all(&dst).unwrap();
    journals();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let t = Tracker::new(
        // (stopped at the first report)
        Box::new(move |_, _, _| c2.store(true, Ordering::Relaxed)),
        cancel,
    );
    t.exiting.store(true, Ordering::Relaxed);
    let sources = std::slice::from_ref(&src);
    assert!(!transfer(Transfer::Copy, sources, &dst, Arc::new(t)).unwrap());
    let kept = journals_into(&dst);
    assert_eq!(kept.len(), 1, "the journal stays");
    assert_eq!(parts_under(&dst), 0, "nothing under a temporary name");
    let found = (interrupted().into_iter())
        .find(|i| i.journal == kept[0])
        .expect("found at the next start");
    assert!(found.done < found.files);
    assert!(resume(&kept[0], Arc::new(never_asking())).unwrap());
    same(&src, &dst.join("source"));
    assert!(journals_into(&dst).is_empty());
}

/// The same for a move to another volume: resumed, its sources go once their copies are checked.
#[test]
fn a_move_stopped_by_closing_hold_resumes_and_its_sources_go() {
    let b = Scratch::new("exit-move");
    let (src, dst, model) = (b.0.join("source"), b.0.join("cible"), b.0.join("modèle"));
    tree(&src);
    tree(&model);
    std::fs::create_dir_all(&dst).unwrap();
    journals();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let t = Tracker::new(
        Box::new(move |_, _, _| c2.store(true, Ordering::Relaxed)),
        cancel,
    );
    t.exiting.store(true, Ordering::Relaxed);
    let t = Arc::new(t);
    let sources = std::slice::from_ref(&src);
    assert!(!across(Transfer::Move, sources, &dst, &t).unwrap());
    assert!(
        src.join("a/b/gros.bin").exists(),
        "no source goes before the check"
    );
    let kept = journals_into(&dst);
    assert_eq!(kept.len(), 1, "the journal stays");
    let found = (interrupted().into_iter())
        .find(|i| i.journal == kept[0])
        .expect("found at the next start");
    assert_eq!(found.kind, Transfer::Move);
    assert!(resume(&kept[0], Arc::new(never_asking())).unwrap());
    same_content(&model, &dst.join("source"));
    assert!(!src.exists(), "the sources went");
    assert!(journals_into(&dst).is_empty());
}

/// A copy that ends, and one that the person cancels, leave no journal.
#[test]
fn a_copy_that_ends_or_is_cancelled_leaves_no_journal() {
    let b = Scratch::new("no-journal");
    let (src, dst, dst2) = (b.0.join("source"), b.0.join("cible"), b.0.join("cible 2"));
    tree(&src);
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::create_dir_all(&dst2).unwrap();
    journals();
    let sources = std::slice::from_ref(&src);
    assert!(transfer(Transfer::Copy, sources, &dst, Arc::new(tracker())).unwrap());
    assert!(journals_into(&dst).is_empty());
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let t = Tracker::new(
        Box::new(move |_, _, _| c2.store(true, Ordering::Relaxed)),
        cancel,
    );
    assert!(!transfer(Transfer::Copy, sources, &dst2, Arc::new(t)).unwrap());
    assert!(journals_into(&dst2).is_empty());
}

/// The temporary name of a name too long is the same from one version of Hold to the next: a
/// journal left by an older one finds its files again (CRC-32 of the name in UTF-16).
#[test]
fn a_long_name_s_temporary_name_is_stable() {
    let dst = Path::new(r"C:\x").join(format!("{}.txt", "é".repeat(200)));
    let part = part_name(&dst, "1-2-3");
    assert_eq!(part.file_name().unwrap(), ".e1b611ea.1-2-3.holdpart");
}

/// An item gone since the request is named, and the others go all the same: through the shell's
/// engine alone, and as what Hold's engine left to it.
#[test]
fn an_item_that_is_gone_does_not_stop_the_others() {
    if guard::not_run_without_shell("an_item_that_is_gone_does_not_stop_the_others") {
        return;
    }
    let quiet_shell = windows::Win32::UI::Shell::FOF_NOERRORUI.0;
    for kind in [Transfer::Copy, Transfer::Move] {
        for whole in [false, true] {
            let b = Scratch::new("gone");
            let (src, dst) = (b.0.join("source"), b.0.join("cible"));
            std::fs::create_dir_all(&src).unwrap();
            std::fs::create_dir(&dst).unwrap();
            for n in ["a.txt", "c.txt"] {
                std::fs::write(src.join(n), n).unwrap();
            }
            let all = ["a.txt", "parti.txt", "c.txt"].map(|n| src.join(n));
            let t = Arc::new(never_asking());
            fileops::SAYS_YES.set(quiet_shell);
            let r = match whole {
                true => across(kind, &all, &dst, &t),
                false => fileops::transfer_tracked(kind, &all, &dst, t.clone()),
            };
            fileops::SAYS_YES.set(0);
            let case = format!("{kind:?} {whole} {r:?}");
            assert!(matches!(r, Ok(true)), "{case}");
            for n in ["a.txt", "c.txt"] {
                assert_eq!(std::fs::read_to_string(dst.join(n)).unwrap(), n, "{case}");
                assert_eq!(src.join(n).exists(), kind == Transfer::Copy, "{case}");
            }
            let told: Vec<_> = lock(&t.gone).iter().map(|(p, _)| p.clone()).collect();
            assert_eq!(told, [all[1].clone()], "{case}");
        }
    }
}

/// A file Hold's engine could not write, gone before the shell's has it: named too.
#[test]
fn a_leftover_that_is_gone_is_named() {
    if guard::not_run_without_shell("a_leftover_that_is_gone_is_named") {
        return;
    }
    let b = Scratch::new("gone-left");
    let (src, dst) = (b.0.join("source"), b.0.join("cible"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir(&dst).unwrap();
    std::fs::write(src.join("b.txt"), "b").unwrap();
    let failed = |n: &str| Failed {
        src: src.join(n),
        dst: dst.join(n),
        only: None,
    };
    let out = Outcome {
        failed: vec![failed("parti.txt"), failed("b.txt")],
        ..Outcome::default()
    };
    let t = Arc::new(tracker());
    fileops::SAYS_YES.set(windows::Win32::UI::Shell::FOF_NOERRORUI.0);
    let sources = ["parti.txt", "b.txt"].map(|n| src.join(n));
    let r = finish(Transfer::Copy, &sources, &dst, &t, out);
    fileops::SAYS_YES.set(0);
    assert!(matches!(r, Ok(true)), "{r:?}");
    assert_eq!(std::fs::read_to_string(dst.join("b.txt")).unwrap(), "b");
    let told: Vec<_> = lock(&t.gone).iter().map(|(p, _)| p.clone()).collect();
    assert_eq!(told, [src.join("parti.txt")]);
}

/// A move to another volume, one file of a folder gone before the shell's engine has it: what was
/// copied goes from the source, what was not stays.
#[test]
fn a_move_with_a_leftover_that_is_gone_takes_only_what_was_copied() {
    if guard::not_run_without_shell("a_move_with_a_leftover_that_is_gone") {
        return;
    }
    let b = Scratch::new("gone-move");
    let (src, dst) = (b.0.join("d"), b.0.join("cible"));
    std::fs::create_dir_all(dst.join("d")).unwrap();
    std::fs::create_dir(&src).unwrap();
    let pair = |n: &str| (src.join(n), dst.join("d").join(n));
    for n in ["a.txt", "arrive.txt"] {
        std::fs::write(src.join(n), n).unwrap();
    }
    std::fs::copy(pair("a.txt").0, pair("a.txt").1).unwrap();
    let failed = Failed {
        src: src.join("parti.txt"),
        dst: dst.join("d").join("parti.txt"),
        only: None,
    };
    let out = Outcome {
        copied: vec![pair("a.txt")],
        was: vec![AsCopied::now(&src.join("a.txt")).ok()],
        undo: vec![(src.clone(), dst.join("d"))],
        failed: vec![failed],
        ..Outcome::default()
    };
    let t = Arc::new(tracker());
    let r = finish(Transfer::Move, std::slice::from_ref(&src), &dst, &t, out);
    assert!(matches!(r, Ok(true)), "{r:?}");
    assert_eq!(std::fs::read_to_string(pair("a.txt").1).unwrap(), "a.txt");
    // (one nobody copied: it came meanwhile)
    assert!(!pair("a.txt").0.exists() && pair("arrive.txt").0.exists());
    let told: Vec<_> = lock(&t.gone).iter().map(|(p, _)| p.clone()).collect();
    assert_eq!(told, [src.join("parti.txt")]);
}

/// A move from two volumes: an item gone from the first took no place, and the other's keeps its name.
#[test]
fn an_item_that_is_gone_takes_no_place() {
    if guard::not_run_without_shell("an_item_that_is_gone_takes_no_place") {
        return;
    }
    let b = Scratch::new("gone-place");
    let (one, two) = (b.0.join("un"), b.0.join("deux"));
    let dst = b.0.join("cible");
    for d in [&one, &two, &dst] {
        std::fs::create_dir(d).unwrap();
    }
    std::fs::write(two.join("x.txt"), "deux").unwrap();
    let t = Arc::new(tracker());
    let (here, there) = ([one.join("x.txt")], [two.join("x.txt")]);
    let r = in_parts(Transfer::Move, &here, &there, &dst, &t);
    assert!(matches!(r, Ok(true)), "{r:?}");
    let names: Vec<_> = (std::fs::read_dir(&dst).unwrap())
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["x.txt"]);
    assert_eq!(lock(&t.gone).len(), 1);
}

/// The files under `dir`, each path opened as it is written, with their text.
fn texts(dir: &Path) -> Vec<(String, String)> {
    let root = crate::wide::verbatim(dir);
    let (mut out, mut stack) = (Vec::new(), vec![root.clone()]);
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            match e.file_type().unwrap().is_dir() {
                true => stack.push(e.path()),
                false => {
                    let name = e.path().strip_prefix(&root).unwrap().display().to_string();
                    out.push((name, std::fs::read_to_string(e.path()).unwrap()));
                }
            }
        }
    }
    out.sort();
    out
}

/// Windows drops the dot a name ends with: `photos.` as a plain path is `photos`. The item asked for
/// is the one copied or moved, whether the other is there or not, and the other stays as it is.
#[test]
fn a_name_that_ends_in_a_dot_is_copied_and_moved_itself() {
    let put = |at: PathBuf, text: &str| {
        let at = crate::wide::verbatim(&at);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    };
    let own = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        (list.iter().map(|(n, t)| (n.to_string(), t.to_string()))).collect()
    };
    let hold = |kind, src: PathBuf, dst: &Path, far: bool| {
        // (nothing may reach the shell, which knows no such name)
        fileops::NO_ENGINE.set(true);
        let t = Arc::new(never_asking());
        let r = match far {
            true => across(kind, &[src], dst, &t),
            false => transfer(kind, &[src], dst, t),
        };
        fileops::NO_ENGINE.set(false);
        assert!(r.unwrap());
    };
    for twin in [false, true] {
        for (kind, far) in [
            (Transfer::Copy, false),
            (Transfer::Move, false),
            (Transfer::Move, true),
        ] {
            for (one, files) in [
                (
                    "photos.",
                    &[(r"photos.\a.txt", "un"), (r"photos.\s \b.txt", "deux")][..],
                ),
                ("a.txt ", &[("a.txt ", "un")]),
                ("x", &[(r"x\photos.\a.txt", "un")]),
            ] {
                let b = Scratch::new("dots");
                let (src, dst) = (b.0.join("source"), b.0.join("cible."));
                std::fs::create_dir(crate::wide::verbatim(&dst)).unwrap();
                files.iter().for_each(|(n, text)| put(src.join(n), text));
                // the item Windows would take for it, beside the source and beside the copy
                let other = match one {
                    "a.txt " => "a.txt",
                    "photos." => r"photos\a.txt",
                    _ => r"y\a.txt",
                };
                if twin {
                    put(src.join(other), "autre");
                    put(dst.join(other), "la");
                    put(b.0.join(r"cible\garde.txt"), "garde");
                }
                hold(kind, src.join(one), &dst, far);
                let with = |mut l: Vec<(String, String)>, text: &str| {
                    if twin {
                        l.push((other.into(), text.into()));
                    }
                    l.sort();
                    l
                };
                let case = format!("{one:?} {kind:?} twin {twin} far {far}");
                assert_eq!(texts(&dst), with(own(files), "la"), "{case}");
                let left = if kind == Transfer::Copy {
                    own(files)
                } else {
                    Vec::new()
                };
                assert_eq!(texts(&src), with(left, "autre"), "{case}");
                assert!(!twin || b.0.join(r"cible\garde.txt").exists(), "{case}");
            }
        }
    }
}

/// Both in one folder: each arrives with what it holds.
#[test]
fn a_folder_and_its_twin_with_a_dot_are_copied_both() {
    let b = Scratch::new("dots-both");
    let (src, dst) = (b.0.join("x"), b.0.join("cible"));
    std::fs::create_dir(&dst).unwrap();
    for (n, text) in [("photos.", "point"), ("photos", "sans")] {
        let d = crate::wide::verbatim(&src.join(n));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), text).unwrap();
    }
    for far in [false, true] {
        let t = Arc::new(never_asking());
        let at = if far { b.0.join("loin") } else { dst.clone() };
        let _ = std::fs::create_dir(&at);
        let kind = if far { Transfer::Move } else { Transfer::Copy };
        assert!(across(kind, std::slice::from_ref(&src), &at, &t).unwrap());
        let want = [(r"x\photos.\a.txt", "point"), (r"x\photos\a.txt", "sans")];
        let mut want = want.map(|(n, t)| (n.to_string(), t.to_string()));
        want.sort();
        assert_eq!(texts(&at), want, "{far}");
    }
    assert!(!src.exists());
}

/// The shell takes such a path for the item beside it: it is given none, and the others go.
#[test]
fn the_shell_is_not_given_a_name_that_ends_in_a_dot() {
    if guard::not_run_without_shell("the_shell_is_not_given_a_name_that_ends_in_a_dot") {
        return;
    }
    let b = Scratch::new("dots-shell");
    let (one, dst) = (b.0.join("a.txt."), b.0.join("cible"));
    std::fs::write(b.0.join("a.txt"), "autre").unwrap();
    std::fs::write(b.0.join("b.txt"), "b").unwrap();
    std::fs::write(crate::wide::verbatim(&one), "un").unwrap();
    std::fs::create_dir(&dst).unwrap();
    let mut t = tracker();
    t.quiet = true;
    let t = Arc::new(t);
    let both = [one.clone(), b.0.join("b.txt")];
    let r = fileops::transfer_tracked(Transfer::Copy, &both, &dst, t.clone());
    assert!(r.unwrap());
    assert_eq!(texts(&dst), [("b.txt".to_string(), "b".to_string())]);
    let failed: Vec<_> = lock(&t.failures).iter().map(|(_, p)| p.clone()).collect();
    assert_eq!(failed, [Some(one.clone())]);
    // the person's: the same, into a folder of such a name too
    std::fs::remove_file(dst.join("b.txt")).unwrap();
    let t = Arc::new(tracker());
    fileops::SAYS_YES.set(windows::Win32::UI::Shell::FOF_NOERRORUI.0);
    let r = fileops::transfer_tracked(Transfer::Copy, &both, &dst, t.clone());
    fileops::SAYS_YES.set(0);
    assert!(r.unwrap());
    assert_eq!(texts(&dst), [("b.txt".to_string(), "b".to_string())]);
    let told =
        |t: &Tracker| -> Vec<PathBuf> { lock(&t.gone).iter().map(|(p, _)| p.clone()).collect() };
    assert_eq!(told(&t), [one]);
    let (dotted, beside) = (b.0.join("d."), b.0.join("d"));
    std::fs::create_dir(crate::wide::verbatim(&dotted)).unwrap();
    std::fs::create_dir(&beside).unwrap();
    let t = Arc::new(tracker());
    let r = fileops::transfer_tracked(Transfer::Copy, &both[1..], &dotted, t.clone());
    assert!(r.unwrap());
    assert_eq!(told(&t), both[1..]);
    assert!(texts(&beside).is_empty());
}

/// Nor a folder with such a name in it, which a link inside sends whole to the shell; a move that
/// only renames it keeps all of it.
#[test]
fn the_shell_is_not_given_a_folder_that_holds_a_name_ending_in_a_dot() {
    use crate::wide::verbatim;
    if guard::not_run_without_shell(
        "the_shell_is_not_given_a_folder_that_holds_a_name_ending_in_a_dot",
    ) {
        return;
    }
    for quiet in [false, true] {
        let b = Scratch::new("dots-inside");
        let (src, dst) = (b.0.join("x"), b.0.join("cible"));
        let (inner, target) = (src.join("sous").join("photos."), b.0.join("but"));
        std::fs::create_dir_all(verbatim(&inner)).unwrap();
        std::fs::create_dir(src.join("sous").join("photos")).unwrap();
        std::fs::write(verbatim(&inner.join("d.txt")), "d").unwrap();
        for d in [&dst, &target] {
            std::fs::create_dir(d).unwrap();
        }
        std::fs::write(b.0.join("b.txt"), "b").unwrap();
        crate::links::create(
            hold_core::links::LinkKind::Junction,
            &target,
            &src.join("lien"),
        )
        .unwrap();
        let run = |kind, given: &[PathBuf]| {
            let mut t = tracker();
            t.quiet = quiet;
            let t = Arc::new(t);
            fileops::SAYS_YES.set(windows::Win32::UI::Shell::FOF_NOERRORUI.0);
            let r = fileops::transfer_tracked(kind, given, &dst, t.clone());
            fileops::SAYS_YES.set(0);
            assert!(r.unwrap(), "{quiet}");
            let gone = lock(&t.gone)
                .iter()
                .map(|(p, _)| p.clone())
                .collect::<Vec<_>>();
            let failed = lock(&t.failures)
                .iter()
                .filter_map(|(_, p)| p.clone())
                .collect();
            [gone, failed].concat()
        };
        let told = run(Transfer::Copy, &[src.clone(), b.0.join("b.txt")]);
        assert_eq!(told, std::slice::from_ref(&src), "{quiet}");
        assert_eq!(texts(&dst), [("b.txt".to_string(), "b".to_string())]);
        assert!(run(Transfer::Move, std::slice::from_ref(&src)).is_empty());
        let there = dst.join("x").join("sous").join("photos.").join("d.txt");
        assert_eq!(std::fs::read_to_string(verbatim(&there)).unwrap(), "d");
        assert!(!src.exists() && dst.join("x").join("lien").exists());
    }
}

/// Between two volumes that folder stays whole where it is; so does one the bin does not take, which
/// Windows would offer to delete for good. Looking into it stops with the operation.
#[test]
fn a_folder_the_shell_would_go_through_stays_whole() {
    use crate::wide::verbatim;
    let b = Scratch::new("dots-through");
    let (src, dst) = (b.0.join("x"), b.0.join("cible"));
    std::fs::create_dir_all(verbatim(&src.join("photos."))).unwrap();
    std::fs::create_dir(&dst).unwrap();
    std::fs::write(verbatim(&src.join("photos.").join("d.txt")), "d").unwrap();
    let link = src.join("lien");
    crate::links::create(hold_core::links::LinkKind::Junction, &dst, &link).unwrap();
    let whole = || {
        let there = verbatim(&src.join("photos.").join("d.txt"));
        assert_eq!(std::fs::read_to_string(there).unwrap(), "d");
        assert!(link.exists() && texts(&dst).is_empty());
    };
    let told =
        |t: &Tracker| -> Vec<PathBuf> { lock(&t.gone).iter().map(|(p, _)| p.clone()).collect() };

    let stopped = Arc::new(tracker());
    stopped.cancel.store(true, Ordering::Relaxed);
    let r = fileops::delete_through_engine(std::slice::from_ref(&src), true, stopped.clone());
    assert!(!r.unwrap() && told(&stopped).is_empty());
    whole();
    if guard::not_run_without_shell("a_folder_the_shell_would_go_through_stays_whole") {
        return;
    }
    let t = Arc::new(tracker());
    let r = fileops::delete_through_engine(std::slice::from_ref(&src), true, t.clone());
    assert!(r.unwrap());
    assert_eq!(told(&t), std::slice::from_ref(&src));
    whole();
    // (a share is another volume, and has no bin)
    let shared = PathBuf::from(format!(r"\\localhost\{}", src.display()).replacen(':', "$", 1));
    if !shared.is_dir() {
        eprintln!("NOT RUN: from another volume or without a bin, no administrative share");
        return;
    };
    let t = Arc::new(tracker());
    assert!(across(Transfer::Move, std::slice::from_ref(&shared), &dst, &t).unwrap());
    assert_eq!(told(&t), std::slice::from_ref(&shared));
    whole();
    let t = Arc::new(tracker());
    let r = fileops::delete_through_engine(std::slice::from_ref(&shared), false, t.clone());
    assert!(r.unwrap());
    assert_eq!(told(&t), [shared]);
    whole();
}

/// Hold's own rename, tried again for a file held at first, is known to the undo; and one onto the
/// item itself is no move.
#[test]
fn a_leftover_hold_renames_itself_is_in_the_results() {
    use crate::wide::verbatim;
    if guard::not_run_without_shell("a_leftover_hold_renames_itself_is_in_the_results") {
        return;
    }
    let b = Scratch::new("dots-leftover");
    let (src, dst) = (b.0.join("a.txt."), b.0.join("cible"));
    std::fs::create_dir(&dst).unwrap();
    std::fs::write(b.0.join("a.txt"), "autre").unwrap();
    std::fs::write(verbatim(&src), "un").unwrap();
    let at = dst.join("a.txt.");
    let move_to = |from: &Path, to: &Path| {
        let failed = Failed {
            src: from.to_path_buf(),
            dst: to.to_path_buf(),
            only: None,
        };
        let out = Outcome {
            failed: vec![failed],
            ..Outcome::default()
        };
        let t = Arc::new(tracker());
        let r = finish(Transfer::Move, &[from.to_path_buf()], &dst, &t, out);
        assert!(matches!(r, Ok(true)), "{r:?}");
        let (results, gone) = (lock(&t.results).clone(), lock(&t.gone).len());
        (results, gone)
    };
    assert_eq!(move_to(&src, &at), (vec![(src.clone(), at.clone())], 0));
    assert_eq!(std::fs::read_to_string(verbatim(&at)).unwrap(), "un");
    assert_eq!(std::fs::read_to_string(b.0.join("a.txt")).unwrap(), "autre");
    // (with another source, as the shell's part of a batch)
    std::fs::write(b.0.join("b.txt"), "b").unwrap();
    let t = Arc::new(tracker());
    let both = [at.clone(), b.0.join("b.txt")];
    assert!(fileops::transfer_tracked(Transfer::Move, &both, &dst, t.clone()).unwrap());
    let told: Vec<_> = lock(&t.gone).iter().map(|(p, _)| p.clone()).collect();
    assert_eq!(told, std::slice::from_ref(&at));
    assert_eq!(std::fs::read_to_string(verbatim(&at)).unwrap(), "un");
}

/// What the shell's engine did after Hold was refused is known to the undo, by the names it was
/// given: a file on its own, and one of a folder merged into another; not one of a folder that is
/// itself known, which is undone whole. For a move and for a copy.
#[test]
fn what_the_shell_did_after_a_refusal_is_in_the_results() {
    if guard::not_run_without_shell("what_the_shell_did_after_a_refusal_is_in_the_results") {
        return;
    }
    for (kind, name) in [(Transfer::Move, "move"), (Transfer::Copy, "copy")] {
        let b = Scratch::new(&format!("shell-undo-{name}"));
        let (src, dst) = (b.0.join("source"), b.0.join("cible"));
        let given = |rel: &str| (src.join(rel), dst.join(rel));
        let files = ["seul.txt", r"fusion\a.txt", r"neuf\b.txt"].map(given);
        for (from, to) in &files {
            for dir in [from, to].map(|p| p.parent().unwrap()) {
                std::fs::create_dir_all(dir).unwrap();
            }
            std::fs::write(from, "x").unwrap();
        }
        let failed = |(src, dst): &(PathBuf, PathBuf)| Failed {
            src: src.clone(),
            dst: dst.clone(),
            only: None,
        };
        let out = Outcome {
            failed: files.iter().map(failed).collect(),
            undo: vec![given("neuf")],
            ..Outcome::default()
        };
        let t = Arc::new(tracker());
        let sources = ["seul.txt", "fusion", "neuf"].map(|n| src.join(n));
        let r = finish(kind, &sources, &dst, &t, out);
        assert!(matches!(r, Ok(true)), "{name}: {r:?}");
        assert!(files.iter().all(|(_, to)| to.exists()), "{name}");
        let mut results = lock(&t.results).clone();
        results.sort();
        let mut known = [given("neuf"), files[0].clone(), files[1].clone()];
        known.sort();
        assert_eq!(results, known, "{name}");
    }
}

/// The names the shell's engine gives back, written its own way, are those it was given; one that
/// could be two of them is left out.
#[test]
fn a_result_of_the_shell_is_spelled_as_given() {
    let p = |s: &str| PathBuf::from(s);
    let d = Path::new(r"C:\Users\runneradmin\cible");
    let at = |from: &str, to: &str| (p(&format!(r"C:\Users\runneradmin\{from}")), d.join(to));
    let fs = [
        at("a.txt", "a.txt"),
        at("b.txt", "c.txt"),
        at(r"x\deux.txt", "deux.txt"),
        at(r"y\deux.txt", "deux (2).txt"),
        at("Casse.txt", "Casse.txt"),
        at("casse.txt", "casse.txt"),
    ];
    let told = |from: &str, to: &str| {
        let to = p(&format!(r"C:\USERS\RUNNER~1\cible\{to}"));
        as_given(&[(p(from), to)], &fs, d)
    };
    let one = |i: usize, name: &str| vec![(fs[i].0.clone(), d.join(name))];
    // another spelling, or another case
    assert_eq!(told(r"C:\USERS\RUNNER~1\a.txt", "a.txt"), one(0, "a.txt"));
    assert_eq!(
        told(r"C:\USERS\runneradmin\a.txt", "a.txt"),
        one(0, "a.txt")
    );
    // kept beside another file, after a question of Windows
    let short = r"C:\USERS\RUNNER~1\b.txt";
    assert_eq!(told(short, "c (2).txt"), one(1, "c (2).txt"));
    // two of that name: by the whole path alone
    assert_eq!(told(r"C:\USERS\RUNNER~1\x\deux.txt", "deux (2).txt"), []);
    let y = r"C:\USERS\runneradmin\y\deux.txt";
    assert_eq!(told(y, "deux (3).txt"), one(3, "deux (3).txt"));
    // where case counts
    let small = r"C:\Users\runneradmin\casse.txt";
    assert_eq!(told(small, "casse.txt"), one(5, "casse.txt"));
    assert_eq!(told(r"C:\USERS\runneradmin\casse.txt", "casse.txt"), []);
    // in a folder that was given; and unknown
    assert_eq!(told(r"C:\x\a.txt\y.txt", r"a.txt\y.txt"), []);
    assert_eq!(told(r"C:\x\y.txt", "y.txt"), []);
}

/// The old file the bin may take, but only by the shell, is not lost to a "Replace".
#[test]
fn an_old_file_the_shell_cannot_bin_is_not_replaced() {
    use crate::wide::verbatim;
    let b = Scratch::new("dots-replace");
    let (new, old) = (b.0.join("neuf"), b.0.join("a.txt."));
    std::fs::write(&new, "neuf").unwrap();
    std::fs::write(verbatim(&old), "ancien").unwrap();
    let mut t = tracker();
    t.on_replaced = Some(Box::new(|_| fileops::Kept::Refused));
    let r = replace_into(&new, &old, None, &t);
    assert!(
        matches!(r, Err(NotReplaced::Refused(e)) if e.code() == ERROR_INVALID_NAME.to_hresult())
    );
    assert_eq!(std::fs::read_to_string(verbatim(&old)).unwrap(), "ancien");
    assert!(new.exists());
    // (nothing opens a window: such a name stops before the shell's engine)
    let refused = super::super::fastrecycle::bin_refuses_any(std::slice::from_ref(&old));
    let t = tracker().keeping_replaced_in_bin();
    super::super::fastrecycle::GIVES_BACK.set(true);
    let kept = t.replaced(&old);
    super::super::fastrecycle::GIVES_BACK.set(false);
    let want = if refused {
        fileops::Kept::No
    } else {
        fileops::Kept::Refused
    };
    assert_eq!(kept, want);
    assert_eq!(std::fs::read_to_string(verbatim(&old)).unwrap(), "ancien");
    assert!(!fileops::bin_out_of_reach(&b.0.join("a.txt")));
}
