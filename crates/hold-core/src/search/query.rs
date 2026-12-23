//! What is typed in « Rechercher partout »: words split by spaces, all in the name, in any
//! order; `*` and `?` as wildcards, the word then matching the whole name (`*.pdf`); a word
//! with `\` searched in the whole path (`projets\ facture`). Nothing else at lot 5.

use super::fold::{fold, fold_mapped};
use crate::mask::wildcard;

/// One word of the query, folded ([`fold`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Word {
    /// Found anywhere in the name.
    Part(Vec<char>),
    /// Held `*` or `?`: matches the whole name.
    Glob(Vec<char>),
    /// Held a `\`: found anywhere in the whole path (wildcards allowed).
    Path(Vec<char>),
}

/// A query, parsed from the field's text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Query {
    /// The words, in the order typed; none: nothing to search.
    pub words: Vec<Word>,
}

/// Whether `needle` is in `hay`.
fn contains(hay: &[char], needle: &[char]) -> bool {
    find(hay, needle, 0).is_some()
}

/// Where `needle` is first in `hay` from `from` on; `?` in `needle` is any letter when
/// `joker`.
fn find_with(hay: &[char], needle: &[char], from: usize, joker: bool) -> Option<usize> {
    if needle.len() > hay.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| {
        needle
            .iter()
            .zip(&hay[i..])
            .all(|(&n, &h)| n == h || (joker && n == '?'))
    })
}

fn find(hay: &[char], needle: &[char], from: usize) -> Option<usize> {
    find_with(hay, needle, from, false)
}

/// The ranges of `text` a glob's literal parts cover, if the glob matches it.
fn glob_ranges(pattern: &[char], text: &[char]) -> Vec<(usize, usize)> {
    if !wildcard(pattern, text) {
        return Vec::new();
    }
    let parts: Vec<&[char]> = pattern.split(|&c| c == '*').collect();
    let last = parts.len() - 1;
    let mut ranges = Vec::new();
    let mut pos = 0;
    for (k, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        let at = if k == 0 {
            0
        } else if k == last {
            text.len() - part.len()
        } else {
            match find_with(text, part, pos, true) {
                Some(at) => at,
                None => return Vec::new(),
            }
        };
        ranges.push((at, at + part.len()));
        pos = at + part.len();
    }
    ranges
}

impl Query {
    /// The query of the field's `text`.
    pub fn parse(text: &str) -> Query {
        let words = text
            .split_whitespace()
            .map(|w| {
                let folded = fold(w);
                if folded.contains(&'\\') {
                    Word::Path(folded)
                } else if folded.iter().any(|&c| c == '*' || c == '?') {
                    Word::Glob(folded)
                } else {
                    Word::Part(folded)
                }
            })
            .collect();
        Query { words }
    }

    /// Whether there is nothing to search (an empty field, or spaces only).
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Whether every name word ([`Word::Part`], [`Word::Glob`]) is in `folded_name`. An
    /// empty query matches nothing.
    pub fn matches_name(&self, folded_name: &[char]) -> bool {
        !self.is_empty()
            && self.words.iter().all(|w| match w {
                Word::Part(p) => contains(folded_name, p),
                Word::Glob(g) => wildcard(g, folded_name),
                Word::Path(_) => true,
            })
    }

    /// Whether a word asks for the whole path ([`matches_path`](Self::matches_path)).
    pub fn needs_path(&self) -> bool {
        self.words.iter().any(|w| matches!(w, Word::Path(_)))
    }

    /// Whether every [`Word::Path`] is in `folded_path`, the whole path, folded.
    pub fn matches_path(&self, folded_path: &[char]) -> bool {
        self.words.iter().all(|w| match w {
            Word::Path(p) if p.iter().any(|&c| c == '*' || c == '?') => {
                let mut pattern = Vec::with_capacity(p.len() + 2);
                pattern.push('*');
                pattern.extend_from_slice(p);
                pattern.push('*');
                wildcard(&pattern, folded_path)
            }
            Word::Path(p) => contains(folded_path, p),
            _ => true,
        })
    }

    /// The name words, joined by one space: what an exact or a leading name is compared to.
    pub(crate) fn name_text(&self) -> Vec<char> {
        let mut text = Vec::new();
        for w in &self.words {
            if let Word::Part(p) | Word::Glob(p) = w {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.extend_from_slice(p);
            }
        }
        text
    }

    /// The byte ranges of `name` the name words cover, sorted and merged: the part drawn in
    /// coral. A plain word marks its first place; a glob, its literal parts.
    pub fn highlight(&self, name: &str) -> Vec<(usize, usize)> {
        let (folded, from) = fold_mapped(name);
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for w in &self.words {
            match w {
                Word::Part(p) if !p.is_empty() => {
                    if let Some(at) = find(&folded, p, 0) {
                        spans.push((at, at + p.len()));
                    }
                }
                Word::Glob(g) => spans.extend(glob_ranges(g, &folded)),
                _ => {}
            }
        }
        spans.sort_unstable();
        let mut bytes: Vec<(usize, usize)> = Vec::new();
        for (a, b) in spans {
            let (start, end) = (from[a].0, from[b - 1].1);
            match bytes.last_mut() {
                Some(last) if start <= last.1 => last.1 = last.1.max(end),
                _ => bytes.push((start, end)),
            }
        }
        bytes
    }
}

/// Byte ranges of `name` ([`Query::highlight`]) as UTF-16 code units, what JavaScript slices
/// strings by.
pub fn utf16_ranges(name: &str, ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let unit = |byte: usize| name[..byte].encode_utf16().count();
    ranges.iter().map(|&(a, b)| (unit(a), unit(b))).collect()
}
