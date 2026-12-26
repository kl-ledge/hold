//! Les doublons in the state (lot 8, PR 20): the search started from the measure, its news, the
//! marks and their refusals, F8 to the recycle bin and Ctrl Z, and nothing shown to the front
//! before PR 21.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::duplicates::marked_paths;
use super::tests::{dir, file, listed};
use super::*;

use crate::disk_tree::{Chunk, DiskTree, Listed, Uncounted, UsageNews};
use crate::duplicates::{DEFAULT_MIN, Dup, DupNews, DupOutcome, Group};
use crate::keymap::Action;
use crate::ops::{Done, OnConflict, Outcome, Step, Work};

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn tree(root: &Path) -> Arc<DiskTree> {
    let chunks = vec![Chunk::new(
        1,
        0,
        &[
            Listed {
                name: "a".into(),
                size: 0,
                dir: true,
            },
            Listed {
                name: "b.txt".into(),
                size: 10,
                dir: false,
            },
        ],
    )];
    Arc::new(DiskTree::assemble(
        root,
        3,
        chunks,
        Uncounted::default(),
        false,
    ))
}

/// A state on D:\x with its measure open and finished.
fn measured() -> Core {
    let mut core = listed(r"D:\x", vec![dir("a"), file("b.txt", 10)]);
    let token = core.disk_usage_toggle().disk_usage.unwrap().token;
    core.on_disk_usage(
        token,
        UsageNews::Done {
            tree: tree(Path::new(r"D:\x")),
            gone: false,
        },
    );
    core
}

fn copy(path: &str, modified_ms: i64, protected: bool) -> Dup {
    Dup {
        path: p(path),
        modified_ms,
        links: Vec::new(),
        protected,
    }
}

/// Two groups: IMG_2041.jpg three times (the one in C:\Windows protected), clip.mp4 twice.
fn outcome() -> DupOutcome {
    DupOutcome {
        groups: vec![
            Group {
                size: 4_000_000,
                files: vec![
                    copy(r"C:\Windows\Web\IMG_2041.jpg", 300, true),
                    copy(r"D:\x\a\IMG_2041.jpg", 100, false),
                    copy(r"D:\x\b\IMG_2041.jpg", 200, false),
                ],
            },
            Group {
                size: 3_000_000,
                files: vec![
                    copy(r"D:\x\a\clip.mp4", 500, false),
                    copy(r"D:\x\c\clip.mp4", 400, false),
                ],
            },
        ],
        skipped: 3,
        cancelled: false,
    }
}

/// A measure with its search done on [`outcome`].
fn searched() -> Core {
    let mut core = measured();
    let job = core.duplicates_start().duplicates.unwrap();
    core.on_duplicates(job.token, DupNews::Done(outcome()));
    core
}

#[test]
fn the_search_starts_from_the_measured_tree() {
    let mut core = listed(r"D:\x", vec![dir("a")]);
    assert!(
        core.duplicates_start().duplicates.is_none(),
        "no measure, no search"
    );
    let token = core.disk_usage_toggle().disk_usage.unwrap().token;
    assert!(
        core.duplicates_start().duplicates.is_none(),
        "the measure must be done first"
    );
    let t = tree(Path::new(r"D:\x"));
    core.on_disk_usage(
        token,
        UsageNews::Done {
            tree: t.clone(),
            gone: false,
        },
    );
    let fx = core.duplicates_start();
    let job = fx.duplicates.expect("a search is asked for");
    assert!(
        Arc::ptr_eq(&job.tree, &t),
        "the same tree: nothing walked again"
    );
    assert_eq!(job.under, 0, "the folder measured");
    assert_eq!(job.min, DEFAULT_MIN);
    assert!(fx.disk_usage.is_none(), "no new measure");
    let v = core.duplicates_view().unwrap();
    assert!(v.running);
    assert_eq!(v.min_text, "1\u{a0}Mo");
}

#[test]
fn the_minimum_size_goes_with_the_next_search() {
    let mut core = measured();
    core.duplicates_set_min(10 * 1024 * 1024);
    let job = core.duplicates_start().duplicates.unwrap();
    assert_eq!(job.min, 10 * 1024 * 1024);
    core.on_duplicates(job.token, DupNews::Done(DupOutcome::default()));
    let v = core.duplicates_view().unwrap();
    assert_eq!(
        v.none_text,
        "Aucun doublon de 10\u{a0}Mo ou plus dans D:\\x"
    );
    assert!(v.groups.is_empty());
}

#[test]
fn news_of_another_search_are_dropped() {
    let mut core = measured();
    let first = core.duplicates_start().duplicates.unwrap().token;
    let fx = core.duplicates_start();
    assert_eq!(
        fx.stop_duplicates,
        Some(first),
        "a new search stops the old"
    );
    let second = fx.duplicates.unwrap().token;
    core.on_duplicates(first, DupNews::Done(outcome()));
    assert!(core.duplicates_view().unwrap().running);
    core.on_duplicates(
        second,
        DupNews::Progress {
            done: 1_288_490_189,
            total: 9_019_431_322,
        },
    );
    assert_eq!(
        core.duplicates_view().unwrap().reading_text,
        "Lecture… 1,2\u{a0}Go sur 8,4\u{a0}Go"
    );
    assert_eq!(core.duplicates_stop().stop_duplicates, Some(second));
}

#[test]
fn closing_the_measure_stops_the_search() {
    let mut core = measured();
    let token = core.duplicates_start().duplicates.unwrap().token;
    let fx = core.disk_usage_toggle();
    assert_eq!(fx.stop_duplicates, Some(token));
    assert!(core.duplicates_view().is_none());
}

#[test]
fn the_view_says_the_groups_as_the_mockup() {
    let core = searched();
    let v = core.duplicates_view().unwrap();
    assert!(!v.running);
    assert_eq!(v.groups.len(), 2);
    assert_eq!(
        v.groups[0].title,
        "3 exemplaires de IMG_2041.jpg, 3,8\u{a0}Mo chacun · 7,6\u{a0}Mo à gagner"
    );
    assert_eq!(v.summary, "2 groupes · 10,5\u{a0}Mo à gagner");
    assert_eq!(v.skipped_text, "3 fichiers illisibles : sautés.");
    assert_eq!(v.footer, "Espace marque un exemplaire.");
    assert!(v.none_text.is_empty());
}

#[test]
fn a_protected_copy_cannot_be_marked() {
    let mut core = searched();
    core.duplicates_toggle(0, 0);
    let v = core.duplicates_view().unwrap();
    assert_eq!(v.say, "Fichier de Windows ou d’un programme : à laisser.");
    assert_eq!(v.marked, 0);
    // nor by « Marquer tous sauf le plus récent », though it is the newest copy here
    core.duplicates_mark_all_but(KeepCopy::Newest);
    assert!(
        !marked_paths(&core).contains(&p(r"C:\Windows\Web\IMG_2041.jpg")),
        "{:?}",
        marked_paths(&core)
    );
}

#[test]
fn every_copy_of_a_group_cannot_be_marked() {
    let mut core = searched();
    core.duplicates_toggle(1, 0);
    assert_eq!(core.duplicates_view().unwrap().marked, 1);
    core.duplicates_toggle(1, 1);
    let v = core.duplicates_view().unwrap();
    assert_eq!(v.say, "Gardez au moins un exemplaire de clip.mp4.");
    assert_eq!(v.marked, 1, "the last copy stays unmarked");
    assert_eq!(
        v.footer,
        "1 exemplaire marqué · 2,9\u{a0}Mo · F8 les envoie à la corbeille"
    );
    // a protected copy counts as kept: both others may go
    core.duplicates_toggle(0, 1);
    core.duplicates_toggle(0, 2);
    let v = core.duplicates_view().unwrap();
    assert_eq!(v.marked, 3);
    assert!(v.say.is_empty());
    // Space again unmarks
    core.duplicates_toggle(1, 0);
    assert_eq!(core.duplicates_view().unwrap().marked, 2);
}

#[test]
fn mark_all_but_the_oldest_or_the_newest() {
    let mut core = searched();
    core.duplicates_mark_all_but(KeepCopy::Oldest);
    assert_eq!(
        marked_paths(&core),
        vec![p(r"D:\x\b\IMG_2041.jpg"), p(r"D:\x\a\clip.mp4")]
    );
    core.duplicates_mark_all_but(KeepCopy::Newest);
    assert_eq!(
        marked_paths(&core),
        vec![
            p(r"D:\x\a\IMG_2041.jpg"),
            p(r"D:\x\b\IMG_2041.jpg"),
            p(r"D:\x\c\clip.mp4")
        ]
    );
}

/// A measure with its search done on one group of `files`.
fn searched_with(files: Vec<Dup>) -> Core {
    let mut core = measured();
    let job = core.duplicates_start().duplicates.unwrap();
    let groups = vec![Group {
        size: 4_000_000,
        files,
    }];
    core.on_duplicates(
        job.token,
        DupNews::Done(DupOutcome {
            groups,
            skipped: 0,
            cancelled: false,
        }),
    );
    core
}

#[test]
fn the_same_date_keeps_the_first_by_path_both_ways() {
    let same = || {
        searched_with(vec![
            copy(r"D:\x\a\IMG_2041.jpg", 100, false),
            copy(r"D:\x\b\IMG_2041.jpg", 100, false),
            copy(r"D:\x\c\IMG_2041.jpg", 100, false),
        ])
    };
    let rest = vec![p(r"D:\x\b\IMG_2041.jpg"), p(r"D:\x\c\IMG_2041.jpg")];
    let mut core = same();
    core.duplicates_mark_all_but(KeepCopy::Oldest);
    assert_eq!(marked_paths(&core), rest, "sauf le plus ancien");
    let mut core = same();
    core.duplicates_mark_all_but(KeepCopy::Newest);
    assert_eq!(marked_paths(&core), rest, "sauf le plus récent");
}

#[test]
fn a_copy_with_other_names_frees_nothing_in_the_footer() {
    let mut linked = copy(r"D:\x\b\IMG_2041.jpg", 200, false);
    linked.links = vec![p(r"D:\x\b\IMG_2041 lien.jpg")];
    let mut core = searched_with(vec![
        copy(r"D:\x\a\IMG_2041.jpg", 100, false),
        linked,
        copy(r"D:\x\c\IMG_2041.jpg", 300, false),
    ]);
    core.duplicates_toggle(0, 1);
    let v = core.duplicates_view().unwrap();
    assert_eq!(v.marked, 1);
    assert_eq!(v.marked_bytes, 0, "its file stays under its other name");
    core.duplicates_toggle(0, 2);
    let v = core.duplicates_view().unwrap();
    assert_eq!((v.marked, v.marked_bytes), (2, 4_000_000));
}

#[test]
fn f8_sends_the_marks_to_the_bin_and_ctrl_z_brings_them_back() {
    let mut core = searched();
    assert!(
        core.duplicates_recycle().bin_checks.is_empty(),
        "nothing marked: nothing"
    );
    core.duplicates_toggle(1, 1);
    let fx = core.duplicates_recycle();
    assert_eq!(
        fx.bin_checks.len(),
        1,
        "the usual Delete window asks the bin"
    );
    let job = core
        .dialog_submit("", OnConflict::Ask, false, core.dialog_shown())
        .ops
        .remove(0);
    match &job.work {
        Work::Recycle { sources } => {
            assert_eq!(sources.len(), 1);
            assert_eq!(sources[0].path, p(r"D:\x\c\clip.mp4"));
            assert!(!sources[0].is_dir);
        }
        w => panic!("to the bin, not {w:?}"),
    }
    core.on_op_done(
        job.id,
        Outcome {
            done: vec![Done::Binned {
                from: p(r"D:\x\c\clip.mp4"),
                bin: p(r"D:\$R1.mp4"),
            }],
            ..Outcome::default()
        },
    );
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    assert_eq!(
        undo.work,
        Work::Steps(vec![Step::Restore {
            bin: p(r"D:\$R1.mp4"),
            to: p(r"D:\x\c\clip.mp4"),
        }])
    );
}

#[test]
fn nothing_is_shown_to_the_front_yet() {
    let mut core = searched();
    core.duplicates_toggle(1, 0);
    let json = serde_json::to_string(&core.snapshot()).unwrap();
    for word in [
        "\"duplicates\"",
        "doublon",
        "exemplaire",
        "IMG_2041",
        "clip.mp4",
    ] {
        assert!(
            !json.to_lowercase().contains(&word.to_lowercase()),
            "the snapshot says {word}"
        );
    }
    for a in crate::keymap::all_actions() {
        let name = format!("{a:?}").to_lowercase();
        assert!(!name.contains("dup") || name == "duplicate", "{name}");
    }
    // the measure's keys: Space and F8 there do nothing, as before
    act(&mut core, Action::OtherPane);
    assert!(core.snapshot().disk_usage.unwrap().keys);
    let fx = act(&mut core, Action::Delete);
    assert!(fx.bin_checks.is_empty() && fx.ops.is_empty());
    act(&mut core, Action::Mark);
    assert_eq!(core.duplicates_view().unwrap().marked, 1);
    assert_eq!(core.dialog_shown(), 0, "no Delete window");
}
