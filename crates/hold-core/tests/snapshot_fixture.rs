// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth crates/berth-core/tests/snapshot_fixture.rs at fde6d58, adapted for Hold.

//! Pins the JSON shape of the snapshot and of a page of rows: they are the contract with
//! the views. The TypeScript tests read the same fixture. Set `HOLD_BLESS=1` to rewrite it
//! after an intended change; a missing fixture is created and the test fails once so the
//! new file gets reviewed.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use hold_core::agents::protocol::SyncMode;
use hold_core::compare::Sign;
use hold_core::disk_tree::{
    Chunk, DiskTree, Listed, TopEntry, Uncounted, UsageNews, UsageProgress,
};
use hold_core::drive::{Drive, DriveKind};
use hold_core::entry::{Entry, EntryKind, attrs};
use hold_core::favorites::{Favorite, written};
use hold_core::keymap::Action;
use hold_core::listing::ListError;
use hold_core::ops::touched::Touched;
use hold_core::settings::{PaneSession, Session, Settings, TabSession};
use hold_core::sort::{SortDir, SortKey, SortSpec};
use hold_core::state::{AgentSync, Content, Core, Env, ToDelete, View};
use hold_core::update::UpdateView;
use hold_core::whats_new::{Feature, Notes, Origin};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn check(path: &Path, got: &str) {
    if std::env::var("HOLD_BLESS").is_ok_and(|v| v == "1") {
        std::fs::write(path, got).unwrap();
        return;
    }
    match std::fs::read_to_string(path) {
        Ok(want) => assert_eq!(
            got, want,
            "{path:?} changed; rerun with HOLD_BLESS=1 to accept"
        ),
        Err(_) => {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, got).unwrap();
            panic!("fixture was missing and has been created at {path:?}; review it");
        }
    }
}

/// Two tabs, the first locked; the second on `D:\Projets\berth`, listed, its cursor on the
/// folder `src`, with an alert left by a folder it could not enter; two drives; Hold 0.2.0
/// downloaded and ready to install; a group of favourites holding the second tab's folder,
/// and a favourite; release notes to show again, none open.
fn state() -> Core {
    let tab = |path: &str, locked| TabSession {
        path: path.into(),
        sort: SortSpec::default(),
        view: View::Details,
        locked,
        group_by: Default::default(),
    };
    let settings = Settings {
        session: Session {
            panes: vec![PaneSession {
                tabs: vec![tab(r"C:\Users\moi", true), tab(r"D:\Projets\berth", false)],
                active: 1,
            }],
            active_pane: 0,
            split: false,
        },
        favorites: written(&[
            Favorite::group(
                "Projets",
                vec![
                    Favorite::folder("berth", r"D:\Projets\berth"),
                    Favorite::folder("hold", r"D:\Projets\hold"),
                ],
            ),
            Favorite::folder("Documents", r"C:\Users\moi\Documents"),
        ]),
        shortcuts: serde_json::json!([
            { "function": "folderSizes" },
            { "separator": true },
            { "name": "Éditeur", "program": r"C:\Outils\editeur.exe", "give": "folder" },
        ]),
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    // (settings not kept: the notes to show again, and no page open)
    let notes = Notes {
        version: "0.2.0".into(),
        features: vec![Feature {
            id: "exemple".into(),
            seconds: 20,
            title: "Une nouveauté".into(),
            text: "Ce qu'elle fait, en une phrase.".into(),
        }],
    };
    core.whats_new_from(&[notes], "0.2.0", Origin::NotKept);
    let fx = core.start();
    let job = &fx.list[0];
    let at = 1_766_244_780_000;
    let entries: Arc<[Entry]> = vec![
        Entry::new("src", EntryKind::Dir, 0, at, 0),
        Entry::new("README.md", EntryKind::File, 260, at, 0),
        Entry::new("Cargo.toml", EntryKind::File, 24_576, at, attrs::ARCHIVE),
        Entry::new(".git", EntryKind::Dir, 0, at, attrs::HIDDEN),
    ]
    .into();
    let order: Arc<[u32]> = vec![0, 2, 1].into();
    core.on_progress(job.tab, job.generation, entries, order, true);
    core.act(Action::Down, 20, 1);
    let tab = core.snapshot().panes[0].tab.id;
    let fx = core.navigate(tab, r"D:\System Volume Information");
    core.on_failed(
        fx.list[0].tab,
        fx.list[0].generation,
        ListError::AccessDenied,
    );
    core.set_drives(vec![
        Drive {
            root: r"C:\".into(),
            letter: 'C',
            label: "Système".into(),
            kind: DriveKind::Fixed,
            total: 511_101_108_224,
            free: 201_863_462_912,
            no_media: false,
            share: None,
        },
        Drive {
            root: r"D:\".into(),
            letter: 'D',
            label: String::new(),
            kind: DriveKind::Fixed,
            total: 1_979_120_929_996,
            free: 657_129_996_288,
            no_media: false,
            share: None,
        },
    ]);
    core.set_update(UpdateView::Ready {
        version: "0.2.0".into(),
    });
    // (lot 6: Berth installed, its accent Windows'; the terminals found)
    core.set_look(
        Some(hold_core::look::berth_look(
            br#"{"theme": "dark", "accent": "windows"}"#,
        )),
        Some(("#005a9e".into(), "#99ebff".into())),
    );
    core.set_terminals(hold_core::terminal::Installed {
        wt: true,
        pwsh: false,
        distros: vec!["Ubuntu".into()],
    });
    // (the settings not saved, five times running: the disk full)
    core.settings_save_failed(hold_core::state::SaveFailure {
        kind: hold_core::state::SaveFailKind::DiskFull,
        code: Some(112),
        message: "There is not enough space on the disk. (os error 112)".into(),
        path: r"C:\Users\jde\AppData\Roaming\Hold\settings.json".into(),
    });
    core
}

#[test]
fn snapshot_matches_fixture() {
    let core = state();
    let got = serde_json::to_string_pretty(&core.snapshot()).unwrap() + "\n";
    check(&fixture("snapshot.json"), &got);
}

/// The quick view with each content, and the viewer: their own fixture, `snapshot.json` keeping
/// both closed.
#[test]
fn previews_match_fixture() {
    let mut core = state();
    core.act(Action::Down, 20, 1); // Cargo.toml
    let ask = core
        .act(Action::QuickView, 20, 1)
        .preview
        .flatten()
        .unwrap();
    core.act(Action::View, 20, 1);
    let contents = [
        Content::Reading,
        Content::Text { note: None },
        Content::Text {
            note: Some("Début du fichier : 2 Mo sur 480 Mo".into()),
        },
        Content::Image {
            width: Some(8192),
            height: Some(4572),
        },
        Content::Image {
            width: None,
            height: None,
        },
        Content::Pdf {
            pages: vec![[595.0, 842.0], [842.5, 595.0]],
        },
        Content::Info { line: None },
        Content::Info {
            line: Some("Ce fichier est en ligne seulement.".into()),
        },
        Content::Failed {
            message: "Impossible de lire ce fichier : Accès refusé.".into(),
        },
    ];
    let previews: Vec<_> = contents
        .into_iter()
        .map(|content| {
            core.on_preview(ask.token, content, vec![["Pages".into(), "2".into()]]);
            core.snapshot().preview.unwrap()
        })
        .collect();
    let viewer = core.snapshot().viewer.unwrap();
    let all = serde_json::json!({ "previews": previews, "viewer": viewer });
    let got = serde_json::to_string_pretty(&all).unwrap() + "\n";
    check(&fixture("previews.json"), &got);
}

/// Utilisation du disque while it walks and once stopped, with the cell of the smallest entries,
/// folders unreadable and files online only: their own fixture, `snapshot.json` keeping it closed.
#[test]
fn disk_usage_matches_fixture() {
    let mut core = state();
    // (on `..`: the folder shown, a path the same on Linux and Windows)
    core.act(Action::First, 20, 1);
    let job = core.disk_usage_toggle().disk_usage.unwrap();
    let top = |name: &str, size, dir, done| TopEntry {
        name: name.into(),
        size,
        files: 3,
        dir,
        done,
    };
    let progress = UsageProgress {
        files: 1234,
        uncounted: Uncounted::default(),
        top: vec![
            top("target", 900, true, false),
            top("Cargo.toml", 1, false, true),
        ],
    };
    core.on_disk_usage(job.token, UsageNews::Progress(progress));
    let running = core.snapshot().disk_usage.unwrap();
    let listed = |name: &str, size, dir| Listed {
        name: name.into(),
        size,
        dir,
    };
    let mut entries = vec![
        listed("target", 0, true),
        listed("Cargo.toml", 4_000, false),
    ];
    entries.extend((0..3).map(|i| listed(&format!("note{i}.md"), 2, false)));
    let n = entries.len();
    let chunks = vec![
        Chunk::new(1, 0, &entries),
        Chunk::new(
            n as u32 + 1,
            1,
            &[listed("debug", 0, true), listed("app.exe", 96_000, false)],
        ),
    ];
    let uncounted = Uncounted {
        unreadable: 3,
        online_only: 2,
    };
    let tree = DiskTree::assemble(&job.root, n + 3, chunks, uncounted, true);
    let done = UsageNews::Done {
        tree: Arc::new(tree),
        gone: false,
    };
    core.on_disk_usage(job.token, done);
    core.act(Action::OtherPane, 20, 1);
    let stopped = core.snapshot().disk_usage.unwrap();
    let all = serde_json::json!({ "running": running, "stopped": stopped });
    let got = serde_json::to_string_pretty(&all).unwrap() + "\n";
    check(&fixture("disk_usage.json"), &got);
}

/// The « Agents » panel with a line in each state, and each question of an agent on screen: their
/// own fixture, `snapshot.json` having no agent.
#[test]
fn agents_match_fixture() {
    use hold_core::ops::queue::Lanes;
    use hold_core::ops::{
        Done, Failure, Mode, OnConflict, OpId, Outcome, Progress, Source, Stamp, Work,
    };
    use hold_core::path::join;
    use hold_core::state::{Conflict, Facts};

    let mut core = state();
    // (the operations' end, in milliseconds since 1970: 2026-12-21 11:33 UTC)
    core.set_agents_wall_clock(Arc::new(|| 1_797_780_780_000));
    let codex = core.agent_joined("codex");
    let agent = core.agent_joined("claude-code");
    let sources = |dir: &str, n: usize| -> Vec<Source> {
        let one = |i| Source::new(Path::new(dir), &format!("facture-{i:03}.pdf"), false);
        (1..=n).map(one).collect()
    };
    let transfer = |mode, sources, dest: &str| Work::Transfer {
        mode,
        sources,
        dest: dest.into(),
        folder: true,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: None,
    };
    let disk = |n| Lanes {
        disks: vec![n],
        network: false,
        connections: Vec::new(),
    };
    let made = |path: &str| Done::Created { path: path.into() };
    let did = |done| Outcome {
        done,
        ..Outcome::default()
    };
    let moved = |dest: &str, n| -> Vec<Done> {
        let done = |s: Source| Done::Moved {
            to: join(Path::new(dest), &s.name),
            from: s.path,
        };
        sources(r"C:\Scans", n).into_iter().map(done).collect()
    };
    let over = |core: &mut Core, id: OpId, outcome| {
        core.on_op_lanes(id, disk(9));
        core.on_op_done(id, outcome);
    };

    let folder = r"E:\Sauvegarde\2026-12";
    let new = Work::NewFolder {
        path: folder.into(),
    };
    let (id, _) = core.agent_start(codex, new, true);
    over(&mut core, id, did(vec![made(folder)]));
    core.agent_left(codex);

    // done, without a way back; done with errors; undone; stopped; refused
    let wsl = r"\\wsl.localhost\Ubuntu\home\projets";
    let work = transfer(Mode::Copy, sources(r"D:\Projets", 8), wsl);
    let (id, _) = core.agent_start(agent, work, false);
    let copy = made(r"\\wsl.localhost\Ubuntu\home\projets\facture-001.pdf");
    over(&mut core, id, did(vec![copy]));
    let work = transfer(Mode::Copy, sources(r"D:\Projets", 1248), r"E:\Sauvegarde");
    let (id, _) = core.agent_start(agent, work, true);
    let failed = |name: &str| Failure {
        name: name.into(),
        message: "Accès refusé.".into(),
        check: None,
    };
    let outcome = Outcome {
        failed: vec![failed("notes.db"), failed("cles.pem")],
        links: 1,
        links_named: vec!["raccourci".into()],
        ..did(vec![made(r"E:\Sauvegarde\facture-001.pdf")])
    };
    over(&mut core, id, outcome);
    let work = transfer(Mode::Move, sources(r"C:\Scans", 12), r"D:\Factures");
    let (id, _) = core.agent_start(agent, work.clone(), true);
    over(&mut core, id, did(moved(r"D:\Factures", 12)));
    let (undo, _) = core.agent_undo(None, id).unwrap();
    let back = moved(r"D:\Factures", 12).into_iter().map(|d| match d {
        Done::Moved { from, to } => Done::Moved { from: to, to: from },
        other => other,
    });
    core.on_op_done(undo, did(back.collect()));
    let (id, _) = core.agent_start(agent, work.clone(), true);
    core.on_op_lanes(id, disk(9));
    core.agent_cancel(None, id).unwrap();
    let outcome = Outcome {
        cancelled: true,
        ..did(moved(r"D:\Factures", 4))
    };
    core.on_op_done(id, outcome);
    let deletion = |dir: &str, n| -> Vec<ToDelete> {
        let seen = Stamp {
            dir: false,
            size: 1,
            modified_ms: 0,
            id: None,
        };
        let one = |source: Source| ToDelete {
            real: source.path.clone(),
            source,
            seen,
        };
        sources(dir, n).into_iter().map(one).collect()
    };
    let id = core.agent_ask_delete(agent, deletion(r"D:\Factures\2019", 3));
    core.agent_question_open(id);
    core.agent_approve(id, false);
    // done, and can be undone
    let rename = Work::Rename {
        from: r"D:\Factures\scan.pdf".into(),
        to: r"D:\Factures\facture-12.pdf".into(),
    };
    let (id, _) = core.agent_start(agent, rename, true);
    let renamed = Done::Renamed {
        from: r"D:\Factures\scan.pdf".into(),
        to: r"D:\Factures\facture-12.pdf".into(),
    };
    core.on_op_done(id, did(vec![renamed]));
    // under way, waiting behind it, and the two questions
    let (id, _) = core.agent_start(agent, work.clone(), true);
    core.on_op_lanes(id, disk(1));
    let progress = Progress {
        bytes: 62,
        total_bytes: 100,
        ..Progress::default()
    };
    core.on_op_progress(id, progress);
    let (id, _) = core.agent_start(agent, work, true);
    core.on_op_lanes(id, disk(1));
    let work = transfer(Mode::Copy, sources(r"D:\Projets", 12), r"E:\Sauvegarde");
    let (copy, _) = core.agent_start(agent, work, true);
    core.on_op_lanes(copy, disk(2));
    let facts = |size, modified_ms| Facts { size, modified_ms };
    let conflict = |name: &str| Conflict {
        source: join(Path::new(r"D:\Projets"), name),
        name: name.into(),
        folder: r"E:\Sauvegarde".into(),
        new: facts(1_258_291, 1_797_780_780_000),
        existing: facts(1_153_434, 1_797_586_860_000),
        there: hold_core::ops::Stamp {
            dir: false,
            size: 1_153_434,
            modified_ms: 1_797_586_860_000,
            id: Some(7),
        },
        mismatched: false,
        free_name: "rapport (2).pdf".into(),
        limit: None,
    };
    core.on_op_conflicts(copy, vec![conflict("rapport.pdf"), conflict("b.pdf")]);
    let delete = core.agent_ask_delete(agent, deletion(r"D:\Factures\2019", 102));

    let shown = |core: &mut Core, id: OpId| {
        core.agent_question_open(id);
        let now = core.snapshot();
        serde_json::json!({ "agents": now.agents, "ops": now.ops })
    };
    let (delete, copy) = (shown(&mut core, delete), shown(&mut core, copy));
    // a synchronisation, one of whose files would be lost
    let mut plan = AgentSync::new(
        r"D:\Photos".into(),
        r"E:\Sauvegarde".into(),
        SyncMode::Mirror,
    );
    let item = |name: &str, dir, size| hold_core::compare::Facts {
        name: name.into(),
        dir,
        size,
        modified_ms: 1,
        link: false,
    };
    let line = |left, right, base| hold_core::compare::Line {
        folder: String::new(),
        left,
        right,
        base,
        why: None,
    };
    let older = item("neuf.jpg", false, 1);
    plan.add(&line(Some(item("seul.jpg", false, 1)), None, Sign::Right));
    plan.add(&line(
        Some(item("neuf.jpg", false, 2)),
        Some(older),
        Sign::Right,
    ));
    plan.add(&line(None, Some(item("vieux", true, 0)), Sign::Left));
    plan.erased = plan.replaced().cloned().collect();
    plan.undoable = false;
    plan.bin[0].measured(1204, 2_254_857_830);
    let sync = core.agent_ask_sync(agent, &plan, Touched::default());
    let sync = shown(&mut core, sync);
    let all = serde_json::json!({ "delete": delete, "conflict": copy, "sync": sync });
    let got = serde_json::to_string_pretty(&all).unwrap() + "\n";
    check(&fixture("agents.json"), &got);
}

/// The copies an earlier Hold left cut off (lot 8): one whose drives are there, one whose
/// destination drive is not plugged in. Their own fixture, for PR 13's cards; the copies window
/// opens with them (decision 26).
#[test]
fn cut_copies_match_fixture() {
    use hold_core::ops::{CutCopy, Mode};

    let mut core = state();
    core.show_cut_copies();
    // (cut on 2026-12-25 at 10:58 UTC)
    let cut_ms = 1_798_196_280_000;
    core.on_interrupted(vec![
        CutCopy {
            journal: r"C:\Users\moi\AppData\Local\dev.hold.app\journal\4812-1798195000000-0.jrn"
                .into(),
            mode: Mode::Copy,
            sources: vec![r"D:\Photos\2026".into()],
            dest: r"C:\Sauvegarde".into(),
            files: 1248,
            done: 812,
            cut_ms,
            verify: false,
        },
        CutCopy {
            journal: r"C:\Users\moi\AppData\Local\dev.hold.app\journal\4812-1798195600000-1.jrn"
                .into(),
            mode: Mode::Move,
            sources: vec![
                r"C:\Scans\2024".into(),
                r"C:\Scans\2025".into(),
                r"C:\Scans\factures.pdf".into(),
            ],
            dest: r"F:\Archives".into(),
            files: 340,
            done: 51,
            cut_ms,
            verify: true,
        },
    ]);
    let all = serde_json::json!({ "ops": core.snapshot().ops });
    let got = serde_json::to_string_pretty(&all).unwrap() + "\n";
    check(&fixture("cut_copies.json"), &got);
}

#[test]
fn rows_match_fixture() {
    let core = state();
    let tab = core.snapshot().panes[0].tab.clone();
    let page = core.rows(tab.id, tab.generation, 0, 128).unwrap();
    let got = serde_json::to_string_pretty(&page).unwrap() + "\n";
    check(&fixture("rows.json"), &got);
}

/// « Comparer les dossiers » open on two panes, its comparison stopped with a line of each sign,
/// « Asymétrique » checked, a way chosen by hand and a line with its reason: the window's head and
/// a slice of its lines, their own fixture (the TypeScript guards read it, lot 8 PR 6).
#[test]
fn compare_matches_fixture() {
    use hold_core::compare::{Facts, Line, Sign, Why};
    use hold_core::keymap::Action;
    use hold_core::state::{CompareChoices, CompareEnd};

    let pane = |path: &str| PaneSession {
        tabs: vec![TabSession {
            path: path.into(),
            sort: SortSpec::default(),
            view: View::Details,
            locked: false,
            group_by: Default::default(),
        }],
        active: 0,
    };
    let settings = Settings {
        session: Session {
            panes: vec![
                pane(r"D:\Documents\Association"),
                pane(r"E:\Sauvegarde\Association"),
            ],
            active_pane: 0,
            split: true,
        },
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    let _ = core.start();
    let job = core
        .act(Action::CompareFolders, 20, 1)
        .compare
        .expect("a comparison");
    let at = 1_797_586_860_000;
    let facts = |name: &str, dir, size, modified_ms| Facts {
        name: name.into(),
        dir,
        size,
        modified_ms,
        link: false,
    };
    let line = |folder: &str, left, right, base, why| Line {
        folder: folder.into(),
        left,
        right,
        base,
        why,
    };
    let lines = vec![
        line(
            "",
            Some(facts("budget-2027.xlsx", false, 59_597, at + 60_000)),
            Some(facts("budget-2027.xlsx", false, 53_145, at)),
            Sign::Right,
            None,
        ),
        line(
            "",
            None,
            Some(facts("brouillon-ag.docx", false, 18_841, at)),
            Sign::Left,
            None,
        ),
        line(
            "",
            Some(facts("compte-rendu.docx", false, 31_744, at)),
            Some(facts("compte-rendu.docx", false, 34_406, at + 60_000)),
            Sign::Left,
            None,
        ),
        line(
            "",
            Some(facts("membres.csv", false, 13_107, at)),
            Some(facts("membres.csv", false, 13_107, at)),
            Sign::Equal,
            None,
        ),
        line(
            "",
            Some(facts("Archives", true, 0, at)),
            Some(facts("Archives", false, 512, at)),
            Sign::Differs,
            Some(Why::KindDiffers),
        ),
        line(
            "Photos",
            Some(facts("repas.jpg", false, 3_040_870, at)),
            Some(facts("repas.jpg", false, 3_040_870, at)),
            Sign::Differs,
            Some(Why::ContentDiffers),
        ),
    ];
    core.on_compare_found(job.token, lines, 1240);
    core.on_compare_done(
        job.token,
        CompareEnd {
            cancelled: true,
            unreadable_count: 2,
            links_not_entered: 1,
            too_deep: 1,
            ..CompareEnd::default()
        },
    );
    let head = core.snapshot().compare.unwrap();
    let id = head.id;
    // (« Asymétrique » only changes the signs: the lines stay, where any other option compares again)
    let choices = CompareChoices {
        asymmetric: true,
        ..head.options
    };
    let _ = core.compare_set(id, choices);
    // (`repas.jpg`, ≠: turned three times, → ← then nothing)
    for _ in 0..3 {
        let _ = core.compare_way(id, 5);
    }
    let mut filters = core.snapshot().compare.unwrap().filters;
    filters.equal = true;
    let _ = core.compare_filter(id, filters);
    let all = serde_json::json!({
        "compare": core.snapshot().compare,
        "lines": core.compare_lines(id, 0, 200),
    });
    let got = serde_json::to_string_pretty(&all).unwrap() + "\n";
    check(&fixture("compare.json"), &got);
}

#[test]
fn the_sort_in_the_fixture_is_the_default_one() {
    // the fixture shows `{"key":"name","dir":"asc"}`: a change of default shows here first
    assert_eq!(
        SortSpec::default(),
        SortSpec {
            key: SortKey::Name,
            dir: SortDir::Asc
        }
    );
}

/// Ctrl Maj F5's window as the front draws it (lot 8): `Photos` and `budget-2027.xlsx` marked on
/// `D:\Documents`, the links going to `E:\Sauvegarde` (another volume, NTFS, symbolic links
/// allowed): the junction and the hard link greyed with their reason, and a shortcut's name
/// already taken there.
#[test]
fn link_matches_fixture() {
    use hold_core::links::LinkFacts;

    let pane = |path: &str| PaneSession {
        tabs: vec![TabSession {
            path: path.into(),
            sort: SortSpec::default(),
            view: View::Details,
            locked: false,
            group_by: Default::default(),
        }],
        active: 0,
    };
    let settings = Settings {
        session: Session {
            panes: vec![pane(r"D:\Documents"), pane(r"E:\Sauvegarde")],
            active_pane: 0,
            split: true,
        },
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    let fx = core.start();
    let at = 1_797_586_860_000;
    for job in &fx.list {
        let entries: Arc<[Entry]> = if job.dir == Path::new(r"D:\Documents") {
            vec![
                Entry::new("Photos", EntryKind::Dir, 0, at, 0),
                Entry::new("budget-2027.xlsx", EntryKind::File, 59_597, at, 0),
            ]
        } else {
            vec![Entry::new(
                "budget-2027 - Raccourci.lnk",
                EntryKind::File,
                1_024,
                at,
                0,
            )]
        }
        .into();
        let order: Arc<[u32]> = (0..entries.len() as u32).collect();
        core.on_progress(job.tab, job.generation, entries, order, true);
    }
    core.act(Action::Down, 20, 1);
    core.act(Action::MarkNoSize, 20, 1);
    core.act(Action::MarkNoSize, 20, 1);
    let job = core
        .act(Action::CreateLink, 20, 1)
        .link_checks
        .pop()
        .expect("the window asks what Windows allows");
    core.on_link_check(
        job.id,
        LinkFacts {
            dest_ntfs: true,
            symlinks: true,
            dest_volume: r"E:\".into(),
            volumes: vec![r"D:\".into(), r"D:\".into()],
            taken: vec!["budget-2027 - raccourci.lnk".into()],
        },
    );
    let link = core.snapshot().link.expect("the window is open");
    let got = serde_json::to_string_pretty(&serde_json::json!({ "link": link })).unwrap() + "\n";
    check(&fixture("link.json"), &got);
}

/// Les doublons in the measure of `C:\Users\Moi` (lot 8, PR 21), as the mockup draws them: a search
/// reading (« Lecture… 1,2 Go sur 8,4 Go »), one that found nothing, and one done with its three
/// groups, two copies of `ffmpeg.dll` protected, marks, three files skipped, and the refusal said by
/// Space on the last copy of `IMG_2041.jpg` not marked. Their own fixture, for PR 21's pane;
/// `snapshot.json` has no search (`"duplicates": null`).
#[test]
fn duplicates_match_fixture() {
    use hold_core::duplicates::{Dup, DupNews, DupOutcome, Group};

    let settings = Settings {
        session: Session {
            panes: vec![PaneSession {
                tabs: vec![TabSession {
                    path: r"C:\Users\Moi".into(),
                    sort: SortSpec::default(),
                    view: View::Details,
                    locked: false,
                    group_by: Default::default(),
                }],
                active: 0,
            }],
            active_pane: 0,
            split: false,
        },
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"C:\Users\Moi"), Env::plain());
    let fx = core.start();
    let job = &fx.list[0];
    let at = 1_797_586_860_000;
    let entries: Arc<[Entry]> = vec![
        Entry::new("Downloads", EntryKind::Dir, 0, at, 0),
        Entry::new("Pictures", EntryKind::Dir, 0, at, 0),
        Entry::new("Videos", EntryKind::Dir, 0, at, 0),
    ]
    .into();
    let order: Arc<[u32]> = vec![0, 1, 2].into();
    core.on_progress(job.tab, job.generation, entries, order, true);
    // (on `..`: the folder shown is measured)
    core.act(Action::First, 20, 1);
    let job = core.disk_usage_toggle().disk_usage.unwrap();
    let listed = |name: &str| Listed {
        name: name.into(),
        size: 0,
        dir: true,
    };
    let chunks = vec![Chunk::new(
        1,
        0,
        &[listed("Downloads"), listed("Pictures"), listed("Videos")],
    )];
    let tree = DiskTree::assemble(&job.root, 4, chunks, Uncounted::default(), true);
    let done = UsageNews::Done {
        tree: Arc::new(tree),
        gone: false,
    };
    core.on_disk_usage(job.token, done);

    let gib = |tenths: u64| tenths * (1 << 30) / 10;
    let search = core.duplicates_start().duplicates.unwrap();
    let progress = DupNews::Progress {
        done: gib(12),
        total: gib(84),
    };
    core.on_duplicates(search.token, progress);
    let reading = core.snapshot().duplicates.unwrap();
    core.on_duplicates(search.token, DupNews::Done(DupOutcome::default()));
    let none = core.snapshot().duplicates.unwrap();

    let users = r"C:\Users\Moi";
    let copy = |folder: &str, name: &str, modified_ms, protected| Dup {
        path: PathBuf::from(format!(r"{folder}\{name}")),
        modified_ms,
        links: Vec::new(),
        protected,
    };
    let mib = |tenths: u64| tenths * (1 << 20) / 10;
    let demo = "demo-berth.mp4";
    let img = "IMG_2041.jpg";
    let dll = "ffmpeg.dll";
    let mut outcome = DupOutcome {
        groups: vec![
            Group {
                size: mib(4120),
                files: vec![
                    copy(
                        &format!(r"{users}\Downloads"),
                        demo,
                        1_793_869_920_000,
                        false,
                    ),
                    copy(&format!(r"{users}\Videos"), demo, 1_793_731_200_000, false),
                ],
            },
            Group {
                size: mib(38),
                files: vec![
                    copy(
                        &format!(r"{users}\Desktop\à trier"),
                        img,
                        1_788_345_840_000,
                        false,
                    ),
                    copy(
                        &format!(r"{users}\Downloads"),
                        img,
                        1_794_645_000_000,
                        false,
                    ),
                    copy(
                        &format!(r"{users}\Pictures\Téléphone"),
                        img,
                        1_786_543_380_000,
                        false,
                    ),
                    copy(
                        &format!(r"{users}\Pictures\Vacances 2026"),
                        img,
                        1_787_260_500_000,
                        false,
                    ),
                ],
            },
            Group {
                size: mib(28),
                files: vec![
                    copy(
                        r"C:\Program Files (x86)\Lecteur",
                        dll,
                        1_749_978_000_000,
                        true,
                    ),
                    copy(r"C:\Program Files\Berth", dll, 1_790_856_000_000, true),
                    copy(
                        &format!(r"{users}\Downloads"),
                        dll,
                        1_797_782_700_000,
                        false,
                    ),
                ],
            },
        ],
        skipped: 3,
        cancelled: false,
    };
    // (as the engine gives them: the copies from the oldest, as the mockup)
    hold_core::duplicates::order(&mut outcome.groups);
    let search = core.duplicates_start().duplicates.unwrap();
    core.on_duplicates(search.token, DupNews::Done(outcome));
    // (the mockup's marks, then Space on the last copy of IMG_2041.jpg not marked: refused)
    for (group, copy) in [(0, 1), (1, 1), (1, 2), (1, 3), (1, 0)] {
        core.duplicates_toggle(group, copy);
    }
    let found = core.snapshot().duplicates.unwrap();
    let all = serde_json::json!({ "reading": reading, "none": none, "found": found });
    let got = serde_json::to_string_pretty(&all).unwrap() + "\n";
    check(&fixture("duplicates.json"), &got);
}

/// « Comparer deux fichiers » (lot 8, PR 34), opened from a line of « Comparer les dossiers »:
/// the screen while it reads, two texts with their rows (the right one read only), « Ignorer
/// les espaces » on, the same bytes, not text, too big, and a file not read.
#[test]
fn compare_files_matches_fixture() {
    use hold_core::compare::{Facts, Line, Sign};
    use hold_core::state::{FileFacts, FilesRead};

    let pane = |path: &str| PaneSession {
        tabs: vec![TabSession {
            path: path.into(),
            sort: SortSpec::default(),
            view: View::Details,
            locked: false,
            group_by: Default::default(),
        }],
        active: 0,
    };
    let settings = Settings {
        session: Session {
            panes: vec![pane(r"D:\Site"), pane(r"E:\Sauvegarde\Site")],
            active_pane: 0,
            split: true,
        },
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    let _ = core.start();
    let job = core.act(Action::CompareFolders, 20, 1).compare.unwrap();
    let at = 1_797_586_860_000;
    let facts = |size| Facts {
        name: "logo.svg".into(),
        dir: false,
        size,
        modified_ms: at,
        link: false,
    };
    let line = Line {
        folder: "images".into(),
        left: Some(facts(412)),
        right: Some(facts(398)),
        base: Sign::Differs,
        why: None,
    };
    let _ = core.on_compare_found(job.token, vec![line], 1);
    let compare = core.snapshot().compare.unwrap().id;
    let open = |core: &mut Core| {
        let job = core
            .compare_files_from_compare(compare, 0)
            .compare_files
            .unwrap();
        (job.token, core.snapshot().compare_files.unwrap().id)
    };
    let file = |size: usize, read_only| FileFacts {
        size: size as u64,
        modified_ms: at,
        read_only,
    };
    let left = "\u{feff}<svg width=\"64\" height=\"64\">\n  <rect fill=\"#c8553d\"/>\n  <circle r=\"20\"/>\n  <title>Logo</title>\n  <g/>\n</svg>\n";
    let right = "<svg width=\"64\" height=\"64\">\n  <rect fill=\"#2f6f5e\"/>\n  <desc>Berth</desc>\n  <title>Logo</title>\n  <g/> \n</svg>\n";
    let texts = |l: &str, r: &str, ro| FilesRead::Both {
        left: (file(l.len(), false), l.as_bytes().to_vec()),
        right: (file(r.len(), ro), r.as_bytes().to_vec()),
    };

    let (token, id) = open(&mut core);
    let reading = core.snapshot().compare_files;
    core.on_compare_files_read(token, texts(left, right, true));
    let _ = core.compare_files_next(id);
    let differences = core.snapshot().compare_files;
    let rows = core.compare_files_lines(id, 0, 200);
    let _ = core.compare_files_ignore_spaces(id, true);
    let ignoring = core.snapshot().compare_files;
    let _ = core.compare_files_ignore_spaces(id, false);
    let _ = core.compare_files_close(id);

    let mut verdict = |read: FilesRead| {
        let (token, id) = open(&mut core);
        core.on_compare_files_read(token, read);
        let shown = core.snapshot().compare_files;
        let _ = core.compare_files_close(id);
        shown
    };
    let same = verdict(texts(left, left, false));
    let not_text = verdict(FilesRead::Both {
        left: (file(6, false), b"PK\x03\x04\0\x01".to_vec()),
        right: (file(6, false), b"PK\x03\x04\0\x02".to_vec()),
    });
    let too_big = verdict(FilesRead::TooBig {
        left: file(20 << 20, false),
        right: file(20 << 20, false),
        first_difference: Some(1042),
    });
    let failed = verdict(FilesRead::Failed {
        reason: "le fichier est utilisé par un autre programme.".into(),
    });
    let all = serde_json::json!({
        "reading": reading,
        "differences": differences,
        "rows": rows,
        "ignoring": ignoring,
        "same": same,
        "notText": not_text,
        "tooBig": too_big,
        "failed": failed,
    });
    let got = serde_json::to_string_pretty(&all).unwrap() + "\n";
    check(&fixture("compare-files.json"), &got);
}

/// The remote sessions (sources distantes, PR 2c): `vps-prod` connecting and asking for its
/// password after its key did not do, `aws-perso` lost after a try. Their own fixture, for the
/// views of the kinds; `snapshot.json` has no session.
#[test]
fn sessions_match_fixture() {
    use hold_core::remote::{ConnectionId, Health, Refusal, RemoteKind};
    let settings = Settings {
        connections: serde_json::json!([
            { "id": "c1", "name": "vps-prod", "kind": "sftp", "host": "vps-prod.exemple.fr",
              "port": 22, "user": "deploy" },
            { "id": "c2", "name": "aws-perso", "kind": "sftp", "host": "backup.exemple.fr",
              "port": 22, "user": "moi" }
        ]),
        next_connection_id: serde_json::json!(3),
        ..Settings::default()
    };
    let env = Env {
        offered: &[RemoteKind::Sftp],
        ..Env::plain()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\Projets"), env);
    let fx = core.start();
    let tab = fx.list[0].tab;
    let open = |core: &mut Core, to: &str| core.navigate(tab, to).connect[0].attempt;
    let backup = open(&mut core, "<sftp c2>/srv");
    core.on_remote_open(ConnectionId::Saved(2), backup, Ok(()));
    core.on_remote_health(ConnectionId::Saved(2), Health::Lost { tries: 1 });
    let vps = open(&mut core, "<sftp c1>/var/www");
    core.on_remote_step(
        ConnectionId::Saved(1),
        vps,
        "Authentification par la clé id_ed25519",
    );
    let tried = Some("La clé id_ed25519 n'a pas suffi.".to_string());
    core.on_remote_open(
        ConnectionId::Saved(1),
        vps,
        Err(Refusal::NeedsSecret { tried }),
    );
    let day = open(&mut core, "sftp://ops@ftp-ops.exemple.fr/pub");
    core.on_remote_open(ConnectionId::Typed(1), day, Ok(()));
    let form = core.connection(ConnectionId::Saved(1)).unwrap().clone();
    let trial = core.connection_test(form, None).test[0].attempt;
    core.on_connection_test(trial, Ok(std::time::Duration::from_millis(412)));
    let connections = core.snapshot().connections;
    let got = serde_json::to_string_pretty(&serde_json::json!({ "connections": connections }))
        .unwrap()
        + "\n";
    check(&fixture("sessions.json"), &got);
}

/// The bastions (`docs/specs/2026-12-29-hold-bastions-design.md`): « Bastion prod », through
/// which srv-rapports goes, « Bastion test », and a connection whose bastion is gone; the test of
/// a new one that asks its key's passphrase, then a first key, then has let in. Their own
/// fixture; `snapshot.json` has none.
#[test]
fn bastions_match_fixture() {
    use hold_core::remote::{Refusal, RemoteKind, Secret};
    use hold_core::state::bastion_draft;
    let connection = |id: &str, name: &str, host: &str, bastion: Option<&str>| {
        let mut c = serde_json::json!({ "id": id, "name": name, "kind": "sftp", "host": host,
            "port": 22, "user": "alice" });
        if let Some(bastion) = bastion {
            c["bastion"] = bastion.into();
        }
        c
    };
    let settings = Settings {
        connections: serde_json::json!([
            connection("c1", "vps-prod", "vps-prod.exemple.fr", None),
            connection("c2", "srv-rapports", "srv-rapports.exemple.lan", Some("b1")),
            connection("c3", "srv-interne", "srv-interne.exemple.lan", Some("b7")),
        ]),
        next_connection_id: serde_json::json!(4),
        bastions: serde_json::json!([
            { "id": "b1", "name": "Bastion prod", "host": "bastion.exemple.fr", "port": 22,
              "user": "alice", "auth": "key", "key": "~/.ssh/id_bastion", "remember": true },
            { "id": "b2", "name": "Bastion test", "host": "198.51.100.7", "port": 2222,
              "user": "alice", "auth": "agent", "key": "", "remember": true }
        ]),
        next_bastion_id: serde_json::json!(8),
        ..Settings::default()
    };
    let env = Env {
        offered: &[RemoteKind::Sftp],
        ..Env::plain()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\Projets"), env);
    let form = serde_json::json!({ "name": "Bastion client", "address": "alice@203.0.113.20",
        "auth": "key", "key": "~/.ssh/id_client", "remember": true });
    let asks = |refusal: Refusal| Refusal::AtBastion {
        name: "Bastion client".into(),
        address: "203.0.113.20:22".into(),
        refusal: Box::new(refusal),
    };
    let trial = |core: &Core| core.snapshot().connections.bastion_trial;
    let fx = core.bastion_test(bastion_draft(&form).unwrap(), None);
    let attempt = fx.test_bastion[0].attempt;
    let new = Refusal::UnknownHost {
        host: "203.0.113.20:22 (203.0.113.20)".into(),
        key: "ED25519 SHA256:k3J0wqQ8m2vZx9TfL4bN7cR1yU6pE5sA0dH8gK2jW3o".into(),
        known_hosts: r"C:\Users\Alice\.ssh\known_hosts".into(),
    };
    core.on_bastion_test(attempt, Err(asks(new)));
    let host_new = trial(&core);
    let attempt = core.bastion_test_answer(attempt, None).test_bastion[0].attempt;
    core.on_bastion_test(attempt, Err(asks(Refusal::NeedsSecret { tried: None })));
    let connections = core.snapshot().connections;
    let fx = core.bastion_test_answer(attempt, Some(Secret::new("x")));
    core.on_bastion_test(fx.test_bastion[0].attempt, Ok(()));
    let reached = trial(&core);
    let got = serde_json::to_string_pretty(&serde_json::json!({
        "connections": connections,
        "hostNew": host_new,
        "reached": reached,
    }))
    .unwrap()
        + "\n";
    check(&fixture("bastions.json"), &got);
}

/// An SMB server (PR 3), for the views of PR 4: a tab on its way to `\\nas\photos` (the pane's
/// « Connexion à nas… » with its step), then the account window, then its conflict with Hold's
/// own access. Their own fixture; `snapshot.json` has none of them.
#[test]
fn smb_matches_fixture() {
    use hold_core::archive::Password;
    use hold_core::listing::ListError;
    use hold_core::ops::view::AccountConflict;
    use hold_core::state::ConnectError;
    let mut core = Core::new(
        Settings::default(),
        PathBuf::from(r"D:\Projets"),
        Env::plain(),
    );
    let fx = core.start();
    let tab = fx.list[0].tab;
    let job = core.navigate(tab, r"\\nas\photos").list[0].clone();
    core.on_step(tab, job.generation, hold_core::listing::STEP_PROBE);
    let snapshot = core.snapshot();
    let connecting = snapshot.panes[snapshot.active_pane].tab.connecting.clone();
    core.on_failed(tab, job.generation, ListError::Account);
    let asked = core.snapshot().dialog;
    let shown = asked.as_ref().map(|d| d.shown).unwrap();
    let ask = core
        .account_submit(shown, r"NAS\moi", Password::new("x"), true)
        .accounts[0]
        .ask;
    let user = r"NAS\ancien".to_string();
    core.on_account(
        ask,
        Err(ConnectError::Conflict(AccountConflict::Hold { user })),
    );
    let conflict = core.snapshot().dialog;
    let got = serde_json::to_string_pretty(&serde_json::json!({
        "connecting": connecting,
        "account": asked,
        "conflict": conflict,
    }))
    .unwrap()
        + "\n";
    check(&fixture("smb.json"), &got);
}

/// A folder of a Git repository (lot 8, PR 30): a page of rows with each row's state, the
/// pane's line with the branch, and the line of a repository too slow; their own fixture, for
/// the view of PR 32 and the TypeScript guards (decision 208). `snapshot.json` and `rows.json`
/// stay without them: no Git known, nothing is sent.
#[test]
fn git_matches_fixture() {
    use hold_core::git::{Outcome, parse_porcelain_v2};
    use hold_core::state::GitLine;

    let settings = Settings {
        session: Session {
            panes: vec![PaneSession {
                tabs: vec![TabSession {
                    path: r"D:\Projets\hold\src".into(),
                    sort: SortSpec::default(),
                    view: View::Details,
                    locked: false,
                    group_by: Default::default(),
                }],
                active: 0,
            }],
            active_pane: 0,
            split: false,
        },
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    let fx = core.start();
    let job = &fx.list[0];
    let at = 1_797_586_860_000;
    let entries: Arc<[Entry]> = vec![
        Entry::new("views", EntryKind::Dir, 0, at, 0),
        Entry::new("build", EntryKind::Dir, 0, at, 0),
        Entry::new("main.rs", EntryKind::File, 2_048, at, 0),
        Entry::new("new.rs", EntryKind::File, 512, at, 0),
        Entry::new("lib.rs", EntryKind::File, 4_096, at, 0),
        Entry::new("merge.rs", EntryKind::File, 1_024, at, 0),
        Entry::new("clean.rs", EntryKind::File, 100, at, 0),
    ]
    .into();
    let order: Arc<[u32]> = (0..entries.len() as u32).collect();
    core.on_progress(job.tab, job.generation, entries, order, true);
    let asked = core.on_listed(job.tab).git;
    assert_eq!(asked.len(), 1, "the folder listed asks its Git state");
    let h = "N... 100644 100644 100644 aaaaaaa bbbbbbb";
    let raw: Vec<u8> = [
        "# branch.oid 1234567".to_string(),
        "# branch.head main".into(),
        "# branch.ab +2 -1".into(),
        format!("1 .M {h} src/main.rs"),
        format!("2 R. {h} R100 src/lib.rs"),
        "src/old.rs".into(),
        "u UU N... 100644 100644 100644 100644 aaaaaaa bbbbbbb ccccccc src/merge.rs".into(),
        "? src/new.rs".into(),
        format!("1 A. {h} src/views/list.rs"),
        "! src/build/".into(),
    ]
    .iter()
    .flat_map(|r| r.bytes().chain([0]))
    .collect();
    core.on_git(
        asked[0].tab,
        asked[0].epoch,
        Outcome::Repo {
            dir: "src".into(),
            status: parse_porcelain_v2(&raw),
        },
    );
    let tab = core.snapshot().panes[0].tab.clone();
    let rows = core.rows(tab.id, tab.generation, 0, 128).unwrap();
    let all = serde_json::json!({ "rows": rows, "line": tab.git, "slow": GitLine::Slow });
    let got = serde_json::to_string_pretty(&all).unwrap() + "\n";
    check(&fixture("git.json"), &got);
}

/// La palette de commandes (Ctrl K) as the front draws it, on a folder with one tab: the actions
/// Hold does, « Chercher les doublons » greyed with its reason, and the five last used.
#[test]
fn palette_matches_fixture() {
    let settings = Settings {
        palette_recent: [
            "multiRename",
            "swapPanes",
            "toggleHidden",
            "compareFolders",
            "copyPath",
        ]
        .map(String::from)
        .to_vec(),
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\Projets\berth"), Env::plain());
    core.start();
    core.act(Action::CommandPalette, 10, 1);
    let palette = core.snapshot().palette.expect("the palette is open");
    let got =
        serde_json::to_string_pretty(&serde_json::json!({ "palette": palette })).unwrap() + "\n";
    check(&fixture("palette.json"), &got);
}
