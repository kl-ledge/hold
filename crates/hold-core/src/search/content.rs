//! Alt F7's content rule against a file read by blocks: one size-limited regular
//! expression, the encoding found on the first block, and an overlap between blocks.

use std::sync::Arc;

use regex::{Regex, RegexBuilder};

use super::advanced::ContentRule;
use crate::preview::{Encoding, UTF8_BOM, UTF16_BE_BOM, UTF16_LE_BOM, utf8, windows_1252};

/// Why a content rule is refused ([`messages::content_error`](super::messages::content_error)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentError {
    /// Not a regular expression.
    Invalid,
    /// More than [`LIMIT`] once compiled.
    TooBig,
}

/// The compiled size a regular expression may take (spec lot 5, Sécurité).
const LIMIT: usize = 1 << 20;

/// The characters kept from one block for the next when the rule is a regular expression,
/// whose matches have no length known in advance.
const REGEX_OVERLAP: usize = 4096;

/// The bytes kept at most for a match that waits on the next block, from its start: past
/// them, the match is counted found, so that a file of one long line keeps a bounded tail
/// and is not searched again from its start at each block.
const DEFERRED: usize = 1 << 20;

/// A content rule, compiled once, fed a file's blocks in order, then told where the file
/// ends ([`finish`](Self::finish)). [`fresh`](Self::fresh) gives the same rule for another
/// file, without compiling it again.
///
/// **Bounds of a block.** The text searched is the end kept from the blocks before plus the
/// new block. One character before that end is kept as context only, so that `\b` and `^`
/// see what precedes it; and a match that reaches the last character decoded so far waits for
/// the next block or the end of the file, which decide whether `\b` or `$` hold there.
/// `^` and `$` hold at each line's start and end (`\n`, `\r\n` or `\r`).
#[derive(Debug, Clone)]
pub struct ContentMatcher {
    /// Shared by every file of a search, and by its threads.
    regex: Arc<Regex>,
    /// The characters of the previous blocks kept, so a match across a boundary is found.
    overlap: usize,
    /// Found on the first block.
    encoding: Option<Encoding>,
    /// UTF-8 told by no mark: a later block that is not UTF-8 makes it Windows-1252.
    guessed: bool,
    /// A character or a UTF-16 unit cut at the end of the last block.
    pending: Vec<u8>,
    /// The end of the text decoded so far: a character of context, then at most `overlap`
    /// characters still to search from.
    tail: String,
    /// Where the characters still to search start in `tail` (after the context).
    from: usize,
    found: bool,
}

impl ContentMatcher {
    /// The matcher of `rule`, for one file.
    pub fn new(rule: &ContentRule) -> Result<Self, ContentError> {
        let pattern = if rule.regex {
            rule.text.clone()
        } else {
            regex::escape(&rule.text)
        };
        let pattern = if rule.whole_words {
            format!(r"\b(?:{pattern})\b")
        } else {
            pattern
        };
        let regex = RegexBuilder::new(&pattern)
            .case_insensitive(!rule.case)
            .multi_line(true)
            .crlf(true)
            .size_limit(LIMIT)
            .dfa_size_limit(LIMIT)
            .build()
            .map_err(|error| match error {
                regex::Error::CompiledTooBig(_) => ContentError::TooBig,
                _ => ContentError::Invalid,
            })?;
        let overlap = if rule.regex {
            REGEX_OVERLAP
        } else {
            rule.text.chars().count()
        };
        Ok(ContentMatcher {
            regex: Arc::new(regex),
            overlap,
            encoding: None,
            guessed: false,
            pending: Vec::new(),
            tail: String::new(),
            from: 0,
            found: false,
        })
    }

    /// The same rule, compiled once already, for another file.
    pub fn fresh(&self) -> ContentMatcher {
        ContentMatcher {
            regex: self.regex.clone(),
            overlap: self.overlap,
            encoding: None,
            guessed: false,
            pending: Vec::new(),
            tail: String::new(),
            from: 0,
            found: false,
        }
    }

    /// Whether the rule is found in the file so far, `block` being its next bytes. A match
    /// that reaches the end of `block` is told by the next call, or by [`finish`](Self::finish).
    pub fn feed(&mut self, block: &[u8]) -> bool {
        if self.found || block.is_empty() {
            return self.found;
        }
        let mut bytes = std::mem::take(&mut self.pending);
        bytes.extend_from_slice(block);
        let mut bytes = bytes.as_slice();
        let encoding = match self.encoding {
            Some(encoding) => encoding,
            // WHY: a first block shorter than a byte order mark could still start one
            None if bytes.len() < UTF8_BOM.len()
                && [UTF8_BOM, UTF16_LE_BOM, UTF16_BE_BOM]
                    .iter()
                    .any(|bom| bom.starts_with(bytes)) =>
            {
                self.pending = bytes.to_vec();
                return false;
            }
            None => self.detect(&mut bytes),
        };
        // WHY: a Windows-1252 file may start with a whole block of ASCII
        let encoding = if self.guessed && utf8(bytes).is_none() {
            self.become_windows_1252()
        } else {
            encoding
        };
        let (decoded, cut) = decode(bytes, encoding);
        self.pending = cut.to_vec();
        self.search(&decoded, false)
    }

    /// Whether the rule is found in the whole file, its last block fed: what a cut character
    /// left pending is decoded (in Windows-1252 when the file was only guessed UTF-8: « un
    /// caf\xe9 » ends on an accent, not on half a character), and the end of the file is the
    /// end of the text.
    pub fn finish(&mut self) -> bool {
        if self.found {
            return true;
        }
        let pending = std::mem::take(&mut self.pending);
        let mut bytes = pending.as_slice();
        let encoding = match self.encoding {
            Some(encoding) => encoding,
            None if bytes.is_empty() => return false,
            None => self.detect(&mut bytes),
        };
        let encoding = if self.guessed && std::str::from_utf8(bytes).is_err() {
            self.become_windows_1252()
        } else {
            encoding
        };
        let decoded = match encoding {
            Encoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
            // (an odd byte or half a surrogate pair at the end: not a character)
            _ => decode(bytes, encoding).0,
        };
        self.search(&decoded, true)
    }

    /// The encoding of the file whose first bytes are `bytes`, its byte order mark skipped.
    fn detect(&mut self, bytes: &mut &[u8]) -> Encoding {
        let (encoding, bom) = detect(bytes);
        *bytes = &bytes[bom..];
        self.encoding = Some(encoding);
        self.guessed = encoding == Encoding::Utf8 && bom == 0;
        encoding
    }

    fn become_windows_1252(&mut self) -> Encoding {
        self.guessed = false;
        self.encoding = Some(Encoding::Windows1252);
        Encoding::Windows1252
    }

    /// Searches the kept tail and `decoded`; `last` when nothing comes after.
    fn search(&mut self, decoded: &str, last: bool) -> bool {
        let mut text = std::mem::take(&mut self.tail);
        text.push_str(decoded);
        // WHY: a match reaching the end may be cut by it (« facture|s », « total|est »); one
        // that ends before it is decided, its next character known. The earliest end is
        // asked, not the leftmost match's: « facture.* » is found at « facture », not left
        // waiting for the end of a 2 MiB line.
        let end = self.regex.shortest_match_at(&text, self.from);
        self.found = end.is_some_and(|end| last || end < text.len());
        if !self.found && !last {
            // a match not told yet is at most `overlap` characters, after `from`
            let mut keep = (text.len() - last_chars(&text, self.overlap).len()).max(self.from);
            if end.is_some() {
                // every match reaches the end, which only `$` or `\b` there can undo: kept
                // whole from its start, up to `DEFERRED` bytes; longer, it is counted found
                let start = self
                    .regex
                    .find_at(&text, self.from)
                    .map_or(keep, |m| m.start());
                if text.len() - start > DEFERRED {
                    self.found = true;
                    return true;
                }
                keep = keep.min(start);
            }
            let context = text[..keep]
                .char_indices()
                .next_back()
                .map_or(keep, |(at, _)| at);
            self.tail = text[context..].to_string();
            self.from = keep - context;
        }
        self.found
    }
}

/// The encoding of a file starting with `head`, and the length of its byte order mark: UTF-16
/// or UTF-8 by their mark, otherwise UTF-8 if it is (a character cut at the end allowed),
/// otherwise Windows-1252, where any byte is a character (a binary file too).
fn detect(head: &[u8]) -> (Encoding, usize) {
    if head.starts_with(UTF16_LE_BOM) {
        (Encoding::Utf16Le, UTF16_LE_BOM.len())
    } else if head.starts_with(UTF16_BE_BOM) {
        (Encoding::Utf16Be, UTF16_BE_BOM.len())
    } else if head.starts_with(UTF8_BOM) {
        (Encoding::Utf8, UTF8_BOM.len())
    } else if let Some(utf16) = utf16_unmarked(head) {
        (utf16, 0)
    } else if utf8(head).is_some() {
        (Encoding::Utf8, 0)
    } else {
        (Encoding::Windows1252, 0)
    }
}

/// UTF-16 told by no mark, as Notepad and PowerShell may write it: in the first
/// [`UNMARKED_SAMPLE`] bytes, most units have a zero high byte (Latin text) on one side and
/// almost none on the other. A binary file has zeros on both sides, a text in UTF-8 or
/// Windows-1252 none.
fn utf16_unmarked(head: &[u8]) -> Option<Encoding> {
    let (pairs, _) = head[..head.len().min(UNMARKED_SAMPLE)].as_chunks::<2>();
    if pairs.len() < 2 {
        return None;
    }
    let zeros = |side: usize| pairs.iter().filter(|p| p[side] == 0).count() * 10;
    let (even, odd) = (zeros(0), zeros(1));
    // (at least 6 units in 10 zero on one side, at most 1 in 10 on the other)
    let n = pairs.len();
    if odd >= 6 * n && even <= n {
        Some(Encoding::Utf16Le)
    } else if even >= 6 * n && odd <= n {
        Some(Encoding::Utf16Be)
    } else {
        None
    }
}

/// The bytes looked at for [`utf16_unmarked`].
const UNMARKED_SAMPLE: usize = 4096;

/// `bytes` decoded, and apart the bytes of a character or a unit cut at their end.
fn decode(bytes: &[u8], encoding: Encoding) -> (String, &[u8]) {
    match encoding {
        Encoding::Utf8 => {
            let (whole, cut) = bytes.split_at(bytes.len() - utf8_cut(bytes));
            (String::from_utf8_lossy(whole).into_owned(), cut)
        }
        Encoding::Utf16Le => utf16(bytes, u16::from_le_bytes),
        Encoding::Utf16Be => utf16(bytes, u16::from_be_bytes),
        Encoding::Windows1252 => (bytes.iter().map(|&b| windows_1252(b)).collect(), &[]),
    }
}

/// How many bytes at the end of `bytes` start a UTF-8 character they do not finish.
fn utf8_cut(bytes: &[u8]) -> usize {
    for back in 1..=bytes.len().min(3) {
        let byte = bytes[bytes.len() - back];
        let len = match byte {
            0x80..=0xbf => continue,
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => return 0,
        };
        return if len > back { back } else { 0 };
    }
    0
}

/// UTF-16 units of `bytes`; an odd last byte and a high surrogate at the end set apart.
fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> (String, &[u8]) {
    let (pairs, odd) = bytes.as_chunks::<2>();
    let mut units: Vec<u16> = pairs.iter().map(|&pair| unit(pair)).collect();
    let mut cut = odd.len();
    if units.last().is_some_and(|u| (0xd800..0xdc00).contains(u)) {
        units.pop();
        cut += 2;
    }
    (
        String::from_utf16_lossy(&units),
        &bytes[bytes.len() - cut..],
    )
}

/// The last `n` characters of `text`.
fn last_chars(text: &str, n: usize) -> &str {
    match text.char_indices().rev().nth(n.saturating_sub(1)) {
        Some((at, _)) if n > 0 => &text[at..],
        _ if n == 0 => "",
        _ => text,
    }
}
