//! What a new archive never does: touch what is there, hold itself, or keep silent about what it
//! left out.

use super::samples::noise;
use super::table_tests::Quiet;
use super::*;
use crate::pack::{AT, Moment};
use crate::{Failure, check, folder_name};

const ALL: [Format; 5] = [
    Format::Zip,
    Format::SevenZ,
    Format::Tar,
    Format::TarGz,
    Format::TarZst,
];

fn pack(sources: &[PathBuf], to: &Path, format: Format) -> Result<crate::CompressStats> {
    compress(sources, to, format, 1, &mut |_| {}, &|| false)
}

/// `at` cannot be read while this is held.
struct Locked(
    #[cfg(windows)]
    #[allow(dead_code)]
    File,
    #[cfg(unix)] PathBuf,
);

#[cfg(windows)]
fn lock(at: &Path) -> Locked {
    use std::os::windows::fs::OpenOptionsExt;
    let mut open = File::options();
    Locked(open.read(true).share_mode(0).open(at).unwrap())
}

#[cfg(unix)]
fn lock(at: &Path) -> Locked {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(at, fs::Permissions::from_mode(0o0)).unwrap();
    Locked(at.to_path_buf())
}

#[cfg(unix)]
impl Drop for Locked {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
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

/// What is in `dir` in the end: an antivirus keeps a file of its own there (`X.ZIP.tmp`) for a few
/// milliseconds.
fn ends_with(dir: &Path, want: &[&str]) {
    for _ in 0..100 {
        if names(dir) == want {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(names(dir), want);
}

fn held(archive: &Path) -> Vec<String> {
    let mut all: Vec<String> = list(archive).unwrap().into_iter().map(|e| e.path).collect();
    all.sort();
    all
}

#[test]
fn a_file_that_cannot_be_read_is_listed_and_the_rest_is_packed() {
    let out = tmp("unreadable");
    let from = out.join("d");
    fs::create_dir(&from).unwrap();
    // (one that zip packs in memory, one that it reads as it writes)
    fs::write(from.join("a.txt"), "a").unwrap();
    fs::write(from.join("b.bin"), vec![7; 200_000]).unwrap();
    fs::write(from.join("c.txt"), "c").unwrap();
    fs::write(from.join("z.bin"), vec![8; 200_000]).unwrap();
    for format in ALL {
        for locked in ["a.txt", "b.bin"] {
            let held_open = lock(&from.join(locked));
            let to = out.join(format!("x.{}", format.extension()));
            let made = pack(std::slice::from_ref(&from), &to, format).unwrap();
            drop(held_open);
            let [Failure { name, message }] = made.failed.as_slice() else {
                panic!("{format:?}: {:?}", made.failed);
            };
            assert_eq!(*name, format!("d/{locked}"));
            assert!(!message.is_empty() && !message.contains("d/"), "{message}");
            assert_eq!(made.files, 3, "{format:?}");
            let want: Vec<String> = ["a.txt", "b.bin", "c.txt", "z.bin"]
                .iter()
                .filter(|n| **n != locked)
                .map(|n| format!("d/{n}"))
                .collect();
            assert_eq!(held(&to)[1..], want, "{format:?}");
            let done = extract(&to, &out.join("back"), &mut |_| {}, &|| false).unwrap();
            assert_eq!(done.files, 3);
            assert_eq!(
                fs::read(out.join("back/d/z.bin")).unwrap(),
                vec![8; 200_000]
            );
            fs::remove_dir_all(out.join("back")).unwrap();
            fs::remove_file(&to).unwrap();
        }
    }
    let _ = fs::remove_dir_all(&out);
}

/// One that opens and then does not read (a database's lock, a bad sector): the archive is begun
/// again without it.
#[cfg(windows)]
#[test]
fn a_file_that_opens_and_does_not_read_is_left_out() {
    let out = tmp("does-not-read");
    let from = out.join("d");
    fs::create_dir(&from).unwrap();
    for name in ["a.bin", "b.bin", "c.bin", "d.txt"] {
        fs::write(from.join(name), vec![name.as_bytes()[0]; 200_000]).unwrap();
    }
    let held_locked = ["b.bin", "c.bin"].map(|name| {
        let file = File::options().write(true).open(from.join(name)).unwrap();
        file.lock().unwrap();
        file
    });
    for format in ALL {
        let to = out.join(format!("x.{}", format.extension()));
        let made = pack(std::slice::from_ref(&from), &to, format).unwrap();
        let mut left: Vec<&str> = made.failed.iter().map(|f| f.name.as_str()).collect();
        left.sort_unstable();
        assert_eq!(left, ["d/b.bin", "d/c.bin"], "{format:?}");
        assert_eq!(made.files, 2);
        assert_eq!(held(&to), ["d", "d/a.bin", "d/d.txt"]);
        extract(&to, &out.join("back"), &mut |_| {}, &|| false).unwrap();
        let text = fs::read(out.join("back/d/d.txt")).unwrap();
        assert!(text == vec![b'd'; 200_000], "{format:?}");
        fs::remove_dir_all(out.join("back")).unwrap();
        fs::remove_file(&to).unwrap();
        ends_with(&out, &["d"]);
    }
    drop(held_locked);
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn an_archive_of_nothing_readable_is_not_made() {
    let out = tmp("nothing");
    let from = out.join("a.txt");
    fs::write(&from, "a").unwrap();
    for format in ALL {
        let held_open = lock(&from);
        let sources = [from.clone(), out.join("gone.txt")];
        let e = pack(&sources, &out.join("sub").join("x.zip"), format).unwrap_err();
        drop(held_open);
        let ArchiveError::NothingPacked(failed) = e else {
            panic!("{e:?}");
        };
        let left: Vec<&str> = failed.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(left.len(), 2, "{failed:?}");
        assert!(left.contains(&"a.txt") && left.contains(&"gone.txt"));
        assert!(
            !out.join("sub").exists(),
            "{format:?}: nor the folder for it"
        );
    }
    let _ = fs::remove_dir_all(&out);
}

/// A download under way is `x.zip.part` too: what the archive is written into is never a file that
/// is there.
#[test]
fn a_file_of_the_name_and_part_is_left_alone() {
    let out = tmp("own-part");
    fs::write(out.join("a.txt"), "a").unwrap();
    fs::write(out.join("x.zip.part"), "mine").unwrap();
    for format in ALL {
        let made = pack(&[out.join("a.txt")], &out.join("x.zip"), format).unwrap();
        fs::remove_file(made.path).unwrap();
        ends_with(&out, &["a.txt", "x.zip.part"]);
    }
    assert_eq!(fs::read(out.join("x.zip.part")).unwrap(), b"mine");
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn an_archive_made_in_its_source_holds_neither_itself_nor_what_it_is_written_into() {
    let out = tmp("in-source");
    let from = out.join("d");
    fs::create_dir(&from).unwrap();
    fs::write(from.join("a.txt"), "a").unwrap();
    // (an older one, which is a file like another)
    fs::write(from.join("x.zip"), "old").unwrap();
    for format in ALL {
        let mut seen = false;
        let made = compress(
            std::slice::from_ref(&from),
            &from.join("x.zip"),
            format,
            1,
            &mut |_| seen |= names(&from).iter().any(|n| n.starts_with(".hold-")),
            &|| false,
        )
        .unwrap();
        assert!(seen, "written under another name first");
        assert_eq!(made.path, from.join("x (2).zip"));
        let there = from.join("x (2).bin");
        fs::rename(&made.path, &there).unwrap();
        // (read by its content's kind, whatever its name)
        let copy = out.join(format!("x.{}", format.extension()));
        fs::rename(&there, &copy).unwrap();
        assert_eq!(held(&copy), ["d", "d/a.txt", "d/x.zip"], "{format:?}");
        ends_with(&from, &["a.txt", "x.zip"]);
    }
    assert_eq!(fs::read(from.join("x.zip")).unwrap(), b"old");
    let _ = fs::remove_dir_all(&out);
}

/// A link to a folder `to` at `at`: a junction on Windows, which asks for no right.
fn link(to: &Path, at: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).unwrap();
    #[cfg(windows)]
    {
        let mut mklink = std::process::Command::new("cmd");
        let done = mklink.args(["/c", "mklink", "/J"]).arg(at).arg(to).output();
        assert!(done.unwrap().status.success());
    }
}

#[test]
fn links_are_left_out_and_counted() {
    let out = tmp("links");
    let (from, other) = (out.join("d"), out.join("other"));
    fs::create_dir_all(from.join("e")).unwrap();
    fs::create_dir(&other).unwrap();
    fs::write(other.join("far.txt"), "far").unwrap();
    fs::write(from.join("a.txt"), "a").unwrap();
    link(&other, &from.join("e").join("in"));
    link(&other, &out.join("top"));
    // (one that goes round for ever)
    link(&from, &from.join("round"));
    for format in ALL {
        let to = out.join(format!("x.{}", format.extension()));
        let made = pack(&[from.clone(), out.join("top")], &to, format).unwrap();
        assert_eq!((made.skipped_links, &made.failed), (3, &Vec::new()));
        let mut named = made.links_named;
        named.sort_unstable();
        assert_eq!(named, ["d/e/in", "d/round", "top"]);
        assert_eq!(held(&to), ["d", "d/a.txt", "d/e"], "{format:?}");
        let e = pack(&[out.join("top")], &out.join("y.zip"), format).unwrap_err();
        assert_eq!(e.to_string(), "Rien à compresser : les liens sont ignorés.");
        fs::remove_file(&to).unwrap();
    }
    assert!(!out.join("y.zip").exists());
    let _ = fs::remove_dir_all(&out);
}

/// Cancelled while the files are still being listed: not even the folder of the archive is made.
#[test]
fn a_cancel_is_heard_before_the_first_file() {
    let out = tmp("early-cancel");
    let from = out.join("d");
    fs::create_dir(&from).unwrap();
    for i in 0..50 {
        fs::write(from.join(format!("{i}")), "a").unwrap();
    }
    let asked = std::cell::Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() > 1
    };
    let to = out.join("sub").join("x.zip");
    let r = compress(&[from], &to, Format::Zip, 1, &mut |_| {}, &stop);
    assert_eq!(r.unwrap_err(), ArchiveError::Cancelled);
    ends_with(&out, &["d"]);
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn the_folder_of_an_archive_has_its_name() {
    for (archive, want) in [
        ("photos.zip", "photos"),
        ("photos.tar.gz", "photos"),
        ("photos.part1.rar", "photos"),
        ("photos.7z.001", "photos"),
        ("v1.2.zip", "v1.2"),
        ("fin..zip", "fin_"),
        ("con.zip", "con_"),
        (".zip", ".zip"),
    ] {
        assert_eq!(folder_name(Path::new(archive)), want, "{archive}");
    }
}

/// [`pack`], with `at` done at each moment of it.
fn pack_and(
    sources: &[PathBuf],
    to: &Path,
    format: Format,
    at: impl FnMut(Moment, &Path) + 'static,
) -> Result<crate::CompressStats> {
    AT.set(Some(Box::new(at)));
    let made = pack(sources, to, format);
    AT.set(None);
    made
}

/// A folder of files whose contents all differ.
fn six(out: &Path) -> PathBuf {
    let from = out.join("d");
    fs::create_dir(&from).unwrap();
    for i in 0..6u8 {
        fs::write(
            from.join(format!("f{i}")),
            noise(u32::from(i), 5000 + usize::from(i)),
        )
        .unwrap();
    }
    from
}

/// Every file `archive` holds has the bytes of the source of its name, and there are `n` of them.
fn holds_the_sources(archive: &Path, out: &Path, n: u64, what: &str) {
    let back = out.join("back");
    let done = extract(archive, &back, &mut |_| {}, &|| false).unwrap();
    assert_eq!((done.files, done.failed.len()), (n, 0), "{what}");
    for i in 0..6u32 {
        let name = format!("d/f{i}");
        if let Ok(got) = fs::read(back.join(&name)) {
            assert!(got == noise(i, 5000 + i as usize), "{what}: {name}");
        }
    }
    fs::remove_dir_all(&back).unwrap();
}

/// A save by many programs removes the file and gives its name to another: it is missing between two
/// looks. What is said of a file and what is read of it never come from two looks.
#[test]
fn a_file_that_comes_and_goes_never_spoils_the_others() {
    let out = tmp("comes-and-goes");
    let from = six(&out);
    let (at, away) = (from.join("f2"), out.join("away"));
    for format in ALL {
        // missing as its block is described, back when it is read
        let to = out.join(format!("x.{}", format.extension()));
        let (file, aside) = (at.clone(), away.clone());
        let made = pack_and(
            std::slice::from_ref(&from),
            &to,
            format,
            move |moment, _| match moment {
                Moment::Described => fs::rename(&file, &aside).unwrap(),
                Moment::Reading if aside.exists() => fs::rename(&aside, &file).unwrap(),
                _ => {}
            },
        )
        .unwrap();
        assert_eq!((made.files, made.failed.len()), (6, 0), "{format:?}");
        holds_the_sources(&to, &out, 6, &format!("{format:?} back"));
        fs::remove_file(&to).unwrap();

        // the same, alone
        let (file, aside) = (at.clone(), away.clone());
        pack_and(
            std::slice::from_ref(&at),
            &to,
            format,
            move |moment, _| match moment {
                Moment::Described => fs::rename(&file, &aside).unwrap(),
                Moment::Reading if aside.exists() => fs::rename(&aside, &file).unwrap(),
                _ => {}
            },
        )
        .unwrap();
        let alone = out.join("alone");
        extract(&to, &alone, &mut |_| {}, &|| false).unwrap();
        assert!(
            fs::read(alone.join("f2")).unwrap() == noise(2, 5002),
            "{format:?}"
        );
        fs::remove_dir_all(&alone).unwrap();
        fs::remove_file(&to).unwrap();
    }
    let _ = fs::remove_dir_all(&out);
}

/// A file that becomes a folder or a link, before it is looked at or after: it is left out, said, and
/// what the link leads to is not in the archive.
#[test]
fn a_file_replaced_by_a_folder_or_a_link_is_left_out() {
    let out = tmp("replaced");
    let far = out.join("far");
    fs::create_dir(&far).unwrap();
    fs::write(far.join("secret.txt"), "far").unwrap();
    let from = six(&out);
    let at = from.join("f2");
    for format in ALL {
        for when in [Moment::Collected, Moment::Described] {
            if when == Moment::Described && format != Format::SevenZ {
                continue;
            }
            for by_link in [false, true] {
                let what = format!("{format:?} {when:?} link: {by_link}");
                let to = out.join(format!("x.{}", format.extension()));
                let (file, far) = (at.clone(), far.clone());
                let made = pack_and(
                    std::slice::from_ref(&from),
                    &to,
                    format,
                    move |moment, _| {
                        if moment == when && file.is_file() {
                            fs::remove_file(&file).unwrap();
                            match by_link {
                                true if cfg!(unix) => link(&far.join("secret.txt"), &file),
                                true => link(&far, &file),
                                false => fs::create_dir(&file).unwrap(),
                            }
                        }
                    },
                )
                .unwrap();
                let left: Vec<&str> = made.failed.iter().map(|f| f.name.as_str()).collect();
                assert_eq!((made.files, &left[..]), (5, &["d/f2"][..]), "{what}");
                assert_eq!(held(&to).len(), 6, "{what}");
                holds_the_sources(&to, &out, 5, &what);
                fs::remove_file(&to).unwrap();
                // (a junction is removed as a folder is)
                if fs::remove_file(&at).is_err() {
                    fs::remove_dir(&at).unwrap();
                }
                fs::write(&at, noise(2, 5002)).unwrap();
            }
        }
    }
    let _ = fs::remove_dir_all(&out);
}

/// The files of an archive once extracted, by their names.
fn extracted(archive: &Path, to: &Path) -> Vec<(String, Vec<u8>)> {
    let done = extract(archive, to, &mut |_| {}, &|| false);
    let mut files = Vec::new();
    let mut left = vec![(to.to_path_buf(), String::new())];
    while let Some((dir, above)) = left.pop().filter(|_| done.is_ok()) {
        for name in names(&dir) {
            let (at, name) = (dir.join(&name), format!("{above}/{name}"));
            match at.is_dir() {
                true => left.push((at, name)),
                false => files.push((name, fs::read(&at).unwrap())),
            }
        }
    }
    let _ = fs::remove_dir_all(to);
    files.sort();
    files
}

/// A person who tests a backup is told of a damage: with any one byte changed, an archive that is
/// said good still gives every file, under its name and with its content.
#[test]
fn one_changed_byte_is_always_found() {
    let out = tmp("one-byte");
    let from = out.join("d");
    fs::create_dir(&from).unwrap();
    fs::write(from.join("un.txt"), b"bonjour ".repeat(20)).unwrap();
    fs::write(from.join("\u{e9}t\u{e9}.bin"), noise(3, 150)).unwrap();
    fs::write(from.join("trois"), b"3").unwrap();
    for format in [Format::Zip, Format::SevenZ, Format::TarGz, Format::TarZst] {
        let to = out.join(format!("x.{}", format.extension()));
        pack(std::slice::from_ref(&from), &to, format).unwrap();
        let want = extracted(&to, &out.join("back"));
        assert_eq!(want.len(), 3);
        let whole = fs::read(&to).unwrap();
        let (mut found, mut tried) = (0, 0);
        // (an antivirus looks at each of them on Windows, where the code is the same)
        for at in (0..whole.len()).step_by(if cfg!(windows) { 7 } else { 1 }) {
            tried += 1;
            // (a zip has fields that no checksum covers: more of their bits)
            let bits = match format {
                Format::Zip => &[0x01, 0x10, 0x80][..],
                _ => &[[0x01, 0x10, 0x80][at % 3]],
            };
            for &bit in bits {
                let mut bytes = whole.clone();
                bytes[at] ^= bit;
                fs::write(&to, bytes).unwrap();
                match check(&to, None, &Quiet) {
                    Ok(c) if c.damaged.is_empty() => {
                        let got = extracted(&to, &out.join("back"));
                        assert!(
                            got == want,
                            "{format:?}: byte {at} of {}, {bit:#x}",
                            whole.len()
                        );
                    }
                    _ => found += 1,
                }
            }
        }
        // (what is left: dates, and fields that say nothing of a file)
        assert!(found > tried / 2, "{format:?}: {found}");
    }
    let _ = fs::remove_dir_all(&out);
}

/// The last look before an archive has its name: one that does not hold what was packed is not kept.
#[test]
fn an_archive_that_does_not_read_back_as_packed_is_not_kept() {
    let out = tmp("read-back");
    let from = six(&out);
    let other = out.join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("d"), "x").unwrap();
    for format in ALL {
        let to = out.join(format!("x.{}", format.extension()));
        // another archive, whole; one cut; one of the same names with a size that differs
        let swap = pack(&[other.join("d")], &out.join("swap"), format)
            .unwrap()
            .path;
        let same = {
            fs::write(from.join("f3"), "short").unwrap();
            let at = pack(std::slice::from_ref(&from), &out.join("same"), format);
            fs::write(from.join("f3"), noise(3, 5003)).unwrap();
            at.unwrap().path
        };
        for how in 0..3 {
            let (swap, same) = (swap.clone(), same.clone());
            let e = pack_and(
                std::slice::from_ref(&from),
                &to,
                format,
                move |moment, at| {
                    if moment != Moment::Written {
                        return;
                    }
                    match how {
                        0 => fs::write(at, fs::read(&swap).unwrap()).unwrap(),
                        1 => fs::write(at, fs::read(&same).unwrap()).unwrap(),
                        _ => {
                            let bytes = fs::read(at).unwrap();
                            fs::write(at, &bytes[..bytes.len() * 2 / 3]).unwrap();
                        }
                    }
                },
            )
            .expect_err("it is not kept");
            assert_eq!(
                e.to_string(),
                "L'archive n'a pas été gardée : relue, elle ne contient pas ce qui a été compressé.",
                "{format:?} {how}"
            );
        }
        ends_with(&out, &["d", "other", "same", "swap"]);
        fs::remove_file(swap).unwrap();
        fs::remove_file(same).unwrap();
    }
    let _ = fs::remove_dir_all(&out);
}

/// Names that a reader could give back in another way than they were given: the last look is not to
/// refuse them.
#[test]
fn odd_names_read_back_as_packed() {
    let out = tmp("odd-names");
    let from = out.join("d");
    fs::create_dir(&from).unwrap();
    let mut odd: Vec<String> = [
        "\u{e9}t\u{e9}",
        "e\u{301}t\u{e9}",
        "\u{65e5}\u{672c}",
        "a;1",
        " b",
        "\u{1f600}",
        "x.zip",
    ]
    .map(String::from)
    .into();
    odd.push("n".repeat(200));
    #[cfg(unix)]
    odd.extend(
        [
            "a\\b",
            "c:",
            "tab\t",
            "line\nbreak",
            "dot.",
            "A",
            "a",
            "con",
        ]
        .map(String::from),
    );
    for (i, name) in odd.iter().enumerate() {
        fs::write(from.join(name), vec![b'x'; i]).unwrap();
        fs::create_dir_all(from.join("empty").join(name)).unwrap();
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        for bytes in [&b"bad\xff"[..], b"bad\xfe"] {
            fs::write(from.join(std::ffi::OsStr::from_bytes(bytes)), "x").unwrap();
        }
    }
    for format in ALL {
        let to = out.join(format!("x.{}", format.extension()));
        let made = pack(std::slice::from_ref(&from), &to, format).unwrap();
        assert!(
            made.failed.is_empty() && made.files >= odd.len() as u64,
            "{format:?}"
        );
    }
    let _ = fs::remove_dir_all(&out);
}

/// What Hold is writing, or left when the PC stopped, is no file of the person's. What has a name that
/// only looks like it is, and so is what was set aside while its replacement was written (`.old`).
#[test]
fn hold_s_own_temporary_files_are_left_out() {
    let out = tmp("own-temporary");
    let from = out.join("d");
    fs::create_dir(&from).unwrap();
    let ours = [".hold-12-3.tmp", ".hold-12-a3.tmp", ".hold-12-3.part"];
    let theirs = [
        ".hold-.tmp",
        ".hold-12-3.old",
        ".hold-12-3.tmp.txt",
        ".hold-12-b3.tmp",
        ".hold-12.tmp",
        ".hold-a-3.tmp",
        ".hold-notes",
        "a.hold-12-3.tmp",
    ];
    for name in ours.iter().chain(&theirs) {
        fs::write(from.join(name), "x").unwrap();
    }
    for format in ALL {
        let to = out.join(format!("x.{}", format.extension()));
        let made = pack(std::slice::from_ref(&from), &to, format).unwrap();
        assert!(made.failed.is_empty());
        let want: Vec<String> = theirs.iter().map(|n| format!("d/{n}")).collect();
        assert_eq!(held(&to)[1..], want, "{format:?}");
    }
    // (asked for by name, it is packed)
    let made = pack(&[from.join(ours[0])], &out.join("one.zip"), Format::Zip).unwrap();
    assert_eq!(made.files, 1);
    let _ = fs::remove_dir_all(&out);
}

/// Dates that a format has no plain field for, to the second (to two for a zip).
#[test]
fn old_and_far_dates_come_back() {
    let out = tmp("dates");
    let from = out.join("d");
    fs::create_dir(&from).unwrap();
    let dates: [i64; 9] = [
        -11_000_000_000, // 1621
        -1_000_000_000,  // 1938
        -1,
        157_766_400,   // 1975
        1_700_000_000, // 2023
        2_200_000_000, // 2039, past 31 bits of seconds
        4_300_000_000, // 2106, past 32
        5_700_000_000, // 2150, past a zip's own field
        9_000_000_000, // 2255, past a tar's
    ];
    let name = |i: usize| match i % 3 {
        0 => format!("f{i}"),
        1 => format!("\u{e9}{i}"),
        _ => format!("{}{i}", "long".repeat(40)),
    };
    let at = |secs: i64| crate::timeconv::from_unix(secs).unwrap();
    for (i, &secs) in dates.iter().enumerate() {
        let file = File::create(from.join(name(i))).unwrap();
        file.set_modified(at(secs)).unwrap();
    }
    // (as the disk holds them: Linux' go back to 1901 only)
    let date = |at: &Path| {
        let date = fs::metadata(at).unwrap().modified().unwrap();
        crate::timeconv::unix_secs(date)
    };
    let dates: Vec<i64> = (0..dates.len())
        .map(|i| date(&from.join(name(i))))
        .collect();
    for format in ALL {
        let to = out.join(format!("x.{}", format.extension()));
        pack(std::slice::from_ref(&from), &to, format).unwrap();
        let back = out.join("back");
        extract(&to, &back, &mut |_| {}, &|| false).unwrap();
        for (i, &secs) in dates.iter().enumerate() {
            let got = date(&back.join("d").join(name(i)));
            assert!(
                (got - secs).abs() <= 2,
                "{format:?}: {secs} came back as {got}"
            );
        }
        fs::remove_dir_all(&back).unwrap();
        // (and the system's tar reads them)
        #[cfg(target_os = "linux")]
        if matches!(format, Format::Tar | Format::TarGz) {
            fs::create_dir(&back).unwrap();
            let mut tar = std::process::Command::new("tar");
            let done = tar.arg("-xf").arg(&to).arg("-C").arg(&back).output();
            assert!(done.unwrap().status.success());
            for (i, &secs) in dates.iter().enumerate() {
                assert_eq!(date(&back.join("d").join(name(i))), secs, "{format:?}");
            }
            fs::remove_dir_all(&back).unwrap();
        }
    }
    let _ = fs::remove_dir_all(&out);
}

/// What the last look costs: `cargo test --release -p hold-archive -- --ignored --nocapture measure_`.
#[test]
#[ignore = "a measure, in release"]
fn measure_reading_back() {
    let out = tmp("measure-back");
    let from = out.join("d");
    let text = b"fn main() { println!(\"bonjour\"); }\n".repeat(120);
    for i in 0..66_000u32 {
        let dir = from.join(format!("dossier {}", i / 100));
        if i % 100 == 0 {
            fs::create_dir_all(&dir).unwrap();
        }
        let mut bytes = text[..1000 + (i as usize * 37) % 3000].to_vec();
        bytes.extend(noise(i + 1, 500));
        fs::write(dir.join(format!("fichier {i}.rs")), bytes).unwrap();
    }
    for format in ALL {
        let to = out.join(format!("x.{}", format.extension()));
        let written = std::rc::Rc::new(std::cell::Cell::new(None));
        let (begun, at) = (std::time::Instant::now(), written.clone());
        let made = pack_and(
            std::slice::from_ref(&from),
            &to,
            format,
            move |moment, _| {
                if moment == Moment::Written {
                    at.set(Some(std::time::Instant::now()));
                }
            },
        )
        .unwrap();
        println!(
            "{format:?}: {:?} in all, {:?} of it to read back {} MB ({} files)",
            begun.elapsed(),
            written.get().unwrap().elapsed(),
            made.archive_bytes >> 20,
            made.files
        );
    }
    let _ = fs::remove_dir_all(&out);
}
