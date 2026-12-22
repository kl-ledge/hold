// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/lib.rs at 00303a5, adapted for Hold.

//! rustyfiles' tests of the formats, through the crate's functions. Their Turkish names are test
//! data: they do not survive a wrong encoding.

use std::cell::Cell;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::format::{Kind, kind_of, kind_of_name};
#[cfg(windows)]
use crate::fs::rename_new;
use crate::names_on_disk::{legal_chars, sanitize, windows_safe};
use crate::pack::{create_part, sz_content_methods};
use crate::place::{children, keep_both, place_dir};
use crate::*;

mod hold_tests;

#[test]
fn numbered_tar_downloads_keep_the_compressed_tar_format() {
    assert_eq!(kind_of_name("project.tar (1).gz"), Some(Kind::TarGz));
    assert_eq!(kind_of_name("project.tar (12).xz"), Some(Kind::TarXz));
    assert_eq!(kind_of_name("project.tar (2).zst"), Some(Kind::TarZst));
    assert_eq!(kind_of_name("project.tar (3).bz2"), Some(Kind::TarBz2));
    assert_eq!(kind_of_name("notes (1).gz"), Some(Kind::Gz));
    assert_eq!(kind_of_name("project.tar (draft).gz"), Some(Kind::Gz));
}

/// A private security report: a link someone put at the `.part` name is never written through, and a name that is taken when the file is
/// made fails instead of being opened (what closes the window between the removal and the open).
#[test]
fn the_part_file_never_writes_through_a_link_put_at_its_name() {
    let dir = std::env::temp_dir().join(format!("hold-part-link-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let victim = dir.join("victim.txt");
    fs::write(&victim, b"keep me").unwrap();
    let part = dir.join("a.zip.part");
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&victim, &part).is_ok();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&victim, &part).is_ok();
    // (making links needs Developer Mode on Windows: without it the first half has nothing to try)
    if linked {
        let mut f = create_part(&part).unwrap();
        std::io::Write::write_all(&mut f, b"archive").unwrap();
        drop(f);
        assert_eq!(
            fs::read(&victim).unwrap(),
            b"keep me",
            "the link's target is untouched"
        );
        assert!(
            !fs::symlink_metadata(&part)
                .unwrap()
                .file_type()
                .is_symlink(),
            "the part file is a file of its own"
        );
    }
    // anything at the name when it is made: an error, never an open
    fs::write(dir.join("taken"), b"x").unwrap();
    assert!(
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join("taken"))
            .is_err()
    );
    let _ = fs::remove_dir_all(&dir);
}

fn ent(path: &str, is_dir: bool) -> ArchiveEntry {
    ArchiveEntry {
        path: path.into(),
        size: 1,
        packed: 0,
        is_dir,
        modified_ms: 0,
        encrypted: false,
    }
}

#[test]
fn smart_extraction_wraps_only_loose_members() {
    // everything under one folder: no wrapper
    let one = [
        ent("photos/", true),
        ent("photos/a.jpg", false),
        ent("photos/sub/b.jpg", false),
    ];
    assert_eq!(single_root(&one).as_deref(), Some("photos"));
    // (no directory entry of its own, back slashes)
    assert_eq!(
        single_root(&[ent(r"Photos\a.jpg", false), ent(r"photos\b.jpg", false)]).as_deref(),
        Some("Photos")
    );
    // loose members, a single file, nothing
    assert_eq!(
        single_root(&[ent("a.txt", false), ent("b/c.txt", false)]),
        None
    );
    assert_eq!(single_root(&[ent("a.txt", false)]), None);
    assert_eq!(single_root(&[]), None);

    let dir = std::env::temp_dir().join(format!("hold-smart-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let arc = dir.join("stuff.tar.gz");
    assert_eq!(
        smart_dest(&arc, &dir, &one),
        (dir.clone(), dir.join("photos"))
    );
    assert_eq!(
        smart_dest(&arc, &dir, &[ent("a.txt", false)]),
        (dir.clone(), dir.clone())
    );
    let loose = [ent("a.txt", false), ent("b.txt", false)];
    assert_eq!(
        smart_dest(&arc, &dir, &loose),
        (dir.join("stuff"), dir.join("stuff"))
    );
    // the name is taken: a new one
    fs::create_dir_all(dir.join("stuff")).unwrap();
    assert_eq!(smart_dest(&arc, &dir, &loose).0, dir.join("stuff (2)"));
    let _ = fs::remove_dir_all(&dir);
}

/// A tar.gz of `members` with their names as written (set_path would drop a "./"); a name ending in `/` is a folder.
fn tgz(path: &Path, members: &[&str]) {
    let mut tb = tar::Builder::new(flate2::write::GzEncoder::new(
        File::create(path).unwrap(),
        flate2::Compression::fast(),
    ));
    for m in members {
        let dir = m.ends_with('/');
        let data = if dir { &b""[..] } else { m.as_bytes() };
        let mut h = tar::Header::new_gnu();
        h.as_old_mut().name[..m.len()].copy_from_slice(m.as_bytes());
        h.set_entry_type(if dir {
            tar::EntryType::Directory
        } else {
            tar::EntryType::Regular
        });
        h.set_size(data.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        tb.append(&h, data).unwrap();
    }
    tb.into_inner().unwrap().finish().unwrap();
}

/// Every item under `d` (relative, `/`-separated) with a file's bytes; a link is listed, not followed.
fn tree(d: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    fn walk(root: &Path, d: &Path, out: &mut Vec<(String, Option<Vec<u8>>)>) {
        for e in fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let m = fs::symlink_metadata(&p).unwrap();
            if m.file_type().is_symlink() {
                out.push((rel + " (link)", None));
            } else if m.is_dir() {
                out.push((rel.clone() + "/", None));
                walk(root, &p, out);
            } else {
                out.push((rel, Some(fs::read(&p).unwrap())));
            }
        }
    }
    let mut out = Vec::new();
    walk(d, d, &mut out);
    out.sort();
    out
}

fn junction(link: &Path, target: &Path) -> bool {
    #[cfg(windows)]
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .is_ok_and(|o| o.status.success());
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, link).is_ok();
    made
}

/// Each layout ends where a listing's decision ([`smart_dest`]) puts it, also where a folder, a file or a link takes the name.
#[test]
fn a_smart_tar_extraction_ends_where_its_listing_put_it() {
    let layouts: [&[&str]; 7] = [
        &["proje/", "proje/a.txt", "proje/sub/b.txt"],
        &["proje/a.txt", "proje/sub/b.txt"],
        &["a.txt", "b/c.txt"],
        &["only.txt"],
        &["e/", "only.txt"],
        &[],
        &["./", "./a.txt", "./b.txt"],
    ];
    let base = tmp("smart-tar");
    for (i, members) in layouts.iter().enumerate() {
        let arch = base.join(format!("stuff{i}.tar.gz"));
        tgz(&arch, members);
        for pass in ["empty", "taken", "link"] {
            let (old, new, outside) = (
                base.join(format!("{i}-{pass}-old")),
                base.join(format!("{i}-{pass}-new")),
                base.join(format!("{i}-{pass}-outside")),
            );
            fs::create_dir_all(&outside).unwrap();
            for d in [&old, &new] {
                fs::create_dir_all(d).unwrap();
                if pass == "taken" {
                    fs::create_dir_all(d.join("proje")).unwrap();
                    fs::write(d.join("proje/a.txt"), b"old").unwrap();
                    fs::create_dir_all(d.join(format!("stuff{i}"))).unwrap();
                    fs::write(d.join("only.txt"), b"old").unwrap();
                } else if pass == "link" {
                    assert!(
                        junction(&d.join("proje"), &outside),
                        "the link could be made"
                    );
                }
            }
            // the reference: the listing decides, then one extraction
            let (dest, was) = smart_dest(&arch, &old, &list(&arch).unwrap());
            extract(&arch, &dest, &mut |_| {}, &|| false).unwrap();
            let (_, is) =
                extract_smart_with(&arch, &new, &Options::default(), &mut |_| {}, &|| false)
                    .unwrap();
            let what = format!("{members:?}, {pass}");
            assert_eq!(tree(&old), tree(&new), "{what}");
            assert_eq!(
                fs::read_dir(&outside).unwrap().count(),
                0,
                "{what}: nothing went through the link"
            );
            let (was, is) = (
                was.strip_prefix(&old).unwrap().to_path_buf(),
                is.strip_prefix(&new).unwrap().to_path_buf(),
            );
            // (the listing's answer is the link itself, not the folder the members went to)
            if pass == "link" && was == Path::new("proje") {
                assert_eq!(is, Path::new("proje (2)"), "{what}");
            } else {
                assert_eq!(was, is, "{what}");
            }
        }
    }
    // one folder named in two spellings (NTFS does not tell them apart)
    if cfg!(windows) {
        let case = base.join("case.tar.gz");
        tgz(&case, &["Proje/a.txt", "proje/b.txt"]);
        let into = base.join("case");
        let (_, is) =
            extract_smart_with(&case, &into, &Options::default(), &mut |_| {}, &|| false).unwrap();
        assert_eq!(children(&into).unwrap().len(), 1);
        assert!(
            is.join("a.txt").is_file() && is.join("b.txt").is_file(),
            "{}",
            is.display()
        );
    }
    // a file holding the top folder's name: the folder takes a free one
    let into = base.join("file-in-the-way");
    fs::create_dir_all(&into).unwrap();
    fs::write(into.join("proje"), b"a file").unwrap();
    let (_, is) = extract_smart_with(
        &base.join("stuff0.tar.gz"),
        &into,
        &Options::default(),
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    assert_eq!(is, into.join("proje (2)"));
    assert_eq!(
        fs::read(into.join("proje (2)/sub/b.txt")).unwrap(),
        b"proje/sub/b.txt"
    );
    // other formats: a zip with one folder (listed first), a single compressed file (not listed)
    let zip = base.join("z.zip");
    {
        let mut zw = zip::ZipWriter::new(File::create(&zip).unwrap());
        zw.start_file("proje/a.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"z").unwrap();
        zw.finish().unwrap();
    }
    let gz = base.join("not.txt.gz");
    {
        let mut e = flate2::write::GzEncoder::new(
            File::create(&gz).unwrap(),
            flate2::Compression::default(),
        );
        e.write_all(b"gz").unwrap();
        e.finish().unwrap();
    }
    let into = base.join("others");
    assert_eq!(
        extract_smart_with(&zip, &into, &Options::default(), &mut |_| {}, &|| false)
            .unwrap()
            .1,
        into.join("proje")
    );
    assert_eq!(
        extract_smart_with(&gz, &into, &Options::default(), &mut |_| {}, &|| false)
            .unwrap()
            .1,
        into
    );
    assert_eq!(fs::read(into.join("not.txt")).unwrap(), b"gz");
    let _ = fs::remove_dir_all(&base);
}

/// Cancelled or failed, what was written stays in the folder named after the archive, and no work folder is left.
#[test]
fn a_stopped_smart_tar_extraction_keeps_what_it_wrote_and_no_work_folder() {
    let base = tmp("smart-tar-stop");
    let arch = base.join("big.tar.gz");
    // bigger than parwrite::SMALL, so each member is written in the order it is read
    let data = vec![7u8; parwrite::SMALL as usize + 1];
    {
        let mut tb = tar::Builder::new(flate2::write::GzEncoder::new(
            File::create(&arch).unwrap(),
            flate2::Compression::fast(),
        ));
        for name in ["proje/one.bin", "proje/two.bin", "proje/three.bin"] {
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(0o644);
            tb.append_data(&mut h, name, &data[..]).unwrap();
        }
        tb.into_inner().unwrap().finish().unwrap();
    }
    let work_left = |d: &Path| {
        fs::read_dir(d)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with(".hold-extract"))
    };
    // cancelled as the second member begins
    let into = base.join("cancel");
    let stop = Cell::new(false);
    let err = extract_smart_with(
        &arch,
        &into,
        &Options::default(),
        &mut |p| stop.set(stop.get() || p.current.ends_with("two.bin")),
        &|| stop.get(),
    )
    .unwrap_err();
    assert!(err == ArchiveError::Cancelled, "{err}");
    assert!(!work_left(&into));
    assert_eq!(fs::read(into.join("big/proje/one.bin")).unwrap(), data);
    assert!(!into.join("big/proje/two.bin").exists());
    // cancelled before anything was written: nothing at all
    let into = base.join("at-once");
    assert!(extract_smart_with(&arch, &into, &Options::default(), &mut |_| {}, &|| true).is_err());
    assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
    // a damaged archive: its error, and no work folder either
    let bytes = fs::read(&arch).unwrap();
    let cut = base.join("cut.tar.gz");
    fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    let into = base.join("cut");
    let err =
        extract_smart_with(&cut, &into, &Options::default(), &mut |_| {}, &|| false).unwrap_err();
    assert!(err != ArchiveError::Cancelled, "{err}");
    assert!(!work_left(&into));
    let _ = fs::remove_dir_all(&base);
}

/// Files whose names are taken are asked about once, all together, and each answer holds; in every kind of archive.
#[test]
fn taken_names_are_asked_about_and_the_answers_hold() {
    let base = tmp("asking");
    let src = base.join("proje");
    fs::create_dir_all(src.join("sub")).unwrap();
    for f in ["a.txt", "b.txt", "c.txt", "sub/d.txt"] {
        fs::write(src.join(f), format!("new {f}")).unwrap();
    }
    // three of the four are there
    let there = |d: &Path| {
        fs::create_dir_all(d.join("proje/sub")).unwrap();
        for f in ["a.txt", "b.txt", "sub/d.txt"] {
            fs::write(d.join("proje").join(f), "old").unwrap();
        }
    };
    let files = |d: &Path| -> Vec<String> {
        tree(d)
            .into_iter()
            .filter_map(|(p, data)| Some(format!("{p}={}", String::from_utf8(data?).unwrap())))
            .collect()
    };
    for (name, format) in [
        ("x.zip", Format::Zip),
        ("x.7z", Format::SevenZ),
        ("x.tar.zst", Format::TarZst),
    ] {
        let arch = base.join(name);
        compress(
            std::slice::from_ref(&src),
            &arch,
            format,
            1,
            &mut |_| {},
            &|| false,
        )
        .unwrap();
        let run = |into: &Path, place: Place, ask: Ask| {
            extract_asking(
                &arch,
                into,
                place,
                &Options::default(),
                ask,
                &mut |_| {},
                &|| false,
            )
        };

        let into = base.join(format!("{name}-each"));
        there(&into);
        let mut asked = Vec::new();
        let mut each = |found: &[Clash]| {
            asked.extend(
                found
                    .iter()
                    .map(|c| (c.name.clone(), c.size, c.there.clone())),
            );
            Some(
                found
                    .iter()
                    .map(|c| match &*c.name {
                        "proje/a.txt" => Taken::Replace,
                        "proje/b.txt" => Taken::Skip,
                        _ => Taken::As("e.txt".into()),
                    })
                    .collect(),
            )
        };
        let (_, at) = run(&into, Place::Smart, &mut each).unwrap();
        asked.sort();
        let want = |f: &str, size| (format!("proje/{f}"), size, into.join("proje").join(f));
        assert_eq!(
            asked,
            [want("a.txt", 9), want("b.txt", 9), want("sub/d.txt", 13)],
            "{name}"
        );
        assert_eq!(at, into.join("proje"), "{name}");
        let mut is = files(&into);
        is.sort();
        assert_eq!(
            is,
            [
                "proje/a.txt=new a.txt",
                "proje/b.txt=old",
                "proje/c.txt=new c.txt",
                "proje/sub/d.txt=old",
                "proje/sub/e.txt=new sub/d.txt"
            ],
            "{name}"
        );

        // stopped at the question: as it was
        let into = base.join(format!("{name}-stop"));
        there(&into);
        let before = tree(&into);
        let err = run(&into, Place::Folder, &mut |_| None).unwrap_err();
        assert!(err == ArchiveError::Cancelled, "{name}: {err}");
        assert_eq!(tree(&into), before, "{name}");

        // both kept: the number the writers always gave
        run(&into, Place::Folder, &mut keep_both).unwrap();
        assert_eq!(
            fs::read(into.join("proje/a (2).txt")).unwrap(),
            b"new a.txt",
            "{name}"
        );
        assert_eq!(
            fs::read(into.join("proje/a.txt")).unwrap(),
            b"old",
            "{name}"
        );

        // a folder of its own: the one that is there is used only to replace or to leave out
        let into = base.join(format!("{name}-named"));
        there(&into.join("x"));
        let (_, at) = run(&into, Place::Named, &mut keep_both).unwrap();
        assert_eq!(at, into.join("x (2)"), "{name}");
        assert_eq!(
            fs::read(into.join("x/proje/a.txt")).unwrap(),
            b"old",
            "{name}"
        );
        let (_, at) = run(&into, Place::Named, &mut |found| {
            Some(vec![Taken::Replace; found.len()])
        })
        .unwrap();
        assert_eq!(at, into.join("x"), "{name}");
        assert_eq!(files(&into.join("x")), files(&into.join("x (2)")), "{name}");
        assert_eq!(
            fs::read_dir(&into).unwrap().count(),
            2,
            "{name}: no work folder is left"
        );

        // behind a link nothing is asked about and nothing is written
        let (into, outside) = (
            base.join(format!("{name}-link")),
            base.join(format!("{name}-outside")),
        );
        fs::create_dir_all(&into).unwrap();
        there(&outside);
        assert!(
            junction(&into.join("proje"), &outside.join("proje")),
            "the link could be made"
        );
        let before = tree(&outside);
        run(&into, Place::Folder, &mut |_| panic!("{name}: asked")).unwrap();
        assert_eq!(tree(&outside), before, "{name}");
    }
    let _ = fs::remove_dir_all(&base);
}

/// A file that is to be replaced is there until the new one is whole: a damaged archive leaves it as it was.
#[test]
fn a_damaged_member_does_not_replace_the_file() {
    let base = tmp("asking-damaged");
    let file = base.join("a.txt");
    let data = vec![b'n'; 200_000];
    fs::write(&file, &data).unwrap();
    let zip = base.join("z.zip");
    compress(
        std::slice::from_ref(&file),
        &zip,
        Format::Zip,
        0,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let mut replace = |found: &[Clash]| Some(vec![Taken::Replace; found.len()]);
    let into = base.join("into");
    fs::create_dir_all(&into).unwrap();
    fs::write(into.join("a.txt"), b"old").unwrap();
    let bytes = fs::read(&zip).unwrap();
    let mut bad = bytes.clone();
    bad[100_000] ^= 1;
    fs::write(&zip, &bad).unwrap();
    assert!(
        extract_asking(
            &zip,
            &into,
            Place::Folder,
            &Options::default(),
            &mut replace,
            &mut |_| {},
            &|| false
        )
        .is_err()
    );
    assert_eq!(fs::read(into.join("a.txt")).unwrap(), b"old");
    assert_eq!(
        fs::read_dir(&into).unwrap().count(),
        1,
        "no part of the new one stays"
    );
    // the good one does, a read-only file too
    fs::write(&zip, &bytes).unwrap();
    let mut ro = fs::metadata(into.join("a.txt")).unwrap().permissions();
    ro.set_readonly(true);
    fs::set_permissions(into.join("a.txt"), ro).unwrap();
    extract_asking(
        &zip,
        &into,
        Place::Folder,
        &Options::default(),
        &mut replace,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    assert_eq!(fs::read(into.join("a.txt")).unwrap(), data);
    let _ = fs::remove_dir_all(&base);
}

/// Windows refuses to rename a folder while a file in it is open: the folder is then placed item by item.
#[test]
fn a_folder_with_a_file_open_in_it_is_still_placed() {
    let base = tmp("place-open");
    let from = base.join("from");
    fs::create_dir_all(from.join("sub")).unwrap();
    fs::write(from.join("sub/f.txt"), b"f").unwrap();
    fs::write(from.join("g.txt"), b"g").unwrap();
    let open = File::open(from.join("sub/f.txt")).unwrap();
    #[cfg(windows)]
    assert!(
        rename_new(&from, &base.join("plain")).is_err(),
        "the folder itself cannot be renamed"
    );
    let at = place_dir(&from, &base.join("to"), &mut 0).unwrap();
    drop(open);
    assert_eq!(at, base.join("to"));
    assert_eq!(fs::read(at.join("sub/f.txt")).unwrap(), b"f");
    assert_eq!(fs::read(at.join("g.txt")).unwrap(), b"g");
    assert!(!from.exists());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn device_names_keep_their_data() {
    assert_eq!(windows_safe("NUL"), "NUL_");
    assert_eq!(windows_safe("con.txt"), "con_.txt");
    assert_eq!(windows_safe("COM1.tar.gz"), "COM1_.tar.gz");
    assert_eq!(windows_safe("Console.txt"), "Console.txt");
    assert_eq!(windows_safe("COM10"), "COM10");
    assert_eq!(
        sanitize("a/AUX/b.txt").unwrap(),
        Some(PathBuf::from("a/AUX_/b.txt"))
    );
}

static N: AtomicU32 = AtomicU32::new(0);

/// A fresh folder for a test, under one parent of the tests' own. The trees are not removed by the tests that make them, so
/// the first call of a run removes those an earlier run left: every folder there older than an hour.
fn tmp(tag: &str) -> PathBuf {
    static SWEEP: std::sync::Once = std::sync::Once::new();
    let base = std::env::temp_dir().join("hold-archive-tests");
    SWEEP.call_once(|| {
        for e in fs::read_dir(&base).into_iter().flatten().flatten() {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|a| a.as_secs() > 3600);
            if old {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    });
    let d = base.join(format!(
        "{tag}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// root/{a.txt, big.bin, sub/b.txt, sub/deep/c.txt, empty/}
fn make_tree() -> PathBuf {
    let root = tmp("src").join("proje");
    fs::create_dir_all(root.join("sub/deep")).unwrap();
    fs::create_dir_all(root.join("empty")).unwrap();
    fs::write(root.join("a.txt"), b"merhaba dunya").unwrap();
    fs::write(root.join("sub/b.txt"), b"ikinci").unwrap();
    fs::write(root.join("sub/deep/c.txt"), "çğüşiö unicode içerik").unwrap();
    let big: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
    fs::write(root.join("big.bin"), big).unwrap();
    root
}

fn assert_same(a: &Path, b: &Path) {
    for e in fs::read_dir(a).unwrap() {
        let e = e.unwrap();
        let other = b.join(e.file_name());
        assert!(other.exists(), "eksik: {}", other.display());
        if e.path().is_dir() {
            assert_same(&e.path(), &other);
        } else {
            assert_eq!(
                fs::read(e.path()).unwrap(),
                fs::read(&other).unwrap(),
                "{}",
                other.display()
            );
        }
    }
}

#[test]
fn extracts_only_the_selected_entries() {
    for (format, name) in [
        (Format::Zip, "s.zip"),
        (Format::SevenZ, "s.7z"),
        (Format::TarZst, "s.tar.zst"),
    ] {
        let root = make_tree();
        let out = tmp("only");
        let arch = out.join(name);
        compress(
            std::slice::from_ref(&root),
            &arch,
            format,
            5,
            &mut |_| {},
            &|| false,
        )
        .unwrap();

        // one file (case and separators don't matter)
        let dest = out.join("tek");
        let opts = Options {
            only: vec![r"Proje\SUB\b.txt".into()],
            ..Default::default()
        };
        let st = extract_with(&arch, &dest, &opts, &mut |_| {}, &|| false).unwrap();
        assert_eq!(st.files, 1, "{name}");
        assert_eq!(fs::read(dest.join("proje/sub/b.txt")).unwrap(), b"ikinci");
        assert!(
            !dest.join("proje/a.txt").exists() && !dest.join("proje/big.bin").exists(),
            "{name}"
        );

        // a folder brings everything under it, nothing else
        let dest = out.join("klasor");
        let opts = Options {
            only: vec!["proje/sub".into()],
            ..Default::default()
        };
        let st = extract_with(&arch, &dest, &opts, &mut |_| {}, &|| false).unwrap();
        assert_eq!(st.files, 2, "{name}");
        assert_same(&root.join("sub"), &dest.join("proje/sub"));
        assert!(
            !dest.join("proje/a.txt").exists() && !dest.join("proje/empty").exists(),
            "{name}"
        );
    }
}

fn roundtrip(format: Format, name: &str) {
    let root = make_tree();
    let out = tmp("out");
    let arch = out.join(name);
    let mut last = Progress::default();
    let st = compress(
        std::slice::from_ref(&root),
        &arch,
        format,
        5,
        &mut |p| last = p,
        &|| false,
    )
    .unwrap();
    assert_eq!(st.path, arch);
    assert_eq!(st.files, 4);
    assert!(st.dirs >= 4); // proje, sub, deep, empty
    assert!(arch.exists() && !out.join(format!("{name}.part")).exists());
    assert_eq!(last.done_bytes, last.total_bytes);

    let listed = list(&arch).unwrap();
    assert!(
        listed
            .iter()
            .any(|e| e.path.trim_end_matches('/') == "proje/sub/deep/c.txt" && !e.is_dir),
        "{listed:?}"
    );
    let big = listed.iter().find(|e| e.path.ends_with("big.bin")).unwrap();
    assert_eq!(big.size, 700_000);

    let dest = smart_extract_dir(&arch);
    assert_eq!(
        dest.file_name().unwrap().to_string_lossy(),
        name.split('.').next().unwrap()
    );
    let mut prog = Vec::new();
    let es = extract(&arch, &dest, &mut |p| prog.push(p), &|| false).unwrap();
    assert_eq!(es.files, 4);
    assert_eq!(es.renamed, 0);
    assert!(!prog.is_empty());
    assert_same(&root, &dest.join("proje"));
    assert!(dest.join("proje/empty").is_dir());

    // mtime survives (seconds precision is enough; zip is 2 s)
    let m1 = fs::metadata(root.join("a.txt"))
        .unwrap()
        .modified()
        .unwrap();
    let m2 = fs::metadata(dest.join("proje/a.txt"))
        .unwrap()
        .modified()
        .unwrap();
    let diff = m1
        .duration_since(m2)
        .or_else(|e| Ok::<_, ()>(e.duration()))
        .unwrap();
    assert!(diff.as_secs() <= 2, "mtime kaydı: {diff:?}");

    // Second extraction into the same dir auto-renames instead of overwriting.
    let es2 = extract(&arch, &dest, &mut |_| {}, &|| false).unwrap();
    assert_eq!(es2.renamed, 4);
    assert!(dest.join("proje/a (2).txt").exists());
    assert_eq!(
        fs::read(dest.join("proje/a (2).txt")).unwrap(),
        b"merhaba dunya"
    );
    assert_eq!(
        smart_extract_dir(&arch)
            .file_name()
            .unwrap()
            .to_string_lossy(),
        format!("{} (2)", name.split('.').next().unwrap())
    );

    let _ = fs::remove_dir_all(root.parent().unwrap());
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn zip_roundtrip() {
    roundtrip(Format::Zip, "proje.zip");
}

#[test]
fn sevenz_roundtrip() {
    roundtrip(Format::SevenZ, "proje.7z");
}

#[test]
fn tar_zst_roundtrip() {
    roundtrip(Format::TarZst, "proje.tar.zst");
}

#[test]
fn tar_and_tar_gz_roundtrip() {
    roundtrip(Format::Tar, "proje.tar");
    roundtrip(Format::TarGz, "proje.tar.gz");
}

/// An archive cut into parts reads back like the whole one; one that fits stays one file.
#[test]
fn split_volumes_roundtrip() {
    for (format, name) in [(Format::Zip, "proje.zip"), (Format::SevenZ, "proje.7z")] {
        let root = make_tree();
        let out = tmp("split");
        // (the name is taken by a part of an older set: a new name is used)
        fs::write(out.join(format!("{name}.001")), b"x").unwrap();
        let opts = CompressOptions {
            volume_size: Some(100_000),
            dict_size: Some(1 << 20),
            ..Default::default()
        };
        let st = compress_with(
            std::slice::from_ref(&root),
            &out.join(name),
            format,
            0,
            &opts,
            &mut |_| {},
            &|| false,
        )
        .unwrap();
        let first = st.path.clone();
        let fname = first.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            fname.starts_with("proje (2).") && fname.ends_with(".001"),
            "{fname}"
        );
        let parts: Vec<_> = fs::read_dir(&out)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("proje (2)."))
            .collect();
        assert!(parts.len() >= 7, "{} parts", parts.len());
        assert!(parts.iter().all(|e| e.metadata().unwrap().len() <= 100_000));
        assert_eq!(
            parts
                .iter()
                .map(|e| e.metadata().unwrap().len())
                .sum::<u64>(),
            st.archive_bytes
        );
        let dest = out.join("back");
        let es = extract(&first, &dest, &mut |_| {}, &|| false).unwrap();
        assert_eq!(es.files, 4);
        assert_same(&root, &dest.join("proje"));

        let big = CompressOptions {
            volume_size: Some(1 << 30),
            ..Default::default()
        };
        let st = compress_with(
            std::slice::from_ref(&root),
            &out.join("tek.zip"),
            Format::Zip,
            5,
            &big,
            &mut |_| {},
            &|| false,
        )
        .unwrap();
        assert_eq!(st.path, out.join("tek.zip"));
        let _ = fs::remove_dir_all(&out);
        let _ = fs::remove_dir_all(&root);
    }
}

/// Every format, straight into its parts. Parts of 10 KB make the 700 KB file span more parts than stay open, so the headers
/// zip and 7z fill in at the end go into reopened parts.
#[test]
fn every_format_is_written_into_its_parts() {
    let root = make_tree();
    let pw = "gizli-şifre";
    let cases = [
        (Format::Zip, "a.zip", None),
        (Format::Zip, "p.zip", Some(pw)),
        (Format::SevenZ, "a.7z", None),
        (Format::SevenZ, "p.7z", Some(pw)),
        (Format::Tar, "a.tar", None),
        (Format::TarGz, "a.tar.gz", None),
        (Format::TarZst, "a.tar.zst", None),
    ];
    for (format, name, password) in cases {
        let out = tmp("parts");
        let opts = CompressOptions {
            password: password.map(str::to_string),
            volume_size: Some(10_000),
            ..Default::default()
        };
        let st = compress_with(
            std::slice::from_ref(&root),
            &out.join(name),
            format,
            0,
            &opts,
            &mut |_| {},
            &|| false,
        )
        .unwrap();
        let parts: Vec<PathBuf> = fs::read_dir(&out)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        assert!(
            parts
                .iter()
                .all(|p| p.extension().is_none_or(|e| e != "part")),
            "{name}: {parts:?}"
        );
        assert!(
            parts
                .iter()
                .all(|p| fs::metadata(p).unwrap().len() <= 10_000),
            "{name}"
        );
        assert_eq!(
            parts
                .iter()
                .map(|p| fs::metadata(p).unwrap().len())
                .sum::<u64>(),
            st.archive_bytes,
            "{name}"
        );
        if st.archive_bytes > 10_000 {
            assert_eq!(st.path, out.join(format!("{name}.001")), "{name}");
            assert_eq!(
                parts.len() as u64,
                st.archive_bytes.div_ceil(10_000),
                "{name}"
            );
        } else {
            assert_eq!(st.path, out.join(name), "{name}");
        }
        if format == Format::Zip && password.is_none() {
            let whole = out.join("whole").join(name);
            compress_with(
                std::slice::from_ref(&root),
                &whole,
                format,
                0,
                &CompressOptions::default(),
                &mut |_| {},
                &|| false,
            )
            .unwrap();
            let mut joined = Vec::new();
            volume::VolumeReader::open(&volume_set(&st.path))
                .unwrap()
                .read_to_end(&mut joined)
                .unwrap();
            assert!(
                joined == fs::read(&whole).unwrap(),
                "{name}: the parts differ from the archive written whole"
            );
        }
        let o = Options {
            password: password.map(str::to_string),
            ..Default::default()
        };
        let dest = out.join("back");
        let es = extract_with(&st.path, &dest, &o, &mut |_| {}, &|| false).unwrap();
        assert_eq!(es.files, 4, "{name}");
        assert_same(&root, &dest.join("proje"));
        let _ = fs::remove_dir_all(&out);
    }
    let _ = fs::remove_dir_all(&root);
}

/// Cancelled halfway, an archive being split leaves none of its parts behind.
#[test]
fn a_cancelled_split_archive_leaves_no_part() {
    let root = make_tree();
    let out = tmp("parts-cancel");
    let opts = CompressOptions {
        volume_size: Some(10_000),
        ..Default::default()
    };
    let parts_made = || fs::read_dir(&out).map_or(0, |d| d.count());
    let e = compress_with(
        std::slice::from_ref(&root),
        &out.join("c.zip"),
        Format::Zip,
        0,
        &opts,
        &mut |_| {},
        &|| parts_made() >= 3,
    )
    .unwrap_err();
    assert!(e == ArchiveError::Cancelled, "{e}");
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    let _ = fs::remove_dir_all(&out);
    let _ = fs::remove_dir_all(&root);
}

/// A part that a run which stopped halfway left in the folder being packed is not packed into the new archive.
#[test]
fn a_leftover_part_is_not_packed() {
    let root = make_tree();
    fs::write(root.join("proje.zip.001.part"), b"left behind").unwrap();
    let opts = CompressOptions {
        volume_size: Some(10_000),
        ..Default::default()
    };
    let st = compress_with(
        std::slice::from_ref(&root),
        &root.join("proje.zip"),
        Format::Zip,
        0,
        &opts,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let entries = list(&st.path).unwrap();
    assert!(
        !entries.iter().any(|e| e.path.contains("proje.zip")),
        "{:?}",
        entries.iter().map(|e| &e.path).collect::<Vec<_>>()
    );
    assert_eq!(entries.iter().filter(|e| !e.is_dir).count(), 4);
    let _ = fs::remove_dir_all(&root);
}

/// A tar's small files go through the writer pool; `Options::max_bytes` must count those too, or a crafted `.tar.gz`
/// of many small files fills TEMP for the preview (the pool once wrote them without looking at the limit).
#[test]
fn a_limit_stops_small_tar_members_written_by_the_pool() {
    let out = tmp("tar-bomb");
    let arch = out.join("bomb.tar");
    {
        let mut tb = tar::Builder::new(File::create(&arch).unwrap());
        for name in ["one.bin", "two.bin"] {
            let mut h = tar::Header::new_gnu();
            h.set_size(3 << 20);
            h.set_mode(0o644);
            tb.append_data(&mut h, name, vec![0u8; (3 << 20) as usize].as_slice())
                .unwrap();
        }
        tb.finish().unwrap();
    }
    let dest = out.join("capped");
    let opts = Options {
        max_bytes: Some(4 << 20),
        ..Default::default()
    };
    let err = extract_with(&arch, &dest, &opts, &mut |_| {}, &|| false).unwrap_err();
    assert_eq!(err, ArchiveError::TooBig);
    let free = out.join("free");
    let st = extract_with(&arch, &free, &Options::default(), &mut |_| {}, &|| false).unwrap();
    assert_eq!((st.files, st.bytes), (2, 6 << 20));
    let _ = fs::remove_dir_all(&out);
}

/// A member that writes more than the extraction may (a private security report: a small archive decoding to gigabytes for the
/// preview) stops it, and leaves no half file; the same archive extracts without a limit.
#[test]
fn a_limit_on_the_bytes_written_stops_the_extraction() {
    let out = tmp("bomb");
    let arch = out.join("bomb.zip");
    {
        let mut zw = zip::ZipWriter::new(File::create(&arch).unwrap());
        let o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("big.bin", o).unwrap();
        zw.write_all(&vec![0u8; 4 << 20]).unwrap();
        zw.finish().unwrap();
    }
    let dest = out.join("capped");
    let opts = Options {
        max_bytes: Some(1 << 20),
        ..Default::default()
    };
    let err = extract_with(&arch, &dest, &opts, &mut |_| {}, &|| false).unwrap_err();
    assert_eq!(err, ArchiveError::TooBig);
    assert!(!dest.join("big.bin").exists(), "no half file");
    let free = out.join("free");
    extract_with(&arch, &free, &Options::default(), &mut |_| {}, &|| false).unwrap();
    assert_eq!(fs::metadata(free.join("big.bin")).unwrap().len(), 4 << 20);
    let _ = fs::remove_dir_all(&out);
}

/// Packs `files` into one solid 7z (its small members are written by the pool).
fn solid_7z(out: &Path, files: &[(String, Vec<u8>)]) -> PathBuf {
    let src = out.join("src");
    for (name, data) in files {
        let p = src.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, data).unwrap();
        File::options()
            .write(true)
            .open(&p)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000))
            .unwrap();
    }
    let top: Vec<PathBuf> = fs::read_dir(&src)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    let arch = out.join("solid.7z");
    compress(&top, &arch, Format::SevenZ, 1, &mut |_| {}, &|| false).unwrap();
    assert!(rarchive::Archive::open(&arch).unwrap().is_solid());
    arch
}

#[test]
fn a_solid_7z_gives_every_file_its_content_date_and_a_free_name() {
    let out = tmp("solid-all");
    let mut files: Vec<(String, Vec<u8>)> = (0..300)
        .map(|i| {
            (
                format!("d{}/f{i}.txt", i % 7),
                format!("file {i} ").repeat(i).into_bytes(),
            )
        })
        .collect();
    files.push((
        "d1/big.bin".into(),
        (0..5_000_000u32).map(|i| (i % 253) as u8).collect(),
    ));
    let arch = solid_7z(&out, &files);
    let dest = out.join("dest");
    for old in ["d3/f10.txt", "d1/big.bin"] {
        fs::create_dir_all(dest.join(old).parent().unwrap()).unwrap();
        fs::write(dest.join(old), b"was here").unwrap();
    }
    let st = extract(&arch, &dest, &mut |_| {}, &|| false).unwrap();
    assert_eq!(
        (st.files, st.bytes, st.renamed),
        (301, files.iter().map(|f| f.1.len() as u64).sum(), 2)
    );
    for (name, data) in &files {
        let got = match name.as_str() {
            "d3/f10.txt" => dest.join("d3/f10 (2).txt"),
            "d1/big.bin" => dest.join("d1/big (2).bin"),
            n => dest.join(n),
        };
        assert!(fs::read(&got).unwrap() == *data, "{name}");
        assert_eq!(
            fs::metadata(&got)
                .unwrap()
                .modified()
                .unwrap()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
            1_700_000_000,
            "{name}"
        );
        // the created time takes the entry time too (issue 4417)
        #[cfg(windows)]
        assert_eq!(
            fs::metadata(&got)
                .unwrap()
                .created()
                .unwrap()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
            1_700_000_000,
            "{name}"
        );
    }
    assert_eq!(fs::read(dest.join("d3/f10.txt")).unwrap(), b"was here");
    assert_eq!(fs::read(dest.join("d1/big.bin")).unwrap(), b"was here");
    let _ = fs::remove_dir_all(&out);
}

/// Issue 4195: Cancel on a 7z of one file. The cancel is asked for after the first megabyte is read; the
/// compression has to end soon after, as cancelled, and leave no archive.
#[test]
fn a_single_file_7z_stops_soon_after_a_cancel() {
    let out = tmp("7z-cancel-one");
    let src = out.join("big.bin");
    // (not all zeros: the encoder must have real work, as a picture or a video gives it)
    let mut data = vec![0u8; 64 << 20];
    let mut x: u32 = 2463534242;
    for b in data.iter_mut() {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *b = x as u8;
    }
    fs::write(&src, &data).unwrap();
    let read = std::cell::Cell::new(0u64);
    let begun = std::time::Instant::now();
    let r = compress(
        std::slice::from_ref(&src),
        &out.join("big.7z"),
        Format::SevenZ,
        5,
        &mut |p| read.set(p.done_bytes),
        &|| read.get() > 1 << 20,
    );
    // (only the early cancel is timed: the late one below reads the whole file first, which takes long on a slow runner)
    let took = begun.elapsed();
    // and when every byte was read already: the encoder is still at work on its last chunks (the card shows 100 %)
    // (the first check after the last byte is the readers' own, at the end of the file: Cancel is pressed after it, as on the card)
    read.set(0);
    let checks_after_full = std::cell::Cell::new(0u32);
    let late_cancel = || {
        if read.get() < 64 << 20 {
            return false;
        }
        checks_after_full.set(checks_after_full.get() + 1);
        checks_after_full.get() > 1
    };
    let r2 = compress(
        std::slice::from_ref(&src),
        &out.join("late.7z"),
        Format::SevenZ,
        5,
        &mut |p| read.set(p.done_bytes),
        &late_cancel,
    );
    let late = r2.expect_err("a cancel after the last read still ends the compression");
    assert!(late == ArchiveError::Cancelled, "{late}");
    assert!(!out.join("late.7z").exists(), "no archive is left");
    let err = r.expect_err("a cancelled compression ends with an error");
    assert!(err == ArchiveError::Cancelled, "{err}");
    assert!(
        took < std::time::Duration::from_secs(10),
        "the cancel took {took:?}"
    );
    assert!(!out.join("big.7z").exists(), "no archive is left");
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn a_limit_a_failed_write_and_a_cancel_stop_a_solid_7z() {
    let out = tmp("solid-stop");
    let arch = solid_7z(
        &out,
        &[
            ("a/one.bin".into(), vec![0; 3 << 20]),
            ("b/two.bin".into(), vec![1; 3 << 20]),
        ],
    );
    let opts = Options {
        max_bytes: Some(4 << 20),
        ..Default::default()
    };
    let err = extract_with(&arch, &out.join("capped"), &opts, &mut |_| {}, &|| false).unwrap_err();
    assert_eq!(err, ArchiveError::TooBig);
    // a folder can't be made where a file is: the pool fails on the last member, after the decoder is done
    let blocked = out.join("blocked");
    fs::create_dir_all(&blocked).unwrap();
    fs::write(blocked.join("b"), b"a file").unwrap();
    let opts = Options {
        only: vec!["a/one.bin".into(), "b/two.bin".into()],
        ..Default::default()
    };
    let err = extract_with(&arch, &blocked, &opts, &mut |_| {}, &|| false).unwrap_err();
    assert!(
        matches!(&err, ArchiveError::Io(text) if text.contains("blocked")),
        "{err:?}"
    );
    let dest = out.join("cancelled");
    let err = extract(&arch, &dest, &mut |_| {}, &|| true).unwrap_err();
    assert!(err == ArchiveError::Cancelled, "{err}");
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
    let _ = fs::remove_dir_all(&out);
}

/// A private security report: a folder of the archive whose name a link already holds in the destination is
/// made under a free name instead; nothing is written through the link. A junction on Windows (no Developer Mode needed), a
/// symbolic link elsewhere.
#[test]
fn extraction_never_writes_through_a_link_already_in_the_destination() {
    let out = tmp("link-in-dest");
    let outside = out.join("outside");
    let dest = out.join("work");
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(&dest).unwrap();
    #[cfg(windows)]
    let linked = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(dest.join("sub"))
        .arg(&outside)
        .output()
        .is_ok_and(|o| o.status.success());
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&outside, dest.join("sub")).is_ok();
    assert!(linked, "the link could be made");
    let arch = out.join("a.zip");
    {
        let mut zw = zip::ZipWriter::new(File::create(&arch).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        zw.add_directory("sub/", o).unwrap();
        zw.start_file("sub/x.txt", o).unwrap();
        zw.write_all(b"data").unwrap();
        zw.start_file("sub/deep/y.txt", o).unwrap();
        zw.write_all(b"data2").unwrap();
        zw.finish().unwrap();
    }
    extract(&arch, &dest, &mut |_| {}, &|| false).unwrap();
    assert_eq!(
        fs::read_dir(&outside).unwrap().count(),
        0,
        "nothing was written through the link"
    );
    assert_eq!(
        fs::read(dest.join("sub (2)").join("x.txt")).unwrap(),
        b"data"
    );
    assert_eq!(
        fs::read(dest.join("sub (2)").join("deep").join("y.txt")).unwrap(),
        b"data2"
    );
    // a tar.gz goes another way (its small members are written by a pool, `parwrite`)
    let tgz = out.join("a.tar.gz");
    {
        let enc = flate2::write::GzEncoder::new(
            File::create(&tgz).unwrap(),
            flate2::Compression::default(),
        );
        let mut tb = tar::Builder::new(enc);
        for (name, data) in [
            ("sub/t.txt", &b"tar1"[..]),
            ("sub/deep/u.txt", &b"tar2"[..]),
        ] {
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(0o644);
            tb.append_data(&mut h, name, data).unwrap();
        }
        tb.into_inner().unwrap().finish().unwrap();
    }
    extract(&tgz, &dest, &mut |_| {}, &|| false).unwrap();
    assert_eq!(
        fs::read_dir(&outside).unwrap().count(),
        0,
        "nothing was written through the link (tar)"
    );
    assert!(
        dest.join("sub (3)").join("t.txt").is_file()
            || dest.join("sub (2)").join("t.txt").is_file(),
        "the tar's members are inside the destination"
    );
    // so do a solid 7z's
    let sz = solid_7z(
        &out,
        &[
            ("sub/s.txt".into(), b"7z1".to_vec()),
            ("sub/deep/v.txt".into(), b"7z2".to_vec()),
        ],
    );
    extract(&sz, &dest, &mut |_| {}, &|| false).unwrap();
    assert_eq!(
        fs::read_dir(&outside).unwrap().count(),
        0,
        "nothing was written through the link (7z)"
    );
    let _ = fs::remove_dir(dest.join("sub"));
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn zip_slip_rejected() {
    let out = tmp("slip");
    let arch = out.join("kotu.zip");
    {
        let mut zw = zip::ZipWriter::new(File::create(&arch).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        zw.start_file("iyi.txt", o).unwrap();
        zw.write_all(b"ok").unwrap();
        zw.start_file("../evil.txt", o).unwrap();
        zw.write_all(b"pwn").unwrap();
        zw.finish().unwrap();
    }
    let dest = out.join("hedef");
    let err = extract(&arch, &dest, &mut |_| {}, &|| false).unwrap_err();
    assert_eq!(err, ArchiveError::DangerousName);
    assert!(!out.join("evil.txt").exists());
    assert!(
        !dest.join("iyi.txt").exists(),
        "doğrulama yazmadan önce yapılmalı"
    );
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn a_zip_whose_names_begin_with_dot_slash_lists_its_items_not_a_dot_folder() {
    // what Windows' `tar -a -c -f x.zip .` writes
    let out = tmp("dotroot");
    let arch = out.join("nokta.zip");
    {
        let mut zw = zip::ZipWriter::new(File::create(&arch).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        zw.add_directory("./", o).unwrap();
        zw.start_file("./a.txt", o).unwrap();
        zw.write_all(b"a").unwrap();
        zw.add_directory("./sub/", o).unwrap();
        zw.start_file("./sub/b.txt", o).unwrap();
        zw.write_all(b"b").unwrap();
        zw.finish().unwrap();
    }
    let names: Vec<String> = list(&arch)
        .unwrap()
        .into_iter()
        .map(|e| e.path.trim_end_matches('/').to_string())
        .collect();
    assert_eq!(names, ["a.txt", "sub", "sub/b.txt"]);
    // a listed name is what extraction takes
    let dest = out.join("hedef");
    let o = Options {
        only: vec!["sub/b.txt".into()],
        ..Default::default()
    };
    extract_with(&arch, &dest, &o, &mut |_| {}, &|| false).unwrap();
    assert_eq!(fs::read(dest.join("sub").join("b.txt")).unwrap(), b"b");
    assert!(!dest.join("a.txt").exists());
    let _ = fs::remove_dir_all(&out);
}

/// A zip whose members have names Windows does not allow is extracted with those characters written as `_`, as Explorer does,
/// not stopped on (Discord #general, 2026-12-16).
#[test]
fn a_zip_with_names_windows_does_not_allow_extracts_with_underscores() {
    let out = tmp("badnames");
    let arch = out.join("bad.zip");
    {
        let mut zw = zip::ZipWriter::new(File::create(&arch).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (name, data) in [
            ("a:b.txt", "1"),
            ("what?.txt", "2"),
            ("dir<x>/q|r*.txt", "3"),
            ("ends.", "4"),
        ] {
            zw.start_file(name, o).unwrap();
            zw.write_all(data.as_bytes()).unwrap();
        }
        zw.finish().unwrap();
    }
    let dest = out.join("dest");
    extract(&arch, &dest, &mut |_| {}, &|| false).unwrap();
    assert_eq!(fs::read(dest.join("a_b.txt")).unwrap(), b"1");
    assert_eq!(fs::read(dest.join("what_.txt")).unwrap(), b"2");
    assert_eq!(
        fs::read(dest.join("dir_x_").join("q_r_.txt")).unwrap(),
        b"3"
    );
    assert_eq!(fs::read(dest.join("ends_")).unwrap(), b"4");
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn characters_windows_does_not_allow_are_written_as_underscores() {
    assert_eq!(legal_chars("a<b>c:d\"e|f?g*h"), "a_b_c_d_e_f_g_h");
    assert_eq!(legal_chars("ad\u{1}\u{1f}"), "ad__");
    assert_eq!(legal_chars("son."), "son_");
    assert_eq!(legal_chars("son . "), "son___");
    assert_eq!(
        legal_chars("Şirket ürün.txt"),
        "Şirket ürün.txt",
        "nothing else is touched"
    );
    assert_eq!(
        sanitize("dir/ya: da?/ad*.txt.").unwrap().unwrap(),
        PathBuf::from("dir").join("ya_ da_").join("ad_.txt_")
    );
    // (a device name stays handled after the characters)
    assert_eq!(
        sanitize("a/NUL:x").unwrap().unwrap(),
        PathBuf::from("a").join("NUL_x")
    );
    // (still refused: leaving the target, and parts of nothing but dots and spaces)
    assert!(sanitize("a/../b").is_err());
    assert!(sanitize("a/ . /b").is_err());
    assert!(sanitize("a\0b").is_err());
}

#[test]
fn sanitize_cases() {
    assert!(sanitize("../x").is_err());
    assert!(sanitize("a/../../x").is_err());
    assert!(sanitize("/etc/passwd").is_err());
    assert!(sanitize("a\\..\\b").is_err());
    assert!(sanitize(".. /x").is_err());
    // (no drive prefix and no stream is written: the colon becomes an underscore, so both stay inside the target)
    assert_eq!(
        sanitize("C:/Windows/x").unwrap().unwrap(),
        PathBuf::from("C_").join("Windows").join("x")
    );
    assert_eq!(
        sanitize("file.txt:stream").unwrap().unwrap(),
        PathBuf::from("file.txt_stream")
    );
    assert_eq!(
        sanitize("./a//b/").unwrap().unwrap(),
        PathBuf::from("a").join("b")
    );
    assert_eq!(sanitize("./").unwrap(), None);
}

#[test]
fn cancel_cleans_up() {
    let root = make_tree();
    let out = tmp("cancel");
    let arch = out.join("x.zip");
    let err = compress(
        std::slice::from_ref(&root),
        &arch,
        Format::Zip,
        5,
        &mut |_| {},
        &|| true,
    )
    .unwrap_err();
    assert!(err == ArchiveError::Cancelled);
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    let _ = fs::remove_dir_all(root.parent().unwrap());
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn gz_and_tar_gz_read() {
    let out = tmp("gz");
    // single .gz
    let gz = out.join("not.txt.gz");
    {
        let mut e = flate2::write::GzEncoder::new(
            File::create(&gz).unwrap(),
            flate2::Compression::default(),
        );
        e.write_all(b"gz icerik").unwrap();
        e.finish().unwrap();
    }
    let l = list(&gz).unwrap();
    assert_eq!((l[0].path.as_str(), l[0].size), ("not.txt", 9));
    let dest = out.join("d");
    extract(&gz, &dest, &mut |_| {}, &|| false).unwrap();
    assert_eq!(fs::read(dest.join("not.txt")).unwrap(), b"gz icerik");

    // tar.gz
    let tgz = out.join("p.tar.gz");
    {
        let enc = flate2::write::GzEncoder::new(
            File::create(&tgz).unwrap(),
            flate2::Compression::default(),
        );
        let mut tb = tar::Builder::new(enc);
        let mut h = tar::Header::new_gnu();
        h.set_size(3);
        h.set_mode(0o644);
        tb.append_data(&mut h, "k/x.txt", &b"abc"[..]).unwrap();
        tb.into_inner().unwrap().finish().unwrap();
    }
    assert_eq!(list(&tgz).unwrap()[0].path, "k/x.txt");
    let dest = smart_extract_dir(&tgz);
    assert_eq!(dest.file_name().unwrap(), "p");
    extract(&tgz, &dest, &mut |_| {}, &|| false).unwrap();
    assert_eq!(fs::read(dest.join("k/x.txt")).unwrap(), b"abc");
    let _ = fs::remove_dir_all(&out);
}

/// `tar -cf a.tar ./a.log` stores the names with a leading "./", plus a "./" root entry: the listing must not show a "." folder.
#[test]
fn tar_listing_drops_dot_slash() {
    let d = tmp("tardot");
    let arch = d.join("a.tar");
    let mut tb = tar::Builder::new(File::create(&arch).unwrap());
    // the names are written into the header as they are (set_path would drop the "./")
    let mut put = |name: &str, dir: bool, data: &[u8]| {
        let mut h = tar::Header::new_gnu();
        h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
        h.set_entry_type(if dir {
            tar::EntryType::Directory
        } else {
            tar::EntryType::Regular
        });
        h.set_size(data.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        tb.append(&h, data).unwrap();
    };
    put("./", true, b"");
    put("./a.log", false, b"abc");
    put("./sub/b.log", false, b"de");
    tb.finish().unwrap();
    let mut paths: Vec<String> = list(&arch).unwrap().into_iter().map(|e| e.path).collect();
    paths.sort();
    assert_eq!(paths, ["a.log", "sub/b.log"]);
    let _ = fs::remove_dir_all(&d);
}

fn pw_opts(p: &str) -> Options {
    Options {
        password: Some(p.to_string()),
        ..Default::default()
    }
}

fn password_roundtrip(format: Format, name: &str) {
    let root = make_tree();
    let out = tmp("pw");
    let arch = out.join(name);
    let co = CompressOptions {
        password: Some("gizli-şifre 1".into()),
        ..Default::default()
    };
    compress_with(
        std::slice::from_ref(&root),
        &arch,
        format,
        5,
        &co,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    assert!(needs_password(&arch).unwrap());

    // no password / wrong password: typed errors, nothing written
    let dest = out.join("d");
    let e = extract(&arch, &dest, &mut |_| {}, &|| false).unwrap_err();
    assert!(e == ArchiveError::PasswordNeeded, "{e:?}");
    let e = extract_with(&arch, &dest, &pw_opts("yanlis"), &mut |_| {}, &|| false).unwrap_err();
    assert!(e == ArchiveError::PasswordWrong, "{e:?}");
    assert!(!dest.join("proje/a.txt").exists());

    // listing: zip names are public; 7z hides them behind the header encryption
    match format {
        Format::Zip => {
            let l = list(&arch).unwrap();
            assert!(l.iter().any(|e| e.path.ends_with("a.txt")));
            // members are marked encrypted (the list shows a lock); folders are not
            assert!(l.iter().filter(|e| !e.is_dir).all(|e| e.encrypted), "{l:?}");
        }
        _ => {
            let e = list(&arch).unwrap_err();
            assert!(e == ArchiveError::PasswordNeeded, "{e:?}");
            let e = list_with(&arch, &pw_opts("yanlis")).unwrap_err();
            assert!(e == ArchiveError::PasswordWrong, "{e:?}");
        }
    }
    let l = list_with(&arch, &pw_opts("gizli-şifre 1")).unwrap();
    assert!(
        l.iter()
            .any(|e| e.path.trim_end_matches('/') == "proje/sub/deep/c.txt"),
        "{l:?}"
    );

    let es = extract_with(
        &arch,
        &dest,
        &pw_opts("gizli-şifre 1"),
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    assert_eq!(es.files, 4);
    assert_same(&root, &dest.join("proje"));
    let _ = fs::remove_dir_all(root.parent().unwrap());
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn zip_password_roundtrip() {
    password_roundtrip(Format::Zip, "p.zip");
}

#[test]
fn sevenz_password_roundtrip() {
    password_roundtrip(Format::SevenZ, "p.7z");
}

/// A 7z with only its content encrypted (7-Zip without "Encrypt file names"): the names list
/// without a password, marked encrypted, and the probe asks for one.
#[test]
fn sevenz_content_only_encrypted() {
    let out = tmp("7zcontent");
    let arch = out.join("c.7z");
    let mut sw = sevenz_rust2::ArchiveWriter::create(&arch).unwrap();
    sw.set_content_methods(sz_content_methods(5, Some("gizli"), false, None));
    sw.set_encrypt_header(false);
    sw.push_archive_entry(
        sevenz_rust2::ArchiveEntry::new_file("a.txt"),
        Some(&b"merhaba"[..]),
    )
    .unwrap();
    sw.finish().unwrap();
    assert!(needs_password(&arch).unwrap());
    let l = list(&arch).unwrap();
    assert!(l.iter().any(|e| e.path == "a.txt" && e.encrypted), "{l:?}");
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn zip_zipcrypto_read() {
    // Legacy ZipCrypto archive (what older tools write).
    let out = tmp("zc");
    let arch = out.join("z.zip");
    {
        let mut zw = zip::ZipWriter::new(File::create(&arch).unwrap());
        use zip::unstable::write::FileOptionsExt;
        let o = zip::write::SimpleFileOptions::default()
            .with_deprecated_encryption(b"pw")
            .unwrap();
        zw.start_file("x.txt", o).unwrap();
        zw.write_all(b"zipcrypto icerik").unwrap();
        zw.finish().unwrap();
    }
    assert!(needs_password(&arch).unwrap());
    let e = extract(&arch, &out.join("d"), &mut |_| {}, &|| false).unwrap_err();
    assert!(e == ArchiveError::PasswordNeeded);
    let e = extract_with(
        &arch,
        &out.join("d"),
        &pw_opts("nope"),
        &mut |_| {},
        &|| false,
    )
    .unwrap_err();
    assert!(e == ArchiveError::PasswordWrong, "{e:?}");
    extract_with(&arch, &out.join("d"), &pw_opts("pw"), &mut |_| {}, &|| {
        false
    })
    .unwrap();
    assert_eq!(fs::read(out.join("d/x.txt")).unwrap(), b"zipcrypto icerik");
    let _ = fs::remove_dir_all(&out);
}

/// The password is checked up front (ZIP lists fine without one, so a listing can't tell).
#[test]
fn check_password_zip_and_7z() {
    let root = make_tree();
    for (fmt, name) in [(Format::Zip, "c.zip"), (Format::SevenZ, "c.7z")] {
        let out = tmp("chk");
        let arch = out.join(name);
        let co = CompressOptions {
            password: Some("doğru".into()),
            ..Default::default()
        };
        compress_with(
            std::slice::from_ref(&root),
            &arch,
            fmt,
            5,
            &co,
            &mut |_| {},
            &|| false,
        )
        .unwrap();
        check_password(&arch, &pw_opts("doğru")).unwrap();
        let e = check_password(&arch, &pw_opts("yanlış")).unwrap_err();
        assert!(e == ArchiveError::PasswordWrong, "{name}: {e:?}");
        let _ = fs::remove_dir_all(&out);
    }
}

#[test]
fn password_unsupported_for_tar_zst_and_plain_probe() {
    let root = make_tree();
    let out = tmp("pwz");
    let co = CompressOptions {
        password: Some("x".into()),
        ..Default::default()
    };
    let e = compress_with(
        std::slice::from_ref(&root),
        &out.join("a.tar.zst"),
        Format::TarZst,
        5,
        &co,
        &mut |_| {},
        &|| false,
    )
    .unwrap_err();
    assert!(matches!(e, ArchiveError::Unsupported(Some(_))), "{e:?}");
    assert!(!out.join("a.tar.zst").exists());
    compress(
        std::slice::from_ref(&root),
        &out.join("a.7z"),
        Format::SevenZ,
        3,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    compress(
        std::slice::from_ref(&root),
        &out.join("a.zip"),
        Format::Zip,
        3,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    assert!(
        !needs_password(&out.join("a.7z")).unwrap() && !needs_password(&out.join("a.zip")).unwrap()
    );
    let _ = fs::remove_dir_all(root.parent().unwrap());
    let _ = fs::remove_dir_all(&out);
}

/// Splits `file` into `n` parts `<stem>.001`, `.002`, ... in `dir`; returns the first part.
fn split_into(file: &Path, dir: &Path, stem: &str, n: usize) -> PathBuf {
    let data = fs::read(file).unwrap();
    let chunk = data.len().div_ceil(n);
    for (i, c) in data.chunks(chunk).enumerate() {
        fs::write(dir.join(format!("{stem}.{:03}", i + 1)), c).unwrap();
    }
    dir.join(format!("{stem}.001"))
}

fn split_roundtrip(format: Format, name: &str, split_stem: &str, password: Option<&str>) {
    let root = make_tree();
    let out = tmp("split");
    let arch = out.join(name);
    let co = CompressOptions {
        password: password.map(str::to_string),
        ..Default::default()
    };
    compress_with(
        std::slice::from_ref(&root),
        &arch,
        format,
        0,
        &co,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let parts = out.join("parts");
    fs::create_dir_all(&parts).unwrap();
    let first = split_into(&arch, &parts, split_stem, 3);
    assert_eq!(volume_set(&first).len(), 3);
    assert_eq!(
        volume_set(&parts.join(format!("{split_stem}.002"))).len(),
        3
    );
    assert!(is_supported(&first), "{first:?}");
    assert!(!is_supported(&parts.join(format!("{split_stem}.002"))));
    let opts = Options {
        password: password.map(str::to_string),
        ..Default::default()
    };
    let l = list_with(&first, &opts).unwrap();
    assert!(
        l.iter()
            .any(|e| e.path.trim_end_matches('/') == "proje/sub/b.txt"),
        "{l:?}"
    );
    let dest = out.join("d");
    let es = extract_with(&first, &dest, &opts, &mut |_| {}, &|| false).unwrap();
    assert_eq!(es.files, 4);
    assert_same(&root, &dest.join("proje"));
    assert_eq!(needs_password(&first).unwrap(), password.is_some());
    let _ = fs::remove_dir_all(root.parent().unwrap());
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn split_7z_volumes() {
    split_roundtrip(Format::SevenZ, "a.7z", "a.7z", None);
}

#[test]
fn split_zip_volumes() {
    split_roundtrip(Format::Zip, "a.zip", "a.zip", None);
}

#[test]
fn split_name_without_inner_extension_uses_magic() {
    split_roundtrip(Format::SevenZ, "a.7z", "yedek", None);
    split_roundtrip(Format::Zip, "a.zip", "yedek", None);
}

#[test]
fn split_encrypted_volumes() {
    split_roundtrip(Format::SevenZ, "a.7z", "s.7z", Some("pw 1"));
    split_roundtrip(Format::Zip, "a.zip", "s.zip", Some("pw 1"));
}

#[test]
fn split_tar_zst_volumes_and_extract_dir_name() {
    let root = make_tree();
    let out = tmp("splittar");
    let arch = out.join("t.tar.zst");
    compress(
        std::slice::from_ref(&root),
        &arch,
        Format::TarZst,
        3,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let first = split_into(&arch, &out, "t.tar.zst", 2);
    assert_eq!(
        smart_extract_dir(&first)
            .file_name()
            .unwrap()
            .to_string_lossy(),
        "t"
    );
    let dest = out.join("d");
    assert_eq!(
        extract(&first, &dest, &mut |_| {}, &|| false)
            .unwrap()
            .files,
        4
    );
    assert_same(&root, &dest.join("proje"));
    let _ = fs::remove_dir_all(root.parent().unwrap());
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn volume_reader_seek_and_read() {
    let out = tmp("vr");
    fs::write(out.join("x.001"), b"0123").unwrap();
    fs::write(out.join("x.002"), b"").unwrap();
    fs::write(out.join("x.003"), b"456789").unwrap();
    let set = volume_set(&out.join("x.001"));
    assert_eq!(set.len(), 3);
    let mut r = volume::VolumeReader::open(&set).unwrap();
    let mut all = Vec::new();
    r.read_to_end(&mut all).unwrap();
    assert_eq!(all, b"0123456789");
    r.seek(SeekFrom::Start(3)).unwrap();
    let mut b = [0u8; 3];
    r.read_exact(&mut b).unwrap();
    assert_eq!(&b, b"345");
    assert_eq!(r.seek(SeekFrom::End(-2)).unwrap(), 8);
    let mut t = Vec::new();
    r.read_to_end(&mut t).unwrap();
    assert_eq!(t, b"89");
    let _ = fs::remove_dir_all(&out);
}

// RAR fixtures are generated by the tiny RAR 5 "store" writer in rar::fixture (no UnRAR
// binary / network needed). Encrypted RAR cannot be generated here, so password handling
// for RAR is covered only by the error mapping, not by a round trip.
#[test]
fn rar_list_extract_single_volume() {
    use rar::fixture::{Item, volume};
    let out = tmp("rar");
    let arch = out.join("proje.rar");
    let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    fs::write(
        &arch,
        volume(
            &[
                Item::Dir("proje"),
                Item::File("proje/a.txt", b"merhaba rar"),
                Item::Dir("proje/sub"),
                Item::File("proje/sub/b\u{15f}.bin", &big),
            ],
            0,
            false,
        ),
    )
    .unwrap();
    assert!(is_supported(&arch));
    assert!(!needs_password(&arch).unwrap());
    let l = list(&arch).unwrap();
    assert_eq!(l.len(), 4, "{l:?}");
    assert!(l.iter().any(|e| e.path == "proje" && e.is_dir));
    let b = l
        .iter()
        .find(|e| e.path == "proje/sub/b\u{15f}.bin")
        .unwrap();
    assert_eq!((b.size, b.is_dir), (300_000, false));

    let dest = smart_extract_dir(&arch);
    assert_eq!(dest.file_name().unwrap(), "proje");
    let es = extract(&arch, &dest, &mut |_| {}, &|| false).unwrap();
    assert_eq!(es.files, 2);
    assert_eq!(fs::read(dest.join("proje/a.txt")).unwrap(), b"merhaba rar");
    assert_eq!(fs::read(dest.join("proje/sub/b\u{15f}.bin")).unwrap(), big);
    // never overwrite
    let es = extract(&arch, &dest, &mut |_| {}, &|| false).unwrap();
    assert_eq!(es.renamed, 2);
    assert!(dest.join("proje/a (2).txt").exists());
    // cancellation leaves no temp / partial files
    let c = extract(&arch, &out.join("c"), &mut |_| {}, &|| true).unwrap_err();
    assert!(c == ArchiveError::Cancelled, "{c:?}");
    let _ = fs::remove_dir_all(&out);
}

/// Encrypted RAR 4 through rarchive: there is no check value, yet a wrong password is still
/// refused up front (a small member is decoded to tell) and nothing gets written.
#[test]
fn rar4_encrypted_via_rarchive() {
    // made by the rars crate, checked with UnRAR (rarchive's tests/data/rar4/enc.rar)
    let arch = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/rar4-enc.rar");
    let pw = |p: &str| Options {
        password: Some(p.into()),
        ..Default::default()
    };
    assert!(needs_password(&arch).unwrap());
    let e = check_password(&arch, &pw("yanlış")).unwrap_err();
    assert_eq!(e, ArchiveError::PasswordWrong, "{e:?}");
    let out = tmp("rar4enc");
    let e = extract_with(&arch, &out, &pw("yanlış"), &mut |_| {}, &|| false).unwrap_err();
    assert_eq!(e, ArchiveError::PasswordWrong, "{e:?}");
    assert!(
        fs::read_dir(&out).map_or(true, |mut d| d.next().is_none()),
        "nothing written"
    );
    check_password(&arch, &pw("parola ✓ 123")).unwrap();
    let es = extract_with(&arch, &out, &pw("parola ✓ 123"), &mut |_| {}, &|| false).unwrap();
    assert!(es.files >= 1);
    let _ = fs::remove_dir_all(&out);
}

/// Encrypted RAR 5 through rarchive: password asked, checked up front, contents right.
#[test]
fn rar_encrypted_via_rarchive() {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/generated");
    let pw = |p: &str| Options {
        password: Some(p.into()),
        ..Default::default()
    };
    for name in ["enc-files.rar", "enc-solid-headers.rar"] {
        let arch = corpus.join(name);
        assert!(needs_password(&arch).unwrap(), "{name}");
        let out = tmp("rarenc");
        let e = extract_with(&arch, &out, &Options::default(), &mut |_| {}, &|| false).unwrap_err();
        assert_eq!(e, ArchiveError::PasswordNeeded, "{name}: {e:?}");
        let e = check_password(&arch, &pw("yanlış")).unwrap_err();
        assert_eq!(e, ArchiveError::PasswordWrong, "{name}: {e:?}");
        let e = extract_with(&arch, &out, &pw("yanlış"), &mut |_| {}, &|| false).unwrap_err();
        assert_eq!(e, ArchiveError::PasswordWrong, "{name}: {e:?}");
        assert!(
            fs::read_dir(&out).map_or(true, |mut d| d.next().is_none()),
            "{name}: wrote files with a wrong password"
        );
        check_password(&arch, &pw("şifre 123")).unwrap();
        let es = extract_with(&arch, &out, &pw("şifre 123"), &mut |_| {}, &|| false).unwrap();
        assert_eq!(es.files, 3, "{name}");
        for f in ["a.txt", "klasör/b.bin", "klasör/boş.txt"] {
            assert_eq!(
                fs::read(out.join(f)).unwrap(),
                fs::read(corpus.join("src").join(f)).unwrap(),
                "{name}: {f}"
            );
        }
        let _ = fs::remove_dir_all(&out);
    }
}

/// Members split across volumes (and an encrypted set) through rarchive, from a middle volume.
#[test]
fn rar_split_volumes_via_rarchive() {
    let vols = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/volumes");
    for (open, pw) in [
        ("vol.part2.rar", None),
        ("vol-solid.r00", None),
        ("vol-enc.part3.rar", Some("parça şifresi")),
    ] {
        let out = tmp("rarvol");
        let opts = Options {
            password: pw.map(Into::into),
            ..Default::default()
        };
        let es = extract_with(&vols.join(open), &out, &opts, &mut |_| {}, &|| false).unwrap();
        assert_eq!(es.files, 3, "{open}");
        for f in ["gürültü.bin", "metin.txt", "küçük.txt"] {
            assert_eq!(
                fs::read(out.join(f)).unwrap(),
                fs::read(vols.join("src").join(f)).unwrap(),
                "{open}: {f}"
            );
        }
        let _ = fs::remove_dir_all(&out);
    }
}

#[test]
fn rar_multi_volume_part_naming() {
    use rar::fixture::{Item, volume};
    let out = tmp("rarmv");
    fs::write(
        out.join("m.part1.rar"),
        volume(&[Item::File("bir.txt", b"1")], 0, true),
    )
    .unwrap();
    fs::write(
        out.join("m.part2.rar"),
        volume(&[Item::File("iki.txt", b"22")], 1, false),
    )
    .unwrap();
    for open in ["m.part1.rar", "m.part2.rar"] {
        let p = out.join(open);
        assert!(is_supported(&p));
        let names: Vec<String> = list(&p).unwrap().into_iter().map(|e| e.path).collect();
        assert_eq!(names, ["bir.txt", "iki.txt"], "{open}");
    }
    assert_eq!(volume_set(&out.join("m.part2.rar")).len(), 2);
    assert_eq!(
        smart_extract_dir(&out.join("m.part1.rar"))
            .file_name()
            .unwrap(),
        "m"
    );
    let dest = out.join("d");
    assert_eq!(
        extract(&out.join("m.part2.rar"), &dest, &mut |_| {}, &|| false)
            .unwrap()
            .files,
        2
    );
    assert_eq!(fs::read(dest.join("iki.txt")).unwrap(), b"22");
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn rar_old_style_volume_names() {
    use rar::fixture::{Item, volume};
    let out = tmp("rarold");
    fs::write(
        out.join("o.rar"),
        volume(&[Item::File("a.txt", b"a")], 0, true),
    )
    .unwrap();
    fs::write(
        out.join("o.r00"),
        volume(&[Item::File("b.txt", b"b")], 1, false),
    )
    .unwrap();
    assert_eq!(volume_set(&out.join("o.r00")).len(), 2);
    assert_eq!(volume_set(&out.join("o.rar")).len(), 2);
    assert!(is_supported(&out.join("o.r00")));
    let names: Vec<String> = list(&out.join("o.r00"))
        .unwrap()
        .into_iter()
        .map(|e| e.path)
        .collect();
    assert_eq!(names, ["a.txt", "b.txt"]);
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn rar_garbage_is_an_error_not_a_panic() {
    let out = tmp("rarbad");
    fs::write(out.join("kotu.rar"), b"bu bir rar degil").unwrap();
    assert!(list(&out.join("kotu.rar")).is_err());
    let e = extract(&out.join("kotu.rar"), &out.join("d"), &mut |_| {}, &|| {
        false
    })
    .unwrap_err();
    assert_eq!(e, ArchiveError::Damaged(None));
    let _ = fs::remove_dir_all(&out);
}

/// What can't be opened says why, in the user's words, and writes nothing.
#[test]
fn rar_refusals_explain_themselves() {
    let out = tmp("rarwhy");
    // a set with its last part missing
    let vols = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/volumes");
    for f in ["vol.part1.rar", "vol.part2.rar"] {
        fs::copy(vols.join(f), out.join(f)).unwrap();
    }
    let dest = out.join("d");
    let e = extract(&out.join("vol.part1.rar"), &dest, &mut |_| {}, &|| false).unwrap_err();
    assert_eq!(e, ArchiveError::Damaged(None));
    assert!(
        !dest.exists() || fs::read_dir(&dest).unwrap().next().is_none(),
        "nothing written"
    );
    // the names still list
    assert!(!list(&out.join("vol.part1.rar")).unwrap().is_empty());

    // RAR 1.3 / 1.4 (signature "RE~^")
    let mut old = b"RE~^".to_vec();
    old.extend_from_slice(&[0u8; 64]);
    fs::write(out.join("eski.rar"), &old).unwrap();
    let e = extract(&out.join("eski.rar"), &out.join("d2"), &mut |_| {}, &|| {
        false
    })
    .unwrap_err();
    assert_eq!(e, ArchiveError::Unsupported(Some(messages::OLD_RAR.into())));
    let _ = fs::remove_dir_all(&out);
}

/// Builds a tiny ISO with hadris-iso's writer (dev-dependency only).
fn make_iso(path: &Path, joliet: bool, rock_ridge: bool) -> Vec<u8> {
    use hadris_fs::{Content, Node, Tree};
    use hadris_iso::{IsoId, IsoOptions};
    let big: Vec<u8> = (0..100_000u32).map(|i| (i % 253) as u8).collect();
    let mut tree = Tree::new();
    tree.insert("readme.txt", Node::file(Content::bytes("merhaba iso")))
        .unwrap();
    tree.insert("docs/big.bin", Node::file(Content::bytes(big.clone())))
        .unwrap();
    tree.insert(
        "docs/T\u{fc}rk\u{e7}e uzun dosya ad\u{131}.txt",
        Node::file(Content::bytes("uzun ad")),
    )
    .unwrap();
    tree.insert("bos", Node::dir()).unwrap();
    tree.insert("a/b/c/derin.txt", Node::file(Content::bytes("derin")))
        .unwrap();
    let mut o = IsoOptions::default().with_id(IsoId::Volume, "TEST");
    if joliet {
        o = o.with_joliet();
    }
    if rock_ridge {
        o = o.with_rock_ridge();
    }
    let file = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
        .unwrap();
    hadris_iso::sync::write(
        hadris_storage::host::FileDevice::new(file).unwrap(),
        &tree,
        &o,
    )
    .unwrap();
    big
}

fn check_iso(first: &Path, big: &[u8], long_names: bool) {
    let l = list(first).unwrap();
    let find = |n: &str| l.iter().find(|e| e.path.eq_ignore_ascii_case(n));
    assert!(find("docs").is_some_and(|e| e.is_dir), "{l:?}");
    assert!(find("bos").is_some_and(|e| e.is_dir), "{l:?}");
    assert_eq!(
        find("docs/big.bin").map(|e| (e.size, e.is_dir)),
        Some((100_000, false)),
        "{l:?}"
    );
    assert!(find("a/b/c/derin.txt").is_some(), "{l:?}");
    let long = "docs/T\u{fc}rk\u{e7}e uzun dosya ad\u{131}.txt";
    assert_eq!(find(long).is_some(), long_names, "{l:?}");
    assert!(l.iter().all(|e| !e.path.contains(';')), "{l:?}");

    let out = first.parent().unwrap().join("cikti");
    let es = extract(first, &out, &mut |_| {}, &|| false).unwrap();
    assert_eq!(es.files, 4);
    let docs = fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_lowercase())
        .collect::<Vec<_>>();
    assert!(docs.contains(&"docs".to_string()), "{docs:?}");
    let docs_dir = fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .eq_ignore_ascii_case("docs")
        })
        .unwrap();
    let bigf = fs::read_dir(&docs_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .eq_ignore_ascii_case("big.bin")
        })
        .unwrap();
    assert_eq!(fs::read(bigf).unwrap(), big);
    // never overwrite
    let es2 = extract(first, &out, &mut |_| {}, &|| false).unwrap();
    assert_eq!(es2.renamed, es.files);
}

#[test]
fn iso_joliet_and_rock_ridge_and_primary() {
    for (joliet, rr, long) in [
        (true, false, true),
        (true, true, true),
        (false, false, false),
    ] {
        let out = tmp("iso");
        let iso = out.join("disk.iso");
        let big = make_iso(&iso, joliet, rr);
        assert!(is_supported(&iso));
        check_iso(&iso, &big, long);
        if joliet && !rr {
            // exact long Unicode name survives
            let l = list(&iso).unwrap();
            assert!(
                l.iter()
                    .any(|e| e.path == "docs/T\u{fc}rk\u{e7}e uzun dosya ad\u{131}.txt"),
                "{l:?}"
            );
        }
        let _ = fs::remove_dir_all(&out);
    }
}

#[test]
fn iso_split_volumes() {
    let out = tmp("isosplit");
    let iso = out.join("disk.iso");
    let big = make_iso(&iso, true, false);
    let parts = out.join("p");
    fs::create_dir_all(&parts).unwrap();
    let first = split_into(&iso, &parts, "disk.iso", 3);
    check_iso(&first, &big, true);
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn udf_only_image_in_iso_file() {
    use hadris_fs::{Content, Node, Tree};
    use hadris_udf::{UdfId, UdfOptions};
    let out = tmp("udf");
    let mut tree = Tree::new();
    tree.insert(
        "Windows Kurulum/sources/install.wim",
        Node::file(Content::bytes(vec![9u8; 50_000])),
    )
    .unwrap();
    tree.insert("T\u{fc}rk\u{e7}e.txt", Node::file(Content::bytes("udf")))
        .unwrap();
    let o = UdfOptions::default().with_id(UdfId::Volume, "UDFTEST");
    let file = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(out.join("w.iso"))
        .unwrap();
    hadris_udf::sync::write(
        hadris_storage::host::FileDevice::new(file).unwrap(),
        &tree,
        &o,
    )
    .unwrap();
    let l = list(&out.join("w.iso")).unwrap();
    assert!(
        l.iter()
            .any(|e| e.path == "Windows Kurulum/sources/install.wim" && e.size == 50_000),
        "{l:?}"
    );
    assert!(l.iter().any(|e| e.path == "T\u{fc}rk\u{e7}e.txt"), "{l:?}");
    let es = extract(&out.join("w.iso"), &out.join("d"), &mut |_| {}, &|| false).unwrap();
    assert_eq!(es.files, 2);
    assert_eq!(
        fs::read(out.join("d/Windows Kurulum/sources/install.wim")).unwrap(),
        vec![9u8; 50_000]
    );
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn iso_garbage_is_an_error() {
    let out = tmp("isobad");
    fs::write(out.join("x.iso"), vec![7u8; 100_000]).unwrap();
    assert!(list(&out.join("x.iso")).is_err());
    let _ = fs::remove_dir_all(&out);
}

// ------------------------------------------------------------ editing

#[test]
fn single_bz2_file() {
    let d = tmp("bz2one");
    let arch = d.join("not defteri.txt.bz2");
    let data: Vec<u8> = (0..200_000u32).map(|i| (i % 97) as u8).collect();
    let mut enc =
        bzip2::write::BzEncoder::new(fs::File::create(&arch).unwrap(), bzip2::Compression::new(9));
    std::io::Write::write_all(&mut enc, &data).unwrap();
    enc.finish().unwrap();
    assert!(is_supported(&arch));
    let out = d.join("çıktı");
    extract(&arch, &out, &mut |_| {}, &|| false).unwrap();
    assert_eq!(fs::read(out.join("not defteri.txt")).unwrap(), data);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn formats_listed() {
    assert!(formats().contains(&"7z") && formats().contains(&"tar.zst"));
    assert!(is_supported(Path::new("a.TAR.GZ")) && !is_supported(Path::new("a.docx")));
    for zip in ["burp.jar", "app.APK", "pkg.1.0.nupkg", "ext.vsix"] {
        assert_eq!(kind_of(Path::new(zip)), Some(Kind::Zip), "{zip}");
    }
}
