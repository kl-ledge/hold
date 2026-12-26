// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/edit.rs at 00303a5 (its tests), adapted for Hold.

use super::*;
use crate::tests::{Options, extract_with, list_with, tmp};
use crate::{CompressOptions, Format, compress_with};
use std::fs;

/// proje/{a.txt, sub/b.txt, sub/deep/c.txt, empty/}, as `name` in a folder of its own.
fn build(name: &str, password: Option<&str>) -> (PathBuf, PathBuf) {
    let out = tmp("edit");
    let root = out.join("src").join("proje");
    fs::create_dir_all(root.join("sub/deep")).unwrap();
    fs::create_dir_all(root.join("empty")).unwrap();
    fs::write(root.join("a.txt"), b"merhaba").unwrap();
    fs::write(root.join("sub/b.txt"), "ikinci ".repeat(300)).unwrap();
    fs::write(root.join("sub/deep/c.txt"), "çğüşiö").unwrap();
    let arch = out.join(name);
    let format = match name.rsplit_once('.').map(|(_, e)| e) {
        Some("zip") => Some(Format::Zip),
        Some("7z") => Some(Format::SevenZ),
        Some("zst") => Some(Format::TarZst),
        Some("gz") => Some(Format::TarGz),
        Some("tar") => Some(Format::Tar),
        _ => None,
    };
    match format {
        Some(format) => {
            let co = CompressOptions {
                password: password.map(String::from),
                ..Default::default()
            };
            let made = compress_with(&[root], &arch, format, 5, &co, &mut |_| {}, &|| false);
            assert_eq!(made.unwrap().path, arch);
        }
        // (Hold writes neither: built here)
        None => {
            let file = fs::File::create(&arch).unwrap();
            let w: Box<dyn std::io::Write> = if name.ends_with(".xz") {
                let o = lzma_rust2::XzOptions::with_preset(6);
                Box::new(lzma_rust2::XzWriter::new(file, o).unwrap().auto_finish())
            } else {
                let level = bzip2::Compression::new(6);
                Box::new(bzip2::write::BzEncoder::new(file, level))
            };
            let mut tb = tar::Builder::new(w);
            tb.append_dir_all("proje", &root).unwrap();
            tb.into_inner().unwrap().flush().unwrap();
        }
    }
    (out, arch)
}

fn opts(password: Option<&str>) -> Options {
    Options {
        password: password.map(String::from),
        ..Default::default()
    }
}

fn secret(password: Option<&str>) -> Option<Secret> {
    password.map(Secret::new)
}

fn names(arch: &Path, password: Option<&str>) -> Vec<String> {
    let mut v: Vec<String> = list_with(arch, &opts(password))
        .unwrap()
        .into_iter()
        .map(|e| e.path)
        .collect();
    v.sort();
    v
}

/// What is in the folder of the archive, but the sources.
fn beside(out: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(out)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n != "src" && n != "x" && n != "y")
        .collect();
    v.sort();
    v
}

fn no_progress() -> impl FnMut(Progress) {
    |_| {}
}

fn extracted(arch: &Path, out: &Path, password: Option<&str>) -> PathBuf {
    let dest = out.join("x");
    let _ = fs::remove_dir_all(&dest);
    extract_with(arch, &dest, &opts(password), &mut |_| {}, &|| false).unwrap();
    dest
}

const EDITABLE: [&str; 7] = [
    "t.zip",
    "t.7z",
    "t.tar",
    "t.tar.gz",
    "t.tar.zst",
    "t.tar.xz",
    "t.tar.bz2",
];

#[test]
fn only_zips_7z_and_tars_are_editable() {
    for name in EDITABLE
        .iter()
        .chain(&["a.jar", "b.TGZ", "c.tbz2", "d.txz"])
    {
        assert!(is_editable(Path::new(name)), "{name}");
    }
    for name in [
        "t.rar",
        "t.iso",
        "t.gz",
        "t.xz",
        "t.zst",
        "t.bz2",
        "t.7z.001",
        "t.zip.001",
        "t.001",
        "t.txt",
        "t.part1.rar",
    ] {
        assert!(!is_editable(Path::new(name)), "{name}");
    }
}

#[test]
fn every_editable_format_takes_the_four_edits() {
    for name in EDITABLE {
        let (out, arch) = build(name, None);
        let more = out.join("src").join("yeni.txt");
        fs::write(&more, b"yeni dosya").unwrap();

        let st = add(
            &arch,
            &[more],
            "proje/sub",
            None,
            &mut no_progress(),
            &|| false,
        )
        .unwrap();
        assert_eq!(
            (st.added_files, st.added_dirs, st.renamed),
            (1, 0, 0),
            "{name}"
        );
        let st = rename(
            &arch,
            "proje/a.txt",
            "z.txt",
            None,
            &mut no_progress(),
            &|| false,
        );
        assert_eq!(st.unwrap().renamed, 1, "{name}");
        let st = rename(&arch, "proje/sub", "alt", None, &mut no_progress(), &|| {
            false
        });
        assert!(
            st.unwrap().renamed >= 3,
            "{name}: the folder and what is in it"
        );
        let gone = ["proje/empty".to_string()];
        let st = delete(&arch, &gone, None, &mut no_progress(), &|| false).unwrap();
        assert_eq!(st.removed, 1, "{name}");
        create_dir(
            &arch,
            "proje/alt",
            "yeni klasör",
            None,
            &mut no_progress(),
            &|| false,
        )
        .unwrap();

        let n = names(&arch, None);
        let want = [
            "proje",
            "proje/alt",
            "proje/alt/b.txt",
            "proje/alt/deep",
            "proje/alt/deep/c.txt",
            "proje/alt/yeni klasör",
            "proje/alt/yeni.txt",
            "proje/z.txt",
        ];
        assert_eq!(n, want, "{name}");
        let dest = extracted(&arch, &out, None);
        let read = |p: &str| fs::read(dest.join(p)).unwrap();
        assert_eq!(read("proje/z.txt"), b"merhaba", "{name}");
        assert_eq!(
            read("proje/alt/b.txt"),
            "ikinci ".repeat(300).as_bytes(),
            "{name}"
        );
        assert_eq!(read("proje/alt/deep/c.txt"), "çğüşiö".as_bytes(), "{name}");
        assert_eq!(read("proje/alt/yeni.txt"), b"yeni dosya", "{name}");
        assert!(dest.join("proje/alt/yeni klasör").is_dir(), "{name}");
        assert_eq!(beside(&out), [name], "{name}: nothing is left beside it");
    }
}

#[test]
fn an_added_name_that_is_taken_gets_a_number() {
    let (out, arch) = build("t.zip", None);
    let src = out.join("src");
    fs::create_dir_all(src.join("other/sub")).unwrap();
    fs::write(src.join("other/a.txt"), b"other a").unwrap();
    fs::write(src.join("other/sub/x"), b"x").unwrap();
    let st = add(
        &arch,
        &[src.join("other/a.txt"), src.join("other/sub")],
        "proje",
        None,
        &mut no_progress(),
        &|| false,
    )
    .unwrap();
    assert_eq!((st.added_files, st.added_dirs, st.renamed), (2, 1, 2));
    let n = names(&arch, None);
    for want in [
        "proje/a (2).txt",
        "proje/sub (2)",
        "proje/sub (2)/x",
        "proje/a.txt",
    ] {
        assert!(n.contains(&want.to_string()), "{want}: {n:?}");
    }
}

#[test]
fn names_that_windows_refuses_or_that_leave_the_archive_are_refused() {
    let (_out, arch) = build("t.zip", None);
    let before = fs::read(&arch).unwrap();
    let bad_name = Err(ArchiveError::Io(messages::BAD_NAME.into()));
    for bad in [
        "",
        ".",
        "..",
        "a/b",
        r"a\b",
        "a:b",
        "a*",
        "a?",
        "a\"",
        "a<",
        "a>",
        "a|",
        "a.",
        "a ",
        "a\u{1}b", // and the names of Windows' devices, with any extension
        "CON",
        "nul",
        "NUL.txt",
        "aux.tar.gz",
        "Prn",
        "com1",
        "COM0",
        "Lpt9.log",
        "COM¹",
        "conin$",
        "CONOUT$.x",
    ] {
        let r = rename(&arch, "proje/a.txt", bad, None, &mut no_progress(), &|| {
            false
        });
        assert_eq!(r, bad_name, "rename to {bad:?}");
        let r = create_dir(&arch, "proje", bad, None, &mut no_progress(), &|| false);
        assert_eq!(r, bad_name, "folder {bad:?}");
    }
    for dir in [
        "../x",
        "proje/../..",
        "/proje",
        r"\proje",
        "C:/proje",
        r"\\server\share",
    ] {
        let r = create_dir(&arch, dir, "n", None, &mut no_progress(), &|| false);
        assert_eq!(r, bad_name, "in {dir:?}");
        let r = add(
            &arch,
            std::slice::from_ref(&arch),
            dir,
            None,
            &mut no_progress(),
            &|| false,
        );
        assert_eq!(r, bad_name, "add in {dir:?}");
    }
    assert_eq!(fs::read(&arch).unwrap(), before);
}

#[test]
fn names_near_those_of_devices_are_taken() {
    let (_out, arch) = build("t.zip", None);
    let good = [
        "CONSOLE",
        "com10",
        "lpt",
        "nul-x.txt",
        "my con.txt",
        "con.d",
    ];
    for name in &good[..5] {
        create_dir(&arch, "proje", name, None, &mut no_progress(), &|| false).unwrap();
    }
    let n = names(&arch, None);
    for name in &good[..5] {
        assert!(n.contains(&format!("proje/{name}")), "{name}");
    }
    // (but `con.d` is CON: Windows reads the name before the first dot)
    let r = create_dir(&arch, "proje", good[5], None, &mut no_progress(), &|| false);
    assert_eq!(r, Err(ArchiveError::Io(messages::BAD_NAME.into())));
}

/// A tar holding `d/a.txt` and `d/b.txt`, a hard link to it: what `b.txt` holds is stored under
/// `a.txt` only.
fn hard_linked_tar() -> (PathBuf, PathBuf) {
    let out = tmp("edit-hard-link");
    let arch = out.join("t.tar");
    let mut tb = tar::Builder::new(fs::File::create(&arch).unwrap());
    let mut h = tar::Header::new_gnu();
    h.set_size(5);
    h.set_mode(0o644);
    h.set_entry_type(tar::EntryType::Regular);
    tb.append_data(&mut h, "d/a.txt", &b"hello"[..]).unwrap();
    let mut l = tar::Header::new_gnu();
    l.set_size(0);
    l.set_mode(0o644);
    l.set_entry_type(tar::EntryType::Link);
    tb.append_link(&mut l, "d/b.txt", "d/a.txt").unwrap();
    tb.into_inner().unwrap();
    (out, arch)
}

/// The hard links of a tar, `(link, target)`.
fn hard_links(arch: &Path) -> Vec<(String, String)> {
    let mut ar = tar::Archive::new(fs::File::open(arch).unwrap());
    let all = ar.entries().unwrap().map(|e| e.unwrap());
    all.filter(|e| e.header().entry_type().is_hard_link())
        .map(|e| {
            let link = e.path().unwrap().to_string_lossy().into_owned();
            let target = e
                .link_name()
                .unwrap()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            (link, target)
        })
        .collect()
}

#[test]
fn a_hard_link_of_a_tar_follows_its_target_renamed() {
    let (_out, arch) = hard_linked_tar();
    rename(&arch, "d", "e", None, &mut no_progress(), &|| false).unwrap();
    assert_eq!(hard_links(&arch), [("e/b.txt".into(), "e/a.txt".into())]);
    rename(&arch, "e/a.txt", "c.txt", None, &mut no_progress(), &|| {
        false
    })
    .unwrap();
    assert_eq!(hard_links(&arch), [("e/b.txt".into(), "e/c.txt".into())]);
}

/// Deleting the member a hard link kept leads to would take what the link holds with it.
#[test]
fn the_target_of_a_hard_link_kept_is_not_deleted() {
    let (out, arch) = hard_linked_tar();
    let before = fs::read(&arch).unwrap();
    let r = delete(
        &arch,
        &["d/a.txt".into()],
        None,
        &mut no_progress(),
        &|| false,
    );
    let refused = messages::hard_link_to("d/b.txt", "d/a.txt");
    assert_eq!(r, Err(ArchiveError::Io(refused)));
    assert_eq!(fs::read(&arch).unwrap(), before);
    assert_eq!(beside(&out), ["t.tar"]);
    // the link alone, or both together, go
    let st = delete(
        &arch,
        &["d/b.txt".into()],
        None,
        &mut no_progress(),
        &|| false,
    );
    assert_eq!(st.unwrap().removed, 1);
    let (_out, arch) = hard_linked_tar();
    let st = delete(&arch, &["d".into()], None, &mut no_progress(), &|| false);
    assert!(st.unwrap().removed >= 2);
    assert_eq!(names(&arch, None), Vec::<String>::new());
}

/// The archive a link on the disk leads to is the one changed; the link stays a link.
#[cfg(unix)]
#[test]
fn an_archive_behind_a_link_is_changed_and_the_link_stays() {
    let (out, arch) = build("t.zip", None);
    let link = out.join("link.zip");
    std::os::unix::fs::symlink(&arch, &link).unwrap();
    let more = out.join("src").join("yeni.txt");
    fs::write(&more, b"yeni").unwrap();
    add(&link, &[more], "", None, &mut no_progress(), &|| false).unwrap();
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(names(&arch, None).contains(&"yeni.txt".to_string()));
    assert_eq!(beside(&out), ["link.zip", "t.zip"]);
}

/// The archive written is refused unless it holds what it should, to the name, kind and size.
#[test]
fn what_is_read_back_must_be_what_was_wanted() {
    for name in ["t.zip", "t.7z", "t.tar.gz"] {
        let (_out, arch) = build(name, None);
        let held = held(&arch, None, &|| false).unwrap();
        let want: Vec<(String, bool, u64)> = held
            .members
            .iter()
            .map(|m| (m.name.clone(), m.what == What::Folder, m.size))
            .collect();
        let read = |want: Vec<_>| reads_back(held.kind, &arch, None, &|| false, want);
        assert_eq!(read(want.clone()), Ok(()), "{name}");
        let refused = Err(ArchiveError::Io(messages::NOT_AS_EDITED.into()));
        let file = want.iter().position(|w| !w.1).unwrap();
        let mut size = want.clone();
        size[file].2 += 1;
        assert_eq!(read(size), refused, "{name}: a size");
        let mut renamed = want.clone();
        renamed[file].0.push('x');
        assert_eq!(read(renamed), refused, "{name}: a name");
        let mut kind = want.clone();
        kind[file].1 = true;
        assert_eq!(read(kind), refused, "{name}: a kind");
        let mut fewer = want.clone();
        fewer.remove(file);
        assert_eq!(read(fewer), refused, "{name}: one more written");
        let mut more = want.clone();
        more.push(("proje/yok.txt".into(), false, 1));
        assert_eq!(read(more), refused, "{name}: one missing");
    }
}

#[test]
fn a_taken_name_is_refused_and_a_change_of_case_is_not() {
    let (_out, arch) = build("t.7z", None);
    let taken = Err(ArchiveError::Io(messages::NAME_TAKEN.into()));
    let r = rename(
        &arch,
        "proje/a.txt",
        "SUB",
        None,
        &mut no_progress(),
        &|| false,
    );
    assert_eq!(r, taken);
    let r = create_dir(&arch, "proje", "Empty", None, &mut no_progress(), &|| false);
    assert_eq!(r, taken);
    let gone = Err(ArchiveError::Io(messages::NOT_IN_ARCHIVE.into()));
    let r = rename(
        &arch,
        "proje/yok.txt",
        "q",
        None,
        &mut no_progress(),
        &|| false,
    );
    assert_eq!(r, gone);
    rename(
        &arch,
        "proje/a.txt",
        "A.txt",
        None,
        &mut no_progress(),
        &|| false,
    )
    .unwrap();
    assert!(names(&arch, None).contains(&"proje/A.txt".to_string()));
}

#[test]
fn deleting_what_is_not_there_writes_nothing() {
    let (_out, arch) = build("t.tar.gz", None);
    let before = fs::read(&arch).unwrap();
    let gone = ["proje/yok.txt".to_string()];
    let st = delete(&arch, &gone, None, &mut no_progress(), &|| false).unwrap();
    assert_eq!(st.removed, 0);
    assert_eq!(fs::read(&arch).unwrap(), before);
}

#[test]
fn a_read_only_format_is_refused() {
    let out = tmp("edit-ro");
    let arch = out.join("t.rar");
    fs::write(&arch, b"Rar!\x1a\x07\x01\x00").unwrap();
    let r = delete(&arch, &["a".into()], None, &mut no_progress(), &|| false);
    assert_eq!(r, Err(ArchiveError::Io(messages::READ_ONLY.into())));
}

#[test]
fn a_damaged_archive_is_refused_and_left_as_it_was() {
    let (out, arch) = build("t.zip", None);
    let mut bytes = fs::read(&arch).unwrap();
    bytes.truncate(bytes.len() - 30);
    fs::write(&arch, &bytes).unwrap();
    let r = rename(
        &arch,
        "proje/a.txt",
        "z.txt",
        None,
        &mut no_progress(),
        &|| false,
    );
    assert!(matches!(r, Err(ArchiveError::Damaged(_))), "{r:?}");
    assert_eq!(fs::read(&arch).unwrap(), bytes);
    assert_eq!(beside(&out), ["t.zip"]);
}

/// A stop half way: the archive is the one it was, and nothing is left beside it.
#[test]
fn a_cancel_half_way_leaves_the_archive_as_it_was() {
    for name in ["t.zip", "t.7z", "t.tar.gz", "t.tar.xz"] {
        let (out, arch) = build(name, None);
        let big: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        let more = out.join("src").join("big.bin");
        fs::write(&more, big).unwrap();
        let before = fs::read(&arch).unwrap();
        let seen = std::cell::Cell::new(0u64);
        let mut progress = |p: Progress| seen.set(p.done_bytes);
        let cancelled = || seen.get() > 0;
        let r = add(&arch, &[more], "proje", None, &mut progress, &cancelled);
        assert_eq!(r, Err(ArchiveError::Cancelled), "{name}");
        assert!(seen.get() > 0, "{name}: it had begun");
        assert_eq!(fs::read(&arch).unwrap(), before, "{name}");
        assert_eq!(beside(&out), [name], "{name}");
    }
}

/// A file of the person's at the name the spec once gave (`photos.zip.part`, a Firefox download)
/// is never touched; the archive is written under a hidden name of Hold's own.
#[test]
fn a_file_named_like_the_archive_with_part_is_never_touched() {
    let (out, arch) = build("t.zip", None);
    let download = out.join("t.zip.part");
    fs::write(&download, b"half a download").unwrap();
    let mut hidden = Vec::new();
    let mut progress = |_: Progress| {
        for e in fs::read_dir(&out).unwrap() {
            let n = e.unwrap().file_name().to_string_lossy().into_owned();
            if n.starts_with(".hold-") && !hidden.contains(&n) {
                hidden.push(n);
            }
        }
    };
    rename(&arch, "proje/a.txt", "z.txt", None, &mut progress, &|| {
        false
    })
    .unwrap();
    assert_eq!(fs::read(&download).unwrap(), b"half a download");
    assert_eq!(hidden.len(), 1, "{hidden:?}");
    let n = &hidden[0];
    assert!(n.ends_with(".tmp") && n.contains("-e"), "{n}");
    assert!(crate::pack::is_own_temporary(n), "{n}");
    assert_eq!(beside(&out), ["t.zip", "t.zip.part"]);
}

#[test]
fn an_encrypted_zip_stays_encrypted_and_what_is_added_is_too() {
    let (out, arch) = build("t.zip", Some("gizli"));
    let more = out.join("src").join("yeni.txt");
    fs::write(&more, b"yeni dosya").unwrap();
    let before = fs::read(&arch).unwrap();
    let r = add(
        &arch,
        std::slice::from_ref(&more),
        "proje",
        None,
        &mut no_progress(),
        &|| false,
    );
    assert_eq!(r, Err(ArchiveError::PasswordNeeded));
    let wrong = secret(Some("yanlis"));
    let r = add(
        &arch,
        std::slice::from_ref(&more),
        "proje",
        wrong.as_ref(),
        &mut no_progress(),
        &|| false,
    );
    assert_eq!(r, Err(ArchiveError::PasswordWrong));
    assert_eq!(fs::read(&arch).unwrap(), before);

    // (a rename and a folder need no password: the members are copied as they are)
    rename(&arch, "proje/sub", "alt", None, &mut no_progress(), &|| {
        false
    })
    .unwrap();
    create_dir(&arch, "proje", "kl", None, &mut no_progress(), &|| false).unwrap();
    let pw = secret(Some("gizli"));
    add(
        &arch,
        &[more],
        "proje",
        pw.as_ref(),
        &mut no_progress(),
        &|| false,
    )
    .unwrap();
    let entries = list_with(&arch, &opts(None)).unwrap();
    for e in entries.iter().filter(|e| !e.is_dir) {
        assert!(e.encrypted, "{} is encrypted", e.path);
    }
    let dest = extracted(&arch, &out, Some("gizli"));
    assert_eq!(
        fs::read(dest.join("proje/yeni.txt")).unwrap(),
        b"yeni dosya"
    );
    assert_eq!(
        fs::read(dest.join("proje/alt/deep/c.txt")).unwrap(),
        "çğüşiö".as_bytes()
    );
    assert!(dest.join("proje/kl").is_dir());
}

#[test]
fn an_unprotected_archive_is_never_encrypted_by_an_edit() {
    let (out, arch) = build("t.zip", None);
    let more = out.join("src").join("yeni.txt");
    fs::write(&more, b"yeni dosya").unwrap();
    let pw = secret(Some("gizli"));
    add(
        &arch,
        &[more],
        "proje",
        pw.as_ref(),
        &mut no_progress(),
        &|| false,
    )
    .unwrap();
    assert!(
        list_with(&arch, &opts(None))
            .unwrap()
            .iter()
            .all(|e| !e.encrypted)
    );
}

#[test]
fn an_encrypted_7z_keeps_its_password() {
    let (out, arch) = build("t.7z", Some("gizli"));
    let before = fs::read(&arch).unwrap();
    let wrong = secret(Some("yanlis"));
    let r = rename(
        &arch,
        "proje/a.txt",
        "z.txt",
        wrong.as_ref(),
        &mut no_progress(),
        &|| false,
    );
    assert_eq!(r, Err(ArchiveError::PasswordWrong));
    let r = rename(
        &arch,
        "proje/a.txt",
        "z.txt",
        None,
        &mut no_progress(),
        &|| false,
    );
    assert_eq!(r, Err(ArchiveError::PasswordNeeded));
    assert_eq!(fs::read(&arch).unwrap(), before);

    let pw = secret(Some("gizli"));
    rename(
        &arch,
        "proje/a.txt",
        "z.txt",
        pw.as_ref(),
        &mut no_progress(),
        &|| false,
    )
    .unwrap();
    let gone = ["proje/sub/b.txt".to_string()];
    delete(&arch, &gone, pw.as_ref(), &mut no_progress(), &|| false).unwrap();
    let more = out.join("src").join("yeni.txt");
    fs::write(&more, b"yeni dosya").unwrap();
    add(
        &arch,
        &[more],
        "proje",
        pw.as_ref(),
        &mut no_progress(),
        &|| false,
    )
    .unwrap();
    assert!(crate::needs_password(&arch).unwrap());
    assert!(list_with(&arch, &opts(None)).is_err(), "names stay hidden");
    let dest = extracted(&arch, &out, Some("gizli"));
    assert_eq!(fs::read(dest.join("proje/z.txt")).unwrap(), b"merhaba");
    assert_eq!(
        fs::read(dest.join("proje/yeni.txt")).unwrap(),
        b"yeni dosya"
    );
    assert!(!dest.join("proje/sub/b.txt").exists());
    assert_eq!(
        fs::read(dest.join("proje/sub/deep/c.txt")).unwrap(),
        "çğüşiö".as_bytes()
    );
}

/// A rename writes a new header only: the 7z's packed data is the same, byte for byte.
#[test]
fn the_hidden_file_of_a_rewrite_names_its_process() {
    let dir = tmp("rewrite-process");
    let (_file, at) = create_hidden(&dir.join("a.zip"), 'e').unwrap();
    let name = at.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(rewrite_process(&name), Some(std::process::id()));
    for other in [
        ".hold-12-a3.tmp",
        ".hold-12-3.tmp",
        ".hold-12-e3.part",
        ".hold--e3.tmp",
        ".hold-12-e.tmp",
        ".hold-x-e3.tmp",
        "hold-12-e3.tmp",
        ".hold-12-e3.tmp.old",
    ] {
        assert_eq!(rewrite_process(other), None, "{other}");
    }
    assert_eq!(rewrite_process(".hold-12-e3.tmp"), Some(12));
}

#[test]
fn a_7z_renamed_keeps_its_packed_data() {
    let (_out, arch) = build("t.7z", None);
    let packed = |p: &Path| {
        let ar = sevenz_rust2::Archive::read(
            &mut std::io::BufReader::new(fs::File::open(p).unwrap()),
            &sevenz_rust2::Password::empty(),
        )
        .unwrap();
        let size: u64 = ar.pack_sizes().iter().sum();
        let at = 32 + ar.pack_pos() as usize;
        fs::read(p).unwrap()[at..at + size as usize].to_vec()
    };
    let before = packed(&arch);
    let st = rename(&arch, "proje/sub", "alt", None, &mut no_progress(), &|| {
        false
    })
    .unwrap();
    assert_eq!(st.renamed, 4);
    assert_eq!(packed(&arch), before);
}
