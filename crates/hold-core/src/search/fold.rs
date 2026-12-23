//! Case and accent folding for the search: « É », « é » and « e » are one letter, « œ » is
//! « oe ». rustyfiles' `fold_search` (`rf-core/src/entry.rs` at 00303a5) folds the case and
//! a few letters (`é è ê ë à â á ä ç ü û ö î ş ğ`); Hold folds every accented Latin letter,
//! from a table written here rather than a Unicode normalization crate: `hold-core` depends on
//! serde alone, and Latin names are what the spec asks for. Like rustyfiles, the dotted
//! capital `İ` and the dotless `ı` both read as `i`, and combining marks (a name written
//! decomposed) are dropped.

use std::sync::OnceLock;

/// The plain letters each accented small letter folds to.
const GROUPS: &[(&str, &str)] = &[
    ("a", "àáâãäåāăąǎǟǡǻȁȃȧạảấầẩẫậắằẳẵặ"),
    ("b", "ḃḅ"),
    ("c", "çćĉċčƈ"),
    ("d", "ďđðɗḋḍḏ"),
    ("e", "èéêëēĕėęěȅȇȩẹẻẽếềểễệ"),
    ("f", "ḟ"),
    ("g", "ĝğġģǧǵ"),
    ("h", "ĥħḥ"),
    ("i", "ìíîïĩīĭįıǐȉȋịỉ"),
    ("j", "ĵǰ"),
    ("k", "ķĸǩḳ"),
    ("l", "ĺļľŀłḷ"),
    ("m", "ṁṃ"),
    ("n", "ñńņňŉŋǹṅṇ"),
    ("o", "òóôõöøōŏőơǒǫǭǿȍȏȫȭȯȱọỏốồổỗộớờởỡợ"),
    ("p", "ṗ"),
    ("r", "ŕŗřȑȓṛ"),
    ("s", "śŝşšșſṡṣ"),
    ("t", "ţťŧțṭ"),
    ("u", "ùúûüũūŭůűųưǔǖǘǚǜȕȗụủứừửữự"),
    ("v", "ṽ"),
    ("w", "ŵẁẃẅ"),
    ("x", "ẋ"),
    ("y", "ýÿŷȳẏỳỵỷỹ"),
    ("z", "źżžẓ"),
    ("ae", "æǣǽ"),
    ("oe", "œ"),
    ("ss", "ß"),
    ("th", "þ"),
    ("ij", "ĳ"),
];

/// The table, sorted by letter for a binary search.
fn table() -> &'static [(char, &'static str)] {
    static TABLE: OnceLock<Vec<(char, &'static str)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t: Vec<(char, &'static str)> = GROUPS
            .iter()
            .flat_map(|&(plain, accented)| accented.chars().map(move |c| (c, plain)))
            .collect();
        t.sort_unstable_by_key(|&(c, _)| c);
        t
    })
}

/// A combining mark: dropped, so that a decomposed name reads as the composed one.
fn combining(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

/// `s` folded: its case and its accents, as the search compares names.
pub fn fold(s: &str) -> Vec<char> {
    if s.is_ascii() {
        return s.bytes().map(|b| b.to_ascii_lowercase() as char).collect();
    }
    fold_mapped(s).0
}

/// [`fold`], with for each folded letter the byte range of the letter of `s` it comes from
/// (a combining mark widens the range of the letter before it).
pub(crate) fn fold_mapped(s: &str) -> (Vec<char>, Vec<(usize, usize)>) {
    let mut out = Vec::with_capacity(s.len());
    let mut from = Vec::with_capacity(s.len());
    for (i, c) in s.char_indices() {
        let end = i + c.len_utf8();
        for lower in c.to_lowercase() {
            if combining(lower) {
                if let Some(last) = from.last_mut() {
                    let last: &mut (usize, usize) = last;
                    last.1 = end;
                }
                continue;
            }
            if lower.is_ascii() {
                out.push(lower);
                from.push((i, end));
                continue;
            }
            match table().binary_search_by_key(&lower, |&(c, _)| c) {
                Ok(k) => {
                    for plain in table()[k].1.chars() {
                        out.push(plain);
                        from.push((i, end));
                    }
                }
                Err(_) => {
                    out.push(lower);
                    from.push((i, end));
                }
            }
        }
    }
    (out, from)
}
