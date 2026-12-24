//! A text file's bytes, decoded.

use super::TEXT_MAX;
use crate::format::size_short_fr;

/// The encoding a text was read with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// UTF-8, with or without its byte order mark.
    Utf8,
    /// UTF-16, little-endian, told by its byte order mark.
    Utf16Le,
    /// UTF-16, big-endian, told by its byte order mark.
    Utf16Be,
    /// Windows-1252: what is neither of the others.
    Windows1252,
}

/// A decoded text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    /// The text, without its byte order mark.
    pub text: String,
    /// How it was read.
    pub encoding: Encoding,
}

pub(crate) const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";
pub(crate) const UTF16_LE_BOM: &[u8] = b"\xff\xfe";
pub(crate) const UTF16_BE_BOM: &[u8] = b"\xfe\xff";

/// Whether a file starting with `head` is text: UTF-16 by its mark, or no null byte.
pub(super) fn is_text(head: &[u8]) -> bool {
    head.starts_with(UTF16_LE_BOM) || head.starts_with(UTF16_BE_BOM) || !head.contains(&0)
}

/// The text of a file, or of its first bytes: UTF-8, UTF-16 with a byte order mark,
/// otherwise Windows-1252. A character cut at the end is dropped.
pub fn decode(bytes: &[u8]) -> Text {
    let (text, encoding) = if let Some(rest) = bytes.strip_prefix(UTF16_LE_BOM) {
        (utf16(rest, u16::from_le_bytes), Encoding::Utf16Le)
    } else if let Some(rest) = bytes.strip_prefix(UTF16_BE_BOM) {
        (utf16(rest, u16::from_be_bytes), Encoding::Utf16Be)
    } else if let Some(rest) = bytes.strip_prefix(UTF8_BOM) {
        // the mark says UTF-8: a bad byte does not make it something else
        let text = utf8(rest).map_or_else(
            || String::from_utf8_lossy(rest).into(),
            |(text, _)| text.to_owned(),
        );
        (text, Encoding::Utf8)
    } else if let Some((text, _)) =
        utf8(bytes).filter(|&(text, cut)| !is_final_capital_or_accent(text, cut, bytes.len()))
    {
        (text.to_owned(), Encoding::Utf8)
    } else {
        let text = bytes.iter().map(|&b| windows_1252(b)).collect();
        (text, Encoding::Windows1252)
    };
    Text { text, encoding }
}

/// The text of a file read as `forced` says (Paramètres › Visionneuse › Encodage), or as
/// [`decode`] finds it with `None` (« Automatique »). A byte order mark of the encoding forced
/// is left out; a byte that is not of it shows as U+FFFD.
pub fn decode_as(bytes: &[u8], forced: Option<Encoding>) -> Text {
    let text = match forced {
        None => return decode(bytes),
        Some(Encoding::Utf8) => {
            let rest = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
            match utf8(rest) {
                Some((text, _)) => text.to_owned(),
                None => String::from_utf8_lossy(rest).into_owned(),
            }
        }
        Some(Encoding::Utf16Le) => utf16(
            bytes.strip_prefix(UTF16_LE_BOM).unwrap_or(bytes),
            u16::from_le_bytes,
        ),
        Some(Encoding::Utf16Be) => utf16(
            bytes.strip_prefix(UTF16_BE_BOM).unwrap_or(bytes),
            u16::from_be_bytes,
        ),
        Some(Encoding::Windows1252) => bytes.iter().map(|&b| windows_1252(b)).collect(),
    };
    Text {
        text,
        encoding: forced.unwrap_or(Encoding::Utf8),
    }
}

/// The encoding `viewer.encoding` forces; `None`: « Automatique ».
pub fn forced(setting: crate::settings::ViewerEncoding) -> Option<Encoding> {
    use crate::settings::ViewerEncoding as E;
    match setting {
        E::Auto => None,
        E::Utf8 => Some(Encoding::Utf8),
        E::Utf16Le => Some(Encoding::Utf16Le),
        E::Utf16Be => Some(Encoding::Utf16Be),
        E::Windows1252 => Some(Encoding::Windows1252),
    }
}

/// The line under a text of which only the start is shown; `None` when all of it is.
pub fn truncated_line(shown: u64, size: u64) -> Option<String> {
    (shown < size).then(|| {
        format!(
            "Début du fichier : {} sur {}",
            size_short_fr(shown),
            size_short_fr(size)
        )
    })
}

/// `bytes` as UTF-8, and apart from it the bytes of a character cut at the end; `None` if
/// it is not UTF-8.
pub(crate) fn utf8(bytes: &[u8]) -> Option<(&str, &[u8])> {
    let end = match std::str::from_utf8(bytes) {
        Ok(text) => return Some((text, &[])),
        Err(error) if error.error_len().is_none() => error.valid_up_to(),
        Err(_) => return None,
    };
    let (valid, cut) = bytes.split_at(end);
    Some((std::str::from_utf8(valid).ok()?, cut))
}

/// `caf\xe9` or `CAF\xc9`, a whole Windows-1252 file, also looks like a cut character: it
/// is one only if the read stopped there or something else already shows UTF-8. A lone
/// `0xc2` or `0xc3` still counts as cut: they start the accented letters of UTF-8 text.
fn is_final_capital_or_accent(text: &str, cut: &[u8], len: usize) -> bool {
    matches!(cut, [0xc4..=0xff])
        && text.is_ascii()
        && u64::try_from(len).is_ok_and(|len| len < TEXT_MAX)
}

/// UTF-16 units, an odd last byte and half a surrogate pair at the end left out.
fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let (pairs, _) = bytes.as_chunks::<2>();
    let mut units: Vec<u16> = pairs.iter().map(|&pair| unit(pair)).collect();
    if units.last().is_some_and(|u| (0xd800..0xdc00).contains(u)) {
        units.pop();
    }
    String::from_utf16_lossy(&units)
}

/// A Windows-1252 byte. It is Latin-1 but for 0x80 to 0x9F, where the five bytes it leaves
/// undefined stay the C1 control of the same value.
pub(crate) fn windows_1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9f => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(bytes: &[u8], text: &str, encoding: Encoding) {
        let got = decode(bytes);
        assert_eq!(
            (got.text.as_str(), got.encoding),
            (text, encoding),
            "{bytes:?}"
        );
    }

    #[test]
    fn utf8_without_bom() {
        check("été €".as_bytes(), "été €", Encoding::Utf8);
    }

    #[test]
    fn utf8_bom_is_dropped() {
        check(b"\xef\xbb\xbfabc", "abc", Encoding::Utf8);
    }

    #[test]
    fn utf16_both_orders() {
        check(b"\xff\xfe\xe9\0t\0", "ét", Encoding::Utf16Le);
        check(b"\xfe\xff\0\xe9\0t", "ét", Encoding::Utf16Be);
        check(b"\xff\xfe\x3d\xd8\0\xde", "\u{1f600}", Encoding::Utf16Le);
        // cut in the middle of a unit, then of a surrogate pair
        check(b"\xff\xfea\0b", "a", Encoding::Utf16Le);
        check(b"\xff\xfea\0\x3d\xd8", "a", Encoding::Utf16Le);
        check(b"\xff\xfe\0\xdea\0", "\u{fffd}a", Encoding::Utf16Le);
    }

    #[test]
    fn windows_1252_when_not_utf8() {
        check(b"\xe9t\xe9", "été", Encoding::Windows1252);
        check(b"\x80\x9c\x81\xff", "€œ\u{81}ÿ", Encoding::Windows1252);
        // a lone accent ending a file read whole is not a cut character
        check(b"caf\xe9", "café", Encoding::Windows1252);
        check(b"CAF\xc9", "CAFÉ", Encoding::Windows1252);
    }

    #[test]
    fn cut_utf8_char_is_dropped() {
        check(&"é".as_bytes()[..1], "", Encoding::Utf8);
        check(b"abc\xc3", "abc", Encoding::Utf8);
        check(b"abc\xe2\x82", "abc", Encoding::Utf8);
        check(b"\xc3\xa9t\xc3\xa9 \xe2", "été ", Encoding::Utf8);
        check(b"\xef\xbb\xbfabc\xc3", "abc", Encoding::Utf8);
        check(b"\xef\xbb\xbfabc\xe2", "abc", Encoding::Utf8);
        let mut long = vec![b'a'; TEXT_MAX as usize - 1];
        long.push(0xe2);
        let got = decode(&long);
        assert_eq!(got.encoding, Encoding::Utf8);
        assert_eq!(got.text.len(), long.len() - 1);
    }

    #[test]
    fn empty_file_is_text() {
        check(b"", "", Encoding::Utf8);
        check(b"\xff\xfe", "", Encoding::Utf16Le);
    }

    #[test]
    fn a_truncated_file_says_how_much_is_shown() {
        let nb = '\u{a0}';
        assert_eq!(
            truncated_line(2 << 20, 480 << 20),
            Some(format!("Début du fichier : 2{nb}Mo sur 480{nb}Mo"))
        );
        assert_eq!(truncated_line(260, 260), None);
        assert_eq!(truncated_line(260, 12), None, "the file shrank meanwhile");
    }

    #[test]
    fn a_forced_encoding_reads_as_it_says() {
        let latin = b"caf\xe9";
        assert_eq!(decode_as(latin, None).encoding, Encoding::Windows1252);
        // (a byte that is not UTF-8 shows; one cut at the end is dropped, as `decode` does)
        assert_eq!(
            decode_as(b"caf\xe9!", Some(Encoding::Utf8)).text,
            "caf\u{fffd}!"
        );
        assert_eq!(decode_as(latin, Some(Encoding::Utf8)).text, "caf");
        let utf8 = "été".as_bytes();
        assert_eq!(decode_as(utf8, Some(Encoding::Windows1252)).text, "Ã©tÃ©");
        assert_eq!(
            decode_as(b"\xff\xfe\xe9\0", Some(Encoding::Utf16Le)).text,
            "é"
        );
        assert_eq!(decode_as(b"\0\xe9\0t", Some(Encoding::Utf16Be)).text, "ét");
        assert_eq!(decode_as(b"\xef\xbb\xbfa", Some(Encoding::Utf8)).text, "a");
    }
}
