//! What the « Agents » panel shows: each agent, its operations in order, the words and the buttons
//! of each state, and the deletion asked.

use std::path::Path;

use super::agent_ops_tests::{act, conflict, copied, copy, did, disk, p, rename};
use super::ops_tests::{copy_to, ops, sample};
use super::*;
use crate::keymap::Action;
use crate::ops::agent_words::AgentOpKind;
use crate::ops::view::{ApprovalItem, QuestionView};
use crate::ops::{Done, Failure, Mode, OnConflict, OpId, Outcome, Progress, Source, Stamp, Work};

fn with_agent() -> (Core, AgentId) {
    let mut core = sample();
    act(&mut core, Action::Last);
    let agent = core.agent_joined("claude-code");
    (core, agent)
}

fn view(core: &Core) -> AgentsView {
    core.snapshot().agents.expect("an agent came")
}

/// The line of operation `id`.
fn row(core: &Core, id: OpId) -> AgentOpView {
    find(core, id).expect("the operation has a line")
}

fn find(core: &Core, id: OpId) -> Option<AgentOpView> {
    let mut all = view(core).agents.into_iter().flat_map(|a| a.ops);
    all.find(|op| op.id == id)
}

fn sources(dir: &str, n: usize) -> Vec<Source> {
    let one = |i| Source::new(Path::new(dir), &format!("f{i:04}.pdf"), false);
    (0..n).map(one).collect()
}

fn items(dir: &str, n: usize) -> Vec<ToDelete> {
    let stamp = |size| Stamp {
        dir: false,
        size,
        modified_ms: 0,
        id: None,
    };
    let seen = |(source, seen): (Source, Stamp)| ToDelete {
        real: source.path.clone(),
        source,
        seen,
    };
    let all = sources(dir, n).into_iter().zip((0..).map(stamp));
    all.map(seen).collect()
}

/// A move of `n` files of `C:\Scans` to `D:\Factures`.
fn moving(n: usize) -> Work {
    Work::Transfer {
        mode: Mode::Move,
        sources: sources(r"C:\Scans", n),
        dest: p(r"D:\Factures"),
        folder: true,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: None,
    }
}

/// What that move did of its first `n`.
fn moved(n: usize) -> Vec<Done> {
    let done = |s: Source| Done::Moved {
        to: crate::path::join(Path::new(r"D:\Factures"), &s.name),
        from: s.path,
    };
    sources(r"C:\Scans", n).into_iter().map(done).collect()
}

/// (state, status, detail, can_undo, can_show)
fn told(row: &AgentOpView) -> (AgentRowState, &str, &str, bool, bool) {
    (
        row.state,
        &row.status,
        &row.detail,
        row.can_undo,
        row.can_show,
    )
}

#[test]
fn nothing_shows_before_an_agent_comes() {
    let mut core = sample();
    assert_eq!(core.snapshot().agents, None);
    let agent = core.agent_joined("claude-code");
    let now = view(&core);
    assert_eq!((now.asking, now.running), (0, 0));
    assert_eq!(now.label, "Agents : rien en cours");
    assert_eq!(now.agents.len(), 1);
    assert!(now.agents[0].connected && now.agents[0].ops.is_empty());
    // gone without having done anything, nothing is left to show
    core.agent_left(agent);
    assert_eq!(core.snapshot().agents, None);
}

#[test]
fn one_that_left_stays_with_what_it_did_and_comes_back_as_itself() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, rename(r"D:\y\a", r"D:\y\b"), true);
    core.agent_left(agent);
    let now = view(&core);
    assert_eq!(now.agents.len(), 1);
    assert_eq!(now.agents[0].name, "claude-code");
    assert!(!now.agents[0].connected);
    assert_eq!(now.agents[0].ops[0].id, id);
    core.agent_joined("claude-code");
    let now = view(&core);
    assert_eq!(now.agents.len(), 1, "one section for one name");
    assert!(now.agents[0].connected && now.agents[0].ops.len() == 1);
}

#[test]
fn questions_come_first_then_what_works_then_the_latest() {
    let (mut core, claude) = with_agent();
    let codex = core.agent_joined("codex");
    let (old, _) = core.agent_start(claude, rename(r"D:\y\a", r"D:\y\b"), true);
    core.on_op_done(old, Outcome::default());
    let ask = core.agent_ask_delete(claude, items(r"D:\Factures\2019", 3));
    let (work, _) = core.agent_start(claude, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(work, disk(1));
    let (wait, _) = core.agent_start(claude, copy("b.txt", r"E:\S"), true);
    core.on_op_lanes(wait, disk(1));
    let (last, _) = core.agent_start(codex, rename(r"D:\y\c", r"D:\y\d"), true);
    core.on_op_done(last, Outcome::default());
    let now = view(&core);
    let names: Vec<&str> = now.agents.iter().map(|a| &*a.name).collect();
    assert_eq!(names, ["claude-code", "codex"]);
    let ids: Vec<OpId> = now.agents[0].ops.iter().map(|o| o.id).collect();
    assert_eq!(ids, [ask, work, wait, old]);
    assert_eq!((now.asking, now.running), (1, 2));
    assert_eq!(now.label, "Agents : 1 demande, 2 opérations en cours");
    assert_eq!(
        told(&row(&core, wait)),
        (
            AgentRowState::Waiting,
            "attend son tour",
            "après la copie en cours",
            false,
            false
        )
    );
}

#[test]
fn a_question_says_what_it_is_about() {
    let (mut core, agent) = with_agent();
    let ask = core.agent_ask_delete(agent, items(r"D:\Factures\2019", 3));
    let it = row(&core, ask);
    assert_eq!(it.title, "Supprimer définitivement 3 éléments");
    assert_eq!(it.kind, AgentOpKind::DeletePermanently);
    assert_eq!(
        told(&it),
        (
            AgentRowState::Approval,
            "attend votre réponse",
            r"dans D:\Factures\2019",
            false,
            false
        )
    );
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    core.on_op_conflicts(id, vec![conflict("a.txt")]);
    let it = row(&core, id);
    assert_eq!(it.title, r"Copier a.txt → E:\S");
    assert_eq!(
        told(&it),
        (
            AgentRowState::Asking,
            "attend votre réponse",
            "« a.txt » existe déjà",
            false,
            false
        )
    );
    // opened, the window says who asks and what it does
    assert_eq!(ops(&core).asked_for, None);
    core.agent_question_open(id);
    assert_eq!(ops(&core).asked_by.as_deref(), Some("claude-code"));
    assert_eq!(
        ops(&core).asked_for.as_deref(),
        Some(r"copie a.txt vers E:\S")
    );
    // « Plus tard »: nothing decided
    core.agent_question_close();
    assert_eq!(ops(&core).question, None);
    assert_eq!(row(&core, id).state, AgentRowState::Asking);
    assert_eq!(view(&core).asking, 2);
}

#[test]
fn under_way_it_has_a_bar_and_its_speed() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, moving(12), true);
    core.on_op_lanes(id, disk(1));
    let progress = Progress {
        bytes: 62,
        total_bytes: 100,
        ..Progress::default()
    };
    core.on_op_progress(id, progress);
    let it = row(&core, id);
    assert_eq!(it.title, r"Déplacer 12 fichiers → D:\Factures");
    assert_eq!(it.state, AgentRowState::Running);
    assert_eq!((it.percent, &*it.status), (Some(62), "62\u{a0}%"));
    assert!(it.can_show && !it.can_undo);
    // not one of the person's copies
    assert!(ops(&core).cards.is_empty() && ops(&core).indicator.is_none());
}

#[test]
fn done_then_undone() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, moving(2), true);
    core.on_op_done(id, did(moved(2)));
    assert_eq!(
        told(&row(&core, id)),
        (AgentRowState::Done, "", r"depuis C:\Scans", true, true)
    );
    let (undo, _) = core.agent_undo(None, id).expect("undone");
    let it = row(&core, id);
    assert_eq!((&*it.detail, it.can_undo), ("annulation en cours", false));
    assert_eq!(
        row(&core, undo).title,
        r"Annuler : Déplacer 2 fichiers → D:\Factures"
    );
    assert_eq!(row(&core, id).kind, AgentOpKind::Move);
    // (an undo is not what it undoes)
    assert_eq!(row(&core, undo).kind, AgentOpKind::Undo);
    let back = moved(2).into_iter().map(|d| match d {
        Done::Moved { from, to } => Done::Moved { from: to, to: from },
        other => other,
    });
    core.on_op_done(undo, did(back.collect()));
    assert_eq!(
        told(&row(&core, id)),
        (
            AgentRowState::Undone,
            "annulé",
            r"les 2 fichiers sont revenus dans C:\Scans",
            false,
            true
        )
    );
    assert_eq!(find(&core, undo), None, "its operation's line says it");
    assert!(core.agent_undo(None, id).is_err());
}

#[test]
fn stopped_and_refused() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, moving(12), true);
    core.on_op_lanes(id, disk(1));
    core.agent_cancel(None, id).expect("the person may");
    let stopped = Outcome {
        cancelled: true,
        ..did(moved(4))
    };
    core.on_op_done(id, stopped);
    assert_eq!(
        told(&row(&core, id)),
        (
            AgentRowState::Stopped,
            "arrêté",
            "4 fichiers sur 12 déplacés",
            true,
            true
        )
    );
    let ask = core.agent_ask_delete(agent, items(r"D:\Factures", 3));
    core.agent_question_open(ask);
    core.agent_approve(ask, false);
    assert_eq!(
        told(&row(&core, ask)),
        (
            AgentRowState::Refused,
            "refusé",
            "rien n’a été supprimé",
            false,
            true
        )
    );
    // withdrawn, not refused
    let ask = core.agent_ask_delete(agent, items(r"D:\Factures", 3));
    core.agent_cancel(Some(agent), ask).expect("its own");
    let it = row(&core, ask);
    assert_eq!(it.state, AgentRowState::Stopped);
    assert_eq!(it.detail, "rien n’a été supprimé");
}

/// A deletion stopped on its way tells what it took: it keeps no list, only a count.
#[test]
fn a_deletion_stopped_does_not_say_that_nothing_is_gone() {
    let (mut core, agent) = with_agent();
    let id = core.agent_ask_delete(agent, items(r"D:\Factures", 3));
    core.agent_question_open(id);
    core.agent_approve(id, true);
    core.on_op_lanes(id, disk(1));
    let progress = Progress {
        items: 2,
        total_items: 3,
        ..Progress::default()
    };
    core.on_op_progress(id, progress);
    core.agent_cancel(None, id).expect("the person may");
    let cancelled = Outcome {
        cancelled: true,
        ..Outcome::default()
    };
    core.on_op_done(id, cancelled);
    let it = row(&core, id);
    assert_eq!(it.state, AgentRowState::Stopped);
    assert_eq!(it.detail, "2 éléments sur 3 supprimés");
}

#[test]
fn errors_have_their_details() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    let failed = |name: String| Failure {
        name,
        message: "Accès refusé.".into(),
        check: None,
    };
    let outcome = Outcome {
        failed: (0..60).map(|i| failed(format!("f{i}\u{202E}"))).collect(),
        ..did(vec![copied("a.txt", r"E:\S")])
    };
    core.on_op_done(id, outcome);
    let it = row(&core, id);
    assert_eq!(
        (it.state, &*it.status),
        (AgentRowState::Errors, "des erreurs")
    );
    assert_eq!(it.detail, "60 éléments non copiés");
    assert_eq!((it.errors.len(), it.errors_more), (5, 55));
    assert_eq!(it.errors[0].name, "f0[U+202E]");
    assert!(it.can_undo);
    // nothing could be done: said in the line
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    let outcome = Outcome {
        fatal: Some("Accès refusé.".into()),
        ..Outcome::default()
    };
    core.on_op_done(id, outcome);
    let it = row(&core, id);
    assert_eq!(it.detail, "Impossible de copier : Accès refusé.");
    assert!(it.errors.is_empty() && !it.can_undo);
}

/// The person reads what the agent is told.
#[test]
fn what_was_left_out_shows() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    let outcome = Outcome {
        links: 2,
        links_named: vec!["lien".into()],
        skipped: 1,
        ..did(vec![copied("a.txt", r"E:\S")])
    };
    core.on_op_done(id, outcome);
    let it = row(&core, id);
    assert_eq!(
        it.detail,
        r"depuis D:\y · 2 liens ignorés · 1 élément ignoré, son nom étant pris"
    );
    assert_eq!((it.errors.len(), it.errors_more), (1, 1));
    assert_eq!(it.errors[0].name, "lien");
}

#[test]
fn without_a_way_back_the_line_says_why() {
    let (mut core, agent) = with_agent();
    let work = Work::NewFolder {
        path: p(r"\\nas\commun\Exercice 2026"),
    };
    let (id, _) = core.agent_start(agent, work, false);
    let made = p(r"\\nas\commun\Exercice 2026");
    core.on_op_done(id, did(vec![Done::Created { path: made }]));
    let it = row(&core, id);
    assert_eq!(it.title, r"Créer le dossier Exercice 2026 → \\nas\commun");
    assert_eq!(it.detail, "ne s’annule pas : partage sans corbeille");
    assert!(!it.can_undo && it.can_show);
}

#[test]
fn an_archive_says_its_size() {
    let (mut core, agent) = with_agent();
    let work = Work::Compress {
        sources: vec![Source::new(Path::new(r"D:\y"), "photos-noel", true)],
        dest: p(r"E:\Sauvegarde\photos-noel.zip"),
        format: crate::ops::PackFormat::Zip,
        level: Default::default(),
        delete_after: false,
    };
    let (id, _) = core.agent_start(agent, work, true);
    let path = p(r"E:\Sauvegarde\photos-noel.zip");
    let stamp = Stamp {
        dir: false,
        size: 214 * 1024 * 1024,
        modified_ms: 0,
        id: None,
    };
    let outcome = Outcome {
        seen: vec![(path.clone(), stamp)],
        ..did(vec![Done::Created { path }])
    };
    core.on_op_done(id, outcome);
    let it = row(&core, id);
    assert_eq!(it.title, "Compresser photos-noel → photos-noel.zip");
    assert_eq!(it.detail, "dans E:\\Sauvegarde, 214,0\u{a0}Mo");
}

// ---- the deletion asked -------------------------------------------------------------------------

#[test]
fn the_deletion_shows_only_once_opened_and_names_its_items() {
    let (mut core, agent) = with_agent();
    let id = core.agent_ask_delete(agent, items(r"D:\Factures", 102));
    assert_eq!(view(&core).approval, None);
    core.agent_question_open(id);
    let asked = view(&core).approval.expect("on screen");
    assert_eq!((asked.op, &*asked.agent), (id, "claude-code"));
    assert_eq!(asked.title, "Supprimer définitivement 102 éléments");
    assert_eq!((asked.items.len(), asked.more), (100, 2));
    assert_eq!(asked.items[0], item(r"D:\Factures\f0000.pdf", false));
    // all of them are there to be read
    let Some(QuestionView::Delete { items, count, .. }) = ops(&core).question else {
        panic!("the deletion");
    };
    assert_eq!((items.len(), count), (102, 102));
    core.agent_question_close();
    assert_eq!(view(&core).approval, None);
    assert_eq!(view(&core).asking, 1, "it still waits");
}

fn item(path: &str, folder: bool) -> ApprovalItem {
    ApprovalItem {
        path: path.into(),
        folder,
    }
}

/// The question for one item `name` of `D:\F`, a folder or not: its title and its only line.
fn asked_for(name: &str, dir: bool) -> (String, ApprovalItem) {
    let (mut core, agent) = with_agent();
    let mut all = items(r"D:\F", 1);
    // (the kind is the disk's, taken with the identity, not the caller's)
    all[0].source = Source::new(Path::new(r"D:\F"), name, !dir);
    all[0].seen.dir = dir;
    let id = core.agent_ask_delete(agent, all);
    core.agent_question_open(id);
    let asked = view(&core).approval.expect("on screen");
    let Some(QuestionView::Delete { items, .. }) = ops(&core).question else {
        panic!("the deletion");
    };
    assert_eq!(items, asked.items);
    (asked.title, items.into_iter().next().unwrap())
}

#[test]
fn a_name_does_not_disguise_what_is_deleted() {
    for (name, shown) in [
        ("facture\u{202E}fdp.exe", "facture[U+202E]fdp.exe"),
        ("a\u{A0}b.txt", "a[U+00A0]b.txt"),
        ("Temp\u{FF3C}a.pdf", "Temp[U+FF3C]a.pdf"),
        ("e\u{301}te.txt", "e[U+0301]te.txt"),
        ("a\u{E000}", "a[U+E000]"),
        ("צילום.7z", "\u{2066}צילום\u{2069}.7z"),
    ] {
        let (title, line) = asked_for(name, false);
        assert_eq!(title, format!("Supprimer définitivement {shown}"));
        assert_eq!(line, item(&format!(r"D:\F\{shown}"), false));
    }
}

/// The panel's lines keep French no-break spaces as they are, and the title of a line is cut.
#[test]
fn a_line_of_the_panel_leaves_french_spaces() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, copy("prix\u{A0}: 3\u{202F}€.txt", r"E:\S"), true);
    let title = "Copier « prix\u{A0}: 3\u{202F}€.txt » → E:\\S";
    assert_eq!(row(&core, id).title, title);
}

#[test]
fn a_folder_is_said_to_be_one() {
    let (title, line) = asked_for("2019", true);
    assert_eq!(title, "Supprimer définitivement le dossier 2019");
    assert_eq!(line, item(r"D:\F\2019", true));
    let (mut core, agent) = with_agent();
    let mut all = items(r"D:\F", 3);
    all.iter_mut().for_each(|i| i.seen.dir = true);
    let id = core.agent_ask_delete(agent, all.clone());
    core.agent_question_open(id);
    let title = |core: &Core| view(core).approval.expect("on screen").title;
    assert_eq!(title(&core), "Supprimer définitivement 3 dossiers");
    all[0].seen.dir = false;
    let id = core.agent_ask_delete(agent, all);
    core.agent_question_open(id);
    assert_eq!(title(&core), "Supprimer définitivement 3 éléments");
}

/// What the agent may have called what it copies: the field too, whose name can be given as it is.
#[test]
fn a_conflict_of_an_agent_writes_out_its_names() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    let mut clash = conflict("a.txt");
    clash.name = "a\u{FF0F}b\u{A0}c.txt".into();
    clash.free_name = "e\u{301}te\u{202E}\u{A0}(2).txt".into();
    core.on_op_conflicts(id, vec![clash]);
    core.agent_question_open(id);
    let Some(QuestionView::Conflict {
        text, free_name, ..
    }) = ops(&core).question
    else {
        panic!("the conflict");
    };
    assert!(text.contains("« a[U+FF0F]b\u{A0}c.txt »"), "{text}");
    assert_eq!(free_name, "éte[U+202E]\u{A0}(2).txt");
}

/// « Annuler » and « Arrêter » pressed too late: the alert line says why.
#[test]
fn a_button_that_can_no_longer_act_says_why() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, rename(r"D:\y\a", r"D:\y\b"), true);
    let alert = |core: &Core| {
        let now = core.snapshot();
        now.panes[now.active_pane]
            .tab
            .alert
            .clone()
            .map(|a| a.text())
    };
    assert_eq!(alert(&core), None);
    assert!(core.agent_undo_pressed(id).is_empty());
    assert!(alert(&core).is_some_and(|a| a.contains("pas terminée")));
    core.on_op_done(id, Outcome::default());
    assert!(core.agent_stop_pressed(id).is_empty());
    assert!(alert(&core).is_some_and(|a| a.contains("est terminée")));
}

/// A question that comes while the person fills in a window changes nothing of it.
#[test]
fn a_question_leaves_the_person_s_window_alone() {
    let (mut core, agent) = with_agent();
    act(&mut core, Action::CopyToOther);
    let before = core.snapshot();
    assert!(before.dialog.is_some());
    core.agent_ask_delete(agent, items(r"D:\Factures", 1));
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    core.on_op_conflicts(id, vec![conflict("a.txt")]);
    let after = core.snapshot();
    assert_eq!(after.dialog, before.dialog);
    assert_eq!(after.ops, before.ops);
    assert_eq!(after.agents.expect("shown").asking, 2);
}

// ---- the queue, « Montrer » ---------------------------------------------------------------------

#[test]
fn the_person_s_copy_says_that_it_waits_for_an_agent() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    core.on_op_lanes(id, disk(1));
    let mine = copy_to(&mut core, r"E:\S");
    core.on_op_lanes(mine.id, disk(1));
    let waiting = &ops(&core).waiting;
    assert_eq!(waiting[0].detail, "après une opération d'un agent");
}

#[test]
fn what_montrer_shows() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, moving(2), true);
    let place = Some(p(r"D:\Factures"));
    let shown = core.agent_to_show(id).expect("kept");
    assert_eq!((shown.made, &shown.place), (None, &place));
    core.on_op_done(id, did(moved(2)));
    let shown = core.agent_to_show(id).expect("kept");
    let first = crate::path::join(Path::new(r"D:\Factures"), "f0000.pdf");
    assert_eq!((shown.made, shown.place), (Some(first), place));
    assert_eq!(core.agent_to_show(OpId(999)), None);
}

#[test]
fn the_harness_is_told_by_the_client_s_name() {
    let mut core = sample();
    let clients = [
        "claude-code",
        "Claude Code",
        "codex-mcp-client",
        "cursor-vscode",
        "OMP",
        "compose-bot",
        "zed-agent",
    ];
    for client in clients {
        core.agent_joined(client);
    }
    let now = view(&core);
    let got: Vec<_> = (now.agents.iter())
        .map(|a| (&*a.client, a.harness, &*a.display, a.nth))
        .collect();
    assert_eq!(
        got,
        [
            ("claude-code", Some(Harness::Claude), "Claude Code", None),
            ("Claude Code", Some(Harness::Claude), "Claude Code", None),
            ("codex-mcp-client", Some(Harness::Codex), "Codex", None),
            ("cursor-vscode", Some(Harness::Cursor), "Cursor", None),
            ("OMP", Some(Harness::Omp), "OMP", None),
            // (a word that has « omp » in it but does not start with it is not OMP)
            ("compose-bot", None, "compose-bot", None),
            ("zed-agent", None, "zed-agent", None),
        ]
    );
}

#[test]
fn a_second_session_has_its_number_apart_from_its_name() {
    let (mut core, first) = with_agent();
    let second = core.agent_joined("claude-code");
    let (id, _) = core.agent_start(second, rename(r"D:\y\a", r"D:\y\b"), true);
    let now = view(&core);
    let two = now.agents.iter().find(|a| a.ops.iter().any(|o| o.id == id));
    let two = two.expect("the second session has its operation");
    assert_eq!(
        (&*two.name, &*two.client, two.nth, two.harness),
        (
            "claude-code 2",
            "claude-code",
            Some(2),
            Some(Harness::Claude)
        )
    );
    assert_eq!(two.display, "Claude Code");
    // gone, it keeps its number with what it did; the first stays the first
    core.agent_left(second);
    core.agent_left(first);
    let now = view(&core);
    assert_eq!(now.agents.len(), 1);
    assert_eq!(
        (now.agents[0].nth, now.agents[0].connected),
        (Some(2), false)
    );
}

#[test]
fn a_line_gives_its_action_its_folders_and_when_it_ended() {
    let (mut core, agent) = with_agent();
    core.set_agents_wall_clock(std::sync::Arc::new(|| 1_797_780_780_000));
    let (id, _) = core.agent_start(agent, moving(12), true);
    let it = row(&core, id);
    assert_eq!(
        (&*it.action, &*it.action_tip),
        ("Déplacer 12 fichiers", "Déplacer 12 fichiers")
    );
    assert_eq!(it.from.as_deref(), Some(r"C:\Scans"));
    assert_eq!(it.to.as_deref(), Some(r"D:\Factures"));
    assert_eq!(it.ended_at, None);
    core.on_op_done(id, did(moved(12)));
    let it = row(&core, id);
    assert_eq!(it.ended_at, Some(1_797_780_780_000));
    assert_eq!(it.action, "Déplacer 12 fichiers");
    // its undo acts on the same folders
    let (undo, _) = core.agent_undo(None, id).expect("undone");
    let it = row(&core, undo);
    assert_eq!(it.action, "Annuler : Déplacer 12 fichiers");
    assert_eq!(it.from.as_deref(), Some(r"C:\Scans"));
    assert_eq!(it.to.as_deref(), Some(r"D:\Factures"));
    // a rename has one folder
    let (id, _) = core.agent_start(
        agent,
        rename(r"D:\y\scan.pdf", r"D:\y\facture-12.pdf"),
        true,
    );
    let it = row(&core, id);
    assert_eq!(it.action, "Renommer scan.pdf en facture-12.pdf");
    assert_eq!(
        (it.from.as_deref(), it.to.as_deref()),
        (Some(r"D:\y"), None)
    );
}

#[test]
fn the_action_counts_what_failed_or_what_was_done_before_a_stop() {
    let (mut core, agent) = with_agent();
    let (id, _) = core.agent_start(agent, moving(300), true);
    core.on_op_lanes(id, disk(1));
    core.agent_cancel(None, id).expect("the person may");
    let stopped = Outcome {
        cancelled: true,
        ..did(moved(41))
    };
    core.on_op_done(id, stopped);
    let it = row(&core, id);
    assert_eq!(it.state, AgentRowState::Stopped);
    assert_eq!(it.action, "Déplacer 300 fichiers, 41 déplacés");
    // undone, it counts nothing any more: all of it is back
    let (undo, _) = core.agent_undo(None, id).expect("undone");
    let back = moved(41).into_iter().map(|d| match d {
        Done::Moved { from, to } => Done::Moved { from: to, to: from },
        other => other,
    });
    core.on_op_done(undo, did(back.collect()));
    let it = row(&core, id);
    assert_eq!(it.state, AgentRowState::Undone);
    assert_eq!(
        (&*it.action, &*it.action_tip),
        ("Déplacer 300 fichiers", "Déplacer 300 fichiers")
    );

    let copy12 = Work::Transfer {
        mode: Mode::Copy,
        sources: sources(r"D:\Projets", 12),
        dest: p(r"E:\Sauvegarde"),
        folder: true,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: None,
    };
    let (id, _) = core.agent_start(agent, copy12, true);
    let failed = |name: &str| Failure {
        name: name.into(),
        message: "Accès refusé.".into(),
        check: None,
    };
    let outcome = Outcome {
        failed: vec![failed("base.lock"), failed("secrets.db")],
        ..Outcome::default()
    };
    core.on_op_done(id, outcome);
    let it = row(&core, id);
    assert_eq!(
        (it.state, &*it.status),
        (AgentRowState::Errors, "des erreurs")
    );
    assert_eq!(it.action, "Copier 12 fichiers, 2 non copiés");
    assert_eq!(it.action_tip, "Copier 12 fichiers, 2 non copiés");
}
