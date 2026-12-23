// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/parwrite.rs at 00303a5, adapted for Hold.

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// More bytes than the queue takes at once: all are written before `run` returns.
#[test]
fn everything_is_written() {
    let (files, bytes) = (AtomicU64::new(0), AtomicU64::new(0));
    let write = |i: usize, data: Vec<u8>| {
        assert_eq!(data[0], i as u8);
        files.fetch_add(1, Ordering::Relaxed);
        bytes.fetch_add(data.len() as u64, Ordering::Relaxed);
    };
    let got = Pool::run(4, &write, |pool| {
        for i in 0..100 {
            pool.submit(i, vec![i as u8; 1 << 20]);
        }
        "read"
    });
    assert_eq!(got, "read");
    assert_eq!(files.into_inner(), 100);
    assert_eq!(bytes.into_inner(), 100 << 20);
}

/// A reading that panics leaves no writer behind.
#[test]
fn a_panic_ends_the_writers() {
    let r = std::panic::catch_unwind(|| {
        Pool::run(3, &|_, _| {}, |pool| {
            pool.submit(0, vec![0; 10]);
            panic!("as a decoder would")
        })
    });
    assert!(r.is_err());
}
