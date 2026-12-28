//! The operations in the state (lot 3, task 5): what they act on, the windows, the queue,
//! the copies window and its indicator, the questions, quitting. The engine is played by
//! hand: a test hands the state what the engine would report.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::tests::{dir, file, listed, names, run_sorts, tab_view, under_cursor};
use super::*;
use crate::format::NBSP;
use crate::keymap::Action;
use crate::listing::{Changed, Changes};
use crate::messages as alerts;
use crate::ops::messages as words;
use crate::ops::queue::Lanes;
use crate::ops::view::{CardState, DialogKind, OpsView, OpsWindow, QuestionView};
use crate::ops::{
    About, Done, Failure, Mode, OnConflict, OpId, Outcome, Progress, Resolve, Stamp, Work,
};

/// The file there, of a conflict.
pub(super) const THERE: Stamp = Stamp {
    dir: false,
    size: 1,
    modified_ms: 0,
    id: Some(7),
};

/// The files the answers were given for; what was there is [`THERE`].
pub(super) fn asked_of(asked: &[About]) -> Vec<PathBuf> {
    assert!(asked.iter().all(|a| a.there == THERE), "{asked:?}");
    asked.iter().map(|a| a.source.clone()).collect()
}

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

/// A clock the test moves by hand.
pub(super) fn clocked(core: &mut Core) -> Arc<Mutex<Instant>> {
    let at = Arc::new(Mutex::new(Instant::now()));
    let read = at.clone();
    core.set_clock(Arc::new(move || *read.lock().unwrap()));
    at
}

pub(super) fn advance(clock: &Mutex<Instant>, ms: u64) {
    *clock.lock().unwrap() += Duration::from_millis(ms);
}

/// `D:\x` with `..`, a folder and three files.
pub(super) fn sample() -> Core {
    listed(
        r"D:\x",
        vec![
            dir("docs"),
            file("a.txt", 1),
            file("b.txt", 2),
            file("c.txt", 3),
        ],
    )
}

pub(super) fn ops(core: &Core) -> OpsView {
    core.snapshot().ops
}

fn dialog(core: &Core) -> crate::ops::view::DialogView {
    core.snapshot().dialog.expect("a window is open")
}

fn sources_of(work: &Work) -> Vec<String> {
    match work {
        Work::Transfer { sources, .. }
        | Work::Duplicate { sources, .. }
        | Work::Recycle { sources }
        | Work::Delete { sources, .. } => sources.iter().map(|s| s.name.clone()).collect(),
        other => panic!("no sources: {other:?}"),
    }
}

/// The destinations `fx` asks about will do: what the operations then start.
pub(super) fn looked(core: &mut Core, mut fx: Effects) -> Effects {
    for job in std::mem::take(&mut fx.dest_checks) {
        fx.merge(core.on_dest_check(job.check, None));
    }
    fx
}

/// F5 with `dest` typed: the job of the copy started.
pub(super) fn copy_to(core: &mut Core, dest: &str) -> OpJob {
    act(core, Action::CopyToOther);
    let fx = core.dialog_submit(dest, OnConflict::Ask, false, core.dialog_shown());
    let fx = looked(core, fx);
    fx.ops.into_iter().next().expect("an operation started")
}

/// A copy started, its lanes given (disk 1), running.
pub(super) fn running_copy(core: &mut Core, dest: &str, disk: u32) -> OpId {
    let job = copy_to(core, dest);
    let fx = core.on_op_lanes(
        job.id,
        Lanes {
            disks: vec![disk],
            network: false,
            connections: Vec::new(),
        },
    );
    assert!(fx.op_run.contains(&job.id));
    job.id
}

fn marked_names(core: &Core) -> Vec<String> {
    let v = tab_view(core);
    let rows = core.rows(v.id, v.generation, 0, 10_000).unwrap().rows;
    names(core)
        .into_iter()
        .zip(rows)
        .filter(|(_, r)| r.6 & crate::rows::MARKED != 0)
        .map(|(n, _)| n)
        .collect()
}

// ---- what an operation acts on ----------------------------------------------------------

#[test]
fn selection_is_shown_marks_else_cursor_never_parent() {
    let mut core = sample();
    assert_eq!(under_cursor(&core), "..");
    let (p, t) = core.active();
    assert!(core.selection(p, t).is_empty(), "`..` never");
    assert!(act(&mut core, Action::CopyToOther).is_empty());
    assert!(
        core.snapshot().dialog.is_none(),
        "nothing to copy: no window"
    );
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    let names: Vec<String> = core.selection(p, t).into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["a.txt"], "the cursor's entry");
    act(&mut core, Action::MarkNoSize);
    act(&mut core, Action::Down);
    act(&mut core, Action::MarkNoSize);
    let picked = core.selection(p, t);
    let names: Vec<&str> = picked.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["a.txt", "c.txt"], "the marks, not the cursor");
    assert_eq!(picked[0].path, PathBuf::from(r"D:\x\a.txt"));
    assert!(!picked[0].is_dir);
}

#[test]
fn hidden_by_filter_not_taken() {
    let mut core = sample();
    act(&mut core, Action::MarkAll);
    let tab = tab_view(&core).id;
    let fx = core.quick_filter(tab, "a");
    run_sorts(&mut core, &fx);
    let (p, t) = core.active();
    let names: Vec<String> = core.selection(p, t).into_iter().map(|s| s.name).collect();
    assert_eq!(
        names,
        ["a.txt"],
        "b.txt, c.txt and docs are hidden: not taken"
    );
    act(&mut core, Action::Delete);
    assert_eq!(dialog(&core).text, "Envoyer « a.txt » à la corbeille ?");
}

#[test]
fn marks_cleared_when_started() {
    let mut core = sample();
    act(&mut core, Action::MarkAll);
    let tab = tab_view(&core).id;
    let fx = core.quick_filter(tab, "a");
    run_sorts(&mut core, &fx);
    act(&mut core, Action::CopyToOther);
    // a refusal: the marks stay
    core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown());
    assert!(core.snapshot().dialog.is_some());
    let fx = core.dialog_submit(
        r"E:\Sauvegarde",
        OnConflict::Ask,
        false,
        core.dialog_shown(),
    );
    looked(&mut core, fx);
    assert!(core.snapshot().dialog.is_none());
    let fx = core.quick_filter(tab, "");
    run_sorts(&mut core, &fx);
    assert_eq!(
        marked_names(&core),
        ["docs", "b.txt", "c.txt"],
        "only the sources' marks go; those the filter hid stay"
    );
}

// ---- the windows --------------------------------------------------------------------------

#[test]
fn copy_window_texts_field_and_refusals() {
    let mut core = sample();
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    act(&mut core, Action::CopyToOther);
    let d = dialog(&core);
    assert_eq!(d.kind, DialogKind::Copy);
    assert_eq!(d.title, "Copier");
    assert_eq!(d.text, "Copier « a.txt » vers :");
    let field = d.field.unwrap();
    assert_eq!(
        field.value, r"D:\x\",
        "the other pane's folder (one pane: its own)"
    );
    assert_eq!(field.select, [0, 5], "all selected");
    assert_eq!(d.on_conflict, Some(OnConflict::Ask));
    assert_eq!(
        (d.button.as_str(), d.cancel.as_str()),
        ("Copier", "Annuler")
    );
    core.dialog_submit("E:\\a*b", OnConflict::Ask, false, core.dialog_shown());
    assert_eq!(
        dialog(&core).refusal.as_deref(),
        Some(r#"Un nom ne peut pas contenir \ / : * ? " < > |"#)
    );
    core.dialog_cancel(core.dialog_shown());
    assert!(core.snapshot().dialog.is_none());
    act(&mut core, Action::MarkAll);
    act(&mut core, Action::MoveToOther);
    assert_eq!(dialog(&core).text, "Déplacer 4 éléments vers :");
    core.dialog_submit(
        r"D:\x\docs\sous",
        OnConflict::Ask,
        false,
        core.dialog_shown(),
    );
    assert_eq!(
        dialog(&core).refusal.as_deref(),
        Some("Impossible de déplacer « docs » dans lui-même.")
    );
    core.dialog_submit(r"D:\x", OnConflict::Ask, false, core.dialog_shown());
    assert_eq!(
        dialog(&core).refusal.as_deref(),
        Some("Ces éléments sont déjà dans ce dossier.")
    );
}

#[test]
fn copy_window_offers_the_hidden_other_pane() {
    let mut core = sample();
    act(&mut core, Action::TwoPanes);
    let right = core.snapshot().panes[1].tab.id;
    core.navigate(right, r"E:\Sauvegarde");
    act(&mut core, Action::TwoPanes);
    assert_eq!(core.snapshot().panes.len(), 1, "hidden");
    act(&mut core, Action::Last);
    act(&mut core, Action::CopyToOther);
    assert_eq!(dialog(&core).field.unwrap().value, r"E:\Sauvegarde\");
    let fx = core.dialog_submit(
        r"E:\Sauvegarde\",
        OnConflict::Replace,
        true,
        core.dialog_shown(),
    );
    let fx = looked(&mut core, fx);
    let job = &fx.ops[0];
    assert!(!job.short);
    match &job.work {
        Work::Transfer {
            mode,
            dest,
            on_conflict,
            ..
        } => {
            assert_eq!(*mode, Mode::Copy);
            assert_eq!(dest, &PathBuf::from(r"E:\Sauvegarde"));
            assert_eq!(*on_conflict, OnConflict::Replace);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn copy_to_its_own_folder_duplicates() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let job = copy_to(&mut core, r"D:\x\");
    assert_eq!(
        job.work,
        Work::Duplicate {
            sources: vec![crate::ops::Source::new(
                std::path::Path::new(r"D:\x"),
                "c.txt",
                false
            )],
            name: None
        }
    );
}

#[test]
fn duplicate_one_opens_a_window_many_go_at_once() {
    let mut core = listed(
        r"D:\x",
        vec![file("rapport.pdf", 1), file("rapport (2).pdf", 1)],
    );
    act(&mut core, Action::Last);
    assert_eq!(under_cursor(&core), "rapport.pdf");
    act(&mut core, Action::Duplicate);
    let d = dialog(&core);
    assert_eq!(d.kind, DialogKind::Duplicate);
    assert_eq!(
        (d.title.as_str(), d.text.as_str()),
        ("Dupliquer", "Nom de la copie :")
    );
    let field = d.field.unwrap();
    assert_eq!(field.value, "rapport (3).pdf");
    assert_eq!(field.select, [0, 11], "the name without its extension");
    core.dialog_submit(
        "rapport (2).pdf",
        OnConflict::Ask,
        false,
        core.dialog_shown(),
    );
    assert_eq!(
        dialog(&core).refusal.as_deref(),
        Some("« rapport (2).pdf » existe déjà ici.")
    );
    let fx = core.dialog_submit("copie.pdf", OnConflict::Ask, false, core.dialog_shown());
    assert!(matches!(&fx.ops[0].work, Work::Duplicate { name: Some(n), .. } if n == "copie.pdf"));
    act(&mut core, Action::MarkAll);
    let fx = act(&mut core, Action::Duplicate);
    assert!(core.snapshot().dialog.is_none(), "several: no window");
    assert_eq!(sources_of(&fx.ops[0].work).len(), 2);
    assert!(marked_names(&core).is_empty());
}

#[test]
fn new_folder_and_new_file_windows() {
    let mut core = sample();
    act(&mut core, Action::NewFolder);
    let d = dialog(&core);
    assert_eq!(
        (d.title.as_str(), d.text.as_str(), d.button.as_str()),
        ("Nouveau dossier", "Nom du dossier :", "Créer")
    );
    let field = d.field.unwrap();
    assert_eq!(
        (field.value.as_str(), field.select),
        ("Nouveau dossier", [0, 15])
    );
    core.dialog_submit("docs", OnConflict::Ask, false, core.dialog_shown());
    assert_eq!(
        dialog(&core).refusal.as_deref(),
        Some("« docs » existe déjà ici.")
    );
    // `docs\b` makes b in docs, which exists
    let fx = core.dialog_submit(r"docs\b\c", OnConflict::Ask, false, core.dialog_shown());
    assert_eq!(
        fx.ops[0],
        OpJob {
            id: fx.ops[0].id,
            work: Work::NewFolder {
                path: PathBuf::from(r"D:\x\docs\b\c")
            },
            short: true,
            quiet: false
        },
        "made at once, outside the queue"
    );
    act(&mut core, Action::NewFile);
    let d = dialog(&core);
    assert_eq!(
        (d.title.as_str(), d.text.as_str()),
        ("Nouveau fichier texte", "Nom du fichier :")
    );
    assert_eq!(d.field.unwrap().select, [0, 7], "« nouveau » selected");
    core.dialog_submit(r"a\b.txt", OnConflict::Ask, false, core.dialog_shown());
    assert!(dialog(&core).refusal.is_some(), "no `\\` in a file's name");
    core.dialog_submit("CON", OnConflict::Ask, false, core.dialog_shown());
    assert_eq!(
        dialog(&core).refusal.as_deref(),
        Some("« CON » est un nom réservé par Windows.")
    );
    let fx = core.dialog_submit("notes.txt", OnConflict::Ask, false, core.dialog_shown());
    assert_eq!(
        fx.ops[0].work,
        Work::NewFile {
            path: PathBuf::from(r"D:\x\notes.txt")
        }
    );
}

#[test]
fn delete_windows_and_what_the_bin_refuses() {
    let mut core = sample();
    act(&mut core, Action::MarkAll);
    let fx = act(&mut core, Action::Delete);
    let d = dialog(&core);
    assert_eq!(
        (d.title.as_str(), d.button.as_str()),
        ("Supprimer", "Corbeille")
    );
    assert_eq!(d.text, "Envoyer 4 éléments à la corbeille ?");
    assert!(!d.danger);
    let check = fx.bin_checks[0].clone();
    assert_eq!(check.paths.len(), 4);
    // the bin refuses docs: said before asking, then two operations
    core.on_bin_check(check.check, vec![PathBuf::from(r"D:\x\docs")]);
    let d = dialog(&core);
    assert_eq!(d.text, "Envoyer 3 éléments à la corbeille ?");
    assert_eq!(
        d.note.as_deref(),
        Some(
            "Ces éléments ne peuvent pas aller à la corbeille : ils seront supprimés définitivement."
        )
    );
    assert_eq!(d.names, ["docs"]);
    let fx = core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown());
    assert_eq!(fx.ops.len(), 2);
    assert!(matches!(&fx.ops[0].work, Work::Recycle { sources } if sources.len() == 3));
    assert!(matches!(&fx.ops[1].work, Work::Delete { sources, .. } if sources[0].name == "docs"));
    // a late check is dropped
    act(&mut core, Action::Last);
    act(&mut core, Action::Delete);
    core.on_bin_check(check.check, vec![PathBuf::from(r"D:\x\c.txt")]);
    assert_eq!(dialog(&core).button, "Corbeille");
    // all refused: « Supprimer définitivement »
    let check = act(&mut core, Action::Delete).bin_checks[0].check;
    core.on_bin_check(check, vec![PathBuf::from(r"D:\x\c.txt")]);
    let d = dialog(&core);
    assert_eq!(
        (d.title.as_str(), d.button.as_str(), d.danger),
        ("Supprimer définitivement", "Supprimer", true)
    );
    // Shift Delete always asks, and says it does not undo
    core.dialog_cancel(core.dialog_shown());
    act(&mut core, Action::DeletePermanent);
    let d = dialog(&core);
    assert_eq!(
        d.text,
        "Supprimer définitivement « c.txt » ? Cette suppression ne s'annule pas."
    );
    assert!(d.danger);
    let fx = core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown());
    assert!(matches!(&fx.ops[0].work, Work::Delete { .. }));
}

/// « Corbeille » pressed on the window the view showed, while the bin's answer turned items
/// to a permanent deletion: nothing is deleted for good; the window stays, saying so, and a
/// press on it then does what it says.
#[test]
fn a_permanent_deletion_the_view_never_showed_is_not_done() {
    let mut core = sample();
    act(&mut core, Action::MarkAll);
    let check = act(&mut core, Action::Delete).bin_checks[0].check;
    let seen = dialog(&core);
    assert_eq!(seen.button, "Corbeille");
    core.on_bin_check(check, vec![PathBuf::from(r"D:\x\docs")]);
    let fx = core.dialog_submit("", OnConflict::Ask, false, seen.shown);
    assert!(fx.ops.is_empty(), "{:?}", fx.ops);
    let now = dialog(&core);
    assert_ne!(now.shown, seen.shown);
    assert_eq!(now.names, ["docs"]);
    let fx = core.dialog_submit("", OnConflict::Ask, false, now.shown);
    assert!(matches!(&fx.ops[1].work, Work::Delete { sources, .. } if sources[0].name == "docs"));
    // a bin that refuses nothing changes nothing the window says
    act(&mut core, Action::MarkAll);
    let check = act(&mut core, Action::Delete).bin_checks[0].check;
    let seen = dialog(&core);
    core.on_bin_check(check, Vec::new());
    let fx = core.dialog_submit("", OnConflict::Ask, false, seen.shown);
    assert!(matches!(&fx.ops[..], [op] if matches!(op.work, Work::Recycle { .. })));
}

// ---- rename in the list --------------------------------------------------------------------

/// F2 as the keyboard sends it, through Hold's default keys (List context).
pub(super) fn f2(core: &mut Core) -> Effects {
    let press = crate::keymap::KeyPress {
        key: "F2".into(),
        code: "F2".into(),
        ..crate::keymap::KeyPress::default()
    };
    let action = crate::keymap::match_key(
        &crate::keymap::default_keymap(crate::keymap::KeyScheme::Hold),
        &press,
    );
    assert_eq!(action, Some(Action::RenameInPlace));
    act(core, Action::RenameInPlace)
}

#[test]
fn f2_renames_in_a_folder_and_no_longer_refreshes() {
    let mut core = sample();
    act(&mut core, Action::Down);
    let fx = f2(&mut core);
    assert!(fx.list.is_empty(), "no listing: F2 is not Refresh any more");
    let r = tab_view(&core).rename.expect("the field");
    assert_eq!((r.row, r.value.as_str()), (1, "docs"));
}

#[test]
fn rename_in_the_list() {
    let mut core = sample();
    act(&mut core, Action::Down);
    act(&mut core, Action::RenameInPlace);
    let r = tab_view(&core).rename.expect("the field");
    assert_eq!((r.row, r.value.as_str(), r.select), (1, "docs", [0, 4]));
    let tab = tab_view(&core).id;
    // unchanged: closes, nothing done
    assert!(core.rename_commit(tab, "docs", false).ops.is_empty());
    assert!(tab_view(&core).rename.is_none());
    act(&mut core, Action::Down);
    act(&mut core, Action::RenameInPlace);
    assert_eq!(tab_view(&core).rename.unwrap().select, [0, 1], "the stem");
    core.rename_commit(tab, "b.txt", false);
    assert_eq!(
        tab_view(&core).rename.unwrap().refusal.as_deref(),
        Some("« b.txt » existe déjà ici.")
    );
    core.rename_commit(tab, "a.", false);
    assert_eq!(
        tab_view(&core).rename.unwrap().refusal.as_deref(),
        Some("Un nom ne peut pas finir par un point ou une espace.")
    );
    // a change of case alone renames; Tab goes on to the next row
    let fx = core.rename_commit(tab, "A.txt", true);
    assert_eq!(
        fx.ops[0].work,
        Work::Rename {
            from: PathBuf::from(r"D:\x\a.txt"),
            to: PathBuf::from(r"D:\x\A.txt")
        }
    );
    assert!(fx.ops[0].short);
    assert_eq!(tab_view(&core).rename.unwrap().value, "b.txt");
    core.rename_cancel(tab);
    assert!(tab_view(&core).rename.is_none());
    // another action closes it
    act(&mut core, Action::RenameInPlace);
    act(&mut core, Action::Up);
    assert!(tab_view(&core).rename.is_none());
}

#[test]
fn renamed_entry_takes_the_cursor_and_failure_alerts() {
    let mut core = sample();
    act(&mut core, Action::Last);
    act(&mut core, Action::RenameInPlace);
    let tab = tab_view(&core).id;
    let job = core.rename_commit(tab, "z.txt", false).ops.remove(0);
    core.on_op_done(
        job.id,
        Outcome {
            done: vec![Done::Renamed {
                from: PathBuf::from(r"D:\x\c.txt"),
                to: PathBuf::from(r"D:\x\z.txt"),
            }],
            ..Outcome::default()
        },
    );
    act(&mut core, Action::First);
    // the watch brings the new name
    let w = core.watches().into_iter().find(|w| w.tab == tab).unwrap();
    core.on_changes(
        w.tab,
        w.epoch,
        Changes::Names {
            changed: vec![
                Changed {
                    name: "c.txt".into(),
                    entry: None,
                },
                Changed {
                    name: "z.txt".into(),
                    entry: Some(file("z.txt", 3)),
                },
            ],
            renamed: Vec::new(),
        },
    );
    assert_eq!(under_cursor(&core), "z.txt");
    // Windows refuses: the alert line
    act(&mut core, Action::RenameInPlace);
    let job = core.rename_commit(tab, "y.txt", false).ops.remove(0);
    core.on_op_done(
        job.id,
        Outcome {
            failed: vec![Failure {
                name: "z.txt".into(),
                message: "Accès refusé.".into(),
                check: None,
            }],
            ..Outcome::default()
        },
    );
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "Impossible de renommer « z.txt » : Accès refusé."
    );
}

// ---- the queue ----------------------------------------------------------------------------

#[test]
fn short_ops_skip_queue() {
    let mut core = sample();
    act(&mut core, Action::NewFolder);
    let fx = core.dialog_submit("neuf", OnConflict::Ask, false, core.dialog_shown());
    assert!(fx.ops[0].short);
    act(&mut core, Action::Last);
    act(&mut core, Action::MoveToOther);
    let fx = core.dialog_submit(r"D:\ailleurs", OnConflict::Ask, false, core.dialog_shown());
    let fx = looked(&mut core, fx);
    assert!(fx.ops[0].short, "a move on the same volume is a rename");
    act(&mut core, Action::MoveToOther);
    let fx = core.dialog_submit(r"E:\ailleurs", OnConflict::Ask, false, core.dialog_shown());
    let fx = looked(&mut core, fx);
    assert!(!fx.ops[0].short, "to another volume: the queue");
    let id = fx.ops[0].id;
    let fx = core.on_op_lanes(
        id,
        Lanes {
            disks: vec![0, 1],
            network: false,
            connections: Vec::new(),
        },
    );
    assert_eq!(fx.op_run, [id]);
}

#[test]
fn queue_runs_by_lanes_and_says_why_one_waits() {
    let mut core = sample();
    let clock = clocked(&mut core);
    act(&mut core, Action::Last);
    let first = running_copy(&mut core, r"E:\a", 1);
    let second = copy_to(&mut core, r"E:\b");
    let fx = core.on_op_lanes(
        second.id,
        Lanes {
            disks: vec![1],
            network: false,
            connections: Vec::new(),
        },
    );
    assert!(fx.op_run.is_empty(), "the same disk: it waits");
    advance(&clock, 700);
    core.tick_ops();
    let v = ops(&core);
    assert_eq!(v.waiting.len(), 1);
    assert_eq!(v.waiting[0].detail, "après la copie en cours");
    assert_eq!(v.waiting[0].status, "en attente");
    assert_eq!(v.waiting_button.as_deref(), Some("File d'attente (1)"));
    assert_eq!(v.header, "Copies · 1 sur 2");
    // cancel the waiting one: it leaves, its card with it
    let fx = core.op_cancel(second.id);
    assert_eq!(fx.op_control, [(second.id, OpControl::Cancel)]);
    assert!(ops(&core).waiting.is_empty());
    let fx = core.on_op_done(first, Outcome::default());
    assert!(fx.op_run.is_empty());
}

#[test]
fn pause_resume_and_pause_all() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let a = running_copy(&mut core, r"E:\a", 1);
    let b = running_copy(&mut core, r"F:\b", 2);
    let fx = act(&mut core, Action::PauseAll);
    assert_eq!(
        fx.op_control,
        [(a, OpControl::Pause), (b, OpControl::Pause)]
    );
    let fx = core.op_resume(a);
    assert_eq!(fx.op_control, [(a, OpControl::Resume)]);
    // not all paused: Ctrl Alt P pauses the one running
    let fx = act(&mut core, Action::PauseAll);
    assert_eq!(fx.op_control, [(a, OpControl::Pause)]);
    let fx = act(&mut core, Action::PauseAll);
    assert_eq!(
        fx.op_control,
        [(a, OpControl::Resume), (b, OpControl::Resume)],
        "all paused: all resumed"
    );
    let fx = act(&mut core, Action::CancelCurrent);
    assert_eq!(fx.op_control, [(a, OpControl::Cancel)]);
}

// ---- the copies window and the indicator ---------------------------------------------------

#[test]
fn window_opens_after_600ms_only() {
    let mut core = sample();
    let clock = clocked(&mut core);
    act(&mut core, Action::Last);
    let id = running_copy(&mut core, r"E:\Sauvegarde", 1);
    advance(&clock, 500);
    core.tick_ops();
    assert_eq!(ops(&core).window, OpsWindow::Closed);
    assert!(ops(&core).cards.is_empty());
    advance(&clock, 100);
    assert!(core.tick_ops());
    let v = ops(&core);
    assert_eq!(v.window, OpsWindow::Open);
    assert_eq!(v.cards.len(), 1);
    assert_eq!(v.cards[0].title, r"c.txt → E:\Sauvegarde");
    assert_eq!(v.cards[0].detail, "préparation…");
    // a short one never shows
    let mut quick = sample();
    let clock = clocked(&mut quick);
    act(&mut quick, Action::Last);
    let q = running_copy(&mut quick, r"E:\x", 1);
    advance(&clock, 300);
    quick.on_op_done(q, Outcome::default());
    advance(&clock, 600);
    quick.tick_ops();
    assert_eq!(ops(&quick).window, OpsWindow::Closed);
    assert!(ops(&quick).cards.is_empty());
    let _ = id;
}

#[test]
fn running_card_speed_time_left_and_pause() {
    let mut core = sample();
    let clock = clocked(&mut core);
    act(&mut core, Action::Last);
    let id = running_copy(&mut core, r"E:\Sauvegarde", 1);
    let mib = 1024 * 1024;
    for i in 0..=10u64 {
        if i > 0 {
            advance(&clock, 500);
        }
        core.on_op_progress(
            id,
            Progress {
                planning: false,
                bytes: i * 92 * mib,
                total_bytes: 9_000 * mib,
                items: 0,
                total_items: 10,
                verifying: None,
            },
        );
    }
    let card = ops(&core).cards[0].clone();
    assert_eq!(card.state, CardState::Running);
    assert_eq!(card.percent, 10);
    assert_eq!(card.status, format!("10{NBSP}%"));
    assert!(
        card.detail.starts_with(&format!("184{NBSP}Mo/s · encore ")),
        "{}",
        card.detail
    );
    core.op_pause(id);
    let card = ops(&core).cards[0].clone();
    assert_eq!(
        (card.state, card.detail.as_str()),
        (CardState::Paused, "en pause")
    );
}

#[test]
fn running_card_says_the_limit_then_the_check() {
    let mut core = sample();
    let clock = clocked(&mut core);
    act(&mut core, Action::Last);
    core.apply_setting(crate::state::SettingChange::SpeedLimit(Some(20)));
    let id = running_copy(&mut core, r"E:\Sauvegarde", 1);
    let mib = 1024 * 1024;
    for i in 0..=10u64 {
        if i > 0 {
            advance(&clock, 500);
        }
        core.on_op_progress(
            id,
            Progress {
                bytes: i * 10 * mib,
                total_bytes: 1_000 * mib,
                ..Progress::default()
            },
        );
    }
    let card = ops(&core).cards[0].clone();
    assert!(
        card.detail
            .starts_with(&format!("20{NBSP}Mo/s, limitée · encore ")),
        "{}",
        card.detail
    );
    core.on_op_progress(
        id,
        Progress {
            verifying: Some(385),
            ..Progress::default()
        },
    );
    let card = ops(&core).cards[0].clone();
    assert_eq!(card.percent, 38);
    assert_eq!(card.detail, format!("Vérification · 38{NBSP}%"));
    // no limit: the speed alone
    core.apply_setting(crate::state::SettingChange::SpeedLimit(None));
    core.on_op_progress(
        id,
        Progress {
            bytes: 500 * mib,
            total_bytes: 1_000 * mib,
            ..Progress::default()
        },
    );
    advance(&clock, 500);
    let card = ops(&core).cards[0].clone();
    assert!(!card.detail.contains("limitée"), "{}", card.detail);
}

#[test]
fn done_card_stays_4s() {
    let mut core = sample();
    let clock = clocked(&mut core);
    act(&mut core, Action::Last);
    let id = running_copy(&mut core, r"E:\Sauvegarde", 1);
    advance(&clock, 700);
    core.tick_ops();
    core.on_op_done(id, Outcome::default());
    let card = ops(&core).cards[0].clone();
    assert_eq!(card.state, CardState::Done);
    assert_eq!(card.status, "fini");
    assert_eq!(card.detail, r"Copié : c.txt → E:\Sauvegarde");
    assert_eq!(card.percent, 100);
    advance(&clock, 3_900);
    core.tick_ops();
    assert_eq!(ops(&core).cards.len(), 1);
    advance(&clock, 200);
    core.tick_ops();
    let v = ops(&core);
    assert!(v.cards.is_empty());
    assert_eq!(
        v.window,
        OpsWindow::Closed,
        "its last card gone, the window closes"
    );
}

/// Recette S3 5.12: a move from a server that cannot delete on a condition keeps its sources; its
/// card says so with « Supprimer les sources… » and stays until « Fermer », however short it ran.
#[test]
fn a_move_that_kept_its_sources_keeps_its_card() {
    let mut core = sample();
    let clock = clocked(&mut core);
    act(&mut core, Action::Last);
    let id = running_copy(&mut core, r"E:\Sauvegarde", 1);
    // (two small files: done before the card would show)
    advance(&clock, 100);
    core.on_op_done(
        id,
        Outcome {
            kept_sources: vec![
                PathBuf::from("<s3 c1>/photos/a.jpg"),
                PathBuf::from("<s3 c1>/photos/b.jpg"),
            ],
            ..Outcome::default()
        },
    );
    core.tick_ops();
    let card = ops(&core).cards[0].clone();
    assert_eq!(card.state, CardState::Done);
    assert!(card.close, "« Fermer »");
    assert!(
        card.end
            .as_deref()
            .unwrap()
            .starts_with("Copie faite. Les 2 sources sur "),
        "{:?}",
        card.end
    );
    assert_eq!(card.actions.len(), 1);
    assert!(
        card.actions[0]
            .label
            .starts_with("Supprimer les sources sur ")
    );
    advance(&clock, 60_000);
    core.tick_ops();
    assert_eq!(ops(&core).cards.len(), 1, "until « Fermer »");
}

/// Old files a replacement kept on a server have their section in Paramètres: the card goes
/// after 4 s, as before (lead, on the review of recette S3 5.12).
#[test]
fn a_copy_that_kept_old_files_only_goes_after_4s() {
    let mut core = sample();
    let clock = clocked(&mut core);
    act(&mut core, Action::Last);
    let id = running_copy(&mut core, r"E:\Sauvegarde", 1);
    advance(&clock, 700);
    core.tick_ops();
    core.on_op_done(
        id,
        Outcome {
            kept_old: vec![PathBuf::from("<sftp c1>/var/www/.index.php.hold-3-ancien")],
            ..Outcome::default()
        },
    );
    core.tick_ops();
    assert_eq!(ops(&core).cards.len(), 1);
    advance(&clock, 4_100);
    core.tick_ops();
    assert!(ops(&core).cards.is_empty());
}

#[test]
fn minimized_stays_minimized_for_new_ops() {
    let mut core = sample();
    let clock = clocked(&mut core);
    act(&mut core, Action::Last);
    running_copy(&mut core, r"E:\a", 1);
    advance(&clock, 700);
    core.tick_ops();
    core.ops_window(OpsWindow::Minimized);
    assert_eq!(ops(&core).window, OpsWindow::Minimized);
    running_copy(&mut core, r"F:\b", 2);
    advance(&clock, 700);
    core.tick_ops();
    let v = ops(&core);
    assert_eq!(v.window, OpsWindow::Minimized);
    assert_eq!(v.cards.len(), 2);
    assert!(v.indicator.is_some());
    // Ctrl J shows it, and tucks it away again
    act(&mut core, Action::ShowQueue);
    assert_eq!(ops(&core).window, OpsWindow::Open);
    assert!(
        ops(&core).indicator.is_none(),
        "the indicator only while tucked away"
    );
    act(&mut core, Action::ShowQueue);
    assert_eq!(ops(&core).window, OpsWindow::Minimized);
}

/// A move that would lose files' extra data asks; a copy that left it says so in the alert line.
#[test]
fn the_extra_data_a_disk_cannot_keep() {
    for anyway in [true, false] {
        let mut core = sample();
        act(&mut core, Action::Last);
        let a = running_copy(&mut core, r"E:\a", 1);
        core.on_op_streams(a, 3, "E:");
        let text = words::streams_text(3, "E:");
        assert_eq!(
            ops(&core).question,
            Some(QuestionView::Streams { op: a, text })
        );
        // (another question's answer is not one)
        assert!(core.answer_room(a, Some(RoomChoice::Anyway)).is_empty());
        let fx = core.answer_streams(a, anyway);
        if anyway {
            assert_eq!(fx.op_answers, [(a, OpAnswer::Streams)]);
        } else {
            assert_eq!(fx.op_answers, []);
            assert_eq!(fx.op_control, [(a, OpControl::Cancel)]);
        }
        assert_eq!(ops(&core).question, None);
    }
    let mut core = sample();
    act(&mut core, Action::Last);
    let a = running_copy(&mut core, r"E:\a", 1);
    let said = words::streams_not_copied(1, "E:");
    core.on_op_done(
        a,
        Outcome {
            no_streams: Some(said.clone()),
            ..Outcome::default()
        },
    );
    let (p, t) = core.active();
    assert_eq!(core.tab(p, t).alert, Some(alerts::sentence(&said)));
}

/// The extra data a server cannot keep (issue 6, design-ux (a)): the validated texts, with the
/// connection's name where a disk's is; a path on a server and an unknown connection stay.
#[test]
fn the_extra_data_a_server_cannot_keep_names_its_connection() {
    let mut core = sample();
    let (c1, _) = core
        .connection_create(super::session_tests::vps(), None)
        .unwrap();
    let server = crate::remote::RemoteLocation {
        kind: crate::remote::RemoteKind::Sftp,
        connection: c1,
        path: String::new(),
    }
    .to_path()
    .unwrap();
    let server = server.to_str().unwrap();
    assert_eq!(
        core.connections_named(&format!("{server} ne peut pas")),
        "vps-prod ne peut pas"
    );
    let kept = format!("{server}/var/www et <sftp c9> et a < b");
    assert_eq!(core.connections_named(&kept), kept);
    act(&mut core, Action::Last);
    let a = running_copy(&mut core, r"E:\a", 1);
    core.on_op_streams(a, 3, server);
    assert_eq!(
        ops(&core).question,
        Some(QuestionView::Streams {
            op: a,
            text: words::streams_text(3, "vps-prod"),
        })
    );
    core.on_op_done(
        a,
        Outcome {
            no_streams: Some(words::streams_not_copied(1, server)),
            ..Outcome::default()
        },
    );
    let (p, t) = core.active();
    assert_eq!(
        core.tab(p, t).alert,
        Some(alerts::sentence(&words::streams_not_copied(1, "vps-prod")))
    );
}

#[test]
fn reopens_for_question_and_error() {
    let mut core = sample();
    let clock = clocked(&mut core);
    act(&mut core, Action::Last);
    let a = running_copy(&mut core, r"E:\a", 1);
    advance(&clock, 700);
    core.tick_ops();
    core.ops_window(OpsWindow::Minimized);
    core.on_op_room(a, 13_314_398_618, 3_328_599_654, "E:");
    let v = ops(&core);
    assert_eq!(v.window, OpsWindow::Open, "a question reopens it");
    assert_eq!(
        v.question,
        Some(QuestionView::Room {
            op: a,
            text: format!("Il faut 12,4{NBSP}Go sur E: ; 3,1{NBSP}Go sont libres.")
        })
    );
    let fx = core.answer_room(a, Some(RoomChoice::Anyway));
    assert_eq!(fx.op_answers, [(a, OpAnswer::Room(RoomChoice::Anyway))]);
    core.ops_window(OpsWindow::Minimized);
    core.on_op_done(
        a,
        Outcome {
            failed: vec![
                Failure {
                    name: "x".into(),
                    message: "Accès refusé.".into(),
                    check: None,
                };
                3
            ],
            ..Outcome::default()
        },
    );
    let v = ops(&core);
    assert_eq!(v.window, OpsWindow::Open, "an error reopens it");
    let card = &v.cards[0];
    assert_eq!(
        (card.state, card.status.as_str(), card.detail.as_str()),
        (CardState::Errors, "erreurs", "3 éléments non copiés")
    );
    assert_eq!(card.errors.len(), 3);
    advance(&clock, 60_000);
    core.tick_ops();
    assert_eq!(ops(&core).cards.len(), 1, "an error stays until « Fermer »");
    core.op_dismiss(a);
    assert!(ops(&core).cards.is_empty());
    // nothing could be done
    let b = running_copy(&mut core, r"E:\b", 1);
    core.on_op_done(
        b,
        Outcome {
            fatal: Some("Le chemin d'accès spécifié est introuvable.".into()),
            ..Outcome::default()
        },
    );
    assert_eq!(
        ops(&core).cards[0].detail,
        "Impossible de copier : Le chemin d'accès spécifié est introuvable."
    );
}

#[test]
fn indicator_sums_running_ops_and_counts_waiting() {
    let mut core = sample();
    let clock = clocked(&mut core);
    act(&mut core, Action::Last);
    let a = running_copy(&mut core, r"E:\a", 1);
    let b = running_copy(&mut core, r"F:\b", 2);
    for c in 0..2 {
        let w = copy_to(&mut core, &format!(r"E:\w{c}"));
        core.on_op_lanes(
            w.id,
            Lanes {
                disks: vec![1],
                network: false,
                connections: Vec::new(),
            },
        );
    }
    let progress = |bytes, total_bytes| Progress {
        planning: false,
        bytes,
        total_bytes,
        items: 0,
        total_items: 0,
        verifying: None,
    };
    core.on_op_progress(a, progress(60, 100));
    core.on_op_progress(b, progress(64, 100));
    advance(&clock, 700);
    core.tick_ops();
    core.ops_window(OpsWindow::Minimized);
    let i = ops(&core).indicator.expect("tucked away");
    assert_eq!(i.percent, 62);
    assert_eq!(i.percent_text, format!("62{NBSP}%"));
    assert_eq!(i.more.as_deref(), Some("+2"));
    assert_eq!(
        i.label,
        format!("Copies en cours : 62{NBSP}%, 2 en attente")
    );
    core.op_pause(a);
    core.op_pause(b);
    assert_eq!(
        ops(&core).indicator.unwrap().time.as_deref(),
        Some("en pause")
    );
}

#[test]
fn progress_does_not_bump_generation() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let before = tab_view(&core).generation;
    let id = running_copy(&mut core, r"E:\a", 1);
    core.on_op_progress(
        id,
        Progress {
            bytes: 10,
            total_bytes: 100,
            ..Progress::default()
        },
    );
    core.tick_ops();
    assert_eq!(tab_view(&core).generation, before);
}

// ---- conflicts --------------------------------------------------------------------------

fn conflict(name: &str, mismatched: bool) -> Conflict {
    Conflict {
        source: PathBuf::from(r"C:\Projets").join(name),
        name: name.into(),
        folder: PathBuf::from(r"E:\Sauvegarde"),
        new: Facts {
            size: 1_258_291,
            modified_ms: 1_766_245_980_000,
        },
        existing: Facts {
            size: 1_153_434,
            modified_ms: 1_766_050_860_000,
        },
        there: THERE,
        mismatched,
        free_name: format!("{name} (2)"),
        limit: None,
    }
}

#[test]
fn conflicts_one_by_one_apply_to_rest() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let id = running_copy(&mut core, r"E:\Sauvegarde", 1);
    core.on_op_conflicts(
        id,
        vec![
            conflict("a.txt", false),
            conflict("b.txt", false),
            conflict("c.txt", false),
        ],
    );
    let Some(QuestionView::Conflict {
        text,
        new_line,
        existing_line,
        for_rest,
        free_name,
        ..
    }) = ops(&core).question
    else {
        panic!("a conflict is asked");
    };
    assert_eq!(text, r"« a.txt » existe déjà dans E:\Sauvegarde.");
    assert_eq!(
        new_line,
        format!("Nouveau : 1,2{NBSP}Mo · 20/12/2025 15:53 · plus récent")
    );
    assert_eq!(
        existing_line,
        format!("Existant : 1,1{NBSP}Mo · 18/12/2025 09:41")
    );
    assert_eq!(
        for_rest.as_deref(),
        Some("Faire de même pour les 2 autres conflits")
    );
    assert_eq!(free_name, "a.txt (2)");
    assert_eq!(
        ops(&core).window,
        OpsWindow::Open,
        "a question shows at once"
    );
    let fx = core.answer_conflict(id, 0, ConflictChoice::Skip, false);
    assert!(fx.op_answers.is_empty(), "two left");
    let Some(QuestionView::Conflict { text, for_rest, .. }) = ops(&core).question else {
        panic!();
    };
    assert_eq!(text, r"« b.txt » existe déjà dans E:\Sauvegarde.");
    assert_eq!(
        for_rest.as_deref(),
        Some("Faire de même pour l'autre conflit")
    );
    let fx = core.answer_conflict(id, 1, ConflictChoice::KeepBoth, true);
    let e = |n: &str| PathBuf::from(format!(r"E:\Sauvegarde\{n}"));
    assert_eq!(
        fx.op_answers,
        [(
            id,
            OpAnswer::Conflicts(vec![
                (e("a.txt"), Resolve::Skip),
                (e("b.txt"), Resolve::KeepBoth),
                (e("c.txt"), Resolve::KeepBoth),
            ])
        )]
    );
    assert!(ops(&core).question.is_none());
}

#[test]
fn mismatched_cannot_replace() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let id = running_copy(&mut core, r"E:\Sauvegarde", 1);
    core.on_op_conflicts(id, vec![conflict("a", false), conflict("b", true)]);
    let fx = core.answer_conflict(id, 0, ConflictChoice::Replace, true);
    assert!(
        fx.op_answers.is_empty(),
        "« pour tous » does not replace a folder"
    );
    let Some(QuestionView::Conflict {
        can_replace,
        replace_tip,
        ..
    }) = ops(&core).question
    else {
        panic!();
    };
    assert!(!can_replace);
    assert_eq!(
        replace_tip.as_deref(),
        Some("Un dossier et un fichier ne se remplacent pas")
    );
    assert!(
        core.answer_conflict(id, 1, ConflictChoice::Replace, false)
            .op_answers
            .is_empty()
    );
    core.answer_conflict(id, 1, ConflictChoice::Rename("b?".into()), false);
    let Some(QuestionView::Conflict { refusal, .. }) = ops(&core).question else {
        panic!();
    };
    assert!(refusal.is_some(), "« Renommer… » checks its name");
    let fx = core.answer_conflict(id, 1, ConflictChoice::Rename("b2".into()), false);
    assert_eq!(fx.op_answers.len(), 1);
}

#[test]
fn escape_cancels_operation() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let id = running_copy(&mut core, r"E:\Sauvegarde", 1);
    core.on_op_conflicts(id, vec![conflict("a", false)]);
    let fx = core.answer_conflict(id, 0, ConflictChoice::Cancel, false);
    assert_eq!(fx.op_control, [(id, OpControl::Cancel)]);
    assert!(ops(&core).question.is_none());
}

#[test]
fn questions_queued_in_order() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let a = running_copy(&mut core, r"E:\a", 1);
    let b = running_copy(&mut core, r"F:\b", 2);
    core.on_op_room(b, 10, 1, "F:");
    core.on_op_conflicts(a, vec![conflict("x", false)]);
    assert!(matches!(ops(&core).question, Some(QuestionView::Room { op, .. }) if op == b));
    assert!(
        core.answer_conflict(a, 0, ConflictChoice::Skip, false)
            .op_answers
            .is_empty(),
        "one window at a time: a's turn has not come"
    );
    core.answer_room(b, None);
    assert!(matches!(ops(&core).question, Some(QuestionView::Conflict { op, .. }) if op == a));
}

// ---- the command line and quitting ---------------------------------------------------------

#[test]
fn md_and_mkdir_in_command_line() {
    let mut core = sample();
    let fx = core.run_command(r"md neuf\sous");
    assert_eq!(
        fx.ops[0].work,
        Work::NewFolder {
            path: PathBuf::from(r"D:\x\neuf\sous")
        }
    );
    let fx = core.run_command(r"MKDIR E:\ailleurs");
    assert_eq!(
        fx.ops[0].work,
        Work::NewFolder {
            path: PathBuf::from(r"E:\ailleurs")
        }
    );
    assert!(
        core.run_command("md").ops.is_empty(),
        "md alone does nothing"
    );
    assert!(core.run_command("md   ").ops.is_empty());
    let fx = core.run_command("md a?b");
    assert!(fx.ops.is_empty());
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        r#"Impossible de créer « a?b » : Un nom ne peut pas contenir \ / : * ? " < > |"#
    );
    // the cursor goes to the folder made, once the watch brings it
    let job = core.run_command("md neuf").ops.remove(0);
    core.on_op_done(
        job.id,
        Outcome {
            done: vec![Done::Created {
                path: PathBuf::from(r"D:\x\neuf"),
            }],
            ..Outcome::default()
        },
    );
    let tab = tab_view(&core).id;
    let w = core.watches().into_iter().find(|w| w.tab == tab).unwrap();
    core.on_changes(
        w.tab,
        w.epoch,
        Changes::Names {
            changed: vec![Changed {
                name: "neuf".into(),
                entry: Some(dir("neuf")),
            }],
            renamed: Vec::new(),
        },
    );
    assert_eq!(under_cursor(&core), "neuf");
}

#[test]
fn quit_with_running_ops_asks() {
    let mut core = sample();
    assert!(
        act(&mut core, Action::Quit).quit,
        "nothing under way: quits"
    );
    act(&mut core, Action::Last);
    let a = running_copy(&mut core, r"E:\a", 1);
    let b = copy_to(&mut core, r"E:\b").id;
    let fx = act(&mut core, Action::Quit);
    assert!(!fx.quit);
    let d = dialog(&core);
    assert_eq!(d.kind, DialogKind::Quit);
    assert_eq!(d.title, "Des copies sont en cours");
    assert_eq!(
        d.text,
        "Quitter arrête 2 opérations. Ce qui est déjà copié reste."
    );
    assert_eq!(
        (d.button.as_str(), d.cancel.as_str()),
        ("Quitter quand même", "Continuer les copies")
    );
    core.dialog_cancel(core.dialog_shown());
    assert!(!act(&mut core, Action::Quit).quit);
    let fx = core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown());
    assert!(fx.quit);
    assert_eq!(
        fx.op_control,
        [(a, OpControl::Cancel), (b, OpControl::Cancel)]
    );
}

/// The operations end while the window asks: it no longer says that they go on.
#[test]
fn the_quit_window_says_that_nothing_runs_any_more() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let id = running_copy(&mut core, r"E:\a", 1);
    act(&mut core, Action::Quit);
    core.on_op_done(id, Outcome::default());
    let d = dialog(&core);
    assert_eq!(d.title, "Plus rien n'est en cours");
    assert_eq!(d.text, "Hold peut se fermer.");
    assert_eq!(
        (d.button.as_str(), d.cancel.as_str()),
        ("Quitter", "Annuler")
    );
    let fx = core.dialog_submit("", OnConflict::Ask, false, d.shown);
    assert!(fx.quit && fx.op_control.is_empty());
}

fn ready() -> UpdateView {
    UpdateView::Ready {
        version: "0.9.0".into(),
    }
}

#[test]
fn an_update_with_running_ops_asks() {
    let mut core = sample();
    core.set_update(ready());
    act(&mut core, Action::Last);
    let mine = running_copy(&mut core, r"E:\a", 1);
    let agent = core.agent_joined("claude-code");
    let folder = Work::NewFolder {
        path: r"D:\x\neuf".into(),
    };
    let (theirs, _) = core.agent_start(agent, folder, true);
    let fx = core.install_update();
    assert!(!fx.install && fx.op_control.is_empty());
    assert_eq!(core.update(), &ready());
    let d = dialog(&core);
    assert_eq!(
        (d.kind, &*d.title),
        (DialogKind::Quit, "Des copies sont en cours")
    );
    assert_eq!(
        d.text,
        "Installer arrête 2 opérations. Ce qui est déjà copié reste."
    );
    assert_eq!(
        (d.button.as_str(), d.cancel.as_str()),
        ("Installer quand même", "Continuer les copies")
    );

    // « Continuer les copies »: the update stays offered
    let fx = core.dialog_cancel(d.shown);
    assert!(fx.is_empty() && core.snapshot().dialog.is_none());
    assert_eq!(core.update(), &ready());

    core.install_update();
    let fx = core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown());
    let cancel = OpControl::Cancel;
    assert_eq!(fx.op_control, [(mine, cancel), (theirs, cancel)]);
    assert!(
        fx.install && !fx.quit,
        "the installer ends Hold, not its window"
    );
    assert!(fx.agents && core.installing(), "no agent comes any more");
    assert!(!core.install_update().install, "once");
}

#[test]
fn an_update_with_nothing_under_way_does_not_ask() {
    let mut core = sample();
    assert!(core.install_update().is_empty(), "none is ready");
    core.set_update(ready());
    let fx = core.install_update();
    assert!(fx.install && fx.agents && !fx.quit);
    assert!(core.installing() && core.snapshot().dialog.is_none());
}

/// The operations end while the window asks: it offers the update, and starts nothing by itself.
#[test]
fn the_update_s_window_says_that_nothing_runs_any_more() {
    let mut core = sample();
    core.set_update(ready());
    act(&mut core, Action::Last);
    let id = running_copy(&mut core, r"E:\a", 1);
    core.install_update();
    assert!(!core.on_op_done(id, Outcome::default()).install);
    let d = dialog(&core);
    assert_eq!(d.text, "La mise à jour peut s'installer.");
    assert_eq!(d.button, "Installer");
    let fx = core.dialog_submit("", OnConflict::Ask, false, d.shown);
    assert!(fx.install && !fx.quit);
}

/// An operation that does not stop: the update is offered again, and the person told.
#[test]
fn an_update_put_off_is_offered_again() {
    let mut core = sample();
    core.set_update(ready());
    core.install_update();
    let fx = core.update_put_off("0.9.0".into());
    assert!(fx.agents && !core.installing(), "agents may come back");
    assert_eq!(core.update(), &ready());
    let alert = tab_view(&core).alert.expect("said");
    let said = alert.text();
    assert!(said.contains("une opération ne s'arrête pas"), "{said}");
}

#[test]
fn function_bar_enables_f3_f4() {
    let core = sample();
    let keys = core.snapshot().function_keys;
    let enabled: Vec<bool> = keys.iter().map(|k| k.enabled).collect();
    assert_eq!(enabled, [true; 7]);
}

/// Lot 8, PR 12: no copy is cut until the journal is read, and the snapshot says so in the
/// form the copies window's PR 13 reads (`cut: []`, `cutNote: null`).
#[test]
fn no_cut_copy_shows_until_the_journal_is_read() {
    let core = listed(r"D:\x", vec![file("a.txt", 1)]);
    let view = ops(&core);
    assert!(view.cut.is_empty());
    assert_eq!(view.cut_note, None);
    let json = serde_json::to_value(&view).unwrap();
    assert_eq!(json["cut"], serde_json::json!([]));
    assert_eq!(json["cutNote"], serde_json::Value::Null);
}

#[test]
fn a_conflict_on_a_server_that_overwrites_carries_its_limit_as_data() {
    use crate::ops::view::LimitView;
    use crate::remote::{Connection, ConnectionId, RemoteKind};
    use crate::state::{LimitKind, ReplaceLimit};
    let mut core = sample();
    let mut vps = Connection::new(ConnectionId::Saved(0), "vps-prod", RemoteKind::Sftp);
    vps.settings = crate::remote::ConnectionSettings::Sftp {
        host: "srv.exemple.lan".into(),
        port: 22,
        user: "deploy".into(),
        auth: crate::remote::connection::SftpAuth::Password,
        key: String::new(),
    };
    let (id, _) = core.connection_create(vps, None).unwrap();
    act(&mut core, Action::Last);
    let op = running_copy(&mut core, r"E:\Sauvegarde", 1);
    let limit = |connection| ReplaceLimit {
        kind: LimitKind::Overwrites,
        connection,
        send_back: false,
    };
    core.on_op_conflicts(
        op,
        vec![
            Conflict {
                limit: Some(limit(id)),
                ..conflict("a.txt", false)
            },
            conflict("b.txt", false),
        ],
    );
    let Some(QuestionView::Conflict { limit: shown, .. }) = ops(&core).question else {
        panic!("a conflict is asked");
    };
    let shown = shown.expect("the limit is shown");
    assert_eq!(
        shown,
        LimitView {
            kind: LimitKind::Overwrites,
            server: "vps-prod".into(),
            send_back: false,
        }
    );
    // what the view reads: data, no text
    assert_eq!(
        serde_json::to_value(&shown).unwrap(),
        serde_json::json!({"kind": "overwrites", "server": "vps-prod", "sendBack": false})
    );
    assert_eq!(
        serde_json::to_value(LimitKind::NoConditions).unwrap(),
        serde_json::json!("noConditions")
    );
    // a file on a disk, or a server that refuses to overwrite: none
    core.answer_conflict(op, 0, ConflictChoice::Skip, false);
    let Some(QuestionView::Conflict { limit, .. }) = ops(&core).question else {
        panic!("the next conflict is asked");
    };
    assert_eq!(limit, None);
}

/// « Remplacer sur … » (spec l.311, l.314; maquette `remplacer-sans-condition`): its words, one
/// file or several; « Remplacer » and « Garder les deux » answer the copy, « Annuler » cancels it.
#[test]
fn replace_on_a_server_that_cannot_promise_it_is_confirmed() {
    use crate::state::{LimitKind, ReplaceAsk, ReplaceChoice};
    let ask = |kind, n: usize| ReplaceAsk {
        kind,
        connection: crate::remote::ConnectionId::Saved(1),
        files: (0..n)
            .map(|i| (format!("f{i}.php"), 19_046, 1_798_310_400_000))
            .collect(),
        send_back: false,
    };
    let mut core = sample();
    let (c1, _) = core
        .connection_create(super::session_tests::vps(), None)
        .unwrap();
    assert_eq!(c1, crate::remote::ConnectionId::Saved(1));
    act(&mut core, Action::Last);
    let a = running_copy(&mut core, r"E:\a", 1);
    core.on_op_replace_confirm(a, &ask(LimitKind::Overwrites, 1));
    let Some(QuestionView::ReplaceConfirm {
        op,
        title,
        text,
        files,
        more,
        replace,
        keep_both,
        ask: box_,
    }) = ops(&core).question
    else {
        panic!("asked: {:?}", ops(&core).question);
    };
    assert_eq!(op, a);
    assert_eq!(title, "Remplacer sur vps-prod");
    assert_eq!(
        text,
        "Sur vps-prod, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé."
    );
    assert_eq!(files.len(), 1);
    assert!(files[0].starts_with("f0.php · "), "{}", files[0]);
    assert!(files[0].contains(" · du "), "{}", files[0]);
    assert_eq!(
        (more, replace.as_str(), keep_both, box_),
        (None, "Remplacer", true, None)
    );
    let fx = core.answer_replace_confirm(a, Some(ReplaceChoice::Replace), false);
    assert_eq!(
        fx.op_answers,
        [(
            a,
            OpAnswer::ReplaceConfirm {
                keep_both: false,
                dont_ask: false
            }
        )]
    );
    assert_eq!(ops(&core).question, None);

    // several, S3: one question that names them, 5 past 6
    let b = running_copy(&mut core, r"F:\b", 2);
    core.on_op_replace_confirm(b, &ask(LimitKind::NoConditions, 12));
    let Some(QuestionView::ReplaceConfirm {
        title,
        text,
        files,
        more,
        replace,
        ..
    }) = ops(&core).question
    else {
        panic!("asked: {:?}", ops(&core).question);
    };
    assert_eq!(title, "Remplacer 12 fichiers sur vps-prod");
    assert_eq!(
        text,
        "vps-prod ne permet pas de remplacer à condition, et ce bucket ne garde pas les versions. Si l'un de ces fichiers change entre cette question et la fin de l'envoi, ce changement sera perdu."
    );
    assert_eq!(files, ["f0.php", "f1.php", "f2.php", "f3.php", "f4.php"]);
    assert_eq!(more.as_deref(), Some("et 7 autres"));
    assert_eq!(replace, "Remplacer les 12");
    let fx = core.answer_replace_confirm(b, None, false);
    assert_eq!(fx.op_answers, []);
    assert_eq!(fx.op_control, [(b, OpControl::Cancel)]);
    assert_eq!(ops(&core).question, None);
}
