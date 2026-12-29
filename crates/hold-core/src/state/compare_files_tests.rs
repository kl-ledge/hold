//! « Comparer deux fichiers » in the state (lot 8, PR 34): opening it, the engine's reading
//! played by hand, the differences, « Ignorer les espaces », the verdicts and the slices.

use std::path::PathBuf;

use super::compare_files::{NOT_TEXT, ONLY_FILES, SAME_BYTES, TOO_BIG};
use super::tests::{dir, file, tab_view};
use super::*;
use crate::compare_files::RowKind;
use crate::entry::Entry;
use crate::keymap::{Action, KeyPress, KeyResolve, KeyTry, match_key};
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
            group_by: Default::default(),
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
fn a_key_given_to_it_opens_the_comparison() {
    assert!(Action::CompareFiles.is_coded());
    let mut core = two_listed(vec![file("x.txt", 1), file("y.txt", 1)], vec![]);
    let keys = "Ctrl+Alt+Shift+F2";
    assert!(matches!(
        core.keymap_try(Action::CompareFiles, 0, keys),
        KeyTry::Free { .. }
    ));
    core.keymap_set(Action::CompareFiles, 0, Some(keys.into()), KeyResolve::Take);
    let press = KeyPress {
        key: "F2".into(),
        code: "F2".into(),
        ctrl: true,
        alt: true,
        shift: true,
        ..KeyPress::default()
    };
    let action = match_key(&core.snapshot().keymap, &press).expect("the key's action");
    act(&mut core, Action::MarkAll);
    assert!(act(&mut core, action).compare_files.is_some());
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
            .starts_with(ONLY_FILES.trim_end_matches('.'))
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

/// The text of `side` as the rows show it.
fn side_text(core: &Core, id: u64, left: bool) -> Vec<String> {
    let rows = core
        .compare_files_lines(id, 0, 1_000)
        .expect("the rows")
        .rows;
    (rows.into_iter())
        .filter_map(|r| if left { r.left } else { r.right })
        .map(|h| h.text)
        .collect()
}

#[test]
fn a_block_taken_from_the_other_side_is_undone_and_done_again() {
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("a\nb\nc\nd\n", "a\nx\nc\n"));
    let v = view(&core);
    assert_eq!(v.count, 2);
    // → on the first difference: the right takes `b`
    core.compare_files_take(v.id, 0, FileSide::Right);
    let after = view(&core);
    assert_eq!(after.counter.as_deref(), Some("1 différence"));
    assert!(after.version > v.version);
    assert!(after.right.modified && !after.left.modified);
    assert_eq!(side_text(&core, v.id, false), ["a", "b", "c"]);
    // ← on the one left: the left loses `d`
    core.compare_files_take(v.id, 0, FileSide::Left);
    assert_eq!(view(&core).count, 0);
    assert_eq!(view(&core).current, None);
    assert_eq!(side_text(&core, v.id, true), ["a", "b", "c"]);
    // Ctrl Z twice, then Ctrl Y
    core.compare_files_undo(v.id);
    core.compare_files_undo(v.id);
    let back = view(&core);
    assert_eq!(back.count, 2);
    assert!(!back.left.modified && !back.right.modified);
    core.compare_files_undo(v.id); // (nothing more)
    core.compare_files_redo(v.id);
    assert_eq!(side_text(&core, v.id, false), ["a", "b", "c"]);
    assert!(view(&core).right.modified);
    // a change forgets what was undone
    core.compare_files_edit(v.id, FileSide::Left, "a\nb\nc\nz".into());
    core.compare_files_redo(v.id);
    assert_eq!(side_text(&core, v.id, true), ["a", "b", "c", "z"]);
    assert_eq!(view(&core).count, 1);
}

#[test]
fn typing_a_side_back_to_what_was_read_is_not_a_change() {
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("a\nb\n", "a\nc\n"));
    let id = view(&core).id;
    core.compare_files_edit(id, FileSide::Right, "a\nb".into());
    assert!(view(&core).right.modified);
    assert_eq!(view(&core).count, 0);
    core.compare_files_edit(id, FileSide::Right, "a\nc".into());
    assert!(!view(&core).right.modified);
    assert_eq!(view(&core).count, 1);
}

#[test]
fn a_side_read_only_or_a_verdict_is_not_changed() {
    let (mut core, job) = opened();
    let mut ro = facts(4);
    ro.read_only = true;
    core.on_compare_files_read(
        job.token,
        FilesRead::Both {
            left: (facts(4), b"a\nb\n".to_vec()),
            right: (ro, b"a\nc\n".to_vec()),
        },
    );
    let v = view(&core);
    core.compare_files_take(v.id, 0, FileSide::Right);
    core.compare_files_edit(v.id, FileSide::Right, "a\nb".into());
    assert_eq!(
        view(&core).version,
        v.version,
        "the right is « lecture seule »"
    );
    core.compare_files_take(v.id, 0, FileSide::Left);
    assert_eq!(side_text(&core, v.id, true), ["a", "c"]);
    // a verdict alone: nothing to change
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("a\0", "b\0"));
    let v = view(&core);
    core.compare_files_edit(v.id, FileSide::Left, "x".into());
    assert_eq!(view(&core).version, v.version);
}

/// « Comparer les dossiers » on `D:\a` and `E:\b` with one line, `logo.svg` on both sides, and
/// « Comparer deux fichiers » opened on it and read.
fn from_compare(left: &str, right: &str) -> (Core, u64, u64) {
    use crate::compare::{Facts, Line, Sign};
    let mut core = two_listed(Vec::new(), Vec::new());
    let job = act(&mut core, Action::CompareFolders)
        .compare
        .expect("the comparison");
    let facts = |size| Facts {
        name: "logo.svg".into(),
        dir: false,
        size,
        modified_ms: 1_797_586_860_000,
        link: false,
    };
    let line = Line {
        folder: String::new(),
        left: Some(facts(4)),
        right: Some(facts(5)),
        base: Sign::Differs,
        why: None,
    };
    let _ = core.on_compare_found(job.token, vec![line], 1);
    let compare = core.snapshot().compare.expect("Comparer").id;
    let job = (core.compare_files_from_compare(compare, 0).compare_files).expect("the files");
    assert_eq!(job.left, PathBuf::from(r"D:\a\logo.svg"));
    core.on_compare_files_read(job.token, both(left, right));
    let id = view(&core).id;
    (core, compare, id)
}

#[test]
fn copy_to_sets_the_line_s_way_and_closes() {
    let (mut core, compare, id) = from_compare("a\nb\n", "a\nc\n");
    assert!(view(&core).from_compare);
    let fx = core.compare_files_copy_to(id, FileSide::Right);
    assert!(fx.compare_files_stop);
    assert!(core.snapshot().compare_files.is_none());
    let c = core.snapshot().compare.unwrap();
    assert_eq!(
        c.said.as_deref(),
        Some("logo.svg : copié vers la droite à la synchronisation.")
    );
    let lines = core.compare_lines(compare, 0, 10).unwrap();
    assert_eq!(lines.lines[0].way, crate::compare::Sign::Right);
    // another way chosen by hand: the sentence goes
    core.compare_way(compare, 0);
    assert_eq!(core.snapshot().compare.unwrap().said, None);
}

#[test]
fn copy_to_waits_for_changes_and_is_only_from_compare() {
    // a side modified: greyed (decision 241)
    let (mut core, _, id) = from_compare("a\nb\n", "a\nc\n");
    core.compare_files_take(id, 0, FileSide::Left);
    core.compare_files_copy_to(id, FileSide::Right);
    assert!(core.snapshot().compare_files.is_some());
    assert_eq!(core.snapshot().compare.unwrap().said, None);
    // the same bytes: nothing to copy
    let (mut core, _, id) = from_compare("a\n", "a\n");
    core.compare_files_copy_to(id, FileSide::Left);
    assert!(core.snapshot().compare_files.is_some());
    // opened from the panes: no « Copier vers… »
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("a\n", "b\n"));
    let id = view(&core).id;
    assert!(!view(&core).from_compare);
    core.compare_files_copy_to(id, FileSide::Left);
    assert!(core.snapshot().compare_files.is_some());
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
    // and in the settings, from one session to the next
    let settings = core.settings();
    assert!(settings.compare.ignore_spaces);
    let again = Core::new(settings, PathBuf::from(r"D:\a"), Env::plain());
    assert!(again.compare_files_spaces);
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
    // the header says which side is not text (two files often bear one name; scene 35)
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("abc\n", "abd\0"));
    let v = view(&core);
    assert_eq!(v.verdict.unwrap().text, NOT_TEXT);
    assert_eq!(
        v.left.written.as_deref(),
        Some("UTF-8 · LF"),
        "read as text: said"
    );
    assert_eq!(v.right.written.as_deref(), Some("non texte"));
    // read again, too big this time: no longer said
    let again = core.compare_files_reload(v.id, FileSide::Right);
    let big = || facts(crate::compare_files::MAX_TEXT + 1);
    let read = FilesRead::TooBig {
        left: big(),
        right: big(),
        first_difference: None,
    };
    core.on_compare_files_read(again.compare_files.unwrap().token, read);
    assert_eq!(view(&core).right.written, None);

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

fn refused(reason: &str) -> CompareFilesSaved {
    CompareFilesSaved::Refused {
        reason: reason.into(),
    }
}

#[test]
fn a_side_saved_is_written_as_read_and_no_longer_modified() {
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("a\r\nb\r\n", "a\r\nc\r\n"));
    let id = view(&core).id;
    // nothing changed: nothing to write
    assert_eq!(
        core.compare_files_save_job(id, FileSide::Right, false),
        Err(CompareFilesSaved::Saved)
    );
    core.compare_files_take(id, 0, FileSide::Right);
    let save = core
        .compare_files_save_job(id, FileSide::Right, false)
        .expect("a save");
    assert_eq!(save.path, PathBuf::from(r"E:\b\b.txt"));
    assert_eq!(save.bytes, b"a\r\nb\r\n", "its line ends kept");
    assert_eq!((save.facts.size, save.force), (6, false));
    // typed again while it is written: that stays « modifié »
    core.compare_files_edit(id, FileSide::Right, "a\nb\nz".into());
    let mut now = facts(6);
    now.modified_ms += 60_000;
    let answer =
        core.on_compare_files_saved(id, FileSide::Right, save.text.clone(), Written::Saved(now));
    assert_eq!(answer, CompareFilesSaved::Saved);
    assert!(view(&core).right.modified);
    core.compare_files_undo(id);
    let v = view(&core);
    assert!(!v.right.modified, "the text written is the one read now");
    assert_eq!(v.right.date, "20/12/2025 15:34");
    // its answer, as the view reads it
    let json = |a: &CompareFilesSaved| serde_json::to_string(a).unwrap();
    assert_eq!(json(&CompareFilesSaved::Saved), r#"{"kind":"saved"}"#);
    assert_eq!(
        json(&CompareFilesSaved::ChangedOnDisk { at: "10:42".into() }),
        r#"{"kind":"changedOnDisk","at":"10:42"}"#
    );
    assert_eq!(
        json(&CompareFilesSaved::NoRecycleBin),
        r#"{"kind":"noRecycleBin"}"#
    );
    assert_eq!(json(&refused("x")), r#"{"kind":"refused","reason":"x"}"#);
}

#[test]
fn a_save_not_written_says_why_and_changes_nothing() {
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("a\nb\n", "a\nc\n"));
    let id = view(&core).id;
    core.compare_files_take(id, 0, FileSide::Right);
    let save = core
        .compare_files_save_job(id, FileSide::Right, false)
        .unwrap();
    let version = view(&core).version;
    let day = 1_766_744_520_000; // 26/12/2025 10:22 UTC
    let mut answer =
        |written| core.on_compare_files_saved(id, FileSide::Right, save.text.clone(), written);
    assert_eq!(
        answer(Written::ChangedOnDisk {
            modified_ms: day,
            now_ms: day + 3_600_000
        }),
        CompareFilesSaved::ChangedOnDisk { at: "10:22".into() }
    );
    assert_eq!(
        answer(Written::ChangedOnDisk {
            modified_ms: day - 86_400_000,
            now_ms: day
        }),
        CompareFilesSaved::ChangedOnDisk {
            at: "25/12/2025 10:22".into()
        }
    );
    assert_eq!(
        answer(Written::NoRecycleBin),
        CompareFilesSaved::NoRecycleBin
    );
    let why = "Windows refuse l'accès à « b.txt ».";
    assert_eq!(answer(Written::Failed(why.into())), refused(why));
    let v = view(&core);
    assert!(v.right.modified);
    assert_eq!(v.version, version);
}

#[test]
fn a_save_is_refused_read_only_not_text_or_too_big() {
    let (mut core, job) = opened();
    let mut ro = facts(4);
    ro.read_only = true;
    core.on_compare_files_read(
        job.token,
        FilesRead::Both {
            left: (facts(4), b"a\nb\n".to_vec()),
            right: (ro, b"a\nc\n".to_vec()),
        },
    );
    let id = view(&core).id;
    assert_eq!(
        core.compare_files_save_job(id, FileSide::Right, true),
        Err(refused("« b.txt », à droite, est en lecture seule.")),
        "never, even « quand même »"
    );
    assert_eq!(
        core.compare_files_save_job(id + 1, FileSide::Left, false),
        Err(refused("la comparaison est fermée."))
    );
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("a\0", "b\0"));
    let id = view(&core).id;
    assert_eq!(
        core.compare_files_save_job(id, FileSide::Left, false),
        Err(refused("« a.txt », à gauche, n'est pas du texte."))
    );
    let (mut core, job) = opened();
    let big = || facts(crate::compare_files::MAX_TEXT + 1);
    let read = FilesRead::TooBig {
        left: big(),
        right: big(),
        first_difference: Some(3),
    };
    core.on_compare_files_read(job.token, read);
    let id = view(&core).id;
    assert_eq!(
        core.compare_files_save_job(id, FileSide::Left, false),
        Err(refused("« a.txt », à gauche, dépasse 16 Mo."))
    );
}

#[test]
fn reload_reads_both_again_and_keeps_the_other_side_s_changes() {
    let (mut core, job) = opened();
    core.on_compare_files_read(job.token, both("a\nb\n", "a\nc\n"));
    let id = view(&core).id;
    core.compare_files_edit(id, FileSide::Left, "a\nb\nL".into());
    core.compare_files_edit(id, FileSide::Right, "a\nc\nR".into());
    let again = core
        .compare_files_reload(id, FileSide::Right)
        .compare_files
        .expect("both read again");
    assert_ne!(again.token, job.token);
    assert_eq!((again.left, again.right), (job.left, job.right));
    assert_eq!(view(&core).state, CompareFilesState::Reading);
    // the right changed on the disk
    core.on_compare_files_read(again.token, both("a\nb\n", "a\nc\nd\n"));
    let v = view(&core);
    assert!(v.left.modified && !v.right.modified);
    assert_eq!(side_text(&core, id, true), ["a", "b", "L"]);
    assert_eq!(side_text(&core, id, false), ["a", "c", "d"]);
    // Ctrl Z takes back the left's change, never the right's lost one
    core.compare_files_undo(id);
    assert!(!view(&core).left.modified);
    core.compare_files_undo(id);
    assert_eq!(side_text(&core, id, false), ["a", "c", "d"]);
    // without changes on the other side: as a first reading
    let again = core
        .compare_files_reload(id, FileSide::Left)
        .compare_files
        .unwrap();
    core.on_compare_files_read(again.token, both("x\n", "x\n"));
    assert_eq!(view(&core).state, CompareFilesState::Verdict);
}
