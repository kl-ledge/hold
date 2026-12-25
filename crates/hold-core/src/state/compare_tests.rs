//! « Comparer les dossiers » in the state (lot 8): the window, its comparison played by hand
//! (batches of lines and the end, as the engine hands them over), the ways, the filters and
//! the bilan.

use std::path::PathBuf;

use super::archive_tests::entered;
use super::tests::{file, listed, tab_view};
use super::*;
use crate::compare::{self, Facts, Filters, Line, Side, Sign, Why};
use crate::format::NBSP;
use crate::keymap::{Action, KeyPress, match_key};
use crate::listing::ListError;
use crate::search::{Advanced, Places};
use crate::settings::{CompareOptions, PaneSession, Session, Settings, TabSession};

/// The keys open no window until it comes (lot 8's PR 6: `Action::is_coded`): the tests
/// open it the way the PR 6's keys will.
fn act(core: &mut Core, action: Action) -> Effects {
    match action {
        Action::CompareFolders | Action::SyncFolders => core.compare_open(),
        _ => core.act(action, 10, 1),
    }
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

/// Two panes, on `D:\a` and `E:\b`, with `settings`' kept options.
fn two_with(compare: CompareOptions) -> Core {
    let settings = Settings {
        session: Session {
            panes: vec![pane(r"D:\a"), pane(r"E:\b")],
            active_pane: 0,
            split: true,
        },
        compare,
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\a"), Env::plain());
    let _ = core.start();
    core
}

fn two() -> Core {
    two_with(CompareOptions::default())
}

/// The window open on the two panes: the state and the job started.
fn opened() -> (Core, CompareJob) {
    let mut core = two();
    let job = act(&mut core, Action::CompareFolders)
        .compare
        .expect("a comparison");
    (core, job)
}

fn view(core: &Core) -> CompareView {
    core.snapshot().compare.expect("the window is open")
}

fn facts(name: &str, size: u64) -> Facts {
    Facts {
        name: name.into(),
        dir: false,
        size,
        modified_ms: 1_766_244_780_000,
    }
}

fn line(folder: &str, l: Option<Facts>, r: Option<Facts>, base: Sign) -> Line {
    Line {
        folder: folder.into(),
        left: l,
        right: r,
        base,
        why: None,
    }
}

/// Five lines: newer on the left, only on the left, only on the right, the same, different.
fn five() -> Vec<Line> {
    vec![
        line(
            "",
            Some(facts("budget.xlsx", 2048)),
            Some(facts("budget.xlsx", 1024)),
            Sign::Right,
        ),
        line("", Some(facts("statuts.pdf", 1024)), None, Sign::Right),
        line("", None, Some(facts("brouillon.docx", 3072)), Sign::Left),
        line(
            "",
            Some(facts("membres.csv", 10)),
            Some(facts("membres.csv", 10)),
            Sign::Equal,
        ),
        line(
            "Photos",
            Some(facts("logo.svg", 9)),
            Some(facts("logo.svg", 8)),
            Sign::Differs,
        ),
    ]
}

/// The window open, its comparison done with [`five`].
fn compared() -> (Core, u64) {
    let (mut core, job) = opened();
    core.on_compare_found(job.token, five(), 10);
    core.on_compare_done(job.token, CompareEnd::default());
    let id = view(&core).id;
    (core, id)
}

fn ko(n: &str) -> String {
    format!("{n}{NBSP}Ko")
}

#[test]
fn shift_f2_and_ctrl_shift_s_do_nothing_until_the_window_comes() {
    assert!(!Action::CompareFolders.is_coded());
    assert!(!Action::SyncFolders.is_coded());
    let mut core = two();
    let keymap = core.snapshot().keymap;
    let shift_f2 = KeyPress {
        key: "F2".into(),
        code: "F2".into(),
        shift: true,
        ..KeyPress::default()
    };
    let ctrl_shift_s = KeyPress {
        key: "S".into(),
        code: "KeyS".into(),
        ctrl: true,
        shift: true,
        ..KeyPress::default()
    };
    assert_eq!(match_key(&keymap, &shift_f2), None);
    assert_eq!(match_key(&keymap, &ctrl_shift_s), None);
    // nor the actions themselves, if a front sent them
    for action in [Action::CompareFolders, Action::SyncFolders] {
        let fx = core.act(action, 10, 1);
        assert!(fx.compare.is_none());
        assert!(core.snapshot().compare.is_none());
    }
}

#[test]
fn the_window_opens_on_the_two_panes_and_compares_at_once() {
    for action in [Action::CompareFolders, Action::SyncFolders] {
        let mut core = two();
        let fx = act(&mut core, action);
        let job = fx.compare.expect("a comparison");
        assert!(!fx.compare_stop, "nothing ran before");
        assert_eq!(job.left, PathBuf::from(r"D:\a"));
        assert_eq!(job.right, PathBuf::from(r"E:\b"));
        assert!(job.options.subfolders);
        assert!(!job.options.contents && !job.options.ignore_date);
        let v = view(&core);
        assert_eq!((v.left.as_str(), v.right.as_str()), (r"D:\a", r"E:\b"));
        assert!(v.options.subfolders && !v.options.asymmetric);
        assert_eq!(v.filters, Filters::default());
        assert_eq!(v.busy.as_deref(), Some("Comparaison… 0 fichier lu"));
        assert_eq!(v.shown, 0);
        // the panes take no key while it is open, nor another opening
        let cursor = tab_view(&core).cursor;
        assert!(act(&mut core, Action::Down).is_empty());
        assert!(act(&mut core, Action::SyncFolders).is_empty());
        assert_eq!(tab_view(&core).cursor, cursor);
        assert_eq!(view(&core).id, v.id);
    }
}

#[test]
fn one_pane_on_one_folder_compares_it_with_itself() {
    let mut core = listed(r"D:\x", vec![file("a.txt", 1)]);
    let job = act(&mut core, Action::CompareFolders).compare.unwrap();
    assert_eq!(job.left, job.right);
}

#[test]
fn refused_in_an_archive() {
    let mut core = entered();
    let fx = act(&mut core, Action::CompareFolders);
    assert!(fx.compare.is_none());
    assert!(core.snapshot().compare.is_none());
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        compare::NOT_TWO_FOLDERS
    );
}

#[test]
fn refused_in_search_results() {
    let mut core = listed(r"D:\Projets", vec![file("notes.txt", 1)]);
    act(&mut core, Action::AdvancedSearch);
    let rule = Advanced::named("*.pdf", Places::Folders(vec![PathBuf::from(r"D:\Projets")]));
    let _ = core.advanced_start(rule);
    assert!(tab_view(&core).results.is_some(), "a results tab");
    let fx = act(&mut core, Action::SyncFolders);
    assert!(fx.compare.is_none());
    assert!(core.snapshot().compare.is_none());
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        compare::NOT_TWO_FOLDERS
    );
}

#[test]
fn lines_of_another_comparison_are_dropped() {
    let (mut core, job) = opened();
    let id = view(&core).id;
    core.on_compare_found(job.token + 1_000, five(), 10);
    assert_eq!(view(&core).counts, CompareCounts::default());
    let again = core.compare_run(id);
    assert!(again.compare_stop, "the one under way stops");
    let new = again.compare.expect("compared again");
    assert_ne!(new.token, job.token);
    // late lines and end of the first one
    core.on_compare_found(job.token, five(), 10);
    core.on_compare_done(job.token, CompareEnd::default());
    let v = view(&core);
    assert_eq!(v.counts, CompareCounts::default());
    assert!(v.busy.is_some(), "still comparing");
    core.on_compare_found(new.token, five(), 1_240);
    let v = view(&core);
    assert_eq!(
        v.busy,
        Some(format!("Comparaison… 1{NBSP}240 fichiers lus"))
    );
    assert_eq!(
        v.counts,
        CompareCounts {
            right: 2,
            left: 1,
            differs: 1,
            equal: 1,
            bin: 0
        }
    );
    // the equal line is hidden at first
    assert_eq!(v.shown, 4);
}

#[test]
fn the_end_clears_busy() {
    let (core, _) = compared();
    let v = view(&core);
    assert!(v.busy.is_none());
    assert_eq!(
        v.end,
        Some(CompareEndView {
            stopped: false,
            unreadable: 0,
            links_not_entered: 0,
            too_deep: 0
        })
    );
    assert!(v.alert.is_none());
    assert!(v.can_sync);
}

#[test]
fn an_unreadable_root_says_so() {
    let (mut core, job) = opened();
    core.on_compare_done(
        job.token,
        CompareEnd {
            unreadable_root: Some((Side::Right, ListError::AccessDenied)),
            unreadable_count: 1,
            ..CompareEnd::default()
        },
    );
    let v = view(&core);
    assert_eq!(v.alert.as_deref(), Some(r"Accès refusé : E:\b"));
    assert_eq!(v.end.unwrap().unreadable, 1);
    assert!(!v.can_sync);
}

#[test]
fn stop_keeps_what_was_found() {
    let (mut core, job) = opened();
    let id = view(&core).id;
    core.on_compare_found(job.token, five(), 10);
    let fx = core.compare_stop(id);
    assert!(fx.compare_stop);
    assert!(fx.compare.is_none());
    let v = view(&core);
    assert!(v.busy.is_none());
    assert!(v.end.unwrap().stopped);
    assert_eq!(v.shown, 4);
    // what was on its way is dropped, and a second stop does nothing
    core.on_compare_found(job.token, five(), 20);
    assert_eq!(view(&core).shown, 4);
    assert!(core.compare_stop(id).is_empty());
}

#[test]
fn a_click_turns_the_way() {
    let (mut core, id) = compared();
    let way = |core: &Core, index: usize| {
        let all = core.compare_lines(id, 0, 100).unwrap();
        let l = all.lines.iter().find(|l| l.index == index).unwrap().clone();
        (l.base, l.way)
    };
    // on both sides: →, ←, nothing, →
    for want in [Sign::Left, Sign::Nothing, Sign::Right] {
        core.compare_way(id, 0);
        assert_eq!(way(&core, 0), (Sign::Right, want));
    }
    // on one side: its sign and nothing
    core.compare_way(id, 1);
    assert_eq!(way(&core, 1), (Sign::Right, Sign::Nothing));
    core.compare_way(id, 1);
    assert_eq!(way(&core, 1), (Sign::Right, Sign::Right));
    // ≠ goes to → first
    core.compare_way(id, 4);
    assert_eq!(way(&core, 4), (Sign::Differs, Sign::Right));
    // = never changes; a line out of the list is nothing
    let before = view(&core).version;
    core.compare_way(id, 3);
    core.compare_way(id, 99);
    core.compare_way(id + 1, 0);
    let filters = Filters {
        equal: true,
        ..Filters::default()
    };
    core.compare_filter(id, filters);
    assert_eq!(way(&core, 3), (Sign::Equal, Sign::Equal));
    assert!(view(&core).version > before);
}

#[test]
fn asymmetric_bins_what_only_the_right_has_and_holds_left() {
    let (mut core, id) = compared();
    // ← chosen on the line both sides have
    core.compare_way(id, 0);
    let mut choices = view(&core).options;
    choices.asymmetric = true;
    let fx = core.compare_set(id, choices);
    assert!(
        fx.compare.is_none() && !fx.compare_stop,
        "not compared again"
    );
    let v = view(&core);
    assert_eq!((v.counts.left, v.counts.bin), (0, 1));
    let lines = core.compare_lines(id, 0, 100).unwrap().lines;
    let only_right = lines.iter().find(|l| l.index == 2).unwrap();
    assert_eq!((only_right.base, only_right.way), (Sign::Bin, Sign::Bin));
    let both = lines.iter().find(|l| l.index == 0).unwrap();
    assert_eq!(both.way, Sign::Left, "the way chosen stays");
    assert!(both.held);
    let three = ko("3,0");
    assert!(
        v.note
            .contains(&format!("1 à la corbeille, à droite ({three}).")),
        "{}",
        v.note
    );
    assert!(v.note.contains("aucune vers la gauche (asymétrique)"));
    assert!(!v.note.contains("Rien n’est supprimé"));
    // a click turns × to nothing and back
    core.compare_way(id, 2);
    let l = core.compare_lines(id, 0, 100).unwrap().lines;
    assert_eq!(l.iter().find(|l| l.index == 2).unwrap().way, Sign::Nothing);
}

#[test]
fn a_new_option_compares_again() {
    let (mut core, job) = opened();
    let id = view(&core).id;
    core.on_compare_found(job.token, five(), 10);
    let mut choices = view(&core).options;
    choices.subfolders = false;
    let fx = core.compare_set(id, choices);
    assert!(fx.compare_stop, "the one under way stops");
    let new = fx.compare.expect("compared again");
    assert_ne!(new.token, job.token);
    assert!(!new.options.subfolders);
    assert_eq!(view(&core).shown, 0, "the lines found are forgotten");
    // done: no stop to ask when it changes again
    core.on_compare_done(new.token, CompareEnd::default());
    choices.contents = true;
    let fx = core.compare_set(id, choices);
    assert!(!fx.compare_stop);
    assert!(fx.compare.unwrap().options.contents);
    // the same options: nothing
    assert!(core.compare_set(id, choices).is_empty());
}

#[test]
fn compare_again_forgets_the_ways() {
    let (mut core, id) = compared();
    core.compare_way(id, 0);
    let job = core.compare_run(id).compare.unwrap();
    core.on_compare_found(job.token, five(), 10);
    let lines = core.compare_lines(id, 0, 100).unwrap().lines;
    assert!(lines.iter().all(|l| l.way == l.base));
}

#[test]
fn filters_change_what_shows() {
    let (mut core, id) = compared();
    let all = core.compare_lines(id, 0, 100).unwrap();
    assert_eq!(all.total, 4);
    let index: Vec<usize> = all.lines.iter().map(|l| l.index).collect();
    assert_eq!(index, [0, 1, 2, 4], "= hidden, indices among all lines");
    let filters = Filters {
        right: false,
        one_side: false,
        equal: true,
        ..Filters::default()
    };
    core.compare_filter(id, filters);
    let v = view(&core);
    assert_eq!(v.filters, filters);
    assert_eq!(v.shown, 2);
    let slice = core.compare_lines(id, 1, 5).unwrap();
    assert_eq!((slice.start, slice.total, slice.version), (1, 2, v.version));
    assert_eq!(slice.lines.len(), 1);
    assert_eq!(slice.lines[0].index, 4);
    // the filters change nothing that will be done
    assert_eq!(v.counts.right, 2);
    assert!(core.compare_lines(id + 1, 0, 5).is_none());
}

#[test]
fn a_line_as_the_window_shows_it() {
    let (mut core, job) = opened();
    let id = view(&core).id;
    let mut folder = facts("Photos", 0);
    folder.dir = true;
    let odd = Line {
        folder: String::new(),
        left: Some(folder),
        right: Some(facts("Photos", 5)),
        base: Sign::Differs,
        why: Some(Why::KindDiffers),
    };
    core.on_compare_found(job.token, vec![five().remove(0), odd], 2);
    let lines = core.compare_lines(id, 0, 10).unwrap().lines;
    let l = &lines[0];
    let left = l.left.as_ref().unwrap();
    assert_eq!(left.name, "budget.xlsx");
    assert_eq!(left.size, ko("2,0"));
    assert_eq!(left.date, "20/12/2025 15:33");
    assert_eq!(l.right.as_ref().unwrap().size, ko("1,0"));
    assert!(!l.fixed && l.why.is_none());
    let odd = &lines[1];
    assert_eq!(
        odd.left.as_ref().unwrap().size,
        "",
        "a folder is not measured"
    );
    assert_eq!(odd.why.as_deref(), Some(compare::KIND_DIFFERS));
    assert!(odd.fixed);
    core.compare_way(id, 1);
    let lines = core.compare_lines(id, 0, 10).unwrap().lines;
    assert_eq!(lines[1].way, Sign::Differs);
}

#[test]
fn the_note_sums_the_ways() {
    let (mut core, id) = compared();
    let (one, three) = (ko("1,0"), ko("3,0"));
    assert_eq!(
        view(&core).note,
        format!(
            "2 copies vers la droite ({three}), 1 vers la gauche ({three}). 1 à choisir (≠) : \
             un clic donne un sens. Rien n’est supprimé."
        )
    );
    // budget.xlsx to the left, logo.svg to the right
    core.compare_way(id, 0);
    core.compare_way(id, 4);
    let v = view(&core);
    assert_eq!(
        v.note,
        format!(
            "2 copies vers la droite ({one}), 2 vers la gauche ({}). Rien n’est supprimé.",
            ko("4,0")
        )
    );
    assert!(v.can_sync);
}

#[test]
fn options_are_kept_but_asymmetric() {
    let (mut core, id) = compared();
    let choices = CompareChoices {
        subfolders: false,
        contents: true,
        ignore_date: true,
        asymmetric: true,
    };
    core.compare_set(id, choices);
    assert!(
        core.compare_close(id).compare_stop,
        "compared again, running"
    );
    assert!(core.snapshot().compare.is_none());
    let kept = CompareOptions {
        subfolders: false,
        contents: true,
        ignore_date: true,
    };
    assert_eq!(core.settings().compare, kept);
    let job = act(&mut core, Action::CompareFolders).compare.unwrap();
    assert!(!job.options.subfolders && job.options.contents && job.options.ignore_date);
    let v = view(&core);
    assert_eq!(
        v.options,
        CompareChoices {
            asymmetric: false,
            ..choices
        }
    );
    // from the settings file too
    let core = two_with(kept);
    assert_eq!(core.settings().compare, kept);
}

#[test]
fn close_stops_the_comparison() {
    let (mut core, _) = opened();
    let id = view(&core).id;
    // another window's close does nothing
    assert!(core.compare_close(id + 1).is_empty());
    let fx = core.compare_close(id);
    assert!(fx.compare_stop);
    assert!(core.snapshot().compare.is_none());
    // closed when done: nothing to stop, and the keys open it again
    let (mut core, id) = compared();
    assert!(!core.compare_close(id).compare_stop, "nothing ran");
    assert!(act(&mut core, Action::CompareFolders).compare.is_some());
}
