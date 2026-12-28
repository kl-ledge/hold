//! Compressing, extracting whole archives and testing them (lot 4, task 13): what the keys take,
//! their windows, their cards.

use std::path::{Path, PathBuf};

use super::archive_tests::{
    act, deeper, did_nothing, disk, hidden_pane, on, said, submit, through,
};
use super::ops_tests::{THERE, advance, asked_of, clocked, looked};
use super::tests::{Feed, dir, file, listed, tab_view};
use super::*;
use crate::archive::Password;
use crate::format::NBSP;
use crate::keymap::Action;
use crate::ops::queue::Lanes;
use crate::ops::view::{CardState, DialogKind, DialogView, OpCard};
use crate::ops::{Done, Failure, OnConflict, OpId, Outcome, PackFormat, Resolve, Source, Work};

const ZIP: &str = r"E:\arch\a.zip";
const READ_ONLY: &str = "Cette archive est en lecture seule.";
const NO_ARCHIVE: &str = "Placez le curseur sur une archive.";

fn window(core: &Core) -> DialogView {
    core.snapshot().dialog.expect("a window")
}

/// The archives of the operation `fx` starts.
fn archives(fx: &Effects) -> Vec<String> {
    match &fx.ops.first().expect("an operation").work {
        Work::Unpack { archives, .. } | Work::Check { archives } => archives
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect(),
        work => panic!("{work:?}"),
    }
}

fn runs(core: &mut Core, id: OpId) {
    let lanes = Lanes {
        disks: vec![1],
        network: false,
        connections: Vec::new(),
    };
    assert_eq!(core.on_op_lanes(id, lanes).op_run, [id]);
}

/// A test or a compression is no copy: what waits for one does not say « après la copie en cours ».
#[test]
fn what_waits_for_a_test_says_so() {
    let mut core = several();
    let clock = clocked(&mut core);
    on(&mut core, "a.zip");
    let test = act(&mut core, Action::CheckArchive).ops[0].id;
    runs(&mut core, test);
    on(&mut core, "b.7z");
    let next = act(&mut core, Action::CheckArchive).ops[0].id;
    let lanes = Lanes {
        disks: vec![1],
        network: false,
        connections: Vec::new(),
    };
    assert!(core.on_op_lanes(next, lanes).op_run.is_empty());
    advance(&clock, 700);
    core.tick_ops();
    let waiting = core.snapshot().ops.waiting;
    assert_eq!(waiting[0].detail, "après l'opération en cours");
}

fn card(core: &Core) -> OpCard {
    let mut cards = core.snapshot().ops.cards;
    assert_eq!(cards.len(), 1, "{cards:?}");
    cards.remove(0)
}

fn failure(name: &str) -> Failure {
    Failure {
        name: name.into(),
        message: "Ce fichier est abîmé dans l'archive.".into(),
        check: None,
    }
}

/// `E:\arch`: `..`, `docs`, `x.zip` (a folder), `a.zip`, `b.7z`, `c.part1.rar`, `c.part2.rar`,
/// `z.txt`.
fn several() -> Core {
    let files = ["a.zip", "b.7z", "c.part1.rar", "c.part2.rar", "z.txt"];
    let mut all = vec![dir("docs"), dir("x.zip")];
    all.extend(files.map(|n| file(n, 1)));
    listed(r"E:\arch", all)
}

fn mark(core: &mut Core, names: &[&str]) {
    for name in names {
        on(core, name);
        act(core, Action::Mark);
    }
}

#[test]
fn alt_f9_takes_marked_then_cursor_then_where_we_are() {
    let test = |core: &mut Core| archives(&act(core, Action::CheckArchive));
    // the one under the cursor
    let mut core = several();
    on(&mut core, "b.7z");
    assert_eq!(test(&mut core), [r"E:\arch\b.7z"]);
    // those marked, in the list's order, a set once; what is no archive is left aside
    let mut core = several();
    mark(&mut core, &["c.part2.rar", "z.txt", "c.part1.rar", "a.zip"]);
    on(&mut core, "b.7z");
    assert_eq!(test(&mut core), [r"E:\arch\a.zip", r"E:\arch\c.part1.rar"]);
    assert_eq!(tab_view(&core).marked, 1, "the text stays marked");
    // no archive among the marks: the cursor's
    let mut core = several();
    mark(&mut core, &["z.txt", "x.zip"]);
    on(&mut core, "b.7z");
    assert_eq!(test(&mut core), [r"E:\arch\b.7z"]);
    // inside one, on whatever it is
    let mut core = deeper();
    act(&mut core, Action::MarkAll);
    assert_eq!(test(&mut core), [ZIP]);
    assert_eq!(tab_view(&core).marked, 2, "its marks are something else");
    // the window takes the same
    let mut core = several();
    mark(&mut core, &["b.7z", "a.zip"]);
    assert!(act(&mut core, Action::Unpack).is_empty(), "a window first");
    assert_eq!(window(&core).text, "Extraire 2 archives vers :");
    let fx = submit(&mut core, r"E:\arch\");
    let fx = looked(&mut core, fx);
    assert_eq!(archives(&fx), [ZIP, r"E:\arch\b.7z"]);
    assert_eq!(tab_view(&core).marked, 0);
}

#[test]
fn without_archive_says_so() {
    for action in [Action::Unpack, Action::CheckArchive] {
        for name in ["..", "docs", "x.zip", "z.txt"] {
            let mut core = several();
            on(&mut core, name);
            let fx = act(&mut core, action);
            did_nothing(&core, &fx, name);
            assert_eq!(said(&core).as_deref(), Some(NO_ARCHIVE), "{name}");
        }
    }
}

#[test]
fn alt_f5_inside_is_refused() {
    let mut core = deeper();
    act(&mut core, Action::MarkAll);
    let fx = act(&mut core, Action::Compress);
    did_nothing(&core, &fx, "Alt F5");
    assert_eq!(said(&core).as_deref(), Some(READ_ONLY));
}

#[test]
fn alt_f5_opens_its_window() {
    let mut core = disk();
    assert!(act(&mut core, Action::Compress).is_empty());
    assert!(core.snapshot().dialog.is_none(), "nothing on `..`");
    on(&mut core, "z.txt");
    act(&mut core, Action::Compress);
    let d = window(&core);
    assert_eq!(d.kind, DialogKind::Compress);
    assert_eq!((&*d.title, &*d.button), ("Compresser", "Compresser"));
    assert_eq!(d.text, "Compresser « z.txt » dans :");
    let field = d.field.unwrap();
    // the other pane's folder (one pane: its own), the name selected without its extension
    assert_eq!(field.value, r"E:\arch\z.zip");
    assert_eq!(field.select, [8, 9]);
    let labels: Vec<&str> = d.formats.iter().map(|f| &*f.label).collect();
    assert_eq!(labels, ["zip", "7z", "tar.gz", "tar.zst"]);
    assert_eq!((d.format, d.on_conflict), (Some(PackFormat::Zip), None));
    // several: the folder's name
    act(&mut core, Action::MarkAll);
    act(&mut core, Action::Compress);
    let d = window(&core);
    assert_eq!(d.text, "Compresser 4 éléments dans :");
    assert_eq!(d.field.unwrap().value, r"E:\arch\arch.zip");
    let fx = submit(&mut core, r"E:\arch\arch.zip");
    let fx = looked(&mut core, fx);
    let [job] = fx.ops.as_slice() else {
        panic!("{fx:?}");
    };
    assert!(!job.short, "in the queue");
    let Work::Compress { sources, dest, .. } = &job.work else {
        panic!("{:?}", job.work);
    };
    assert_eq!(
        (sources.len(), dest.as_path()),
        (4, r"E:\arch\arch.zip".as_ref())
    );
    assert_eq!(job.work.paths().len(), 5, "its lanes");
    assert_eq!(tab_view(&core).marked, 0);
}

/// The format chosen changes the extension of what is typed; the extension typed says the format.
#[test]
fn the_format_and_the_name_agree() {
    let start = |text: &str, format: Option<PackFormat>| {
        let mut core = disk();
        on(&mut core, "docs");
        act(&mut core, Action::Compress);
        let mut text = text.to_string();
        if let Some(format) = format {
            let shown = core.dialog_shown();
            core.dialog_format(shown + 1, &text, format);
            assert_eq!(
                window(&core).format,
                Some(PackFormat::Zip),
                "another window"
            );
            core.dialog_format(shown, &text, format);
            let d = window(&core);
            assert_eq!(d.format, Some(format));
            text = d.field.unwrap().value;
        }
        let fx = submit(&mut core, &text);
        let fx = looked(&mut core, fx);
        match &fx.ops[0].work {
            Work::Compress { dest, format, .. } => (dest.to_string_lossy().into_owned(), *format),
            work => panic!("{work:?}"),
        }
    };
    use PackFormat::{SevenZ, TarGz, Zip};
    let at = |name: &str| format!(r"E:\arch\{name}");
    assert_eq!(
        start("mes docs.zip", Some(SevenZ)),
        (at("mes docs.7z"), SevenZ)
    );
    assert_eq!(start("x.7z", None), (at("x.7z"), SevenZ));
    assert_eq!(start("x.tgz", None), (at("x.tgz"), TarGz));
    assert_eq!(start("v1.2", None), (at("v1.2.zip"), Zip));
    assert_eq!(start("v1.2", Some(TarGz)), (at("v1.2.tar.gz"), TarGz));
    // a folder: under the name proposed
    assert_eq!(start(r"E:\arch\", None), (at("docs.zip"), Zip));
    assert_eq!(start(r".\", Some(SevenZ)), (at("docs.7z"), SevenZ));
}

#[test]
fn compress_refuses_a_bad_place() {
    let mut core = disk();
    on(&mut core, "docs");
    act(&mut core, Action::Compress);
    for (typed, why) in [
        ("  ", "Indiquez un nom."),
        (
            r"E:\a?.zip",
            r#"Un nom ne peut pas contenir \ / : * ? " < > |"#,
        ),
        (
            r"E:\arch\con.zip",
            r#"Un nom ne peut pas contenir \ / : * ? " < > |"#,
        ),
    ] {
        assert!(submit(&mut core, typed).is_empty(), "{typed}");
        assert_eq!(window(&core).refusal.as_deref(), Some(why), "{typed}");
    }
    // a folder nobody listed is looked at first; in an archive, it is refused
    let fx = submit(&mut core, r"E:\autre\b.zip\x.zip");
    assert!(fx.ops.is_empty());
    core.on_dest_check(fx.dest_checks[0].check, through(r"E:\autre\b.zip"));
    assert_eq!(window(&core).refusal.as_deref(), Some(READ_ONLY));
    let fx = submit(&mut core, r"E:\autre\x.zip");
    let fx = core.on_dest_check(fx.dest_checks[0].check, None);
    assert_eq!(fx.ops.len(), 1);
}

/// The other pane is hidden, in an archive nobody listed: its folder is proposed instead, the name
/// kept.
#[test]
fn a_name_proposed_in_an_archive_goes_beside_it() {
    let mut core = hidden_pane(r"D:\x", r"E:\arch\a.zip\photos");
    let mut feed = Feed::of(&core.start());
    feed.batch(&mut core, vec![file("un.txt", 1)], true);
    act(&mut core, Action::MarkAll);
    act(&mut core, Action::Compress);
    let proposed = window(&core).field.unwrap().value;
    assert_eq!(proposed, r"E:\arch\a.zip\photos\un.zip");
    let fx = submit(&mut core, &proposed);
    assert!(
        core.on_dest_check(fx.dest_checks[0].check, through(ZIP))
            .is_empty()
    );
    let d = window(&core);
    let field = d.field.unwrap();
    assert_eq!((&*field.value, field.select), (r"E:\arch\un.zip", [8, 10]));
    assert_eq!(d.refusal.as_deref(), Some(READ_ONLY));
}

#[test]
fn alt_f9_opens_its_window() {
    let mut core = disk();
    on(&mut core, "a.zip");
    act(&mut core, Action::Unpack);
    let d = window(&core);
    assert_eq!(d.kind, DialogKind::Unpack);
    assert_eq!((&*d.title, &*d.button), ("Extraire", "Extraire"));
    assert_eq!(d.text, "Extraire « a.zip » vers :");
    assert_eq!(d.field.unwrap().value, r"E:\arch\");
    assert_eq!(d.on_conflict, Some(OnConflict::Ask));
    assert_eq!(
        d.note.as_deref(),
        Some("Une archive qui a plusieurs éléments à sa racine reçoit un dossier à son nom.")
    );
    assert!(d.names.is_empty() && d.formats.is_empty());
    // into itself, whatever its folder
    for to in [ZIP, r"a.zip\x", r"E:\ARCH\A.ZIP\"] {
        assert!(submit(&mut core, to).is_empty(), "{to}");
        let itself = Some(crate::messages::ARCHIVE_NOT_INTO_ITSELF);
        assert_eq!(window(&core).refusal.as_deref(), itself, "{to}");
    }
    assert!(submit(&mut core, " ").is_empty());
    let refusal = window(&core).refusal;
    assert_eq!(
        refusal.as_deref(),
        Some("Indiquez un dossier de destination.")
    );
    let shown = core.dialog_shown();
    let fx = core.dialog_submit(r"E:\sortie", OnConflict::Skip, true, shown);
    let fx = core.on_dest_check(fx.dest_checks[0].check, None);
    assert_eq!(
        fx.ops[0].work,
        Work::Unpack {
            archives: vec![ZIP.into()],
            dest: r"E:\sortie".into(),
            on_conflict: OnConflict::Skip,
            answers: Vec::new(),
            asked: Vec::new(),
        }
    );
    // from inside: the archive's folder, and a relative path is still none of the archive's
    let mut core = deeper();
    act(&mut core, Action::Unpack);
    let d = window(&core);
    assert_eq!(d.text, "Extraire « a.zip » vers :");
    assert_eq!(d.field.unwrap().value, r"E:\arch\");
    assert!(submit(&mut core, "ici").is_empty());
    let itself = Some(crate::messages::ARCHIVE_NOT_INTO_ITSELF);
    assert_eq!(window(&core).refusal.as_deref(), itself);
    let fx = submit(&mut core, r"E:\arch\");
    assert_eq!(fx.dest_checks.len() + fx.ops.len(), 1);
}

fn work(kind: &str, n: usize) -> Work {
    let archives: Vec<PathBuf> = [r"D:\Dl\photos.zip", r"D:\Dl\b.7z", r"D:\Dl\c.rar"]
        .iter()
        .take(n)
        .map(PathBuf::from)
        .collect();
    match kind {
        "compress" => Work::Compress {
            sources: vec![Source::new(Path::new(r"D:\Dl"), "photos", true)],
            dest: r"E:\Sauvegarde\photos.zip".into(),
            format: PackFormat::Zip,
            level: crate::settings::PackLevel::Normal,
            delete_after: false,
        },
        "unpack" => Work::Unpack {
            archives,
            dest: r"D:\Images".into(),
            on_conflict: OnConflict::Ask,
            answers: Vec::new(),
            asked: Vec::new(),
        },
        _ => Work::Check { archives },
    }
}

fn start(core: &mut Core, work: Work) -> OpId {
    let tab = core.tab(0, 0).id;
    let mut fx = Effects::default();
    let id = core.start_op(work, tab, super::ops::Origin::New, false, &mut fx);
    runs(core, id);
    id
}

/// The card of `work`, ended by `outcome` after a second.
fn ended(work: Work, outcome: Outcome) -> OpCard {
    let mut core = disk();
    let clock = clocked(&mut core);
    let id = start(&mut core, work);
    advance(&clock, 1000);
    core.on_op_done(id, outcome);
    card(&core)
}

#[test]
fn titles_per_spec() {
    let title = |kind, n| ended(work(kind, n), Outcome::default()).title;
    assert_eq!(title("compress", 1), "Compresser → photos.zip");
    assert_eq!(title("unpack", 1), r"Extraire photos.zip → D:\Images");
    assert_eq!(title("unpack", 3), r"Extraire 3 archives → D:\Images");
    assert_eq!(title("check", 1), "Tester photos.zip");
    assert_eq!(title("check", 2), "Tester 2 archives");
}

#[test]
fn what_the_cards_say_at_the_end() {
    let done = |done| Outcome {
        done,
        ..Outcome::default()
    };
    // the name it has, not the one asked
    let made = Done::Created {
        path: r"E:\Sauvegarde\photos (2).zip".into(),
    };
    let c = ended(work("compress", 1), done(vec![made.clone()]));
    assert_eq!(
        (c.state, &*c.detail),
        (CardState::Done, "Compressé : photos (2).zip")
    );
    let c = ended(
        work("compress", 1),
        Outcome {
            links: 2,
            failed: vec![failure("photos\\a.jpg")],
            ..done(vec![made])
        },
    );
    assert_eq!(c.state, CardState::Errors);
    assert_eq!(c.detail, "1 élément non compressé · 2 liens ignorés");
    assert_eq!(c.errors[0].name, "photos\\a.jpg");
    let c = ended(work("unpack", 2), Outcome::default());
    assert_eq!(c.detail, r"Extrait : 2 archives → D:\Images");
    let fatal = |kind, text: &str| {
        let fatal = Some(text.to_string());
        let out = Outcome {
            fatal,
            ..Outcome::default()
        };
        ended(work(kind, 1), out).detail
    };
    let denied = "Accès refusé.";
    assert_eq!(
        fatal("compress", denied),
        "Impossible de compresser : Accès refusé."
    );
    assert_eq!(
        fatal("unpack", denied),
        "Impossible d'extraire : Accès refusé."
    );
    assert_eq!(
        fatal("check", denied),
        "Impossible de tester : Accès refusé."
    );
    // (a test that found it damaged was possible)
    let damaged = "Cette archive est abîmée ou incomplète.";
    assert_eq!(fatal("check", damaged), damaged);
}

/// « En bon état » is said of files that were compared with a checksum, and of nothing else.
#[test]
fn a_check_says_no_more_than_was_verified() {
    for (n, files, unverified, detail) in [
        (
            1,
            1204,
            true,
            format!(
                "Archive lue en entier : 1{NBSP}204 fichiers. Ce format ne permet pas de vérifier \
                 leur contenu."
            ),
        ),
        (
            1,
            1,
            true,
            "Archive lue en entier : 1 fichier. Ce format ne permet pas de vérifier son contenu."
                .into(),
        ),
        (
            2,
            5,
            true,
            "2 archives lues en entier : 5 fichiers. Tous les formats ne permettent pas de \
             vérifier leur contenu."
                .into(),
        ),
        (1, 0, false, "Archive lue en entier : aucun fichier.".into()),
        (1, 0, true, "Archive lue en entier : aucun fichier.".into()),
        (
            2,
            0,
            false,
            "2 archives lues en entier : aucun fichier.".into(),
        ),
        (1, 1, false, "Archive en bon état : 1 fichier".into()),
    ] {
        let out = Outcome {
            files,
            unverified,
            ..Outcome::default()
        };
        assert_eq!(ended(work("check", n), out).detail, detail);
    }
}

/// Nor that all the files are there, of an archive that does not say where it ends.
#[test]
fn a_check_says_when_files_may_be_missing() {
    for (n, files, unverified, detail) in [
        (
            1,
            1204,
            false,
            format!(
                "Archive lue en entier : 1{NBSP}204 fichiers. Rien ne permet de vérifier qu'il \
                 n'en manque pas."
            ),
        ),
        (
            1,
            2,
            true,
            "Archive lue en entier : 2 fichiers. Rien ne permet de vérifier leur contenu, ni \
             qu'il n'en manque pas."
                .into(),
        ),
        (
            3,
            5,
            false,
            "3 archives lues en entier : 5 fichiers. Tous les formats ne permettent pas de \
             vérifier qu'il n'en manque pas."
                .into(),
        ),
        (
            3,
            5,
            true,
            "3 archives lues en entier : 5 fichiers. Tous les formats ne permettent pas de \
             vérifier leur contenu, ni qu'il n'en manque pas."
                .into(),
        ),
        (1, 0, false, "Archive lue en entier : aucun fichier.".into()),
    ] {
        let out = Outcome {
            files,
            unverified,
            open_ended: true,
            ..Outcome::default()
        };
        assert_eq!(ended(work("check", n), out).detail, detail);
    }
}

#[test]
fn check_card_stays_until_closed() {
    let good = Outcome {
        files: 1204,
        ..Outcome::default()
    };
    for (n, failed, detail) in [
        (1, 0, format!("Archive en bon état : 1{NBSP}204 fichiers")),
        (
            3,
            0,
            format!("3 archives en bon état : 1{NBSP}204 fichiers"),
        ),
        (1, 1, "1 fichier abîmé".to_string()),
        (1, 2, "2 fichiers abîmés".to_string()),
        (3, 2, "2 éléments en erreur".to_string()),
    ] {
        let mut core = disk();
        let clock = clocked(&mut core);
        let id = start(&mut core, work("check", n));
        // over in no time
        advance(&clock, 10);
        let out = Outcome {
            failed: vec![failure("a.jpg"); failed],
            ..good.clone()
        };
        core.on_op_done(id, out);
        for _ in 0..3 {
            advance(&clock, 3_600_000);
            core.tick_ops();
            let c = card(&core);
            assert_eq!((c.detail, c.errors.len()), (detail.clone(), failed));
            assert!(c.close);
        }
        assert!(!core.snapshot().ops.can_undo, "nothing to undo");
        core.op_dismiss(id);
        assert!(core.snapshot().ops.cards.is_empty() && !core.has_ops());
    }
    // the others have no « Fermer » unless they failed
    assert!(!ended(work("compress", 1), Outcome::default()).close);
}

/// A test changes nothing: what could be redone still can be.
#[test]
fn a_test_forgets_no_redo() {
    let mut core = disk();
    let id = start(&mut core, work("compress", 1));
    let made = Outcome {
        done: vec![Done::Created {
            path: r"E:\Sauvegarde\photos.zip".into(),
        }],
        ..Outcome::default()
    };
    core.on_op_done(id, made.clone());
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    core.on_op_done(undo.id, made);
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::CheckArchive);
    assert!(core.snapshot().ops.can_redo);
    // (asked twice, it is one test)
    assert!(act(&mut core, Action::CheckArchive).ops.is_empty());
    core.on_op_done(fx.ops[0].id, Outcome::default());
    assert!(core.snapshot().ops.can_redo && !core.snapshot().ops.can_undo);
    let redo = act(&mut core, Action::Redo).ops.remove(0);
    assert_eq!(redo.work, work("compress", 1));
}

/// The password asked for is that of the archive that needs it; then all goes on.
#[test]
fn each_archive_asks_for_its_password() {
    let mut core = several();
    mark(&mut core, &["a.zip", "b.7z"]);
    let first = act(&mut core, Action::CheckArchive).ops.remove(0);
    let mut id = first.id;
    for (archive, wrong) in [
        (ZIP, false),
        (r"E:\arch\b.7z", false),
        (r"E:\arch\b.7z", true),
    ] {
        core.on_op_done(
            id,
            Outcome {
                locked: Some(wrong),
                archive: Some(archive.into()),
                ..Outcome::default()
            },
        );
        let d = window(&core);
        assert_eq!(d.kind, DialogKind::Password);
        assert!(
            d.text.contains(archive.rsplit('\\').next().unwrap()),
            "{}",
            d.text
        );
        assert_eq!(d.refusal.is_some(), wrong);
        assert!(core.snapshot().ops.cards.is_empty());
        let fx = core.password_submit(d.shown, Password::new("x"));
        assert_eq!(fx.passwords[0].archive, Path::new(archive));
        let fx = core.on_password(fx.passwords[0].ask, Ok(()));
        assert_eq!(fx.ops[0].work, first.work);
        id = fx.ops[0].id;
    }
}

#[test]
fn a_conflict_s_answer_is_kept_for_a_redo() {
    let mut core = disk();
    let id = start(&mut core, work("unpack", 2));
    let there = Facts {
        size: 9,
        modified_ms: 0,
    };
    let conflict = Conflict {
        source: r"D:\un.zip\a.txt".into(),
        name: "a.txt".into(),
        folder: r"D:\Images".into(),
        new: there,
        existing: there,
        there: THERE,
        mismatched: false,
        free_name: "a (2).txt".into(),
        limit: None,
    };
    core.on_op_conflicts(id, vec![conflict]);
    core.answer_conflict(id, 0, ConflictChoice::Replace, false);
    let done = |path: &str| Outcome {
        done: vec![Done::Created { path: path.into() }],
        ..Outcome::default()
    };
    core.on_op_done(id, done(r"D:\Images\a.txt"));
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    core.on_op_done(undo.id, done("x"));
    let redo = act(&mut core, Action::Redo).ops.remove(0);
    let given = vec![(PathBuf::from(r"D:\Images\a.txt"), Resolve::Replace)];
    assert!(matches!(&redo.work, Work::Unpack { answers, .. } if *answers == given));
    // with the file it was given for
    let source = [PathBuf::from(r"D:\un.zip\a.txt")];
    assert!(matches!(&redo.work, Work::Unpack { asked, .. } if asked_of(asked) == source));
}
