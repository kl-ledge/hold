//! An agent's operations ([`Tracker::quiet`]), on files whose access list refuses them: Windows'
//! refusal is told, and no window opens. But for the two tests that say so, nothing here may reach
//! the shell's engine: a call is an error ([`NO_ENGINE`]).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND};
use windows_core::HRESULT;

use super::engine_guard as guard;
use super::fastcopy;
use super::fastrecycle::NotForBin;
use super::fastrecycle::testing::{Scratch, hold_bin, not_run_without_fast_bin, take_out_of_bin};
use super::fileops::{self, Left, NO_ENGINE, Tracker, Transfer, lock};

fn quiet() -> Tracker {
    let mut t = Tracker::new(Box::new(|_, _, _| {}), Arc::default());
    t.quiet = true;
    t
}

/// Runs `f` while the shell's engine may not be called from this thread.
fn without_engine<R>(f: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            NO_ENGINE.set(false);
        }
    }
    NO_ENGINE.set(true);
    let _reset = Reset;
    f()
}

/// Runs `f`, which goes through the shell's engine: should a window open all the same, the test
/// fails after 30 s, and the window goes with the program.
fn in_time<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    let (send, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || send.send(f()));
    let done = done.recv_timeout(Duration::from_secs(30));
    done.expect("the shell's engine waits: a window is open")
}

fn icacls(at: &Path, args: &[&str]) -> bool {
    let ran = std::process::Command::new("icacls")
        .arg(at)
        .args(args)
        .output();
    ran.is_ok_and(|o| o.status.success())
}

/// Items refused some rights for everyone, until it goes.
struct Shut(Vec<PathBuf>);

impl Shut {
    /// `rights` refused on `at`: `None`, said, when icacls does not run here.
    fn new(all: &[(&Path, &str)]) -> Option<Self> {
        let mut shut = Shut(Vec::new());
        for (at, rights) in all {
            shut.0.push(at.to_path_buf());
            if !icacls(at, &["/deny", &format!("*S-1-1-0:({rights})")]) {
                eprintln!("NOT RUN: icacls did not run here");
                return None;
            }
        }
        Some(shut)
    }
}

impl Drop for Shut {
    fn drop(&mut self) {
        for at in &self.0 {
            icacls(at, &["/remove:d", "*S-1-1-0"]);
        }
    }
}

fn junction(at: &Path, to: &Path) {
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(at)
        .arg(to)
        .output();
    assert!(made.is_ok_and(|o| o.status.success()));
}

/// The items refused, and Windows' codes.
fn refused(t: &Tracker) -> Vec<(PathBuf, HRESULT)> {
    let mut all: Vec<_> = (lock(&t.failures).iter())
        .map(|(hr, p)| (p.clone().unwrap_or_default(), *hr))
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

fn left(t: &Tracker) -> Vec<(PathBuf, Left)> {
    lock(&t.left).clone()
}

const DENIED: HRESULT = ERROR_ACCESS_DENIED.to_hresult();

#[test]
fn a_quiet_rename_or_new_item_refused_is_the_error() {
    let s = Scratch::new("quiet-rename");
    let file = s.0.join("a.txt");
    std::fs::write(&file, b"a").unwrap();
    let Some(_shut) = Shut::new(&[(&file, "DE"), (&s.0, "DC,WD,AD")]) else {
        return;
    };
    let denied = std::io::ErrorKind::PermissionDenied;
    without_engine(|| {
        let e = fileops::rename_quietly(&file, "b.txt").unwrap_err();
        assert_eq!(e.kind(), denied);
        let e = fileops::new_folder_quietly(&s.0, r"x\y").unwrap_err();
        let e = e.downcast::<std::io::Error>().unwrap();
        assert_eq!(e.kind(), denied);
        let e = fileops::new_text_file_quietly(&s.0, "x.txt").unwrap_err();
        assert_eq!(e.kind(), denied);
    });
    assert_eq!(std::fs::read(&file).unwrap(), b"a");
}

/// Each item that stays is named, once, with the reason inside it.
#[test]
fn a_quiet_delete_never_calls_the_shell() {
    let s = Scratch::new("quiet-delete");
    let at = |n: &str| s.0.join(n);
    std::fs::create_dir_all(at(r"dossier\sous")).unwrap();
    for f in ["libre.txt", "ferme.txt", r"dossier\libre.txt"] {
        std::fs::write(at(f), b"x").unwrap();
    }
    for f in [r"dossier\sous\un.txt", r"dossier\sous\deux.txt"] {
        std::fs::write(at(f), b"x").unwrap();
    }
    let (un, sous) = (at(r"dossier\sous\un.txt"), at(r"dossier\sous"));
    let shut = [
        (&*at("ferme.txt"), "DE"),
        (&*s.0, "DC"),
        (&*un, "DE"),
        (&*sous, "DC"),
    ];
    let Some(_shut) = Shut::new(&shut) else {
        return;
    };
    let t = Arc::new(quiet());
    let all = ["libre.txt", "ferme.txt", "dossier"].map(at);
    let done = without_engine(|| fileops::delete_tracked(&all, true, t.clone()));
    assert!(done.unwrap());
    assert!(!at("libre.txt").exists() && !at(r"dossier\libre.txt").exists());
    assert!(at("ferme.txt").exists() && un.exists());
    let want = [(at("dossier"), DENIED), (at("ferme.txt"), DENIED)];
    assert_eq!(refused(&t), want);
}

/// What the bin does not take stays, named, and is never deleted instead: nobody is asked.
#[test]
fn what_the_bin_spares_stays() {
    let s = Scratch::new("quiet-spared");
    let at = |n: &str| s.0.join(n);
    let all = ["petit.txt", "gros.img", "ailleurs.txt"].map(at);
    for p in &all {
        std::fs::write(p, b"x").unwrap();
    }
    // (the engine as it was measured: a pass that holds an item the bin does not take is ended)
    let t = Arc::new(quiet());
    let engine = |items: &[PathBuf]| {
        assert!(!items.contains(&all[2]), "known before, never given to it");
        if items.contains(&all[1]) {
            t.spares(&all[1]);
            return Ok(false);
        }
        for p in items {
            std::fs::remove_file(p).unwrap();
            lock(&t.results).push((p.clone(), p.with_extension("bin")));
        }
        Ok(true)
    };
    let known = |_: &[PathBuf]| vec![(all[2].clone(), NotForBin::NoRoom)];
    let done = without_engine(|| fileops::recycle_left_quietly(&all, &t, &known, &engine));
    assert!(done.unwrap());
    assert!(!all[0].exists() && all[1].exists() && all[2].exists());
    let mut spared = left(&t);
    spared.sort_by(|a, b| a.0.cmp(&b.0));
    let want = [
        (all[2].clone(), Left::Bin(NotForBin::NoRoom)),
        (all[1].clone(), Left::Bin(NotForBin::Never)),
    ];
    assert_eq!(spared, want);
    assert!(refused(&t).is_empty());
}

/// An item that Windows does not let go stays too, and so does one that is gone; the others are in
/// the bin. The same without Explorer.
#[test]
fn a_quiet_recycle_refused_is_told() {
    let _bin = hold_bin();
    for shell in [true, false] {
        let s = Scratch::new("quiet-recycle");
        let at = |n: &str| s.0.join(n);
        if not_run_without_fast_bin("quiet_tests::a_quiet_recycle_refused_is_told", &s.0) {
            return;
        }
        let all = ["libre.txt", "ferme.txt", "absent.txt"].map(at);
        for p in &all[..2] {
            std::fs::write(p, b"x").unwrap();
        }
        let Some(_shut) = Shut::new(&[(&all[1], "DE"), (&s.0, "DC")]) else {
            return;
        };
        let t = Arc::new(quiet());
        let done = guard::with_forced_shell(shell, || {
            without_engine(|| fileops::delete_tracked(&all, false, t.clone()))
        });
        let binned = lock(&t.results).clone();
        take_out_of_bin(&binned);
        assert!(done.unwrap());
        assert_eq!(binned.len(), 1);
        assert!(!all[0].exists() && all[1].exists());
        let gone = ERROR_FILE_NOT_FOUND.to_hresult();
        assert_eq!(
            refused(&t),
            [(all[2].clone(), gone), (all[1].clone(), DENIED)]
        );
    }
}

/// Files and folders a refused folder does not take: each is named, none is told as made, and an
/// empty folder that has no copy is not removed by its move.
#[test]
fn a_quiet_copy_refused_is_told() {
    let s = Scratch::new("quiet-copy");
    let at = |n: &str| s.0.join(n);
    std::fs::create_dir_all(at(r"plein\vide")).unwrap();
    std::fs::create_dir_all(at("cible")).unwrap();
    std::fs::write(at(r"plein\a.txt"), b"a").unwrap();
    std::fs::write(at("seul.txt"), b"s").unwrap();
    let Some(_shut) = Shut::new(&[(&at("cible"), "WD,AD")]) else {
        return;
    };
    for kind in [Transfer::Copy, Transfer::Move] {
        let t = Arc::new(quiet());
        let all = [at("plein"), at("seul.txt")];
        let done = without_engine(|| fastcopy::across(kind, &all, &at("cible"), &t));
        assert!(done.unwrap());
        let want = [(at("plein"), DENIED), (at("seul.txt"), DENIED)];
        assert_eq!(refused(&t), want, "{kind:?}");
        assert!(lock(&t.results).is_empty());
        assert!(at(r"plein\vide").is_dir() && at(r"plein\a.txt").is_file());
    }
}

/// A folder with a link in it is the shell's to copy: where something has its name, it stays and is
/// told, as does the second of two that have one name, and nothing is replaced.
#[test]
fn a_name_the_shell_would_ask_about_is_left() {
    let s = Scratch::new("quiet-taken");
    let at = |n: &str| s.0.join(n);
    for d in ["loin", r"un\d", r"cible\d"] {
        std::fs::create_dir_all(at(d)).unwrap();
        std::fs::write(at(d).join("f.txt"), d).unwrap();
    }
    junction(&at(r"un\d\lien"), &at("loin"));
    for kind in [Transfer::Copy, Transfer::Move] {
        let t = Arc::new(quiet());
        let from = at(r"un\d");
        let one = std::slice::from_ref(&from);
        let done = without_engine(|| fastcopy::across(kind, one, &at("cible"), &t));
        assert!(done.unwrap());
        assert_eq!(left(&t), [(from.clone(), Left::Taken)]);
        assert!(from.join("f.txt").exists());
    }
    let there = std::fs::read_to_string(at(r"cible\d\f.txt")).unwrap();
    assert_eq!(there, r"cible\d");
    // (no shell at all: it is told as such)
    let t = Arc::new(quiet());
    let (from, other) = (at(r"un\d"), at("vide"));
    std::fs::create_dir(&other).unwrap();
    let one = std::slice::from_ref(&from);
    let done = guard::with_no_shell(|| fastcopy::transfer(Transfer::Copy, one, &other, t.clone()));
    assert!(done.unwrap());
    assert_eq!(left(&t), [(from, Left::NoShell)]);
}

/// The shell's engine does run for a folder with a link in it: what it cannot read is told, and it
/// opens nothing. The second of two sources of one name is left.
#[test]
fn a_quiet_job_of_the_shell_tells_what_it_leaves() {
    if guard::not_run_without_shell("quiet_tests::a_quiet_job_of_the_shell_tells_what_it_leaves") {
        return;
    }
    let s = Scratch::new("quiet-shell");
    let at = |n: &str| s.0.join(n);
    std::fs::create_dir_all(at("cible")).unwrap();
    std::fs::create_dir_all(at("loin")).unwrap();
    for d in [r"un\d", r"deux\d"] {
        std::fs::create_dir_all(at(d).join("sous")).unwrap();
        for f in ["f.txt", "ferme.txt", r"sous\g.txt"] {
            std::fs::write(at(d).join(f), d).unwrap();
        }
        junction(&at(d).join("lien"), &at("loin"));
    }
    std::fs::create_dir_all(at(r"un\d\illisible")).unwrap();
    std::fs::create_dir_all(at("refus")).unwrap();
    let shut = [at(r"un\d\ferme.txt"), at(r"un\d\illisible")];
    let rights = [
        (&*shut[0], "RD"),
        (&*shut[1], "RD"),
        (&*at("refus"), "WD,AD"),
    ];
    let Some(_shut) = Shut::new(&rights) else {
        return;
    };
    let t = Arc::new(quiet());
    let (all, to, mine) = ([at(r"un\d"), at(r"deux\d")], at("cible"), t.clone());
    let done = in_time(move || fastcopy::transfer(Transfer::Copy, &all, &to, mine));
    assert!(done.unwrap());
    assert_eq!(
        refused(&t).iter().map(|r| r.0.clone()).collect::<Vec<_>>(),
        shut
    );
    assert_eq!(left(&t), [(at(r"deux\d"), Left::Taken)]);
    let text = |n: &str| std::fs::read_to_string(at(n)).ok();
    assert_eq!(text(r"cible\d\f.txt").as_deref(), Some(r"un\d"));
    assert_eq!(text(r"cible\d\sous\g.txt").as_deref(), Some(r"un\d"));
    assert_eq!(text(r"cible\d\ferme.txt"), None);

    // into a folder that takes nothing: the item is named, and stays
    for kind in [Transfer::Copy, Transfer::Move] {
        let t = Arc::new(quiet());
        let (from, to, mine) = (at(r"deux\d"), at("refus"), t.clone());
        let done = in_time(move || fastcopy::across(kind, &[from], &to, &mine));
        assert!(done.unwrap());
        let told = refused(&t);
        assert_eq!(told.len(), 1, "{kind:?}: {told:?}");
        assert_eq!(told[0].0, at(r"deux\d"), "{kind:?}: {told:?}");
        assert!(lock(&t.results).is_empty() && left(&t).is_empty());
        assert_eq!(text(r"deux\d\f.txt").as_deref(), Some(r"deux\d"));
        assert_eq!(std::fs::read_dir(at("refus")).unwrap().count(), 0);
    }
}

/// The staging folders left in `dir`.
fn stages(dir: &Path) -> usize {
    let names = std::fs::read_dir(dir).unwrap().flatten();
    names
        .filter(|e| e.file_name().to_string_lossy().ends_with(".holdstage"))
        .count()
}

/// A tracker that runs `f` as the shell's engine is about to take the file `f.txt`, once it looked
/// whether its name is free.
fn as_f_goes(f: impl Fn() + Send + Sync + 'static) -> Tracker {
    let mut t = quiet();
    t.on_progress = Box::new(move |_, _, name| {
        if name.is_some_and(|n| n.starts_with('f')) {
            f();
        }
    });
    t
}

/// A name taken after it was looked at, as the shell's engine is about to write: what is there
/// stays, the item is told, and it is still whole where it was. In its own folder, the copy has a
/// free name.
#[test]
fn the_shell_never_goes_over_what_came_since() {
    if guard::not_run_without_shell("quiet_tests::the_shell_never_goes_over_what_came_since") {
        return;
    }
    let s = Scratch::new("quiet-since");
    let at = |n: &str| s.0.join(n);
    for d in [r"un\d\sous", "cible"] {
        std::fs::create_dir_all(at(d)).unwrap();
    }
    std::fs::write(at(r"un\d\f.txt"), "neuf").unwrap();
    let text = |n: &str| std::fs::read_to_string(at(n)).unwrap();
    for kind in [Transfer::Copy, Transfer::Move] {
        let theirs = at(r"cible\d");
        let mut t = as_f_goes(move || {
            let _ = std::fs::create_dir(&theirs);
            let _ = std::fs::write(theirs.join("f.txt"), "à eux");
        });
        t.far = true;
        let t = Arc::new(t);
        let (from, to, mine) = (at(r"un\d"), at("cible"), t.clone());
        let done = in_time(move || fileops::transfer_tracked(kind, &[from], &to, mine));
        assert!(done.unwrap());
        assert_eq!(text(r"cible\d\f.txt"), "à eux", "{kind:?}");
        assert_eq!(text(r"un\d\f.txt"), "neuf", "{kind:?}");
        assert_eq!(left(&t), [(at(r"un\d"), Left::Taken)], "{kind:?}");
        assert!(lock(&t.results).is_empty() && refused(&t).is_empty());
        assert_eq!(stages(&at("cible")), 0);
        std::fs::remove_dir_all(at(r"cible\d")).unwrap();
    }
    let t = Arc::new(quiet());
    let (from, to, mine) = (at(r"un\d"), at("un"), t.clone());
    let done = in_time(move || fileops::transfer_tracked(Transfer::Copy, &[from], &to, mine));
    assert!(done.unwrap());
    assert!(left(&t).is_empty() && refused(&t).is_empty());
    assert_eq!(text(r"un\d (2)\f.txt"), "neuf");
    assert_eq!(stages(&at("un")), 0);
}

/// Stopped while the shell's engine copies: nothing is at the destination, not even hidden, and
/// what was to be moved is whole where it was.
#[test]
fn a_transfer_of_the_shell_stopped_leaves_nothing() {
    if guard::not_run_without_shell("quiet_tests::a_transfer_of_the_shell_stopped_leaves_nothing") {
        return;
    }
    let s = Scratch::new("quiet-stopped");
    let at = |n: &str| s.0.join(n);
    std::fs::create_dir_all(at("d")).unwrap();
    std::fs::create_dir_all(at("cible")).unwrap();
    for f in ["a.txt", "f.txt", "z.txt"] {
        std::fs::write(at("d").join(f), "x").unwrap();
    }
    for kind in [Transfer::Copy, Transfer::Move] {
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = cancel.clone();
        let mut t = as_f_goes(move || stop.store(true, std::sync::atomic::Ordering::SeqCst));
        (t.cancel, t.far) = (cancel, true);
        let t = Arc::new(t);
        let (from, to, mine) = (at("d"), at("cible"), t.clone());
        let done = in_time(move || fileops::transfer_tracked(kind, &[from], &to, mine));
        assert!(!done.unwrap());
        assert!(lock(&t.results).is_empty(), "{kind:?}");
        assert_eq!(std::fs::read_dir(at("cible")).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(at("d")).unwrap().count(), 3);
    }
}

/// Onto another volume: whole, then undone; or not at all, when a file of it does not read or it
/// holds a link, which the shell's engine would make an empty folder of. What cannot be taken away
/// from the old place is told, and the undo still puts back what was.
#[test]
fn a_move_by_the_shell_is_whole_or_not_at_all() {
    if guard::not_run_without_shell("quiet_tests::a_move_by_the_shell_is_whole_or_not_at_all") {
        return;
    }
    let s = Scratch::new("quiet-move");
    let at = |n: &str| s.0.join(n);
    for d in [r"d\sous\vide", "cible", "loin", "lie"] {
        std::fs::create_dir_all(at(d)).unwrap();
    }
    std::fs::write(at(r"d\a.txt"), "a").unwrap();
    std::fs::write(at(r"d\sous\b.txt"), "b").unwrap();
    std::fs::write(at(r"loin\c.txt"), "c").unwrap();
    junction(&at(r"lie\lien"), &at("loin"));
    let far = || {
        let mut t = quiet();
        t.far = true;
        Arc::new(t)
    };
    let go = |from: &str| {
        let t = far();
        let (from, to, mine) = (at(from), at("cible"), t.clone());
        let run = move || fileops::transfer_tracked(Transfer::Move, &[from], &to, mine);
        assert!(in_time(run).unwrap());
        assert_eq!(stages(&at("cible")), 0);
        t
    };
    let undo = |t: &Tracker| super::recycle::restore_moved(&lock(&t.results), &|| false).done;

    let t = go("d");
    assert!(refused(&t).is_empty() && left(&t).is_empty());
    assert_eq!(*lock(&t.results), [(at("d"), at(r"cible\d"))]);
    assert!(!at("d").exists() && at(r"cible\d\sous\vide").is_dir());
    assert_eq!(undo(&t), 1);
    assert_eq!(std::fs::read(at(r"d\sous\b.txt")).unwrap(), b"b");

    let (t, from) = (far(), [at("lie")]);
    let done = without_engine(|| {
        fileops::transfer_tracked(Transfer::Move, &from, &at("cible"), t.clone())
    });
    assert!(done.unwrap());
    assert_eq!(left(&t), [(at("lie"), Left::HasLink)]);
    assert!(at(r"lie\lien\c.txt").exists());

    if let Some(_shut) = Shut::new(&[(&at(r"d\a.txt"), "RD")]) {
        let t = go("d");
        assert_eq!(left(&t), [(at("d"), Left::NotWhole)]);
        assert_eq!(refused(&t)[0].0, at(r"d\a.txt"));
        assert!(lock(&t.results).is_empty() && !at(r"cible\d").exists());
        assert!(at(r"d\sous\b.txt").exists());
    }
    if let Some(_shut) = Shut::new(&[(&at(r"d\a.txt"), "DE"), (&at("d"), "DC")]) {
        let t = go("d");
        assert_eq!(left(&t), [(at(r"d\a.txt"), Left::SourceStays(DENIED))]);
        let stays = (at(r"d\a.txt"), at(r"cible\d\a.txt"));
        assert_eq!(*lock(&t.copies), [stays]);
        assert_eq!(std::fs::read(at(r"cible\d\a.txt")).unwrap(), b"a");
        assert!(at(r"d\a.txt").exists() && !at(r"d\sous\b.txt").exists());
        assert_eq!(undo(&t), 1);
        assert_eq!(std::fs::read(at(r"d\sous\b.txt")).unwrap(), b"b");
    }
}

/// The copies whose source all stays are one: the undo takes it whole.
#[test]
fn a_source_that_does_not_go_at_all_leaves_one_copy() {
    if guard::not_run_without_shell("quiet_tests::a_source_that_does_not_go_at_all_leaves_one_copy")
    {
        return;
    }
    let s = Scratch::new("quiet-stays");
    let at = |n: &str| s.0.join(n);
    std::fs::create_dir_all(at("d")).unwrap();
    std::fs::create_dir(at("cible")).unwrap();
    std::fs::write(at(r"d\a.txt"), "a").unwrap();
    let shut = Shut::new(&[(&at(r"d\a.txt"), "DE"), (&at("d"), "DC,DE"), (&s.0, "DC")]);
    let Some(_shut) = shut else { return };
    let mut t = quiet();
    t.far = true;
    let t = Arc::new(t);
    let (from, to, mine) = (at("d"), at("cible"), t.clone());
    let done = in_time(move || fileops::transfer_tracked(Transfer::Move, &[from], &to, mine));
    assert!(done.unwrap());
    assert_eq!(left(&t), [(at(r"d\a.txt"), Left::SourceStays(DENIED))]);
    assert!(lock(&t.results).is_empty());
    assert_eq!(*lock(&t.copies), [(at("d"), at(r"cible\d"))]);
}

/// An edit saved between the check of a move's copies and the removal of its sources, even of the
/// same size: that source stays, with it, and is named; the others go. In each engine, for the
/// person and for an agent, and for a file a program has open to write.
fn edited_during_a_move(engine: &'static str, cases: &[(bool, bool)]) {
    use std::os::windows::fs::OpenOptionsExt;
    let s = Scratch::new(&format!("quiet-edit-{engine}"));
    for &(asks, open) in cases {
        let case = format!("{engine}-{asks}-{open}");
        let at = |n: &str| s.0.join(&case).join(n);
        std::fs::create_dir_all(at(r"d\sous")).unwrap();
        std::fs::create_dir(at("cible")).unwrap();
        for f in [r"d\a.txt", r"d\sous\b.txt", "seul.txt"] {
            std::fs::write(at(f), "ancien").unwrap();
        }
        let edited = [at(r"d\a.txt"), at("seul.txt")];
        let files = edited.clone();
        let held = Mutex::new(Vec::new());
        let mut t = quiet();
        (t.quiet, t.far) = (asks, true);
        t.before_removal = Some(Box::new(move || {
            for f in &files {
                if open {
                    let mut all = std::fs::OpenOptions::new();
                    let all = all.write(true).share_mode(7).open(f);
                    lock(&held).extend(all);
                } else if f.exists() {
                    // (called for each item by the shell's way)
                    std::fs::write(f, "nouvea").unwrap();
                }
            }
        }));
        let t = Arc::new(t);
        let (from, to, mine) = ([at("d"), at("seul.txt")], at("cible"), t.clone());
        let done = in_time(move || match engine {
            "hold" => fastcopy::across(Transfer::Move, &from, &to, &mine),
            _ => fileops::transfer_tracked(Transfer::Move, &from, &to, mine),
        });
        assert!(done.unwrap(), "{case}");
        let text = |n: &str| std::fs::read_to_string(at(n)).unwrap_or_default();
        let now = if open { "ancien" } else { "nouvea" };
        for (f, copy) in [
            (r"d\a.txt", r"cible\d\a.txt"),
            ("seul.txt", r"cible\seul.txt"),
        ] {
            assert_eq!(
                (text(f).as_str(), text(copy).as_str()),
                (now, "ancien"),
                "{case} {f}"
            );
        }
        assert!(!at(r"d\sous\b.txt").exists(), "{case}");
        let want = edited.clone().map(|p| (p, Left::Changed));
        assert_eq!(left(&t), want, "{case}");
        let copies = [at(r"cible\d\a.txt"), at(r"cible\seul.txt")];
        let copies: Vec<_> = edited.into_iter().zip(copies).collect();
        assert_eq!(*lock(&t.copies), copies, "{case}");
        // (undone one by one: each is known as it came)
        let landed: HashSet<_> = lock(&t.landed).iter().map(|(p, ..)| p.clone()).collect();
        assert!(copies.iter().all(|(_, to)| landed.contains(to)), "{case}");
        let moved = (at(r"d\sous\b.txt"), at(r"cible\d\sous\b.txt"));
        assert_eq!(*lock(&t.results), [moved], "{case}");
    }
}

#[test]
fn an_edit_during_a_move_of_hold_s_is_not_lost() {
    edited_during_a_move("hold", &[(false, false), (true, false), (false, true)]);
}

#[test]
fn an_edit_during_a_move_by_the_shell_is_not_lost() {
    let name = "quiet_tests::an_edit_during_a_move_by_the_shell_is_not_lost";
    if !guard::not_run_without_shell(name) {
        edited_during_a_move("shell", &[(true, false), (true, true)]);
    }
}

/// A move whose sources Windows does not let go: each is named with the reason, an empty folder too,
/// and not the folder that stays for what it holds. What went is told moved, the rest copied.
fn refused_sources(engine: &'static str, asks: bool) {
    let s = Scratch::new(&format!("quiet-refused-{engine}-{asks}"));
    let at = |n: &str| s.0.join(n);
    for d in [r"d\sous", r"vide\fond", "cible"] {
        std::fs::create_dir_all(at(d)).unwrap();
    }
    for f in [r"d\a.txt", r"d\sous\b.txt", "seul.txt"] {
        std::fs::write(at(f), "x").unwrap();
    }
    let shut = Shut::new(&[
        (&at(r"d\a.txt"), "DE"),
        (&at("d"), "DC"),
        (&at(r"vide\fond"), "DE"),
        (&at("vide"), "DC"),
        (&at("seul.txt"), "DE"),
        (&s.0, "DC"),
    ]);
    let Some(_shut) = shut else { return };
    let mut t = quiet();
    (t.quiet, t.far) = (asks, true);
    let t = Arc::new(t);
    let from = ["d", "vide", "seul.txt"].map(at);
    let (to, mine) = (at("cible"), t.clone());
    let done = in_time(move || match engine {
        "hold" => fastcopy::across(Transfer::Move, &from, &to, &mine),
        _ => fileops::transfer_tracked(Transfer::Move, &from, &to, mine),
    });
    assert!(done.unwrap());
    let sorted = |mut all: Vec<(PathBuf, PathBuf)>| {
        all.sort();
        all
    };
    let mut told = left(&t);
    told.sort_by(|a, b| a.0.cmp(&b.0));
    let want = [r"d\a.txt", "seul.txt", r"vide\fond"].map(|n| (at(n), Left::SourceStays(DENIED)));
    assert_eq!(told, want);
    assert!(refused(&t).is_empty());
    let pair = |n: &str| (at(n), at("cible").join(n));
    let copies = [r"d\a.txt", "seul.txt", "vide"].map(pair);
    assert_eq!(sorted(lock(&t.copies).clone()), copies);
    assert_eq!(*lock(&t.results), [pair(r"d\sous\b.txt")]);
    assert!(at(r"d\a.txt").exists() && !at(r"d\sous\b.txt").exists());
    let undone = super::recycle::restore_moved(&lock(&t.results), &|| false);
    assert_eq!(undone.done, 1);
    assert!(at(r"d\sous\b.txt").exists());
}

#[test]
fn a_source_refused_to_a_move_of_hold_s_is_named() {
    refused_sources("hold", true);
    refused_sources("hold", false);
}

#[test]
fn a_source_refused_to_a_move_by_the_shell_is_named() {
    let name = "quiet_tests::a_source_refused_to_a_move_by_the_shell_is_named";
    if !guard::not_run_without_shell(name) {
        refused_sources("shell", true);
    }
}

/// A pass of the shell's engine that ends inside a folder: the copy is there with what it has, and
/// all it has not is named.
#[test]
fn a_copy_cut_short_names_what_it_has_not() {
    if guard::not_run_without_shell("quiet_tests::a_copy_cut_short_names_what_it_has_not") {
        return;
    }
    let s = Scratch::new("quiet-short-copy");
    let at = |n: &str| s.0.join(n);
    std::fs::create_dir_all(at(r"d\zz\fond")).unwrap();
    std::fs::create_dir(at("cible")).unwrap();
    std::fs::write(at("dernier.txt"), "x").unwrap();
    for f in ["a.txt", "f.txt", "z.txt", r"zz\b.txt"] {
        std::fs::write(at("d").join(f), "x").unwrap();
    }
    // (a name of the staging folder is taken as the engine comes to it, which ends the pass)
    let cible = at("cible");
    let t = Arc::new(as_f_goes(move || {
        for e in std::fs::read_dir(&cible).unwrap().flatten() {
            let _ = std::fs::create_dir(e.path().join(r"d\z.txt"));
        }
    }));
    let (from, to, mine) = ([at("d"), at("dernier.txt")], at("cible"), t.clone());
    let done = in_time(move || fileops::transfer_tracked(Transfer::Copy, &from, &to, mine));
    assert!(done.unwrap());
    assert_eq!(*lock(&t.results), [(at("d"), at(r"cible\d"))]);
    assert!(at(r"cible\d\f.txt").is_file());
    let mut told = left(&t);
    told.sort_by(|a, b| a.0.cmp(&b.0));
    let mut want = vec![
        (at(r"d\z.txt"), Left::NotCopied),
        (at("dernier.txt"), Left::NotDone),
    ];
    // (the shell goes through folders first or last)
    if !at(r"cible\d\zz").exists() {
        want.insert(1, (at(r"d\zz"), Left::NotCopied));
    }
    assert_eq!(told, want);
    assert!(refused(&t).is_empty());
}

/// Two names that differ by their case only, in a folder of WSL or one set so: the place has one,
/// and the other is named; a move takes nothing away.
#[test]
fn names_that_differ_by_case_are_not_one() {
    if guard::not_run_without_shell("quiet_tests::names_that_differ_by_case_are_not_one") {
        return;
    }
    let s = Scratch::new("quiet-case");
    let at = |n: &str| s.0.join(n);
    std::fs::create_dir(at("d")).unwrap();
    std::fs::create_dir(at("cible")).unwrap();
    let mut fsutil = std::process::Command::new("fsutil");
    let fsutil = fsutil.args(["file", "setCaseSensitiveInfo"]).arg(at("d"));
    let _ = fsutil.arg("enable").output();
    for f in ["Makefile", "makefile"] {
        std::fs::write(at("d").join(f), "x").unwrap();
    }
    if std::fs::read_dir(at("d")).unwrap().count() < 2 {
        eprintln!("NOT RUN: no folder with names that differ by case here");
        return;
    }
    let go = |kind| {
        let mut t = quiet();
        t.far = true;
        let t = Arc::new(t);
        let (from, to, mine) = (at("d"), at("cible"), t.clone());
        let done = in_time(move || fileops::transfer_tracked(kind, &[from], &to, mine));
        assert!(done.unwrap());
        t
    };
    let t = go(Transfer::Copy);
    let told = left(&t);
    assert_eq!(told.len(), 1, "{told:?} {:?}", refused(&t));
    assert!(told[0].0.starts_with(at("d")) && told[0].1 == Left::NotCopied);
    std::fs::remove_dir_all(at(r"cible\d")).unwrap();
    let t = go(Transfer::Move);
    assert!(
        left(&t).contains(&(at("d"), Left::NotWhole)),
        "{:?}",
        left(&t)
    );
    assert_eq!(std::fs::read_dir(at("d")).unwrap().count(), 2);
    assert!(!at(r"cible\d").exists());
}

/// The staging folder a killed Hold left, with the same number of process: another is taken, and
/// that one stays with what is in it.
#[test]
fn a_staging_folder_left_there_is_not_ours() {
    if guard::not_run_without_shell("quiet_tests::a_staging_folder_left_there_is_not_ours") {
        return;
    }
    let s = Scratch::new("quiet-left-there");
    let at = |n: &str| s.0.join(n);
    std::fs::create_dir_all(at("cible")).unwrap();
    std::fs::write(at("a.txt"), "x").unwrap();
    for n in 0..200 {
        let old = at("cible").join(format!(".{:x}-{n:x}.holdstage", std::process::id()));
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("a.txt"), "avant").unwrap();
    }
    let t = Arc::new(quiet());
    let (from, to, mine) = (at("a.txt"), at("cible"), t.clone());
    let done = in_time(move || fileops::transfer_tracked(Transfer::Copy, &[from], &to, mine));
    assert!(done.unwrap());
    assert!(refused(&t).is_empty(), "{:?}", refused(&t));
    assert_eq!(std::fs::read(at(r"cible\a.txt")).unwrap(), b"x");
    assert_eq!(stages(&at("cible")), 200);
}

/// The shell's engine makes an empty folder of a junction it copies: the link is told as left out,
/// and nothing stands for it.
#[test]
fn a_link_the_shell_does_not_copy_is_told() {
    if guard::not_run_without_shell("quiet_tests::a_link_the_shell_does_not_copy_is_told") {
        return;
    }
    let s = Scratch::new("quiet-link");
    let at = |n: &str| s.0.join(n);
    for d in ["d", "cible", "loin"] {
        std::fs::create_dir_all(at(d)).unwrap();
    }
    std::fs::write(at(r"loin\c.txt"), "c").unwrap();
    std::fs::write(at(r"d\a.txt"), "a").unwrap();
    junction(&at(r"d\lien"), &at("loin"));
    let t = Arc::new(quiet());
    let (from, to, mine) = (at("d"), at("cible"), t.clone());
    let done = in_time(move || fastcopy::transfer(Transfer::Copy, &[from], &to, mine));
    assert!(done.unwrap());
    assert_eq!(*lock(&t.links), [PathBuf::from(r"d\lien")]);
    assert_eq!(*lock(&t.results), [(at("d"), at(r"cible\d"))]);
    assert!(at(r"cible\d\a.txt").exists() && !at(r"cible\d\lien").exists());
    assert!(at(r"loin\c.txt").exists());
}

/// `p` by its short names (`RUNNER~1`), where the volume has them.
fn short(p: &Path) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt as _;
    let ask = format!(r#"/d /c for %I in ("{}") do @echo %~sI"#, p.display());
    let said = std::process::Command::new("cmd").raw_arg(ask).output();
    let short = PathBuf::from(String::from_utf8(said.ok()?.stdout).ok()?.trim());
    (short != p && short.is_dir()).then_some(short)
}

/// An item asked for by a short name, or in another case, is told once, by the name asked for: the
/// shell's engine gives its long one.
#[test]
fn an_item_is_told_by_the_name_it_was_asked_for() {
    if guard::not_run_without_shell("quiet_tests::an_item_is_told_by_the_name_it_was_asked_for") {
        return;
    }
    let s = Scratch::new("quiet-short");
    let at = |n: &str| s.0.join(n);
    std::fs::create_dir_all(at("un dossier au nom long")).unwrap();
    std::fs::create_dir(at("cible")).unwrap();
    for f in ["a.txt", "b.txt"] {
        std::fs::write(at("un dossier au nom long").join(f), "x").unwrap();
    }
    let other_case = at("UN DOSSIER AU NOM LONG");
    let asked = [Some(other_case), short(&at("un dossier au nom long"))];
    for from in asked.into_iter().flatten() {
        let Some(_shut) = Shut::new(&[(&from.join("a.txt"), "RD")]) else {
            return;
        };
        let to = at("cible");
        let t = Arc::new(quiet());
        let (one, mine) = (from.clone(), t.clone());
        let done = in_time(move || fileops::transfer_tracked(Transfer::Copy, &[one], &to, mine));
        assert!(done.unwrap());
        let told: Vec<_> = refused(&t).into_iter().map(|(p, _)| p).collect();
        assert_eq!(told, [from.join("a.txt")]);
        assert_eq!(left(&t), []);
        let made = at("cible").join(from.file_name().unwrap());
        assert_eq!(*lock(&t.results), [(from, made.clone())]);
        std::fs::remove_dir_all(made).unwrap();
    }
}

/// A pass of the shell's engine that ends early did not refuse what it did not reach.
#[test]
fn what_a_stopped_pass_did_not_reach_is_not_refused() {
    let s = Scratch::new("quiet-unreached");
    let all = ["a.txt", "b.txt"].map(|n| s.0.join(n));
    for p in &all {
        std::fs::write(p, b"x").unwrap();
    }
    let t = Arc::new(quiet());
    let engine = |items: &[PathBuf]| {
        lock(&t.results).push((items[0].clone(), items[0].with_extension("bin")));
        let stopped = windows::Win32::Foundation::ERROR_CANCELLED.to_hresult();
        lock(&t.failures).push((stopped, Some(items[1].clone())));
        Ok(false)
    };
    let done = guard::with_forced_shell(true, || {
        without_engine(|| fileops::recycle_left_quietly(&all, &t, &|_| Vec::new(), &engine))
    });
    assert!(done.unwrap());
    assert!(refused(&t).is_empty(), "{:?}", refused(&t));
    assert_eq!(left(&t), [(all[1].clone(), Left::NotDone)]);
}

/// The shell's own recycle, for what Hold's way is not for: to the bin, or named, without a window.
#[test]
fn a_quiet_recycle_by_the_shell_opens_nothing() {
    let name = "quiet_tests::a_quiet_recycle_by_the_shell_opens_nothing";
    let _bin = hold_bin();
    let s = Scratch::new("quiet-shell-bin");
    if guard::not_run_without_shell(name) || not_run_without_fast_bin(name, &s.0) {
        return;
    }
    let all = ["libre.txt", "ferme.txt"].map(|n| s.0.join(n));
    for p in &all {
        std::fs::write(p, b"x").unwrap();
    }
    let Some(_shut) = Shut::new(&[(&all[1], "DE"), (&s.0, "DC")]) else {
        return;
    };
    let t = Arc::new(quiet());
    let (paths, mine) = (all.clone(), t.clone());
    let done = in_time(move || fileops::delete_through_engine(&paths, false, mine));
    let binned = lock(&t.results).clone();
    take_out_of_bin(&binned);
    assert!(done.unwrap());
    assert_eq!(binned.len(), 1);
    assert!(!all[0].exists() && all[1].exists());
    let told: Vec<_> = refused(&t).into_iter().map(|r| r.0).collect();
    assert_eq!(told, [all[1].clone()], "{:?}", refused(&t));
}
