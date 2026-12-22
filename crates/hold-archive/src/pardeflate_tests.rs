// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/pardeflate.rs at 00303a5, adapted for Hold.

use super::*;
use std::io::Read;

/// Text that compresses, with repeats that cross the blocks' edges (the dictionary's work), then bytes that do not.
fn sample(len: usize) -> Vec<u8> {
    let words = [
        "gökyüzü ",
        "ışıl ",
        "ışıl ",
        "deniz ",
        "kıyı ",
        "rüzgâr\n",
        "dalga ",
    ];
    let mut v = Vec::with_capacity(len);
    let mut i = 0u32;
    while v.len() < len / 2 {
        v.extend_from_slice(words[i as usize % words.len()].as_bytes());
        v.extend_from_slice(format!("{} ", i % 997).as_bytes());
        i += 1;
    }
    while v.len() < len {
        v.push((i.wrapping_mul(2654435761) >> 13) as u8);
        i = i.wrapping_add(1);
    }
    v.truncate(len);
    v
}

fn deflate_all(data: &[u8], level: u32, chunk: usize) -> (Vec<u8>, Totals) {
    let mut w = ParDeflate::new(Vec::new(), level);
    for part in data.chunks(chunk.max(1)) {
        w.write_all(part).unwrap();
    }
    w.finish().unwrap()
}

#[test]
fn any_inflater_reads_the_blocks_as_one_stream() {
    // empty, under a block, on a block's edge and either side of it, several blocks
    for len in [
        0,
        1,
        5_000,
        BLOCK - 1,
        BLOCK,
        BLOCK + 1,
        3 * BLOCK,
        5 * BLOCK + 12_345,
    ] {
        let data = sample(len);
        for level in [0, 1, 6, 9] {
            // (written in odd pieces, as tar writes: headers of 512 bytes, file data in other sizes)
            let (packed, t) = deflate_all(&data, level, 7_919);
            let mut got = Vec::new();
            flate2::read::DeflateDecoder::new(&packed[..])
                .read_to_end(&mut got)
                .unwrap();
            assert!(got == data, "len {len} level {level}");
            assert_eq!(
                (t.size, t.crc),
                (len as u64, crc32fast::hash(&data)),
                "len {len} level {level}"
            );
        }
    }
}

#[test]
fn the_blocks_lose_almost_nothing_against_one_encoder() {
    let data = sample(8 * BLOCK);
    let (par, _) = deflate_all(&data, 6, 65_536);
    let mut one = flate2::write::DeflateEncoder::new(Vec::new(), Compression::new(6));
    one.write_all(&data).unwrap();
    let one = one.finish().unwrap();
    // the dictionary keeps matches across the edges
    assert!(
        par.len() as f64 <= one.len() as f64 * 1.01 + 64.0,
        "{} vs {}",
        par.len(),
        one.len()
    );
}

#[test]
fn a_gzip_file_reads_back_with_its_checksum() {
    let data = sample(2 * BLOCK + 99);
    let mut gz = ParGz::new(Vec::new(), 6).unwrap();
    gz.write_all(&data).unwrap();
    let file = gz.finish().unwrap();
    // the same header as flate2's encoder
    let flate = flate2::write::GzEncoder::new(Vec::new(), Compression::new(6));
    assert_eq!(file[..10], flate.finish().unwrap()[..10]);
    // GzDecoder checks the CRC-32 and the size in the trailer
    let mut got = Vec::new();
    flate2::read::GzDecoder::new(&file[..])
        .read_to_end(&mut got)
        .unwrap();
    assert!(got == data);
}

#[test]
fn dropping_a_writer_half_way_stops_its_threads() {
    let mut w = ParDeflate::new(Vec::new(), 6);
    w.write_all(&sample(3 * BLOCK + 7)).unwrap();
    // (an error or a cancel drops the writer unfinished: this must return, not hang on the threads)
    drop(w);
}
