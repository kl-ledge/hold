//! Extraction: what is written and where, what is refused, and what a pause, a cancel or a
//! damaged archive leaves.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use super::samples::*;
use super::*;
use crate::{Extract, Stats, Table, Taken, Watcher, clashes, extract};

/// Notes all it is told; replaced files go to `bin`.
struct Told {
    log: Mutex<Vec<(&'static str, PathBuf)>>,
    bin: PathBuf,
    checks: AtomicUsize,
    /// The check that cancels, and the one that pauses.
    cancel_at: usize,
    pause_at: usize,
    paused: (Mutex<bool>, Condvar),
    held: AtomicBool,
    refuse: Option<&'static str>,
    progress: Mutex<Vec<(u64, u64)>>,
}

impl Told {
    fn new(out: &Path) -> Told {
        let bin = out.join("bin");
        fs::create_dir_all(&bin).unwrap();
        Told {
            log: Mutex::default(),
            bin,
            checks: AtomicUsize::new(0),
            cancel_at: usize::MAX,
            pause_at: usize::MAX,
            paused: Default::default(),
            held: AtomicBool::new(false),
            refuse: None,
            progress: Mutex::default(),
        }
    }

    /// The paths told as `what`, from `dest`, `/`-separated.
    fn all(&self, what: &str, dest: &Path) -> Vec<String> {
        let log = self.log.lock().unwrap();
        log.iter()
            .filter(|(w, _)| *w == what)
            .map(|(_, p)| slashed(p.strip_prefix(dest).unwrap()))
            .collect()
    }

    fn resume(&self) {
        *self.paused.0.lock().unwrap() = false;
        self.paused.1.notify_all();
    }
}

impl Watcher for Told {
    fn check(&self) -> Result<()> {
        let n = self.checks.fetch_add(1, Ordering::SeqCst) + 1;
        if n == self.pause_at {
            *self.paused.0.lock().unwrap() = true;
            self.held.store(true, Ordering::SeqCst);
        }
        let mut paused = self.paused.0.lock().unwrap();
        while *paused {
            paused = self.paused.1.wait(paused).unwrap();
        }
        match n >= self.cancel_at {
            true => Err(ArchiveError::Cancelled),
            false => Ok(()),
        }
    }
    fn progress(&self, done: u64, total: u64) {
        self.progress.lock().unwrap().push((done, total));
    }
    fn replacing(&self, old: &Path) -> std::io::Result<()> {
        let name = old.file_name().unwrap();
        if self.refuse.is_some_and(|r| name == r) {
            return Err(std::io::Error::from_raw_os_error(if cfg!(windows) {
                5
            } else {
                13
            }));
        }
        self.log.lock().unwrap().push(("replacing", old.into()));
        fs::rename(old, self.bin.join(name))
    }
    fn wrote(&self, path: &Path, _: &Path) {
        assert!(fs::symlink_metadata(path).is_ok(), "{path:?} is there");
        self.log.lock().unwrap().push(("wrote", path.into()));
    }
}

fn slashed(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// One extraction, by default of everything into `dest`.
struct Run<'a> {
    file: &'a Path,
    only: Vec<String>,
    strip: &'a str,
    dest: &'a Path,
    taken: HashMap<PathBuf, Taken>,
    keep_free: u64,
    anyway: bool,
    /// Changes the table that was read.
    lie: &'a dyn Fn(&mut Table),
}

impl<'a> Run<'a> {
    fn new(file: &'a Path, dest: &'a Path) -> Self {
        Run {
            file,
            only: Vec::new(),
            strip: "",
            dest,
            taken: HashMap::new(),
            keep_free: 0,
            anyway: false,
            lie: &|_| {},
        }
    }

    fn only(mut self, strip: &'a str, only: &[&str]) -> Self {
        (self.strip, self.only) = (strip, only.iter().map(|s| s.to_string()).collect());
        self
    }

    fn go(&self, w: &Told) -> Result<Stats> {
        let mut table = Table::read(self.file, None, &|| false)?;
        (self.lie)(&mut table);
        extract(&self.extract(), &table, w)
    }

    fn extract(&self) -> Extract<'_> {
        Extract {
            file: self.file,
            only: &self.only,
            strip: self.strip,
            dest: self.dest,
            taken: &self.taken,
            password: None,
            keep_free: self.keep_free,
            anyway: self.anyway,
        }
    }
}

/// What is under `d`: files as `name=content`, folders as `name/`.
fn shown(d: &Path) -> Vec<String> {
    let mut all: Vec<String> = tree(d)
        .into_iter()
        .map(|(p, data)| match data {
            Some(data) => format!("{p}={}", String::from_utf8_lossy(&data)),
            None => p,
        })
        .collect();
    all.sort();
    all
}

#[test]
fn extracts_from_a_subfolder() {
    let out = tmp("subfolder");
    let items: [Item; 5] = [
        ("photos/a.jpg", b"a"),
        ("photos/2024/b.jpg", b"b"),
        ("photos/vide/", b""),
        ("photos2/c.jpg", b"c"),
        ("d.txt", b"d"),
    ];
    for name in SEVERAL {
        let arch = archive(&out.join(name), &items);
        let into = |n: &str| out.join(format!("{name}-{n}"));

        let (dest, w) = (into("one"), Told::new(&out));
        let run = Run::new(&arch, &dest).only("photos", &["photos/a.jpg"]);
        assert_eq!(run.go(&w).unwrap().files, 1, "{name}");
        assert_eq!(shown(&dest), ["a.jpg=a"], "{name}");

        // a folder and a file, from the folder shown
        let (dest, w) = (into("some"), Told::new(&out));
        let run = Run::new(&arch, &dest).only("photos", &["photos/2024", "photos/vide"]);
        assert_eq!(run.go(&w).unwrap().files, 1, "{name}");
        assert_eq!(shown(&dest), ["2024/", "2024/b.jpg=b", "vide/"], "{name}");

        // nothing chosen: all of the folder shown
        let (dest, w) = (into("all"), Told::new(&out));
        let run = Run::new(&arch, &dest).only("photos", &[]);
        assert_eq!(run.go(&w).unwrap().files, 2, "{name}");
        assert_eq!(
            shown(&dest),
            ["2024/", "2024/b.jpg=b", "a.jpg=a", "vide/"],
            "{name}"
        );

        // a file twice, by itself and by its folder
        let (dest, w) = (into("twice"), Told::new(&out));
        let run = Run::new(&arch, &dest).only("", &["photos2/c.jpg", "photos2"]);
        assert_eq!(run.go(&w).unwrap().files, 1, "{name}");
        assert_eq!(shown(&dest), ["photos2/", "photos2/c.jpg=c"], "{name}");

        // a name the archive does not hold
        let run = Run::new(&arch, &dest).only("", &["photos/non"]);
        assert!(
            matches!(run.go(&Told::new(&out)), Err(ArchiveError::Io(_))),
            "{name}"
        );
    }
    let _ = fs::remove_dir_all(&out);
}

/// Each file finished and the highest folder made, folders before what they hold.
#[test]
fn what_was_written_is_told_in_order() {
    let out = tmp("wrote");
    let items: [Item; 3] = [("a/b/c.txt", b"1"), ("a/d.txt", b"2"), ("e/", b"")];
    for name in SEVERAL {
        let arch = archive(&out.join(name), &items);
        // the destination is made too
        let (dest, w) = (out.join(format!("{name}-new/sub")), Told::new(&out));
        let st = Run::new(&arch, &dest).go(&w).unwrap();
        assert_eq!((st.files, st.bytes), (2, 2), "{name}");
        let mut told = w.all("wrote", &out);
        assert_eq!(told.remove(0), format!("{name}-new"), "{name}");
        told.sort();
        let at = |p: &str| format!("{name}-new/sub/{p}");
        assert_eq!(told, [at("a/b/c.txt"), at("a/d.txt")], "{name}");
        let (done, total) = *w.progress.lock().unwrap().last().unwrap();
        assert!(done == total && total > 0, "{name}: {done} of {total}");

        // `a` is there: `b` is the highest one made
        let (dest, w) = (out.join(format!("{name}-there")), Told::new(&out));
        fs::create_dir_all(dest.join("a")).unwrap();
        Run::new(&arch, &dest).go(&w).unwrap();
        let told = w.all("wrote", &dest);
        let at = |p: &str| told.iter().position(|t| t == p);
        assert!(
            at("a/b") < at("a/b/c.txt") && at("a/b").is_some(),
            "{told:?}"
        );
        assert_eq!(told.len(), 4, "{name}: {told:?}");
    }
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn dangerous_name_is_hidden_and_refuses_the_extraction() {
    let out = tmp("dangerous");
    for bad in [
        "../x",
        "/x",
        r"C:\x",
        "C:/x",
        r"\\nas\part\x",
        r"..\x",
        "ok/../../x",
        r"ok\..\..\x",
        ".. /x",
        "ok/..",
    ] {
        // (an iso cannot hold such a name)
        for name in &SEVERAL[..8] {
            let arch = archive(&out.join(name), &[("ok/a.txt", b"a"), (bad, b"bad")]);
            let t = Table::read(&arch, None, &|| false).unwrap();
            assert_eq!(t.counts(), (1, 1), "{name}: {bad}");
            assert_eq!(t.children("").unwrap().len(), 1, "{name}: {bad}");
            let dest = out.join("into/here");
            let w = Told::new(&out);
            let e = Run::new(&arch, &dest).go(&w).unwrap_err();
            assert_eq!(e, ArchiveError::DangerousName, "{name}: {bad}");
            assert!(!out.join("into").exists(), "{name}: {bad}: nothing written");
            assert!(w.log.lock().unwrap().is_empty());
        }
    }
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn selection_without_it_still_extracts() {
    let out = tmp("dangerous-aside");
    let items: [Item; 3] = [
        ("ok/a.txt", b"a"),
        ("../x", b"bad"),
        ("mal/../../y", b"bad"),
    ];
    for name in &SEVERAL[..8] {
        let arch = archive(&out.join(name), &items);
        let dest = out.join(format!("{name}-d"));
        let run = Run::new(&arch, &dest).only("", &["ok"]);
        assert_eq!(run.go(&Told::new(&out)).unwrap().files, 1, "{name}");
        assert_eq!(shown(&dest), ["ok/", "ok/a.txt=a"], "{name}");
        // the folder shown is `mal`: one of its members is dangerous
        let run = Run::new(&arch, &dest).only("mal", &[]);
        let e = run.go(&Told::new(&out)).unwrap_err();
        assert_eq!(e, ArchiveError::DangerousName, "{name}");
    }
    assert!(!out.join("x").exists() && !out.join("y").exists());
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn link_in_the_destination_is_not_followed() {
    let out = tmp("dest-link");
    let items: [Item; 3] = [("sub/x", b"1"), ("sub/deep/y", b"2"), ("sub/", b"")];
    for name in SEVERAL {
        let arch = archive(&out.join(name), &items);
        let (dest, outside) = (out.join(format!("{name}-d")), out.join("outside"));
        fs::create_dir_all(&dest).unwrap();
        fs::create_dir_all(&outside).unwrap();
        assert!(junction(&dest.join("sub"), &outside), "the link is made");
        fs::write(outside.join("x"), b"theirs").unwrap();
        let mut run = Run::new(&arch, &dest);
        let table = Table::read(&arch, None, &|| false).unwrap();
        assert!(clashes(&run.extract(), &table).is_empty(), "{name}");
        // (also when asked to replace)
        run.taken.insert(dest.join("sub/x"), Taken::Replace);
        run.go(&Told::new(&out)).unwrap();
        assert_eq!(shown(&outside), ["x=theirs"], "{name}");
        assert_eq!(shown(&dest.join("sub (2)")), ["deep/", "deep/y=2", "x=1"]);
        fs::remove_file(outside.join("x")).unwrap();
    }
    let _ = fs::remove_dir_all(&out);
}

/// A tar with links of both kinds, a member behind one, and a zip and a rar with a link.
#[test]
fn links_in_the_archive_are_skipped_and_counted() {
    let out = tmp("arch-links");
    let link = |tb: &mut tar::Builder<Vec<u8>>, name: &str, kind, to: &str| {
        let mut h = tar_header(name, kind, 0);
        h.set_link_name(to).unwrap();
        h.set_cksum();
        tb.append(&h, &b""[..]).unwrap();
    };
    let mut tb = tar::Builder::new(Vec::new());
    tb.append(&tar_header("d/a", tar::EntryType::Regular, 1), &b"a"[..])
        .unwrap();
    link(&mut tb, "d/sym", tar::EntryType::Symlink, "/etc");
    link(&mut tb, "d/hard", tar::EntryType::Link, "d/a");
    link(&mut tb, "Other", tar::EntryType::Symlink, "d");
    let safe = tb.get_ref().clone();
    tb.append(
        &tar_header("other/x", tar::EntryType::Regular, 1),
        &b"x"[..],
    )
    .unwrap();
    let through = tb.into_inner().unwrap();

    let arch = out.join("l.tar");
    fs::write(&arch, [safe, vec![0; 1024]].concat()).unwrap();
    let t = Table::read(&arch, None, &|| false).unwrap();
    assert_eq!(t.counts(), (1, 1), "links do not show");
    let st = Run::new(&arch, &out.join("all")).go(&Told::new(&out));
    let st = st.unwrap();
    assert_eq!((st.files, st.skipped_links), (1, 3));
    assert_eq!(st.links_named, ["d/sym", "d/hard", "Other"]);
    let tested = crate::check(&arch, None, &Told::new(&out)).unwrap();
    assert_eq!((tested.files, tested.unread), (1, 3), "a test says them");
    let (some, dest) = (Told::new(&out), out.join("some"));
    let st = Run::new(&arch, &dest).only("", &["d"]).go(&some);
    assert_eq!(st.map(|s| (s.files, s.skipped_links)), Ok((1, 2)));
    assert_eq!(shown(&out.join("all")), ["d/", "d/a=a"]);

    // `other` is a link: what is behind it is a dangerous name
    fs::write(&arch, through).unwrap();
    let e = Run::new(&arch, &out.join("t")).go(&Told::new(&out));
    assert_eq!(e.err(), Some(ArchiveError::DangerousName));
    assert!(!out.join("t").exists());

    let mut zw = zip::ZipWriter::new(File::create(out.join("l.zip")).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    zw.start_file("a", o).unwrap();
    zw.write_all(b"a").unwrap();
    zw.add_symlink("s", "/etc/passwd", o).unwrap();
    zw.finish().unwrap();
    let link = rar::fixture::Item::Link("s", "/etc");
    let rar = rar::fixture::volume(&[rar_item("a", b"a"), link], 0, false);
    fs::write(out.join("l.rar"), rar).unwrap();
    for name in ["l.zip", "l.rar"] {
        let dest = out.join(format!("{name}-d"));
        let st = Run::new(&out.join(name), &dest).go(&Told::new(&out));
        assert_eq!(st.map(|s| (s.files, s.skipped_links)), Ok((1, 1)), "{name}");
        assert_eq!(shown(&dest), ["a=a"], "{name}");
    }
    let _ = fs::remove_dir_all(&out);
}

/// A member bigger than its table says: the extraction stops, and the member leaves nothing.
#[test]
fn lying_size_stops() {
    let out = tmp("lying");
    let big = noise(3, 600_000);
    let items: [Item; 2] = [("a", b"first"), ("b", &big)];
    for name in SEVERAL {
        let arch = archive(&out.join(name), &items);
        for said in [0, 10, 599_999] {
            let dest = out.join(format!("{name}-{said}"));
            let lie = |t: &mut Table| t.say_size("b", said);
            let mut run = Run::new(&arch, &dest);
            run.lie = &lie;
            let e = run.go(&Told::new(&out)).unwrap_err();
            assert_eq!(e, ArchiveError::TooBig, "{name}, {said}");
            assert!(!dest.join("b").exists(), "{name}, {said}");
        }
    }

    // archives that lie themselves. A zip:
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    zw.start_file("b", o).unwrap();
    zw.write_all(&vec![0; 600_000]).unwrap();
    let mut bytes = zw.finish().unwrap().into_inner();
    let real = 600_000u32.to_le_bytes();
    while let Some(at) = bytes.windows(4).position(|w| w == real) {
        bytes[at..at + 4].copy_from_slice(&10u32.to_le_bytes());
    }
    fs::write(out.join("l.zip"), bytes).unwrap();
    // a rar whose file is stored, longer than its size
    let lying = rar::fixture::Item::Lying("b", &big, 10);
    let rar = rar::fixture::volume(&[lying], 0, false);
    fs::write(out.join("l.rar"), rar).unwrap();
    for name in ["l.zip", "l.rar"] {
        let dest = out.join(format!("{name}-d"));
        let e = Run::new(&out.join(name), &dest).go(&Told::new(&out));
        assert_eq!(e.err(), Some(ArchiveError::TooBig), "{name}");
        assert!(!dest.join("b").exists(), "{name}");
    }
    // a sparse tar member that says 10 bytes and unfolds to a terabyte
    let mut h = tar_header("b", tar::EntryType::GNUSparse, 0);
    let g = h.as_gnu_mut().unwrap();
    g.sparse[0].offset[..12].copy_from_slice(b"77777777777\0");
    g.sparse[0].numbytes[..12].copy_from_slice(b"00000000000\0");
    g.realsize[..12].copy_from_slice(b"00000000012\0");
    h.set_cksum();
    fs::write(
        out.join("l.tar"),
        [h.as_bytes().to_vec(), vec![0; 1024]].concat(),
    )
    .unwrap();
    let dest = out.join("tar-d");
    assert!(
        Run::new(&out.join("l.tar"), &dest)
            .go(&Told::new(&out))
            .is_err()
    );
    assert!(!dest.join("b").exists());
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn gz_stops_before_filling_the_disk() {
    let out = tmp("full");
    let free = crate::disk::free_bytes(&out).expect("the free space is known");
    // (much more than the room given, which other programs change meanwhile)
    let zeros = vec![0u8; 256 << 20];
    let part = free.saturating_sub(16 << 20);
    for (name, size, keep) in [
        ("a.txt.gz", 256 << 20, part),
        ("a.txt.gz", 1000, u64::MAX),
        ("a.txt.xz", 1000, u64::MAX),
        ("a.txt.zst", 1000, u64::MAX),
        ("a.txt.bz2", 1000, u64::MAX),
    ] {
        let arch = archive(&out.join(name), &[("a.txt", &zeros[..size])]);
        let (dest, w) = (out.join("d"), Told::new(&out));
        let mut run = Run::new(&arch, &dest);
        run.keep_free = keep;
        let e = run.go(&w).unwrap_err();
        assert!(matches!(e, ArchiveError::Io(_)), "{name}: {e:?}");
        assert!(is_empty(&dest), "{name}");
        fs::remove_dir_all(&dest).unwrap();
    }
    // the others say their size: nothing is begun when it cannot fit
    let arch = archive(&out.join("a.zip"), &[("a", b"0123456789")]);
    let dest = out.join("z");
    let mut run = Run::new(&arch, &dest);
    let lie = |t: &mut Table| t.say_size("a", u64::MAX / 2);
    run.lie = &lie;
    let e = run.go(&Told::new(&out)).unwrap_err();
    assert!(matches!(e, ArchiveError::Io(_)), "{e:?}");
    assert!(!dest.exists());
    let _ = fs::remove_dir_all(&out);
}

/// An archive whose files say they do not fit is begun when the person wants it all the same, and
/// stops where the room to leave begins.
#[test]
fn one_that_does_not_fit_is_begun_when_asked() {
    let out = tmp("anyway");
    let data = noise(3, 400_000);
    // (in a tar, a file that is not as it says ends all)
    for name in ["a.zip", "a.7z"] {
        let items: [Item; 3] = [("a", b"0123456789"), ("b", b"b"), ("c", &data)];
        let arch = archive(&out.join(name), &items);
        let lie = |t: &mut Table| t.say_size("c", u64::MAX / 2);
        let go = |dest: &Path, keep, anyway| {
            let mut run = Run::new(&arch, dest);
            (run.keep_free, run.anyway, run.lie) = (keep, anyway, &lie);
            run.go(&Told::new(&out))
        };
        let dest = out.join(format!("{name}-refused"));
        assert!(go(&dest, 0, false).is_err() && !dest.exists(), "{name}");
        let dest = out.join(format!("{name}-d"));
        let ended = go(&dest, 0, true);
        let got = fs::read(dest.join("a")).ok();
        assert_eq!(
            got.as_deref(),
            Some(&b"0123456789"[..]),
            "{name}: {ended:?}"
        );
        // no room to leave so much: not a byte is written
        let dest = out.join(format!("{name}-full"));
        let e = go(&dest, u64::MAX, true).unwrap_err();
        assert!(matches!(e, ArchiveError::Io(_)), "{name}: {e:?}");
        assert!(!dest.exists() || is_empty(&dest), "{name}");
    }
    let _ = fs::remove_dir_all(&out);
}

/// A file is told whole before it has its name, whichever thread wrote it, so that what it must
/// have is on it before anyone can open it.
#[test]
fn a_file_is_finished_before_it_has_its_name() {
    #[derive(Default)]
    struct Named {
        finished: Mutex<HashMap<PathBuf, usize>>,
        wrote: Mutex<Vec<(PathBuf, PathBuf)>>,
        made: Mutex<Vec<PathBuf>>,
    }
    impl Watcher for Named {
        fn check(&self) -> Result<()> {
            Ok(())
        }
        fn progress(&self, _: u64, _: u64) {}
        fn replacing(&self, old: &Path) -> std::io::Result<()> {
            fs::remove_file(old)
        }
        fn finished(&self, at: &Path) {
            let whole = fs::read(at).unwrap().len();
            self.finished.lock().unwrap().insert(at.into(), whole);
        }
        fn made(&self, dir: &Path) {
            self.made.lock().unwrap().push(dir.into());
        }
        fn wrote(&self, at: &Path, was: &Path) {
            self.wrote.lock().unwrap().push((at.into(), was.into()));
        }
    }
    let out = tmp("finished");
    let big = noise(4, 1_500_000);
    for name in SEVERAL.iter().chain(&ONE) {
        let one = ONE.contains(name);
        let all: [Item; 4] = [("a", b"aa"), ("d/b", b"bbb"), ("d/e/c", b"c"), ("g", &big)];
        let items = if one { &all[3..] } else { &all[..] };
        let arch = archive(&out.join(name), items);
        let dest = out.join(format!("{name}-d"));
        for again in [false, true] {
            let mut run = Run::new(&arch, &dest);
            if again {
                // (each file in the place of the first ones)
                let there = tree(&dest).into_iter().filter(|(_, data)| data.is_some());
                run.taken = there.map(|(p, _)| (dest.join(p), Taken::Replace)).collect();
            }
            let table = Table::read(&arch, None, &|| false).unwrap();
            let w = Named::default();
            let stats = extract(&run.extract(), &table, &w).unwrap();
            assert_eq!(
                (stats.files, stats.renamed),
                (items.len() as u64, 0),
                "{name}"
            );
            let mut finished = w.finished.into_inner().unwrap();
            for (at, was) in w.wrote.into_inner().unwrap() {
                if fs::metadata(&at).unwrap().is_dir() {
                    assert_eq!(at, was);
                    continue;
                }
                assert_ne!(at, was, "{name}");
                assert_eq!(at.parent(), was.parent(), "{name}");
                let whole = finished.remove(&was).expect("finished first");
                assert_eq!(whole, fs::read(&at).unwrap().len(), "{name}");
                assert!(!was.exists());
            }
            assert!(finished.is_empty(), "{name}");
            // every folder made is told
            let mut made = w.made.into_inner().unwrap();
            made.sort();
            let folders: &[&str] = match (again, one) {
                (true, _) => &[],
                (_, true) => &[""],
                _ => &["", "d", "d/e"],
            };
            let folders: Vec<PathBuf> = folders
                .iter()
                .map(|f| {
                    if f.is_empty() {
                        dest.clone()
                    } else {
                        dest.join(f)
                    }
                })
                .collect();
            assert_eq!(made, folders, "{name}");
        }
    }
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn truncated_archive_is_an_error_for_every_format() {
    let out = tmp("truncated");
    let data = [5, 6, 7].map(|seed| noise(seed, 90_000));
    let items: [Item; 3] = [("a", &data[0]), ("b", &data[1]), ("c", &data[2])];
    for name in SEVERAL.iter().chain(&ONE) {
        let whole = fs::read(archive(&out.join(name), &items)).unwrap();
        for part in [2, 3, 5, 7] {
            let cut = out.join(format!("{part}-{name}"));
            fs::write(&cut, &whole[..whole.len() * part / 8]).unwrap();
            let dest = out.join("d");
            let w = Told::new(&out);
            let said = match Run::new(&cut, &dest).go(&w) {
                // (an image ends in empty sectors: without them nothing is missing)
                Ok(st) => !st.failed.is_empty() || (*name == "x.iso" && st.files == 3),
                Err(e) => matches!(e, ArchiveError::Damaged(_)),
            };
            assert!(said, "{name}, {part}/8 of {}", whole.len());
            // what is there is whole, and was told
            let mut there: Vec<String> = Vec::new();
            for (p, got) in if dest.exists() { tree(&dest) } else { vec![] } {
                let of = ["a", "b", "c"].iter().position(|n| *n == p).unwrap_or(0);
                assert!(got.unwrap() == data[of], "{name}, {part}/8: {p}");
                there.push(p);
            }
            let mut told = w.all("wrote", &out);
            told.retain(|p| p != "d");
            told.sort();
            there.sort();
            let there: Vec<_> = there.iter().map(|p| format!("d/{p}")).collect();
            assert_eq!(told, there, "{name}, {part}/8");
            let _ = fs::remove_dir_all(&dest);
        }
    }
    let _ = fs::remove_dir_all(&out);
}

/// One damaged member does not keep the others from coming out.
#[test]
fn the_others_come_out_when_one_is_damaged() {
    let out = tmp("one-bad");
    let bad = noise(9, 9000);
    let mut items: Vec<(String, Vec<u8>)> = (0..40)
        .map(|i| (format!("d/f{i:02}"), noise(i, 500)))
        .collect();
    for i in [0, 11, 39] {
        items[i].1 = [bad.clone(), vec![i as u8; 50]].concat();
    }
    let items: Vec<Item> = items.iter().map(|(n, d)| (n.as_str(), &d[..])).collect();
    for name in ["x.zip", "x.7z", "x.rar"] {
        let arch = archive(&out.join(name), &items);
        let mut bytes = fs::read(&arch).unwrap();
        for i in [0u8, 11, 39] {
            let at = find(&bytes, &[&bad[8990..], &[i; 50][..]].concat());
            bytes[at] ^= 1;
        }
        fs::write(&arch, bytes).unwrap();
        let (dest, w) = (out.join(format!("{name}-d")), Told::new(&out));
        let st = Run::new(&arch, &dest).go(&w).unwrap();
        let mut failed: Vec<_> = st.failed.iter().map(|f| f.name.as_str()).collect();
        failed.sort_unstable();
        assert_eq!(failed, ["d/f00", "d/f11", "d/f39"], "{name}");
        assert_eq!(st.files, 37, "{name}");
        assert_eq!(fs::read_dir(dest.join("d")).unwrap().count(), 37, "{name}");
        assert_eq!(w.all("wrote", &dest).len(), 38, "{name}: and the folder");
    }
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn case_twins_both_survive() {
    let out = tmp("twins-out");
    let items: [Item; 5] = [
        ("d/a.txt", b"1"),
        ("d/A.txt", b"2"),
        ("d/a.txt", b"3"),
        // (one name once the characters Windows refuses are gone)
        ("d/b?.txt", b"4"),
        ("d/b*.txt", b"5"),
    ];
    for name in ["x.tar", "x.tar.gz", "x.7z", "x.rar"] {
        let arch = archive(&out.join(name), &items);
        let dest = out.join(format!("{name}-d"));
        let run = Run::new(&arch, &dest);
        assert_eq!(run.go(&Told::new(&out)).unwrap().files, 5, "{name}");
        let want = |second: &str| {
            let mut all = vec![
                "d/".to_string(),
                format!("d/A (2).txt={}", 2),
                "d/a (3).txt=3".into(),
                "d/a.txt=1".into(),
                "d/b_ (2).txt=5".into(),
                format!("d/b_.txt={second}"),
            ];
            all.sort();
            all
        };
        assert_eq!(shown(&dest), want("4"), "{name}");
        // replacing the first replaces no other member's file
        fs::remove_dir_all(&dest).unwrap();
        fs::create_dir_all(dest.join("d")).unwrap();
        fs::write(dest.join("d/a.txt"), b"old").unwrap();
        fs::write(dest.join("d/b_.txt"), b"old").unwrap();
        let mut run = Run::new(&arch, &dest);
        let table = Table::read(&arch, None, &|| false).unwrap();
        let found = clashes(&run.extract(), &table);
        assert_eq!(found.len(), 2, "{name}: {found:?}");
        for c in found {
            run.taken.insert(c.there, Taken::Replace);
        }
        run.go(&Told::new(&out)).unwrap();
        assert_eq!(shown(&dest), want("4"), "{name}");
    }
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn forbidden_characters_become_underscores() {
    let out = tmp("forbidden");
    let items: [Item; 6] = [
        ("w<h>a:t?/q|r*.txt", b"1"),
        ("CON", b"2"),
        ("d/nul.txt", b"3"),
        ("point.", b"4"),
        ("espace ", b"5"),
        ("a:b", b"6"),
    ];
    for name in ["x.zip", "x.7z", "x.rar", "x.tar"] {
        let arch = archive(&out.join(name), &items);
        let dest = out.join(format!("{name}-d"));
        Run::new(&arch, &dest).go(&Told::new(&out)).unwrap();
        let mut want = [
            "CON_=2",
            "a_b=6",
            "d/",
            "d/nul_.txt=3",
            "espace_=5",
            "point_=4",
            "w_h_a_t_/",
            "w_h_a_t_/q_r_.txt=1",
        ];
        want.sort_unstable();
        assert_eq!(shown(&dest), want, "{name}");
    }
    let _ = fs::remove_dir_all(&out);
}

/// Cancelled at any moment: what is there is whole and was told, nothing else is left.
#[test]
fn cancel_leaves_no_partial_file() {
    let out = tmp("cancel-any");
    let data: Vec<Vec<u8>> = (0..12).map(|i| noise(i, 300_000)).collect();
    let names: Vec<String> = (0..12).map(|i| format!("d/f{i}")).collect();
    let items: Vec<Item> = names
        .iter()
        .zip(&data)
        .map(|(n, d)| (&**n, &d[..]))
        .collect();
    let solid: Vec<_> = names.iter().cloned().zip(data.iter().cloned()).collect();
    let mut files = vec![solid_7z(&out, &solid)];
    files.extend(SEVERAL.iter().map(|n| archive(&out.join(n), &items)));
    for file in files {
        for at in [1, 2, 5, 9, 17, 30] {
            let dest = out.join("into");
            // one file is there, to be replaced
            fs::create_dir_all(dest.join("d")).unwrap();
            fs::write(dest.join("d/f3"), b"old").unwrap();
            let mut w = Told::new(&out);
            w.cancel_at = at;
            let mut run = Run::new(&file, &dest);
            run.taken.insert(dest.join("d/f3"), Taken::Replace);
            let what = format!("{file:?}, check {at}");
            assert_eq!(run.go(&w).err(), Some(ArchiveError::Cancelled), "{what}");
            let mut told = w.all("wrote", &dest);
            told.sort();
            let mut there = Vec::new();
            for (p, got) in tree(&dest).into_iter().skip(1) {
                if got.as_deref() == Some(b"old") {
                    assert_eq!(p, "d/f3", "{what}");
                    continue;
                }
                let i = names.iter().position(|n| *n == p);
                assert!(got.unwrap() == data[i.expect(&what)], "{what}: {p}");
                there.push(p);
            }
            there.sort();
            assert_eq!(told, there, "{what}");
            fs::remove_dir_all(&dest).unwrap();
        }
    }
    let _ = fs::remove_dir_all(&out);
}

/// Bytes under `d`.
fn weight(d: &Path) -> u64 {
    let mut sum = 0;
    for e in fs::read_dir(d).into_iter().flatten().flatten() {
        // (asked of the file: Windows' folder listing is late on a file being written)
        let m = fs::metadata(e.path()).unwrap();
        sum += if m.is_dir() {
            weight(&e.path())
        } else {
            m.len()
        };
    }
    sum
}

#[test]
fn pause_stops_every_thread() {
    let out = tmp("pause");
    let data: Vec<Vec<u8>> = (0..10).map(|i| noise(i, 1_000_000)).collect();
    let names: Vec<String> = (0..10).map(|i| format!("f{i}")).collect();
    let items: Vec<Item> = names
        .iter()
        .zip(&data)
        .map(|(n, d)| (&**n, &d[..]))
        .collect();
    let solid: Vec<_> = names.iter().cloned().zip(data.iter().cloned()).collect();
    let mut files = vec![solid_7z(&out, &solid)];
    for name in ["x.zip", "x.7z", "x.rar", "x.tar", "x.tar.zst", "x.iso"] {
        files.push(archive(&out.join(name), &items));
    }
    files.push(archive(&out.join("a.txt.gz"), &[("a.txt", &data.concat())]));
    for file in files {
        let dest = out.join("into");
        let mut w = Told::new(&out);
        w.pause_at = 20;
        std::thread::scope(|s| {
            let run = s.spawn(|| Run::new(&file, &dest).go(&w));
            while !w.held.load(Ordering::SeqCst) {
                assert!(!run.is_finished(), "{file:?}: paused before the end");
                std::thread::sleep(Duration::from_millis(2));
            }
            // (each thread ends the piece it is on)
            std::thread::sleep(Duration::from_millis(150));
            let (then, told) = (weight(&dest), w.log.lock().unwrap().len());
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(weight(&dest), then, "{file:?}");
            assert_eq!(w.log.lock().unwrap().len(), told, "{file:?}");
            assert!(then < 10_000_000, "{file:?}: all was written already");
            w.resume();
            let st = run.join().unwrap().unwrap();
            assert_eq!((st.bytes, st.failed.len()), (10_000_000, 0), "{file:?}");
        });
        fs::remove_dir_all(&dest).unwrap();
    }
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn replaced_file_is_handed_over_first() {
    let out = tmp("replace");
    let items: [Item; 4] = [
        ("a", b"new a"),
        ("b", b"new b"),
        ("c", b"new c"),
        ("e", b"new e"),
    ];
    for name in SEVERAL {
        let arch = archive(&out.join(name), &items);
        let dest = out.join(format!("{name}-d"));
        fs::create_dir_all(&dest).unwrap();
        for f in ["a", "b", "c", "e"] {
            fs::write(dest.join(f), format!("old {f}")).unwrap();
        }
        let mut run = Run::new(&arch, &dest);
        let table = Table::read(&arch, None, &|| false).unwrap();
        let found = clashes(&run.extract(), &table);
        let mut seen: Vec<_> = found.iter().map(|c| (&*c.name, c.size)).collect();
        seen.sort_unstable();
        assert_eq!(seen, [("a", 5), ("b", 5), ("c", 5), ("e", 5)], "{name}");
        for (f, answer) in [
            ("a", Taken::Replace),
            ("b", Taken::Replace),
            ("c", Taken::Skip),
        ] {
            run.taken.insert(dest.join(f), answer);
        }
        // `b` cannot be moved away
        let mut w = Told::new(&out);
        w.refuse = Some("b");
        let st = run.go(&w).unwrap();
        assert_eq!((st.files, st.renamed), (2, 1), "{name}");
        assert_eq!(st.failed.len(), 1, "{name}");
        assert_eq!(st.failed[0].name, "b", "{name}");
        assert_eq!(
            shown(&dest),
            ["a=new a", "b=old b", "c=old c", "e (2)=new e", "e=old e"],
            "{name}"
        );
        assert_eq!(fs::read(w.bin.join("a")).unwrap(), b"old a", "{name}");
        let log = w.log.lock().unwrap();
        let at = |what, f: &str| log.iter().position(|l| *l == (what, dest.join(f)));
        assert!(at("replacing", "a").unwrap() < at("wrote", "a").unwrap());
        assert_eq!(log.len(), 3, "{name}: {log:?}");
    }
    let _ = fs::remove_dir_all(&out);
}

/// A name taken by an item of the other kind: neither is touched.
#[test]
fn a_file_and_a_folder_of_one_name_both_stay() {
    let out = tmp("kinds");
    let items: [Item; 2] = [("sub/x", b"1"), ("f", b"2")];
    for name in SEVERAL {
        let arch = archive(&out.join(name), &items);
        let dest = out.join(format!("{name}-d"));
        fs::create_dir_all(dest.join("f")).unwrap();
        fs::write(dest.join("sub"), b"a file").unwrap();
        let mut run = Run::new(&arch, &dest);
        for f in ["f", "sub", "sub/x"] {
            run.taken.insert(dest.join(f), Taken::Replace);
        }
        run.go(&Told::new(&out)).unwrap();
        assert_eq!(
            shown(&dest),
            ["f (2)=2", "f/", "sub (2)/", "sub (2)/x=1", "sub=a file"],
            "{name}"
        );
    }
    let _ = fs::remove_dir_all(&out);
}

/// What one member cannot be written for is said, and the others are.
#[test]
fn a_name_the_system_refuses_is_listed() {
    let out = tmp("refused");
    let long = "n".repeat(300);
    for name in ["x.zip", "x.7z", "x.rar", "x.tar.gz"] {
        let bytes = [("a", &b"1"[..]), ("z", b"3")];
        let arch = out.join(name);
        // (a name that long is no plain tar name: the builder writes its own header for it)
        if name == "x.tar.gz" {
            let mut tb = tar::Builder::new(Vec::new());
            for (n, d) in [("a", b"1"), (&*long, b"2"), ("z", b"3")] {
                let mut h = tar_header("", tar::EntryType::Regular, 1);
                tb.append_data(&mut h, n, &d[..]).unwrap();
            }
            fs::write(&arch, gz(&tb.into_inner().unwrap())).unwrap();
        } else {
            archive(&arch, &[bytes[0], (&long, b"2"), bytes[1]]);
        }
        let dest = out.join(format!("{name}-d"));
        let st = Run::new(&arch, &dest).go(&Told::new(&out)).unwrap();
        assert_eq!((st.files, st.failed.len()), (2, 1), "{name}");
        assert_eq!(st.failed[0].name, long, "{name}");
        assert_eq!(shown(&dest), ["a=1", "z=3"], "{name}");
    }
    let _ = fs::remove_dir_all(&out);
}

/// An archive changed since its table was read is not extracted by that table.
#[test]
fn a_changed_archive_is_refused() {
    let out = tmp("changed");
    let arch = archive(&out.join("x.zip"), &[("a", b"1")]);
    let table = Table::read(&arch, None, &|| false).unwrap();
    archive(&arch, &[("../b", b"22")]);
    let (dest, w) = (out.join("d"), Told::new(&out));
    let e = extract(&Run::new(&arch, &dest).extract(), &table, &w).unwrap_err();
    assert!(
        matches!(&e, ArchiveError::Io(t) if t.contains("x.zip")),
        "{e:?}"
    );
    assert!(!dest.exists());
    let _ = fs::remove_dir_all(&out);
}

/// A decoder that panics is a damaged archive, on whichever thread; nothing half-written stays.
#[test]
fn a_panic_is_a_damaged_archive() {
    struct Bomb(AtomicUsize, std::thread::ThreadId);
    impl Watcher for Bomb {
        fn check(&self) -> Result<()> {
            // (on the decoding threads only: those the tests' own thread is not)
            if std::thread::current().id() != self.1 && self.0.fetch_add(1, Ordering::SeqCst) > 6 {
                panic!("as a decoder would");
            }
            Ok(())
        }
        fn progress(&self, _: u64, _: u64) {}
        fn replacing(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn wrote(&self, _: &Path, _: &Path) {}
    }
    let out = tmp("panic");
    let data = noise(2, 2_000_000);
    let items: [Item; 3] = [("a", &data), ("b", &data), ("c", &data)];
    for name in SEVERAL {
        let arch = archive(&out.join(name), &items);
        let table = Table::read(&arch, None, &|| false).unwrap();
        let dest = out.join(format!("{name}-d"));
        let bomb = Bomb(AtomicUsize::new(0), std::thread::current().id());
        let e = extract(&Run::new(&arch, &dest).extract(), &table, &bomb);
        assert_eq!(e.err(), Some(ArchiveError::Damaged(None)), "{name}");
        for (p, got) in tree(&dest) {
            assert!(got.unwrap() == data, "{name}: {p} is whole");
        }
    }
    let _ = fs::remove_dir_all(&out);
}

/// A file to be replaced is there until the new one is whole; then also when it is read-only.
#[test]
fn a_damaged_member_does_not_replace_the_file() {
    let out = tmp("replace-damaged");
    let data = noise(4, 200_000);
    let (arch, dest) = (out.join("x.zip"), out.join("d"));
    let good = zip(&[("a.txt", &data)], None);
    let mut bad = good.clone();
    bad[100_000] ^= 1;
    fs::write(&arch, bad).unwrap();
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("a.txt"), b"old").unwrap();
    let mut ro = fs::metadata(dest.join("a.txt")).unwrap().permissions();
    ro.set_readonly(true);
    fs::set_permissions(dest.join("a.txt"), ro).unwrap();
    let mut run = Run::new(&arch, &dest);
    run.taken.insert(dest.join("a.txt"), Taken::Replace);
    let w = Told::new(&out);
    assert_eq!(run.go(&w).unwrap().failed.len(), 1);
    assert_eq!(shown(&dest), ["a.txt=old"]);
    assert!(w.log.lock().unwrap().is_empty());
    fs::write(&arch, good).unwrap();
    assert_eq!(run.go(&w).unwrap().files, 1);
    assert!(fs::read(dest.join("a.txt")).unwrap() == data);
    // another name, and one that would leave the folder
    for (name, there) in [("b?.txt", "b_.txt"), ("../c.txt", "a (2).txt")] {
        run.taken.insert(dest.join("a.txt"), Taken::As(name.into()));
        assert_eq!(run.go(&w).unwrap().files, 1);
        assert!(fs::read(dest.join(there)).unwrap() == data, "{name}");
    }
    assert!(!out.join("c.txt").exists());
    let _ = fs::remove_dir_all(&out);
}

/// ZipCrypto lets 1 wrong password in 256 through: it is wrong all the same, not a damaged
/// archive; and one damaged file beside good ones is no wrong password.
#[test]
fn a_wrong_password_that_passes_the_first_check_is_still_wrong() {
    use zip::unstable::write::FileOptionsExt;
    let out = tmp("zipcrypto");
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .with_deprecated_encryption(b"juste")
        .unwrap();
    for i in 0..3 {
        zw.start_file(format!("f{i}"), o).unwrap();
        zw.write_all(&noise(i, 5000)).unwrap();
    }
    let mut bytes = zw.finish().unwrap().into_inner();
    let arch = out.join("x.zip");
    fs::write(&arch, &bytes).unwrap();
    let table = Table::read(&arch, None, &|| false).unwrap();
    let dest = out.join("d");
    let with = |password: &str| {
        let password = crate::Secret::new(password);
        let run = Run::new(&arch, &dest);
        let mut x = run.extract();
        x.password = Some(&password);
        extract(&x, &table, &Told::new(&out))
    };
    // (let through by one member only: one that two let through, 1 in 65536, is taken for the right
    // one, and the archive for damaged)
    let passes = |p: &String| {
        let mut za = zip::ZipArchive::new(File::open(&arch).unwrap()).unwrap();
        let taken = (0..3).filter(|&i| za.by_index_decrypt(i, p.as_bytes()).is_ok());
        taken.count() == 1
    };
    let wrong = (0..).map(|i| format!("faux{i}")).find(passes).unwrap();
    assert!(crate::check_password(&arch, &crate::Secret::new(wrong.as_str())).is_ok());
    assert_eq!(with(&wrong).err(), Some(ArchiveError::PasswordWrong));
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);

    let end = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    bytes[end - 100] ^= 1;
    let changed = fs::metadata(&arch).unwrap().modified().unwrap();
    fs::write(&arch, &bytes).unwrap();
    let f = File::options().write(true).open(&arch).unwrap();
    f.set_modified(changed).unwrap();
    drop(f);
    let st = with("juste").unwrap();
    assert_eq!((st.files, &*st.failed[0].name), (2, "f2"));
    let _ = fs::remove_dir_all(&out);
}
