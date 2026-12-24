//! An agent's operations ([`Tracker::quiet`]), on files whose access list refuses them: Windows'
//! refusal is told, and no window opens. But for the two tests that say so, nothing here may reach
//! the shell's engine: a call is an error ([`NO_ENGINE`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND};
use windows_core::HRESULT;

use super::engine_guard as guard;
use super::fastcopy;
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
    let known = |_: &[PathBuf]| vec![all[2].clone()];
    let done = without_engine(|| fileops::recycle_left_quietly(&all, &t, &known, &engine));
    assert!(done.unwrap());
    assert!(!all[0].exists() && all[1].exists() && all[2].exists());
    let mut spared = left(&t);
    spared.sort_by(|a, b| a.0.cmp(&b.0));
    let want = [&all[2], &all[1]].map(|p| (p.clone(), Left::BinRefuses));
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

/// A name taken after it was looked at: the engine is ended before it replaces what is there. In
/// its own folder, the copy has a free name.
#[test]
fn the_shell_never_goes_over_what_came_since() {
    if guard::not_run_without_shell("quiet_tests::the_shell_never_goes_over_what_came_since") {
        return;
    }
    let s = Scratch::new("quiet-since");
    let at = |n: &str| s.0.join(n);
    for d in [r"un\d", "cible", "loin"] {
        std::fs::create_dir_all(at(d)).unwrap();
    }
    std::fs::write(at(r"un\d\f.txt"), "neuf").unwrap();
    junction(&at(r"un\d\lien"), &at("loin"));
    for kind in [Transfer::Copy, Transfer::Move] {
        let mut t = quiet();
        // (told before the folder is made, once its name was looked at)
        let theirs = at(r"cible\d");
        t.on_progress = Box::new(move |_, _, _| {
            if std::fs::create_dir(&theirs).is_ok() {
                std::fs::write(theirs.join("f.txt"), "à eux").unwrap();
            }
        });
        let t = Arc::new(t);
        let (from, to, mine) = (at(r"un\d"), at("cible"), t.clone());
        let done = in_time(move || fastcopy::across(kind, &[from], &to, &mine));
        assert!(done.unwrap());
        let text = |n: &str| std::fs::read_to_string(at(n)).unwrap();
        assert_eq!(text(r"cible\d\f.txt"), "à eux", "{kind:?}");
        assert_eq!(text(r"un\d\f.txt"), "neuf", "{kind:?}");
        assert!(!left(&t).is_empty() || !refused(&t).is_empty(), "{kind:?}");
        std::fs::remove_dir_all(at(r"cible\d")).unwrap();
    }
    let t = Arc::new(quiet());
    let (from, to, mine) = (at(r"un\d"), at("un"), t.clone());
    let done = in_time(move || fastcopy::transfer(Transfer::Copy, &[from], &to, mine));
    assert!(done.unwrap());
    assert!(left(&t).is_empty() && refused(&t).is_empty());
    assert_eq!(
        std::fs::read_to_string(at(r"un\d (2)\f.txt")).unwrap(),
        "neuf"
    );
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
