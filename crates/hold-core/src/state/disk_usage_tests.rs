//! Utilisation du disque in the state (lot 8, PR 7): opening, the walk's news, the view, the
//! navigation inside the measured folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::tests::{dir, file, listed, tab_view};
use super::*;

use crate::disk_tree::{Chunk, DiskTree, Listed, TopEntry, Uncounted, UsageNews, UsageProgress};
use crate::keymap::{Action, KeyPress, match_key};
use crate::snapshot::DiskUsageView;

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn view(core: &Core) -> DiskUsageView {
    core.snapshot().disk_usage.expect("the measure is open")
}

fn listed_folder(name: &str, size: u64, dir: bool) -> Listed {
    Listed {
        name: name.into(),
        size,
        dir,
    }
}

/// `root`: a/ (c.txt 5, d.txt 7) and b.txt 10.
fn tree(root: &Path) -> Arc<DiskTree> {
    let chunks = vec![
        Chunk::new(
            1,
            0,
            &[
                listed_folder("a", 0, true),
                listed_folder("b.txt", 10, false),
            ],
        ),
        Chunk::new(
            3,
            1,
            &[
                listed_folder("c.txt", 5, false),
                listed_folder("d.txt", 7, false),
            ],
        ),
    ];
    Arc::new(DiskTree::assemble(
        root,
        5,
        chunks,
        Uncounted::default(),
        false,
    ))
}

/// A state on D:\x (a/, b.txt) with the measure open on D:\x, its job's token.
fn opened() -> (Core, u64) {
    let mut core = listed(r"D:\x", vec![dir("a"), file("b.txt", 10)]);
    let fx = core.disk_usage_toggle();
    let job = fx.disk_usage.expect("a walk is asked for");
    assert_eq!(
        job.root,
        PathBuf::from(r"D:\x"),
        "on `..`: the folder itself"
    );
    (core, job.token)
}

fn finished(core: &mut Core, token: u64) {
    let tree = tree(Path::new(r"D:\x"));
    core.on_disk_usage(token, UsageNews::Done { tree, gone: false });
}

fn row_names(v: &DiskUsageView) -> Vec<&str> {
    v.rows.iter().map(|r| r.name.as_str()).collect()
}

#[test]
fn on_a_folder_the_measure_is_of_that_folder() {
    let mut core = listed(r"D:\x", vec![dir("a"), file("b.txt", 10)]);
    act(&mut core, Action::Down);
    let fx = core.disk_usage_toggle();
    assert_eq!(
        fx.disk_usage.unwrap().root,
        PathBuf::from(r"D:\x").join("a")
    );
}

#[test]
fn on_a_file_the_measure_is_of_the_folder_shown() {
    let mut core = listed(r"D:\x", vec![dir("a"), file("b.txt", 10)]);
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    let fx = core.disk_usage_toggle();
    assert_eq!(fx.disk_usage.unwrap().root, PathBuf::from(r"D:\x"));
}

#[test]
fn on_a_root_s_row_the_measure_is_of_the_whole_drive_or_share() {
    for root in [r"D:\", r"\\nas\partage"] {
        // only folders: no file to put the cursor on
        let mut core = listed(root, vec![dir("a"), dir("b")]);
        act(&mut core, Action::First);
        let fx = core.disk_usage_toggle();
        assert_eq!(fx.disk_usage.unwrap().root, PathBuf::from(root));
    }
}

#[test]
fn the_folders_own_entries_show_while_it_is_walked() {
    let (mut core, token) = opened();
    assert!(view(&core).running);
    let top = vec![
        TopEntry {
            name: "a".into(),
            size: 3,
            files: 1,
            dir: true,
            done: false,
        },
        TopEntry {
            name: "b.txt".into(),
            size: 10,
            files: 1,
            dir: false,
            done: true,
        },
    ];
    core.on_disk_usage(
        token,
        UsageNews::Progress(UsageProgress {
            files: 2,
            uncounted: Uncounted::default(),
            top,
        }),
    );
    let v = view(&core);
    assert!(v.running);
    assert_eq!(v.files_so_far, 2);
    assert_eq!(row_names(&v), ["b.txt", "a"], "the biggest first");
    assert_eq!(v.cells.len(), 2);
}

#[test]
fn news_of_another_measure_are_dropped() {
    let (mut core, token) = opened();
    finished(&mut core, token + 1);
    assert!(view(&core).running);
}

#[test]
fn the_finished_tree_shows_totals_rows_and_map() {
    let (mut core, token) = opened();
    finished(&mut core, token);
    let v = view(&core);
    assert!(!v.running);
    assert_eq!((v.total, v.files, v.folders), (22, 3, 1));
    assert_eq!(row_names(&v), ["a", "b.txt"]);
    assert!((v.rows[0].share - 12.0 / 22.0).abs() < 1e-6);
    assert_eq!(v.rows[0].files, 2);
    assert!(v.rows[0].dir && !v.rows[1].dir);
    // the map covers 0..1 both ways, one cell a row
    let area: f32 = v.cells.iter().map(|c| c.w * c.h).sum();
    assert!((area - 1.0).abs() < 1e-3, "{area}");
    assert!(!v.can_go_up);
}

#[test]
fn enter_goes_into_a_folder_and_up_never_past_the_measured_one() {
    let (mut core, token) = opened();
    finished(&mut core, token);
    core.disk_usage_enter(0);
    let v = view(&core);
    assert_eq!(v.path, PathBuf::from(r"D:\x").join("a").to_string_lossy());
    assert_eq!(row_names(&v), ["d.txt", "c.txt"]);
    assert!(v.can_go_up);
    core.disk_usage_enter(0);
    assert_eq!(
        row_names(&view(&core)),
        ["d.txt", "c.txt"],
        "a file: nothing"
    );
    core.disk_usage_up();
    assert_eq!(row_names(&view(&core)), ["a", "b.txt"]);
    core.disk_usage_up();
    assert_eq!(view(&core).path, r"D:\x", "never above");
}

#[test]
fn stop_asks_the_walk_to_stop() {
    let (mut core, token) = opened();
    let fx = core.disk_usage_stop();
    assert_eq!(fx.stop_disk_usage, Some(token));
}

#[test]
fn closing_stops_a_walk_and_frees_the_tree() {
    let (mut core, token) = opened();
    let fx = core.disk_usage_toggle();
    assert_eq!(fx.stop_disk_usage, Some(token));
    assert!(core.snapshot().disk_usage.is_none());
    finished(&mut core, token);
    assert!(
        core.snapshot().disk_usage.is_none(),
        "a late Done reopens nothing"
    );
}

#[test]
fn the_measure_and_the_quick_view_take_turns() {
    let (mut core, _) = opened();
    act(&mut core, Action::QuickView);
    assert!(core.snapshot().disk_usage.is_none());
    assert!(core.snapshot().preview.is_some());
    core.disk_usage_toggle();
    assert!(core.snapshot().disk_usage.is_some());
    assert!(core.snapshot().preview.is_none());
}

#[test]
fn unreadable_online_only_and_gone_are_said() {
    let (mut core, token) = opened();
    let chunks = vec![Chunk::new(1, 0, &[listed_folder("b.txt", 10, false)])];
    let u = Uncounted {
        unreadable: 3,
        online_only: 2,
    };
    let tree = Arc::new(DiskTree::assemble(Path::new(r"D:\x"), 2, chunks, u, true));
    core.on_disk_usage(token, UsageNews::Done { tree, gone: true });
    let v = view(&core);
    assert_eq!((v.unreadable, v.online_only), (3, 2));
    assert!(v.stopped && v.gone);
}

#[test]
fn ctrl_shift_u_is_the_measures_key() {
    assert!(Action::DiskUsage.is_coded());
    let core = listed(r"D:\x", vec![dir("a"), file("b.txt", 10)]);
    let keymap = core.snapshot().keymap;
    let ctrl_shift_u = KeyPress {
        key: "U".into(),
        code: "KeyU".into(),
        ctrl: true,
        shift: true,
        ..KeyPress::default()
    };
    assert_eq!(match_key(&keymap, &ctrl_shift_u), Some(Action::DiskUsage));
}

#[test]
fn ctrl_shift_u_opens_and_closes() {
    let mut core = listed(r"D:\x", vec![dir("a"), file("b.txt", 10)]);
    let fx = act(&mut core, Action::DiskUsage);
    assert!(fx.disk_usage.is_some());
    assert!(core.snapshot().disk_usage.is_some());
    let fx = act(&mut core, Action::DiskUsage);
    assert!(fx.stop_disk_usage.is_some());
    assert!(core.snapshot().disk_usage.is_none());
}

/// Decision 70: Tab, as Total Commander's to the other pane, puts the keyboard in the measure,
/// which stands in that pane's place; Tab gives it back.
#[test]
fn tab_gives_the_keyboard_to_the_measure_and_back() {
    let (mut core, token) = opened();
    finished(&mut core, token);
    let pane = core.snapshot().active_pane;
    assert!(!view(&core).keys);
    act(&mut core, Action::OtherPane);
    assert!(view(&core).keys);
    assert_eq!(
        core.snapshot().active_pane,
        pane,
        "no other pane: the measure"
    );
    act(&mut core, Action::Down);
    assert_eq!(view(&core).cursor, 1);
    assert_eq!(tab_view(&core).cursor, 0, "the list does not move");
    act(&mut core, Action::Up);
    assert_eq!(view(&core).cursor, 0);
    act(&mut core, Action::Last);
    assert_eq!(view(&core).cursor, 1);
    act(&mut core, Action::OtherPane);
    assert!(!view(&core).keys);
    act(&mut core, Action::Down);
    assert_eq!(tab_view(&core).cursor, 1, "the list has its keys back");
    assert_eq!(view(&core).cursor, 1);
}

#[test]
fn enter_and_backspace_walk_the_measure() {
    let (mut core, token) = opened();
    finished(&mut core, token);
    act(&mut core, Action::OtherPane);
    act(&mut core, Action::Open);
    assert_eq!(
        view(&core).path,
        PathBuf::from(r"D:\x").join("a").to_string_lossy()
    );
    act(&mut core, Action::Down);
    act(&mut core, Action::Parent);
    let v = view(&core);
    assert_eq!(v.path, r"D:\x");
    assert_eq!(v.cursor, 0, "on the folder left");
    act(&mut core, Action::Parent);
    assert_eq!(view(&core).path, r"D:\x", "never above");
    assert_eq!(tab_view(&core).path, r"D:\x", "the list stays");
}

#[test]
fn escape_closes_the_measure_only_when_it_has_the_keyboard() {
    let (mut core, token) = opened();
    act(&mut core, Action::SearchStop);
    assert!(core.snapshot().disk_usage.is_some(), "the list keeps Échap");
    act(&mut core, Action::OtherPane);
    let fx = act(&mut core, Action::SearchStop);
    assert_eq!(fx.stop_disk_usage, Some(token));
    assert!(core.snapshot().disk_usage.is_none());
}

#[test]
fn ctrl_shift_u_closes_with_the_keyboard_in_the_measure() {
    let (mut core, _) = opened();
    act(&mut core, Action::OtherPane);
    act(&mut core, Action::DiskUsage);
    assert!(core.snapshot().disk_usage.is_none());
    act(&mut core, Action::Down);
    assert_eq!(
        tab_view(&core).cursor,
        1,
        "the keyboard is the list's again"
    );
}

#[test]
fn the_files_keys_do_nothing_with_the_keyboard_in_the_measure() {
    let mut core = listed(r"D:\x", vec![dir("a"), file("b.txt", 10)]);
    act(&mut core, Action::Last);
    core.disk_usage_toggle();
    act(&mut core, Action::OtherPane);
    act(&mut core, Action::Delete);
    assert!(core.snapshot().dialog.is_none(), "nothing is deleted");
    act(&mut core, Action::NewFolder);
    assert!(core.snapshot().dialog.is_none());
    assert!(core.snapshot().disk_usage.is_some());
}

#[test]
fn a_pane_shown_in_its_place_closes_the_measure_and_stops_the_walk() {
    let (mut core, token) = opened();
    let fx = act(&mut core, Action::OpenRight);
    assert!(core.snapshot().disk_usage.is_none());
    assert_eq!(fx.stop_disk_usage, Some(token));
}

/// Decision 15: the measure stands in the inactive pane's place like the quick view, so Ctrl U
/// swaps nothing and shows no second pane under it (review-qa m2).
#[test]
fn ctrl_u_swaps_nothing_while_the_measure_is_open() {
    let (mut core, token) = opened();
    let before = core.snapshot();
    let fx = act(&mut core, Action::SwapPanes);
    assert!(fx.list.is_empty(), "no pane is listed under the measure");
    assert_eq!(fx.stop_disk_usage, None);
    assert_eq!(core.shown(), 1, "the measure's place stays the measure's");
    let after = core.snapshot();
    assert_eq!(after.active_pane, before.active_pane);
    assert_eq!(after.panes, before.panes, "the panes are not swapped");
    assert!(view(&core).running, "the measure stays open, its walk too");
    let fx = core.disk_usage_toggle();
    assert_eq!(fx.stop_disk_usage, Some(token), "the same walk");
}

#[test]
fn no_measure_in_an_archive_nor_in_results() {
    let mut core = super::archive_tests::entered();
    let fx = core.disk_usage_toggle();
    assert!(fx.disk_usage.is_none(), "in an archive");
    assert!(core.snapshot().disk_usage.is_none());
    assert_eq!(tab_view(&core).alert.unwrap().text(), NO_DISK_USAGE);

    let mut core = super::results_tests::results_open();
    let fx = core.disk_usage_toggle();
    assert!(fx.disk_usage.is_none(), "in results");
    assert!(core.snapshot().disk_usage.is_none());
    assert_eq!(tab_view(&core).alert.unwrap().text(), NO_DISK_USAGE);
}

#[test]
fn many_small_entries_end_in_one_cell() {
    let (mut core, token) = opened();
    let mut entries = vec![listed_folder("big", 1_000_000, false)];
    entries.extend((0..50).map(|i| listed_folder(&format!("f{i}"), 10, false)));
    let n = entries.len();
    let chunks = vec![Chunk::new(1, 0, &entries)];
    let tree = Arc::new(DiskTree::assemble(
        Path::new(r"D:\x"),
        n + 1,
        chunks,
        Uncounted::default(),
        false,
    ));
    core.on_disk_usage(token, UsageNews::Done { tree, gone: false });
    let v = view(&core);
    assert_eq!(v.rows.len(), 51, "the list shows them all");
    assert_eq!(v.cells.len(), 2, "big, and one cell for the 50 others");
    assert_eq!(v.cells[1].rest, 50);
    assert_eq!(v.cells[1].row, None);
}
