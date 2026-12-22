//! What Hold changed in the copy, and what upstream tested through the parts Hold left out.

use super::*;

/// A stored zip of one empty file whose name is `name` as given, without the UTF-8 flag.
fn zip_with_raw_name(name: &[u8]) -> Vec<u8> {
    let n = u16::try_from(name.len()).unwrap().to_le_bytes();
    // (version, flags, method, time, 1980-01-01; then CRC and sizes, all zero)
    let mut out = b"PK\x03\x04\x14\0\0\0\0\0\0\0\x21\0".to_vec();
    out.extend([0; 12]);
    out.extend(n);
    out.extend([0; 2]);
    out.extend(name);
    let directory = u32::try_from(out.len()).unwrap();
    out.extend(b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\x21\0");
    out.extend([0; 12]);
    out.extend(n);
    out.extend([0; 16]);
    out.extend(name);
    let size = u32::try_from(out.len()).unwrap() - directory;
    out.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
    out.extend(size.to_le_bytes());
    out.extend(directory.to_le_bytes());
    out.extend([0; 2]);
    out
}

/// An old zip made on a French Windows (code page 850): its names are read in the page of this
/// PC, as Explorer does, where the zip readers alone would take 437's letters.
#[test]
fn old_zip_names_read_in_the_oem_code_page() {
    use crate::names::{decode_codepage, entry_name_in, legacy_oem_codepage};
    let raw = b"\xb7 l'\x90t\x82.txt";
    let as_437 = decode_codepage(raw, 437).unwrap();
    assert_ne!(as_437, "À l'Ét\u{e9}.txt");
    let read = |page| entry_name_in(raw, as_437.as_str().into(), page).into_owned();
    assert_eq!(read(850), "À l'Ét\u{e9}.txt");

    let out = tmp("oem");
    let zip = out.join("ancien.zip");
    fs::write(&zip, zip_with_raw_name(raw)).unwrap();
    let here = read(legacy_oem_codepage());
    assert_eq!(list(&zip).unwrap()[0].path, here);
    extract(&zip, &out.join("d"), &mut |_| {}, &|| false).unwrap();
    assert!(out.join("d").join(here).is_file());
    let _ = fs::remove_dir_all(&out);
}

fn xz(data: &[u8]) -> Vec<u8> {
    let options = lzma_rust2::XzOptions::with_preset(1);
    let mut w = lzma_rust2::XzWriter::new(Vec::new(), options).unwrap();
    w.write_all(data).unwrap();
    w.finish().unwrap()
}

fn bz2(data: &[u8]) -> Vec<u8> {
    let mut w = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::new(6));
    w.write_all(data).unwrap();
    w.finish().unwrap()
}

/// tar.xz and tar.bz2 are read and never written.
#[test]
fn tar_xz_and_tar_bz2_read() {
    let root = make_tree();
    let out = tmp("tar-read");
    let mut tb = tar::Builder::new(Vec::new());
    tb.append_dir_all("proje", &root).unwrap();
    let plain = tb.into_inner().unwrap();
    for (name, bytes) in [("a.tar.xz", xz(&plain)), ("a.tar.bz2", bz2(&plain))] {
        let arch = out.join(name);
        fs::write(&arch, bytes).unwrap();
        let listed = list(&arch).unwrap();
        let big = listed.iter().find(|e| e.path == "proje/big.bin");
        assert_eq!(big.map(|e| e.size), Some(700_000), "{listed:?}");
        let dest = out.join(format!("{name}-d"));
        let done = extract(&arch, &dest, &mut |_| {}, &|| false).unwrap();
        assert_eq!(done.files, 4);
        assert_same(&root, &dest.join("proje"));
    }
    let _ = fs::remove_dir_all(&out);
}

/// Name, bytes and password of a small archive of every kind.
fn one_of_each(out: &Path) -> Vec<(String, Vec<u8>, Option<&'static str>)> {
    let root = out.join("src");
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::write(root.join("a.txt"), "bonjour ".repeat(400)).unwrap();
    fs::write(root.join("sub/b.txt"), "monde ".repeat(300)).unwrap();
    let mut all = Vec::new();
    for (name, format, password) in [
        ("x.tar", Format::Tar, None),
        ("x.zip", Format::Zip, None),
        ("x.7z", Format::SevenZ, None),
        ("x.tar.gz", Format::TarGz, None),
        ("x.tar.zst", Format::TarZst, None),
        ("p.zip", Format::Zip, Some("secret")),
        ("p.7z", Format::SevenZ, Some("secret")),
    ] {
        let opts = CompressOptions {
            password: password.map(Into::into),
            ..Default::default()
        };
        let sources = std::slice::from_ref(&root);
        let at = out.join(name);
        let made = compress_with(sources, &at, format, 3, &opts, &mut |_| {}, &|| false).unwrap();
        all.push((name.to_string(), fs::read(made.path).unwrap(), password));
    }
    all.push(("x.tar.xz".into(), xz(&all[0].1), None));
    all.push(("x.tar.bz2".into(), bz2(&all[0].1), None));
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    for (name, from, password) in [
        ("r4.rar", "rar4-enc.rar", "parola ✓ 123"),
        ("r5.rar", "generated/enc-files.rar", "şifre 123"),
    ] {
        let bytes = fs::read(data.join(from)).unwrap();
        all.push((name.into(), bytes, Some(password)));
    }
    make_iso(&out.join("x.iso"), true, true);
    all.push(("x.iso".into(), fs::read(out.join("x.iso")).unwrap(), None));
    all
}

/// Every kind, cut short at many places and with a byte changed: an error or an answer, never a
/// panic, and no English in the text.
#[test]
fn a_damaged_archive_never_panics() {
    let out = tmp("damaged");
    let try_it = |name: &str, bytes: &[u8], password: Option<&str>| {
        let arch = out.join(format!("bad-{name}"));
        fs::write(&arch, bytes).unwrap();
        let opts = Options {
            password: password.map(Into::into),
            max_bytes: Some(64 << 20),
            ..Default::default()
        };
        let dest = out.join("d");
        let errors = [
            list_with(&arch, &opts).err(),
            needs_password(&arch).err(),
            check_password(&arch, &opts).err(),
            extract_with(&arch, &dest, &opts, &mut |_| {}, &|| false).err(),
        ];
        for text in errors.iter().flatten().map(ToString::to_string) {
            assert!(!text.is_empty(), "{name}");
            for word in ["error", "invalid", "unexpected", "secret"] {
                assert!(!text.to_lowercase().contains(word), "{name}: {text}");
            }
        }
        let _ = fs::remove_dir_all(&dest);
    };
    for (name, bytes, password) in one_of_each(&out) {
        for part in 0..24 {
            let at = bytes.len() * part / 24;
            try_it(&name, &bytes[..at], password);
            let mut changed = bytes.clone();
            changed[at] ^= 0x55;
            try_it(&name, &changed, password);
        }
        try_it(&name, &bytes[..bytes.len() - 1], password);
    }
    let _ = fs::remove_dir_all(&out);
}

/// Paths Windows takes in their literal form only: longer than 260 characters, in a folder whose
/// name ends in a dot. Packing, listing and extracting reach that folder, not its neighbour.
#[test]
fn long_paths_and_names_ending_in_a_dot_work() {
    let out = tmp("long");
    let (d, e) = ("d".repeat(120), "e".repeat(120));
    let deep = out.join("fin.").join(&d).join(&e);
    crate::fs::create_dir_all(&deep).unwrap();
    let mut src = crate::fs::create_new(deep.join("a.txt")).unwrap();
    src.write_all(b"loin").unwrap();
    drop(src);
    fs::create_dir_all(out.join("fin")).unwrap();
    for format in [
        Format::Zip,
        Format::SevenZ,
        Format::Tar,
        Format::TarGz,
        Format::TarZst,
    ] {
        let arch = deep.join(format!("x.{}", format.extension()));
        let sources = [out.join("fin.").join(&d)];
        let made = compress(&sources, &arch, format, 3, &mut |_| {}, &|| false).unwrap();
        assert_eq!(made.path, arch, "{format:?}: the path as it was given");
        let listed = list(&arch).unwrap();
        assert!(
            listed.iter().any(|m| m.path.ends_with("e/a.txt")),
            "{listed:?}"
        );
        let dest = deep.join(format!("to-{}", format.extension()));
        let opts = Options::default();
        let (_, at) = extract_smart_with(&arch, &dest, &opts, &mut |_| {}, &|| false).unwrap();
        assert_eq!(at, dest.join(&d), "{format:?}");
        let got = crate::fs::read(at.join(&e).join("a.txt")).unwrap();
        assert_eq!(got, b"loin", "{format:?}");
        crate::fs::remove_dir_all(&dest).unwrap();
        crate::fs::remove_file(&arch).unwrap();
    }
    assert_eq!(fs::read_dir(out.join("fin")).unwrap().count(), 0);
    crate::fs::remove_dir_all(&out).unwrap();
}

/// What the system refuses is said with its path, in the system's own words.
#[test]
fn a_missing_archive_is_named() {
    let out = tmp("missing");
    for name in [
        "non.zip", "non.7z", "non.rar", "non.iso", "non.tar", "non.gz",
    ] {
        let e = list(&out.join(name)).unwrap_err();
        let ArchiveError::Io(text) = &e else {
            panic!("{name}: {e:?}")
        };
        assert!(
            text.contains(name) && !text.contains("os error"),
            "{name}: {text}"
        );
    }
    let e = list(&out.join("a.docx")).unwrap_err();
    assert_eq!(e, ArchiveError::Unsupported(None));
    let _ = fs::remove_dir_all(&out);
}

/// The member at fault is named.
#[test]
fn a_damaged_member_is_named() {
    let out = tmp("named");
    let src = out.join("photo.bin");
    fs::write(&src, vec![7; 50_000]).unwrap();
    let zip = out.join("a.zip");
    let sources = std::slice::from_ref(&src);
    compress(sources, &zip, Format::Zip, 0, &mut |_| {}, &|| false).unwrap();
    let mut bytes = fs::read(&zip).unwrap();
    bytes[25_000] ^= 1;
    fs::write(&zip, bytes).unwrap();
    let e = extract(&zip, &out.join("d"), &mut |_| {}, &|| false).unwrap_err();
    assert_eq!(e, ArchiveError::Damaged(Some("photo.bin".into())));
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn a_password_is_in_no_debug_text() {
    assert!(!format!("{:?}", pw_opts("secret")).contains("secret"));
    let opts = CompressOptions {
        password: Some("secret".into()),
        ..Default::default()
    };
    assert!(!format!("{opts:?}").contains("secret"));
}

/// A date or sizes no file can have, as only a crafted archive holds, are no panic.
#[test]
fn absurd_dates_and_sizes_do_not_panic() {
    let out = tmp("absurd");
    let arch = out.join("date.tar");
    let mut h = tar::Header::new_gnu();
    h.set_path("a.txt").unwrap();
    h.set_size(1);
    h.set_mode(0o644);
    h.set_mtime(u64::MAX);
    h.set_cksum();
    let mut tb = tar::Builder::new(File::create(&arch).unwrap());
    tb.append(&h, &b"a"[..]).unwrap();
    tb.finish().unwrap();
    drop(tb);
    assert_eq!(list(&arch).unwrap()[0].modified_ms, 0);
    extract(&arch, &out.join("d"), &mut |_| {}, &|| false).unwrap();
    assert_eq!(fs::read(out.join("d/a.txt")).unwrap(), b"a");

    // two files of 300 bytes that each say 2^63: together more than a u64 holds
    for name in ["one", "two"] {
        fs::write(out.join(name), [7; 300]).unwrap();
    }
    let sources = [out.join("one"), out.join("two")];
    let items = crate::pack::collect(&sources, &[]).unwrap();
    let zip = out.join("sizes.zip");
    let mut part = crate::pack::Part::One(File::create(&zip).unwrap(), zip.clone());
    let mut ctx = crate::pack::CompressCtx {
        progress: &mut |_| {},
        cancelled: &|| false,
        done: 0,
        total: 0,
        last_emit: 0,
        was_cancelled: false,
        current: String::new(),
    };
    // (the ZIP64 records hold the sizes as u64s)
    crate::zipwrite::write(&items, &mut part, 0, &mut ctx, true).unwrap();
    drop(part);
    let mut bytes = fs::read(&zip).unwrap();
    let directory = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    let sizes: Vec<usize> = (directory..bytes.len() - 16)
        .filter(|&i| bytes[i..i + 16] == [300u64.to_le_bytes(); 2].concat())
        .collect();
    assert_eq!(sizes.len(), 2);
    for at in sizes {
        bytes[at..at + 8].copy_from_slice(&(1u64 << 63).to_le_bytes());
    }
    fs::write(&zip, bytes).unwrap();
    assert_eq!(list(&zip).unwrap()[0].size, 1 << 63);
    assert!(extract(&zip, &out.join("z"), &mut |_| {}, &|| false).is_err());
    let _ = fs::remove_dir_all(&out);
}
