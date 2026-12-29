//! A video or a sound, served by pieces (decision 170): the `Range` a request asks, and what is
//! answered. Never the whole file in memory: at most [`CHUNK`] at a time.

use std::path::PathBuf;

/// The most bytes one answer carries; the WebView asks for the rest as it plays.
pub const CHUNK: u64 = 1 << 20;

/// The file a video or a sound is read from: itself, or its temporary copy out of an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaFile {
    /// Where it is read.
    pub path: PathBuf,
    /// Its size, as it was read: the WebView is told it.
    pub len: u64,
    /// Its container's MIME type.
    pub mime: &'static str,
}

/// What a request for a piece of a video or a sound gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaAnswer {
    /// The bytes from `start`, out of `total` (`206 Partial Content`).
    Part {
        /// The file's MIME type.
        mime: &'static str,
        /// Where the bytes start in the file.
        start: u64,
        /// The file's size.
        total: u64,
        /// The bytes, at most [`CHUNK`].
        bytes: Vec<u8>,
    },
    /// The range asked is not in the file, or is not one (`416`).
    Unsatisfiable {
        /// The file's size.
        total: u64,
    },
}

/// What to do with a piece: `None` when there is none to give (another token, a file that does
/// not answer), a `404`.
pub type MediaRespond = Box<dyn FnOnce(Option<MediaAnswer>) + Send>;

/// The first byte and the number of bytes to read for the `Range` header `range` of a file of
/// `len` bytes; at most [`CHUNK`]. No header reads from the start, as `bytes=0-` (an answer is
/// always a piece). Of several ranges only the first is read: the WebView asks one at a time.
/// `None`: not a range of bytes, or not one inside the file (`416`).
pub fn byte_range(range: Option<&str>, len: u64) -> Option<(u64, u64)> {
    let asked = match range {
        None => Span::Between(0, u64::MAX),
        Some(header) => span(ranges(header)?.split(',').next()?)?,
    };
    let (start, last) = asked.within(len)?;
    Some((start, last.min(start + CHUNK - 1) - start + 1))
}

/// What to answer of something held whole in memory (a clip of « Quoi de neuf »).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Portion {
    /// All of it (`200`): no range asked, several, or a header that is not one.
    Whole,
    /// Its bytes from `start` to `last`, both included (`206`).
    Part {
        /// The first byte.
        start: u64,
        /// The last byte.
        last: u64,
    },
    /// The range asked has none of its bytes (`416`).
    Outside,
}

/// What the `Range` header `range` asks of something of `len` bytes. Unlike [`byte_range`], it
/// is never cut short, and a header it cannot follow is ignored, as HTTP has it.
pub fn portion(range: Option<&str>, len: u64) -> Portion {
    // (a second range leaves a comma in the first: not a number)
    let Some(asked) = range.and_then(ranges).and_then(span) else {
        return Portion::Whole;
    };
    match asked.within(len) {
        Some((start, last)) => Portion::Part { start, last },
        None => Portion::Outside,
    }
}

/// One range, as a header writes it.
enum Span {
    /// From a byte to another, included; to the end for `u64::MAX`.
    Between(u64, u64),
    /// The last bytes, so many.
    Last(u64),
}

impl Span {
    /// Its first and its last byte in `len` bytes; `None` when it has none there.
    fn within(self, len: u64) -> Option<(u64, u64)> {
        let (start, last) = match self {
            Span::Between(start, last) => (start, last),
            Span::Last(count) => (len.saturating_sub(count), u64::MAX),
        };
        (start < len && start <= last).then(|| (start, last.min(len - 1)))
    }
}

/// The ranges of a `Range` header in bytes.
fn ranges(header: &str) -> Option<&str> {
    let (unit, ranges) = header.split_once('=')?;
    (unit.trim() == "bytes").then_some(ranges)
}

/// Reads `a-b`, `a-` or `-n`; `None` for anything else, an end before its start too.
fn span(text: &str) -> Option<Span> {
    let (from, to) = text.trim().split_once('-')?;
    match (from, to) {
        ("", count) => number(count).map(Span::Last),
        (start, "") => Some(Span::Between(number(start)?, u64::MAX)),
        (start, last) => {
            let (start, last) = (number(start)?, number(last)?);
            (start <= last).then_some(Span::Between(start, last))
        }
    }
}

/// A number in digits only (`parse` alone takes a `+` too); one too big for a file is the
/// biggest there is.
fn number(text: &str) -> Option<u64> {
    let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| text.parse().unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEN: u64 = 10 << 20;

    fn range(header: &str) -> Option<(u64, u64)> {
        byte_range(Some(header), LEN)
    }

    #[test]
    fn a_range_is_read_a_chunk_at_most() {
        assert_eq!(range("bytes=0-99"), Some((0, 100)));
        assert_eq!(range("bytes=100-100"), Some((100, 1)));
        assert_eq!(range("bytes=0-"), Some((0, CHUNK)));
        assert_eq!(range("bytes=5000-"), Some((5000, CHUNK)));
        assert_eq!(
            range("bytes=0-99999999"),
            Some((0, CHUNK)),
            "past the end, and too long"
        );
        assert_eq!(range(&format!("bytes={}-", LEN - 10)), Some((LEN - 10, 10)));
        assert_eq!(
            range(&format!("bytes={}-{}", LEN - 10, LEN * 2)),
            Some((LEN - 10, 10))
        );
        assert_eq!(
            range("bytes=-500"),
            Some((LEN - 500, 500)),
            "the last bytes"
        );
        assert_eq!(
            range(&format!("bytes=-{}", LEN * 2)),
            Some((0, CHUNK)),
            "all of it"
        );
        assert_eq!(
            range("bytes=0-9, 20-29"),
            Some((0, 10)),
            "the first range only"
        );
        assert_eq!(range("  bytes = 0-9 "), Some((0, 10)));
    }

    #[test]
    fn no_header_reads_from_the_start() {
        assert_eq!(byte_range(None, LEN), Some((0, CHUNK)));
        assert_eq!(byte_range(None, 300), Some((0, 300)));
    }

    #[test]
    fn what_is_not_inside_the_file_is_refused() {
        for header in [
            format!("bytes={LEN}-"),
            format!("bytes={LEN}-{}", LEN + 5),
            "bytes=10-5".into(),
            "bytes=-0".into(),
            "bytes=-".into(),
            "bytes=".into(),
            "bytes=a-b".into(),
            "bytes=+1-2".into(),
            "bytes=1--2".into(),
            "items=0-9".into(),
            "0-9".into(),
            String::new(),
            "bytes=99999999999999999999999-".into(),
        ] {
            assert_eq!(range(&header), None, "{header}");
        }
        assert_eq!(
            byte_range(None, 0),
            None,
            "an empty file has no byte to give"
        );
        assert_eq!(byte_range(Some("bytes=0-"), 0), None);
    }

    #[test]
    fn a_range_of_what_is_in_memory_is_answered_to_its_end() {
        let part = |start, last| Portion::Part { start, last };
        for (header, wanted) in [
            ("bytes=0-", part(0, LEN - 1)),
            ("bytes=0-99", part(0, 99)),
            ("bytes=100-100", part(100, 100)),
            ("bytes=5000-", part(5000, LEN - 1)),
            ("bytes=5000-99999999999999999999999", part(5000, LEN - 1)),
            ("bytes=-500", part(LEN - 500, LEN - 1)),
            ("bytes=-99999999999", part(0, LEN - 1)),
        ] {
            assert_eq!(portion(Some(header), LEN), wanted, "{header}");
        }
    }

    #[test]
    fn what_is_not_one_range_is_answered_whole() {
        assert_eq!(portion(None, LEN), Portion::Whole);
        for header in [
            "",
            "0-9",
            "items=0-9",
            "bytes=",
            "bytes=-",
            "bytes=a-b",
            "bytes=+1-2",
            "bytes=1--2",
            "bytes=10-5",
            "bytes=0-9, 20-29",
            "bytes=0-9,",
        ] {
            assert_eq!(portion(Some(header), LEN), Portion::Whole, "{header}");
        }
    }

    #[test]
    fn a_range_past_the_end_is_outside() {
        for header in [
            format!("bytes={LEN}-"),
            format!("bytes={LEN}-{}", LEN + 5),
            "bytes=99999999999999999999999-".into(),
            "bytes=-0".into(),
        ] {
            assert_eq!(portion(Some(&header), LEN), Portion::Outside, "{header}");
        }
        for header in ["bytes=0-", "bytes=-5"] {
            assert_eq!(portion(Some(header), 0), Portion::Outside, "{header}");
        }
    }
}
