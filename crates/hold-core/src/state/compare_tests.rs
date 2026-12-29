//! « Comparer les dossiers » in the state (lot 8): the window, its comparison played by hand
//! (batches of lines and the end, as the engine hands them over), the ways, the filters and
//! the bilan.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use super::archive_tests::entered;
use super::tests::{dir, file, listed, tab_view};
use super::*;
use crate::compare::{self, Facts, Filters, Line, Side, Sign, Why};
use crate::entry::Entry;
use crate::format::{NBSP, size_fr};
use crate::keymap::{Action, KeyPress, match_key};
use crate::listing::ListError;
use crate::ops::{About, Done, OnConflict, Outcome, Resolve, Source, Stamp, Work};
use crate::remote::{ConnectionId, MemoryStore, RemoteKind};
use crate::search::{Advanced, Places};
use crate::settings::{CompareOptions, PaneSession, Session, Settings, TabSession};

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
        link: false,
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
fn shift_f2_and_ctrl_shift_s_open_the_window() {
    assert!(Action::CompareFolders.is_coded());
    assert!(Action::SyncFolders.is_coded());
    let core = two();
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
    assert_eq!(match_key(&keymap, &shift_f2), Some(Action::CompareFolders));
    assert_eq!(match_key(&keymap, &ctrl_shift_s), Some(Action::SyncFolders));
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
        ignore_spaces: false,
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

// ---- « Synchroniser… » (PR 5) ----

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

/// The window open, its comparison done with `lines`, « Asymétrique » as `asymmetric`.
fn compared_with(lines: Vec<Line>, asymmetric: bool) -> (Core, u64) {
    let (mut core, job) = opened();
    core.on_compare_found(job.token, lines, 10);
    core.on_compare_done(job.token, CompareEnd::default());
    let v = view(&core);
    if asymmetric {
        let choices = CompareChoices {
            asymmetric: true,
            ..v.options
        };
        assert!(core.compare_set(v.id, choices).compare.is_none());
    }
    (core, v.id)
}

fn confirm(core: &Core) -> SyncConfirmView {
    view(core).confirm.expect("the confirmation is open")
}

/// « Synchroniser… », the recycle bin answering `refused`: the confirmation then.
fn sync_asked(core: &mut Core, id: u64, refused: &[&str]) -> SyncConfirmView {
    let fx = core.compare_sync(id);
    if let Some(job) = fx.bin_checks.first() {
        let refused = refused.iter().map(|s| p(s)).collect();
        assert!(core.on_bin_check(job.check, refused).is_empty());
    }
    confirm(core)
}

/// « Synchroniser »: the one operation it starts.
fn sync_go(core: &mut Core, id: u64) -> OpJob {
    let fx = core.compare_sync_go(id);
    assert_eq!(fx.ops.len(), 1, "one operation");
    assert!(core.snapshot().compare.is_none(), "the window is closed");
    fx.ops.into_iter().next().expect("an operation")
}

struct Synced {
    copies: Vec<(PathBuf, PathBuf)>,
    bin: Vec<(Source, Stamp)>,
    answers: Vec<(PathBuf, Resolve)>,
    asked: Vec<About>,
}

fn synced(work: &Work) -> Synced {
    match work {
        Work::Sync {
            left,
            right,
            copies,
            bin,
            on_conflict,
            answers,
            asked,
            allowed,
        } => {
            assert_eq!(*allowed, None, "the person's own");
            assert_eq!((left, right), (&p(r"D:\a"), &p(r"E:\b")));
            assert_eq!(*on_conflict, OnConflict::ReplaceSame);
            Synced {
                copies: (copies.iter())
                    .map(|c| (c.source.path.clone(), c.dest.clone()))
                    .collect(),
                bin: bin.clone(),
                answers: answers.clone(),
                asked: asked.clone(),
            }
        }
        other => panic!("{other:?}"),
    }
}

fn seen(f: &Facts) -> Stamp {
    Stamp {
        dir: false,
        size: f.size,
        modified_ms: f.modified_ms,
        id: None,
    }
}

/// Each way to its folder, at the roots and below: → into the right's same folder, ← into the
/// left's; = and ≠ without a way copy nothing.
fn ways_lines() -> Vec<Line> {
    vec![
        line(
            "",
            Some(facts("budget.xlsx", 2048)),
            Some(facts("budget.xlsx", 1024)),
            Sign::Right,
        ),
        line("Photos", Some(facts("neuf.jpg", 100)), None, Sign::Right),
        line(
            r"Photos\2024",
            None,
            Some(facts("vieux.png", 300)),
            Sign::Left,
        ),
        line(
            "",
            Some(facts("membres.csv", 10)),
            Some(facts("membres.csv", 10)),
            Sign::Equal,
        ),
        line(
            "",
            Some(facts("logo.svg", 9)),
            Some(facts("logo.svg", 8)),
            Sign::Differs,
        ),
    ]
}

#[test]
fn the_plan_copies_each_way_into_its_folder() {
    let (mut core, id) = compared_with(ways_lines(), false);
    let c = sync_asked(&mut core, id, &[]);
    assert!(!c.checking && c.can_go);
    assert_eq!(c.bin, None, "nothing goes to the bin");
    assert_eq!(c.button, "Synchroniser");
    let job = sync_go(&mut core, id);
    let s = synced(&job.work);
    assert_eq!(
        s.copies,
        [
            (p(r"D:\a\budget.xlsx"), p(r"E:\b")),
            (p(r"D:\a\Photos\neuf.jpg"), p(r"E:\b\Photos")),
            (p(r"E:\b\Photos\2024\vieux.png"), p(r"D:\a\Photos\2024")),
        ]
    );
    assert!(s.bin.is_empty());
    // « Remplacer » given beforehand for the file seen at the copy's place, and for it only
    assert_eq!(s.answers, [(p(r"E:\b\budget.xlsx"), Resolve::Replace)]);
    assert_eq!(
        s.asked,
        [About {
            source: p(r"E:\b\budget.xlsx"),
            there: seen(&facts("budget.xlsx", 1024)),
        }]
    );
    assert!(!job.short, "through the queue");
}

#[test]
fn asymmetric_bins_holds_and_greys_the_left() {
    let lines = vec![
        line("", Some(facts("a.txt", 5)), None, Sign::Right),
        // only on the right: × in « Asymétrique »
        line("Docs", None, Some(facts("x.tmp", 700)), Sign::Left),
        // a ← held: not copied
        line(
            "",
            Some(facts("b.txt", 1)),
            Some(facts("b.txt", 2)),
            Sign::Left,
        ),
    ];
    let (mut core, id) = compared_with(lines, true);
    let c = sync_asked(&mut core, id, &[]);
    assert!(
        !c.to_left.enabled && !c.to_left.on,
        "greyed in « Asymétrique »"
    );
    assert_eq!(c.to_left.label, "Copier vers la gauche : aucun fichier");
    assert_eq!(
        c.to_left.extra.as_deref(),
        Some("Asymétrique : la gauche ne change pas.")
    );
    assert_eq!(
        c.to_right.label,
        format!("Copier vers la droite : 1 fichier, {}", size_fr(5))
    );
    let bin = c.bin.expect("something goes to the bin");
    assert_eq!(
        bin.label,
        format!(
            "Envoyer à la corbeille, à droite : 1 fichier, {}",
            size_fr(700)
        )
    );
    assert_eq!(
        bin.extra.as_deref(),
        Some("Ils n’existent qu’à droite. Ctrl Z les rend.")
    );
    assert_eq!(c.bin_paths, [r"E:\b\Docs\x.tmp"]);
    assert_eq!(c.button, "Synchroniser et supprimer 1 fichier");
    let s = synced(&sync_go(&mut core, id).work);
    assert_eq!(s.copies, [(p(r"D:\a\a.txt"), p(r"E:\b"))]);
    assert_eq!(
        s.bin,
        [(
            Source::new(&p(r"E:\b\Docs"), "x.tmp", false),
            seen(&facts("x.tmp", 700))
        )]
    );
    assert!(s.answers.is_empty());
}

#[test]
fn an_unchecked_box_leaves_its_part_out() {
    let mut lines = ways_lines();
    lines.push(line("", None, Some(facts("seul.tmp", 4)), Sign::Left));
    lines.push(line("", None, Some(facts("autre.tmp", 4)), Sign::Left));
    let (mut core, id) = compared_with(lines, true);
    let c = sync_asked(&mut core, id, &[]);
    // (`vieux.png`, only on the right, is × too)
    assert_eq!(c.button, "Synchroniser et supprimer 3 fichiers");
    assert!(c.to_right.on && c.to_right.enabled);
    core.compare_sync_set(id, SyncPart::Bin, false);
    let c = confirm(&core);
    assert_eq!(c.button, "Synchroniser", "no deletion left");
    assert!(!c.bin.expect("still listed").on);
    core.compare_sync_set(id, SyncPart::Right, false);
    let c = confirm(&core);
    assert!(!c.to_right.on);
    assert!(!c.can_go, "nothing left to do");
    assert!(core.compare_sync_go(id).ops.is_empty());
    core.compare_sync_set(id, SyncPart::Bin, true);
    let s = synced(&sync_go(&mut core, id).work);
    assert!(s.copies.is_empty(), "the right copies left out");
    assert!(s.answers.is_empty() && s.asked.is_empty());
    assert_eq!(s.bin.len(), 3);
}

#[test]
fn without_asymmetric_the_left_box_copies() {
    let (mut core, id) = compared_with(ways_lines(), false);
    let c = sync_asked(&mut core, id, &[]);
    assert!(c.to_left.enabled && c.to_left.on && c.to_left.extra.is_none());
    core.compare_sync_set(id, SyncPart::Left, false);
    let s = synced(&sync_go(&mut core, id).work);
    assert_eq!(s.copies.len(), 2, "the left copy left out");
}

#[test]
fn nothing_to_do_greys_both_copies() {
    let lines = vec![line("", None, Some(facts("x.tmp", 1)), Sign::Left)];
    let (mut core, id) = compared_with(lines, true);
    let c = sync_asked(&mut core, id, &[]);
    assert!(!c.to_right.enabled && !c.to_right.on);
    assert_eq!(c.to_right.label, "Copier vers la droite : aucun fichier");
    assert!(c.can_go);
}

#[test]
fn sync_waits_for_the_recycle_bin() {
    let mut lines = ways_lines();
    lines.push(line("", None, Some(facts("seul.tmp", 4)), Sign::Left));
    let (mut core, id) = compared_with(lines, true);
    let fx = core.compare_sync(id);
    assert_eq!(fx.bin_checks.len(), 1);
    // the items to the bin and the files the copies would replace
    assert_eq!(
        fx.bin_checks[0].paths,
        [
            p(r"E:\b\Photos\2024\vieux.png"),
            p(r"E:\b\seul.tmp"),
            p(r"E:\b\budget.xlsx")
        ]
    );
    let c = confirm(&core);
    assert!(c.checking && !c.can_go);
    assert!(
        core.compare_sync_go(id).ops.is_empty(),
        "not before the answer"
    );
    // the lines do not change meanwhile
    let before = view(&core).version;
    core.compare_way(id, 0);
    core.compare_run(id);
    assert_eq!(view(&core).version, before);
    // another window's answer is not its own
    let check = fx.bin_checks[0].check;
    core.on_bin_check(check + 100, vec![]);
    assert!(confirm(&core).checking);
    core.on_bin_check(check, vec![]);
    let c = confirm(&core);
    assert!(!c.checking && c.can_go && c.notes.is_empty());
}

#[test]
fn a_deletion_the_bin_refuses_stays_and_is_never_deleted() {
    let lines = vec![
        line("", None, Some(facts("un.tmp", 4)), Sign::Left),
        line("", None, Some(facts("deux.tmp", 4)), Sign::Left),
        line("", None, Some(facts("trois.tmp", 4)), Sign::Left),
        line("", Some(facts("a.txt", 5)), None, Sign::Right),
    ];
    let (mut core, id) = compared_with(lines.clone(), true);
    let c = sync_asked(&mut core, id, &[r"E:\b\un.tmp", r"e:\B\DEUX.tmp"]);
    assert_eq!(
        c.notes,
        ["2 fichiers ne vont pas dans la corbeille de E: : ils restent."]
    );
    assert_eq!(c.bin_paths, [r"E:\b\trois.tmp"]);
    assert_eq!(c.button, "Synchroniser et supprimer 1 fichier");
    let job = sync_go(&mut core, id);
    let s = synced(&job.work);
    assert_eq!(
        s.bin
            .iter()
            .map(|(s, _)| s.path.clone())
            .collect::<Vec<_>>(),
        [p(r"E:\b\trois.tmp")]
    );
    assert!(!matches!(job.work, Work::Delete { .. }));

    // all refused: nothing goes to the bin, and no deletion either
    let (mut core, id) = compared_with(lines[..1].to_vec(), true);
    let c = sync_asked(&mut core, id, &[r"E:\b\un.tmp"]);
    assert_eq!(
        c.notes,
        ["1 fichier ne va pas dans la corbeille de E: : il reste."]
    );
    assert_eq!(c.bin, None);
    assert_eq!(c.button, "Synchroniser");
    assert!(!c.can_go, "nothing left to do");
    let fx = core.compare_sync_go(id);
    assert!(fx.ops.is_empty());
    assert!(
        !fx.ops.iter().any(|o| matches!(o.work, Work::Delete { .. })),
        "never a deletion for good"
    );
}

#[test]
fn a_replaced_file_the_bin_refuses_is_said() {
    let (mut core, id) = compared_with(ways_lines(), false);
    let c = sync_asked(&mut core, id, &[r"E:\b\budget.xlsx"]);
    assert_eq!(
        c.notes,
        [
            "Sur E:, la corbeille ne prend pas les fichiers remplacés : ils seront effacés, et \
          Ctrl Z ne les rendra pas."
        ]
    );
    // the copy stays (lot 3's rule)
    let s = synced(&sync_go(&mut core, id).work);
    assert_eq!(s.copies.len(), 3);
    assert_eq!(s.answers.len(), 1);
}

#[test]
fn the_sync_is_one_operation_and_one_undo() {
    let lines = vec![
        line(
            "",
            Some(facts("budget.xlsx", 2048)),
            Some(facts("budget.xlsx", 1024)),
            Sign::Right,
        ),
        line("", None, Some(facts("seul.tmp", 4)), Sign::Left),
    ];
    let (mut core, id) = compared_with(lines, true);
    sync_asked(&mut core, id, &[]);
    let job = sync_go(&mut core, id);
    assert!(matches!(job.work, Work::Sync { .. }));
    core.on_op_done(
        job.id,
        Outcome {
            done: vec![
                Done::Binned {
                    from: p(r"E:\b\budget.xlsx"),
                    bin: p(r"E:\$R1.xlsx"),
                },
                Done::Copied {
                    from: p(r"D:\a\budget.xlsx"),
                    to: p(r"E:\b\budget.xlsx"),
                    made: None,
                },
                Done::Binned {
                    from: p(r"E:\b\seul.tmp"),
                    bin: p(r"E:\$R2.tmp"),
                },
            ],
            ..Outcome::default()
        },
    );
    assert!(core.snapshot().ops.can_undo);
    let undo = act(&mut core, Action::Undo).ops;
    assert_eq!(undo.len(), 1, "one undo");
    assert!(
        matches!(&undo[0].work, Work::Steps(steps) if steps.len() == 3),
        "{:?}",
        undo[0].work
    );
    assert!(!core.snapshot().ops.can_undo, "one entry in the history");
}

#[test]
fn back_closes_the_confirmation_and_close_both() {
    let (mut core, id) = compared_with(ways_lines(), false);
    sync_asked(&mut core, id, &[]);
    core.compare_sync_back(id);
    assert!(view(&core).confirm.is_none());
    assert!(core.snapshot().compare.is_some());
    sync_asked(&mut core, id, &[]);
    core.compare_close(id);
    assert!(core.snapshot().compare.is_none());
}

#[test]
fn sync_needs_something_to_do_and_no_comparison_running() {
    let (mut core, job) = opened();
    let id = view(&core).id;
    core.on_compare_found(job.token, ways_lines(), 3);
    assert!(core.compare_sync(id).is_empty());
    assert!(view(&core).confirm.is_none(), "the comparison runs");
    core.on_compare_done(job.token, CompareEnd::default());
    let equal = vec![line(
        "",
        Some(facts("m.csv", 1)),
        Some(facts("m.csv", 1)),
        Sign::Equal,
    )];
    let (mut core, id) = compared_with(equal, false);
    core.compare_sync(id);
    assert!(view(&core).confirm.is_none(), "nothing to do");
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

/// The names marked in pane `p`.
fn marked(core: &Core, p: usize) -> Vec<String> {
    let tab = &core.panes[p].tabs[0];
    let mut out: Vec<String> = (tab.list.entries.iter().enumerate())
        .filter(|(i, _)| tab.marks.is(*i as u32))
        .map(|(_, e)| e.name.to_string())
        .collect();
    out.sort();
    out
}

fn open_on(core: &mut Core, lines: Vec<Line>, asymmetric: bool) -> u64 {
    let job = act(core, Action::CompareFolders)
        .compare
        .expect("a comparison");
    core.on_compare_found(job.token, lines, 10);
    core.on_compare_done(job.token, CompareEnd::default());
    let v = view(core);
    if asymmetric {
        let choices = CompareChoices {
            asymmetric: true,
            ..v.options
        };
        core.compare_set(v.id, choices);
    }
    v.id
}

#[test]
fn mark_marks_what_each_side_would_copy() {
    let mut core = two_listed(
        vec![
            file("budget.xlsx", 2),
            file("statuts.pdf", 1),
            dir("Photos"),
            file("membres.csv", 1),
            file("logo.svg", 1),
        ],
        vec![
            file("budget.xlsx", 1),
            file("brouillon.docx", 1),
            dir("photos"),
            file("membres.csv", 1),
            file("logo.svg", 1),
        ],
    );
    let lines = vec![
        line(
            "",
            Some(facts("budget.xlsx", 2)),
            Some(facts("budget.xlsx", 1)),
            Sign::Right,
        ),
        line("", Some(facts("statuts.pdf", 1)), None, Sign::Right),
        line("", None, Some(facts("brouillon.docx", 1)), Sign::Left),
        line(
            "",
            Some(facts("membres.csv", 1)),
            Some(facts("membres.csv", 1)),
            Sign::Equal,
        ),
        line(
            "",
            Some(facts("logo.svg", 1)),
            Some(facts("logo.svg", 2)),
            Sign::Differs,
        ),
        // under a folder both sides have: the folder is marked on the left
        line(
            r"PHOTOS\2024",
            Some(facts("neuf.jpg", 1)),
            None,
            Sign::Right,
        ),
    ];
    let id = open_on(&mut core, lines, false);
    core.compare_mark(id);
    assert!(core.snapshot().compare.is_none(), "the window is closed");
    assert_eq!(marked(&core, 0), ["Photos", "budget.xlsx", "statuts.pdf"]);
    assert_eq!(marked(&core, 1), ["brouillon.docx"]);
}

#[test]
fn mark_leaves_bin_and_held_lines() {
    let mut core = two_listed(
        vec![file("vieux.txt", 1)],
        vec![file("vieux.txt", 2), file("seul.tmp", 1)],
    );
    let lines = vec![
        line(
            "",
            Some(facts("vieux.txt", 1)),
            Some(facts("vieux.txt", 2)),
            Sign::Left,
        ),
        line("", None, Some(facts("seul.tmp", 1)), Sign::Left),
    ];
    let id = open_on(&mut core, lines, true);
    core.compare_mark(id);
    assert!(core.snapshot().compare.is_none());
    assert!(marked(&core, 0).is_empty());
    assert!(marked(&core, 1).is_empty(), "× and held ← are not marked");
}

/// The file a preview job reads.
fn previewed(fx: &Effects) -> PathBuf {
    let job = fx.preview.clone().flatten().expect("a file read");
    job.path
}

#[test]
fn f3_views_the_left_file_and_next_the_right_one() {
    let (mut core, id) = compared_with(ways_lines(), false);
    let fx = core.compare_view(id, 0);
    assert_eq!(previewed(&fx), p(r"D:\a\budget.xlsx"));
    let s = core.snapshot();
    let viewer = s.viewer.expect("the viewer is open");
    assert!(viewer.can_next && viewer.can_previous);
    assert!(s.compare.is_some(), "the window stays under it");
    // the viewer's keys reach it, the window open
    let fx = act(&mut core, Action::ViewerNext);
    assert_eq!(previewed(&fx), p(r"E:\b\budget.xlsx"));
    let fx = act(&mut core, Action::ViewerPrevious);
    assert_eq!(previewed(&fx), p(r"D:\a\budget.xlsx"));
    // closing it gives the window back
    act(&mut core, Action::ViewerClose);
    let s = core.snapshot();
    assert!(s.viewer.is_none());
    assert_eq!(s.compare.map(|c| c.id), Some(id));
    // and keys go to the window again: none act
    assert!(act(&mut core, Action::ViewerNext).is_empty());
}

#[test]
fn f3_views_the_right_file_when_the_left_is_missing() {
    let (mut core, id) = compared_with(ways_lines(), false);
    let fx = core.compare_view(id, 2);
    assert_eq!(previewed(&fx), p(r"E:\b\Photos\2024\vieux.png"));
    let viewer = core.snapshot().viewer.expect("the viewer is open");
    assert!(!viewer.can_next && !viewer.can_previous, "no other side");
    assert!(act(&mut core, Action::ViewerNext).preview.is_none());
}

#[test]
fn f3_does_nothing_on_a_folder() {
    let mut folder = facts("Archives", 0);
    folder.dir = true;
    let (mut core, id) = compared_with(vec![line("", Some(folder), None, Sign::Right)], false);
    let fx = core.compare_view(id, 0);
    assert!(fx.preview.is_none());
    assert!(core.snapshot().viewer.is_none());
    // nor for another window, nor past the lines
    assert!(core.compare_view(id + 1, 0).preview.is_none());
    assert!(core.compare_view(id, 9).preview.is_none());
}

#[test]
fn typed_folders_are_compared_from_nothing() {
    let (mut core, first) = opened();
    let id = view(&core).id;
    core.on_compare_found(first.token, five(), 10);
    let fx = core.compare_set_paths(id, r" F:\x ", "sous");
    let job = fx.compare.expect("compared again");
    assert!(fx.compare_stop, "the first one stopped");
    assert_eq!(job.left, PathBuf::from(r"F:\x"));
    assert_eq!(
        job.right,
        PathBuf::from(r"E:\b\sous"),
        "read from the folder it replaces"
    );
    let v = view(&core);
    assert_eq!((v.left.as_str(), v.right.as_str()), (r"F:\x", r"E:\b\sous"));
    assert_eq!(v.shown, 0, "the old lines are gone");
    assert!(v.alert.is_none());
}

#[test]
fn a_typed_path_that_cannot_be_a_folder_is_refused_in_the_window() {
    let (mut core, _) = opened();
    let id = view(&core).id;
    for (left, right, why) in [
        ("", r"E:\b", compare::TWO_FOLDERS_TYPED),
        (
            r"D:\a",
            r"\\serveur",
            r"Indiquez un dossier de ce serveur : \\serveur\partage.",
        ),
        (
            r"D:\a|b",
            r"E:\b",
            r#"Un nom ne peut pas contenir \ / : * ? " < > |"#,
        ),
    ] {
        let fx = core.compare_set_paths(id, left, right);
        assert!(fx.compare.is_none(), "{left:?} {right:?}");
        let v = view(&core);
        assert_eq!(v.alert.as_deref(), Some(why));
        assert_eq!(
            (v.left.as_str(), v.right.as_str()),
            (r"D:\a", r"E:\b"),
            "unchanged"
        );
    }
    // compared again, the refusal goes
    assert!(core.compare_run(id).compare.is_some());
    assert!(view(&core).alert.is_none());
}

#[test]
fn a_typed_folder_that_does_not_exist_is_said_as_the_panes_say_it() {
    let (mut core, _) = opened();
    let id = view(&core).id;
    let job = core
        .compare_set_paths(id, r"F:\nulle-part", r"E:\b")
        .compare
        .unwrap();
    core.on_compare_done(
        job.token,
        CompareEnd {
            unreadable_root: Some((Side::Left, ListError::NotFound)),
            unreadable_count: 1,
            ..CompareEnd::default()
        },
    );
    let v = view(&core);
    assert_eq!(
        v.alert.as_deref(),
        Some(r"Ce dossier n'existe plus : F:\nulle-part")
    );
    assert_eq!(
        v.left, r"F:\nulle-part",
        "the window stays on what was typed"
    );
}

#[test]
fn the_end_note_says_what_was_left_aside() {
    let end = |stopped, unreadable, links_not_entered, too_deep| CompareEndView {
        stopped,
        unreadable,
        links_not_entered,
        too_deep,
    };
    assert_eq!(end(false, 0, 0, 0).note(), None);
    assert_eq!(
        end(true, 2, 1, 3).note().as_deref(),
        Some(
            "Comparaison arrêtée : tout n’a pas été vu. 2 emplacements illisibles. \
             1 lien vers un dossier, non suivi. 3 dossiers trop profonds, non ouverts."
        )
    );
    assert_eq!(
        end(false, 1, 2, 1).note().as_deref(),
        Some(
            "1 emplacement illisible. 2 liens vers des dossiers, non suivis. \
             1 dossier trop profond, non ouvert."
        )
    );
    // in the view: none while it runs, the note once it ended
    let (mut core, job) = opened();
    assert_eq!(view(&core).end_note, None);
    core.on_compare_done(
        job.token,
        CompareEnd {
            too_deep: 3,
            ..CompareEnd::default()
        },
    );
    assert_eq!(
        view(&core).end_note.as_deref(),
        Some("3 dossiers trop profonds, non ouverts.")
    );
}

const SERVER: &str = "<s3 c1>/photos";

/// The window open with the left pane on the bucket `photos` of the connection `sauvegardes`
/// (S3) and the right one on `E:\b`.
fn with_server() -> (Core, CompareJob) {
    let settings = Settings {
        session: Session {
            panes: vec![pane(r"D:\a"), pane(r"E:\b")],
            active_pane: 0,
            split: true,
        },
        connections: json!([{ "id": "c1", "name": "sauvegardes", "kind": "s3",
            "region": "eu-west-3", "bucket": "photos", "start": "" }]),
        ..Settings::default()
    };
    let env = Env {
        secrets: Arc::new(MemoryStore::default()),
        offered: &[RemoteKind::S3],
        ..Env::plain()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\a"), env);
    let _ = core.start();
    let tab = tab_view(&core).id;
    let fx = core.connection_open(tab, ConnectionId::Saved(1));
    let attempt = fx.connect[0].attempt;
    let _ = core.on_remote_open(ConnectionId::Saved(1), attempt, Ok(()));
    let job = act(&mut core, Action::CompareFolders)
        .compare
        .expect("a comparison");
    (core, job)
}

#[test]
fn a_servers_folder_is_shown_and_typed_by_its_address() {
    let (mut core, job) = with_server();
    assert_eq!(job.left, PathBuf::from(SERVER));
    let v = view(&core);
    assert_eq!(v.left, "s3://sauvegardes/photos");
    assert_eq!(v.right, r"E:\b");
    // the field left as written is the same folder; another address of the connection too
    let fx = core.compare_set_paths(v.id, &v.left, r"E:\b");
    assert_eq!(fx.compare.unwrap().left, PathBuf::from(SERVER));
    let fx = core.compare_set_paths(v.id, r"E:\b", "s3://sauvegardes/photos/2026/");
    let job = fx.compare.unwrap();
    assert_eq!(job.right, PathBuf::from("<s3 c1>/photos/2026"));
    // a server no pane reaches is refused, nothing opens from the window
    let fx = core.compare_set_paths(v.id, r"E:\b", "s3://ailleurs/x");
    assert!(fx.compare.is_none());
    assert_eq!(
        view(&core).alert.as_deref(),
        Some("Ouvrez d’abord s3://ailleurs/x dans un volet pour le comparer.")
    );
}

#[test]
fn with_a_server_nothing_is_synchronised_and_the_window_says_why() {
    let (mut core, job) = with_server();
    core.on_compare_found(job.token, five(), 10);
    core.on_compare_done(job.token, CompareEnd::default());
    let v = view(&core);
    assert!(!v.can_sync);
    assert!(v.note.ends_with(NO_SYNC_TO_A_SERVER), "{}", v.note);
    assert_eq!(
        v.info,
        ["sauvegardes (S3) : la date comparée est celle du fichier, pas celle de l’envoi."]
    );
    assert!(core.compare_sync(v.id).is_empty());
    assert!(view(&core).confirm.is_none());
    // « Marquer dans les volets » still does
    let fx = core.compare_mark(v.id);
    assert!(!fx.compare_stop);
    assert!(core.snapshot().compare.is_none());
}

#[test]
fn the_dates_read_and_the_bytes_downloaded_are_said_while_comparing() {
    let (mut core, job) = with_server();
    core.on_compare_found(job.token, Vec::new(), 1_240);
    core.on_compare_progress(
        job.token,
        CompareProgress {
            dates: 312,
            dates_total: 640,
            downloaded: 0,
        },
    );
    assert_eq!(
        view(&core).busy.unwrap(),
        format!("Comparaison… 1{NBSP}240 fichiers lus · dates lues sur sauvegardes : 312 sur 640")
    );
}

#[test]
fn a_download_is_asked_for_before_contents_are_compared() {
    let (mut core, job) = with_server();
    let id = view(&core).id;
    let choices = CompareChoices {
        contents: true,
        ..view(&core).options
    };
    let job = core.compare_set(id, choices).compare.unwrap_or(job);
    assert_eq!(job.remote_contents, RemoteContents::Ask);
    let asked = CompareEnd {
        to_download: Some(ToDownload {
            files: 2,
            bytes: 2048,
        }),
        ..CompareEnd::default()
    };
    core.on_compare_done(job.token, asked.clone());
    let v = view(&core);
    let d = v.download.expect("asked");
    assert_eq!(
        d.lead,
        "Pour comparer le contenu, Hold télécharge depuis sauvegardes les fichiers de même \
         taille des deux côtés :"
    );
    assert_eq!(d.amount, format!("2 fichiers, {}.", ko("2,0")));
    assert_eq!(
        d.warning,
        "Ils sont lus puis jetés : rien n’est gardé sur ce PC. Le fournisseur S3 peut facturer \
         ce transfert."
    );
    assert_eq!(d.button, format!("Télécharger {} et comparer", ko("2,0")));
    assert_eq!(
        v.busy.as_deref(),
        Some("Noms et tailles lus. En attente de votre accord pour le contenu.")
    );

    // yes: compared again, the contents read
    let again = core.compare_download(id, true).compare.expect("again");
    assert_eq!(again.remote_contents, RemoteContents::Download);
    assert!(view(&core).download.is_none());

    // no (or « Arrêter »): what was compared stays, « Par contenu » unchecked
    core.on_compare_done(again.token, CompareEnd::default());
    let job = core.compare_run(id).compare.unwrap();
    core.on_compare_done(job.token, asked);
    assert!(core.compare_stop(id).compare.is_none());
    let v = view(&core);
    assert!(v.download.is_none());
    assert!(!v.options.contents);
    assert!(v.busy.is_none());
}

#[test]
fn a_server_lost_is_said_and_its_folder_is_not_counted_as_missing() {
    let (mut core, job) = with_server();
    core.on_compare_found(job.token, five(), 10);
    core.on_compare_done(
        job.token,
        CompareEnd {
            lost: Some(CompareLost {
                side: Side::Left,
                folder: "2026\\Photos".into(),
                more: false,
            }),
            ..CompareEnd::default()
        },
    );
    let v = view(&core);
    assert_eq!(
        v.alert.as_deref(),
        Some("Connexion à sauvegardes perdue : la comparaison s’est arrêtée.")
    );
    assert_eq!(
        v.end_note.as_deref(),
        Some(
            "Incomplet : le dossier Photos n’a pas été lu. Ses fichiers ne sont pas comptés \
             comme absents. « Comparer » reprend tout."
        )
    );
}

#[test]
fn ignoring_the_date_checked_for_a_server_is_not_kept_nor_forced_again() {
    let (mut core, job) = with_server();
    assert!(!job.date_chosen);
    core.on_compare_minute_dates(job.token, Side::Left);
    let v = view(&core);
    assert!(v.options.ignore_date);
    assert_eq!(
        v.info,
        [
            "Les dates de sauvegardes sont à la minute près : « Ignorer la date » a été coché. Vous \
          pouvez le décocher."
        ]
    );
    // another option changed: the box Hold checked is not the person's
    let choices = CompareChoices {
        subfolders: false,
        ..v.options
    };
    let job = core.compare_set(v.id, choices).compare.unwrap();
    assert!(!job.date_chosen);
    assert!(!core.compare_kept.ignore_date);
    // unchecked by the person: their choice, sent with the job
    let choices = CompareChoices {
        ignore_date: false,
        ..view(&core).options
    };
    let job = core.compare_set(v.id, choices).compare.unwrap();
    assert!(job.date_chosen);
    assert!(view(&core).info.iter().all(|l| !l.contains("minute")));
}
