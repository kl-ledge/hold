//! Extraction on the disk, from archives made here; the bin keeps nothing of it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use hold_core::archive::Password;
use hold_core::ops::undo::inverse;
use hold_core::ops::{
    About, Done, Member, Mode, OnConflict, Outcome, Progress, Resolve, Source, Step, Work,
};
use hold_core::path;
use hold_win::wide::verbatim;
use hold_win::zone::{set_zone, zone_of};

use super::super::WinDirs;
use super::super::bin_sweep::BinSweep;
use super::super::ops::{WinOps, stamp_of};
use crate::archives::{ArchiveDirs, ArchiveFinder, Tables};
use crate::lister::DirSource;
use crate::ops::{OpCtl, OpSource};
use crate::temp::TempDir;

pub(in crate::windows) const ZONE: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

/// A folder of the test's own, with an engine whose temporary copies are in it.
pub(in crate::windows) struct Own {
    pub dir: PathBuf,
    pub ops: WinOps,
    /// (what an undo sent to the bin goes, even when the test fails before taking it out)
    _swept: BinSweep,
}

impl Own {
    /// A folder no other test has, even one that gives the same `name`.
    pub fn new(name: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let own = format!("hold-extract-{name}-{}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(own);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sortie")).unwrap();
        let temp = TempDir::new(dir.join("Hold"), 1, 2);
        let ops = WinOps::new(Tables::new(), temp);
        let _swept = BinSweep::new(&dir);
        Self { dir, ops, _swept }
    }

    pub fn out(&self) -> PathBuf {
        self.dir.join("sortie")
    }

    /// `name`, a stored zip of `files`.
    pub fn zip(&self, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let at = self.dir.join(name);
        fs::write(&at, stored(files)).unwrap();
        at
    }

    pub fn run(&self, work: &Work) -> Outcome {
        self.answering(work, Resolve::Replace)
    }

    pub fn answering(&self, work: &Work, answer: Resolve) -> Outcome {
        let ctl = OpCtl::answering(move |list| {
            list.iter()
                .map(|c| (path::join(&c.folder, &c.name), answer.clone()))
                .collect()
        });
        self.ops.run(work, &ctl)
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(verbatim(&self.dir));
    }
}

/// A zip whose files are not compressed, by hand: no program would write some of these names. One
/// that ends in `->` is a link.
pub(in crate::windows) fn stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    let crc = |bytes: &[u8]| {
        !bytes.iter().fold(!0u32, |crc, &b| {
            (0..8).fold(crc ^ u32::from(b), |c, _| {
                (c >> 1) ^ (0xEDB8_8320 & (0u32.wrapping_sub(c & 1)))
            })
        })
    };
    let (mut out, mut dir) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let (name, mode) = match name.strip_suffix("->") {
            Some(name) => (name, 0o120_777u32),
            None => (*name, 0o100_644),
        };
        let at = out.len() as u32;
        // UTF-8 names, stored, 2020-01-01 12:00
        let mut same = vec![0, 8, 0, 0, 0, 0x60, 0x21, 0x50];
        for n in [crc(bytes), bytes.len() as u32, bytes.len() as u32] {
            same.extend(n.to_le_bytes());
        }
        same.extend((name.len() as u16).to_le_bytes());
        same.extend([0, 0]);
        out.extend(b"PK\x03\x04\x14\0");
        out.extend(&same);
        out.extend(name.as_bytes());
        out.extend(*bytes);
        dir.extend(b"PK\x01\x02\x14\x03\x14\0");
        dir.extend(&same);
        dir.extend([0; 6]);
        dir.extend((mode << 16).to_le_bytes());
        dir.extend(at.to_le_bytes());
        dir.extend(name.as_bytes());
    }
    let (at, n) = (out.len() as u32, files.len() as u16);
    out.extend(&dir);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(n.to_le_bytes());
    out.extend(n.to_le_bytes());
    out.extend((dir.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

fn member(path: &str, is_dir: bool) -> Member {
    Member {
        path: path.into(),
        is_dir,
        size: 1,
    }
}

fn extract(archive: &Path, members: &[Member], base: &str, dest: &Path) -> Work {
    Work::Extract {
        archive: archive.into(),
        members: members.to_vec(),
        base: base.into(),
        dest: dest.into(),
        folder: false,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
    }
}

fn open(archive: &Path, path: &str) -> Work {
    Work::OpenMember {
        archive: archive.into(),
        member: member(path, false),
    }
}

/// Everything under `dir`, folders with a final `\`, and what each file holds.
pub(in crate::windows) fn tree(dir: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut left = vec![verbatim(dir)];
    while let Some(at) = left.pop() {
        for e in fs::read_dir(&at).unwrap() {
            let p = e.unwrap().path();
            let name = p.strip_prefix(verbatim(dir)).unwrap();
            let name = name.to_string_lossy().into_owned();
            if p.is_dir() {
                found.push((format!("{name}\\"), String::new()));
                left.push(p);
            } else {
                let text = String::from_utf8_lossy(&fs::read(&p).unwrap()).into_owned();
                found.push((name, text));
            }
        }
    }
    found.sort();
    found
}

pub(in crate::windows) fn has(dir: &Path, want: &[(&str, &str)]) {
    let want: Vec<(String, String)> = want
        .iter()
        .map(|(n, t)| (n.to_string(), t.to_string()))
        .collect();
    assert_eq!(tree(dir), want);
}

/// Removes for good what `out` sent to the bin and is still there.
pub(in crate::windows) fn out_of_bin(out: &Outcome) {
    for d in &out.done {
        if let Done::Binned { bin, .. } = d {
            let _ = match bin.is_dir() {
                true => fs::remove_dir_all(bin),
                false => fs::remove_file(bin),
            };
            if let Some(info) = hold_win::ops::recycle::info_record_of(bin) {
                let _ = fs::remove_file(info);
            }
        }
    }
}

#[test]
fn f5_from_a_subfolder_writes_from_there() {
    let own = Own::new("sub");
    let zip = own.zip(
        "a.zip",
        &[
            ("photos/mer.jpg", b"1"),
            ("photos/ete/a.jpg", b"2"),
            ("photos/ete/b.jpg", b"3"),
            ("lisez.txt", b"4"),
        ],
    );
    fs::create_dir(own.out().join("ete")).unwrap();
    fs::write(own.out().join("ete").join("deja.txt"), "la").unwrap();
    let chosen = [member("photos/ete", true), member("photos/mer.jpg", false)];
    let out = own.run(&extract(&zip, &chosen, "photos", &own.out()));
    assert_eq!((&out.fatal, &out.failed), (&None, &Vec::new()));
    // folders merge
    has(
        &own.out(),
        &[
            (r"ete\", ""),
            (r"ete\a.jpg", "2"),
            (r"ete\b.jpg", "3"),
            (r"ete\deja.txt", "la"),
            ("mer.jpg", "1"),
        ],
    );
}

#[test]
fn undo_bins_what_was_extracted_and_restores_what_was_replaced() {
    let own = Own::new("undo");
    let zip = own.zip(
        "a.zip",
        &[("a.txt", b"neuf"), ("d/b.txt", b"b"), ("d/e/c.txt", b"c")],
    );
    fs::write(own.out().join("a.txt"), "ancien").unwrap();
    let work = extract(
        &zip,
        &[member("a.txt", false), member("d", true)],
        "",
        &own.out(),
    );
    let out = own.run(&work);
    let all = [
        ("a.txt", "neuf"),
        (r"d\", ""),
        (r"d\b.txt", "b"),
        (r"d\e\", ""),
        (r"d\e\c.txt", "c"),
    ];
    has(&own.out(), &all);
    // the new folder, with what was made in it
    let of = |d: &Done| match d {
        Done::Created { path } => ("made", path.clone()),
        Done::Unpacked { path, made } => {
            let mut inside: Vec<_> = made.iter().map(|(p, _)| p.to_str().unwrap()).collect();
            inside.sort_unstable();
            assert_eq!(inside, ["b.txt", "e", r"e\c.txt"]);
            ("made", path.clone())
        }
        Done::Binned { from, .. } => ("bin", from.clone()),
        d => panic!("{d:?}"),
    };
    let mut done: Vec<_> = out.done.iter().map(of).collect();
    let (a, d) = (own.out().join("a.txt"), own.out().join("d"));
    let order = |what: &str| done.iter().position(|(w, p)| *w == what && *p == a);
    assert!(order("bin") < order("made"), "{done:?}");
    done.sort();
    assert_eq!(done, [("bin", a.clone()), ("made", a), ("made", d)]);
    assert_eq!(out.seen.len(), 2);
    let back = own.run(&Work::Steps(inverse(&out.done, &out.seen)));
    assert_eq!((back.changed, &back.failed), (0, &Vec::new()));
    has(&own.out(), &[("a.txt", "ancien")]);
    // (the folder whole, not file by file)
    let binned = |d: &&Done| matches!(d, Done::Binned { .. });
    assert_eq!(back.done.iter().filter(binned).count(), 2, "{back:?}");
    out_of_bin(&back);
    // and again: the same
    let again = own.run(&work);
    has(&own.out(), &all);
    out_of_bin(&again);
}

/// Two archives of one folder, extracted together, ask one after the other about the same file: a
/// redo gives each its own answer, and asks for the one that had none.
#[test]
fn a_redo_of_two_archives_gives_each_its_answer() {
    let own = Own::new("two-redo");
    let zips = ["un", "deux"].map(|n| own.zip(&format!("{n}.zip"), &[("x/a.txt", n.as_bytes())]));
    let at = own.out().join("x").join("a.txt");
    let answers = [Resolve::Skip, Resolve::Replace];
    for given in 0..=2 {
        let _ = fs::remove_dir_all(own.out());
        fs::create_dir_all(own.out().join("x")).unwrap();
        fs::write(&at, "ancien").unwrap();
        let again = answers.iter().map(|r| (at.clone(), r.clone()));
        let work = Work::Unpack {
            archives: zips.to_vec(),
            dest: own.out(),
            on_conflict: OnConflict::Ask,
            answers: again.take(given).collect(),
            asked: (zips[..given].iter())
                .map(|z| About {
                    source: z.join("x/a.txt"),
                    there: stamp_of(&at).unwrap(),
                })
                .collect(),
        };
        let left = Arc::new(std::sync::Mutex::new(answers[given..].to_vec()));
        let to_ask = left.clone();
        let ctl = OpCtl::answering(move |list| {
            let r = to_ask.lock().unwrap().remove(0);
            (list.iter())
                .map(|c| (path::join(&c.folder, &c.name), r.clone()))
                .collect()
        });
        let out = own.ops.run(&work, &ctl);
        out_of_bin(&out);
        assert!(
            left.lock().unwrap().is_empty(),
            "{given} given: a question less"
        );
        assert_eq!(fs::read_to_string(&at).unwrap(), "deux", "{given}: {out:?}");
    }
}

/// « Remplacer » for both of two archives of one folder: the second's was about what the first wrote.
/// A redo writes that again, and asks nothing; the file there changed since, it asks about it.
#[test]
fn a_redo_of_two_archives_knows_what_it_wrote() {
    let own = Own::new("two-replace");
    let zips = ["un", "deux"].map(|n| own.zip(&format!("{n}.zip"), &[("x/a.txt", n.as_bytes())]));
    let at = own.out().join("x").join("a.txt");
    let kept = own.out().with_file_name("kept.txt");
    let mut work = Work::Unpack {
        archives: zips.to_vec(),
        dest: own.out(),
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
    };
    fs::create_dir_all(own.out().join("x")).unwrap();
    fs::write(&at, "ancien").unwrap();
    // (the file itself, for the undo to bring back)
    fs::hard_link(&at, &kept).unwrap();
    let run = |work: &Work, answer: Resolve| {
        let told = Arc::new(std::sync::Mutex::new(Vec::new()));
        let list = told.clone();
        let ctl = OpCtl::answering(move |conflicts| {
            list.lock().unwrap().extend(conflicts.iter().map(|c| About {
                source: c.source.clone(),
                there: c.there,
            }));
            (conflicts.iter())
                .map(|c| (path::join(&c.folder, &c.name), answer.clone()))
                .collect()
        });
        out_of_bin(&own.ops.run(work, &ctl));
        let told = told.lock().unwrap().clone();
        (told, fs::read_to_string(&at).unwrap())
    };
    let (about, text) = run(&work, Resolve::Replace);
    assert_eq!((about.len(), text.as_str()), (2, "deux"));
    let given = vec![(at.clone(), Resolve::Replace); 2];
    work.answered(&given, about);
    fs::rename(&kept, &at).unwrap();
    assert_eq!(run(&work, Resolve::Skip), (Vec::new(), "deux".into()));
    fs::write(&at, "de la personne").unwrap();
    let (about, text) = run(&work, Resolve::Skip);
    assert_eq!((about.len(), text.as_str()), (2, "de la personne"));
}

/// « Remplacer » chosen beforehand for two archives of one folder, done, undone and done again: the
/// second replaces what the first wrote, as the first time, and nothing is asked; the file there
/// changed since, it is asked about.
#[test]
fn a_redo_of_two_archives_that_replace_asks_only_what_changed() {
    let own = Own::new("two-rule");
    let zips = ["un", "deux"].map(|n| own.zip(&format!("{n}.zip"), &[("x/a.txt", n.as_bytes())]));
    let at = own.out().join("x").join("a.txt");
    fs::create_dir_all(own.out().join("x")).unwrap();
    fs::write(&at, "ancien").unwrap();
    let mut work = Work::Unpack {
        archives: zips.to_vec(),
        dest: own.out(),
        on_conflict: OnConflict::Replace,
        answers: Vec::new(),
        asked: Vec::new(),
    };
    let run = |work: &Work| {
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let told = count.clone();
        let ctl = OpCtl::answering(move |list| {
            told.fetch_add(list.len(), Ordering::SeqCst);
            (list.iter())
                .map(|c| (path::join(&c.folder, &c.name), Resolve::Skip))
                .collect()
        });
        let out = own.ops.run(work, &ctl);
        let asked = count.load(Ordering::SeqCst);
        (out, asked, fs::read_to_string(&at).unwrap())
    };
    let undone = |work: &mut Work, out: &Outcome| {
        let (undo, _, text) = run(&Work::Steps(inverse(&out.done, &out.seen)));
        out_of_bin(&undo);
        work.undone(&undo);
        text
    };
    let (out, asked, text) = run(&work);
    assert_eq!((asked, text.as_str()), (0, "deux"), "{out:?}");
    if !out.done.iter().any(|d| matches!(d, Done::Binned { .. })) {
        eprintln!("NOT RUN: a_redo_of_two_archives_that_replace..., no recycle bin");
        return;
    }
    assert_eq!(undone(&mut work, &out), "ancien");
    out_of_bin(&out);
    let (out, asked, text) = run(&work);
    assert_eq!((asked, text.as_str()), (0, "deux"), "{out:?}");
    assert_eq!(undone(&mut work, &out), "ancien");
    out_of_bin(&out);
    fs::write(&at, "de la personne").unwrap();
    let (out, asked, text) = run(&work);
    out_of_bin(&out);
    assert_eq!((asked, text.as_str()), (2, "de la personne"), "{out:?}");
}

/// Every answer of the conflict window, on a file that is there.
#[test]
fn each_answer_to_a_conflict() {
    let own = Own::new("answers");
    let zip = own.zip("a.zip", &[("a.txt", b"neuf")]);
    let work = extract(&zip, &[member("a.txt", false)], "", &own.out());
    for (answer, want) in [
        (Resolve::Skip, &[("a.txt", "ancien")][..]),
        (
            Resolve::KeepBoth,
            &[("a (2).txt", "neuf"), ("a.txt", "ancien")],
        ),
        (
            Resolve::As("b.txt".into()),
            &[("a.txt", "ancien"), ("b.txt", "neuf")],
        ),
        (Resolve::Replace, &[("a.txt", "neuf")]),
    ] {
        let _ = fs::remove_dir_all(own.out());
        fs::create_dir(own.out()).unwrap();
        fs::write(own.out().join("a.txt"), "ancien").unwrap();
        // (and that rule given in the window asks nothing)
        let out = own.answering(&work, answer.clone());
        has(&own.out(), want);
        assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
        assert_eq!(out.done.is_empty(), answer == Resolve::Skip);
        out_of_bin(&out);
    }
}

/// « Remplacer » is for the file shown, in an extraction too, under its name or another: one
/// changed while the question waited is asked about again, one changed after the answer stays.
#[test]
fn a_file_changed_since_the_question_is_not_replaced() {
    let own = Own::new("changed");
    let zip = own.zip("a.zip", &[("a.txt", b"neuf"), ("b.txt", b"neuf")]);
    let all = [member("a.txt", false), member("b.txt", false)];
    let into = extract(&zip, &all, "", &own.out());
    let named = extract(&zip, &all[..1], "", &own.out().join("b.txt"));
    for (work, during, after) in [
        (&into, true, false),
        (&named, true, false),
        (&into, false, false),
        (&named, false, false),
        (&into, false, true),
        (&named, false, true),
    ] {
        let _ = fs::remove_dir_all(own.out());
        fs::create_dir(own.out()).unwrap();
        for name in ["a.txt", "b.txt"] {
            fs::write(own.out().join(name), "ancien").unwrap();
        }
        let b = own.out().join("b.txt");
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (told, at) = (asked.clone(), b.clone());
        let ctl = OpCtl::answering(move |list| {
            let mut told = told.lock().unwrap();
            if told.is_empty() && during {
                fs::write(&at, "un autre").unwrap();
            }
            told.push(list.len());
            let replace = |c: &hold_core::state::Conflict| path::join(&c.folder, &c.name);
            list.iter()
                .map(|c| (replace(c), Resolve::Replace))
                .collect()
        });
        // (once one file is extracted, the other changes: whichever comes first)
        let late = Arc::new(std::sync::Mutex::new(None));
        if after {
            let (late, dir) = (late.clone(), own.out());
            TOLD_OF.set(Some(Box::new(move |at: &Path| {
                let mut late = late.lock().unwrap();
                if late.is_none() {
                    let other = if at.ends_with("a.txt") {
                        "b.txt"
                    } else {
                        "a.txt"
                    };
                    fs::write(dir.join(other), "un autre").unwrap();
                    *late = Some(other);
                }
            })));
        }
        let out = own.ops.run(work, &ctl);
        TOLD_OF.set(None);
        out_of_bin(&out);
        let first = asked.lock().unwrap()[0];
        let want = if during { vec![first, 1] } else { vec![first] };
        assert_eq!(*asked.lock().unwrap(), want, "{work:?}");
        let late = *late.lock().unwrap();
        assert_eq!(late.is_some(), after);
        let there = fs::read_to_string(own.out().join(late.unwrap_or("b.txt"))).unwrap();
        assert_eq!(there, if after { "un autre" } else { "neuf" }, "{work:?}");
        let failed: Vec<_> = (out.failed.iter())
            .map(|f| (f.name.as_str(), f.message.as_str()))
            .collect();
        let want: Vec<_> = (late.iter())
            .map(|name| (*name, crate::ops::words::NOT_REPLACED))
            .collect();
        assert_eq!(failed, want, "{work:?}");
        let names = tree(&own.out()).len();
        assert_eq!(names, 2, "nothing left aside");
    }
}

/// Two files of one name, in one archive or in two: each gets its own answer, and one without an
/// answer is named.
#[test]
fn members_of_one_name_each_get_their_answer() {
    let own = Own::new("one-name");
    let one = own.zip("un.zip", &[("x/a.txt", b"un"), ("x/A.txt", b"UN")]);
    let two = own.zip("deux.zip", &[("x/a.txt", b"deux")]);
    let inside = extract(&one, &[member("x", true)], "", &own.out());
    let both = Work::Unpack {
        archives: vec![one.clone(), two],
        dest: own.out(),
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
    };
    let (skip, replace) = (Some(Resolve::Skip), Some(Resolve::Replace));
    for (work, answers, want, failed) in [
        (
            &inside,
            vec![skip.clone(), replace.clone()],
            ["ancien", "UN"],
            0,
        ),
        (
            &inside,
            vec![replace.clone(), skip.clone()],
            ["un", "ancien"],
            0,
        ),
        (&inside, vec![None, replace.clone()], ["ancien", "UN"], 1),
        (
            &both,
            vec![replace.clone(), skip.clone(), skip.clone()],
            ["un", "ancien"],
            0,
        ),
        (
            &both,
            vec![skip.clone(), skip.clone(), replace.clone()],
            ["deux", "ancien"],
            0,
        ),
    ] {
        let _ = fs::remove_dir_all(own.out());
        fs::create_dir_all(own.out().join("x")).unwrap();
        for name in ["a.txt", "A (2).txt"] {
            fs::write(own.out().join("x").join(name), "ancien").unwrap();
        }
        let left = std::sync::Mutex::new(answers.clone().into_iter());
        let ctl = OpCtl::answering(move |list| {
            let mut left = left.lock().unwrap();
            (list.iter().zip(&mut *left))
                .filter_map(|(c, r)| Some((path::join(&c.folder, &c.name), r?)))
                .collect()
        });
        let out = own.ops.run(work, &ctl);
        out_of_bin(&out);
        let text = |n: &str| fs::read_to_string(own.out().join("x").join(n)).unwrap();
        assert_eq!([text("a.txt"), text("A (2).txt")], want, "{answers:?}");
        assert_eq!(out.failed.len(), failed, "{answers:?}: {out:?}");
    }
    // (one member under another name)
    fs::write(own.out().join("b.txt"), "ancien").unwrap();
    let work = extract(
        &one,
        &[member("x/a.txt", false)],
        "x",
        &own.out().join("b.txt"),
    );
    let out = own.ops.run(&work, &OpCtl::answering(|_| Vec::new()));
    assert_eq!(out.failed.len(), 1, "{out:?}");
}

/// Extracted where it is, an archive that holds a file of its own name is not replaced by it.
#[test]
fn f5_never_replaces_the_archive_it_reads() {
    let own = Own::new("itself");
    let zip = own.zip("a.zip", &[("A.zip", b"dedans"), ("d/b.txt", b"b")]);
    let bytes = fs::read(&zip).unwrap();
    let out = own.run(&extract(&zip, &[member("A.zip", false)], "", &own.dir));
    assert!(fs::read(&zip).unwrap() == bytes);
    assert_eq!(fs::read(own.dir.join("A (2).zip")).unwrap(), b"dedans");
    // nor by a file given its name
    let to = own.dir.join("a.zip");
    let out2 = own.run(&extract(&zip, &[member("d/b.txt", false)], "d", &to));
    assert!(fs::read(&zip).unwrap() == bytes);
    assert_eq!(fs::read(own.dir.join("a (3).zip")).unwrap(), b"b");
    assert!(out.failed.is_empty() && out2.failed.is_empty());
}

/// One file, or one folder, to a path that is not there: its new name, as a copy's.
#[test]
fn one_member_takes_the_name_typed() {
    let own = Own::new("name");
    let zip = own.zip("a.zip", &[("d/a.txt", b"neuf"), ("d/e/b.txt", b"b")]);
    set_zone(&zip, ZONE).unwrap();
    let to = |name: &str| own.out().join(name);
    let file = |name: &str| extract(&zip, &[member("d/a.txt", false)], "d", &to(name));
    let out = own.run(&file("autre.txt"));
    has(&own.out(), &[("autre.txt", "neuf")]);
    let made = Done::Created {
        path: to("autre.txt"),
    };
    assert_eq!(out.done, [made]);
    assert_eq!(zone_of(&to("autre.txt")).as_deref(), Some(ZONE));
    // a file there: asked, and replaced through the bin
    fs::write(to("autre.txt"), "ancien").unwrap();
    let out = own.run(&file("autre.txt"));
    has(&own.out(), &[("autre.txt", "neuf")]);
    let back = own.run(&Work::Steps(inverse(&out.done, &out.seen)));
    has(&own.out(), &[("autre.txt", "ancien")]);
    out_of_bin(&back);
    out_of_bin(&out);
    let out = own.answering(&file("autre.txt"), Resolve::KeepBoth);
    has(
        &own.out(),
        &[("autre (2).txt", "neuf"), ("autre.txt", "ancien")],
    );
    assert_eq!(out.done.len(), 1);
    // a folder
    fs::remove_dir_all(own.out()).unwrap();
    fs::create_dir(own.out()).unwrap();
    own.run(&extract(&zip, &[member("d", true)], "", &to("neuf")));
    has(
        &own.out(),
        &[
            (r"neuf\", ""),
            (r"neuf\a.txt", "neuf"),
            (r"neuf\e\", ""),
            (r"neuf\e\b.txt", "b"),
        ],
    );
    // several: a folder, made
    let two = [member("d/a.txt", false), member("d/e", true)];
    own.run(&extract(&zip, &two, "d", &to(r"x\y")));
    assert_eq!(fs::read_to_string(to(r"x\y\a.txt")).unwrap(), "neuf");
}

#[test]
fn skipped_links_are_counted_and_a_dangerous_name_stops_all() {
    let own = Own::new("danger");
    let zip = own.zip("a.zip", &[("d/a.txt", b"a"), ("d/lien->", b"C:\\Windows")]);
    let all = |zip: &Path| extract(zip, &[member("d", true)], "", &own.out());
    let out = own.run(&all(&zip));
    assert_eq!(
        (out.links, &out.links_named[..]),
        (1, &[r"d\lien".to_string()][..])
    );
    has(&own.out(), &[(r"d\", ""), (r"d\a.txt", "a")]);
    fs::remove_dir_all(own.out().join("d")).unwrap();
    let zip = own.zip("b.zip", &[("d/a.txt", b"a"), ("d/../../x.txt", b"x")]);
    let out = own.run(&all(&zip));
    assert_eq!(
        out.fatal.as_deref(),
        Some(hold_core::ops::messages::DANGEROUS_NAME)
    );
    has(&own.out(), &[]);
    assert!(out.done.is_empty() && !own.dir.join("x.txt").exists());
}

/// What « Ignorer », or the rule, left out is counted: without an error, it would seem done.
#[test]
fn files_ignored_are_counted() {
    let own = Own::new("ignored");
    let zip = own.zip(
        "a.zip",
        &[("a.txt", b"neuf"), ("b.txt", b"b"), ("c.txt", b"c")],
    );
    for name in ["a.txt", "b.txt"] {
        fs::write(own.out().join(name), "ancien").unwrap();
    }
    let all = ["a.txt", "b.txt", "c.txt"].map(|n| member(n, false));
    let out = own.answering(&extract(&zip, &all, "", &own.out()), Resolve::Skip);
    assert_eq!((out.skipped, out.failed.len()), (2, 0));
    let whole = Work::Unpack {
        archives: vec![zip.clone()],
        dest: own.dir.join("autre"),
        on_conflict: OnConflict::Skip,
        answers: Vec::new(),
        asked: Vec::new(),
    };
    fs::create_dir_all(own.dir.join("autre")).unwrap();
    assert_eq!(own.run(&whole).skipped, 0);
    // copied from the disk
    let one = own.dir.join("a.txt");
    fs::write(&one, "neuf").unwrap();
    for (rule, answer) in [
        (OnConflict::Ask, Resolve::Skip),
        (OnConflict::Skip, Resolve::Replace),
    ] {
        let copy = Work::Transfer {
            mode: Mode::Copy,
            sources: vec![Source::new(&own.dir, "a.txt", false)],
            dest: own.out(),
            folder: true,
            on_conflict: rule,
            answers: Vec::new(),
            asked: Vec::new(),
            flat: None,
        };
        assert_eq!(own.answering(&copy, answer).skipped, 1);
    }
}

/// An agent's destination that is gone is no new name, and no folder to make; what the person typed
/// is.
#[test]
fn a_folder_gone_is_no_name_for_an_agent() {
    let own = Own::new("gone");
    let zip = own.zip("a.zip", &[("a.txt", b"neuf")]);
    let gone = own.dir.join("Factures");
    let moved = own.dir.join("a.txt");
    fs::write(&moved, "x").unwrap();
    let transfer = |mode| Work::Transfer {
        mode,
        sources: vec![Source::new(&own.dir, "a.txt", false)],
        dest: gone.clone(),
        folder: true,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: None,
    };
    let unpack = Work::Unpack {
        archives: vec![zip.clone()],
        dest: gone.clone(),
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
    };
    let one = extract(&zip, &[member("a.txt", false)], "", &gone);
    let pack = Work::Compress {
        sources: vec![Source::new(&own.dir, "a.txt", false)],
        dest: gone.join("b.zip"),
        format: hold_core::ops::PackFormat::Zip,
        level: Default::default(),
        delete_after: false,
    };
    let (copy, move_) = (transfer(Mode::Copy), transfer(Mode::Move));
    for work in [copy, move_, one.clone(), unpack, pack] {
        let out = own
            .ops
            .run(&work, &OpCtl::answering_as(true, |_| Vec::new()));
        let why = out.fatal.as_deref().unwrap_or_default();
        assert!(why.contains("n'existe plus"), "{work:?}: {out:?}");
        assert!(!gone.exists() && moved.exists() && out.done.is_empty());
    }
    own.run(&one);
    assert_eq!(fs::read_to_string(&gone).unwrap(), "neuf");
    fs::remove_file(&gone).unwrap();
    own.run(&transfer(Mode::Move));
    assert_eq!(fs::read_to_string(&gone).unwrap(), "x");
}

/// Both know the same sentence.
#[test]
fn the_dangerous_name_s_words_are_the_archive_s() {
    let e = hold_archive::ArchiveError::DangerousName;
    assert_eq!(e.to_string(), hold_core::ops::messages::DANGEROUS_NAME);
}

/// A tar of `n` files of 1 MiB, each full of its own letter.
fn tar(own: &Own, n: usize) -> PathBuf {
    let from = own.dir.join("source");
    fs::create_dir(&from).unwrap();
    for i in 0..n {
        fs::write(
            from.join(format!("{i:03}.bin")),
            vec![b'a' + (i % 26) as u8; 1 << 20],
        )
        .unwrap();
    }
    let at = own.dir.join("a.tar");
    let tar = hold_archive::Format::Tar;
    hold_archive::compress(&[from], &at, tar, 0, &mut |_| {}, &|| false).unwrap();
    at
}

/// Every file there is whole, and each is in what can be undone.
fn all_whole(own: &Own, out: &Outcome) -> usize {
    let dir = own.out().join("source");
    let files = fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0);
    for e in fs::read_dir(&dir).into_iter().flatten() {
        let e = e.unwrap();
        let name = e.file_name().into_string().unwrap();
        let i: usize = name.strip_suffix(".bin").expect(&name).parse().unwrap();
        let bytes = fs::read(e.path()).unwrap();
        assert!(bytes.len() == 1 << 20 && bytes.iter().all(|&b| b == b'a' + (i % 26) as u8));
    }
    if files > 0 {
        let [Done::Unpacked { path, made }] = out.done.as_slice() else {
            panic!("{out:?}");
        };
        assert_eq!((path, made.len()), (&dir, files));
    }
    files
}

/// [`midway`], every file then whole.
fn midway(name: &str, then: impl FnOnce(&Path, &OpCtl)) -> (Own, Outcome, usize) {
    let (own, out) = held_midway(name, then);
    let files = all_whole(&own, &out);
    (own, out, files)
}

type ToldOf = Box<dyn FnMut(&Path)>;

std::thread_local! {
    /// Given each file the extraction tells of, on the thread that extracts.
    static TOLD_OF: std::cell::RefCell<Option<ToldOf>> = const { std::cell::RefCell::new(None) };
}

/// A file extracted has its name: told to the test that runs the extraction on this thread.
pub(in crate::windows) fn told_of(at: &Path) {
    TOLD_OF.with_borrow_mut(|told| told.as_mut().map(|told| told(at)));
}

/// Runs the extraction of a tar, and `then` once a few files are whole, the operation held.
///
/// Held from the extracting thread itself, as the third file is told: nothing more is told until
/// `then` is done, so the work cannot end before it, however slow the test's thread is.
fn held_midway(name: &str, then: impl FnOnce(&Path, &OpCtl)) -> (Own, Outcome) {
    let own = Own::new(name);
    let tar = tar(&own, 48);
    set_zone(&tar, ZONE).unwrap();
    let work = extract(&tar, &[member("source", true)], "", &own.out());
    let ctl = OpCtl::answering(|_| Vec::new());
    let (held, holding) = std::sync::mpsc::channel();
    let (go, going) = std::sync::mpsc::channel::<()>();
    let out = std::thread::scope(|s| {
        let run = s.spawn(|| {
            let (paused, mut told) = (ctl.pause_flag(), 0);
            TOLD_OF.set(Some(Box::new(move |_: &Path| {
                told += 1;
                if told == 3 {
                    paused.store(true, Ordering::SeqCst);
                    let _ = held.send(());
                    let _ = going.recv();
                }
            })));
            own.ops.run(&work, &ctl)
        });
        // (no word, the thread gone: it ended before its third file)
        let midway = holding.recv().is_ok();
        assert!(midway, "the third file was never told: {:?}", run.join());
        // (what was being written ends)
        std::thread::sleep(Duration::from_millis(300));
        then(&tar, &ctl);
        ctl.pause_flag().store(false, Ordering::SeqCst);
        let _ = go.send(());
        run.join().unwrap()
    });
    (own, out)
}

/// What the person does in a folder that was extracted is theirs: the undo takes away what the
/// extraction wrote and nobody touched, and says how much stays.
#[test]
fn undo_leaves_what_the_person_did() {
    let own = Own::new("theirs");
    let zip = own.zip(
        "a.zip",
        &[
            ("d/a.txt", b"a"),
            ("d/b.txt", b"b"),
            ("d/parti.txt", b"p"),
            ("d/e/c.txt", b"c"),
            ("d/f/g/h.txt", b"h"),
            ("d/f/i.txt", b"i"),
        ],
    );
    let work = extract(&zip, &[member("d", true)], "", &own.out());
    let out = own.run(&work);
    let d = own.out().join("d");
    // edited (the same size), added, a new folder, renamed, removed
    fs::write(d.join("b.txt"), "B").unwrap();
    fs::write(d.join("e").join("perso.txt"), "perso").unwrap();
    fs::create_dir(d.join("vide")).unwrap();
    fs::rename(d.join("a.txt"), d.join("autre.txt")).unwrap();
    fs::remove_file(d.join("parti.txt")).unwrap();
    let undo = Work::Steps(inverse(&out.done, &out.seen));
    let back = own.run(&undo);
    let theirs = [
        (r"d\", ""),
        (r"d\autre.txt", "a"),
        (r"d\b.txt", "B"),
        (r"d\e\", ""),
        (r"d\e\perso.txt", "perso"),
        (r"d\vide\", ""),
    ];
    has(&own.out(), &theirs);
    assert_eq!((back.changed, &back.failed), (4, &Vec::new()), "{back:?}");
    // (`f` whole, and what was in `e`)
    assert_eq!(back.done.len(), 2, "{back:?}");
    out_of_bin(&back);
    // done again: what stays there is asked about, and comes back with its undo
    let again = own.run(&work);
    let text = |p: &str| fs::read_to_string(d.join(p)).unwrap();
    assert_eq!(
        (text("b.txt"), text(r"f\g\h.txt")),
        ("b".into(), "h".into())
    );
    let back = own.run(&Work::Steps(inverse(&again.done, &again.seen)));
    has(&own.out(), &theirs);
    assert_eq!(back.changed, 0, "{back:?}");
    out_of_bin(&back);
    out_of_bin(&again);
}

/// A folder of another program's under the name of one that was made is not that one.
#[test]
fn undo_leaves_a_folder_that_took_the_name() {
    let own = Own::new("name-taken");
    let zip = own.zip("a.zip", &[("d/a.txt", b"a"), ("d/e/c.txt", b"c")]);
    let out = own.run(&extract(&zip, &[member("d", true)], "", &own.out()));
    let e = own.out().join("d").join("e");
    fs::rename(&e, own.dir.join("ailleurs")).unwrap();
    fs::create_dir(&e).unwrap();
    let back = own.run(&Work::Steps(inverse(&out.done, &out.seen)));
    has(&own.out(), &[(r"d\", ""), (r"d\e\", "")]);
    assert_eq!(back.changed, 1);
    out_of_bin(&back);
}

/// A file edited while the others are still extracted is the person's too.
#[test]
fn undo_leaves_a_file_edited_during_the_extraction() {
    let mut edited = None;
    let (own, out) = held_midway("edited", |tar, _| {
        let dir = tar.parent().unwrap().join("sortie").join("source");
        // (one that has its name: it is whole)
        let named = |p: &PathBuf| p.extension().is_some_and(|e| e == "bin");
        let mut all = fs::read_dir(dir).into_iter().flatten().flatten();
        edited = all.find_map(|e| Some(e.path()).filter(named));
        if let Some(at) = &edited {
            let _ = fs::write(at, "travail");
        }
    });
    let edited = edited.expect("a file, whole");
    assert_eq!(fs::read_to_string(&edited).unwrap(), "travail");
    let back = own.run(&Work::Steps(inverse(&out.done, &out.seen)));
    let left = tree(&own.out().join("source"));
    let name = edited.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(left, [(name, "travail".into())]);
    assert_eq!(back.changed, 1);
    out_of_bin(&back);
}

/// A file a program holds open: the bin says nothing by itself, the file is listed, the others go
/// on.
#[test]
fn a_file_in_use_is_listed_and_the_others_go_on() {
    use std::os::windows::fs::OpenOptionsExt;
    let own = Own::new("in-use");
    let zip = own.zip("a.zip", &[("a.txt", b"neuf"), ("b.txt", b"neuf")]);
    for name in ["a.txt", "b.txt"] {
        fs::write(own.out().join(name), "ancien").unwrap();
    }
    let mut open = fs::OpenOptions::new();
    let held = open.read(true).share_mode(1).open(own.out().join("a.txt"));
    let two = [member("a.txt", false), member("b.txt", false)];
    let out = own.run(&extract(&zip, &two, "", &own.out()));
    drop(held);
    has(&own.out(), &[("a.txt", "ancien"), ("b.txt", "neuf")]);
    out_of_bin(&out);
    let [failure] = out.failed.as_slice() else {
        panic!("{out:?}");
    };
    assert_eq!(failure.name, "a.txt");
    assert!(!failure.message.is_empty() && out.fatal.is_none());
}

/// The mark is given before the name; one that cannot be is said of the file's own name.
#[test]
fn a_mark_that_cannot_be_given_is_said() {
    use super::Follow;
    use hold_archive::Watcher;
    let own = Own::new("unmarked");
    let zip = own.zip("a.zip", &[("a.txt", b"a")]);
    set_zone(&zip, ZONE).unwrap();
    let no = || false;
    let follow = Follow::new(&zip, &no, &no, &|_, _| {});
    let (hidden, at) = (own.out().join(".hold-1.tmp"), own.out().join("a.txt"));
    fs::write(&at, "a").unwrap();
    // (gone: Windows refuses the mark)
    follow.finished(&hidden);
    follow.wrote(&at, &hidden);
    let did = follow.finish();
    assert!(did.unmarked.is_some());
    assert_eq!(did.failed.len(), 1);
    assert_eq!(did.failed[0].name, "a.txt");
    assert!(did.failed[0].message.starts_with("Extrait, mais sans"));
}

/// « Copier quand même » begins, and leaves some room.
#[test]
fn going_on_without_the_room_leaves_some() {
    use super::{KEEP_FREE, Run};
    let own = Own::new("anyway");
    let zip = own.zip("a.zip", &[("a.txt", b"a")]);
    let table = own.ops.tables.table(&zip, &|| false).unwrap();
    let ctl = OpCtl::answering(|_| Vec::new());
    let run = Run::new(&own.ops, &ctl);
    let Ok(room) = run.room(&table, u64::MAX, &own.out()) else {
        panic!("it was accepted");
    };
    assert!(room.anyway && room.keep_free > 0 && room.keep_free <= KEEP_FREE);
    // (a small disk is not refused whole)
    assert_eq!(super::left_anyway(&table, 500 << 20), 50 << 20);
    assert_eq!(super::left_anyway(&table, 500 << 30), KEEP_FREE);
    let Ok(room) = run.room(&table, 1, &own.out()) else {
        panic!("it fits");
    };
    assert!(!room.anyway);
}

/// Windows opens a path past 259 characters by its short name, whose type is cut to three letters:
/// `.exemple` would be run as `.EXE`. The copy's own name is made short, its type whole.
#[test]
fn a_long_name_is_opened_under_a_shorter_one() {
    let own = Own::new("long-name");
    let long = "rapport-annuel-".repeat(14);
    for ext in ["exemple", "htaccess", "txt"] {
        let name = format!("{long}.{ext}");
        let zip = own.zip("a.zip", &[(&name, b"x")]);
        set_zone(&zip, ZONE).unwrap();
        let out = own.run(&open(&zip, &name));
        let copy = out.copy.clone().unwrap_or_else(|| panic!("{out:?}"));
        assert!(copy.as_os_str().len() < 260, "{copy:?}");
        assert_eq!(copy.extension().unwrap(), ext);
        assert!(
            copy.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("rapport-annuel-")
        );
        assert_eq!(zone_of(&copy).as_deref(), Some(ZONE));
        assert!(fs::metadata(&copy).unwrap().permissions().readonly());
        assert_eq!(fs::read(&copy).unwrap(), b"x");
    }
    // a type too long to be kept whole: refused, and nothing stays
    let name = format!("a.{}", "x".repeat(230));
    let zip = own.zip("b.zip", &[(&name, b"x")]);
    let before = fs::read_dir(own.ops.temp.path()).unwrap().count();
    let out = own.run(&open(&zip, &name));
    assert_eq!(out.fatal.as_deref(), Some(super::NAME_TOO_LONG));
    assert!(out.copy.is_none());
    assert_eq!(fs::read_dir(own.ops.temp.path()).unwrap().count(), before);
}

#[test]
fn a_name_is_shortened_before_its_type() {
    use super::shortened;
    let short = |name: &str, most| shortened(name, most);
    assert_eq!(short("a.txt", 5).as_deref(), Some("a.txt"));
    assert_eq!(short("abcdef.txt", 7).as_deref(), Some("abc.txt"));
    // (never in the middle of a letter)
    assert_eq!(short("aéé.txt", 6).as_deref(), Some("a.txt"));
    assert_eq!(short("abc def", 4).as_deref(), Some("abc"));
    for name in ["a.txtx", ".htaccess"] {
        assert_eq!(short(name, 5), None, "{name}");
    }
}

#[test]
fn archive_gone_midway_leaves_no_partial_file() {
    // cut short, as a key pulled out: what follows cannot be read
    let (_own, out, files) = midway("gone", |tar, _| {
        let file = fs::OpenOptions::new().write(true).open(tar);
        let _ = file.and_then(|f| f.set_len(1 << 20));
    });
    assert!(files > 0);
    if files < 48 {
        assert_eq!(out.failed.len(), 1, "it says why: {out:?}");
        assert_eq!(out.fatal, None, "files were extracted: {out:?}");
    }
    // gone before: nothing at all
    let own = Own::new("gone-before");
    let out = own.run(&extract(
        &own.dir.join("a.zip"),
        &[member("a", false)],
        "",
        &own.out(),
    ));
    assert!(out.fatal.is_some() && out.done.is_empty(), "{out:?}");
    has(&own.out(), &[]);
}

#[test]
fn a_cancel_midway_keeps_the_finished_files() {
    let (own, out, files) = midway("cancel", |_, ctl| {
        ctl.cancel_flag().store(true, Ordering::SeqCst);
    });
    assert!(out.cancelled);
    // and all of it can be undone
    let back = own.run(&Work::Steps(inverse(&out.done, &out.seen)));
    assert!(files > 0);
    assert_eq!(back.done.len(), 1, "{back:?}");
    has(&own.out(), &[]);
    out_of_bin(&back);
}

/// What was finished before a pause can be opened meanwhile: its mark does not wait.
#[test]
fn a_pause_leaves_no_file_without_its_mark() {
    // (looked at once the operation is over: a failure in the middle would leave it held)
    let mut whole = Vec::new();
    midway("pause", |tar, _| {
        let dir = tar.parent().unwrap().join("sortie").join("source");
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            // (all but those half written)
            if fs::metadata(e.path()).is_ok_and(|m| m.len() == 1 << 20) {
                whole.push((e.file_name(), zone_of(&e.path())));
            }
        }
    });
    assert!(!whole.is_empty());
    for (name, zone) in whole {
        assert_eq!(zone.as_deref(), Some(ZONE), "{name:?}");
    }
}

#[test]
fn zone_goes_to_every_file() {
    let own = Own::new("zone");
    let zip = own.zip(
        "a.zip",
        &[
            ("a.txt", b"neuf"),
            ("d/b.exe", b"b"),
            ("d/e/c.txt", b"c"),
            ("d/e/..x", b"d"),
        ],
    );
    let zone = b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://exemple.fr/a.zip\r\n";
    set_zone(&zip, zone).unwrap();
    fs::write(own.out().join("a.txt"), "ancien").unwrap();
    let work = extract(
        &zip,
        &[member("a.txt", false), member("d", true)],
        "",
        &own.out(),
    );
    let out = own.run(&work);
    out_of_bin(&out);
    assert!(out.failed.is_empty(), "{out:?}");
    for file in ["a.txt", r"d\b.exe", r"d\e\c.txt", r"d\e\..x"] {
        let at = own.out().join(file);
        assert_eq!(zone_of(&at).as_deref(), Some(&zone[..]), "{file}");
        // the date is the archive's, not the mark's
        let age = fs::metadata(&at)
            .unwrap()
            .modified()
            .unwrap()
            .elapsed()
            .unwrap();
        assert!(age > Duration::from_secs(365 * 24 * 3600), "{file}");
    }
    assert_eq!(zone_of(&own.out().join("d")), None, "a folder has none");
    // the temporary copy too
    let copy = own.run(&open(&zip, "a.txt")).copy.expect("a copy");
    assert_eq!(zone_of(&copy).as_deref(), Some(&zone[..]));
}

#[test]
fn no_zone_stays_without() {
    let own = Own::new("nozone");
    let zip = own.zip("a.zip", &[("a.txt", b"a")]);
    own.run(&extract(&zip, &[member("a.txt", false)], "", &own.out()));
    assert_eq!(zone_of(&own.out().join("a.txt")), None);
    let copy = own.run(&open(&zip, "a.txt")).copy.unwrap();
    assert_eq!(zone_of(&copy), None);
}

#[test]
fn enter_opens_a_read_only_copy() {
    let own = Own::new("open");
    // (a name Windows does not take as it is)
    let zip = own.zip("a.zip", &[("d/mer: bleue?.txt", b"mer"), ("d/b.txt", b"b")]);
    let out = own.run(&open(&zip, "d/mer: bleue?.txt"));
    assert!(out.done.is_empty() && out.fatal.is_none(), "{out:?}");
    let copy = out.copy.expect("a copy");
    assert!(copy.starts_with(own.ops.temp.path()));
    assert_eq!(copy.file_name().unwrap(), "mer_ bleue_.txt");
    assert_eq!(fs::read_to_string(&copy).unwrap(), "mer");
    assert!(fs::metadata(&copy).unwrap().permissions().readonly());
    assert!(fs::OpenOptions::new().write(true).open(&copy).is_err());
    // each in a folder of its own, alone
    let other = own.run(&open(&zip, "d/b.txt")).copy.unwrap();
    assert_ne!(copy.parent(), other.parent());
    assert_eq!(fs::read_dir(copy.parent().unwrap()).unwrap().count(), 1);
    // cancelled: no copy stays
    let ctl = OpCtl::answering(|_| Vec::new());
    ctl.cancel_flag().store(true, Ordering::SeqCst);
    let out = own.ops.run(&open(&zip, "d/b.txt"), &ctl);
    assert!(out.cancelled && out.copy.is_none());
    assert_eq!(fs::read_dir(own.ops.temp.path()).unwrap().count(), 2);
    // with Hold, all go
    own.ops.temp.clear();
    assert!(!copy.exists() && !other.exists());
}

/// Whoever asks: the state looks at the name first, the engine once more, with Windows.
#[test]
fn a_program_is_not_even_extracted() {
    let own = Own::new("program");
    for name in ["a.exe", "a.LNK", "a.iso", "a.pdf.js", "a.exe."] {
        let zip = own.zip("a.zip", &[(name, b"MZ")]);
        let out = own.run(&open(&zip, name));
        assert!(
            out.program && out.copy.is_none() && out.fatal.is_none(),
            "{name}"
        );
        assert!(!own.ops.temp.path().exists(), "{name}");
    }
}

#[test]
fn a_locked_archive_says_so_before_anything() {
    let own = Own::new("locked");
    for (format, name) in [
        (hold_archive::Format::Zip, "a.zip"),
        (hold_archive::Format::SevenZ, "a.7z"),
    ] {
        let source = own.dir.join("a.txt");
        fs::write(&source, "secret").unwrap();
        let options = hold_archive::CompressOptions {
            password: Some("sésame".into()),
            ..Default::default()
        };
        let file = own.dir.join(name);
        hold_archive::compress_with(&[source], &file, format, 1, &options, &mut |_| {}, &|| {
            false
        })
        .unwrap();
        // (a destination that is not there is not made, and nothing is asked)
        let to = own.out().join("neuf");
        let two = [member("a.txt", false)];
        for work in [extract(&file, &two, "", &to), open(&file, "a.txt")] {
            let out = own.run(&work);
            assert_eq!(out.locked, Some(false), "{name}: {out:?}");
            assert!(out.done.is_empty() && out.fatal.is_none() && !to.exists());
        }
        let tables = &own.ops.tables;
        tables
            .unlock(&file, &Password::new("sésame"), &|| false)
            .unwrap();
        let copy = own.run(&open(&file, "a.txt")).copy.expect("a copy");
        assert_eq!(fs::read_to_string(copy).unwrap(), "secret");
        own.run(&extract(&file, &two, "", &own.out()));
        has(&own.out(), &[("a.txt", "secret")]);
        fs::remove_file(own.out().join("a.txt")).unwrap();
    }
}

#[test]
fn lanes_of_archive_and_destination() {
    let own = Own::new("lanes");
    let zip = own.zip("a.zip", &[("a.txt", b"a")]);
    let lanes = |p: &Path| own.ops.lanes(&[p.to_path_buf()]);
    let share = Path::new(r"\\serveur-qui-n-existe-pas\partage");
    let work = extract(&zip, &[member("a.txt", false)], "", share);
    let both = own.ops.lanes(&work.paths());
    assert_eq!(both.disks, lanes(&zip).disks);
    assert!(!both.disks.is_empty() && both.network);
    let work = extract(&zip, &[member("a.txt", false)], "", &own.out());
    assert_eq!(own.ops.lanes(&work.paths()), lanes(&own.out()), "one disk");
}

#[test]
fn long_paths_over_260() {
    let own = Own::new("long");
    let deep = "un-dossier-au-nom-assez-long/".repeat(9);
    let name = format!("{deep}a.txt");
    let zip = own.zip("a.zip", &[(&name, b"neuf")]);
    set_zone(&zip, ZONE).unwrap();
    let top = "un-dossier-au-nom-assez-long";
    let work = extract(&zip, &[member(top, true)], "", &own.out());
    let out = own.run(&work);
    assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
    let at = own.out().join(name.replace('/', "\\"));
    assert!(at.as_os_str().len() > 260);
    assert_eq!(fs::read(verbatim(&at)).unwrap(), b"neuf");
    assert_eq!(zone_of(&at).as_deref(), Some(ZONE));
    // replaced there, through the bin or not
    fs::write(verbatim(&at), "ancien").unwrap();
    let out = own.run(&work);
    out_of_bin(&out);
    assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
    assert_eq!(fs::read(verbatim(&at)).unwrap(), b"neuf");
    // an archive in a long path, and the copy that is opened
    let far = own.dir.join(deep.replace('/', "\\"));
    fs::create_dir_all(verbatim(&far)).unwrap();
    fs::copy(&zip, verbatim(&far).join("b.zip")).unwrap();
    let copy = own.run(&open(&far.join("b.zip"), &name)).copy.unwrap();
    assert_eq!(fs::read(copy).unwrap(), b"neuf");
}

/// Two at once to one place: each file is whole and nothing is lost.
#[test]
fn two_extractions_to_one_place() {
    let own = Arc::new(Own::new("two"));
    let names: Vec<String> = (0..40).map(|i| format!("{i}.txt")).collect();
    let zip = |name: &str, text: &'static [u8]| {
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (&**n, text)).collect();
        own.zip(name, &files)
    };
    let (a, b) = (zip("a.zip", b"un"), zip("b.zip", b"deux"));
    let members: Vec<Member> = names.iter().map(|n| member(n, false)).collect();
    std::thread::scope(|s| {
        for archive in [&a, &b] {
            let (own, members) = (&own, &members);
            s.spawn(move || {
                let work = extract(archive, members, "", &own.out());
                let out = own.answering(&work, Resolve::KeepBoth);
                assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
            });
        }
    });
    let found = tree(&own.out());
    let count = |text: &str| found.iter().filter(|(_, t)| t == text).count();
    assert_eq!((found.len(), count("un"), count("deux")), (80, 40, 40));
}

/// A password that proves wrong once something changed: what changed can be undone, and the
/// password is asked for the next time.
#[test]
fn a_wrong_password_found_late_loses_no_undo() {
    use super::Run;
    let own = Own::new("late");
    let ctl = OpCtl::answering(|_| Vec::new());
    let binned = Done::Binned {
        from: own.out().join("a.txt"),
        bin: PathBuf::from("x"),
    };
    let made = own.out().join("neuf");
    for partly in [true, false] {
        let inside = PathBuf::from("dedans");
        fs::create_dir_all(made.join(&inside)).unwrap();
        let stamp = super::stamp_of(&made).unwrap();
        let mut done = vec![Done::Unpacked {
            path: made.clone(),
            made: [(inside, stamp)].into(),
        }];
        if partly {
            done.push(binned.clone());
        }
        let mut run = Run::new(&own.ops, &ctl);
        run.out.done.clone_from(&done);
        let wrong = Err(hold_archive::ArchiveError::PasswordWrong);
        run.settle(&own.dir.join("a.zip"), wrong, partly);
        if partly {
            assert_eq!((run.out.done, run.out.locked), (done, None));
            assert_eq!(run.out.failed.len(), 1);
        } else {
            assert_eq!((run.out.done, run.out.locked), (Vec::new(), Some(true)));
            assert!(!made.exists(), "the folder just made goes");
        }
    }
}

/// Where the bin takes nothing, the old file waits beside its place: it goes only once the new one
/// has that place, and comes back otherwise.
#[test]
fn an_old_file_set_aside_goes_last_or_comes_back() {
    use super::{Replaced, beside};
    let own = Own::new("aside");
    let set_aside = |name: &str| {
        let (old, aside) = (own.out().join(name), beside(&own.out().join(name), "old"));
        fs::write(&aside, name).unwrap();
        let mut may = fs::metadata(&aside).unwrap().permissions();
        may.set_readonly(true);
        fs::set_permissions(&aside, may).unwrap();
        (old, aside)
    };
    let mut r = Replaced {
        aside: vec![set_aside("a.txt"), set_aside("b.txt"), set_aside("c.txt")],
        ..super::Replaced::default()
    };
    // a: replaced. b: the new one took another name. c: someone took the place meanwhile
    fs::write(own.out().join("a.txt"), "neuf").unwrap();
    r.took(&own.out().join("a.txt"));
    fs::write(own.out().join("b (2).txt"), "neuf").unwrap();
    r.took(&own.out().join("b (2).txt"));
    fs::write(own.out().join("c.txt"), "autre").unwrap();
    let kept = name_of_aside(&r, "c.txt");
    let failed = r.give_back();
    let found = tree(&own.out());
    let want = [
        (kept.as_str(), "c.txt"),
        ("a.txt", "neuf"),
        ("b (2).txt", "neuf"),
        ("b.txt", "b.txt"),
        ("c.txt", "autre"),
    ];
    assert_eq!(found.len(), want.len(), "{found:?}");
    for (name, text) in want {
        assert!(
            found.contains(&(name.into(), text.into())),
            "{name} {found:?}"
        );
    }
    assert_eq!(failed.len(), 1);
    assert!(
        failed[0].message.contains(&kept),
        "it says where: {failed:?}"
    );
}

fn name_of_aside(r: &super::Replaced, name: &str) -> String {
    let (_, aside) = r.aside.iter().find(|(old, _)| old.ends_with(name)).unwrap();
    aside.file_name().unwrap().to_string_lossy().into_owned()
}

/// Undone together, files tell each what they told one by one. Not always in the same order: one
/// Windows will not rename into the bin, twice (an antivirus reading a file just written), goes
/// through the shell's engine, after the others.
#[test]
fn files_undone_together_are_each_told() {
    let own = Own::new("together");
    let names: Vec<String> = (0..7).map(|i| format!("{i}.txt")).collect();
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (&**n, &b"neuf"[..])).collect();
    let zip = own.zip("a.zip", &files);
    let members: Vec<Member> = names.iter().map(|n| member(n, false)).collect();
    let at = |name: &str| own.out().join(name);
    fs::write(at("3.txt"), "ancien").unwrap();
    let out = own.run(&extract(&zip, &members, "", &own.out()));
    fs::write(at("1.txt"), "edit").unwrap();
    fs::remove_file(at("5.txt")).unwrap();
    let steps = inverse(&out.done, &out.seen);
    let back = own.run(&Work::Steps(steps.clone()));
    has(&own.out(), &[("1.txt", "edit"), ("3.txt", "ancien")]);
    assert_eq!((back.changed, &back.failed), (2, &Vec::new()));
    let mut told: Vec<&Path> = (back.done.iter())
        .map(|d| match d {
            Done::Binned { from, .. } => from.as_path(),
            Done::Restored { to, .. } => to.as_path(),
            d => panic!("{d:?}"),
        })
        .collect();
    // (the steps, without the two that changed)
    let mut want: Vec<&Path> = (steps.iter())
        .map(|s| match s {
            Step::Recycle(p, _) => p.as_path(),
            Step::Restore { to, .. } => to.as_path(),
            s => panic!("{s:?}"),
        })
        .filter(|p| !p.ends_with("1.txt") && !p.ends_with("5.txt"))
        .collect();
    told.sort();
    want.sort();
    assert_eq!(told, want);
    out_of_bin(&back);
    out_of_bin(&out);
}

/// The undo of « Nouveau dossier », and of the folder a copy made, leaves what the person put there
/// since, and says so; the folders alone, however deep, go.
#[test]
fn a_new_folder_with_something_in_it_since_stays() {
    let own = Own::new("new-folder");
    let deep = own.out().join(r"a\b\c");
    let make = Work::NewFolder { path: deep.clone() };
    let undo = |out: &Outcome| own.run(&Work::Steps(inverse(&out.done, &out.seen)));

    let back = undo(&own.run(&make));
    out_of_bin(&back);
    assert_eq!(
        (back.done.len(), back.changed, &back.failed),
        (1, 0, &Vec::new())
    );
    has(&own.out(), &[]);

    let made = own.run(&make);
    fs::write(deep.join("seul.txt"), "the only copy").unwrap();
    let back = undo(&made);
    out_of_bin(&back);
    assert_eq!(
        (back.done.len(), back.changed, &back.failed),
        (0, 1, &Vec::new())
    );
    assert_eq!(fs::read(deep.join("seul.txt")).unwrap(), b"the only copy");
    fs::remove_dir_all(own.out().join("a")).unwrap();

    // a copy to a folder that is not there: the copy goes, then the folders, but for what is new
    let from = own.dir.join("x.txt");
    fs::write(&from, "x").unwrap();
    let copy = Work::Transfer {
        mode: Mode::Copy,
        sources: vec![Source {
            path: from,
            name: "x.txt".into(),
            is_dir: false,
        }],
        dest: PathBuf::from(format!("{}\\", deep.display())),
        folder: false,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: None,
    };
    let back = undo(&own.run(&copy));
    out_of_bin(&back);
    assert_eq!((back.done.len(), back.changed), (2, 0));
    has(&own.out(), &[]);
    let made = own.run(&copy);
    fs::write(deep.join("seul.txt"), "the only copy").unwrap();
    let back = undo(&made);
    out_of_bin(&back);
    assert_eq!((back.done.len(), back.changed), (1, 1));
    assert_eq!(fs::read(deep.join("seul.txt")).unwrap(), b"the only copy");
    assert!(!deep.join("x.txt").exists());
}

/// F8 on a file gone since the question is an error, named, as for any item not done; what is
/// there goes.
#[test]
fn f8_names_a_file_that_is_gone() {
    let own = Own::new("f8-gone");
    let source = |name: &str| Source {
        path: own.out().join(name),
        name: name.into(),
        is_dir: false,
    };
    fs::write(own.out().join("là.txt"), "x").unwrap();
    let sources = vec![source("là.txt"), source("parti.txt")];
    let out = own.run(&Work::Recycle { sources });
    out_of_bin(&out);
    has(&own.out(), &[]);
    assert_eq!((out.done.len(), out.changed), (1, 0), "{out:?}");
    let said = out.fatal.is_some() || out.failed.iter().any(|f| f.name == "parti.txt");
    assert!(said, "{out:?}");
}

/// The undo of `n` files, in a folder that was there, then in one the extraction made, with a file
/// of the person's: `meanwhile` is given each progress told, and the folder. With each undo, the
/// files left.
fn undone_with(
    name: &str,
    n: usize,
    meanwhile: fn(&Progress, &Path),
) -> [(Outcome, Vec<String>); 2] {
    let own = Own::new(name);
    let names: Vec<String> = (0..n).map(|i| format!("d/{i:04}.txt")).collect();
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (&**n, &b"Hold"[..])).collect();
    let zip = own.zip("a.zip", &files);
    let d = own.out().join("d");
    let undo = |made: bool| {
        if !made {
            fs::create_dir(&d).unwrap();
        }
        let out = own.run(&extract(&zip, &[member("d", true)], "", &own.out()));
        fs::write(d.join("perso.txt"), "perso").unwrap();
        let undo = Work::Steps(inverse(&out.done, &out.seen));
        let ctl = OpCtl::answering(|_| Vec::new());
        let at = d.clone();
        ctl.watch(move |p| meanwhile(p, &at));
        let back = own.ops.run(&undo, &ctl);
        out_of_bin(&back);
        assert_eq!(back.failed, []);
        let left = fs::read_dir(&d).unwrap().flatten();
        let left = left.map(|e| e.file_name().into_string().unwrap()).collect();
        fs::remove_dir_all(&d).unwrap();
        (back, left)
    };
    [undo(false), undo(true)]
}

/// That, in [`undone_with`]'s two undos, the person's edit came when at most `most` files were
/// gone, nothing edited went, and every file is either gone or left and told.
///
/// A file Windows will not rename into the bin at its turn (held open: an antivirus reads a file
/// just written) is tried again after the others, edited by then: it stays too. So the files gone
/// when the bar tells `most` may be fewer than `most`.
fn edited_ones_stayed(ends: &[(Outcome, Vec<String>); 2], most: usize) {
    for ((back, left), (all, own)) in ends.iter().zip([(12, 0), (13, 1)]) {
        let (done, changed) = (back.done.len(), back.changed as usize);
        assert!(done <= most, "{back:?}");
        assert_eq!(done + changed, all, "{back:?}");
        // (« perso.txt » is left too, and counted in a folder the extraction made)
        assert_eq!(left.len(), changed + 1 - own, "{back:?} {left:?}");
    }
}

/// A file the person edits while its group goes to the bin stays, and is told.
#[test]
fn a_file_edited_while_its_group_goes_stays() {
    let ends = undone_with("edited-group", 12, |p, d| {
        // (two have had their turn, the ten others wait)
        if p.items == 2 {
            for e in fs::read_dir(d).unwrap().flatten() {
                fs::write(e.path(), "the person's").unwrap();
            }
        }
    });
    edited_ones_stayed(&ends, 2);
}

/// The files held open without delete sharing, as an antivirus holds a file it reads.
static HELD: std::sync::Mutex<Vec<fs::File>> = std::sync::Mutex::new(Vec::new());

/// A file Windows will not rename into the bin at its turn, for it is held open, is tried again
/// after the others: edited by then, it stays, and is told.
#[test]
fn a_file_held_at_its_turn_then_edited_stays() {
    use std::os::windows::fs::OpenOptionsExt;
    const SHARE_READ_WRITE: u32 = 1 | 2;
    let ends = undone_with("held-group", 12, |p, d| {
        // (one has had its turn; the next one's comes while all are held)
        if p.items == 1 {
            let mut open = fs::OpenOptions::new();
            open.read(true).share_mode(SHARE_READ_WRITE);
            let held = (fs::read_dir(d).unwrap().flatten()).map(|e| open.open(e.path()).unwrap());
            HELD.lock().unwrap().extend(held);
        }
        if p.items == 2 {
            HELD.lock().unwrap().clear();
            for e in fs::read_dir(d).unwrap().flatten() {
                fs::write(e.path(), "the person's").unwrap();
            }
        }
    });
    edited_ones_stayed(&ends, 1);
}

/// The bar of an undo of several groups fills once.
#[test]
fn the_progress_of_an_undo_is_of_the_whole() {
    static TOLD: std::sync::Mutex<Vec<(u64, u64)>> = std::sync::Mutex::new(Vec::new());
    undone_with("whole", 1_100, |p, _| {
        if !p.planning {
            TOLD.lock().unwrap().push((p.items, p.total_items));
        }
    });
    let told = std::mem::take(&mut *TOLD.lock().unwrap());
    // (the second undo starts from nothing again)
    let second = told.iter().rposition(|t| t.0 == 0).unwrap();
    let start = told[..second].iter().rposition(|t| t.0 > 0).unwrap() + 1;
    for one in [&told[..start], &told[start..]] {
        assert!(one.is_sorted_by_key(|t| t.0), "{one:?}");
        assert!(
            one.iter().all(|t| t.1 == one[0].1 && t.1 >= 1_100),
            "{one:?}"
        );
        assert_eq!(one.last().unwrap().0, one[0].1);
        assert!(one.iter().any(|t| (400..700).contains(&t.0)));
    }
}

/// The undo of 2,000 files extracted beside one of the person's: in a folder that was there, then
/// in one the extraction made.
#[test]
#[ignore = "a measure"]
fn measure_undo_beside_a_file() {
    let own = Own::new("measure-undo");
    let names: Vec<String> = (0..2_000).map(|i| format!("d/{i:04}.txt")).collect();
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (&**n, &b"Hold"[..])).collect();
    let zip = own.zip("a.zip", &files);
    for made in [false, true] {
        let d = own.out().join("d");
        if !made {
            fs::create_dir(&d).unwrap();
        }
        let out = own.run(&extract(&zip, &[member("d", true)], "", &own.out()));
        fs::write(d.join("perso.txt"), "perso").unwrap();
        let undo = Work::Steps(inverse(&out.done, &out.seen));
        let start = Instant::now();
        let back = own.run(&undo);
        let took = start.elapsed();
        println!(
            "made: {made}: {} ms, {} gone",
            took.as_millis(),
            back.done.len()
        );
        out_of_bin(&back);
        has(&own.out(), &[(r"d\", ""), (r"d\perso.txt", "perso")]);
        fs::remove_dir_all(&d).unwrap();
    }
}

/// The two measures of lot 4 about archives, three runs each. Everything is made in the test's
/// own folder of `%TEMP%` (about 2 GB at most, 5 GB asked free) and removed with it.
#[test]
#[ignore = "a measure, in release"]
fn measure_entering_and_extracting() {
    let own = Own::new("measure");
    let (free, _) = hold_win::drives::space_of(&own.dir).unwrap();
    assert!(free > 5 << 30, "5 GB free are needed, {free} bytes are");

    let names: Vec<String> = (0..10_000).map(|i| format!("fichier-{i:05}.txt")).collect();
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"Hold"[..])).collect();
    let many = own.zip("dix-mille.zip", &files);
    for run in 1..=3 {
        // (new tables each time: nothing is kept from the run before)
        let dirs = ArchiveDirs::new(Arc::new(WinDirs), Tables::new());
        let mut rows = 0;
        let start = Instant::now();
        let listed = dirs.list(&many, 1000, &|| false, &mut |batch| rows += batch.len());
        let took = start.elapsed();
        assert_eq!((listed, rows), (Ok(10_000), 10_000));
        println!("enter, run {run}: {} ms", took.as_millis());
    }

    // 100 files of 10 MiB, each half noise and half one repeated sentence, deflated
    let source = own.dir.join("un-giga");
    fs::create_dir(&source).unwrap();
    let sentence = b"Hold lists, copies and opens archives. ";
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut bytes = vec![0u8; 10 << 20];
    for file in 0..100 {
        for (i, chunk) in bytes.chunks_mut(4096).enumerate() {
            for (j, b) in chunk.iter_mut().enumerate() {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                *b = match i % 2 {
                    0 => (seed >> 32) as u8,
                    _ => sentence[j % sentence.len()],
                };
            }
        }
        fs::write(source.join(format!("part-{file:03}.bin")), &bytes).unwrap();
    }
    let big = own.dir.join("un-giga.zip");
    hold_archive::compress(
        std::slice::from_ref(&source),
        &big,
        hold_archive::Format::Zip,
        6,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    fs::remove_dir_all(verbatim(&source)).unwrap();
    println!("zip of 1 GiB: {} bytes", fs::metadata(&big).unwrap().len());
    for run in 1..=3 {
        let work = extract(&big, &[member("un-giga", true)], "", &own.out());
        let start = Instant::now();
        let out = own.run(&work);
        let took = start.elapsed();
        assert_eq!((&out.fatal, &out.failed), (&None, &Vec::new()));
        println!("extract, run {run}: {} ms", took.as_millis());
        let written: Vec<u64> = fs::read_dir(own.out().join("un-giga"))
            .unwrap()
            .map(|e| e.unwrap().metadata().unwrap().len())
            .collect();
        assert_eq!(
            (written.len(), written.iter().sum::<u64>()),
            (100, 100 * (10 << 20))
        );
        fs::remove_dir_all(verbatim(&own.out())).unwrap();
        fs::create_dir(own.out()).unwrap();
    }
}
