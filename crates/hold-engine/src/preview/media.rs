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
    let (start, end) = match range {
        None => (0, u64::MAX),
        Some(header) => {
            let (unit, ranges) = header.split_once('=')?;
            if unit.trim() != "bytes" {
                return None;
            }
            let first = ranges.split(',').next()?.trim();
            let (from, to) = first.split_once('-')?;
            match (number(from), to) {
                // (the last `to` bytes)
                (None, to) if from.is_empty() => {
                    let last = number(to).filter(|&n| n > 0)?;
                    (len.saturating_sub(last), u64::MAX)
                }
                (Some(start), "") => (start, u64::MAX),
                (Some(start), to) => (start, number(to)?),
                (None, _) => return None,
            }
        }
    };
    if start >= len || end < start {
        return None;
    }
    let last = end.min(len - 1).min(start + CHUNK - 1);
    Some((start, last - start + 1))
}

/// A number in digits only (`parse` alone takes a `+` too).
fn number(text: &str) -> Option<u64> {
    let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| text.parse().ok()).flatten()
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
}
