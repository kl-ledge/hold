//! « Comparer deux fichiers » (lot 8, PR 34): what the two files are, then their differences, line
//! by line and, in a changed line, word by word (decisions 230, 232, 233, 236). Pure: the engine
//! reads the files and calls [`compare`] off the window's thread (decision 237).

use std::ops::Range;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use similar::{Algorithm, ChangeTag, DiffOp, TextDiff, capture_diff_slices_deadline};

/// The most a count of the differences searches for the finest one (decision 244): past it,
/// `similar` gives a coarser one, still true, and Hold is never held longer.
const SEARCH: Duration = Duration::from_millis(250);

/// Beyond this, for either file, no line by line view: the verdict only (decision 230).
pub const MAX_TEXT: u64 = 16 << 20;
/// The bytes looked at for a nul, which says a file is not text (decision 232).
const SNIFF: usize = 8 << 10;

/// How a text file is written (decision 232).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Encoding {
    /// UTF-8 without a BOM.
    Utf8,
    /// UTF-8 with its BOM.
    Utf8Bom,
    /// UTF-16, little end first, with its BOM.
    Utf16Le,
    /// UTF-16, big end first, with its BOM.
    Utf16Be,
}

/// The ends of a text's lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineEnds {
    /// `\r\n` only.
    Crlf,
    /// `\n` only.
    Lf,
    /// Both.
    Mixed,
    /// One line, or none.
    None,
}

/// Why only the verdict is shown (decisions 230, 232).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NoLines {
    /// One of the two is over [`MAX_TEXT`].
    TooBig,
    /// One of the two is not text.
    NotText,
}

/// A text read: its lines, each without its end, and how it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    /// How it is written.
    pub encoding: Encoding,
    /// Its lines' ends.
    pub line_ends: LineEnds,
    /// Its lines, each without its end.
    pub lines: Vec<String>,
    /// Each line's end (`"\r\n"`, `"\n"` or nothing for the last).
    pub ends: Vec<&'static str>,
}

/// `bytes` as text, when they are (decision 232): UTF-8, with or without its BOM and without a nul
/// in their first 8 KB, or UTF-16 with its BOM.
pub fn decode(bytes: &[u8]) -> Option<Text> {
    let (encoding, text) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        (Encoding::Utf8Bom, String::from_utf8(rest.to_vec()).ok()?)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        (Encoding::Utf16Le, utf16(rest, u16::from_le_bytes)?)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        (Encoding::Utf16Be, utf16(rest, u16::from_be_bytes)?)
    } else {
        if bytes[..bytes.len().min(SNIFF)].contains(&0) {
            return None;
        }
        (Encoding::Utf8, String::from_utf8(bytes.to_vec()).ok()?)
    };
    let (mut lines, mut ends) = (Vec::new(), Vec::new());
    let (mut crlf, mut lf) = (false, false);
    let mut rest = text.as_str();
    while let Some(at) = rest.find('\n') {
        let line = &rest[..at];
        let (line, end) = match line.strip_suffix('\r') {
            Some(line) => (line, "\r\n"),
            None => (line, "\n"),
        };
        crlf |= end == "\r\n";
        lf |= end == "\n";
        lines.push(line.to_string());
        ends.push(end);
        rest = &rest[at + 1..];
    }
    if !rest.is_empty() {
        lines.push(rest.to_string());
        ends.push("");
    }
    let line_ends = match (crlf, lf) {
        (true, true) => LineEnds::Mixed,
        (true, false) => LineEnds::Crlf,
        (false, true) => LineEnds::Lf,
        (false, false) => LineEnds::None,
    };
    Some(Text {
        encoding,
        line_ends,
        lines,
        ends,
    })
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    let (pairs, odd) = bytes.as_chunks::<2>();
    if !odd.is_empty() {
        return None;
    }
    let units = pairs.iter().map(|&pair| unit(pair));
    char::decode_utf16(units)
        .collect::<Result<String, _>>()
        .ok()
}

/// What a row of the two texts side by side is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RowKind {
    /// The same on both sides.
    Same,
    /// Only on the left: a hatched cell on the right.
    Left,
    /// Only on the right.
    Right,
    /// On both sides, changed: its words changed are said.
    Changed,
}

/// One side of a row: its line's number (from 1), its text, and what changed in it, as ranges of
/// UTF-16 units (as a JavaScript string counts them), `[start, end)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Half {
    /// Its line's number, from 1.
    pub number: usize,
    /// The line, without its end.
    pub text: String,
    /// What changed in it.
    pub changed: Vec<[usize; 2]>,
}

/// A row of the two texts side by side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// What it is.
    pub kind: RowKind,
    /// The left side; `None`: a hatched cell.
    pub left: Option<Half>,
    /// The right side; `None`: a hatched cell.
    pub right: Option<Half>,
    /// The difference it is in (from 0), for a row that is not the same.
    pub diff: Option<usize>,
}

/// The differences of two texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diff {
    /// The rows side by side.
    pub rows: Vec<Row>,
    /// How many differences: runs of rows that are not the same.
    pub count: usize,
    /// With spaces ignored: how many differences that ignores (decision 233).
    pub ignored: usize,
    /// The first row of each difference.
    pub starts: Vec<usize>,
    /// The lines of each difference, on the left then on the right (an empty range: none on
    /// that side, which takes them before that line).
    pub blocks: Vec<(Range<usize>, Range<usize>)>,
}

/// What a line is compared by: with spaces ignored, without its spaces and tabs (its end is
/// never in it: a different end alone makes a difference only through [`Text::ends`]).
fn key(line: &str, end: &str, ignore_spaces: bool) -> String {
    match ignore_spaces {
        true => line.chars().filter(|c| !matches!(c, ' ' | '\t')).collect(),
        false => format!("{line}{end}"),
    }
}

fn ops(left: &Text, right: &Text, ignore_spaces: bool, until: Instant) -> Vec<DiffOp> {
    let keys = |t: &Text| -> Vec<String> {
        t.lines
            .iter()
            .zip(&t.ends)
            // (the last line's missing end is no difference)
            .map(|(l, e)| key(l, if e.is_empty() { "\n" } else { e }, ignore_spaces))
            .collect()
    };
    capture_diff_slices_deadline(Algorithm::Myers, &keys(left), &keys(right), Some(until))
}

fn differences(ops: &[DiffOp]) -> usize {
    ops.iter()
        .filter(|op| !matches!(op, DiffOp::Equal { .. }))
        .count()
}

/// The differences of `left` and `right`, with spaces and line ends ignored or not.
pub fn diff(left: &Text, right: &Text, ignore_spaces: bool) -> Diff {
    diff_until(left, right, ignore_spaces, Instant::now() + SEARCH)
}

/// [`diff`], its search stopped at `until`: past it, what is left is shown changed as a whole,
/// and a changed line's words are not marked.
fn diff_until(left: &Text, right: &Text, ignore_spaces: bool, until: Instant) -> Diff {
    let ops = ops(left, right, ignore_spaces, until);
    let count = differences(&ops);
    let ignored = match ignore_spaces {
        true => differences(&self::ops(left, right, false, until)).saturating_sub(count),
        false => 0,
    };
    let half = |t: &Text, i: usize| Half {
        number: i + 1,
        text: t.lines[i].clone(),
        changed: Vec::new(),
    };
    let (mut rows, mut starts, mut blocks) = (Vec::new(), Vec::new(), Vec::new());
    let mut n = 0;
    for op in &ops {
        let (_, old, new) = op.as_tag_tuple();
        if !matches!(op, DiffOp::Equal { .. }) {
            blocks.push((old.clone(), new.clone()));
        }
        if matches!(op, DiffOp::Equal { .. }) {
            for (i, j) in old.zip(new) {
                rows.push(Row {
                    kind: RowKind::Same,
                    left: Some(half(left, i)),
                    right: Some(half(right, j)),
                    diff: None,
                });
            }
            continue;
        }
        starts.push(rows.len());
        let (old, new): (Vec<usize>, Vec<usize>) = (old.collect(), new.collect());
        for k in 0..old.len().max(new.len()) {
            let (l, r) = (
                old.get(k).map(|&i| half(left, i)),
                new.get(k).map(|&j| half(right, j)),
            );
            let row = match (l, r) {
                (Some(mut l), Some(mut r)) => {
                    // (past the deadline, a changed line is shown changed, its words not
                    // marked)
                    if Instant::now() < until {
                        (l.changed, r.changed) = words(&l.text, &r.text, until);
                    }
                    Row {
                        kind: RowKind::Changed,
                        left: Some(l),
                        right: Some(r),
                        diff: Some(n),
                    }
                }
                (l, r) => Row {
                    kind: if l.is_some() {
                        RowKind::Left
                    } else {
                        RowKind::Right
                    },
                    left: l,
                    right: r,
                    diff: Some(n),
                },
            };
            rows.push(row);
        }
        n += 1;
    }
    Diff {
        rows,
        count,
        ignored,
        starts,
        blocks,
    }
}

impl Text {
    /// The end its new lines take: `\r\n` when it has some, else `\n` (decision 240: its ends
    /// kept).
    fn end(&self) -> &'static str {
        match self.line_ends {
            LineEnds::Crlf | LineEnds::Mixed => "\r\n",
            LineEnds::Lf | LineEnds::None => "\n",
        }
    }

    /// Its lines `at` replaced by `lines`, which take its end; a text without an end after
    /// its last line keeps it so.
    pub fn splice(&mut self, at: Range<usize>, lines: Vec<String>) {
        let open = self.ends.last().is_some_and(|e| e.is_empty());
        let end = self.end();
        let n = lines.len();
        self.ends.splice(at.clone(), std::iter::repeat_n(end, n));
        self.lines.splice(at, lines);
        // (only the last line may go without an end: the old last one, now followed by
        // another, takes the text's)
        let last = self.ends.len().saturating_sub(1);
        for e in &mut self.ends[..last] {
            if e.is_empty() {
                *e = end;
            }
        }
        if let Some(last) = self.ends.last_mut() {
            if open {
                *last = "";
            } else if last.is_empty() {
                *last = end;
            }
        }
    }

    /// Its bytes, written as it was read: its encoding, its BOM, each line's end (decision 240).
    pub fn encode(&self) -> Vec<u8> {
        let mut text = String::new();
        for (line, end) in self.lines.iter().zip(&self.ends) {
            text.push_str(line);
            text.push_str(end);
        }
        let utf16 = |bom: [u8; 2], unit: fn(u16) -> [u8; 2]| {
            let mut bytes = bom.to_vec();
            bytes.extend(text.encode_utf16().flat_map(unit));
            bytes
        };
        match self.encoding {
            Encoding::Utf8 => text.into_bytes(),
            Encoding::Utf8Bom => [&[0xEF, 0xBB, 0xBF], text.as_bytes()].concat(),
            Encoding::Utf16Le => utf16([0xFF, 0xFE], u16::to_le_bytes),
            Encoding::Utf16Be => utf16([0xFE, 0xFF], u16::to_be_bytes),
        }
    }

    /// The whole text as the screen gives it, its lines joined by `\n`, in place of its own;
    /// its ends kept.
    pub fn replace_all(&mut self, text: &str) {
        let lines: Vec<String> = match text.is_empty() {
            true => Vec::new(),
            false => (text.split('\n'))
                .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
                .collect(),
        };
        // (only what changed is spliced: the lines before and after keep their ends, and a line
        // changed in place keeps that of the line it replaces, mixed ends included)
        let old = &self.lines;
        let head = old.iter().zip(&lines).take_while(|(a, b)| a == b).count();
        let tail = (old[head..].iter().rev())
            .zip(lines[head..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let at = head..old.len() - tail;
        let kept: Vec<&'static str> = self.ends[at.clone()].to_vec();
        let new = lines[head..lines.len() - tail].to_vec();
        let n = new.len();
        let open = self.ends.last().is_some_and(|e| e.is_empty());
        self.splice(at, new);
        let last = self.ends.len().saturating_sub(1);
        for (i, end) in kept.into_iter().take(n).enumerate() {
            let line = head + i;
            // (the last line's missing end stays as splice leaves it, either way)
            if !end.is_empty() && !(open && line == last) {
                self.ends[line] = end;
            }
        }
    }
}

/// The words changed of a changed line, on each side, in UTF-16 units.
fn words(left: &str, right: &str, until: Instant) -> (Vec<[usize; 2]>, Vec<[usize; 2]>) {
    let diff = TextDiff::configure()
        .deadline(until)
        .diff_words(left, right);
    let (mut l, mut r) = (Vec::new(), Vec::new());
    let (mut at_l, mut at_r) = (0, 0);
    for change in diff.iter_all_changes() {
        let len = change.value().encode_utf16().count();
        match change.tag() {
            ChangeTag::Equal => {
                at_l += len;
                at_r += len;
            }
            ChangeTag::Delete => {
                push(&mut l, at_l, len);
                at_l += len;
            }
            ChangeTag::Insert => {
                push(&mut r, at_r, len);
                at_r += len;
            }
        }
    }
    (l, r)
}

/// Adds `[at, at + len)`, joined to the range before when they touch.
fn push(ranges: &mut Vec<[usize; 2]>, at: usize, len: usize) {
    match ranges.last_mut() {
        Some(last) if last[1] == at => last[1] += len,
        _ => ranges.push([at, at + len]),
    }
}

/// The first byte where `left` and `right` differ, `None` when they are the same.
pub fn first_difference(left: &[u8], right: &[u8]) -> Option<u64> {
    let at = left.iter().zip(right).position(|(a, b)| a != b);
    match at {
        Some(at) => Some(at as u64),
        None if left.len() == right.len() => None,
        None => Some(left.len().min(right.len()) as u64),
    }
}

#[cfg(test)]
#[path = "compare_files_tests.rs"]
mod tests;
