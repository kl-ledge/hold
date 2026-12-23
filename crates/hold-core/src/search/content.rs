//! Alt F7's content rule against a file read by blocks: one size-limited regular
//! expression, the encoding found on the first block, and an overlap between blocks.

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

/// A content rule, compiled once, fed a file's blocks in order.
#[derive(Debug)]
pub struct ContentMatcher {
    regex: Regex,
    /// The characters of the previous blocks kept, so a match across a boundary is found.
    overlap: usize,
    /// Found on the first block.
    encoding: Option<Encoding>,
    /// UTF-8 told by no mark: a later block that is not UTF-8 makes it Windows-1252.
    guessed: bool,
    /// A character or a UTF-16 unit cut at the end of the last block.
    pending: Vec<u8>,
    /// The end of the text decoded so far, at most `overlap` characters.
    tail: String,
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
            .size_limit(LIMIT)
            .dfa_size_limit(LIMIT)
            .build()
            .map_err(|error| match error {
                regex::Error::CompiledTooBig(_) => ContentError::TooBig,
                _ => ContentError::Invalid,
            })?;
        // WHY one more character than the text: the `\b` before a whole word needs the one
        // before it.
        let overlap = if rule.regex {
            REGEX_OVERLAP
        } else {
            rule.text.chars().count() + 1
        };
        Ok(ContentMatcher {
            regex,
            overlap,
            encoding: None,
            guessed: false,
            pending: Vec::new(),
            tail: String::new(),
            found: false,
        })
    }

    /// Whether the rule is found in the file so far, `block` being its next bytes.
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
            None => {
                let (encoding, bom) = detect(bytes);
                bytes = &bytes[bom..];
                self.encoding = Some(encoding);
                self.guessed = encoding == Encoding::Utf8 && bom == 0;
                encoding
            }
        };
        // WHY: a Windows-1252 file may start with a whole block of ASCII
        let encoding = if self.guessed && utf8(bytes).is_none() {
            self.guessed = false;
            self.encoding = Some(Encoding::Windows1252);
            Encoding::Windows1252
        } else {
            encoding
        };
        let (decoded, cut) = decode(bytes, encoding);
        self.pending = cut.to_vec();
        let mut text = std::mem::take(&mut self.tail);
        text.push_str(&decoded);
        self.found = self.regex.is_match(&text);
        self.tail = last_chars(&text, self.overlap).to_string();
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
    } else if utf8(head).is_some() {
        (Encoding::Utf8, 0)
    } else {
        (Encoding::Windows1252, 0)
    }
}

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
