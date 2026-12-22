// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/parwrite.rs at 00303a5, adapted for Hold.

use std::fs;

use super::*;

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rf-parwrite-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn writes_everything_and_renames_clashes() {
    let d = tmp("ok");
    let pw = ParWriter::new(8);
    for i in 0..500u32 {
        pw.submit(
            d.join(format!("a/b{}/f{i}.txt", i % 7)),
            format!("içerik {i}").into_bytes(),
            None,
        )
        .unwrap();
    }
    // the same name three times: never overwritten, the later ones get "(2)", "(3)"
    for k in 0..3u8 {
        pw.submit(d.join("aynı.txt"), vec![k; 10], None).unwrap();
    }
    let (files, bytes, renamed) = pw.finish().unwrap();
    assert_eq!((files, renamed), (503, 2));
    assert!(bytes > 0);
    assert_eq!(
        fs::read(d.join("a/b3/f10.txt")).unwrap(),
        b"i\xc3\xa7erik 10"
    );
    let mut got: Vec<Vec<u8>> = ["aynı.txt", "aynı (2).txt", "aynı (3).txt"]
        .iter()
        .map(|n| fs::read(d.join(n)).unwrap())
        .collect();
    got.sort();
    assert_eq!(got, vec![vec![0u8; 10], vec![1u8; 10], vec![2u8; 10]]);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn an_error_reaches_the_reader() {
    let d = tmp("err");
    fs::write(d.join("dosya"), b"x").unwrap();
    let pw = ParWriter::new(4);
    // a folder can't be made where a file is
    pw.submit(d.join("dosya/içinde.txt"), b"y".to_vec(), None)
        .unwrap();
    let err = pw.finish().unwrap_err();
    assert!(
        matches!(&err, ArchiveError::Io(text) if text.contains("dosya")),
        "{err:?}"
    );
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn abandon_and_drop_do_not_hang() {
    let d = tmp("drop");
    let pw = ParWriter::new(2);
    for i in 0..200u32 {
        pw.submit(d.join(format!("f{i}")), vec![0; 1000], None)
            .unwrap();
    }
    pw.abandon();
    drop(pw); // joins the writers
    let _ = fs::remove_dir_all(&d);
}
