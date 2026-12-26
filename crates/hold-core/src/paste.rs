//! A paste without files (lot 8, « Coller une image ou un texte (Ctrl V) »): what the clipboard
//! gives a folder when it holds no files, which of its formats wins (the text, then a PNG, then a
//! bitmap: decision 25), and the name of the file written (« Texte collé 2026-12-25 11-40.txt »).
//! Pure: the clipboard is read on its own thread by the engine (`hold-engine`'s `clip`, Windows'
//! side in `hold-win`), the file written by an operation ([`crate::ops::Work::Paste`]).

use std::fmt;
use std::sync::Arc;

use crate::format::{LocalOffset, civil_from_days};

/// What a paste without files writes.
#[derive(Clone, PartialEq, Eq)]
pub enum Pasted {
    /// A text, written as it is in UTF-8, without a BOM, as a `.txt`.
    Text(String),
    /// A picture, the bytes of a PNG file: the clipboard's own PNG, or its bitmap encoded.
    Png(Arc<[u8]>),
}

impl fmt::Debug for Pasted {
    // (a picture's bytes would fill a test's failure, or a log)
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Pasted::Text(text) => f.debug_tuple("Text").field(text).finish(),
            Pasted::Png(png) => write!(f, "Png({} bytes)", png.len()),
        }
    }
}

impl Pasted {
    /// The bytes the file gets.
    pub fn bytes(&self) -> &[u8] {
        match self {
            Pasted::Text(text) => text.as_bytes(),
            Pasted::Png(png) => png,
        }
    }
}

/// What the clipboard held, read for a Ctrl V that found no files on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clipped {
    /// A text or a picture, to write.
    Content(Pasted),
    /// No format at all: « Le presse-papiers est vide. »
    Empty,
    /// Formats, but none Hold writes (nor a text made of spaces only): « Le presse-papiers ne
    /// contient ni fichiers, ni texte, ni image. »
    Unknown,
}

/// What « Coller » would paste, as a cheap look at the clipboard's formats tells it (nothing is
/// opened nor read): the menu's words come from it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PasteKind {
    /// Nothing Hold pastes: « Coller », greyed.
    #[default]
    Nothing,
    /// Files: « Coller ».
    Files,
    /// A text: « Coller le texte ».
    Text,
    /// A picture: « Coller l'image ».
    Image,
}

impl PasteKind {
    /// The kind of the formats there, in the paste's order: files, then a text, then a picture.
    pub fn of(files: bool, text: bool, picture: bool) -> Self {
        match (files, text, picture) {
            (true, _, _) => Self::Files,
            (false, true, _) => Self::Text,
            (false, false, true) => Self::Image,
            (false, false, false) => Self::Nothing,
        }
    }

    /// The menu row's words.
    pub fn label(self) -> &'static str {
        match self {
            Self::Nothing | Self::Files => "Coller",
            Self::Text => "Coller le texte",
            Self::Image => "Coller l'image",
        }
    }
}

/// Which of the clipboard's formats a paste writes (decision 25): its text, unless it is made of
/// spaces only; else its PNG; else its bitmap, as a PNG (`bitmap` encodes it). Each is read only
/// when the ones before gave nothing: Windows may make a format only when it is asked for it.
/// `None` when none gives anything.
pub fn pick(
    text: impl FnOnce() -> Option<String>,
    png: impl FnOnce() -> Option<Vec<u8>>,
    bitmap: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<Pasted> {
    if let Some(text) = text().filter(|t| !t.trim().is_empty()) {
        return Some(Pasted::Text(text));
    }
    if let Some(png) = png().filter(|b| !b.is_empty()) {
        return Some(Pasted::Png(png.into()));
    }
    bitmap()
        .filter(|b| !b.is_empty())
        .map(|png| Pasted::Png(png.into()))
}

/// The name a paste's file gets: « Texte collé 2026-12-25 11-40.txt », « Image collée
/// 2026-12-25 11-40.png », at the local time of `at_ms` (when the clipboard was read). A name
/// taken there is the engine's to change (`nom (2).ext`), as it writes.
pub fn file_name(content: &Pasted, at_ms: i64, tz: &dyn LocalOffset) -> String {
    let local = at_ms.saturating_add(i64::from(tz.offset_seconds(at_ms)) * 1000);
    let secs = local.div_euclid(1000);
    let (days, of_day) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (year, month, day) = civil_from_days(days);
    let (hour, minute) = (of_day / 3600, of_day % 3600 / 60);
    let (what, ext) = match content {
        Pasted::Text(_) => ("Texte collé", "txt"),
        Pasted::Png(_) => ("Image collée", "png"),
    };
    format!("{what} {year:04}-{month:02}-{day:02} {hour:02}-{minute:02}.{ext}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::FixedOffset;

    /// 2026-12-25 11:40:30 UTC.
    const CHRISTMAS: i64 = 1_798_198_830_000;

    fn text(s: &str) -> Pasted {
        Pasted::Text(s.to_string())
    }

    fn png() -> Pasted {
        Pasted::Png(Arc::from(&b"\x89PNG"[..]))
    }

    #[test]
    fn names_at_a_fixed_time() {
        let utc = FixedOffset(0);
        assert_eq!(
            file_name(&text("x"), CHRISTMAS, &utc),
            "Texte collé 2026-12-25 11-40.txt"
        );
        assert_eq!(
            file_name(&png(), CHRISTMAS, &utc),
            "Image collée 2026-12-25 11-40.png"
        );
    }

    #[test]
    fn the_name_is_at_local_time_across_midnight() {
        // 23:59:59 in Paris (UTC+1) is the day before in UTC; one second later is the next day
        let paris = FixedOffset(3600);
        let before = 1_798_239_599_000; // 2026-12-25 22:59:59 UTC
        assert_eq!(
            file_name(&text("x"), before, &paris),
            "Texte collé 2026-12-25 23-59.txt"
        );
        assert_eq!(
            file_name(&text("x"), before + 1000, &paris),
            "Texte collé 2026-12-26 00-00.txt"
        );
        // west of UTC: New York in winter, five hours behind
        let new_york = FixedOffset(-5 * 3600);
        assert_eq!(
            file_name(&png(), CHRISTMAS, &new_york),
            "Image collée 2026-12-25 06-40.png"
        );
        // and a year ending
        let new_year = 1_798_761_600_000; // 2027-01-01 00:00 UTC
        assert_eq!(
            file_name(&png(), new_year, &new_york),
            "Image collée 2026-12-31 19-00.png"
        );
    }

    #[test]
    fn the_text_comes_first_then_the_png_then_the_bitmap() {
        let some = |b: &[u8]| Some(b.to_vec());
        assert_eq!(
            pick(|| Some("bonjour".into()), || some(b"png"), || some(b"bmp")),
            Some(text("bonjour"))
        );
        assert_eq!(
            pick(|| None, || some(b"png"), || some(b"bmp")),
            Some(Pasted::Png(Arc::from(&b"png"[..])))
        );
        assert_eq!(
            pick(|| None, || None, || some(b"bmp")),
            Some(Pasted::Png(Arc::from(&b"bmp"[..])))
        );
        assert_eq!(pick(|| None, || None, || None), None);
    }

    #[test]
    fn a_text_of_spaces_only_is_no_text_and_what_follows_is_read_only_when_needed() {
        let some = |b: &[u8]| Some(b.to_vec());
        assert_eq!(
            pick(|| Some(" \r\n\t ".into()), || some(b"png"), || None),
            Some(Pasted::Png(Arc::from(&b"png"[..])))
        );
        assert_eq!(pick(|| Some("   ".into()), || None, || None), None);
        // an empty picture is none
        assert_eq!(pick(|| None, || some(b""), || None), None);
        // a text found: the pictures are not even asked for
        let asked = std::cell::Cell::new(false);
        pick(
            || Some("x".into()),
            || {
                asked.set(true);
                None
            },
            || {
                asked.set(true);
                None
            },
        );
        assert!(!asked.get());
    }

    #[test]
    fn the_text_is_written_as_it_is_without_a_bom() {
        let t = text("é\r\nà");
        assert_eq!(t.bytes(), "é\r\nà".as_bytes());
        assert_ne!(&t.bytes()[..3], b"\xEF\xBB\xBF");
    }

    #[test]
    fn the_menu_says_what_a_paste_would_bring() {
        assert_eq!(PasteKind::of(true, true, true), PasteKind::Files);
        assert_eq!(PasteKind::of(false, true, true), PasteKind::Text);
        assert_eq!(PasteKind::of(false, false, true), PasteKind::Image);
        assert_eq!(PasteKind::of(false, false, false), PasteKind::Nothing);
        assert_eq!(PasteKind::Files.label(), "Coller");
        assert_eq!(PasteKind::Text.label(), "Coller le texte");
        assert_eq!(PasteKind::Image.label(), "Coller l'image");
        assert_eq!(PasteKind::Nothing.label(), "Coller");
    }
}
