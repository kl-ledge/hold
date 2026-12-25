use std::path::{Path, PathBuf};

use super::*;

fn file(name: &str, size: u64) -> Listed {
    Listed {
        name: name.into(),
        size,
        dir: false,
    }
}

fn dir(name: &str) -> Listed {
    Listed {
        name: name.into(),
        size: 0,
        dir: true,
    }
}

fn root() -> PathBuf {
    PathBuf::from("/m")
}

/// /m: a/ (c.txt 5, d.txt 7) and b.txt 10. The walk lists /m first (ids 1 and 2), then a (3, 4).
fn small() -> DiskTree {
    let chunks = vec![
        // given out of order: assemble sorts them
        Chunk::new(3, 1, &[file("c.txt", 5), file("d.txt", 7)]),
        Chunk::new(1, 0, &[dir("a"), file("b.txt", 10)]),
    ];
    DiskTree::assemble(&root(), 5, chunks, Uncounted::default(), false)
}

#[test]
fn totals_add_up_to_the_root() {
    let t = small();
    assert_eq!(t.size(0), 22);
    assert_eq!(t.files(0), 3);
    assert_eq!(t.folders(0), 1);
    assert_eq!(t.size(1), 12, "a/");
    assert_eq!(t.files(1), 2);
    assert_eq!(t.folders(1), 0);
    assert_eq!((t.size(2), t.files(2), t.folders(2)), (10, 1, 0), "b.txt");
    assert!(t.is_dir(0) && t.is_dir(1) && !t.is_dir(2));
}

#[test]
fn children_come_the_biggest_first() {
    let t = small();
    let names: Vec<&str> = t.sorted_children(0).iter().map(|&i| t.name(i)).collect();
    assert_eq!(names, ["a", "b.txt"]);
    let names: Vec<&str> = t.sorted_children(1).iter().map(|&i| t.name(i)).collect();
    assert_eq!(names, ["d.txt", "c.txt"]);
}

#[test]
fn same_size_children_follow_the_list_order() {
    let chunks = vec![Chunk::new(
        1,
        0,
        &[file("f10", 1), file("f2", 1), file("F1", 1)],
    )];
    let t = DiskTree::assemble(&root(), 4, chunks, Uncounted::default(), false);
    let names: Vec<&str> = t.sorted_children(0).iter().map(|&i| t.name(i)).collect();
    assert_eq!(names, ["F1", "f2", "f10"]);
}

#[test]
fn path_and_find_go_both_ways() {
    let t = small();
    let d = t.children(1).find(|&i| t.name(i) == "d.txt").unwrap();
    assert_eq!(t.path(d), Path::new("/m/a/d.txt"));
    assert_eq!(t.path(0), root());
    assert_eq!(t.find(Path::new("/m/a/d.txt")), Some(d));
    assert_eq!(t.find(Path::new("/m/A")), Some(1), "without case");
    assert_eq!(t.find(Path::new("/m")), Some(0));
    assert_eq!(t.find(Path::new("/m/nope")), None);
    assert_eq!(t.find(Path::new("/elsewhere")), None);
    assert_eq!(t.parent(d), Some(1));
    assert_eq!(t.parent(0), None);
}

#[test]
fn a_stopped_walk_keeps_what_it_found() {
    // a/ was given ids 3..5 for its listing, which never came; id 5 was reserved too
    let chunks = vec![Chunk::new(1, 0, &[dir("a"), file("b.txt", 10)])];
    let t = DiskTree::assemble(&root(), 6, chunks, Uncounted::default(), true);
    assert!(t.stopped());
    assert_eq!(t.size(0), 10);
    assert_eq!(t.files(0), 1);
    assert_eq!(t.folders(0), 1);
    assert!(t.children(1).is_empty(), "a/ was never listed");
    assert_eq!(t.parent(4), None, "an id never filled belongs nowhere");
}

#[test]
fn a_listing_of_an_unknown_folder_is_dropped() {
    let chunks = vec![
        Chunk::new(1, 0, &[file("b.txt", 10)]),
        // parent 2 is a file; parent 9 is out of the ids; the last runs past the end
        Chunk::new(2, 2, &[file("x", 100)]),
        Chunk::new(2, 9, &[file("y", 100)]),
        Chunk::new(2, 0, &[file("z", 100), file("w", 100)]),
    ];
    let t = DiskTree::assemble(&root(), 3, chunks, Uncounted::default(), false);
    assert_eq!(t.size(0), 10);
    assert_eq!(t.files(0), 1);
}

#[test]
fn uncounted_is_kept_as_said() {
    let u = Uncounted {
        unreadable: 3,
        online_only: 2,
    };
    let t = DiskTree::assemble(&root(), 1, Vec::new(), u, false);
    assert_eq!(t.uncounted(), u);
    assert!(t.is_empty());
    assert_eq!((t.size(0), t.files(0), t.folders(0)), (0, 0, 0));
}

#[test]
fn a_chunk_cuts_a_long_name_on_a_character() {
    // 3 bytes a character: u16::MAX (65535) falls on a boundary, so add one byte first
    let long = format!("x{}", "€".repeat(30_000));
    let c = Chunk::new(1, 0, &[file(&long, 1)]);
    let t = DiskTree::assemble(&root(), 2, vec![c], Uncounted::default(), false);
    let name = t.name(1);
    assert!(name.len() <= u16::MAX as usize);
    assert!(long.starts_with(name));
    assert_eq!(name.len(), 1 + 3 * 21_844);
}

#[test]
fn a_folder_counts_the_folders_at_every_depth() {
    // /m: a/ (b/ (c/ (f 1)))
    let chunks = vec![
        Chunk::new(1, 0, &[dir("a")]),
        Chunk::new(2, 1, &[dir("b")]),
        Chunk::new(3, 2, &[dir("c")]),
        Chunk::new(4, 3, &[file("f", 1)]),
    ];
    let t = DiskTree::assemble(&root(), 5, chunks, Uncounted::default(), false);
    assert_eq!(
        (t.folders(0), t.folders(1), t.folders(2), t.folders(3)),
        (3, 2, 1, 0)
    );
    assert_eq!((t.files(0), t.size(0)), (1, 1));
    assert_eq!(t.path(4), Path::new("/m/a/b/c/f"));
}
