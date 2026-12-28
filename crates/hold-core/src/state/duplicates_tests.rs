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
fn the_snapshot_says_duplicates_only_once_a_search_is_started() {
    let mut core = measured();
    let json = serde_json::to_value(core.snapshot()).unwrap();
    assert_eq!(
        json["duplicates"],
        serde_json::Value::Null,
        "no search: null"
    );
    let job = core.duplicates_start().duplicates.unwrap();
    core.on_duplicates(job.token, DupNews::Done(outcome()));
    let json = serde_json::to_value(core.snapshot()).unwrap();
    assert_eq!(json["duplicates"]["groups"][0]["name"], "IMG_2041.jpg");
    assert_eq!(json["duplicates"]["cursor"], serde_json::json!([0, 0]));
}

// PR 21: the commands, the cursor and the keys of the list.

#[test]
fn the_minimum_size_is_read_from_the_text_typed() {
    use crate::state::duplicates::parse_min;
    let mib = 1_048_576;
    for (text, bytes) in [
        ("1 Mo", mib),
        ("500 Ko", 500 * 1024),
        ("1,5 Go", 3 * 512 * mib),
        ("1.5 go", 3 * 512 * mib),
        ("2", 2 * mib),
        ("  10\u{a0}mo ", 10 * mib),
        ("700ko", 700 * 1024),
        ("4096 o", 4096),
        ("1 To", 1024 * 1024 * mib),
        ("3 MB", 3 * mib),
    ] {
        assert_eq!(parse_min(text), Some(bytes), "{text:?}");
    }
    for text in [
        "",
        "Mo",
        "abc",
        "-1 Mo",
        "1,5,2 Mo",
        "1 Mio de plus",
        "99999999999 To",
    ] {
        assert_eq!(parse_min(text), None, "{text:?}");
    }
}

#[test]
fn a_minimum_typed_starts_the_search_again_and_a_bad_one_is_refused() {
    let mut core = searched();
    let fx = core.duplicates_set_min_text("500 Ko");
    let job = fx.duplicates.expect("the list shown: searched again");
    assert_eq!(job.min, 500 * 1024);
    let v = core.duplicates_view().unwrap();
    assert!(v.running);
    assert_eq!(v.min_text, "500\u{a0}Ko");
    let fx = core.duplicates_set_min_text("beaucoup");
    assert!(fx.duplicates.is_none() && fx.stop_duplicates.is_none());
    let v = core.duplicates_view().unwrap();
    assert_eq!(v.min, 500 * 1024, "unchanged");
    assert_eq!(v.say, MIN_UNREADABLE);
    // no search yet: kept for the first one
    let mut core = measured();
    let fx = core.duplicates_set_min_text("2 Mo");
    assert!(fx.duplicates.is_none());
    assert!(core.duplicates_view().is_none());
    assert_eq!(
        core.duplicates_start().duplicates.unwrap().min,
        2 * 1_048_576
    );
}

#[test]
fn closing_the_list_stops_the_reading_and_goes_back_to_the_map() {
    let mut core = measured();
    let token = core.duplicates_start().duplicates.unwrap().token;
    let running = core
        .duplicates_set_min_text("3 Mo")
        .duplicates
        .expect("searched again")
        .token;
    assert_ne!(running, token);
    let fx = core.duplicates_close();
    assert_eq!(fx.stop_duplicates, Some(running), "the reading is stopped");
    assert!(core.duplicates_view().is_none(), "back to the map");
    assert!(core.snapshot().disk_usage.is_some(), "the measure stays");
    assert_eq!(
        core.duplicates_start().duplicates.unwrap().min,
        3 * 1_048_576,
        "the minimum stays"
    );
    let mut core = searched();
    assert!(
        core.duplicates_close().stop_duplicates.is_none(),
        "done: nothing to stop"
    );
    assert!(core.snapshot().duplicates.is_none());
}

/// The measure has the keyboard (Tab).
fn keyed() -> Core {
    let mut core = searched();
    act(&mut core, Action::OtherPane);
    assert!(core.snapshot().disk_usage.unwrap().keys);
    core
}

fn cursor(core: &Core) -> (u32, u32) {
    core.duplicates_view().unwrap().cursor
}

#[test]
fn the_arrows_go_from_copy_to_copy_through_the_groups() {
    let mut core = keyed();
    act(&mut core, Action::Up);
    assert_eq!(cursor(&core), (0, 0), "stays at the first");
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    assert_eq!(cursor(&core), (0, 2));
    act(&mut core, Action::Down);
    assert_eq!(cursor(&core), (1, 0), "into the next group");
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    assert_eq!(cursor(&core), (1, 1), "stays at the last");
    act(&mut core, Action::Up);
    assert_eq!(cursor(&core), (1, 0));
    act(&mut core, Action::Up);
    assert_eq!(cursor(&core), (0, 2), "back into the group above");
    act(&mut core, Action::First);
    assert_eq!(cursor(&core), (0, 0));
    act(&mut core, Action::Last);
    assert_eq!(cursor(&core), (1, 1));
    act(&mut core, Action::PageUp);
    assert_eq!(cursor(&core), (0, 0));
    assert_eq!(
        core.snapshot().disk_usage.unwrap().cursor,
        0,
        "the measure's cursor does not move"
    );
}

#[test]
fn space_marks_the_copy_under_the_cursor_and_f8_sends_the_marks() {
    let mut core = keyed();
    act(&mut core, Action::Mark);
    assert_eq!(
        core.duplicates_view().unwrap().say,
        PROTECTED_TEXT,
        "C:\\Windows: refused"
    );
    act(&mut core, Action::Down);
    act(&mut core, Action::Mark);
    assert_eq!(marked_paths(&core), vec![p(r"D:\x\a\IMG_2041.jpg")]);
    act(&mut core, Action::Mark);
    assert!(marked_paths(&core).is_empty(), "Space again unmarks");
    act(&mut core, Action::Mark);
    let fx = act(&mut core, Action::Delete);
    assert_eq!(fx.bin_checks.len(), 1, "the usual Delete window");
    assert!(core.snapshot().dialog.is_some());
}

#[test]
fn escape_closes_the_list_then_the_measure() {
    let mut core = keyed();
    act(&mut core, Action::SearchStop);
    assert!(core.snapshot().duplicates.is_none(), "the list is closed");
    assert!(core.snapshot().disk_usage.is_some(), "the map is back");
    act(&mut core, Action::SearchStop);
    assert!(core.snapshot().disk_usage.is_none(), "then the measure");
    // Ctrl Maj U closes the measure at once
    let mut core = keyed();
    act(&mut core, Action::DiskUsage);
    assert!(core.snapshot().disk_usage.is_none());
}

#[test]
fn without_the_list_space_and_f8_do_nothing_in_the_measure() {
    let mut core = measured();
    act(&mut core, Action::OtherPane);
    let fx = act(&mut core, Action::Delete);
    assert!(fx.bin_checks.is_empty() && fx.ops.is_empty());
    act(&mut core, Action::Mark);
    assert!(core.snapshot().dialog.is_none(), "no Delete window");
    assert!(core.snapshot().duplicates.is_none());
}

#[test]
fn find_duplicates_is_unmasked_with_the_front() {
    // (decision 201: PR 21's front took the line out of `Action::is_coded`)
    assert!(Action::FindDuplicates.is_coded());
    let mut core = measured();
    act(&mut core, Action::FindDuplicates);
    assert!(core.snapshot().duplicates.is_some());
}

#[test]
fn a_copy_opens_its_folder_and_the_marks_stay_a_protected_one_too() {
    let mut core = searched();
    core.duplicates_toggle(0, 1);
    for (copy, path) in [
        (0, r"C:\Windows\Web\IMG_2041.jpg"),
        (2, r"D:\x\b\IMG_2041.jpg"),
    ] {
        let item = UsageItem::Copy { group: 0, copy };
        let job = core.disk_usage_open(item, false).usage_there.unwrap();
        assert_eq!(job.path, p(path));
        let fx = core.on_usage_there(job.check, true);
        assert_eq!(fx.list[0].dir, crate::path::parent(&p(path)).unwrap());
        let d = core.snapshot().duplicates.expect("the list stays open");
        assert_eq!((d.marked, d.cursor), (1, (0, copy)));
    }
    // Ctrl ↑, on the copy under the cursor
    act(&mut core, Action::OtherPane);
    let job = act(&mut core, Action::TabOpenUnderCursor)
        .usage_there
        .unwrap();
    assert_eq!(job.path, p(r"D:\x\b\IMG_2041.jpg"));
}
