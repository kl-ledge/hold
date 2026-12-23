// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/volume.rs at 00303a5, adapted for Hold.

use std::fs;

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn tmp(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "rf-volume-{tag}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Written in order, back into closed parts (two open at most), begun past the start as 7z begins: the parts hold one file.
#[test]
fn the_parts_hold_what_one_file_would() {
    let dir = tmp("parts");
    let path = dir.join("a.zip");
    let mut w = VolumeWriter::with_open_max(&path, 10, 2).unwrap();
    w.seek(SeekFrom::Start(4)).unwrap();
    let body: Vec<u8> = (1..=33u8).collect();
    for chunk in body.chunks(7) {
        w.write_all(chunk).unwrap();
    }
    let mut want = vec![0u8; 4];
    want.extend_from_slice(&body);
    // a header filled in across the first two parts, both closed by now
    w.seek(SeekFrom::Start(8)).unwrap();
    w.write_all(b"HEADER").unwrap();
    want[8..14].copy_from_slice(b"HEADER");
    w.seek(SeekFrom::Start(0)).unwrap();
    w.write_all(b"7z").unwrap();
    want[..2].copy_from_slice(b"7z");
    assert_eq!(w.seek(SeekFrom::End(0)).unwrap(), 37);
    w.write_all(b"!").unwrap();
    want.push(b'!');
    assert_eq!(w.len(), 38);
    assert_eq!(
        names_in(&dir),
        [
            "a.zip.001.part",
            "a.zip.002.part",
            "a.zip.003.part",
            "a.zip.004.part"
        ]
    );
    let first = w.finish().unwrap();
    assert_eq!(first, dir.join("a.zip.001"));
    assert_eq!(
        names_in(&dir),
        ["a.zip.001", "a.zip.002", "a.zip.003", "a.zip.004"]
    );
    assert_eq!(fs::metadata(dir.join("a.zip.004")).unwrap().len(), 8);
    let mut got = Vec::new();
    VolumeReader::open(&volume_set(&first))
        .unwrap()
        .read_to_end(&mut got)
        .unwrap();
    assert_eq!(got, want);
    let _ = fs::remove_dir_all(&dir);
}

/// An archive that fills one part exactly is that part, under the archive's own name.
#[test]
fn one_part_is_the_archive() {
    let dir = tmp("one");
    let path = dir.join("a.7z");
    let mut w = VolumeWriter::new(&path, 100).unwrap();
    w.write_all(&[7; 100]).unwrap();
    assert_eq!(w.finish().unwrap(), path);
    assert_eq!(names_in(&dir), ["a.7z"]);
    assert_eq!(fs::read(&path).unwrap(), [7; 100]);
    let _ = fs::remove_dir_all(&dir);
}

/// A part replaced by another file after it was closed is not written to: the archive fails, the other file keeps its bytes.
#[test]
fn a_part_replaced_by_someone_else_is_left_alone() {
    let dir = tmp("swap");
    let path = dir.join("a.zip");
    let mut w = VolumeWriter::with_open_max(&path, 10, 1).unwrap();
    w.write_all(&[1; 25]).unwrap();
    let first = dir.join("a.zip.001.part");
    fs::write(dir.join("other"), b"not the archive's").unwrap();
    fs::rename(dir.join("other"), &first).unwrap();
    w.seek(SeekFrom::Start(0)).unwrap();
    let e = w.write_all(b"PK").unwrap_err();
    assert!(e.to_string().contains("a.zip.001.part"), "{e}");
    assert_eq!(fs::read(&first).unwrap(), b"not the archive's");
    w.discard();
    assert!(crate::tests::is_empty(&dir));
    let _ = fs::remove_dir_all(&dir);
}

/// A part's name taken by the time the parts are named (a part of an older set) is not written over.
#[test]
fn a_taken_name_is_not_written_over() {
    let dir = tmp("taken");
    let path = dir.join("a.zip");
    let mut w = VolumeWriter::new(&path, 4).unwrap();
    w.write_all(b"0123456789").unwrap();
    fs::write(dir.join("a.zip.002"), b"older set").unwrap();
    assert!(w.finish().is_err());
    assert_eq!(names_in(&dir), ["a.zip.002"]);
    assert_eq!(fs::read(dir.join("a.zip.002")).unwrap(), b"older set");
    let _ = fs::remove_dir_all(&dir);
}

/// The parts of a failed archive go, and so do those a run that stopped halfway left; nothing else does.
#[test]
fn discarded_and_leftover_parts_are_removed() {
    let dir = tmp("left");
    let path = dir.join("a.tar");
    let mut w = VolumeWriter::new(&path, 4).unwrap();
    w.write_all(b"0123456789").unwrap();
    assert_eq!(names_in(&dir).len(), 3);
    w.discard();
    assert!(names_in(&dir).is_empty());
    for n in [
        "a.tar.001.part",
        "a.tar.002.part",
        "a.tar.001",
        "a.tar.004.part",
        "b.tar.001.part",
    ] {
        fs::write(dir.join(n), b"x").unwrap();
    }
    remove_leftover_parts(&path);
    assert_eq!(
        names_in(&dir),
        ["a.tar.001", "a.tar.004.part", "b.tar.001.part"]
    );
    let _ = fs::remove_dir_all(&dir);
}
