//! Seeing, opening and extracting what is in an archive (lot 4, task 11).

use std::path::{Path, PathBuf};

use super::archive_tests::{act, answer, deeper, disk, entered, on, said, submit, through};
use super::ops::Origin;
use super::ops_tests::{THERE, advance, clocked};
use super::tests::{file, tab_view};
use super::*;
use crate::archive::{ArchiveFault, Password};
use crate::keymap::Action;
use crate::listing::ListError;
use crate::ops::queue::Lanes;
use crate::ops::view::{CardState, DialogKind, OpCard, QuestionView};
use crate::ops::{Done, Failure, Member, OnConflict, OpId, Outcome, Resolve, Work};

const ZIP: &str = r"E:\arch\a.zip";
const READ_ONLY: &str = "Cette archive est en lecture seule.";
const NOT_RUN: &str = "Ce programme est dans une archive : extrayez-le d'abord pour le lancer.";
const LOCKED: &str = "Protégé par un mot de passe.";

fn member(path: &str, is_dir: bool, size: u64) -> Member {
    Member {
        path: path.into(),
        is_dir,
        size,
    }
}

/// F5 to `to`, whose folder will do: the operation that starts.
fn extract(core: &mut Core, to: &str) -> OpJob {
    let fx = act(core, Action::CopyToOther);
    assert!(fx.is_empty(), "a window first: {fx:?}");
    let fx = submit(core, to);
    let fx = match fx.dest_checks.first() {
        Some(look) => core.on_dest_check(look.check, None),
        None => fx,
    };
    fx.ops.into_iter().next().expect("an operation")
}

/// Enter on `name`: the operation that starts.
fn open(core: &mut Core, name: &str) -> OpJob {
    on(core, name);
    let fx = act(core, Action::Open);
    assert!(fx.open.is_empty(), "nothing of the archive is opened");
    fx.ops.into_iter().next().expect("an operation")
}

fn runs(core: &mut Core, id: OpId) {
    let lanes = Lanes {
        disks: vec![1],
        network: false,
        connections: Vec::new(),
    };
    assert_eq!(core.on_op_lanes(id, lanes).op_run, [id]);
}

fn cards(core: &Core) -> Vec<OpCard> {
    core.snapshot().ops.cards
}

fn done(paths: &[&str]) -> Outcome {
    let made = |p: &&str| Done::Created { path: p.into() };
    Outcome {
        done: paths.iter().map(made).collect(),
        ..Outcome::default()
    }
}

fn locked(wrong: bool) -> Outcome {
    Outcome {
        locked: Some(wrong),
        ..Outcome::default()
    }
}

/// Types `text` in the password window: what is tried.
fn password(core: &mut Core, text: &str) -> u64 {
    let d = core.snapshot().dialog.expect("a window");
    assert_eq!(d.kind, DialogKind::Password);
    let fx = core.password_submit(d.shown, Password::new(text));
    assert_eq!(fx.passwords[0].archive, Path::new(ZIP));
    fx.passwords[0].ask
}

// ---- F5 --------------------------------------------------------------------------------------

#[test]
fn f5_from_a_subfolder() {
    let mut core = deeper();
    act(&mut core, Action::MarkAll);
    act(&mut core, Action::CopyToOther);
    let d = core.snapshot().dialog.unwrap();
    assert_eq!((d.kind, d.title.as_str()), (DialogKind::Copy, "Copier"));
    assert_eq!(d.text, "Copier 2 éléments vers :");
    assert_eq!(d.on_conflict, Some(OnConflict::Ask));
    core.dialog_cancel(d.shown);
    let job = extract(&mut core, r"E:\sortie\");
    assert!(!job.short, "in the queue");
    assert_eq!(
        job.work,
        Work::Extract {
            archive: ZIP.into(),
            members: vec![
                member("photos/été", true, 0),
                member("photos/mer.jpg", false, 4)
            ],
            base: "photos".into(),
            dest: r"E:\sortie".into(),
            folder: true,
            on_conflict: OnConflict::Ask,
            answers: Vec::new(),
            asked: Vec::new(),
        }
    );
    // its lanes: the archive's drive, the destination's; the members are no paths
    let paths = [PathBuf::from(ZIP), r"E:\sortie".into()];
    assert_eq!(job.work.paths(), paths);
    assert_eq!(tab_view(&core).marked, 0);
    // from the root, one entry: the card says it as a copy's does
    let mut core = entered();
    let clock = clocked(&mut core);
    on(&mut core, "photos");
    let job = extract(&mut core, r"E:\sortie\");
    assert!(matches!(&job.work, Work::Extract { base, .. } if base.is_empty()));
    runs(&mut core, job.id);
    advance(&clock, 700);
    core.tick_ops();
    assert_eq!(cards(&core)[0].title, r"photos → E:\sortie");
    core.on_op_done(job.id, done(&[r"E:\sortie\photos"]));
    assert_eq!(cards(&core)[0].detail, r"Copié : photos → E:\sortie");
}

/// Nothing goes into the archive itself, however it is typed.
#[test]
fn f5_into_the_archive_is_refused() {
    let mut core = deeper();
    act(&mut core, Action::MarkAll);
    act(&mut core, Action::CopyToOther);
    for to in [
        r"E:\arch\a.zip\photos",
        r"E:\arch\a.zip\photos\été\x",
        r"E:\ARCH\a.zip\",
        "ici",
        r"..\..\a.zip",
    ] {
        assert!(submit(&mut core, to).is_empty(), "{to}");
        let refusal = core.snapshot().dialog.unwrap().refusal;
        // (an extraction into the archive itself, decision 224)
        let itself = Some(crate::messages::ARCHIVE_NOT_INTO_ITSELF);
        assert_eq!(refusal.as_deref(), itself, "{to}");
    }
    assert_eq!(tab_view(&core).marked, 2, "the marks stay");
    // another archive: looked at on the disk, as for a copy
    let fx = submit(&mut core, r"E:\autre\b.zip\");
    core.on_dest_check(fx.dest_checks[0].check, through(r"E:\autre\b.zip"));
    let refusal = core.snapshot().dialog.unwrap().refusal;
    assert_eq!(refusal.as_deref(), Some(READ_ONLY));
}

#[test]
fn conflicts_and_room_use_lot_3_windows() {
    let mut core = entered();
    on(&mut core, "lisez.txt");
    let job = extract(&mut core, r"E:\sortie\");
    runs(&mut core, job.id);
    let there = Facts {
        size: 9,
        modified_ms: 0,
    };
    core.on_op_conflicts(
        job.id,
        vec![Conflict {
            source: r"C:\a.zip\lisez.txt".into(),
            name: "lisez.txt".into(),
            folder: r"E:\sortie".into(),
            new: there,
            existing: there,
            there: THERE,
            mismatched: false,
            free_name: "lisez (2).txt".into(),
            limit: None,
        }],
    );
    let question = core.snapshot().ops.question.unwrap();
    assert!(
        matches!(&question, QuestionView::Conflict { text, can_replace: true, .. }
            if text == r"« lisez.txt » existe déjà dans E:\sortie."),
        "{question:?}"
    );
    let fx = core.answer_conflict(job.id, 0, ConflictChoice::Replace, false);
    let given = vec![(PathBuf::from(r"E:\sortie\lisez.txt"), Resolve::Replace)];
    assert_eq!(
        fx.op_answers,
        [(job.id, OpAnswer::Conflicts(given.clone()))]
    );
    core.on_op_room(job.id, 2 << 30, 1 << 30, "E:");
    let question = core.snapshot().ops.question.unwrap();
    assert!(matches!(question, QuestionView::Room { .. }));
    let fx = core.answer_room(job.id, Some(RoomChoice::Retry));
    assert_eq!(fx.op_answers, [(job.id, OpAnswer::Room(RoomChoice::Retry))]);
}

#[test]
fn redo_extracts_again() {
    let mut core = entered();
    on(&mut core, "lisez.txt");
    let job = extract(&mut core, r"E:\sortie\");
    runs(&mut core, job.id);
    let there = Facts {
        size: 9,
        modified_ms: 0,
    };
    let conflict = Conflict {
        source: r"C:\a.zip\lisez.txt".into(),
        name: "lisez.txt".into(),
        folder: r"E:\sortie".into(),
        new: there,
        existing: there,
        there: THERE,
        mismatched: false,
        free_name: "lisez (2).txt".into(),
        limit: None,
    };
    core.on_op_conflicts(job.id, vec![conflict]);
    core.answer_conflict(job.id, 0, ConflictChoice::Replace, false);
    core.on_op_done(job.id, done(&[r"E:\sortie\lisez.txt"]));
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    core.on_op_done(undo.id, done(&["x"]));
    let again = act(&mut core, Action::Redo).ops.remove(0);
    let Work::Extract { answers, .. } = &again.work else {
        panic!("{:?}", again.work);
    };
    // with the same answers
    let given = (PathBuf::from(r"E:\sortie\lisez.txt"), Resolve::Replace);
    assert_eq!(*answers, [given]);
    // the archive's password is no longer known (it changed): asked, and given up
    core.on_op_done(again.id, locked(false));
    let shown = core.dialog_shown();
    assert!(core.dialog_cancel(shown).is_empty());
    assert!(core.snapshot().ops.can_redo, "it can be asked again");
}

/// A redo that is given up comes back to be asked again, but not once something else was done:
/// what could be redone was forgotten then.
#[test]
fn a_redo_given_up_late_stays_forgotten() {
    for refused in [false, true] {
        let mut core = entered();
        on(&mut core, "lisez.txt");
        let job = extract(&mut core, r"E:\sortie\");
        runs(&mut core, job.id);
        core.on_op_done(job.id, done(&[r"E:\sortie\lisez.txt"]));
        let undo = act(&mut core, Action::Undo).ops.remove(0);
        core.on_op_done(undo.id, done(&["x"]));
        let again = act(&mut core, Action::Redo).ops.remove(0);
        if !refused {
            core.on_op_done(again.id, locked(false));
        }
        // another operation meanwhile, from the other pane
        let new = Work::NewFolder {
            path: r"E:\neuf".into(),
        };
        let tab = core.tab(0, 0).id;
        core.start_op(new, tab, Origin::New, false, &mut Effects::default());
        if refused {
            let fatal = Some("x".into());
            core.on_op_done(
                again.id,
                Outcome {
                    fatal,
                    ..Outcome::default()
                },
            );
        } else {
            let shown = core.dialog_shown();
            core.dialog_cancel(shown);
        }
        assert!(!core.snapshot().ops.can_redo, "{refused}");
    }
}

/// An undo, or a redo, cancelled before it did anything can be asked again.
#[test]
fn an_undo_cancelled_at_once_can_be_asked_again() {
    let mut core = entered();
    on(&mut core, "lisez.txt");
    let job = extract(&mut core, r"E:\sortie\");
    runs(&mut core, job.id);
    core.on_op_done(job.id, done(&[r"E:\sortie\lisez.txt"]));
    let nothing = || Outcome {
        cancelled: true,
        ..Outcome::default()
    };
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    core.on_op_done(undo.id, nothing());
    let ops = core.snapshot().ops;
    assert_eq!((ops.can_undo, ops.can_redo), (true, false));
    let again = act(&mut core, Action::Undo).ops.remove(0);
    assert_eq!(again.work, undo.work);
    core.on_op_done(again.id, done(&["x"]));
    let redo = act(&mut core, Action::Redo).ops.remove(0);
    core.on_op_done(redo.id, nothing());
    let ops = core.snapshot().ops;
    assert_eq!((ops.can_undo, ops.can_redo), (false, true));
    // stopped after it did something: what it did can be redone, as before
    let redo = act(&mut core, Action::Redo).ops.remove(0);
    core.on_op_done(redo.id, done(&["x"]));
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    let part = Outcome {
        cancelled: true,
        ..done(&["x"])
    };
    core.on_op_done(undo.id, part);
    let ops = core.snapshot().ops;
    assert_eq!((ops.can_undo, ops.can_redo), (false, true));
}

/// An undo, or a redo, cancelled while it waits behind another operation can be asked again: it is
/// given back once, whatever its thread still says, and the other list is as it was.
#[test]
fn an_undo_cancelled_while_waiting_is_kept() {
    fn waits(core: &mut Core, id: OpId) {
        let disks = vec![1];
        let network = false;
        let fx = core.on_op_lanes(
            id,
            Lanes {
                disks,
                network,
                connections: Vec::new(),
            },
        );
        assert!(fx.op_run.is_empty(), "the disk is busy: it waits");
    }
    fn cancelled(core: &mut Core, id: OpId) -> (bool, bool) {
        core.op_cancel(id);
        let late = Outcome {
            cancelled: true,
            ..Outcome::default()
        };
        core.on_op_done(id, late);
        let ops = core.snapshot().ops;
        (ops.can_undo, ops.can_redo)
    }
    let mut core = entered();
    on(&mut core, "lisez.txt");
    let first = extract(&mut core, r"E:\un\");
    runs(&mut core, first.id);
    core.on_op_done(first.id, done(&[r"E:\un\lisez.txt"]));
    let busy = extract(&mut core, r"E:\deux\");
    runs(&mut core, busy.id);

    let undo = act(&mut core, Action::Undo).ops.remove(0);
    waits(&mut core, undo.id);
    assert_eq!(cancelled(&mut core, undo.id), (true, false));
    let again = act(&mut core, Action::Undo).ops.remove(0);
    assert_eq!(again.work, undo.work);
    assert!(!core.snapshot().ops.can_undo, "given back once");
    core.on_op_done(again.id, done(&["x"]));

    let redo = act(&mut core, Action::Redo).ops.remove(0);
    waits(&mut core, redo.id);
    assert_eq!(cancelled(&mut core, redo.id), (false, true));
    let again = act(&mut core, Action::Redo).ops.remove(0);
    assert_eq!(again.work, redo.work);
    assert!(!core.snapshot().ops.can_redo, "given back once");

    // once something else was done, what could be redone stays forgotten
    waits(&mut core, again.id);
    let new = Work::NewFolder {
        path: r"E:\neuf".into(),
    };
    let tab = core.tab(0, 0).id;
    core.start_op(new, tab, Origin::New, false, &mut Effects::default());
    assert_eq!(cancelled(&mut core, again.id), (false, false));
}

/// Several undos cancelled while they wait, in either order and with another operation done
/// meanwhile: Ctrl Z then undoes the most recent operation first, as if nothing had been asked.
/// The same for redos and Ctrl Y.
#[test]
fn waiting_undos_and_redos_cancelled_keep_their_order() {
    fn asked(core: &mut Core, action: Action) -> OpJob {
        act(core, action).ops.remove(0)
    }
    fn given_up(core: &mut Core, first: &OpJob, second: &OpJob) {
        for job in [first, second] {
            assert!(!core.op_cancel(job.id).op_control.is_empty());
        }
    }
    for newest_first in [true, false] {
        for meanwhile in [false, true] {
            let mut core = entered();
            on(&mut core, "lisez.txt");
            for to in [r"E:\un\", r"E:\deux\"] {
                let job = extract(&mut core, to);
                runs(&mut core, job.id);
                core.on_op_done(job.id, done(&[&format!("{to}lisez.txt")]));
            }
            // (the first asked undoes the newest)
            let new = asked(&mut core, Action::Undo);
            let old = asked(&mut core, Action::Undo);
            if meanwhile {
                let job = extract(&mut core, r"E:\trois\");
                runs(&mut core, job.id);
                core.on_op_done(job.id, done(&[r"E:\trois\lisez.txt"]));
            }
            match newest_first {
                true => given_up(&mut core, &new, &old),
                false => given_up(&mut core, &old, &new),
            }
            if meanwhile {
                let third = asked(&mut core, Action::Undo);
                assert!(third.work != new.work && third.work != old.work);
                core.on_op_done(third.id, done(&["x"]));
            }
            let what = format!("newest first: {newest_first}, meanwhile: {meanwhile}");
            for want in [&new, &old] {
                let job = asked(&mut core, Action::Undo);
                assert_eq!(job.work, want.work, "undo, {what}");
                core.on_op_done(job.id, done(&["x"]));
            }
            // the last undone is redone first
            let one = asked(&mut core, Action::Redo);
            let two = asked(&mut core, Action::Redo);
            match newest_first {
                true => given_up(&mut core, &one, &two),
                false => given_up(&mut core, &two, &one),
            }
            for want in [&one, &two] {
                let job = asked(&mut core, Action::Redo);
                assert_eq!(job.work, want.work, "redo, {what}");
            }
        }
    }
}

/// What was extracted before a stop can be undone.
#[test]
fn a_partial_extraction_can_be_undone() {
    let part = |more: Outcome| {
        let mut core = entered();
        on(&mut core, "photos");
        let job = extract(&mut core, r"E:\sortie\");
        runs(&mut core, job.id);
        core.on_op_done(
            job.id,
            Outcome {
                done: vec![Done::Created {
                    path: r"E:\sortie\photos".into(),
                }],
                ..more
            },
        );
        let undo = act(&mut core, Action::Undo).ops.remove(0);
        assert!(matches!(undo.work, Work::Steps(ref steps) if steps.len() == 1));
    };
    part(Outcome {
        cancelled: true,
        ..Outcome::default()
    });
    part(Outcome {
        failed: vec![Failure {
            name: "a.zip".into(),
            message: "x".into(),
            check: None,
        }],
        ..Outcome::default()
    });
}

#[test]
fn skipped_links_are_on_the_card() {
    let mut core = entered();
    let clock = clocked(&mut core);
    let ended = |core: &mut Core, out: Outcome| {
        on(core, "photos");
        let job = extract(core, r"E:\sortie\");
        runs(core, job.id);
        core.on_op_done(job.id, out);
        core.tick_ops();
        cards(core).pop()
    };
    // too short for a card of its own: shown all the same
    let out = Outcome {
        links: 2,
        ..done(&[r"E:\sortie\photos"])
    };
    let card = ended(&mut core, out).expect("a card");
    assert_eq!(card.state, CardState::Done);
    assert_eq!(card.detail, r"Copié : photos → E:\sortie · 2 liens ignorés");
    advance(&clock, 5_000);
    core.tick_ops();
    assert_eq!(cards(&core).len(), 0, "and it goes as any");
    let out = Outcome {
        links: 1,
        failed: vec![Failure {
            name: r"photos\b.jpg".into(),
            message: "Ce fichier est abîmé dans l'archive.".into(),
            check: None,
        }],
        ..done(&[r"E:\sortie\photos"])
    };
    let card = ended(&mut core, out).expect("a card");
    assert_eq!(card.detail, "1 élément non extrait · 1 lien ignoré");
    let out = done(&[r"E:\sortie\photos"]);
    let shown = ended(&mut core, out).map(|c| c.state);
    assert_eq!(shown, Some(CardState::Errors), "the one before only");
}

#[test]
fn a_dangerous_name_has_its_own_sentence() {
    let mut core = entered();
    on(&mut core, "photos");
    for (message, want) in [
        (
            "Cette archive contient un nom dangereux : rien n'a été extrait.",
            "Cette archive contient un nom dangereux : rien n'a été extrait.",
        ),
        ("Accès refusé.", "Impossible d'extraire : Accès refusé."),
    ] {
        let job = extract(&mut core, r"E:\sortie\");
        runs(&mut core, job.id);
        core.on_op_done(
            job.id,
            Outcome {
                fatal: Some(message.into()),
                ..Outcome::default()
            },
        );
        assert_eq!(cards(&core).pop().unwrap().detail, want);
    }
}

// ---- opening ---------------------------------------------------------------------------------

#[test]
fn enter_opens_a_read_only_copy() {
    let mut core = deeper();
    let clock = clocked(&mut core);
    let job = open(&mut core, "mer.jpg");
    assert_eq!(
        job.work,
        Work::OpenMember {
            archive: ZIP.into(),
            member: member("photos/mer.jpg", false, 4),
        }
    );
    assert!(!job.short);
    // asked again meanwhile, it is one
    assert!(act(&mut core, Action::Open).ops.is_empty());
    runs(&mut core, job.id);
    advance(&clock, 700);
    core.tick_ops();
    assert_eq!(cards(&core)[0].title, "Extraire mer.jpg pour l'ouvrir");
    let copy = PathBuf::from(r"C:\Temp\Hold\1-2\1\mer.jpg");
    let fx = core.on_op_done(
        job.id,
        Outcome {
            copy: Some(copy.clone()),
            ..Outcome::default()
        },
    );
    let [open] = fx.open.as_slice() else {
        panic!("{fx:?}");
    };
    assert!(open.from_archive, "as a document");
    assert_eq!((&open.path, open.name.as_str()), (&copy, "mer.jpg"));
}

#[test]
fn open_member_is_not_undoable() {
    let mut core = entered();
    on(&mut core, "photos");
    let job = extract(&mut core, r"E:\sortie\");
    runs(&mut core, job.id);
    core.on_op_done(job.id, done(&[r"E:\sortie\photos"]));
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    core.on_op_done(undo.id, done(&["x"]));
    let job = open(&mut core, "lisez.txt");
    runs(&mut core, job.id);
    core.on_op_done(
        job.id,
        Outcome {
            copy: Some(r"C:\Temp\x".into()),
            ..Outcome::default()
        },
    );
    let ops = core.snapshot().ops;
    assert!(!ops.can_undo, "nothing to undo");
    assert!(ops.can_redo, "and what could be redone still can");
}

#[test]
fn open_member_can_be_cancelled() {
    let mut core = entered();
    let job = open(&mut core, "lisez.txt");
    runs(&mut core, job.id);
    assert_eq!(
        core.op_cancel(job.id).op_control,
        [(job.id, OpControl::Cancel)]
    );
    // cancelled as it ended: it does not open
    let fx = core.on_op_done(
        job.id,
        Outcome {
            cancelled: true,
            copy: Some(r"C:\Temp\x".into()),
            ..Outcome::default()
        },
    );
    assert!(fx.open.is_empty());
}

/// The owner's decision of 2026-12-22: nothing is even extracted.
#[test]
fn a_program_of_the_archive_is_never_run() {
    let programs = ["prog.exe", "facture.pdf.lnk", "a\u{202e}fdp.js", "b.vbs."];
    let with = || {
        let mut core = disk();
        on(&mut core, "a.zip");
        let fx = act(&mut core, Action::Open);
        let entries = programs.iter().map(|n| file(n, 1)).collect();
        answer(&mut core, &fx, "", entries);
        core
    };
    for name in programs {
        let mut core = with();
        on(&mut core, name);
        assert!(act(&mut core, Action::Open).is_empty(), "{name}");
        assert_eq!(said(&core).as_deref(), Some(NOT_RUN), "{name}");
        // the viewer's button and Enter
        act(&mut core, Action::View);
        let fx = core.viewer_open_file();
        assert!(fx.ops.is_empty() && fx.open.is_empty(), "{name}");
        assert_eq!(said(&core).as_deref(), Some(NOT_RUN), "{name}");
        core.viewer_close();
        // the menu
        let v = tab_view(&core);
        let row = v.cursor;
        let fx = core.context_menu(v.id, v.generation, MenuAt::Row(row), None);
        let open = MenuChoice::Hold(crate::ctxmenu::HoldAction::Open);
        let fx = core.on_menu(fx.menus[0].menu, open);
        assert!(fx.ops.is_empty() && fx.open.is_empty(), "{name}");
        assert_eq!(said(&core).as_deref(), Some(NOT_RUN), "{name}");
        // F5 copies it as any file
        let job = extract(&mut core, r"E:\sortie\");
        assert!(matches!(job.work, Work::Extract { .. }));
    }
    // one that only Windows knows for a program: the same words, and no card
    let mut core = entered();
    let job = open(&mut core, "lisez.txt");
    runs(&mut core, job.id);
    let fx = core.on_op_done(
        job.id,
        Outcome {
            program: true,
            ..Outcome::default()
        },
    );
    assert!(fx.open.is_empty());
    assert_eq!(said(&core).as_deref(), Some(NOT_RUN));
    assert!(!core.has_ops());
    // on the disk nothing changes
    let mut core = super::tests::listed(r"E:\x", vec![file("prog.exe", 1)]);
    on(&mut core, "prog.exe");
    assert_eq!(act(&mut core, Action::Open).open.len(), 1);
}

#[test]
fn viewer_says_extract_and_open() {
    let mut core = entered();
    on(&mut core, "lisez.txt");
    act(&mut core, Action::View);
    let label = |core: &Core| core.snapshot().viewer.unwrap().open_label;
    assert_eq!(label(&core), "Extraire et ouvrir");
    let fx = core.viewer_open_file();
    assert!(matches!(fx.ops[0].work, Work::OpenMember { .. }));
    assert!(core.snapshot().viewer.is_some(), "it stays");
    core.viewer_close();
    on(&mut core, "photos");
    act(&mut core, Action::View);
    assert_eq!(label(&core), "Ouvrir", "a folder is entered");
    let mut core = disk();
    on(&mut core, "z.txt");
    act(&mut core, Action::View);
    assert_eq!(label(&core), "Ouvrir");
}

// ---- seeing ----------------------------------------------------------------------------------

fn asked(fx: &Effects) -> &PreviewJob {
    match &fx.preview {
        Some(Some(job)) => job,
        other => panic!("{other:?}"),
    }
}

const MIB: u64 = 1 << 20;

/// `a.zip` with a file of each of these sizes, named by it.
fn sized(sizes: &[u64]) -> Core {
    let mut core = disk();
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    let entries = sizes.iter().map(|&s| file(&format!("{s}.txt"), s));
    answer(&mut core, &fx, "", entries.collect());
    core
}

#[test]
fn preview_limits_64_and_512_mib() {
    let big = 65 * MIB;
    let mut core = sized(&[MIB, big]);
    act(&mut core, Action::QuickView);
    on(&mut core, &format!("{MIB}.txt"));
    // the last request is what the state asked for: read again from its effects
    act(&mut core, Action::First);
    let fx = act(&mut core, Action::Down);
    let small = asked(&fx).clone();
    assert_eq!(small.limit, 64 * MIB);
    let (archive, m) = small.member.clone().expect("a member");
    assert_eq!(archive, Path::new(ZIP));
    assert_eq!(m, member(&format!("{MIB}.txt"), false, MIB));
    let text = || Content::Text { note: None };
    core.on_preview(small.token, text(), Vec::new());
    // F3 has a higher limit, of no use here: nothing is read again
    assert!(act(&mut core, Action::View).preview.is_none());
    let fx = core.viewer_step(1);
    assert_eq!(asked(&fx).limit, 512 * MIB);
    core.on_preview(asked(&fx).token, text(), Vec::new());
    // back under the quick view, what is shown stays
    assert!(core.viewer_close().preview.is_none());
    // too big for the quick view, not for the viewer
    act(&mut core, Action::Up);
    let fx = act(&mut core, Action::Down);
    assert_eq!(asked(&fx).limit, 64 * MIB);
    core.on_preview(asked(&fx).token, Content::Info { line: None }, Vec::new());
    let fx = act(&mut core, Action::View);
    assert_eq!(asked(&fx).limit, 512 * MIB);
    // a file of the disk has no such limit
    let mut core = disk();
    on(&mut core, "z.txt");
    let fx = act(&mut core, Action::QuickView);
    assert_eq!((asked(&fx).limit, &asked(&fx).member), (u64::MAX, &None));
}

#[test]
fn a_member_s_details_say_where_it_is() {
    let mut core = entered();
    act(&mut core, Action::QuickView);
    for name in ["lisez.txt", "photos"] {
        on(&mut core, name);
        let view = core.snapshot().preview.unwrap();
        assert_eq!(
            (view.folder.as_str(), view.icon.starts_with("t:")),
            (ZIP, true)
        );
        let fact = ["Archive".to_string(), "lue sans extraire".to_string()];
        let view = core.snapshot().preview.unwrap();
        if view.name == name {
            assert!(view.facts.contains(&fact), "{:?}", view.facts);
        }
    }
    // a folder's is its count, from the table
    act(&mut core, Action::First);
    let fx = act(&mut core, Action::Down);
    assert!(asked(&fx).member.as_ref().unwrap().1.is_dir);
}

#[test]
fn protected_member_says_so_in_quick_view() {
    let mut core = entered();
    act(&mut core, Action::QuickView);
    act(&mut core, Action::First);
    act(&mut core, Action::Down);
    let fx = act(&mut core, Action::Down);
    let token = asked(&fx).token;
    let line = || Content::Info {
        line: Some(LOCKED.into()),
    };
    core.on_preview_locked(token, false);
    core.on_preview(token, line(), Vec::new());
    assert_eq!(core.snapshot().dialog, None, "no window");
    assert_eq!(core.snapshot().preview.unwrap().content, line());
    // F3 asks, then reads
    let fx = act(&mut core, Action::View);
    let token = asked(&fx).token;
    core.on_preview_locked(token, false);
    core.on_preview(token, line(), Vec::new());
    let ask = password(&mut core, "sésame");
    let fx = core.on_password(ask, Ok(()));
    assert_eq!(core.snapshot().dialog, None);
    let next = asked(&fx).clone();
    assert!(next.token.0 > token.0);
    // the one kept proves wrong: asked again, and it says so
    core.on_preview_locked(next.token, true);
    core.on_preview(next.token, line(), Vec::new());
    let d = core.snapshot().dialog.unwrap();
    assert_eq!(d.refusal.as_deref(), Some("Mot de passe incorrect."));
    // given up: the viewer stays, with the details; a late word changes nothing
    let fx = core.dialog_cancel(d.shown);
    assert!(fx.preview.is_none(), "{fx:?}");
    let s = core.snapshot();
    assert_eq!(
        (s.viewer.unwrap().preview.content, s.dialog),
        (line(), None)
    );
    core.on_preview_locked(token, false);
    assert_eq!(core.snapshot().dialog, None);
}

#[test]
fn the_viewer_s_password_goes_with_it() {
    let mut core = entered();
    on(&mut core, "lisez.txt");
    let fx = act(&mut core, Action::View);
    core.on_preview_locked(asked(&fx).token, false);
    let ask = password(&mut core, "sésame");
    // the archive is gone meanwhile: said in its place
    core.on_password(ask, Err(ListError::Archive(ArchiveFault::Damaged)));
    let s = core.snapshot();
    assert_eq!(s.dialog, None);
    let content = s.viewer.unwrap().preview.content;
    let message = "Impossible de lire ce fichier : Cette archive est abîmée ou incomplète.";
    assert_eq!(
        content,
        Content::Failed {
            message: message.into()
        }
    );
}

// ---- passwords -------------------------------------------------------------------------------

#[test]
fn f5_and_enter_ask_for_the_password_then_go_on() {
    for opens in [false, true] {
        let mut core = entered();
        on(&mut core, "lisez.txt");
        let job = if opens {
            open(&mut core, "lisez.txt")
        } else {
            extract(&mut core, r"E:\sortie\")
        };
        runs(&mut core, job.id);
        core.on_op_done(job.id, locked(false));
        assert!(!core.has_ops(), "no card meanwhile");
        let ask = password(&mut core, "faux");
        let wrong = ListError::Archive(ArchiveFault::PasswordWrong);
        assert!(core.on_password(ask, Err(wrong)).ops.is_empty());
        let ask = password(&mut core, "sésame");
        let fx = core.on_password(ask, Ok(()));
        assert_eq!(fx.ops.len(), 1);
        assert_eq!(fx.ops[0].work, job.work, "the same, again");
        assert_ne!(fx.ops[0].id, job.id);
        // the one kept is wrong after all: asked again
        core.on_op_done(fx.ops[0].id, locked(true));
        let d = core.snapshot().dialog.unwrap();
        assert_eq!(d.refusal.as_deref(), Some("Mot de passe incorrect."));
        // given up: nothing, and no word
        assert!(core.dialog_cancel(d.shown).is_empty());
        assert_eq!((core.snapshot().dialog, said(&core)), (None, None));
        assert!(!core.has_ops() && !core.snapshot().ops.can_undo);
        // the archive cannot be tried: said where it was asked
        let job = open(&mut core, "lisez.txt");
        core.on_op_done(job.id, locked(false));
        let ask = password(&mut core, "sésame");
        core.on_password(ask, Err(ListError::NotFound));
        assert!(
            said(&core)
                .unwrap()
                .starts_with("Impossible d'ouvrir a.zip : ")
        );
    }
}
