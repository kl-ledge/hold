//! The doublons' steps that read nothing (lot 8, PR 20): the sizes from the tree, the minimum
//! size, the waste and the order, hard links merged, the protected folders.

use std::path::{Path, PathBuf};

use super::*;
use crate::disk_tree::{Chunk, DiskTree, Listed, Uncounted};

fn f(name: &str, size: u64) -> Listed {
    Listed {
        name: name.into(),
        size,
        dir: false,
    }
}

fn d(name: &str) -> Listed {
    Listed {
        name: name.into(),
        size: 0,
        dir: true,
    }
}

const MB: u64 = 1024 * 1024;

/// `D:\x`: a/ (one.bin 2 Mo, two.bin 3 Mo, small.txt 10), one.bin 2 Mo, other.bin 3 Mo,
/// lone.bin 5 Mo, empty.txt 0, empty2.txt 0.
fn tree() -> DiskTree {
    let chunks = vec![
        Chunk::new(
            1,
            0,
            &[
                d("a"),
                f("one.bin", 2 * MB),
                f("other.bin", 3 * MB),
                f("lone.bin", 5 * MB),
                f("empty.txt", 0),
                f("empty2.txt", 0),
            ],
        ),
        Chunk::new(
            7,
            1,
            &[
                f("one.bin", 2 * MB),
                f("two.bin", 3 * MB),
                f("small.txt", 10),
            ],
        ),
    ];
    DiskTree::assemble(Path::new(r"D:\x"), 10, chunks, Uncounted::default(), false)
}

fn names(groups: &[Vec<Candidate>]) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = groups
        .iter()
        .map(|g| {
            let mut n: Vec<String> = g
                .iter()
                .map(|c| c.path.to_string_lossy().into_owned())
                .collect();
            n.sort();
            n
        })
        .collect();
    out.sort();
    out
}

#[test]
fn files_of_different_sizes_are_never_compared() {
    let groups = size_groups(&tree(), 0, 1, &|| false);
    let all: Vec<String> = names(&groups).into_iter().flatten().collect();
    assert!(
        !all.iter().any(|n| n.ends_with("lone.bin")),
        "a size no other file has rules the file out: {all:?}"
    );
    assert!(!all.iter().any(|n| n.ends_with("small.txt")));
    assert_eq!(groups.len(), 2, "2 Mo twice, 3 Mo twice: {all:?}");
    assert!(groups.iter().all(|g| g.iter().all(|c| c.size == g[0].size)));
}

#[test]
fn empty_files_are_never_duplicates() {
    let groups = size_groups(&tree(), 0, 0, &|| false);
    let all: Vec<String> = names(&groups).into_iter().flatten().collect();
    assert!(!all.iter().any(|n| n.contains("empty")), "{all:?}");
}

#[test]
fn the_minimum_size_leaves_smaller_files_out() {
    assert_eq!(DEFAULT_MIN, 1024 * 1024, "« 1 Mo », base 1024");
    let groups = size_groups(&tree(), 0, 3 * MB, &|| false);
    assert_eq!(groups.len(), 1, "only the 3 Mo pair is 3 Mo or more");
    assert_eq!(groups[0][0].size, 3 * MB);
    // a file of exactly the minimum counts
    let groups = size_groups(&tree(), 0, 2 * MB, &|| false);
    assert_eq!(groups.len(), 2);
    let groups = size_groups(&tree(), 0, 5 * MB + 1, &|| false);
    assert!(groups.is_empty());
}

#[test]
fn a_search_under_a_folder_stays_in_it() {
    let t = tree();
    let a = t.find(Path::new(r"D:\x").join("a").as_path()).unwrap();
    assert!(
        size_groups(&t, a, 1, &|| false).is_empty(),
        "one file a size"
    );
}

#[test]
fn a_cancelled_walk_gives_nothing() {
    assert!(size_groups(&tree(), 0, 1, &|| true).is_empty());
}

#[test]
fn a_split_keeps_order_and_drops_lone_keys() {
    let g = split_by(vec![1, 2, 3, 4, 5, 7], |n| n % 3);
    assert_eq!(g, vec![vec![1, 4, 7], vec![2, 5]]);
}

#[test]
fn hard_links_of_one_file_are_one_entry() {
    let items = vec![("a", 1), ("b", 2), ("c", 1)];
    let merged = merge_links(items, |i| i.1, |i| PathBuf::from(i.0));
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].0, ("a", 1));
    assert_eq!(merged[0].1, vec![PathBuf::from("c")]);
    assert!(merged[1].1.is_empty());
}

fn dup(path: &str, links: usize, protected: bool) -> Dup {
    Dup {
        path: PathBuf::from(path),
        modified_ms: 0,
        links: (0..links)
            .map(|k| PathBuf::from(format!("{path}{k}")))
            .collect(),
        protected,
    }
}

#[test]
fn the_waste_keeps_one_copy_and_what_cannot_go() {
    let g = |files| Group { size: 10, files };
    assert_eq!(
        g(vec![
            dup("a", 0, false),
            dup("b", 0, false),
            dup("c", 0, false)
        ])
        .wasted(),
        20
    );
    // a protected copy stays: the others may all go
    assert_eq!(
        g(vec![
            dup("a", 0, true),
            dup("b", 0, false),
            dup("c", 0, false)
        ])
        .wasted(),
        20
    );
    assert_eq!(
        g(vec![
            dup("a", 0, true),
            dup("b", 0, true),
            dup("c", 0, false)
        ])
        .wasted(),
        10
    );
    // a copy with other names frees nothing
    assert_eq!(g(vec![dup("a", 1, false), dup("b", 0, false)]).wasted(), 10);
    assert_eq!(g(vec![dup("a", 1, false), dup("b", 1, false)]).wasted(), 0);
}

#[test]
fn the_biggest_waste_comes_first_and_copies_go_by_path() {
    let mut groups = vec![
        Group {
            size: 10,
            files: vec![dup("z", 0, false), dup("y", 0, false)],
        },
        Group {
            size: 5,
            files: vec![
                dup(r"D:\b", 0, false),
                dup(r"D:\a", 0, false),
                dup(r"D:\c", 0, false),
            ],
        },
        Group {
            size: 100,
            files: vec![dup("m", 0, false), dup("n", 0, false)],
        },
    ];
    order(&mut groups);
    let sizes: Vec<u64> = groups.iter().map(|g| g.size).collect();
    assert_eq!(sizes, vec![100, 10, 5]);
    assert_eq!(groups[1].files[0].path, PathBuf::from("y"));
    assert_eq!(groups[2].name(), "a");
}

#[test]
fn copies_go_from_the_oldest_to_the_newest_then_by_path() {
    // (the mockup, scene 15: Videos before Downloads, by date, the reverse of the paths)
    let at = |path: &str, modified_ms| Dup {
        modified_ms,
        ..dup(path, 0, false)
    };
    let mut groups = vec![Group {
        size: 10,
        files: vec![
            at(r"C:\Users\Moi\Downloads\demo.mp4", 200),
            at(r"C:\Users\Moi\Videos\demo.mp4", 100),
            at(r"C:\Users\Moi\Desktop\demo.mp4", 200),
        ],
    }];
    order(&mut groups);
    let paths: Vec<&Path> = groups[0].files.iter().map(|d| d.path.as_path()).collect();
    assert_eq!(
        paths,
        vec![
            Path::new(r"C:\Users\Moi\Videos\demo.mp4"),
            Path::new(r"C:\Users\Moi\Desktop\demo.mp4"),
            Path::new(r"C:\Users\Moi\Downloads\demo.mp4"),
        ]
    );
}

#[test]
fn groups_of_the_same_waste_go_by_their_smallest_path() {
    let at = |path: &str, modified_ms| Dup {
        modified_ms,
        ..dup(path, 0, false)
    };
    let mut groups = vec![
        Group {
            size: 10,
            files: vec![at("b", 1), at("c", 2)],
        },
        Group {
            size: 10,
            // (its oldest copy is `d`, but its smallest path `a`)
            files: vec![at("d", 1), at("a", 2)],
        },
    ];
    order(&mut groups);
    assert_eq!(groups[0].files[1].path, PathBuf::from("a"));
}

#[test]
fn what_windows_and_programs_keep_is_protected() {
    let roots = vec![
        PathBuf::from(r"C:\Windows"),
        PathBuf::from(r"C:\Program Files\"),
        PathBuf::from(r"E:\Programmes (x86)"),
    ];
    let yes = |p: &str| is_protected(Path::new(p), &roots);
    assert!(yes(r"C:\Windows\System32\drivers\x.sys"));
    assert!(yes(r"c:\windows\WinSxS\a.dll"), "case does not matter");
    assert!(yes(r"C:\Program Files\App\a.dll"));
    assert!(
        yes(r"E:\Programmes (x86)\Jeu\data.pak"),
        "where Windows put it"
    );
    assert!(
        !yes(r"C:\WindowsApps-mine\a.dll"),
        "a longer name is another folder"
    );
    assert!(!yes(r"C:\Users\Ana\Windows\a.dll"));
    assert!(!yes(r"D:\Windows\a.dll"), "no name is protected by itself");
    assert!(!is_protected(Path::new(r"C:\Windows\a.dll"), &[]));
}
