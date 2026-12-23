// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-core/src/sort.rs at 00303a5, adapted for Hold.

//! The list's order: the sort keys of the lot (Name, Ext., Size, Modified, none), folders
//! always first, names in natural order without case.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::entry::Entry;

/// The column the list is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SortKey {
    /// Name (Ctrl F3).
    #[default]
    Name,
    /// Extension (Ctrl F4).
    Ext,
    /// Size (Ctrl F6).
    Size,
    /// Last write (Ctrl F5).
    Modified,
    /// No sort: the order the disk gave (Ctrl F7).
    Unsorted,
    /// The folder a search's result is in (the results tab's « Dossier » column).
    Folder,
}

/// Ascending or descending.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SortDir {
    /// A to Z, smallest and oldest first.
    #[default]
    Asc,
    /// Z to A, biggest and newest first.
    Desc,
}

impl SortDir {
    /// The other direction.
    pub fn flip(self) -> Self {
        match self {
            SortDir::Asc => SortDir::Desc,
            SortDir::Desc => SortDir::Asc,
        }
    }
}

/// How a list is sorted. Folders stay first in both directions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct SortSpec {
    /// The column.
    pub key: SortKey,
    /// The direction.
    pub dir: SortDir,
}

impl SortSpec {
    /// A click on a column header: the same key flips the direction, a new key starts in
    /// its natural direction (see [`with_key`](Self::with_key)).
    pub fn clicked(self, key: SortKey) -> Self {
        if self.key == key {
            self.reversed()
        } else {
            self.with_key(key)
        }
    }

    /// Choosing `key` by its key (Ctrl F3 to Ctrl F7): the same key stays as it is, a new key
    /// starts in its natural direction: dates and sizes newest and biggest first, as Total
    /// Commander does, the others ascending.
    pub fn with_key(self, key: SortKey) -> Self {
        if self.key == key {
            return self;
        }
        let dir = match key {
            SortKey::Modified | SortKey::Size => SortDir::Desc,
            SortKey::Name | SortKey::Ext | SortKey::Unsorted | SortKey::Folder => SortDir::Asc,
        };
        Self { key, dir }
    }

    /// The same key in the other direction (Ctrl Shift F3).
    pub fn reversed(self) -> Self {
        Self {
            dir: self.dir.flip(),
            ..self
        }
    }

    /// Folders before files, whatever the direction; `None` when both are of a kind.
    fn folder_order(a: &Entry, b: &Entry) -> Option<Ordering> {
        (a.is_dir() != b.is_dir()).then(|| {
            if a.is_dir() {
                Ordering::Less
            } else {
                Ordering::Greater
            }
        })
    }

    fn directed(&self, ord: Ordering) -> Ordering {
        match self.dir {
            SortDir::Asc => ord,
            SortDir::Desc => ord.reverse(),
        }
    }

    /// Compares two entries. Ties of the key are broken by name; without a sort, entries of
    /// a kind compare equal (their order is the disk's, see [`sort_indices`](Self::sort_indices)).
    pub fn compare(&self, a: &Entry, b: &Entry) -> Ordering {
        self.compare_with(a, b, || {
            natural_cmp(a.shown_name(), b.shown_name()).then_with(|| a.name.cmp(&b.name))
        })
    }

    /// [`compare`](Self::compare) with the order of the two names handed in: `names` is asked
    /// only where the name decides, and must give [`natural_cmp`]'s order (a sort gives it from
    /// [`NameKeys`]).
    fn compare_with(&self, a: &Entry, b: &Entry, names: impl FnOnce() -> Ordering) -> Ordering {
        if let Some(o) = Self::folder_order(a, b) {
            return o;
        }
        let primary = match self.key {
            SortKey::Name => Ordering::Equal,
            SortKey::Modified => a.modified_ms.cmp(&b.modified_ms),
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Ext => natural_cmp(&a.ext, &b.ext),
            SortKey::Folder => natural_cmp(a.folder(), b.folder()),
            SortKey::Unsorted => return Ordering::Equal,
        };
        self.directed(primary.then_with(names))
    }

    /// Where entry `x` of `entries` stands against entry `y` in an order
    /// [`sort_indices_sized`](Self::sort_indices_sized) made, the folders' sizes known given
    /// by `folder_size`: to put one entry at its place in a sorted order without sorting again.
    pub fn compare_at(
        &self,
        entries: &[Entry],
        x: u32,
        y: u32,
        folder_size: &dyn Fn(&Entry) -> Option<u64>,
    ) -> Ordering {
        let (a, b) = (&entries[x as usize], &entries[y as usize]);
        if let Some(o) = Self::folder_order(a, b) {
            return o;
        }
        match self.key {
            SortKey::Unsorted => self.directed(x.cmp(&y)),
            SortKey::Size => {
                let size = |e: &Entry| {
                    if e.is_dir() {
                        folder_size(e).unwrap_or(e.size)
                    } else {
                        e.size
                    }
                };
                self.directed(
                    size(a)
                        .cmp(&size(b))
                        .then_with(|| natural_cmp(a.shown_name(), b.shown_name())),
                )
            }
            _ => self.compare(a, b),
        }
    }

    /// Whether this sort breaks many ties by name, so that making each name's key once
    /// ([`NameKeys`]) pays: a sort by name, and by extension, which most entries share.
    fn names_decide(&self) -> bool {
        matches!(self.key, SortKey::Name | SortKey::Ext | SortKey::Folder)
    }

    /// [`sort_indices`](Self::sort_indices), with the folders' sizes known: by index in
    /// `entries`, they stand for the folders' 0 in a sort by size. Other sorts ignore them.
    pub fn sort_indices_sized(
        &self,
        entries: &[Entry],
        idx: &mut [u32],
        sizes: &std::collections::HashMap<u32, u64>,
    ) {
        if self.key != SortKey::Size || sizes.is_empty() {
            self.sort_indices(entries, idx);
            return;
        }
        let size = |i: u32| sizes.get(&i).copied().unwrap_or(entries[i as usize].size);
        idx.sort_unstable_by(|&x, &y| {
            let (a, b) = (&entries[x as usize], &entries[y as usize]);
            Self::folder_order(a, b).unwrap_or_else(|| {
                self.directed(
                    size(x)
                        .cmp(&size(y))
                        .then_with(|| natural_cmp(a.shown_name(), b.shown_name())),
                )
            })
        });
    }

    /// Sorts indices into `entries` (indices, not entries, so re-sorting is cheap). Without
    /// a sort the indices keep the order they are in (the disk's when they come ascending),
    /// folders first.
    pub fn sort_indices(&self, entries: &[Entry], idx: &mut [u32]) {
        if self.key == SortKey::Unsorted {
            idx.sort_by(|&x, &y| {
                let (a, b) = (&entries[x as usize], &entries[y as usize]);
                Self::folder_order(a, b).unwrap_or_else(|| self.directed(x.cmp(&y)))
            });
            return;
        }
        if !self.names_decide() {
            idx.sort_unstable_by(|&x, &y| self.compare(&entries[x as usize], &entries[y as usize]));
            return;
        }
        let keys = NameKeys::new(entries, idx);
        idx.sort_unstable_by(|&x, &y| {
            let (a, b) = (&entries[x as usize], &entries[y as usize]);
            self.compare_with(a, b, || keys.compare(x, y, a, b))
        });
    }
}

/// Weight of the start of a digit run in a [`NameKeys`] key: the weight every digit has, so that
/// a run against any other character compares as the digit does in [`natural_cmp`] (no other
/// character's weight lies among the ten digits').
const DIGIT_RUN: u32 = 0x100 + b'0' as u32;

/// Each name of a sort turned once into the weights [`natural_cmp`] would work out on every
/// comparison. WHY: a sort compares ~n·log₂ n pairs, and `natural_cmp` reads both names again
/// for each, folding case and parsing digit runs every time. Made once, the weights are compared
/// as plain numbers: the same order in less time (100,000 names: 59 ms → 35 ms on a Windows 11
/// desktop, measured upstream).
///
/// A key is one weight per character ([`rank`]), and a digit run is `[DIGIT_RUN, digits without
/// leading zeros + 1, each of those digits + 1, all digits + 1]`, which orders two runs as
/// `cmp_digits` does: by value, then the shorter run (fewer leading zeros) first.
struct NameKeys {
    /// Every key, end to end (one block, not one allocation per name).
    weights: Vec<u32>,
    /// By entry index: where its key starts in `weights` and how long it is; [`NO_KEY`] for the
    /// entries not being sorted.
    spans: Vec<(u32, u32)>,
}

const NO_KEY: (u32, u32) = (u32::MAX, 0);

impl NameKeys {
    fn new(entries: &[Entry], idx: &[u32]) -> Self {
        let mut keys = NameKeys {
            weights: Vec::new(),
            spans: vec![NO_KEY; entries.len()],
        };
        for &i in idx {
            if let Some(e) = entries.get(i as usize) {
                let start = keys.weights.len();
                keys.push_key(e.shown_name());
                keys.spans[i as usize] = (start as u32, (keys.weights.len() - start) as u32);
            }
        }
        keys
    }

    fn push_key(&mut self, name: &str) {
        let bytes = name.as_bytes();
        let mut chars = name.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c.is_ascii_digit() {
                let end = digit_end(bytes, i);
                let run = &bytes[i..end];
                let zeros = run.iter().take_while(|&&d| d == b'0').count();
                self.weights.push(DIGIT_RUN);
                self.weights.push((run.len() - zeros) as u32 + 1);
                self.weights
                    .extend(run[zeros..].iter().map(|&d| u32::from(d - b'0') + 1));
                self.weights.push(run.len() as u32 + 1);
                while chars.peek().is_some_and(|&(k, _)| k < end) {
                    chars.next();
                }
            } else {
                self.weights.push(rank(c));
            }
        }
    }

    fn key(&self, i: u32) -> Option<&[u32]> {
        let &(start, len) = self.spans.get(i as usize)?;
        let start = start as usize;
        self.weights.get(start..start + len as usize)
    }

    /// The order [`natural_cmp`] gives `a` and `b` (entries `x` and `y`).
    fn compare(&self, x: u32, y: u32, a: &Entry, b: &Entry) -> Ordering {
        let (Some(ka), Some(kb)) = (self.key(x), self.key(y)) else {
            return natural_cmp(a.shown_name(), b.shown_name()).then_with(|| a.name.cmp(&b.name));
        };
        let by_weights = match ka.iter().zip(kb).position(|(p, q)| p != q) {
            Some(i) => ka[i].cmp(&kb[i]),
            None => ka.len().cmp(&kb.len()),
        };
        // (names alike in every weight: their exact bytes, as `natural_cmp` breaks the tie; a
        // search's results of one name, by their whole path)
        by_weights
            .then_with(|| a.shown_name().cmp(b.shown_name()))
            .then_with(|| a.name.cmp(&b.name))
    }
}

/// Explorer-like "logical" comparison: case-insensitive, digit runs compared numerically
/// (`fichier2` < `fichier10`), ties broken by the exact bytes so that the order is total.
/// Allocation-free on the ASCII path, which is the one a big folder takes ~n·log n times.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        return natural_ascii(a.as_bytes(), b.as_bytes()).then_with(|| a.cmp(b));
    }
    let mut ai = a.char_indices().peekable();
    let mut bi = b.char_indices().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return a.cmp(b), // stable tiebreak on exact bytes
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some((ia, ca)), Some((ib, cb))) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let ea = digit_end(a.as_bytes(), ia);
                    let eb = digit_end(b.as_bytes(), ib);
                    let o = cmp_digits(&a.as_bytes()[ia..ea], &b.as_bytes()[ib..eb]);
                    if o != Ordering::Equal {
                        return o;
                    }
                    while ai.peek().is_some_and(|(i, _)| *i < ea) {
                        ai.next();
                    }
                    while bi.peek().is_some_and(|(i, _)| *i < eb) {
                        bi.next();
                    }
                } else {
                    let (la, lb) = (rank(ca), rank(cb));
                    if la != lb {
                        return la.cmp(&lb);
                    }
                    ai.next();
                    bi.next();
                }
            }
        }
    }
}

fn digit_end(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    i
}

/// Numeric comparison of two digit runs of any length (no overflow), then shorter run first.
fn cmp_digits(x: &[u8], y: &[u8]) -> Ordering {
    let tx = &x[x.iter().take_while(|&&c| c == b'0').count()..];
    let ty = &y[y.iter().take_while(|&&c| c == b'0').count()..];
    tx.len()
        .cmp(&ty.len())
        .then_with(|| tx.cmp(ty))
        .then_with(|| x.len().cmp(&y.len()))
}

fn natural_ascii(a: &[u8], b: &[u8]) -> Ordering {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (ca, cb) = (a[i], b[j]);
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let (ea, eb) = (digit_end(a, i), digit_end(b, j));
            let o = cmp_digits(&a[i..ea], &b[j..eb]);
            if o != Ordering::Equal {
                return o;
            }
            i = ea;
            j = eb;
        } else {
            let (la, lb) = (rank(ca as char), rank(cb as char));
            if la != lb {
                return la.cmp(&lb);
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

/// Case-insensitive sort weight of a character (two digits are compared as numbers before this is asked).
/// - Punctuation and symbols (ASCII) before digits and letters, as in Explorer.
/// - Digits, then letters.
/// - Latin letters in alphabet order; an accented Latin letter (é, ç, ñ…) sorts with the letter it
///   is written on, as Explorer sorts it.
/// - Everything else after, by code point.
#[inline]
fn rank(c: char) -> u32 {
    const LETTERS: u32 = 0x1000;
    const DIGITS: u32 = 0x100;
    const OTHER: u32 = 0x10000;
    let r = |b: char| LETTERS + (b as u32 - 'a' as u32) * 4;
    let l = if c.is_ascii() {
        c.to_ascii_lowercase()
    } else {
        c.to_lowercase().next().unwrap_or(c)
    };
    match l {
        'a'..='z' => r(l),
        '0'..='9' => DIGITS + l as u32,
        _ if l.is_ascii() => l as u32,
        _ => match latin_base(l) {
            Some(b) => r(b),
            None => OTHER + l as u32,
        },
    }
}

/// The letter an accented Latin letter is written on (`l` in lower case): á, ă, â are an a, ç a c,
/// é an e. Such a name sorts by its letters, as Explorer sorts it. `None` for anything else.
fn latin_base(l: char) -> Option<char> {
    const GROUPS: [(&str, char); 19] = [
        ("àáâãäåāăą", 'a'),
        ("çćĉċč", 'c'),
        ("ðďđ", 'd'),
        ("èéêëēĕėęě", 'e'),
        ("ĝğġģ", 'g'),
        ("ĥħ", 'h'),
        ("ìíîïĩīĭįı", 'i'),
        ("ĵ", 'j'),
        ("ķ", 'k'),
        ("ĺļľŀł", 'l'),
        ("ñńņňŉ", 'n'),
        ("òóôõöøōŏőơ", 'o'),
        ("ŕŗř", 'r'),
        ("śŝşš", 's'),
        ("ţťŧ", 't'),
        ("ùúûüũūŭůűųư", 'u'),
        ("ŵ", 'w'),
        ("ýÿŷ", 'y'),
        ("źżž", 'z'),
    ];
    // Vietnamese: the block of letters with a tone mark (Ạ U+1EA0 to ỹ U+1EF9) runs a, e, i, o, u, y in order
    match l as u32 {
        0x1EA0..=0x1EB7 => return Some('a'),
        0x1EB8..=0x1EC7 => return Some('e'),
        0x1EC8..=0x1ECB => return Some('i'),
        0x1ECC..=0x1EE3 => return Some('o'),
        0x1EE4..=0x1EF1 => return Some('u'),
        0x1EF2..=0x1EF9 => return Some('y'),
        _ => {}
    }
    GROUPS
        .iter()
        .find(|(letters, _)| letters.contains(l))
        .map(|&(_, base)| base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::EntryKind;

    fn e(name: &str, kind: EntryKind, size: u64, modified: i64) -> Entry {
        Entry::new(name, kind, size, modified, 0)
    }

    fn sorted(spec: SortSpec, es: &[Entry]) -> Vec<String> {
        let mut idx: Vec<u32> = (0..es.len() as u32).collect();
        spec.sort_indices(es, &mut idx);
        idx.iter()
            .map(|&i| es[i as usize].name.to_string())
            .collect()
    }

    #[test]
    fn an_accented_latin_letter_sorts_by_its_letter_not_after_z() {
        let mut v = vec![
            "Zoo", "bình", "ăn", "an", "đá", "dê", "ước", "uống", "ơi", "ở", "éclair", "em",
        ];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            v,
            vec![
                "an", "ăn", "bình", "đá", "dê", "éclair", "em", "ở", "ơi", "ước", "uống", "Zoo"
            ]
        );
        assert_eq!(natural_cmp("Ạn", "b"), Ordering::Less);
        assert_eq!(natural_cmp("Đà Nẵng", "Dz"), Ordering::Less);
        assert_eq!(natural_cmp("Ỹ", "z"), Ordering::Less);
        // still a total order: every letter of the Vietnamese block sorts the same both ways
        let all: Vec<String> = (0x1EA0u32..=0x1EF9)
            .filter_map(char::from_u32)
            .map(|c| format!("{c}x"))
            .chain(["ax".into(), "zx".into()])
            .collect();
        let mut fwd = all.clone();
        fwd.sort_by(|a, b| natural_cmp(a, b));
        let mut back: Vec<String> = all.into_iter().rev().collect();
        back.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(fwd, back);
        assert_eq!(fwd.last().map(String::as_str), Some("zx"));
    }

    #[test]
    fn french_names_sort_by_their_letters() {
        let mut v = vec!["Été", "eau", "Zèbre", "ça", "cerise", "école"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, vec!["ça", "cerise", "eau", "école", "Été", "Zèbre"]);
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["file10", "File2", "file1", "a", "B", "file02"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, vec!["a", "B", "file1", "File2", "file02", "file10"]);
        // non-ASCII path agrees with the ASCII fast path
        let mut t = vec!["dossier10", "Été2", "dossier2", "été10", "Dossier1"];
        t.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            t,
            vec!["Dossier1", "dossier2", "dossier10", "Été2", "été10"]
        );
        assert_eq!(
            natural_cmp("x99999999999999999999999", "x100000000000000000000000"),
            Ordering::Less
        );
        // consistent total order between the ASCII fast path and the general path
        let words = [
            "a", "B", "_x", "ç", "c", "I", "i", "z", "10", "9", "~", "é", "e",
        ];
        for x in words {
            for y in words {
                assert_eq!(natural_cmp(x, y), natural_cmp(y, x).reverse(), "{x} {y}");
            }
        }
    }

    #[test]
    fn fichier2_comes_before_fichier10() {
        assert_eq!(natural_cmp("fichier2", "fichier10"), Ordering::Less);
        let es = [
            e("fichier10.txt", EntryKind::File, 0, 0),
            e("fichier2.txt", EntryKind::File, 0, 0),
            e("fichier1.txt", EntryKind::File, 0, 0),
        ];
        assert_eq!(
            sorted(SortSpec::default(), &es),
            ["fichier1.txt", "fichier2.txt", "fichier10.txt"]
        );
    }

    #[test]
    fn names_sort_without_case() {
        let es = [
            e("B", EntryKind::File, 0, 0),
            e("a", EntryKind::File, 0, 0),
            e("C", EntryKind::File, 0, 0),
        ];
        assert_eq!(sorted(SortSpec::default(), &es), ["a", "B", "C"]);
    }

    #[test]
    fn signs_stand_before_digits_and_digits_before_letters() {
        let mut v = vec![
            "2_test.txt",
            "a.txt",
            "1_test.txt",
            "_test.txt",
            "~x",
            "[x]",
            "9",
        ];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            v,
            vec![
                "[x]",
                "_test.txt",
                "~x",
                "1_test.txt",
                "2_test.txt",
                "9",
                "a.txt"
            ]
        );
        let mut t = vec!["1_ç", "_ç", "ç"];
        t.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(t, vec!["_ç", "1_ç", "ç"]);
        assert_eq!(natural_cmp("a_1", "a1"), Ordering::Less);
    }

    /// Names of every kind the weights treat apart: signs, digit runs with and without leading
    /// zeros, cases, accented Latin, Han and kana, prefixes of each other.
    fn mixed_names(count: usize, seed: u64) -> Vec<String> {
        const PARTS: [&str; 30] = [
            "a", "A", "b", "z", "Z", "file", "File", "_", "-", " ", ".", "~", "(", "0", "00",
            "007", "1", "9", "10", "42", "ç", "Ç", "ı", "I", "i", "İ", "é", "ö", "白", "苹",
        ];
        const MORE: [&str; 10] = ["大", "あ", "ア", "電", "Ö", "e", "É", "Ñ", "ñ", "à"];
        let mut s = seed;
        let mut next = move |n: usize| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % n as u64) as usize
        };
        (0..count)
            .map(|_| {
                let len = 1 + next(6);
                (0..len)
                    .map(|_| {
                        if next(5) == 0 {
                            MORE[next(MORE.len())]
                        } else {
                            PARTS[next(PARTS.len())]
                        }
                    })
                    .collect()
            })
            .collect()
    }

    /// The order made from the keys of a sort is `natural_cmp`'s.
    #[test]
    fn name_keys_give_natural_cmps_order() {
        let names = mixed_names(4000, 0x5eed);
        let entries: Vec<Entry> = names.iter().map(|n| e(n, EntryKind::File, 0, 0)).collect();
        let all: Vec<u32> = (0..entries.len() as u32).collect();
        let keys = NameKeys::new(&entries, &all);
        let mut by_keys = all.clone();
        by_keys.sort_by(|&x, &y| keys.compare(x, y, &entries[x as usize], &entries[y as usize]));
        let mut by_cmp = all.clone();
        by_cmp.sort_by(|&x, &y| natural_cmp(&entries[x as usize].name, &entries[y as usize].name));
        let shown = |v: &[u32]| {
            v.iter()
                .map(|&i| entries[i as usize].name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(&by_keys), shown(&by_cmp));
        // and pair by pair, so a difference the sort happens not to meet is caught as well
        for x in (0..entries.len() as u32).step_by(7) {
            for y in (0..entries.len() as u32).step_by(13) {
                let (a, b) = (&entries[x as usize], &entries[y as usize]);
                assert_eq!(
                    keys.compare(x, y, a, b),
                    natural_cmp(&a.name, &b.name),
                    "{:?} vs {:?}",
                    a.name,
                    b.name
                );
            }
        }
    }

    /// A whole sort through the keys is the order of `compare`, folders first, for the keys
    /// that use them and the ones that do not.
    #[test]
    fn sort_indices_keeps_the_order_of_compare() {
        let names = mixed_names(3000, 0xf01d);
        let entries: Vec<Entry> = names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                e(
                    n,
                    if i % 9 == 0 {
                        EntryKind::Dir
                    } else {
                        EntryKind::File
                    },
                    (i % 5) as u64,
                    (i % 3) as i64,
                )
            })
            .collect();
        for key in [
            SortKey::Name,
            SortKey::Ext,
            SortKey::Size,
            SortKey::Modified,
        ] {
            for dir in [SortDir::Asc, SortDir::Desc] {
                let spec = SortSpec { key, dir };
                let mut fast: Vec<u32> = (0..entries.len() as u32).collect();
                spec.sort_indices(&entries, &mut fast);
                let mut plain = fast.clone();
                plain.sort_by(|&x, &y| spec.compare(&entries[x as usize], &entries[y as usize]));
                assert!(
                    fast.windows(2).all(|w| spec
                        .compare(&entries[w[0] as usize], &entries[w[1] as usize])
                        != Ordering::Greater),
                    "{key:?} {dir:?}"
                );
                let shown = |v: &[u32]| {
                    v.iter()
                        .map(|&i| entries[i as usize].name.to_string())
                        .collect::<Vec<_>>()
                };
                assert_eq!(shown(&fast), shown(&plain), "{key:?} {dir:?}");
            }
        }
    }

    #[test]
    fn extensions_sort_naturally() {
        let es = vec![
            e("b.mp10", EntryKind::File, 1, 1),
            e("a.mp4", EntryKind::File, 1, 1),
            e("c.mp3", EntryKind::File, 1, 1),
        ];
        let spec = SortSpec {
            key: SortKey::Ext,
            dir: SortDir::Asc,
        };
        let mut idx: Vec<u32> = (0..3).collect();
        spec.sort_indices(&es, &mut idx);
        let names: Vec<&str> = idx.iter().map(|&i| &*es[i as usize].name).collect();
        assert_eq!(names, ["c.mp3", "a.mp4", "b.mp10"]);
    }

    #[test]
    fn dirs_first_and_toggle() {
        let es = vec![
            e("z.txt", EntryKind::File, 10, 5),
            e("adir", EntryKind::Dir, 0, 1),
            e("b.txt", EntryKind::File, 99, 9),
        ];
        let mut idx: Vec<u32> = (0..3).collect();
        SortSpec::default().sort_indices(&es, &mut idx);
        assert_eq!(idx, vec![1, 2, 0]);
        let s = SortSpec::default().clicked(SortKey::Size);
        assert_eq!(s.dir, SortDir::Desc);
        s.sort_indices(&es, &mut idx);
        assert_eq!(idx, vec![1, 2, 0]);
        let s = s.clicked(SortKey::Size);
        assert_eq!(s.dir, SortDir::Asc);
    }

    #[test]
    fn dirs_stay_first_when_reversed() {
        let es = [
            e("b.txt", EntryKind::File, 1, 1),
            e("Zdossier", EntryKind::Dir, 0, 1),
            e("a.txt", EntryKind::File, 2, 2),
            e("Adossier", EntryKind::Dir, 0, 2),
        ];
        for key in [
            SortKey::Name,
            SortKey::Ext,
            SortKey::Size,
            SortKey::Modified,
            SortKey::Unsorted,
        ] {
            for dir in [SortDir::Asc, SortDir::Desc] {
                let order = sorted(SortSpec { key, dir }, &es);
                assert!(
                    order[..2].iter().all(|n| n.ends_with("dossier")),
                    "{key:?} {dir:?}: {order:?}"
                );
            }
        }
        assert_eq!(
            sorted(
                SortSpec {
                    key: SortKey::Name,
                    dir: SortDir::Desc
                },
                &es
            ),
            ["Zdossier", "Adossier", "b.txt", "a.txt"]
        );
    }

    #[test]
    fn size_and_date_start_biggest_and_newest_first() {
        let by_name = SortSpec::default();
        assert_eq!(by_name.with_key(SortKey::Size).dir, SortDir::Desc);
        assert_eq!(by_name.with_key(SortKey::Modified).dir, SortDir::Desc);
        assert_eq!(by_name.clicked(SortKey::Size).dir, SortDir::Desc);
        assert_eq!(by_name.clicked(SortKey::Modified).dir, SortDir::Desc);
        let newest = by_name.with_key(SortKey::Modified);
        assert_eq!(newest.with_key(SortKey::Ext).dir, SortDir::Asc);
        assert_eq!(newest.with_key(SortKey::Name).dir, SortDir::Asc);
        let es = [
            e("petit", EntryKind::File, 1, 30),
            e("gros", EntryKind::File, 900, 10),
            e("moyen", EntryKind::File, 50, 20),
        ];
        assert_eq!(
            sorted(by_name.with_key(SortKey::Size), &es),
            ["gros", "moyen", "petit"]
        );
        assert_eq!(
            sorted(by_name.with_key(SortKey::Modified), &es),
            ["petit", "moyen", "gros"]
        );
    }

    #[test]
    fn choosing_the_same_key_keeps_the_sort_and_clicking_it_reverses() {
        let s = SortSpec {
            key: SortKey::Ext,
            dir: SortDir::Desc,
        };
        assert_eq!(s.with_key(SortKey::Ext), s);
        assert_eq!(
            s.clicked(SortKey::Ext),
            SortSpec {
                key: SortKey::Ext,
                dir: SortDir::Asc
            }
        );
        assert_eq!(s.clicked(SortKey::Ext).clicked(SortKey::Ext), s);
        assert_eq!(
            s.reversed(),
            SortSpec {
                key: SortKey::Ext,
                dir: SortDir::Asc
            }
        );
    }

    #[test]
    fn unsorted_keeps_the_order_of_arrival() {
        let es = [
            e("c", EntryKind::File, 0, 0),
            e("dir2", EntryKind::Dir, 0, 0),
            e("a", EntryKind::File, 0, 0),
            e("b", EntryKind::File, 0, 0),
            e("dir1", EntryKind::Dir, 0, 0),
        ];
        let unsorted = SortSpec::default().with_key(SortKey::Unsorted);
        assert_eq!(unsorted.dir, SortDir::Asc);
        assert_eq!(sorted(unsorted, &es), ["dir2", "dir1", "c", "a", "b"]);
        assert_eq!(
            sorted(unsorted.reversed(), &es),
            ["dir1", "dir2", "b", "a", "c"]
        );
    }

    #[test]
    fn ties_of_the_key_are_broken_by_name() {
        let es = [
            e("b.png", EntryKind::File, 5, 1),
            e("a.txt", EntryKind::File, 5, 1),
            e("c.png", EntryKind::File, 5, 1),
        ];
        assert_eq!(
            sorted(
                SortSpec {
                    key: SortKey::Ext,
                    dir: SortDir::Asc
                },
                &es
            ),
            ["b.png", "c.png", "a.txt"]
        );
        assert_eq!(
            sorted(
                SortSpec {
                    key: SortKey::Size,
                    dir: SortDir::Asc
                },
                &es
            ),
            ["a.txt", "b.png", "c.png"]
        );
    }
}
