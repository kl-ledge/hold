//! The copies an earlier Hold left cut off (lot 8, PR 12): what the state keeps of them, their
//! cards, « Reprendre » and « Abandonner ».

use std::path::PathBuf;

use super::ops_tests::ops;
use super::tests::{file, listed};
use super::*;
use crate::drive::{Drive, DriveKind};
use crate::keymap::Action;
use crate::messages::count_fr;
use crate::ops::view::OpsWindow;
use crate::ops::{CutCopy, Mode, Outcome, Work};

/// 25/12/2026 10:58 UTC (the tests' time zone).
const CUT_MS: i64 = 1_798_196_280_000;

fn cut(dest: &str, mode: Mode) -> CutCopy {
    CutCopy {
        journal: PathBuf::from(r"C:\Hold\journaux\12-34-0.jrn"),
        mode,
        sources: vec![PathBuf::from(r"D:\Photos")],
        dest: PathBuf::from(dest),
        files: 1248,
        done: 812,
        cut_ms: CUT_MS,
        verify: true,
    }
}

fn drive(letter: char) -> Drive {
    Drive {
        root: PathBuf::from(format!(r"{letter}:\")),
        letter,
        label: String::new(),
        kind: DriveKind::Fixed,
        total: 0,
        free: 0,
        no_media: false,
        share: None,
    }
}

fn core_with(found: Vec<CutCopy>) -> Core {
    let mut core = listed(r"D:\x", vec![file("a.txt", 1)]);
    core.on_interrupted(found);
    core
}

/// Decisions 129 and 26: a copy an earlier Hold left cut off comes back at the start as a card,
/// in the copies window, which opens with it; nothing starts by itself.
#[test]
fn the_window_opens_at_the_start_with_the_cut_copies_cards() {
    let before = ops(&listed(r"D:\x", vec![file("a.txt", 1)]));
    assert_ne!(before.window, OpsWindow::Open, "(closed without them)");
    let mut core = listed(r"D:\x", vec![file("a.txt", 1)]);
    let fx = core.on_interrupted(vec![cut(r"E:\Sauvegarde", Mode::Copy)]);
    assert!(
        fx.ops.is_empty() && fx.cut_discard.is_empty(),
        "nothing starts"
    );
    let view = ops(&core);
    assert_eq!(view.window, OpsWindow::Open);
    assert_eq!(view.cut.len(), 1);
    assert_eq!(view.cut[0].title, r"Photos → E:\Sauvegarde");
    assert_eq!(
        view.cut_note.as_deref(),
        Some(
            "Hold s’est arrêté pendant ces copies. Rien n’est perdu : ce qui est copié reste, et rien ne repart sans vous."
        )
    );
    assert_eq!(view.header, "Copies coupées · 1");
}

#[test]
fn a_cut_copy_s_card_says_what_was_done_and_when() {
    let core = core_with(vec![cut(r"E:\Sauvegarde", Mode::Copy)]);
    let (cards, note, header) = core.cut_view(true).expect("shown");
    assert_eq!(cards.len(), 1);
    let c = &cards[0];
    assert_eq!(
        c.title, r"Photos → E:\Sauvegarde",
        "an ordinary copy's title"
    );
    assert_eq!(c.status, "coupée");
    assert_eq!(c.percent, 65);
    let detail = format!(
        "812 sur {} fichiers · coupée le 25/12 à 10:58",
        count_fr(1248)
    );
    assert_eq!(c.detail, detail);
    assert_eq!(
        (c.missing.as_deref(), c.resume_off.as_deref()),
        (None, None)
    );
    assert_eq!(
        note,
        "Hold s’est arrêté pendant ces copies. Rien n’est perdu : ce qui est copié reste, et rien ne repart sans vous."
    );
    assert_eq!(header, "Copies coupées · 1");
    let moved = core_with(vec![cut(r"E:\Sauvegarde", Mode::Move)]);
    let (cards, ..) = moved.cut_view(true).unwrap();
    assert_eq!(cards[0].title, r"Déplacer Photos → E:\Sauvegarde");
    // several: the journal does not say which are folders
    let mut three = cut(r"F:\Archives", Mode::Move);
    three.sources = vec![
        PathBuf::from(r"C:\Scans\2024"),
        PathBuf::from(r"C:\Scans\2025"),
        PathBuf::from(r"C:\Scans\factures.pdf"),
    ];
    let (cards, ..) = core_with(vec![three]).cut_view(true).unwrap();
    assert_eq!(cards[0].title, r"Déplacer 3 éléments → F:\Archives");
}

/// Decision 128: a drive that is not there greys « Reprendre », and says so; not before the
/// drives are known.
#[test]
fn a_drive_not_plugged_in_greys_resume() {
    let mut core = core_with(vec![cut(r"F:\Archives", Mode::Copy)]);
    let (cards, ..) = core.cut_view(true).unwrap();
    assert_eq!(cards[0].missing, None, "the drives are not known yet");
    core.set_drives(vec![drive('C'), drive('D')]);
    let (cards, ..) = core.cut_view(true).unwrap();
    let c = &cards[0];
    assert_eq!(
        c.missing.as_deref(),
        Some("F: n’est pas branché : branchez-le pour reprendre.")
    );
    assert_eq!(c.resume_off.as_deref(), Some("F: n’est pas branché"));
    let fx = core.cut_resume(c.id);
    assert!(fx.ops.is_empty(), "it does not resume");
    assert_eq!(core.cut_view(true).unwrap().0.len(), 1);
    core.set_drives(vec![drive('C'), drive('D'), drive('F')]);
    let (cards, ..) = core.cut_view(true).unwrap();
    assert_eq!(
        (cards[0].missing.as_ref(), cards[0].resume_off.as_ref()),
        (None, None)
    );
}

/// « Reprendre »: an operation of its own, an ordinary copy's card; no Ctrl Z after it (decision
/// 130).
#[test]
fn resuming_starts_an_operation_that_is_not_undone() {
    let mut core = core_with(vec![cut(r"E:\Sauvegarde", Mode::Copy)]);
    let id = core.cut_view(true).unwrap().0[0].id;
    let fx = core.cut_resume(id);
    assert_eq!(fx.ops.len(), 1);
    let job = &fx.ops[0];
    let Work::Resume {
        journal,
        mode,
        sources,
        dest,
        verify,
    } = &job.work
    else {
        panic!("{:?}", job.work);
    };
    assert_eq!(journal, &PathBuf::from(r"C:\Hold\journaux\12-34-0.jrn"));
    assert_eq!(
        (*mode, dest.as_path(), *verify),
        (Mode::Copy, std::path::Path::new(r"E:\Sauvegarde"), true)
    );
    assert_eq!(sources.len(), 1);
    assert_eq!(
        (sources[0].name.as_str(), sources[0].is_dir),
        ("Photos", true)
    );
    assert!(core.cut_view(true).is_none(), "no cut copy left");
    let view = ops(&core);
    let mut cards = view.cards.into_iter().chain(view.waiting);
    let card = cards.find(|c| c.id == job.id).expect("its card");
    assert_eq!(card.title, r"Photos → E:\Sauvegarde");
    let did = Outcome {
        done: vec![crate::ops::Done::Copied {
            from: PathBuf::from(r"D:\Photos"),
            to: PathBuf::from(r"E:\Sauvegarde\Photos"),
            made: None,
        }],
        ..Outcome::default()
    };
    core.on_op_done(job.id, did);
    assert!(!ops(&core).can_undo, "a resume is not undone");
    assert!(core.cut_view(true).is_none(), "done: it does not come back");
}

/// A resume that did not happen (a drive gone, its journal open elsewhere) brings its cut copy
/// back; one that ran does not (review C6).
#[test]
fn a_resume_that_did_not_happen_brings_its_card_back() {
    let mut core = core_with(vec![cut(r"E:\Sauvegarde", Mode::Copy)]);
    let id = core.cut_view(true).unwrap().0[0].id;
    let job = core.cut_resume(id).ops.remove(0);
    let refused = Outcome {
        fatal: Some("E:\\Sauvegarde est introuvable".into()),
        cut_kept: true,
        ..Outcome::default()
    };
    core.on_op_done(job.id, refused);
    let (cards, ..) = core.cut_view(true).expect("back");
    assert_eq!(cards[0].id, id, "the same card");
    assert_eq!(
        cards[0].refused.as_deref(),
        Some("E:\\Sauvegarde est introuvable"),
        "saying why"
    );
    // resumed again, and run this time: forgotten
    let job = core.cut_resume(id).ops.remove(0);
    core.on_op_done(job.id, Outcome::default());
    assert!(core.cut_view(true).is_none(), "ran: forgotten");
}

/// A resume cancelled while it waits in the queue never started: its card comes back (review N2).
#[test]
fn a_resume_taken_out_of_the_queue_brings_its_card_back() {
    use crate::ops::queue::Lanes;
    let other = CutCopy {
        journal: PathBuf::from(r"C:\Hold\journaux\12-35-1.jrn"),
        ..cut(r"E:\Autre", Mode::Copy)
    };
    let mut core = core_with(vec![cut(r"E:\Sauvegarde", Mode::Copy), other]);
    let ids: Vec<_> = (core.cut_view(true).unwrap().0.iter())
        .map(|c| c.id)
        .collect();
    let disk = || Lanes {
        disks: vec![1],
        network: false,
        connections: Vec::new(),
    };
    let first = core.cut_resume(ids[0]).ops.remove(0);
    assert_eq!(core.on_op_lanes(first.id, disk()).op_run, [first.id]);
    let second = core.cut_resume(ids[1]).ops.remove(0);
    assert!(
        core.on_op_lanes(second.id, disk()).op_run.is_empty(),
        "the same disk: it waits"
    );
    assert_eq!(core.cut_view(true).map(|v| v.0.len()), None, "both resumed");
    core.op_cancel(second.id);
    let (cards, ..) = core.cut_view(true).expect("back");
    assert_eq!(cards.iter().map(|c| c.id).collect::<Vec<_>>(), [ids[1]]);
}

/// The copies window stays while a cut copy's card is in it, whatever else ends there; it closes
/// with the last card abandoned (PR 13 review B1, M1).
#[test]
fn the_window_stays_while_a_cut_copy_waits() {
    use crate::ops::queue::Lanes;
    let mut core = core_with(vec![
        cut(r"E:\Sauvegarde", Mode::Copy),
        CutCopy {
            journal: PathBuf::from(r"C:\Hold\journaux\12-35-1.jrn"),
            ..cut(r"E:\Autre", Mode::Copy)
        },
    ]);
    core.show_cut_copies();
    if !super::cut::SHOW_CUT_COPIES {
        // (the window did not open by itself at the start: ShowQueue opens it on its cards)
        core.act(Action::ShowQueue, 10, 1);
    }
    assert_eq!(core.ops.window, OpsWindow::Open, "opened on its cards");
    let ids: Vec<_> = (core.cut_view(true).unwrap().0.iter())
        .map(|c| c.id)
        .collect();
    // one resumed and run to its end: the other's card keeps the window
    let job = core.cut_resume(ids[0]).ops.remove(0);
    let lanes = Lanes {
        disks: vec![1],
        network: false,
        connections: Vec::new(),
    };
    core.on_op_lanes(job.id, lanes);
    core.on_op_done(job.id, Outcome::default());
    core.op_dismiss(job.id);
    core.tick_ops();
    assert_eq!(core.ops.window, OpsWindow::Open, "a card is left");
    // tucked away: the indicator says what waits there
    core.act(Action::ShowQueue, 10, 1);
    let tucked = ops(&core).indicator.expect("an indicator");
    assert_eq!(tucked.label, "Copies coupées · 1");
    assert_eq!(tucked.percent_text, "1 coupée", "not a copy stuck at 0 %");
    assert_eq!((tucked.time, tucked.more), (None, None));
    core.act(Action::ShowQueue, 10, 1);
    // the last abandoned: it closes
    core.cut_discard(ids[1]);
    assert_eq!(core.ops.window, OpsWindow::Closed, "nothing left");
}

/// « Abandonner »: forgotten here, and the engine removes its journal and temporary files.
#[test]
fn discarding_forgets_it_and_tells_the_engine() {
    let mut core = core_with(vec![
        cut(r"E:\Sauvegarde", Mode::Copy),
        cut(r"E:\Autre", Mode::Move),
    ]);
    let ids: Vec<_> = core
        .cut_view(true)
        .unwrap()
        .0
        .iter()
        .map(|c| c.id)
        .collect();
    let fx = core.cut_discard(ids[0]);
    assert_eq!(
        fx.cut_discard,
        vec![PathBuf::from(r"C:\Hold\journaux\12-34-0.jrn")]
    );
    let (cards, _, header) = core.cut_view(true).unwrap();
    assert_eq!(cards.iter().map(|c| c.id).collect::<Vec<_>>(), vec![ids[1]]);
    assert_eq!(header, "Copies coupées · 1");
    assert!(core.cut_discard(ids[0]).cut_discard.is_empty(), "once");
}
