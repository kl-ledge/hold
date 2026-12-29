// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-core/src/panecompare.rs and treecompare.rs at 00303a5, adapted for Hold.

use super::*;
use crate::format::NBSP;
use std::cell::Cell;
use std::collections::HashSet;

const T: i64 = 1_700_000_000_000;

// ---- pairs of items (from panecompare) ----

fn file(name: &str, size: u64, modified_ms: i64) -> Item<'_> {
    Item {
        name,
        dir: false,
        size,
        modified_ms,
    }
}

fn dir(name: &str) -> Item<'_> {
    Item {
        name,
        dir: true,
        size: 0,
        modified_ms: 1_000_000,
    }
}

fn m(l: Item, r: Item) -> Option<Mark> {
    mark(&l, &r, None, false)
}

#[test]
fn the_newer_file_is_newer_and_the_other_older() {
    assert_eq!(
        m(file("a", 1, T + 60_000), file("a", 1, T)),
        Some(Mark::Newer)
    );
    assert_eq!(
        m(file("a", 1, T), file("a", 1, T + 60_000)),
        Some(Mark::Older)
    );
}

#[test]
fn times_two_seconds_apart_are_the_same_time() {
    // a copy on a FAT stick keeps its time to two seconds
    assert_eq!(m(file("a", 5, T + 1_999), file("a", 5, T)), None);
    assert_eq!(
        m(file("a", 5, T), file("a", 5, T + 2_001)),
        Some(Mark::Older)
    );
}

#[test]
fn same_time_and_another_size_differ() {
    assert_eq!(m(file("a", 5, T), file("a", 6, T)), Some(Mark::Differs));
}

#[test]
fn a_file_against_a_folder_differs_in_kind_and_two_folders_are_equal() {
    assert_eq!(m(file("x", 5, T), dir("x")), Some(Mark::KindDiffers));
    assert_eq!(m(dir("x"), file("x", 5, T)), Some(Mark::KindDiffers));
    assert_eq!(m(dir("d"), dir("d")), None);
}

#[test]
fn an_unknown_time_compares_by_size_only() {
    assert_eq!(m(file("a", 5, 0), file("a", 5, T)), None);
    assert_eq!(m(file("a", 5, 0), file("a", 7, T)), Some(Mark::Differs));
}

#[test]
fn ignoring_the_date_compares_by_size_only() {
    let (l, r) = (file("a", 5, T + 60_000), file("a", 5, T));
    assert_eq!(mark(&l, &r, None, true), None);
    let r = file("a", 6, T);
    assert_eq!(mark(&l, &r, None, true), Some(Mark::Differs));
}

#[test]
fn names_meet_whatever_their_case_but_nothing_else_is_folded() {
    assert_eq!(name_key("Résumé.PDF"), name_key("rÉsumÉ.pdf"));
    // NTFS keeps both in one folder: "é" composed on one side, decomposed on the other
    assert_ne!(name_key("résumé.pdf"), name_key("re\u{301}sume\u{301}.pdf"));
    // the dotless ı is another letter
    assert_ne!(name_key("kır.txt"), name_key("kir.txt"));
}

#[test]
fn a_contents_check_marks_files_that_differ_until_one_changes() {
    let left = [file("a.bin", 5, T), file("b.bin", 5, T)];
    let right = [file("a.bin", 5, T), file("b.bin", 5, T)];
    let pairs = content_pairs(&left, &right, &ContentChecks::new(), false);
    assert_eq!(pairs.len(), 2);
    let mut checks = ContentChecks::new();
    checks.insert(pairs[0].key.clone(), pairs[0].checked(false));
    checks.insert(pairs[1].key.clone(), pairs[1].checked(true));
    assert_eq!(
        mark(&left[0], &right[0], checks.get("a.bin"), false),
        Some(Mark::ContentDiffers)
    );
    assert_eq!(mark(&left[1], &right[1], checks.get("b.bin"), false), None);
    // checked pairs are not read again
    assert!(content_pairs(&left, &right, &checks, false).is_empty());
    // the file changed (same size, another time within the slack): the old answer no longer
    // counts, and it is read again
    let changed = [file("a.bin", 5, T + 1_000), file("b.bin", 5, T)];
    assert_eq!(
        mark(&changed[0], &right[0], checks.get("a.bin"), false),
        None
    );
    assert_eq!(content_pairs(&changed, &right, &checks, false).len(), 1);
}

#[test]
fn only_files_nothing_else_tells_apart_are_read() {
    let left = [
        file("newer", 5, T + 60_000),
        file("size", 5, T),
        file("empty", 0, T),
        dir("d"),
        file("alone", 5, T),
        file("same", 9, T),
    ];
    let right = [
        file("newer", 5, T),
        file("size", 6, T),
        file("empty", 0, T),
        dir("d"),
        file("same", 9, T),
    ];
    let names =
        |pairs: Vec<ContentPair>| pairs.into_iter().map(|p| p.left_name).collect::<Vec<_>>();
    assert_eq!(
        names(content_pairs(&left, &right, &ContentChecks::new(), false)),
        ["same"]
    );
    // without the date, the newer file of the same size is read too
    assert_eq!(
        names(content_pairs(&left, &right, &ContentChecks::new(), true)),
        ["newer", "same"]
    );
}

#[test]
fn readers_compare_by_their_bytes_across_chunks() {
    let big: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    let mut other = big.clone();
    let never = || false;
    let mut read = 0u64;
    assert_eq!(
        same_reader(&mut &big[..], &mut &other[..], &mut |n| read += n, &never).unwrap(),
        Some(true)
    );
    assert_eq!(read, big.len() as u64);
    other[2_500_000] ^= 1;
    assert_eq!(
        same_reader(&mut &big[..], &mut &other[..], &mut |_| {}, &never).unwrap(),
        Some(false)
    );
    assert_eq!(
        same_reader(&mut &big[..10], &mut &big[..11], &mut |_| {}, &never).unwrap(),
        Some(false)
    );
    assert_eq!(
        same_reader(&mut &big[..], &mut &big[..], &mut |_| {}, &|| true).unwrap(),
        None
    );
}

/// A reader that gives at most a few bytes at a time, as a network file can.
struct Trickle<'a>(&'a [u8]);
impl Read for Trickle<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = buf.len().min(7).min(self.0.len());
        buf[..n].copy_from_slice(&self.0[..n]);
        self.0 = &self.0[n..];
        Ok(n)
    }
}

#[test]
fn short_reads_do_not_make_equal_files_differ() {
    let data: Vec<u8> = (0..100_000u32).map(|i| (i % 97) as u8).collect();
    assert_eq!(
        same_reader(&mut Trickle(&data), &mut &data[..], &mut |_| {}, &|| false).unwrap(),
        Some(true)
    );
}

// ---- the walk (from treecompare) ----

const DIR: u64 = u64::MAX;
const LINK: u64 = u64::MAX - 1;

/// A tree in memory: listings by path. `("a\\b\\c.txt", 5, T)` is a file (its folders are
/// made), `("a\\", DIR, _)` a folder, `("a\\", LINK, _)` a link to a folder.
fn tree(items: &[(&str, u64, i64)]) -> HashMap<String, Vec<TreeItem>> {
    let mut map: HashMap<String, Vec<TreeItem>> = HashMap::new();
    map.insert(String::new(), Vec::new());
    for &(path, size, time) in items {
        let path = path.trim_end_matches('\\');
        let parts: Vec<&str> = path.split('\\').collect();
        for i in 0..parts.len() {
            let parent = parts[..i].join("\\");
            let name = parts[i];
            let last = i + 1 == parts.len();
            let dir = !last || size == DIR || size == LINK;
            let item = TreeItem {
                name: name.to_string(),
                dir,
                size: if dir { 0 } else { size },
                modified_ms: if last { time } else { T },
                link: last && size == LINK,
            };
            let list = map.entry(parent).or_default();
            if !list.iter().any(|t| t.name == name) {
                list.push(item);
            }
            if dir && !(last && size == LINK) {
                map.entry(parts[..=i].join("\\")).or_default();
            }
        }
    }
    map
}

#[derive(Default)]
struct Mem {
    left: HashMap<String, Vec<TreeItem>>,
    right: HashMap<String, Vec<TreeItem>>,
    listed: Vec<(Side, String)>,
    denied: Vec<(Side, String)>,
    /// Left paths of files whose contents differ from the right one's.
    other_contents: HashSet<String>,
    /// Left paths of files that cannot be read.
    unreadable_files: HashSet<String>,
    reads: Cell<usize>,
}

impl Mem {
    fn new(left: &[(&str, u64, i64)], right: &[(&str, u64, i64)]) -> Self {
        Mem {
            left: tree(left),
            right: tree(right),
            ..Default::default()
        }
    }
}

impl TreeSource for Mem {
    fn list(&mut self, side: Side, rel: &str) -> std::io::Result<Vec<TreeItem>> {
        self.listed.push((side, rel.to_string()));
        if self.denied.contains(&(side, rel.to_string())) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "denied",
            ));
        }
        let map = if side == Side::Left {
            &self.left
        } else {
            &self.right
        };
        map.get(rel).cloned().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, format!("no folder {rel}"))
        })
    }

    fn same_content(
        &mut self,
        left: &str,
        _right: &str,
        _pair: &ContentPair,
    ) -> std::io::Result<Option<bool>> {
        self.reads.set(self.reads.get() + 1);
        if self.unreadable_files.contains(left) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "denied",
            ));
        }
        Ok(Some(!self.other_contents.contains(left)))
    }
}

/// The path of a line, under the roots, by the name of the side that has it (left first).
fn path_of(line: &Line) -> String {
    let name = &line.left.as_ref().or(line.right.as_ref()).unwrap().name;
    join(&line.folder, name)
}

fn run(
    src: &mut dyn TreeSource,
    opts: &Options,
    cancelled: &dyn Fn() -> bool,
) -> (Vec<Line>, Outcome) {
    let mut lines: Vec<Line> = Vec::new();
    let out = walk(src, opts, cancelled, &mut |l| lines.push(l));
    (lines, out)
}

fn find<'a>(lines: &'a [Line], path: &str) -> Option<&'a Line> {
    lines.iter().find(|l| path_of(l) == path)
}

fn base(lines: &[Line], path: &str) -> Option<(Sign, Option<Why>)> {
    find(lines, path).map(|l| (l.base, l.why))
}

fn paths(lines: &[Line]) -> Vec<String> {
    let mut p: Vec<String> = lines.iter().map(path_of).collect();
    p.sort();
    p
}

const NEVER: &dyn Fn() -> bool = &|| false;

#[test]
fn equal_trees_give_every_file_as_an_equal_line_and_no_folder() {
    let items = [
        ("a\\b\\c.txt", 5, T),
        ("a\\d.txt", 7, T),
        ("e\\", DIR, T),
        ("f.txt", 1, T),
    ];
    let mut src = Mem::new(&items, &items);
    let (lines, out) = run(&mut src, &Options::default(), NEVER);
    assert_eq!(paths(&lines), ["a\\b\\c.txt", "a\\d.txt", "f.txt"]);
    assert!(
        lines
            .iter()
            .all(|l| l.base == Sign::Equal && l.why.is_none())
    );
    assert_eq!(find(&lines, "a\\b\\c.txt").unwrap().folder, "a\\b");
    assert_eq!(find(&lines, "f.txt").unwrap().folder, "");
    assert!(!out.differs);
    assert!(out.complete());
    assert_eq!(out.lines, 3);
    // every folder of each side listed once: root, a, a\b, e
    assert_eq!(out.folders_listed, 8);
}

#[test]
fn a_folders_lines_come_together_before_its_subfolders() {
    let items = [
        ("a\\x\\1", 1, T),
        ("a\\2", 1, T),
        ("a\\3", 1, T),
        ("4", 1, T),
    ];
    let mut src = Mem::new(&items, &items);
    let (lines, _) = run(&mut src, &Options::default(), NEVER);
    let folders: Vec<&str> = lines.iter().map(|l| l.folder.as_str()).collect();
    assert_eq!(folders, ["", "a", "a", "a\\x"]);
}

/// The paths of the lines, in the order the walk gave them.
fn order(lines: &[Line]) -> Vec<String> {
    lines.iter().map(path_of).collect()
}

#[test]
fn both_sides_names_are_interleaved_by_name() {
    // decision 142: not the left side's names, then the right's
    let mut src = Mem::new(&[("b", 1, T), ("d", 1, T)], &[("c", 1, T), ("a", 1, T)]);
    let (lines, _) = run(&mut src, &Options::default(), NEVER);
    assert_eq!(order(&lines), ["a", "b", "c", "d"]);
}

#[test]
fn lines_come_in_the_panes_order_by_name() {
    // the panes' sort by name: folders first, case left aside, numbers as numbers
    let left = [
        ("fichier10.txt", 1, T),
        ("Beta.txt", 1, T),
        ("zeta\\", DIR, T),
        ("Photo.JPG", 1, T),
    ];
    let right = [
        ("fichier2.txt", 1, T),
        ("alpha.txt", 1, T),
        ("photo.jpg", 1, T),
        ("Archives\\", DIR, T),
    ];
    let mut src = Mem::new(&left, &right);
    let (lines, _) = run(&mut src, &Options::default(), NEVER);
    assert_eq!(
        order(&lines),
        [
            "Archives",
            "zeta",
            "alpha.txt",
            "Beta.txt",
            "fichier2.txt",
            "fichier10.txt",
            // one line for the two names that differ only by case, named by the left side
            "Photo.JPG",
        ]
    );
}

#[test]
fn subfolders_are_walked_by_name_after_their_parents_lines() {
    let left = [("b\\1", 1, T), ("x", 1, T), ("a\\2", 1, T)];
    let right = [("a\\2", 1, T), ("b\\1", 1, T), ("w", 1, T)];
    let mut src = Mem::new(&left, &right);
    let (lines, _) = run(&mut src, &Options::default(), NEVER);
    assert_eq!(order(&lines), ["w", "x", "a\\2", "b\\1"]);
}

#[test]
fn what_one_side_lacks_is_one_line_and_its_folder_is_not_entered() {
    let left = [
        ("a\\b\\only.txt", 5, T),
        ("a\\b\\same.txt", 5, T),
        ("a\\x.txt", 1, T),
    ];
    let right = [
        ("a\\b\\same.txt", 5, T),
        ("a\\c\\deep\\y.txt", 1, T),
        ("a\\x.txt", 1, T),
    ];
    let mut src = Mem::new(&left, &right);
    let (lines, out) = run(&mut src, &Options::default(), NEVER);
    assert_eq!(base(&lines, "a\\b\\only.txt"), Some((Sign::Right, None)));
    let c = find(&lines, "a\\c").unwrap();
    assert_eq!(
        (c.base, c.left.is_none(), c.right.as_ref().unwrap().dir),
        (Sign::Left, true, true)
    );
    assert!(c.one_sided());
    assert_eq!(base(&lines, "a\\b\\same.txt"), Some((Sign::Equal, None)));
    assert_eq!(base(&lines, "a\\x.txt"), Some((Sign::Equal, None)));
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(out.differs);
    // a folder only one side has is not walked: it is missing on the other side as a whole
    assert!(
        !src.listed.iter().any(|(_, p)| p.starts_with("a\\c")),
        "{:?}",
        src.listed
    );
}

#[test]
fn newer_and_older_files_point_their_copy() {
    let left = [("new.txt", 1, T + 60_000), ("old.txt", 1, T)];
    let right = [("new.txt", 1, T), ("old.txt", 1, T + 60_000)];
    let mut src = Mem::new(&left, &right);
    let (lines, _) = run(&mut src, &Options::default(), NEVER);
    assert_eq!(base(&lines, "new.txt"), Some((Sign::Right, None)));
    assert_eq!(base(&lines, "old.txt"), Some((Sign::Left, None)));
}

#[test]
fn same_date_and_another_size_differ_with_no_direction() {
    // decision 14: neither is surely the right one
    let mut src = Mem::new(&[("logo.svg", 9_100, T)], &[("logo.svg", 9_400, T)]);
    let (lines, _) = run(&mut src, &Options::default(), NEVER);
    assert_eq!(base(&lines, "logo.svg"), Some((Sign::Differs, None)));
}

#[test]
fn ignoring_the_date_makes_same_sized_files_equal_and_others_differ() {
    let left = [("a", 5, T + 60_000), ("b", 5, T + 60_000)];
    let right = [("a", 5, T), ("b", 6, T)];
    let mut src = Mem::new(&left, &right);
    let opts = Options {
        ignore_date: true,
        ..Options::default()
    };
    let (lines, _) = run(&mut src, &opts, NEVER);
    assert_eq!(base(&lines, "a"), Some((Sign::Equal, None)));
    assert_eq!(base(&lines, "b"), Some((Sign::Differs, None)));
}

#[test]
fn a_file_against_a_folder_differs_in_kind_and_is_not_entered() {
    let mut src = Mem::new(&[("x", 5, T)], &[("x\\inside.txt", 5, T)]);
    let (lines, _) = run(&mut src, &Options::default(), NEVER);
    assert_eq!(
        base(&lines, "x"),
        Some((Sign::Differs, Some(Why::KindDiffers)))
    );
    assert!(lines[0].fixed());
    assert_eq!(lines.len(), 1);
    assert!(!src.listed.iter().any(|(_, p)| p == "x"));
}

#[test]
fn names_meet_whatever_their_case_and_each_side_keeps_its_own_names() {
    let left = [("Photos\\A.JPG", 5, T), ("Docs\\x.txt", 1, T)];
    let right = [("photos\\a.jpg", 5, T), ("docs\\X.TXT", 2, T)];
    let mut src = Mem::new(&left, &right);
    let (lines, _) = run(&mut src, &Options::default(), NEVER);
    let x = find(&lines, "Docs\\x.txt").expect("the file that differs");
    assert_eq!(x.folder, "Docs");
    assert_eq!(
        (
            x.left.as_ref().unwrap().name.as_str(),
            x.right.as_ref().unwrap().name.as_str()
        ),
        ("x.txt", "X.TXT")
    );
    assert_eq!(x.base, Sign::Differs);
    assert_eq!(base(&lines, "Photos\\A.JPG"), Some((Sign::Equal, None)));
    assert_eq!(lines.len(), 2);
    assert!(
        src.listed.contains(&(Side::Left, "Photos".into()))
            && src.listed.contains(&(Side::Right, "photos".into()))
    );
    // the dotless ı stays another letter at depth too
    let mut src = Mem::new(&[("d\\kır.txt", 1, T)], &[("d\\kir.txt", 1, T)]);
    let (lines, _) = run(&mut src, &Options::default(), NEVER);
    assert_eq!(base(&lines, "d\\kır.txt"), Some((Sign::Right, None)));
    assert_eq!(base(&lines, "d\\kir.txt"), Some((Sign::Left, None)));
}

#[test]
fn links_and_junctions_are_never_entered() {
    // "loop" stands for a junction back to the root on both sides, "out" for a link to another
    // drive against a real folder: walking either would compare what is not in the trees. Two
    // links are one = line; a link against a real folder is one fixed ≠ line, never hidden as
    // equal (review of PR 4)
    let left = [("loop\\", LINK, T), ("out\\", LINK, T), ("a.txt", 1, T)];
    let right = [
        ("loop\\", LINK, T),
        ("out\\real.txt", 3, T),
        ("a.txt", 1, T),
    ];
    let mut src = Mem::new(&left, &right);
    let (lines, out) = run(&mut src, &Options::default(), NEVER);
    assert_eq!(paths(&lines), ["a.txt", "loop", "out"]);
    assert_eq!(base(&lines, "a.txt"), Some((Sign::Equal, None)));
    assert_eq!(base(&lines, "loop"), Some((Sign::Equal, None)));
    assert_eq!(
        base(&lines, "out"),
        Some((Sign::Differs, Some(Why::LinkDiffers)))
    );
    assert!(Why::LinkDiffers.fixed());
    assert_eq!(Why::LinkDiffers.text(), Some(LINK_DIFFERS));
    assert_eq!(out.links_not_entered, 2);
    assert_eq!(
        src.listed,
        vec![(Side::Left, String::new()), (Side::Right, String::new())]
    );
}

#[test]
fn an_unreadable_folder_is_one_line_and_the_rest_is_walked() {
    let left = [("locked\\a.txt", 1, T), ("open\\b.txt", 1, T)];
    let right = [("locked\\a.txt", 2, T), ("open\\b.txt", 2, T)];
    let mut src = Mem::new(&left, &right);
    src.denied.push((Side::Right, "locked".into()));
    let (lines, out) = run(&mut src, &Options::default(), NEVER);
    assert_eq!(out.unreadable_count, 1);
    assert_eq!(out.unreadable[0].side, Some(Side::Right));
    assert_eq!(out.unreadable[0].path, "locked");
    assert!(!out.complete());
    let locked = find(&lines, "locked").expect("the unreadable folder's line");
    assert_eq!(
        (locked.base, locked.why),
        (Sign::Differs, Some(Why::Unreadable))
    );
    assert_eq!(locked.folder, "");
    assert!(locked.left.as_ref().unwrap().dir && locked.right.as_ref().unwrap().dir);
    assert!(locked.fixed());
    assert_eq!(
        locked.why.unwrap().text(),
        Some("Accès refusé : comparé sans son contenu.")
    );
    // nothing inside it is said to differ
    assert!(find(&lines, "locked\\a.txt").is_none());
    assert_eq!(base(&lines, "open\\b.txt"), Some((Sign::Differs, None)));
    // an unreadable root is reported, with no line
    let mut src = Mem::new(&left, &right);
    src.denied.push((Side::Left, String::new()));
    let (lines, out) = run(&mut src, &Options::default(), NEVER);
    assert!(lines.is_empty());
    assert_eq!(out.unreadable_count, 1);
    assert_eq!(out.unreadable[0].path, "");
    assert!(!out.differs);
}

#[test]
fn without_subfolders_only_the_roots_are_compared() {
    let left = [("a\\x.txt", 1, T), ("only\\y.txt", 1, T), ("f.txt", 1, T)];
    let right = [("a\\x.txt", 2, T), ("f.txt", 1, T)];
    let mut src = Mem::new(&left, &right);
    let opts = Options {
        subfolders: false,
        ..Options::default()
    };
    let (lines, out) = run(&mut src, &opts, NEVER);
    // the folder both have is no line; the one only the left has is
    assert_eq!(paths(&lines), ["f.txt", "only"]);
    assert_eq!(base(&lines, "only"), Some((Sign::Right, None)));
    assert_eq!(src.listed.len(), 2);
    assert!(out.complete());
}

#[test]
fn a_cancelled_walk_stops_and_keeps_what_it_found() {
    let names: Vec<String> = (0..20).map(|i| format!("d{i:02}\\f.txt")).collect();
    let left: Vec<(&str, u64, i64)> = names.iter().map(|n| (n.as_str(), 1, T)).collect();
    let right: Vec<(&str, u64, i64)> = names.iter().map(|n| (n.as_str(), 2, T)).collect();
    let mut src = Mem::new(&left, &right);
    let calls = Cell::new(0usize);
    // cancelled once the root and two folders were listed (two listings each)
    let cancel = || {
        calls.set(calls.get() + 1);
        calls.get() > 3
    };
    let (lines, out) = run(&mut src, &Options::default(), &cancel);
    assert!(out.cancelled && !out.complete());
    assert_eq!(src.listed.len(), 6);
    // the files of the two folders walked, and no others
    assert_eq!(paths(&lines), ["d00\\f.txt", "d01\\f.txt"]);
}

#[test]
fn contents_are_read_only_when_asked_and_differing_ones_say_so() {
    let items = [
        ("a\\b\\same.bin", 9, T),
        ("a\\b\\other.bin", 9, T),
        ("a\\b\\empty.bin", 0, T),
        ("c.bin", 3, T),
    ];
    let mut src = Mem::new(&items, &items);
    src.other_contents.insert("a\\b\\other.bin".into());
    let (lines, out) = run(&mut src, &Options::default(), NEVER);
    assert!(lines.iter().all(|l| l.base == Sign::Equal));
    assert_eq!(src.reads.get(), 0, "nothing is read unless asked");
    assert_eq!(out.files_read, 0);
    let opts = Options {
        contents: true,
        ..Options::default()
    };
    let (lines, out) = run(&mut src, &opts, NEVER);
    let other = find(&lines, "a\\b\\other.bin").unwrap();
    assert_eq!(
        (other.base, other.why),
        (Sign::Differs, Some(Why::ContentDiffers))
    );
    assert_eq!(other.why.unwrap().text(), Some("contenu différent"));
    assert!(!other.fixed());
    assert_eq!(base(&lines, "a\\b\\same.bin"), Some((Sign::Equal, None)));
    // the empty file is equal without reading it
    assert_eq!(out.files_read, 3);
    assert!(out.differs);
}

#[test]
fn a_file_that_cannot_be_read_for_its_contents_is_an_unreadable_line() {
    let items = [("x.bin", 9, T)];
    let mut src = Mem::new(&items, &items);
    src.unreadable_files.insert("x.bin".into());
    let opts = Options {
        contents: true,
        ..Options::default()
    };
    let (lines, out) = run(&mut src, &opts, NEVER);
    assert_eq!(
        base(&lines, "x.bin"),
        Some((Sign::Differs, Some(Why::Unreadable)))
    );
    assert_eq!(out.unreadable_count, 1);
    assert_eq!(out.unreadable[0].side, None);
}

#[test]
fn folders_too_deep_are_left_out_and_counted() {
    let mut src = Mem::new(
        &[("a\\b\\c\\d\\f.txt", 1, T)],
        &[("a\\b\\c\\d\\f.txt", 2, T)],
    );
    let opts = Options {
        max_depth: 2,
        ..Options::default()
    };
    let (lines, out) = run(&mut src, &opts, NEVER);
    // root, a and a\b are walked; a\b\c is not entered
    assert_eq!(out.too_deep, 1);
    assert!(lines.is_empty(), "{lines:?}");
    assert!(!out.complete());
}

/// 100 folders of 10 folders of 100 files on each side, made up as they are listed (nothing is
/// held), with one file of another size deep down on the right.
struct Big {
    listed: HashMap<(Side, String), usize>,
}

impl TreeSource for Big {
    fn list(&mut self, side: Side, rel: &str) -> std::io::Result<Vec<TreeItem>> {
        *self.listed.entry((side, rel.to_string())).or_default() += 1;
        let depth = if rel.is_empty() {
            0
        } else {
            rel.matches('\\').count() + 1
        };
        let dir = |name: String| TreeItem {
            name,
            dir: true,
            size: 0,
            modified_ms: T,
            link: false,
        };
        Ok(match depth {
            0 => (0..100).map(|i| dir(format!("d{i:03}"))).collect(),
            1 => (0..10).map(|i| dir(format!("s{i}"))).collect(),
            _ => (0..100)
                .map(|i| {
                    let odd = side == Side::Right && rel == "d042\\s7" && i == 13;
                    TreeItem {
                        name: format!("f{i:02}"),
                        dir: false,
                        size: if odd { 11 } else { 10 },
                        modified_ms: T,
                        link: false,
                    }
                })
                .collect(),
        })
    }
}

#[test]
fn a_hundred_thousand_files_are_walked_once_with_little_held() {
    let mut src = Big {
        listed: HashMap::new(),
    };
    let (mut count, mut equal) = (0u64, 0u64);
    let mut odd: Vec<Line> = Vec::new();
    let out = walk(&mut src, &Options::default(), NEVER, &mut |l| {
        count += 1;
        if l.base == Sign::Equal {
            equal += 1;
        } else {
            odd.push(l);
        }
    });
    // every file is a line, the folders entered are not
    assert_eq!(count, 100_000);
    assert_eq!(out.lines, 100_000);
    assert_eq!(equal, 99_999);
    assert_eq!(odd.len(), 1);
    assert_eq!(
        (odd[0].folder.as_str(), odd[0].base),
        ("d042\\s7", Sign::Differs)
    );
    // the work: each of the 1,101 folders of each side listed exactly once, each of the 101,100
    // items seen once
    assert_eq!(out.folders_listed, 2 * (1 + 100 + 1_000));
    assert!(src.listed.values().all(|&n| n == 1));
    assert_eq!(src.listed.len(), 2 * 1_101);
    assert_eq!(out.items_seen, 2 * (100 + 1_000 + 100_000));
    // the memory: never more names waiting than one folder's subfolders on each level
    assert!(out.peak_pending <= 100 + 10, "{}", out.peak_pending);
    assert!(out.complete());
}

// ---- signs, ways, filters and the bilan ----

fn facts(name: &str, size: u64) -> Facts {
    Facts {
        name: name.into(),
        dir: false,
        size,
        modified_ms: T,
        link: false,
    }
}

fn line(l: Option<u64>, r: Option<u64>, base: Sign, why: Option<Why>) -> Line {
    Line {
        folder: String::new(),
        left: l.map(|s| facts("f", s)),
        right: r.map(|s| facts("f", s)),
        base,
        why,
    }
}

#[test]
fn glyphs_and_their_names_in_the_snapshot() {
    let all = [
        Sign::Right,
        Sign::Left,
        Sign::Differs,
        Sign::Equal,
        Sign::Bin,
        Sign::Nothing,
    ];
    let glyphs: String = all.iter().map(|s| s.glyph()).collect();
    assert_eq!(glyphs, "→←≠=×·");
    assert_eq!(
        serde_json::to_string(&Sign::Differs).unwrap(),
        "\"differs\""
    );
    assert_eq!(
        serde_json::to_string(&Why::ContentDiffers).unwrap(),
        "\"contentDiffers\""
    );
    let json = serde_json::to_string(&line(Some(1), None, Sign::Right, None)).unwrap();
    assert!(json.contains("\"modifiedMs\""), "{json}");
}

#[test]
fn asymmetric_sends_what_only_the_right_has_to_the_bin() {
    let only_right = line(None, Some(5), Sign::Left, None);
    assert_eq!(sign(&only_right, false), Sign::Left);
    assert_eq!(sign(&only_right, true), Sign::Bin);
    // an older left file is still copied to the left's way, and held
    let older = line(Some(5), Some(5), Sign::Left, None);
    assert_eq!(sign(&older, true), Sign::Left);
    assert!(held(Sign::Left, true));
    assert!(!held(Sign::Left, false));
    assert!(!held(Sign::Right, true));
}

/// A line with both sides, or with one side only, its starting sign `base` and its `why`.
fn line_of(both: bool, base: Sign, why: Option<Why>) -> Line {
    let facts = || Facts {
        name: "a.txt".into(),
        dir: false,
        size: 1,
        modified_ms: T,
        link: false,
    };
    Line {
        folder: String::new(),
        left: Some(facts()),
        right: both.then(facts),
        base,
        why,
    }
}

#[test]
fn a_click_turns_the_way_as_the_mockup_does() {
    use Sign::*;
    let turn = |base, current, why| next_way(&line_of(true, base, why), base, current);
    // → ← · → …
    assert_eq!(turn(Right, Right, None), Left);
    assert_eq!(turn(Right, Left, None), Nothing);
    assert_eq!(turn(Right, Nothing, None), Right);
    assert_eq!(turn(Left, Left, None), Nothing);
    // ≠ goes to → first, and never back to ≠
    assert_eq!(turn(Differs, Differs, None), Right);
    assert_eq!(turn(Differs, Nothing, None), Right);
    // = never changes, nor a file against a folder, nor an unreadable place
    assert_eq!(turn(Equal, Equal, None), Equal);
    assert_eq!(turn(Differs, Differs, Some(Why::KindDiffers)), Differs);
    assert_eq!(turn(Differs, Differs, Some(Why::Unreadable)), Differs);
    // contents that differ are a ≠ like another
    assert_eq!(turn(Differs, Differs, Some(Why::ContentDiffers)), Right);
}

#[test]
fn a_line_on_one_side_turns_with_nothing_only() {
    use Sign::*;
    // what only the left has: → or nothing, never ← (the right has nothing to copy back)
    let only_left = line_of(true, Right, None);
    let only_left = Line {
        right: None,
        ..only_left
    };
    assert_eq!(next_way(&only_left, Right, Right), Nothing);
    assert_eq!(next_way(&only_left, Right, Nothing), Right);
    // what only the right has: ← or nothing; with « Asymétrique », × or nothing
    let only_right = Line {
        left: None,
        right: only_left.left.clone(),
        ..only_left.clone()
    };
    assert_eq!(next_way(&only_right, Left, Left), Nothing);
    assert_eq!(next_way(&only_right, Left, Nothing), Left);
    assert_eq!(next_way(&only_right, Bin, Bin), Nothing);
    assert_eq!(next_way(&only_right, Bin, Nothing), Bin);
}

#[test]
fn a_file_against_a_folder_says_so() {
    assert_eq!(Why::KindDiffers.text(), Some(KIND_DIFFERS));
}

#[test]
fn filters_act_on_the_starting_sign_and_the_sides() {
    let f = Filters::default();
    assert!(f.shows(Sign::Right, true));
    assert!(f.shows(Sign::Left, false));
    assert!(f.shows(Sign::Differs, false));
    assert!(f.shows(Sign::Bin, true));
    assert!(
        !f.shows(Sign::Equal, false),
        "equal lines are hidden at first"
    );
    let f = Filters {
        equal: true,
        one_side: false,
        ..Filters::default()
    };
    assert!(f.shows(Sign::Equal, false));
    assert!(!f.shows(Sign::Right, true));
    let f = Filters {
        both_sides: false,
        right: false,
        ..Filters::default()
    };
    assert!(!f.shows(Sign::Right, true));
    assert!(!f.shows(Sign::Left, false));
    assert!(f.shows(Sign::Left, true));
}

const MB: u64 = 1_048_576;
const KB: u64 = 1_024;

#[test]
fn the_bilan_counts_copies_each_way_with_their_sizes() {
    let lines = [
        line(Some(6 * MB), None, Sign::Right, None),
        line(Some(4 * MB), None, Sign::Right, None),
        line(Some(2 * MB), Some(MB), Sign::Right, None),
        line(Some(MB / 2 - 1), Some(1), Sign::Right, None),
        line(Some(1), Some(220 * KB), Sign::Left, None),
        line(Some(1), Some(1), Sign::Equal, None),
    ];
    let t = tally(lines.iter().map(|l| (l, sign(l, false))), false);
    assert_eq!((t.to_right, t.to_left), (4, 1));
    // copies to the right count the left sizes, to the left the right sizes
    assert_eq!(t.to_left_bytes, 220 * KB);
    assert_eq!(
        t.text(),
        format!(
            "4 copies vers la droite (12,5{NBSP}Mo), 1 vers la gauche (220,0{NBSP}Ko). Rien n’est supprimé."
        )
    );
}

#[test]
fn the_bilan_in_the_singular_and_with_nothing_to_the_left() {
    let lines = [line(Some(412 * KB), None, Sign::Right, None)];
    let t = tally(lines.iter().map(|l| (l, l.base)), false);
    assert_eq!(
        t.text(),
        format!(
            "1 copie vers la droite (412,0{NBSP}Ko), aucune vers la gauche. Rien n’est supprimé."
        )
    );
    assert_eq!(
        Tally::new(false).text(),
        "aucune copie vers la droite, aucune vers la gauche. Rien n’est supprimé."
    );
}

#[test]
fn the_bilan_in_asymmetric_counts_the_bin_apart_and_holds_the_left() {
    let lines = [
        line(Some(10), None, Sign::Right, None),
        line(None, Some(2 * MB), Sign::Left, None),
        line(None, Some(MB + MB / 10), Sign::Left, None),
        // an older left file: ← is held, the left does not change
        line(Some(1), Some(5), Sign::Left, None),
    ];
    let t = tally(lines.iter().map(|l| (l, sign(l, true))), true);
    assert_eq!((t.to_right, t.to_left, t.bins), (1, 0, 2));
    assert_eq!(t.bin_bytes, 3 * MB + MB / 10);
    assert_eq!(
        t.text(),
        format!(
            "1 copie vers la droite (10{NBSP}o), aucune vers la gauche (asymétrique). 2 à la corbeille, à droite (3,1{NBSP}Mo)."
        )
    );
}

#[test]
fn the_bilan_says_how_many_lines_are_left_to_choose() {
    let lines = [
        line(Some(5), Some(6), Sign::Differs, None),
        line(Some(5), Some(5), Sign::Differs, Some(Why::ContentDiffers)),
        line(Some(5), Some(7), Sign::Differs, None),
        // fixed ones are not to choose: a click would not give them a way
        line(Some(5), Some(0), Sign::Differs, Some(Why::KindDiffers)),
        line(Some(0), Some(0), Sign::Differs, Some(Why::Unreadable)),
    ];
    // one ≠ was given a way by a click
    let ways = [
        Sign::Right,
        Sign::Differs,
        Sign::Differs,
        Sign::Differs,
        Sign::Differs,
    ];
    let t = tally(lines.iter().zip(ways), false);
    assert_eq!(t.to_choose, 2);
    assert_eq!(
        t.text(),
        format!(
            "1 copie vers la droite (5{NBSP}o), aucune vers la gauche. 2 à choisir (≠) : un clic donne un sens. Rien n’est supprimé."
        )
    );
}

#[test]
fn ways_chosen_as_nothing_or_from_a_missing_side_count_nothing() {
    let only_left = line(Some(5), None, Sign::Right, None);
    let only_right = line(None, Some(5), Sign::Left, None);
    let t = tally(
        [
            (&only_left, Sign::Nothing),
            (&only_left, Sign::Left),
            (&only_right, Sign::Right),
        ],
        false,
    );
    assert_eq!(t, Tally::new(false));
}

#[test]
fn big_counts_have_a_thousands_separator() {
    let mut t = Tally::new(false);
    t.to_right = 1_240;
    assert!(
        t.text()
            .starts_with(&format!("1{NBSP}240 copies vers la droite"))
    );
}

#[test]
fn the_busy_text_counts_files_read() {
    assert_eq!(busy_text(1), "Comparaison… 1 fichier lu");
    assert_eq!(busy_text(0), "Comparaison… 0 fichier lu");
    assert_eq!(busy_text(2), "Comparaison… 2 fichiers lus");
    assert_eq!(
        busy_text(1_240),
        format!("Comparaison… 1{NBSP}240 fichiers lus")
    );
}

#[test]
fn the_refusal_text() {
    assert_eq!(NOT_TWO_FOLDERS, "Comparer marche entre deux dossiers.");
}

/// The lines of a walk: the left name, the right one, the sign.
fn met(source: &mut Mem, contents: bool) -> Vec<(Option<String>, Option<String>, Sign)> {
    let options = Options {
        contents,
        ..Options::default()
    };
    let mut lines = Vec::new();
    walk(source, &options, &|| false, &mut |l| lines.push(l));
    let name = |f: Option<Facts>| f.map(|f| f.name);
    let mut met: Vec<_> = (lines.into_iter())
        .map(|l| (name(l.left), name(l.right), l.base))
        .collect();
    met.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    met
}

/// In WSL, `Makefile` and `makefile` are two files: one missing on a side is told.
#[test]
fn twins_by_case_meet_one_to_one() {
    let some = |n: &str| Some(n.to_string());
    let both = [("Makefile", 5, 1_000), ("makefile", 5, 1_000)];
    let mut one_missing = Mem::new(&both, &[("makefile", 5, 1_000)]);
    assert_eq!(
        met(&mut one_missing, false),
        [
            (some("Makefile"), None, Sign::Right),
            (some("makefile"), some("makefile"), Sign::Equal),
        ]
    );
    // each with its own name, whatever the order of the listings
    let other_way = [("makefile", 5, 1_000), ("Makefile", 5, 1_000)];
    let equal = [
        (some("Makefile"), some("Makefile"), Sign::Equal),
        (some("makefile"), some("makefile"), Sign::Equal),
    ];
    assert_eq!(met(&mut Mem::new(&both, &other_way), false), equal);
    // another case alone is still the same name
    let mut windows = Mem::new(&[("Photo.JPG", 5, 1_000)], &[("photo.jpg", 5, 1_000)]);
    let photo = [(some("Photo.JPG"), some("photo.jpg"), Sign::Equal)];
    assert_eq!(met(&mut windows, false), photo);
}

#[test]
fn twins_by_case_have_their_own_contents() {
    let both = [("Makefile", 5, 1_000), ("makefile", 5, 1_000)];
    for (changed, signs) in [
        ("Makefile", [Sign::Differs, Sign::Equal]),
        ("makefile", [Sign::Equal, Sign::Differs]),
    ] {
        let mut source = Mem::new(&both, &both);
        source.other_contents.insert(changed.to_string());
        let met: Vec<Sign> = met(&mut source, true).into_iter().map(|l| l.2).collect();
        assert_eq!(met, signs, "{changed}");
    }
}

/// A file link has the size 0 whatever it leads to: two of them, or one and an empty file, are not
/// known to be the same.
#[test]
fn file_links_are_told_apart_when_asked() {
    let link = |name: &str| TreeItem {
        name: name.into(),
        dir: false,
        size: 0,
        modified_ms: T,
        link: true,
    };
    let trees = || {
        let mut source = Mem::new(&[("vide", 0, T)], &[]);
        let left = source.left.get_mut("").unwrap();
        left.extend([link("deux"), link("un")]);
        let right = source.right.get_mut("").unwrap();
        let plain = |t: TreeItem| TreeItem { link: false, ..t };
        right.extend([link("deux"), plain(link("un")), link("vide")]);
        source
    };
    let asked = Options {
        file_links: true,
        contents: true,
        ..Options::default()
    };
    let (lines, out) = run(&mut trees(), &asked, &|| false);
    let said: Vec<_> = lines.iter().map(|l| (path_of(l), l.why)).collect();
    let one = Some(Why::LinkDiffers);
    assert_eq!(said, [("un".to_string(), one), ("vide".to_string(), one)]);
    assert_eq!(out.links_not_entered, 1);
    // Maj F2 as before
    let (lines, _) = run(&mut trees(), &Options::default(), &|| false);
    assert!(lines.iter().all(|l| l.base == Sign::Equal));
}

/// Two names that cannot be written as text can read the same.
#[test]
fn a_name_is_met_once() {
    let names = |all: &[&str]| all.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    assert_eq!(meet(&names(&["a", "a"]), &names(&["a"])), [Some(0), None]);
}
