// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/names.rs at 00303a5, adapted for Hold.

use super::*;

#[test]
fn cp857_names() {
    // "Şirket ığüşöç" in CP857
    let raw = [
        0x9E, b'i', b'r', b'k', b'e', b't', b' ', 0x8D, 0xA7, 0x81, 0x9F, 0x94, 0x87,
    ];
    assert_eq!(decode_codepage(&raw, 857).as_deref(), Some("Şirket ığüşöç"));
    // the fallback is the code page 437 reading of the same bytes
    let read_437 = decode_codepage(&raw, 437).unwrap();
    assert_eq!(
        entry_name_in(&raw, Cow::Owned(read_437), 857),
        "Şirket ığüşöç"
    );
    assert_eq!(
        entry_name("Şirket".as_bytes(), Cow::Borrowed("?")),
        "Şirket"
    );
    assert_eq!(
        entry_name(b"plain.txt", Cow::Borrowed("plain.txt")),
        "plain.txt"
    );
}

#[test]
fn unicode_path_name_is_kept() {
    // Shift JIS header bytes for a Japanese folder name. The reader resolved the Unicode
    // Path field into the fallback and that name must not be decoded again as OEM bytes.
    let raw = [0x83, 0x65, 0x83, 0x58, 0x83, 0x67];
    assert_eq!(entry_name(&raw, Cow::Borrowed("テスト")), "テスト");
}
