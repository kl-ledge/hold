// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/zipwrite.rs at 00303a5, adapted for Hold.

use super::*;
use std::fs;
use std::path::PathBuf;

fn tree(root: &Path) {
    let _ = fs::remove_dir_all(root);
    fs::create_dir_all(root.join("alt klasör/boş")).unwrap();
    fs::write(
        root.join("şiir.txt"),
        "Gökyüzü ışıl ışıl
"
        .repeat(500),
    )
    .unwrap();
    fs::write(root.join("boş.dat"), b"").unwrap();
    let rnd: Vec<u8> = (0..300_000u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
        .collect();
    fs::write(root.join("alt klasör/büyük-rastgele.bin"), &rnd).unwrap(); // > test threshold: streamed
    for i in 0..200 {
        fs::write(
            root.join(format!("alt klasör/f{i:03}.txt")),
            format!(
                "satır {i}
"
            )
            .repeat(i + 1),
        )
        .unwrap();
    }
}

fn items(root: &Path) -> Vec<Item> {
    crate::pack::collect(&[root.to_path_buf()], &[]).unwrap()
}

fn ctx<'a>(p: &'a mut dyn FnMut(crate::Progress), c: &'a dyn Fn() -> bool) -> CompressCtx<'a> {
    CompressCtx {
        progress: p,
        cancelled: c,
        done: 0,
        total: 0,
        last_emit: 0,
        was_cancelled: false,
        current: String::new(),
    }
}

/// [`write`] into `arch` itself.
fn write_at(
    items: &[Item],
    arch: &Path,
    level: u32,
    cx: &mut CompressCtx,
    force64: bool,
) -> Result<()> {
    write(
        items,
        &mut Part::One(crate::pack::create_part(arch).unwrap(), arch.to_path_buf()),
        level,
        cx,
        force64,
    )
}

/// Reads the archive back with the zip crate (an independent reader) and compares.
fn check(arch: &Path, root: &Path) {
    let mut za = zip::ZipArchive::new(fs::File::open(arch).unwrap()).unwrap();
    let base = root.file_name().unwrap().to_string_lossy().into_owned();
    let mut files = 0;
    for i in 0..za.len() {
        let mut f = za.by_index(i).unwrap();
        let name = f.name().unwrap().to_string();
        let on_disk = root.parent().unwrap().join(name.trim_end_matches('/'));
        if f.is_dir() {
            assert!(on_disk.is_dir(), "{name}");
            continue;
        }
        let mut got = Vec::new();
        f.read_to_end(&mut got).unwrap();
        assert_eq!(got, fs::read(&on_disk).unwrap(), "{name}");
        assert!(name.starts_with(&base));
        files += 1;
    }
    assert_eq!(files, 203);
    // and with our own reader (rarchive), through extract
    let out = arch.with_extension("out");
    let _ = fs::remove_dir_all(&out);
    crate::tests::extract(arch, &out, &mut |_| {}, &|| false).unwrap();
    let a = out.join(&base).join("alt klasör/büyük-rastgele.bin");
    assert_eq!(
        fs::read(a).unwrap(),
        fs::read(root.join("alt klasör/büyük-rastgele.bin")).unwrap()
    );
    assert!(out.join(&base).join("alt klasör/boş").is_dir());
    let _ = fs::remove_dir_all(&out);
}

fn base(tag: &str) -> PathBuf {
    let b = std::env::temp_dir().join(format!("rf-zipwrite-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&b);
    fs::create_dir_all(&b).unwrap();
    b
}

#[test]
fn writes_a_zip_both_readers_accept() {
    let b = base("plain");
    let root = b.join("kaynak");
    tree(&root);
    for level in [0, 1, 6, 9] {
        let arch = b.join(format!("a{level}.zip"));
        let (mut p, c) = (|_| {}, || false);
        write_at(&items(&root), &arch, level, &mut ctx(&mut p, &c), false).unwrap();
        check(&arch, &root);
    }
    let _ = fs::remove_dir_all(&b);
}

#[test]
fn zip64_records_are_readable() {
    let b = base("z64");
    let root = b.join("kaynak");
    tree(&root);
    let arch = b.join("z64.zip");
    let (mut p, c) = (|_| {}, || false);
    write_at(&items(&root), &arch, 6, &mut ctx(&mut p, &c), true).unwrap();
    check(&arch, &root);
    let _ = fs::remove_dir_all(&b);
}

#[test]
fn cancel_stops_cleanly() {
    let b = base("cancel");
    let root = b.join("kaynak");
    tree(&root);
    let arch = b.join("c.zip");
    let n = std::cell::Cell::new(0);
    let (mut p, c) = (
        |_| {},
        || {
            n.set(n.get() + 1);
            n.get() > 20
        },
    );
    let mut cx = ctx(&mut p, &c);
    assert!(write_at(&items(&root), &arch, 6, &mut cx, false).is_err());
    assert!(cx.was_cancelled);
    let _ = fs::remove_dir_all(&b);
}

const PW: &str = "gizli şifre ✓";

/// [`write_aes`] into `arch` itself.
fn write_aes_at(items: &[Item], arch: &Path, level: u32, cx: &mut CompressCtx) -> Result<()> {
    write_aes(
        items,
        &mut Part::One(crate::pack::create_part(arch).unwrap(), arch.to_path_buf()),
        level,
        PW,
        cx,
    )
}

/// The zip crate writing every entry itself, one after the other.
fn write_aes_alone(items: &[Item], arch: &Path, level: u32) {
    let (mut p, c) = (|_| {}, || false);
    let mut cx = ctx(&mut p, &c);
    let mut zw = zip::ZipWriter::new(BufWriter::new(fs::File::create(arch).unwrap()));
    for item in items {
        zip_put(&mut zw, item, level, Some(PW), &mut cx).unwrap();
    }
    zw.finish().unwrap().flush().unwrap();
}

/// The archive is the zip crate's own, byte for byte, but for each entry's salted data.
#[test]
fn aes_is_what_the_zip_crate_writes_alone() {
    let b = base("aes-same");
    let root = b.join("kaynak");
    tree(&root);
    // incompressible and under the test threshold: sealed on the pool
    let rnd: Vec<u8> = (0..100_000u32)
        .map(|i| (i.wrapping_mul(2246822519).rotate_left(13) >> 7) as u8)
        .collect();
    fs::write(root.join("rastgele küçük.bin"), &rnd[..40_000]).unwrap();
    // over it, streamed between sealed files
    fs::write(root.join("zz büyük.bin"), &rnd).unwrap();
    let items = items(&root);
    let z = items
        .iter()
        .position(|i| i.name.ends_with("zz büyük.bin"))
        .unwrap();
    assert!(!items[z - 1].is_dir && !items[z + 1].is_dir);
    for level in [0, 5, 9] {
        let (ours, alone) = (
            b.join(format!("p{level}.zip")),
            b.join(format!("s{level}.zip")),
        );
        let (mut p, c) = (|_| {}, || false);
        write_aes_at(&items, &ours, level, &mut ctx(&mut p, &c)).unwrap();
        write_aes_alone(&items, &alone, level);
        let (x, y) = (fs::read(&ours).unwrap(), fs::read(&alone).unwrap());
        assert_eq!(x.len(), y.len(), "level {level}");
        let mut zx = zip::ZipArchive::new(io::Cursor::new(&x)).unwrap();
        let mut zy = zip::ZipArchive::new(io::Cursor::new(&y)).unwrap();
        assert_eq!(zx.len(), items.len());
        let (mut mx, mut my) = (x.clone(), y.clone());
        let mut salts = std::collections::HashSet::new();
        for i in 0..zx.len() {
            let (fx, fy) = (zx.by_index_raw(i).unwrap(), zy.by_index_raw(i).unwrap());
            let at = |f: &zip::read::ZipFile<_>| {
                (
                    f.name_raw().to_vec(),
                    f.header_start(),
                    f.data_start(),
                    f.compressed_size(),
                )
            };
            assert_eq!(at(&fx), at(&fy), "level {level}, #{i}");
            let (s, n) = (
                fx.data_start().unwrap() as usize,
                fx.compressed_size() as usize,
            );
            if fx.encrypted() {
                assert!(
                    salts.insert(x[s..s + 16].to_vec()),
                    "level {level}: salt used twice"
                );
                assert_ne!(x[s..s + 16], y[s..s + 16]);
            }
            mx[s..s + n].fill(0);
            my[s..s + n].fill(0);
        }
        assert_eq!(salts.len(), 205, "level {level}");
        let first = mx.iter().zip(&my).position(|(a, b)| a != b);
        assert_eq!(first, None, "level {level}: headers differ");
    }
    let _ = fs::remove_dir_all(&b);
}

/// Both readers open every file with the password and none with a wrong one.
#[test]
fn aes_reads_back_with_both_readers() {
    use zip::HasZipMetadata;
    let b = base("aes-read");
    let root = b.join("kaynak");
    tree(&root);
    let items = items(&root);
    let (arch, plain) = (b.join("p.zip"), b.join("a.zip"));
    let (mut p, c) = (|_| {}, || false);
    write_aes_at(&items, &arch, 5, &mut ctx(&mut p, &c)).unwrap();
    write_at(&items, &plain, 5, &mut ctx(&mut p, &c), false).unwrap();
    let names = |a: &Path| {
        let mut z = zip::ZipArchive::new(fs::File::open(a).unwrap()).unwrap();
        (0..z.len())
            .map(|i| z.by_index_raw(i).unwrap().name().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&arch), names(&plain));

    let mut za = zip::ZipArchive::new(fs::File::open(&arch).unwrap()).unwrap();
    let mut files = 0;
    for i in 0..za.len() {
        let mut f = za.by_index_decrypt(i, PW.as_bytes()).unwrap();
        let name = f.name().unwrap().to_string();
        let on_disk = root.parent().unwrap().join(name.trim_end_matches('/'));
        if f.is_dir() {
            assert!(on_disk.is_dir(), "{name}");
            continue;
        }
        assert_eq!(
            f.get_metadata().aes_settings().map(|a| a.0),
            Some(zip::AesMode::Aes256),
            "{name}"
        );
        let mut got = Vec::new();
        f.read_to_end(&mut got).unwrap();
        assert_eq!(got, fs::read(&on_disk).unwrap(), "{name}");
        files += 1;
    }
    assert_eq!(files, 203);
    for i in 0..za.len() {
        // the 2-byte check value can pass a wrong password by chance; the MAC then fails
        if let Ok(mut f) = za.by_index_decrypt(i, "gizli şifre".as_bytes()) {
            assert!(
                f.is_dir() || f.read_to_end(&mut Vec::new()).is_err(),
                "#{i}"
            );
        }
    }

    let opts = |p: &str| crate::tests::Options {
        password: Some(p.into()),
        ..Default::default()
    };
    let e = crate::tests::check_password(&arch, &opts("gizli şifre")).unwrap_err();
    assert_eq!(e, ArchiveError::PasswordWrong);
    let out = b.join("out");
    assert!(
        crate::tests::extract_with(&arch, &out, &opts("gizli şifre"), &mut |_| {}, &|| false)
            .is_err()
    );
    crate::tests::check_password(&arch, &opts(PW)).unwrap();
    let listed = crate::tests::list_with(&arch, &opts(PW)).unwrap();
    assert_eq!(listed.len(), items.len());
    assert!(listed.iter().all(|e| e.encrypted != e.is_dir), "{listed:?}");
    let st = crate::tests::extract_with(&arch, &out, &opts(PW), &mut |_| {}, &|| false).unwrap();
    assert_eq!(st.files, 203);
    for item in items.iter().filter(|i| !i.is_dir) {
        assert_eq!(
            fs::read(out.join(&item.name)).unwrap(),
            fs::read(&item.path).unwrap(),
            "{}",
            item.name
        );
    }
    assert!(out.join("kaynak/alt klasör/boş").is_dir());
    let _ = fs::remove_dir_all(&b);
}

#[test]
fn aes_cancel_stops_cleanly() {
    let b = base("aes-cancel");
    let root = b.join("kaynak");
    tree(&root);
    let arch = b.join("c.zip");
    let n = std::cell::Cell::new(0);
    let (mut p, c) = (
        |_| {},
        || {
            n.set(n.get() + 1);
            n.get() > 20
        },
    );
    let mut cx = ctx(&mut p, &c);
    assert!(write_aes_at(&items(&root), &arch, 6, &mut cx).is_err());
    assert!(cx.was_cancelled);
    let _ = fs::remove_dir_all(&b);
}

/// A file over 4 GiB (ZIP64) with small ones after it, past 4 GiB in the archive.
#[test]
#[ignore = "writes a 4 GiB archive"]
fn aes_zip64_past_4_gib() {
    let b = base("aes-z64");
    let root = b.join("kaynak");
    fs::create_dir_all(root.join("sonra")).unwrap();
    // zeros without writing them: NTFS reads past a file's written data as zeros
    let big = (4u64 << 30) + 12_345;
    fs::File::create(root.join("büyük.bin"))
        .unwrap()
        .set_len(big)
        .unwrap();
    for i in 0..20 {
        fs::write(
            root.join(format!("sonra/f{i:02}.txt")),
            format!("satır {i}\n").repeat(i + 1),
        )
        .unwrap();
    }
    let items = items(&root);
    let arch = b.join("z64.zip");
    let (mut p, c) = (|_| {}, || false);
    write_aes_at(&items, &arch, 0, &mut ctx(&mut p, &c)).unwrap();
    assert!(fs::metadata(&arch).unwrap().len() > 4 << 30);

    let mut za = zip::ZipArchive::new(fs::File::open(&arch).unwrap()).unwrap();
    assert_eq!(za.len(), items.len());
    for item in items.iter().filter(|i| !i.is_dir) {
        let mut f = za.by_name_decrypt(&item.name, PW.as_bytes()).unwrap();
        if item.size == big {
            assert_eq!(f.size(), big);
            // to the end, where the CRC and the MAC are checked
            assert_eq!(io::copy(&mut f, &mut io::sink()).unwrap(), big);
        } else {
            assert!(f.header_start() > 4 << 30, "{}", item.name);
            let mut got = Vec::new();
            f.read_to_end(&mut got).unwrap();
            assert_eq!(got, fs::read(&item.path).unwrap(), "{}", item.name);
        }
    }
    let opts = crate::tests::Options {
        password: Some(PW.into()),
        only: vec!["kaynak/sonra".into()],
    };
    let out = b.join("out");
    let st = crate::tests::extract_with(&arch, &out, &opts, &mut |_| {}, &|| false).unwrap();
    assert_eq!(st.files, 20);
    for item in items.iter().filter(|i| !i.is_dir && i.size != big) {
        assert_eq!(
            fs::read(out.join(&item.name)).unwrap(),
            fs::read(&item.path).unwrap(),
            "{}",
            item.name
        );
    }
    let _ = fs::remove_dir_all(&b);
}
