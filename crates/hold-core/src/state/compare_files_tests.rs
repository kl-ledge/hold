//! « Comparer deux fichiers » in the state (lot 8, PR 34): opening it, the engine's reading
//! played by hand, the differences, « Ignorer les espaces », the verdicts and the slices.

use std::path::PathBuf;

use super::compare_files::{NOT_TEXT, ONLY_DISK_FILES, SAME_BYTES, TOO_BIG};
use super::tests::{dir, file, tab_view};
use super::*;
use crate::compare_files::RowKind;
use crate::entry::Entry;
use crate::keymap::Action;
use crate::settings::{PaneSession, Session, Settings, TabSession};

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn pane(path: &str) -> PaneSession {
    PaneSession {
        tabs: vec![TabSession {
            path: path.into(),
            sort: Default::default(),
            view: Default::default(),
            locked: false,
        }],
        active: 0,
    }
}

/// Two panes listed: `D:\a` with `left`, `E:\b` with `right`.
fn two_listed(left: Vec<Entry>, right: Vec<Entry>) -> Core {
    let settings = Settings {
        session: Session {
            panes: vec![pane(r"D:\a"), pane(r"E:\b")],
            active_pane: 0,
            split: true,
        },
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\a"), Env::plain());
    let fx = core.start();
    let mut sides = [Some(left), Some(right)];
    for job in &fx.list {
        let p = (0..2)
            .find(|&p| core.panes[p].tabs[0].id == job.tab)
            .expect("a pane's listing");
        let entries = sides[p].take().expect("one listing per pane");
        super::tests::Feed::new(job.clone()).batch(&mut core, entries, true);
    }
    core
}

fn alert(core: &Core) -> Option<String> {
    tab_view(core).alert.map(|a| a.text())
}

fn view(core: &Core) -> CompareFilesView {
    core.snapshot().compare_files.expect("the screen is open")
}

fn facts(size: u64) -> FileFacts {
    FileFacts {
        size,
        modified_ms: 1_766_244_780_000,
        read_only: false,
    }
}

fn both(left: &str, right: &str) -> FilesRead {
    FilesRead::Both {
        left: (facts(left.len() as u64), left.as_bytes().to_vec()),
        right: (facts(right.len() as u64), right.as_bytes().to_vec()),
    }
}

/// The screen on `a.txt` (left pane) and `b.txt` (right pane), the cursor on each.
fn opened() -> (Core, CompareFilesJob) {
    let mut core = two_listed(vec![file("a.txt", 9)], vec![file("b.txt", 9)]);
    for p in 0..2 {
        core.active_pane = p;
        act(&mut core, Action::Down);
    }
    core.active_pane = 0;
    let job = act(&mut core, Action::CompareFiles)
        .compare_files
        .expect("the files to read");
    (core, job)
}

#[test]
fn the_cursor_of_each_pane_or_two_marked_files() {
    let (core, job) = opened();
    assert_eq!(job.left, PathBuf::from(r"D:\a\a.txt"));
    assert_eq!(job.right, PathBuf::from(r"E:\b\b.txt"));
    let v = view(&core);
    assert_eq!(v.state, CompareFilesState::Reading);
    assert_eq!(v.title, "Comparer les fichiers : a.txt et b.txt");
    assert_eq!(
        (v.left.path.as_str(), v.left.size.as_str()),
        (r"D:\a\a.txt", "")
    );
    assert!(!v.from_compare);
    // two marked in the active pane
    let mut core = two_listed(vec![file("x.txt", 1), file("y.txt", 1)], vec![]);
    act(&mut core, Action::MarkAll);
    let job = act(&mut core, Action::CompareFiles).compare_files.unwrap();
    assert_eq!(
        (job.left, job.right),
        (PathBuf::from(r"D:\a\x.txt"), PathBuf::from(r"D:\a\y.txt"))
    );
}

#[test]
fn a_folder_or_nothing_under_a_cursor_is_refused() {
    // `..` under the right cursor
    let mut core = two_listed(vec![file("a.txt", 1)], vec![file("b.txt", 1)]);
    act(&mut core, Action::Down);
    assert_eq!(act(&mut core, Action::CompareFiles).compare_files, None);
    assert!(
        alert(&core)
            .unwrap()
            .starts_with("Comparer deux fichiers : marquez-en deux")
    );
    assert!(core.snapshot().compare_files.is_none());
    // a folder
    let mut core = two_listed(vec![dir("dossier")], vec![file("b.txt", 1)]);
    for p in 0..2 {
        core.active_pane = p;
        act(&mut core, Action::Down);
    }
    core.active_pane = 0;
    assert_eq!(act(&mut core, Action::CompareFiles).compare_files, None);
    assert!(
        alert(&core)
            .unwrap()
            .starts_with(ONLY_DISK_FILES.trim_end_matches('.'))
    );
}

#[test]
fn two_texts_side_by_side_from_the_first_difference() {
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("a\nb\nc\nd\n", "a\nB\nc\nD\ne\n"));
    let v = view(&core);
    assert_eq!(v.state, CompareFilesState::Lines);
    assert_eq!(v.counter.as_deref(), Some("2 différences"));
    assert_eq!(
        (v.current, v.position.as_deref()),
        (Some(0), Some("Différence 1 sur 2"))
    );
    assert_eq!(v.starts, [1, 3]);
    assert_eq!(v.left.written.as_deref(), Some("UTF-8 · LF"));
    assert_eq!(v.left.size, "8\u{a0}o");
    let lines = core.compare_files_lines(v.id, 1, 2).expect("the rows");
    assert_eq!((lines.version, lines.start, lines.total), (v.version, 1, 5));
    assert_eq!(
        lines.rows.iter().map(|r| r.kind).collect::<Vec<_>>(),
        [RowKind::Changed, RowKind::Same]
    );
    assert_eq!(
        core.compare_files_lines(v.id + 1, 0, 9),
        None,
        "another screen"
    );
}

#[test]
fn next_and_previous_stop_at_the_ends() {
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("a\nb\nc\nd\n", "a\nB\nc\nD\n"));
    let id = view(&core).id;
    core.compare_files_prev(id);
    assert_eq!(view(&core).current, Some(0));
    core.compare_files_next(id);
    assert_eq!(view(&core).position.as_deref(), Some("Différence 2 sur 2"));
    let version = view(&core).version;
    core.compare_files_next(id);
    assert_eq!(
        (view(&core).current, view(&core).version),
        (Some(1), version),
        "no loop"
    );
}

#[test]
fn spaces_ignored_are_counted_and_kept() {
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("a b\nc\nd\ne\nf\n", "a  b\nc\nx\ne\nf \n"));
    let id = view(&core).id;
    assert_eq!(view(&core).counter.as_deref(), Some("3 différences"));
    core.compare_files_ignore_spaces(id, true);
    let v = view(&core);
    assert_eq!(
        v.counter.as_deref(),
        Some("1 différence, 2 d'espaces ignorées")
    );
    assert!(v.ignore_spaces);
    // kept for the next opening
    core.compare_files_close(id);
    assert!(core.snapshot().compare_files.is_none());
    act(&mut core, Action::CompareFiles);
    assert!(view(&core).ignore_spaces);
}

#[test]
fn the_verdict_alone() {
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("même\n", "même\n"));
    let v = view(&core);
    assert_eq!(v.state, CompareFilesState::Verdict);
    let verdict = v.verdict.unwrap();
    assert_eq!(
        (verdict.title.as_deref(), verdict.text.as_str()),
        (Some("Identiques"), SAME_BYTES)
    );
    assert_eq!((v.counter, v.current), (None, None));

    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("abc\0", "abd\0"));
    let verdict = view(&core).verdict.unwrap();
    assert_eq!(verdict.title.as_deref(), Some("Différents"));
    assert_eq!(verdict.text, NOT_TEXT);
    assert_eq!(
        verdict.first_difference.as_deref(),
        Some("Premier octet qui diffère : à la position 2")
    );

    let (mut core, job) = opened();
    core.on_compare_files_read(
        job.token,
        FilesRead::TooBig {
            left: facts(20 << 20),
            right: facts(20 << 20),
            first_difference: Some(1042),
        },
    );
    let v = view(&core);
    let verdict = v.verdict.unwrap();
    assert_eq!(verdict.text, TOO_BIG);
    assert_eq!(
        verdict.first_difference.as_deref(),
        Some("Premier octet qui diffère : à la position 1\u{a0}042")
    );
    assert_eq!(v.right.size, "20,0\u{a0}Mo");

    let (mut core, job) = opened();
    let reason = "le fichier est utilisé par un autre programme.".to_string();
    core.on_compare_files_read(job.token, FilesRead::Failed { reason });
    let verdict = view(&core).verdict.unwrap();
    assert_eq!(verdict.title, None);
    assert_eq!(
        verdict.text,
        "Lecture impossible : le fichier est utilisé par un autre programme."
    );
}

#[test]
fn a_late_reading_is_dropped() {
    let (mut core, job) = opened();
    let id = view(&core).id;
    // (closing stops the reading under way: a file of 2 GB is not read to its end for nothing)
    assert!(!core.compare_files_close(id + 1).compare_files_stop);
    assert!(core.compare_files_close(id).compare_files_stop);
    core.on_compare_files_read(job.token, both("a", "b"));
    assert!(core.snapshot().compare_files.is_none());
    // another screen opened since
    act(&mut core, Action::CompareFiles);
    core.on_compare_files_read(job.token, both("a", "b"));
    assert_eq!(view(&core).state, CompareFilesState::Reading);
}
