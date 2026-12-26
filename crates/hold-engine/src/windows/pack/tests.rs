//! Whole archives on the disk: made, extracted and tested, in folders of the tests' own; the bin
//! keeps nothing of them.

use std::fs::{self, File};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime};

use hold_core::archive::Password;
use hold_core::messages::ARCHIVE_LOCKED;
use hold_core::ops::undo::inverse;
use hold_core::ops::{Done, Member, OnConflict, Outcome, PackFormat, Resolve, Source, Work};
use hold_win::wide::verbatim;
use hold_win::zone::{set_zone, zone_of};

use super::super::extract::tests::{self, Own, ZONE, out_of_bin, tree};
use crate::archives::ArchiveFinder;
use crate::ops::{OpCtl, OpSource};

fn compress(sources: &[PathBuf], dest: &Path) -> Work {
    let source = |p: &PathBuf| Source {
        path: p.clone(),
        name: p.file_name().unwrap().to_string_lossy().into_owned(),
        is_dir: p.is_dir(),
    };
    Work::Compress {
        sources: sources.iter().map(source).collect(),
        dest: dest.into(),
        format: PackFormat::of(&dest.to_string_lossy()).expect("a format"),
        level: hold_core::settings::PackLevel::Normal,
        delete_after: false,
    }
}

fn unpack(archives: &[&Path], dest: &Path) -> Work {
    Work::Unpack {
        archives: archives.iter().map(|a| a.to_path_buf()).collect(),
        dest: dest.into(),
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
    }
}

fn check(archives: &[&Path]) -> Work {
    Work::Check {
        archives: archives.iter().map(|a| a.to_path_buf()).collect(),
    }
}

/// [`tests::has`], in the end: an antivirus keeps a file of its own (`X.ZIP.tmp`) for a few
/// milliseconds where one was just made or removed.
fn has(dir: &Path, want: &[(&str, &str)]) {
    let names = || tree(dir).into_iter().map(|(name, _)| name);
    let as_wanted = || names().eq(want.iter().map(|(name, _)| name.to_string()));
    for _ in 0..100 {
        if as_wanted() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    tests::has(dir, want);
}

fn undo(out: &Outcome) -> Work {
    Work::Steps(inverse(&out.done, &out.seen))
}

/// It went well, to the last file.
fn well(out: &Outcome) {
    let nothing = out.failed.is_empty() && out.fatal.is_none() && !out.cancelled;
    assert!(nothing && out.locked.is_none(), "{out:?}");
}

/// The only thing `out` made.
fn made(out: &Outcome) -> PathBuf {
    match out.done.as_slice() {
        [Done::Created { path }] => path.clone(),
        done => panic!("{done:?}"),
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// `n` MiB that do not compress.
fn noise(n: usize) -> Vec<u8> {
    let mut x = 2_463_534_242_u32;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as u8
    };
    (0..n << 20).map(|_| next()).collect()
}

#[test]
fn each_format_round_trips() {
    let own = Own::new("pack-round");
    let from = own.dir.join("Été à Liège");
    let deep = from.join("d".repeat(130)).join("e".repeat(130));
    fs::create_dir_all(verbatim(&deep)).unwrap();
    fs::create_dir(from.join("vide")).unwrap();
    for (name, text) in [
        ("naïve — œuvre 日本.txt", "accents"),
        ("rien.txt", ""),
        ("caché.txt", "hidden"),
        (".point", "p"),
    ] {
        fs::write(from.join(name), text).unwrap();
    }
    fs::write(verbatim(&deep.join("loin.txt")), "far").unwrap();
    fs::write(from.join("gros.bin"), noise(3)).unwrap();
    let hide = std::process::Command::new("attrib")
        .arg("+h")
        .arg(from.join("caché.txt"))
        .status();
    assert!(hide.unwrap().success());
    // (a date in summer, one in winter)
    let dates = [("rien.txt", 1_720_000_001), ("gros.bin", 1_700_000_002)];
    for (name, secs) in dates {
        let file = File::options().write(true).open(from.join(name)).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
            .unwrap();
    }
    let before = tree(&from);
    assert_eq!(before.len(), 9);
    for format in PackFormat::ALL {
        let to = own.dir.join(format!("x.{}", format.extension()));
        let out = own.run(&compress(std::slice::from_ref(&from), &to));
        well(&out);
        assert_eq!(made(&out), to);
        assert_eq!(out.seen.len(), 1);
        let back = own.run(&unpack(&[&to], &own.out()));
        well(&back);
        let there = own.out().join("Été à Liège");
        assert!(tree(&there) == before, "{format:?}");
        for (name, secs) in dates {
            let at = fs::metadata(there.join(name)).unwrap().modified().unwrap();
            let at = at.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
            assert!(at.abs_diff(secs) <= 1, "{format:?} {name}: {at}");
        }
        fs::remove_dir_all(verbatim(&there)).unwrap();
    }
    // the sources are as they were
    assert!(tree(&from) == before);
    let hidden = fs::metadata(from.join("caché.txt")).unwrap();
    assert_eq!(hidden.file_attributes() & 2, 2);
}

#[test]
fn taken_name_gives_2() {
    let own = Own::new("pack-taken");
    let from = own.dir.join("a.txt");
    fs::write(&from, "a").unwrap();
    for format in PackFormat::ALL {
        let ext = format.extension();
        let to = own.out().join(format!("x.{ext}"));
        fs::write(&to, "mine").unwrap();
        let out = own.run(&compress(std::slice::from_ref(&from), &to));
        well(&out);
        assert_eq!(made(&out), own.out().join(format!("x (2).{ext}")));
        assert_eq!(fs::read(&to).unwrap(), b"mine");
    }
    until(|| names(&own.out()).len() == 8);
}

/// The other pane shows the source itself, or a folder in it.
#[test]
fn archive_does_not_contain_itself() {
    let own = Own::new("pack-itself");
    let from = own.dir.join("d");
    fs::create_dir_all(from.join("sous")).unwrap();
    fs::write(from.join("a.txt"), "a").unwrap();
    fs::write(from.join("sous").join("b.txt"), "b").unwrap();
    let want = [("a.txt", "a"), (r"sous\", ""), (r"sous\b.txt", "b")];
    for format in PackFormat::ALL {
        for to in [from.clone(), from.join("sous")] {
            let to = to.join(format!("d.{}", format.extension()));
            let out = own.run(&compress(std::slice::from_ref(&from), &to));
            well(&out);
            own.run(&unpack(&[&to], &own.out()));
            has(&own.out().join("d"), &want);
            fs::remove_dir_all(own.out().join("d")).unwrap();
            fs::remove_file(&to).unwrap();
            has(&from, &want);
        }
    }
}

/// Runs `work` held at once, `then`, and lets it go.
fn held(own: &Own, work: &Work, then: impl FnOnce(&OpCtl)) -> Outcome {
    let ctl = OpCtl::answering(|_| Vec::new());
    std::thread::scope(|s| {
        let run = s.spawn(|| own.ops.run(work, &ctl));
        then(&ctl);
        ctl.pause_flag().store(false, Ordering::SeqCst);
        run.join().unwrap()
    })
}

/// Waits until `ready`, at most a minute.
fn until(ready: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !ready() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(ready());
}

#[test]
fn cancel_leaves_nothing() {
    let own = Own::new("pack-cancel");
    let from = own.dir.join("d");
    fs::create_dir(&from).unwrap();
    let bytes = noise(24);
    for i in 0..4 {
        fs::write(from.join(format!("{i}.bin")), &bytes).unwrap();
    }
    for format in PackFormat::ALL {
        // (a folder that is made for it goes too)
        let to = own.out().join("neuf").join("profond");
        let work = compress(
            std::slice::from_ref(&from),
            &to.join(format!("x.{}", format.extension())),
        );
        let begun = || names_if(&to).iter().any(|n| n.starts_with(".hold-"));
        let out = held(&own, &work, |ctl| {
            until(begun);
            ctl.pause_flag().store(true, Ordering::SeqCst);
            ctl.cancel_flag().store(true, Ordering::SeqCst);
        });
        assert!(out.cancelled && out.done.is_empty(), "{out:?}");
        assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
        has(&own.out(), &[]);
    }
    for i in 0..4 {
        assert!(fs::read(from.join(format!("{i}.bin"))).unwrap() == bytes);
    }
}

fn names_if(dir: &Path) -> Vec<String> {
    if dir.is_dir() { names(dir) } else { Vec::new() }
}

/// Held, nothing takes its name; let go, it is whole.
#[test]
fn a_pause_holds_a_compression() {
    let own = Own::new("pack-pause");
    let from = own.dir.join("a.bin");
    fs::write(&from, noise(24)).unwrap();
    for format in PackFormat::ALL {
        let to = own.out().join(format!("x.{}", format.extension()));
        let work = compress(std::slice::from_ref(&from), &to);
        let ctl = OpCtl::answering(|_| Vec::new());
        ctl.pause_flag().store(true, Ordering::SeqCst);
        let out = std::thread::scope(|s| {
            let run = s.spawn(|| own.ops.run(&work, &ctl));
            std::thread::sleep(Duration::from_millis(300));
            let early = run.is_finished() || to.exists();
            ctl.pause_flag().store(false, Ordering::SeqCst);
            assert!(!early, "{format:?}");
            run.join().unwrap()
        });
        well(&out);
        well(&own.run(&check(&[&to])));
    }
}

#[test]
fn file_in_use_is_listed_in_errors_and_the_rest_is_packed() {
    let own = Own::new("pack-in-use");
    let from = own.dir.join("d");
    fs::create_dir(&from).unwrap();
    for name in ["a.txt", "b.txt", "c.txt"] {
        fs::write(from.join(name), name).unwrap();
    }
    let mut open = File::options();
    let busy = open.read(true).share_mode(0).open(from.join("b.txt"));
    for format in PackFormat::ALL {
        let to = own.dir.join(format!("x.{}", format.extension()));
        let out = own.run(&compress(std::slice::from_ref(&from), &to));
        let [failure] = out.failed.as_slice() else {
            panic!("{out:?}");
        };
        assert_eq!(failure.name, r"d\b.txt");
        assert!(!failure.message.is_empty() && !failure.message.contains("os error"));
        assert_eq!(made(&out), to);
        own.run(&unpack(&[&to], &own.out()));
        let want = [("a.txt", "a.txt"), ("c.txt", "c.txt")];
        has(&own.out().join("d"), &want);
        fs::remove_dir_all(own.out().join("d")).unwrap();
        // it alone: no archive of nothing
        let to = own.out().join(format!("y.{}", format.extension()));
        let out = own.run(&compress(&[from.join("b.txt")], &to));
        assert_eq!((out.failed.len(), out.done.len()), (1, 0), "{out:?}");
        has(&own.out(), &[]);
    }
    drop(busy);
}

#[test]
fn undo_bins_the_archive() {
    let own = Own::new("pack-undo");
    let from = own.dir.join("a.txt");
    fs::write(&from, "a").unwrap();
    let to = own.out().join("x.zip");
    let work = compress(std::slice::from_ref(&from), &to);
    let out = own.run(&work);
    let back = own.run(&undo(&out));
    assert!(matches!(&back.done[..], [Done::Binned { from, .. }] if *from == to));
    has(&own.out(), &[]);
    out_of_bin(&back);
    // changed since: it stays
    let out = own.run(&work);
    fs::write(&to, "mine").unwrap();
    let back = own.run(&undo(&out));
    assert_eq!((back.changed, back.done.len()), (1, 0));
    has(&own.out(), &[("x.zip", "mine")]);
    fs::remove_file(&to).unwrap();
    // the folders made for it go with it, but not with what the person put there
    let to = own.out().join("neuf").join("profond").join("x.zip");
    let work = compress(std::slice::from_ref(&from), &to);
    let out = own.run(&work);
    well(&out);
    let back = own.run(&undo(&out));
    assert_eq!(back.done.len(), 1, "{back:?}");
    has(&own.out(), &[]);
    out_of_bin(&back);
    let out = own.run(&work);
    fs::write(own.out().join("neuf").join("perso.txt"), "p").unwrap();
    let back = own.run(&undo(&out));
    assert_eq!(back.changed, 1);
    has(&own.out(), &[(r"neuf\", ""), (r"neuf\perso.txt", "p")]);
    out_of_bin(&back);
    assert_eq!(fs::read(&from).unwrap(), b"a", "the source stays");
}

#[test]
fn one_root_goes_straight_several_get_a_folder() {
    let own = Own::new("pack-roots");
    let one = own.zip("un.zip", &[("photos/a.txt", b"a"), ("photos/b.txt", b"b")]);
    let file = own.zip("seul.zip", &[("lettre.txt", b"l")]);
    let many = own.zip("v1.2.zip", &[("a.txt", b"1"), ("d/b.txt", b"2")]);
    set_zone(&many, ZONE).unwrap();
    let to = own.out().join("neuf");
    let out = own.run(&unpack(&[&one, &file, &many], &to));
    well(&out);
    let all = [
        ("lettre.txt", "l"),
        (r"photos\", ""),
        (r"photos\a.txt", "a"),
        (r"photos\b.txt", "b"),
        (r"v1.2\", ""),
        (r"v1.2\a.txt", "1"),
        (r"v1.2\d\", ""),
        (r"v1.2\d\b.txt", "2"),
    ];
    has(&to, &all);
    // the mark is each archive's own
    let marked = |p: &str| zone_of(&to.join(p)).is_some();
    assert!(marked(r"v1.2\d\b.txt") && !marked("lettre.txt"));
    // all of it goes, and the folder made for it
    let back = own.run(&undo(&out));
    assert_eq!((back.changed, &back.failed), (0, &Vec::new()), "{back:?}");
    has(&own.out(), &[]);
    out_of_bin(&back);
}

/// Extracted over what is there: the folder of its name is gone into, its files asked about; the
/// name taken by a file, or by a folder of the same operation, is not.
#[test]
fn an_archive_goes_into_the_folder_that_has_its_name() {
    let own = Own::new("pack-over");
    let zip = own.zip("p.zip", &[("a.txt", b"neuf"), ("b.txt", b"b")]);
    let there = own.out().join("p");
    fs::create_dir(&there).unwrap();
    fs::write(there.join("a.txt"), "ancien").unwrap();
    fs::write(there.join("moi.txt"), "moi").unwrap();
    let work = unpack(&[&zip], &own.out());
    for (answer, a) in [(Resolve::Skip, "ancien"), (Resolve::Replace, "neuf")] {
        let out = own.answering(&work, answer);
        well(&out);
        has(&there, &[("a.txt", a), ("b.txt", "b"), ("moi.txt", "moi")]);
        let back = own.run(&undo(&out));
        assert_eq!(back.changed, 0, "{back:?}");
        has(&there, &[("a.txt", "ancien"), ("moi.txt", "moi")]);
        out_of_bin(&back);
        out_of_bin(&out);
    }
    fs::remove_dir_all(&there).unwrap();
    fs::write(&there, "un fichier").unwrap();
    well(&own.run(&work));
    let all = [
        ("p", "un fichier"),
        (r"p (2)\", ""),
        (r"p (2)\a.txt", "neuf"),
        (r"p (2)\b.txt", "b"),
    ];
    has(&own.out(), &all);
    fs::remove_dir_all(own.out().join("p (2)")).unwrap();
    fs::remove_file(&there).unwrap();
    // two archives of one name are not mixed
    fs::create_dir(own.dir.join("x")).unwrap();
    let other = own.zip(r"x\p.zip", &[("a.txt", b"x"), ("c.txt", b"c")]);
    well(&own.run(&unpack(&[&zip, &other], &own.out())));
    assert_eq!(names(&there), ["a.txt", "b.txt"]);
    assert_eq!(names(&own.out().join("p (2)")), ["a.txt", "c.txt"]);
}

/// A link that has the name of the archive's folder is not gone through.
#[test]
fn an_archive_s_folder_is_no_link() {
    let own = Own::new("pack-link");
    let zip = own.zip("p.zip", &[("a.txt", b"a"), ("b.txt", b"b")]);
    let far = own.dir.join("ailleurs");
    fs::create_dir(&far).unwrap();
    let mut mklink = std::process::Command::new("cmd");
    mklink
        .args(["/c", "mklink", "/J"])
        .arg(own.out().join("p"))
        .arg(&far);
    assert!(mklink.output().unwrap().status.success());
    well(&own.run(&unpack(&[&zip], &own.out())));
    assert_eq!(names(&own.out()), ["p", "p (2)"]);
    assert!(names(&far).is_empty());
    fs::remove_dir(own.out().join("p")).unwrap();
}

/// What a later archive replaces of an earlier one of the same operation is undone with it.
#[test]
fn undo_of_archives_that_replace_each_other() {
    let own = Own::new("pack-each-other");
    let a = own.zip("1.zip", &[("t.txt", b"un")]);
    let b = own.zip("2.zip", &[("t.txt", b"deux")]);
    for old in [None, Some("ancien")] {
        let t = own.out().join("t.txt");
        if let Some(old) = old {
            fs::write(&t, old).unwrap();
        }
        let out = own.run(&unpack(&[&a, &b], &own.out()));
        well(&out);
        has(&own.out(), &[("t.txt", "deux")]);
        let back = own.run(&undo(&out));
        assert_eq!(back.changed, 0, "{back:?}");
        match old {
            Some(old) => has(&own.out(), &[("t.txt", old)]),
            None => has(&own.out(), &[]),
        }
        out_of_bin(&back);
        out_of_bin(&out);
    }
}

/// The same in a folder that the first of them made.
#[test]
fn undo_of_archives_that_share_a_folder() {
    let own = Own::new("pack-share");
    let a = own.zip("1.zip", &[("d/t.txt", b"un"), ("d/u.txt", b"u")]);
    let b = own.zip("2.zip", &[("d/t.txt", b"deux"), ("d/e/v.txt", b"v")]);
    let out = own.run(&unpack(&[&a, &b], &own.out()));
    well(&out);
    let all = [
        (r"d\", ""),
        (r"d\e\", ""),
        (r"d\e\v.txt", "v"),
        (r"d\t.txt", "deux"),
        (r"d\u.txt", "u"),
    ];
    has(&own.out(), &all);
    let back = own.run(&undo(&out));
    assert_eq!((back.changed, &back.failed), (0, &Vec::new()), "{back:?}");
    has(&own.out(), &[]);
    out_of_bin(&back);
    out_of_bin(&out);
}

/// An archive that holds a file of its own name, extracted where it is, is not replaced by it.
#[test]
fn an_archive_is_never_replaced_by_what_it_holds() {
    let own = Own::new("pack-own-source");
    let a = own.zip("a.zip", &[("B.ZIP", b"in a")]);
    let b = own.zip("b.zip", &[("b.zip", b"in b")]);
    let (bytes_a, bytes_b) = (fs::read(&a).unwrap(), fs::read(&b).unwrap());
    let mut work = unpack(&[&b, &a], &own.dir);
    if let Work::Unpack { on_conflict, .. } = &mut work {
        *on_conflict = OnConflict::Replace;
    }
    let out = own.run(&work);
    well(&out);
    assert!(fs::read(&a).unwrap() == bytes_a && fs::read(&b).unwrap() == bytes_b);
    assert_eq!(fs::read(own.dir.join("b (2).zip")).unwrap(), b"in b");
    assert_eq!(fs::read(own.dir.join("B (3).ZIP")).unwrap(), b"in a");
    out_of_bin(&out);
}

/// A failure on one archive does not stop the others, and says which.
#[test]
fn a_bad_archive_does_not_stop_the_others() {
    let own = Own::new("pack-bad");
    let good = own.zip("bon.zip", &[("a.txt", b"a")]);
    let last = own.zip("fin.zip", &[("z.txt", b"z")]);
    let bad = own.dir.join("faux.zip");
    fs::write(&bad, "PK\x03\x04 rien").unwrap();
    // (its second file is not what was packed)
    let hurt = own.zip("abime.zip", &[("d/x.txt", b"xxxx"), ("d/y.txt", b"yyyy")]);
    let mut bytes = fs::read(&hurt).unwrap();
    let at = bytes.windows(4).position(|w| w == b"yyyy").unwrap();
    bytes[at] = b'n';
    fs::write(&hurt, bytes).unwrap();
    let gone = own.dir.join("parti.7z");
    let all = [&*good, &bad, &hurt, &gone, &last];
    for work in [unpack(&all, &own.out()), check(&all)] {
        let out = own.run(&work);
        let failed: Vec<&str> = out.failed.iter().map(|f| f.name.as_str()).collect();
        let mut sorted = failed.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, [r"abime.zip\d\y.txt", "faux.zip", "parti.7z"]);
        assert!(out.fatal.is_none() && out.failed.iter().all(|f| !f.message.is_empty()));
        if let Work::Check { .. } = work {
            assert_eq!((out.files, out.done.len()), (4, 0));
        }
    }
    let want = [
        ("a.txt", "a"),
        (r"d\", ""),
        (r"d\x.txt", "xxxx"),
        ("z.txt", "z"),
    ];
    has(&own.out(), &want);
    // alone, it is the operation that could not be done
    for work in [unpack(&[&bad], &own.out()), check(&[&bad])] {
        let out = own.run(&work);
        assert!(out.fatal.is_some() && out.failed.is_empty(), "{out:?}");
    }
}

#[test]
fn check_writes_nothing() {
    let own = Own::new("pack-check");
    let from = own.dir.join("d");
    fs::create_dir(&from).unwrap();
    for i in 0..5 {
        fs::write(from.join(format!("{i}.txt")), noise(1)).unwrap();
    }
    for format in PackFormat::ALL {
        let to = own.dir.join(format!("x.{}", format.extension()));
        well(&own.run(&compress(std::slice::from_ref(&from), &to)));
        until(|| names(&own.dir).len() == 3);
        let before = tree(&own.dir);
        let out = own.run(&check(&[&to]));
        well(&out);
        assert_eq!((out.files, out.done.len()), (5, 0), "{format:?}");
        assert!(tree(&own.dir) == before, "{format:?}");
        // cut short: said, still without a file written
        let file = File::options().write(true).open(&to).unwrap();
        let size = file.metadata().unwrap().len();
        file.set_len(size * 2 / 3).unwrap();
        drop(file);
        let before = tree(&own.dir);
        let out = own.run(&check(&[&to]));
        assert!(out.fatal.is_some() || !out.failed.is_empty(), "{format:?}");
        assert!(tree(&own.dir) == before);
        // cancelled
        let ctl = OpCtl::answering(|_| Vec::new());
        ctl.cancel_flag().store(true, Ordering::SeqCst);
        assert!(own.ops.run(&check(&[&to]), &ctl).cancelled);
        fs::remove_file(&to).unwrap();
    }
    assert!(!own.ops.temp.path().exists(), "nor a temporary copy");
}

/// The folder made for the archive in what is packed is not something that was packed.
#[test]
fn an_archive_does_not_hold_the_folder_made_for_it() {
    let own = Own::new("pack-into-itself");
    let from = own.dir.join("d");
    fs::create_dir(&from).unwrap();
    fs::write(from.join("a.txt"), "a").unwrap();
    for format in PackFormat::ALL {
        let to = from.join("neuf").join("ici");
        let to = to.join(format!("x.{}", format.extension()));
        let out = own.run(&compress(std::slice::from_ref(&from), &to));
        well(&out);
        let table = hold_archive::Table::read(&to, None, &|| false).unwrap();
        assert_eq!(table.counts(), (1, 1), "{format:?}");
        // (they go with it)
        let back = own.run(&undo(&out));
        well(&back);
        has(&from, &[("a.txt", "a")]);
        out_of_bin(&back);
    }
}

/// A format without a checksum is said to have none, also among others that have one.
#[test]
fn check_says_what_it_could_not_verify() {
    let own = Own::new("pack-unverified");
    let from = own.dir.join("a.txt");
    fs::write(&from, "a").unwrap();
    let make = |name: &str, format| {
        let (to, sources) = (own.dir.join(name), std::slice::from_ref(&from));
        hold_archive::compress(sources, &to, format, 1, &mut |_| {}, &|| false).unwrap();
        to
    };
    let zip = make("x.zip", hold_archive::Format::Zip);
    let tar = make("x.tar", hold_archive::Format::Tar);
    for (archives, unverified) in [
        (&[&*zip][..], false),
        (&[&*tar], true),
        (&[&*tar, &zip], true),
    ] {
        let out = own.run(&check(archives));
        well(&out);
        assert_eq!(
            (out.files, out.unverified),
            (archives.len() as u64, unverified)
        );
    }
}

/// A tar cut between two files gives what it has, and the card says that more may be missing: by F5
/// from inside as by Alt F9, one archive or several. What was extracted stays, and can be undone.
#[test]
fn an_archive_cut_between_two_files_says_so() {
    let own = Own::new("pack-cut");
    let from = own.dir.join("d");
    fs::create_dir(&from).unwrap();
    for name in ["a.txt", "b.txt"] {
        fs::write(from.join(name), name).unwrap();
    }
    let cut = own.dir.join("x.tar");
    let sources = std::slice::from_ref(&from);
    let format = hold_archive::Format::Tar;
    hold_archive::compress(sources, &cut, format, 1, &mut |_| {}, &|| false).unwrap();
    // (the folder, then a header and a block for the first file)
    let file = File::options().write(true).open(&cut).unwrap();
    file.set_len(3 * 512).unwrap();
    drop(file);
    let good = own.zip("bon.zip", &[("z.txt", b"z")]);
    let member = |path: &str, is_dir| hold_core::ops::Member {
        path: path.into(),
        is_dir,
        size: 5,
    };
    let inside = |member| Work::Extract {
        archive: cut.clone(),
        members: vec![member],
        base: String::new(),
        dest: own.out(),
        folder: true,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
    };
    let here = [(r"d\", ""), (r"d\a.txt", "a.txt")];
    let with_the_other = [here[0], here[1], ("z.txt", "z")];
    for (work, want) in [
        (inside(member("d", true)), &here[..]),
        (unpack(&[&cut], &own.out()), &here),
        (unpack(&[&good, &cut], &own.out()), &with_the_other),
    ] {
        let out = own.run(&work);
        assert!(out.fatal.is_none() && !out.cancelled, "{out:?}");
        let said: Vec<_> = out.failed.iter().map(|f| (&*f.name, &*f.message)).collect();
        let end = "La fin de cette archive manque : elle avait peut-être d'autres fichiers.";
        assert_eq!(said, [("x.tar", end)]);
        has(&own.out(), want);
        let back = own.run(&undo(&out));
        well(&back);
        has(&own.out(), &[]);
        out_of_bin(&back);
    }
    // a file asked for by its name is there, whole: nothing of it is missing
    well(&own.run(&inside(member("d/a.txt", false))));
    has(&own.out(), &here);
    // and the test names it once among others
    let out = own.run(&check(&[&good, &cut]));
    assert_eq!(out.failed[0].name, "x.tar");
}

/// Before anything is written, whichever archive it is; then all goes on.
#[test]
fn the_archive_that_wants_a_password_is_named() {
    let own = Own::new("pack-locked");
    let clear = own.zip("clair.zip", &[("a.txt", b"a")]);
    let secret = own.dir.join("s.txt");
    fs::write(&secret, "secret").unwrap();
    let locked = |name: &str, format| {
        let options = hold_archive::CompressOptions {
            password: Some("sésame".into()),
            ..Default::default()
        };
        let (at, from) = (own.dir.join(name), [secret.clone()]);
        hold_archive::compress_with(&from, &at, format, 1, &options, &mut |_| {}, &|| false)
            .unwrap();
        at
    };
    let one = locked("un.zip", hold_archive::Format::Zip);
    let two = locked("deux.7z", hold_archive::Format::SevenZ);
    let all = [&*clear, &one, &two];
    let to = own.out().join("neuf");
    for asked in [&one, &two] {
        for work in [unpack(&all, &to), check(&all)] {
            let out = own.run(&work);
            assert_eq!(out.locked, Some(false), "{out:?}");
            assert_eq!(out.archive.as_ref(), Some(asked));
            let nothing = out.done.is_empty() && out.failed.is_empty() && out.files == 0;
            assert!(nothing && !to.exists(), "{out:?}");
        }
        let right = Password::new("sésame");
        own.ops.tables.unlock(asked, &right, &|| false).unwrap();
    }
    let out = own.run(&check(&all));
    well(&out);
    assert_eq!(out.files, 3);
    well(&own.answering(&unpack(&all, &to), Resolve::KeepBoth));
    has(
        &to,
        &[("a.txt", "a"), ("s (2).txt", "secret"), ("s.txt", "secret")],
    );
}

/// The password the person gave for an archive is theirs: an agent's extraction fails as if there
/// were none, one archive after a clear one too, and the person's is still there after it.
#[test]
fn an_agent_has_no_password_of_the_person_s() {
    let own = Own::new("pack-agent-locked");
    let secret = own.dir.join("s.txt");
    fs::write(&secret, "secret").unwrap();
    for (name, format) in [
        ("un.zip", hold_archive::Format::Zip),
        ("deux.7z", hold_archive::Format::SevenZ),
    ] {
        let options = hold_archive::CompressOptions {
            password: Some("sésame".into()),
            ..Default::default()
        };
        let (at, from) = (own.dir.join(name), [secret.clone()]);
        hold_archive::compress_with(&from, &at, format, 1, &options, &mut |_| {}, &|| false)
            .unwrap();
        let right = Password::new("sésame");
        own.ops.tables.unlock(&at, &right, &|| false).unwrap();
        let ctl = OpCtl::answering_as(true, |_| Vec::new());
        let member = Work::Extract {
            archive: at.clone(),
            members: vec![Member {
                path: "s.txt".into(),
                is_dir: false,
                size: 6,
            }],
            base: String::new(),
            dest: own.out(),
            folder: true,
            on_conflict: OnConflict::KeepBoth,
            answers: Vec::new(),
            asked: Vec::new(),
        };
        for work in [unpack(&[&at], &own.out()), member] {
            let out = own.ops.run(&work, &ctl);
            assert_eq!(out.locked, Some(false), "{name}: {out:?}");
            assert!(out.done.is_empty());
            has(&own.out(), &[]);
        }
        let mut late = super::Run::new(&own.ops, &ctl);
        late.stopped(&at, super::Stop::Locked(false), true);
        assert_eq!(late.out.failed[0].message, ARCHIVE_LOCKED);
        assert!(own.ops.tables.passwords().get(&at).is_some());
    }
}

/// How far it is, over all the archives: never past the end, never back.
#[test]
fn progress_counts_all_the_archives() {
    let own = Own::new("pack-progress");
    let mut archives = Vec::new();
    for i in 0..3 {
        let from = own.dir.join(format!("{i}.bin"));
        fs::write(&from, noise(8)).unwrap();
        let to = own.dir.join(format!("{i}.7z"));
        well(&own.run(&compress(&[from], &to)));
        archives.push(to);
    }
    let all: Vec<&Path> = archives.iter().map(PathBuf::as_path).collect();
    let ctl = OpCtl::answering(|_| Vec::new());
    let work = check(&all);
    let seen = std::thread::scope(|s| {
        let run = s.spawn(|| own.ops.run(&work, &ctl));
        let mut seen = Vec::new();
        while !run.is_finished() {
            seen.extend(ctl.told());
            std::thread::yield_now();
        }
        well(&run.join().unwrap());
        seen
    });
    let told: Vec<_> = seen.iter().filter(|p| !p.planning).collect();
    assert!(told.iter().all(|p| p.total_bytes == 24 << 20), "{told:?}");
    assert!(told.windows(2).all(|w| w[0].bytes <= w[1].bytes));
    assert!(told.last().is_some_and(|p| p.bytes <= p.total_bytes));
}

/// Windows' own `tar.exe`, and 7-Zip where it is installed, read what is made here, and the other
/// way round: names, bytes and dates.
#[test]
fn other_programs_and_hold_read_each_other() {
    let own = Own::new("pack-others");
    let from = own.dir.join("Été");
    fs::create_dir_all(from.join("vide")).unwrap();
    fs::create_dir_all(from.join("d".repeat(60)).join("e".repeat(60))).unwrap();
    let long = from.join("d".repeat(60)).join("e".repeat(60));
    fs::write(long.join("où.txt"), "loin").unwrap();
    fs::write(from.join("naïve.txt"), "accents").unwrap();
    fs::write(from.join("rien.txt"), "").unwrap();
    fs::write(from.join("gros.bin"), noise(2)).unwrap();
    let date = SystemTime::UNIX_EPOCH + Duration::from_secs(1_720_000_000);
    for name in ["naïve.txt", "gros.bin"] {
        let file = File::options().write(true).open(from.join(name)).unwrap();
        file.set_modified(date).unwrap();
    }
    // (dates that their own fields do not hold: 1938 and 2150)
    let odd = [
        (
            "vieux.txt",
            SystemTime::UNIX_EPOCH - Duration::from_secs(1_000_000_000),
        ),
        (
            "futur.txt",
            SystemTime::UNIX_EPOCH + Duration::from_secs(5_700_000_000),
        ),
    ];
    for (name, date) in odd {
        let file = File::create(from.join(name)).unwrap();
        file.set_modified(date).unwrap();
    }
    let odd_dates = |dir: &Path, what: &str| {
        for (name, date) in odd {
            let at = fs::metadata(dir.join("Été").join(name)).unwrap();
            let at = at.modified().unwrap();
            let far = at.duration_since(date).unwrap_or_else(|e| e.duration());
            assert!(far <= Duration::from_secs(2), "{what} {name}: {far:?}");
        }
    };
    let want = tree(&from);
    let same = |dir: &Path, what: &str| {
        let there = tree(&dir.join("Été"));
        let names = |t: &[(String, String)]| t.iter().map(|e| e.0.clone()).collect::<Vec<_>>();
        assert_eq!(names(&there), names(&want), "{what}");
        assert!(there == want, "{what}: the bytes");
        for name in ["naïve.txt", "gros.bin"] {
            let at = fs::metadata(dir.join("Été").join(name)).unwrap();
            let at = at.modified().unwrap();
            let far = at.duration_since(date).unwrap_or_else(|e| e.duration());
            assert!(far <= Duration::from_secs(2), "{what} {name}: {far:?}");
        }
    };
    let tar = PathBuf::from(r"C:\Windows\System32\tar.exe");
    let zip7 = PathBuf::from(r"C:\Program Files\7-Zip\7z.exe");
    let run = |program: &Path, args: &[&str], dir: &Path| {
        let mut command = std::process::Command::new(program);
        let out = command.args(args).current_dir(dir).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        (out.status.success(), said)
    };
    for (program, name) in [(&tar, "tar"), (&zip7, "7-Zip")] {
        if !program.exists() {
            eprintln!("NOT RUN: {name} is not on this PC");
            continue;
        }
        for format in PackFormat::ALL {
            let ext = format.extension();
            let in_tar = ext.starts_with("tar");
            // (an old tar.exe knows neither)
            let may_not = |good: bool| !good && name == "tar" && matches!(ext, "7z" | "tar.zst");
            let what = format!("{name} and {ext}");
            let to = own.dir.join(format!("hold {name}.{ext}"));
            well(&own.run(&compress(std::slice::from_ref(&from), &to)));
            let dir = own.dir.join(format!("{name} {ext}"));
            fs::create_dir(&dir).unwrap();
            let archive = to.to_str().unwrap();
            let (good, said) = match name {
                "tar" => run(program, &["-xf", archive], &dir),
                _ => run(program, &["x", "-y", archive], &dir),
            };
            if may_not(good) {
                eprintln!("NOT RUN: this tar.exe does not read {ext}: {said}");
                continue;
            }
            assert!(good, "{what}: {said}");
            if name == "7-Zip" && in_tar {
                // (it gives the tar first)
                let (good, said) = run(program, &["x", "-y", &names(&dir)[0]], &dir);
                assert!(good, "{what}: {said}");
            }
            same(&dir, &what);
            // (tar.exe sets no date before 1970, not even GNU tar's, and reads only a zip's own field)
            if name == "7-Zip" {
                odd_dates(&dir, &what);
            }
            // and what they make
            let made = own.dir.join(format!("{name}.{ext}"));
            let at = made.to_str().unwrap();
            let (good, said) = match name {
                "tar" => run(program, &["-acf", at, "Été"], &own.dir),
                _ if in_tar => continue,
                _ => run(program, &["a", at, "Été"], &own.dir),
            };
            if may_not(good) {
                eprintln!("NOT RUN: this tar.exe does not make {ext}: {said}");
                continue;
            }
            assert!(good, "{what}: {said}");
            well(&own.run(&check(&[&made])));
            let back = own.dir.join(format!("back {name} {ext}"));
            well(&own.run(&unpack(&[&made], &back)));
            same(&back, &format!("{what}, made there"));
        }
    }
}

/// The gestures of an archive Hold changes (lot 8, PR 23), one after the other on a real zip: each
/// writes it again in a hidden file beside it, noted in the journal while it runs, and leaves
/// neither behind.
#[test]
fn an_archive_is_changed_in_place_and_leaves_nothing_beside_it() {
    use hold_core::ops::ArchiveEdit;
    let own = Own::new("pack-edit");
    let journal = own.dir.join("journal");
    crate::edits::set_dir(journal.clone());
    let zip = own.zip("a.zip", &[("lisez.txt", b"l"), ("photos/mer.jpg", b"m")]);
    let z = own.dir.join("z.txt");
    fs::write(&z, "z").unwrap();
    let edit = |edit: ArchiveEdit| Work::EditArchive {
        archive: zip.clone(),
        edit,
    };
    for work in [
        edit(ArchiveEdit::NewFolder {
            inner: String::new(),
            name: "neuf".into(),
        }),
        edit(ArchiveEdit::Add {
            sources: vec![Source::new(&own.dir, "z.txt", false)],
            inner: "photos".into(),
        }),
        edit(ArchiveEdit::Rename {
            from: "photos/mer.jpg".into(),
            name: "plage.jpg".into(),
        }),
        edit(ArchiveEdit::Delete {
            members: vec!["lisez.txt".into()],
        }),
    ] {
        let out = own.run(&work);
        well(&out);
        assert!(out.done.is_empty(), "never undone: {out:?}");
    }
    // nothing hidden beside it, and the journal noted each change, then let it go
    let beside: Vec<String> = names(&own.dir)
        .into_iter()
        .filter(|n| n.starts_with(".hold-"))
        .collect();
    assert_eq!(beside, Vec::<String>::new());
    assert!(journal.is_dir(), "a note was written");
    assert_eq!(names(&journal), Vec::<String>::new());
    let to = own.out().join("x");
    well(&own.run(&unpack(&[&zip], &to)));
    has(
        &to,
        &[
            (r"a\", ""),
            (r"a\neuf\", ""),
            (r"a\photos\", ""),
            (r"a\photos\plage.jpg", "m"),
            (r"a\photos\z.txt", "z"),
        ],
    );
}
