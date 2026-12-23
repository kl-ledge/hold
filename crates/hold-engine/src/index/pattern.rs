// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/search/matcher.rs at 00303a5, adapted for Hold.

//! A plain [`NameMatch`]: a case-folded part of the name, or a `*` / `?` mask of the whole
//! name. Hold's search goes through `hold-core`'s query (words, accents); this one serves the
//! tests and whatever needs a simple name match.

use super::NameMatch;

fn fold(s: &str) -> Vec<char> {
    s.chars().flat_map(char::to_lowercase).collect()
}

/// A part of a name, or a mask (`*.pdf`, `a?c`); case ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pattern {
    /// Every name.
    All,
    /// A part of the name.
    Part(Vec<char>),
    /// A mask of the whole name.
    Glob(Vec<char>),
}

impl Pattern {
    /// The pattern of `text`: a mask when it holds `*` or `?`.
    pub fn new(text: &str) -> Self {
        let p = fold(text.trim());
        if p.is_empty() {
            Pattern::All
        } else if p.iter().any(|&c| c == '*' || c == '?') {
            Pattern::Glob(p)
        } else {
            Pattern::Part(p)
        }
    }
}

impl NameMatch for Pattern {
    fn matches(&self, name: &str) -> bool {
        match self {
            Pattern::All => true,
            Pattern::Part(p) => {
                let n = fold(name);
                n.len() >= p.len() && n.windows(p.len()).any(|w| w == p.as_slice())
            }
            Pattern::Glob(p) => glob_match(p, &fold(name)),
        }
    }

    /// The whole name, then its start, then the rest.
    fn name_rank(&self, name: &str) -> u8 {
        let Pattern::Part(p) = self else {
            return 0;
        };
        let n = fold(name);
        if n == *p {
            0
        } else if n.starts_with(p) {
            1
        } else {
            2
        }
    }
}

/// `*` = any run (including empty), `?` = exactly one char. Iterative with backtracking.
fn glob_match(p: &[char], n: &[char]) -> bool {
    let (mut pi, mut ni) = (0, 0);
    let (mut star, mut mark) = (usize::MAX, 0);
    while ni < n.len() {
        if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ni;
            pi += 1;
        } else if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}
