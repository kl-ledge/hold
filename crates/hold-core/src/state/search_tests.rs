//! « Rechercher partout » in the state (lot 5, task 5).

use std::path::{Path, PathBuf};

use super::tests::{Feed, dir, file, listed, under_cursor};
use super::*;
use crate::drive::{Drive, DriveKind};
use crate::keymap::{Action, KeyContext, default_keymap};
use crate::search::{Hit, Places, Query, RootState, is_system, rank};

fn hit(query: &str, path: &str, is_dir: bool) -> Hit {
    let p = Path::new(path);
    let name = path.rsplit('\\').next().unwrap();
    Hit {
        path: p.into(),
        is_dir,
        rank: rank(&Query::parse(query), name, is_dir, path.len(), is_system(p)),
        attrs: 0,
    }
}

fn view(core: &Core) -> SearchView {
    core.snapshot().search.expect("the search is shown")
}

/// `text` typed and answered with `paths` (folders end with `\`).
fn searched(core: &mut Core, text: &str, paths: &[&str]) -> Effects {
    let token = core
        .search_text(text.into())
        .search
        .expect("a search")
        .token;
    let hits = paths
        .iter()
        .map(|p| match p.strip_suffix('\\') {
            Some(d) => hit(text, d, true),
            None => hit(text, p, false),
        })
        .collect();
    core.on_search(token, hits)
}

fn home() -> Core {
    listed(r"D:\Projets", vec![file("notes.txt", 1)])
}

fn drive(letter: char, kind: DriveKind) -> Drive {
    Drive {
        root: format!(r"{letter}:\").into(),
        letter,
        kind,
        ..Drive::wsl()
    }
}

fn ready(letters: &str) -> Vec<(PathBuf, RootState)> {
    letters
        .chars()
        .map(|l| (PathBuf::from(format!(r"{l}:\")), RootState::Ready))
        .collect()
}

#[test]
fn each_letter_asks_with_a_new_token() {
    let mut core = home();
    let a = core.search_text("f".into()).search.unwrap();
    let b = core.search_text("fa".into()).search.unwrap();
    assert!(b.token > a.token);
    assert_eq!(b.query, Query::parse("fa"));
    assert_eq!(
        b.max,
        MAX_HITS + 1,
        "one more than shown, to know there are more"
    );
    assert!(!b.hidden);
    // nothing to search in spaces
    assert!(core.search_text("  ".into()).search.is_none());
}

#[test]
fn stale_results_are_dropped() {
    let mut core = home();
    let old = core.search_text("fac".into()).search.unwrap().token;
    let new = core.search_text("facture".into()).search.unwrap().token;
    // the late answer of « fac » is dropped: nothing older than the text shows
    core.on_search(old, vec![hit("fac", r"D:\fac.txt", false)]);
    let v = view(&core);
    assert!(v.rows.is_empty());
    assert_eq!(v.count_line, None);
    assert_eq!(v.empty_line, None);
    core.on_search(new, vec![hit("facture", r"D:\facture.pdf", false)]);
    assert_eq!(view(&core).rows[0].name, "facture.pdf");
    // a new letter hides the list until its own answer
    core.search_text("facture 2".into());
    assert!(view(&core).rows.is_empty());
}

#[test]
fn enter_opens_the_parent_with_the_cursor_on_it() {
    // a file: its folder, the cursor on it
    let mut core = home();
    searched(&mut core, "facture", &[r"D:\Docs\2025\facture.pdf"]);
    let fx = core.act(Action::SearchOpen, 10, 1);
    let job = fx.list.first().expect("the folder is listed").clone();
    assert_eq!(job.dir, PathBuf::from(r"D:\Docs\2025"));
    let mut feed = Feed::new(job);
    feed.batch(
        &mut core,
        vec![file("a.txt", 1), file("facture.pdf", 2), file("z.txt", 3)],
        true,
    );
    assert_eq!(under_cursor(&core), "facture.pdf");
    assert!(
        core.snapshot().search.is_none(),
        "the field closes and empties"
    );
    // a folder: its parent, the cursor on it
    let mut core = home();
    searched(&mut core, "2025", &[r"D:\Docs\2025\"]);
    let fx = core.search_open(false);
    let mut feed = Feed::new(fx.list[0].clone());
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\Docs"));
    feed.batch(&mut core, vec![dir("2024"), dir("2025"), dir("2026")], true);
    assert_eq!(under_cursor(&core), "2025");
}

#[test]
fn a_click_opens_as_enter() {
    let mut core = home();
    searched(
        &mut core,
        "facture",
        &[r"D:\facture.pdf", r"D:\Docs\facture.txt"],
    );
    let fx = core.search_pick(1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\Docs"));
}

#[test]
fn ctrl_enter_uses_the_other_pane_and_shows_two() {
    let mut core = home();
    assert!(!core.snapshot().split);
    searched(&mut core, "facture", &[r"D:\Docs\2025\facture.pdf"]);
    let fx = core.act(Action::SearchOpenOther, 10, 1);
    let s = core.snapshot();
    assert!(s.split);
    assert_eq!(s.active_pane, 0, "the active pane stays");
    assert_eq!(s.panes[1].tab.path, r"D:\Docs\2025");
    assert_eq!(s.panes[0].tab.path, r"D:\Projets");
    let job = fx
        .list
        .iter()
        .find(|j| j.dir == Path::new(r"D:\Docs\2025"))
        .unwrap()
        .clone();
    Feed::new(job).batch(&mut core, vec![file("a", 1), file("facture.pdf", 1)], true);
    let right = core.snapshot().panes[1].tab.clone();
    assert_eq!(right.cursor, 2, "`..` then a, then facture.pdf");
}

#[test]
fn escape_empties_then_gives_back_the_pane() {
    let mut core = home();
    core.act(Action::SearchEverywhere, 10, 1);
    assert!(view(&core).open);
    core.search_text("facture".into());
    core.act(Action::SearchClose, 10, 1);
    let v = view(&core);
    assert!(v.open && v.text.is_empty(), "first Escape empties");
    core.act(Action::SearchClose, 10, 1);
    assert!(
        core.snapshot().search.is_none(),
        "the second gives the pane back"
    );
    // a click elsewhere gives the pane back, the text kept
    core.search_text("facture".into());
    core.act(Action::SearchLeave, 10, 1);
    let v = view(&core);
    assert!(!v.open);
    assert_eq!(v.text, "facture");
}

#[test]
fn ctrl_f_searches_the_text_again() {
    let mut core = home();
    searched(&mut core, "facture", &[r"D:\facture.pdf"]);
    core.search_leave();
    let fx = core.act(Action::SearchEverywhere, 10, 1);
    assert_eq!(fx.here.unwrap().rule.name, Query::parse("facture"));
}

#[test]
fn facts_are_asked_for_visible_rows_only() {
    let mut core = home();
    let paths: Vec<String> = (0..30).map(|i| format!(r"D:\f{i:02}.txt")).collect();
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    let fx = searched(&mut core, "f", &refs);
    assert_eq!(fx.search_facts.len(), SEARCH_ROWS);
    // the facts come: size and date show; until then, nothing
    let first = fx.search_facts[0].clone();
    assert_eq!(view(&core).rows[0].size, None);
    core.on_search_facts(vec![(
        first.clone(),
        Some(24 * 1024),
        Some(1_766_244_780_000),
    )]);
    let row = view(&core).rows[0].clone();
    assert_eq!(row.size.as_deref(), Some("24,0\u{a0}Ko"));
    assert_eq!(row.modified.as_deref(), Some("20/12/2025 15:33"));
    // ↓ within the page: nothing more to read; PgDn: the new rows only
    assert!(core.act(Action::SearchDown, 10, 1).search_facts.is_empty());
    let fx = core.act(Action::SearchPageDown, 10, 1);
    let v = view(&core);
    assert_eq!(v.chosen, Some(13));
    assert_eq!(v.first, 2);
    assert_eq!(fx.search_facts.len(), 2);
    assert!(!fx.search_facts.contains(&first));
    // a folder says « Dossier » without reading anything
    let mut core = home();
    searched(&mut core, "photos", &[r"D:\photos\"]);
    assert_eq!(view(&core).rows[0].size.as_deref(), Some("Dossier"));
}

#[test]
fn rows_carry_utf16_highlights_and_the_folder() {
    let mut core = home();
    searched(&mut core, "ete", &[r"D:\Œuvres\Œuvre été.txt"]);
    let row = view(&core).rows[0].clone();
    assert_eq!(row.name, "Œuvre été.txt");
    assert_eq!(row.folder, r"D:\Œuvres");
    assert_eq!(row.highlight, vec![(6, 9)]);
    let units: Vec<u16> = row.name.encode_utf16().collect();
    assert_eq!(String::from_utf16(&units[6..9]).unwrap(), "été");
    assert_eq!(row.icon, "t:txt:16");
}

#[test]
fn no_results_offer_the_content() {
    let mut core = home();
    searched(&mut core, "facture 2025", &[]);
    let v = view(&core);
    assert_eq!(
        v.empty_line.as_deref(),
        Some("Aucun nom ne contient « facture 2025 ».")
    );
    assert!(v.rows.is_empty());
    assert_eq!(v.count_line.as_deref(), Some("Aucun résultat"));
    // from PR 3, « Chercher aussi dans le contenu (Alt Maj F7) » and its foot
    assert_eq!(
        v.content_too.as_deref(),
        Some("Chercher aussi dans le contenu (Alt Maj F7)")
    );
    assert_eq!(
        v.footer,
        Some(vec![
            ("Entrée".into(), "chercher dans le contenu".into()),
            ("Alt F7".into(), "recherche avancée".into()),
            ("Tab".into(), "ce dossier".into())
        ])
    );
    // Enter there opens Alt F7, the text in « Contenu », in the active pane's folder
    core.act(Action::SearchOpen, 10, 1);
    let w = core.snapshot().advanced.expect("the window");
    assert!(w.content);
    assert_eq!(w.rule.content.unwrap().text, "facture 2025");
    assert_eq!(
        w.rule.places,
        crate::search::Places::Folders(vec![PathBuf::from(r"D:\Projets")])
    );
    assert!(!core.snapshot().search.unwrap().open);
}

#[test]
fn footer_lists_pr3_keys() {
    let mut core = home();
    searched(&mut core, "facture", &[r"D:\facture.pdf"]);
    let v = view(&core);
    assert_eq!(
        v.footer,
        Some(vec![
            ("Entrée".into(), "ouvrir".into()),
            ("Ctrl Entrée".into(), "autre volet".into()),
            ("Maj Entrée".into(), "dans un onglet".into()),
            ("Alt F7".into(), "recherche avancée".into()),
            ("Tab".into(), "ce dossier".into())
        ])
    );
    assert_eq!(v.count_line.as_deref(), Some("1 résultat"));
    let search_keys: Vec<_> = default_keymap(crate::keymap::KeyScheme::Hold)
        .into_iter()
        .filter(|b| b.context == KeyContext::Search)
        .collect();
    assert!(
        search_keys
            .iter()
            .any(|b| b.keys == "Shift+Enter" && b.action == Action::SearchAllToPane)
    );
    assert!(
        search_keys
            .iter()
            .any(|b| b.keys == "Alt+F7" && b.action == Action::AdvancedSearch)
    );
    assert!(
        search_keys
            .iter()
            .any(|b| b.keys == "Ctrl+Enter" && b.action == Action::SearchOpenOther)
    );
}

#[test]
fn ten_thousand_results_say_more() {
    let mut core = home();
    let token = core.search_text("f".into()).search.unwrap().token;
    let hits = (0..MAX_HITS + 5)
        .map(|i| hit("f", &format!(r"D:\f{i}.txt"), false))
        .collect();
    core.on_search(token, hits);
    let v = view(&core);
    assert_eq!(v.total, MAX_HITS);
    assert_eq!(
        v.count_line.as_deref(),
        Some("Plus de 10\u{a0}000 résultats")
    );
    // exactly 10 000: no « Plus de »
    let token = core.search_text("g".into()).search.unwrap().token;
    let hits = (0..MAX_HITS)
        .map(|i| hit("g", &format!(r"D:\g{i}.txt"), false))
        .collect();
    core.on_search(token, hits);
    assert_eq!(
        view(&core).count_line.as_deref(),
        Some("10\u{a0}000 résultats")
    );
}

#[test]
fn second_answer_keeps_the_result_chosen() {
    // the index grows during the first walk: the same token answered again
    let mut core = home();
    let token = core.search_text("f".into()).search.unwrap().token;
    let first: Vec<Hit> = ["b", "c", "d"]
        .iter()
        .map(|n| hit("f", &format!(r"D:\f{n}.txt"), false))
        .collect();
    core.on_search(token, first.clone());
    core.search_step(1);
    assert_eq!(view(&core).rows[1].name, "fc.txt");
    let mut more = first;
    more.push(hit("f", r"D:\fa.txt", false));
    core.on_search(token, more);
    let v = view(&core);
    assert_eq!(v.total, 4);
    assert_eq!(v.rows[v.chosen.unwrap()].name, "fc.txt", "the same result");
}

#[test]
fn facts_are_read_again_at_the_next_search() {
    let mut core = home();
    let fx = searched(&mut core, "notes", &[r"D:\Projets\notes.txt"]);
    assert_eq!(fx.search_facts.len(), 1);
    let path = fx.search_facts[0].clone();
    // not read in time: asked again when shown again
    core.on_search_facts(vec![(path.clone(), None, None)]);
    let fx = core.search_step(0);
    assert_eq!(fx.search_facts, vec![path.clone()]);
    core.on_search_facts(vec![(path.clone(), Some(12), Some(1))]);
    assert!(
        searched(&mut core, "notes", &[r"D:\Projets\notes.txt"])
            .search_facts
            .is_empty()
    );
    // the field closed and opened again: read again (the file may have changed)
    core.search_close();
    core.search_close();
    let fx = searched(&mut core, "notes", &[r"D:\Projets\notes.txt"]);
    assert_eq!(fx.search_facts, vec![path]);
}

#[test]
fn history_keeps_8_opened_and_delete_removes() {
    let mut core = home();
    core.search.now = || 1_766_244_780_000;
    for i in 0..10 {
        let text = format!("doc{i}");
        searched(&mut core, &text, &[&format!(r"D:\Projets\{text}.txt")]);
        core.search_open(false);
    }
    // a search only typed does not count
    core.search_text("jamais".into());
    core.search_close();
    let v = view(&core);
    assert_eq!(v.history.len(), 8);
    assert_eq!(v.history[0].text, "doc9");
    assert_eq!(v.history[0].date, "20/12/2025 15:33");
    assert_eq!(
        v.footer,
        Some(vec![
            ("Entrée".into(), "reprendre".into()),
            ("Suppr".into(), "retirer de la liste".into()),
            ("Tab".into(), "ce dossier".into())
        ])
    );
    assert_eq!(v.count_line.as_deref(), Some("Recherches récentes"));
    // kept with the session
    let kept = core.settings().search_history;
    assert_eq!(kept.len(), 8);
    assert_eq!(kept[7].text, "doc2");
    // ↓ and Delete: doc8 goes
    core.act(Action::SearchDown, 10, 1);
    core.act(Action::SearchForget, 10, 1);
    let texts: Vec<String> = view(&core).history.into_iter().map(|h| h.text).collect();
    assert_eq!(texts[..2], ["doc9".to_string(), "doc7".to_string()]);
    // Enter on a past search searches it again
    let fx = core.act(Action::SearchOpen, 10, 1);
    assert_eq!(fx.search.unwrap().query, Query::parse("doc7"));
    // opened again, it goes first, once
    let mut again = Core::new(core.settings(), PathBuf::from(r"D:\Projets"), Env::plain());
    assert_eq!(again.snapshot().search, None);
    again.search_focus();
    assert_eq!(view(&again).history.len(), 7);
}

#[test]
fn a_past_search_is_forgotten_by_its_row() {
    let mut core = home();
    for text in ["un", "deux", "trois"] {
        searched(&mut core, text, &[&format!(r"D:\Projets\{text}.txt")]);
        core.search_open(false);
    }
    core.search_focus();
    // (the row clicked, whatever the row chosen)
    core.search_forget_at(1);
    let texts: Vec<String> = view(&core).history.into_iter().map(|h| h.text).collect();
    assert_eq!(texts, ["trois", "un"]);
    core.search_forget_at(5);
    assert_eq!(view(&core).history.len(), 2);
    // with a text, the rows are results: nothing is forgotten
    core.search_text("x".into());
    core.search_forget_at(0);
    assert_eq!(core.settings().search_history.len(), 2);
}

fn line(core: &Core) -> (String, Option<u8>, Option<IndexNotice>) {
    let v = view(core);
    (v.index_line, v.building, v.notice)
}

fn indexed_core(drives: Vec<Drive>, roots: Vec<(PathBuf, RootState)>) -> Core {
    let mut core = home();
    core.set_drives(drives);
    core.on_index_state(roots);
    core.search_focus();
    core.act(Action::SearchScope, 10, 1);
    core
}

#[test]
fn index_line_up_to_date() {
    let core = indexed_core(
        vec![
            drive('C', DriveKind::Fixed),
            drive('D', DriveKind::Fixed),
            drive('G', DriveKind::Optical),
        ],
        ready("CD"),
    );
    assert_eq!(
        line(&core),
        ("Index à jour · 2 lecteurs".into(), None, None)
    );
    assert_eq!(core.snapshot().index_tip, "Index à jour · 2 lecteurs");
}

#[test]
fn index_line_building() {
    let mut roots = ready("C");
    roots.push((r"D:\".into(), RootState::Building { percent: Some(62) }));
    let core = indexed_core(
        vec![drive('C', DriveKind::Fixed), drive('D', DriveKind::Fixed)],
        roots,
    );
    assert_eq!(
        line(&core),
        (
            "Index en construction : D: 62\u{a0}%".into(),
            Some(62),
            None
        )
    );
}

#[test]
fn index_line_unindexed_drives() {
    let mut core = indexed_core(
        vec![
            drive('C', DriveKind::Fixed),
            drive('D', DriveKind::Fixed),
            drive('E', DriveKind::Removable),
            drive('F', DriveKind::Network),
        ],
        ready("CD"),
    );
    assert_eq!(
        line(&core),
        (
            "2 lecteurs indexés · E: et F: non indexés".into(),
            None,
            Some(IndexNotice::AddDrive {
                letter: 'E',
                label: "Indexer E: (clé USB)".into(),
            })
        )
    );
    // only when the index is up to date: a walk under way says so instead
    core.on_index_state(vec![
        (PathBuf::from(r"C:\"), RootState::Ready),
        (PathBuf::from(r"D:\"), RootState::Building { percent: None }),
    ]);
    let (text, _, notice) = line(&core);
    assert!(text.starts_with("Index en construction"), "{text}");
    assert_eq!(notice, None);
}

#[test]
fn index_line_redo() {
    let mut roots = ready("C");
    roots.push((r"D:\".into(), RootState::Redo));
    let core = indexed_core(
        vec![drive('C', DriveKind::Fixed), drive('D', DriveKind::Fixed)],
        roots,
    );
    assert_eq!(line(&core).0, "Index de D: à reprendre : journal perdu.");
}

#[test]
fn index_line_walk_given_up() {
    let mut roots = ready("C");
    roots.push((r"D:\".into(), RootState::GivenUp));
    let core = indexed_core(
        vec![drive('C', DriveKind::Fixed), drive('D', DriveKind::Fixed)],
        roots,
    );
    assert_eq!(
        line(&core).0,
        "Index de D: incomplet : parcours trop long, repris dans 10 min."
    );
}

#[test]
fn index_line_failed_drive() {
    let mut roots = ready("C");
    roots.push((r"D:\".into(), RootState::Failed { old: true }));
    let mut core = indexed_core(
        vec![drive('C', DriveKind::Fixed), drive('D', DriveKind::Fixed)],
        roots,
    );
    assert_eq!(
        line(&core),
        (
            "D: non indexé : lecture refusée.".into(),
            None,
            Some(IndexNotice::Retry {
                letter: 'D',
                label: "Réessayer".into()
            })
        )
    );
    assert_eq!(
        core.snapshot().index_tip,
        "D: non indexé : lecture refusée. (ancien)"
    );
    assert_eq!(core.index_retry('d').index_retry, vec!['D']);
}

#[test]
fn index_line_removed_drive_says_nothing() {
    // a drive gone is neither a root nor a drive: the line counts what is left
    let core = indexed_core(vec![drive('C', DriveKind::Fixed)], ready("C"));
    assert_eq!(line(&core).0, "Index à jour · 1 lecteur");
    // before the index says anything: nothing
    let mut core = home();
    core.search_focus();
    core.act(Action::SearchScope, 10, 1);
    assert_eq!(line(&core).0, "");
}

#[test]
fn excluded_line_once_per_session() {
    // with the first search's answer, whatever it found
    let mut core = home();
    searched(&mut core, "facture", &[r"D:\facture.pdf"]);
    assert_eq!(
        view(&core).excluded_line.as_deref(),
        Some("AppData, node_modules et .git ne sont pas indexés")
    );
    // every letter of that first search keeps it
    searched(&mut core, "factures", &[r"D:\factures\"]);
    assert!(view(&core).excluded_line.is_some(), "kept while typing");
    // the field closed (Escape twice): the next search has no line
    core.search_close();
    core.search_close();
    searched(&mut core, "node", &[r"D:\Projets\app\node_modules\"]);
    assert_eq!(view(&core).excluded_line, None, "once per session");
    // nor after Enter
    core.search_focus();
    searched(&mut core, "notes", &[r"D:\Projets\notes.txt"]);
    assert_eq!(view(&core).excluded_line, None);
    let mut core = home();
    searched(&mut core, "rien", &[]);
    assert!(view(&core).excluded_line.is_some());
}

#[test]
fn add_drive_is_kept_in_settings() {
    let mut core = home();
    let fx = core.index_add_drive('e');
    let roots = |added: Vec<char>| IndexRoots {
        added,
        skipped: Vec::new(),
    };
    assert_eq!(fx.index_roots, Some(roots(vec!['E'])));
    assert_eq!(
        core.index_add_drive('E').index_roots,
        Some(roots(vec!['E']))
    );
    assert_eq!(core.settings().index_drives, vec!['E']);
    let again = Core::new(core.settings(), PathBuf::from(r"D:\"), Env::plain());
    assert_eq!(again.settings().index_drives, vec!['E']);
}

#[test]
fn hidden_files_follow_ctrl_h() {
    let mut core = home();
    core.act(Action::ToggleHidden, 10, 1);
    assert!(core.search_text("x".into()).search.unwrap().hidden);
}

#[test]
fn search_view_json_for_the_views() {
    let mut core = home();
    core.set_drives(vec![
        drive('C', DriveKind::Fixed),
        drive('E', DriveKind::Removable),
    ]);
    core.on_index_state(ready("C"));
    searched(&mut core, "ete", &[r"D:\Œuvre été.txt", r"D:\Été\"]);
    core.on_search_facts(vec![(r"D:\Œuvre été.txt".into(), Some(260), Some(0))]);
    let got = serde_json::to_value(view(&core)).unwrap();
    let want = serde_json::json!({
        "open": true,
        "text": "ete",
        "rows": [
            {
                "name": "Été",
                "highlight": [[0, 3]],
                "folder": "D:\\",
                "isDir": true,
                "icon": "t:.folder:16",
                "size": "Dossier",
                "modified": null
            },
            {
                "name": "Œuvre été.txt",
                "highlight": [[6, 9]],
                "folder": "D:\\",
                "isDir": false,
                "icon": "t:txt:16",
                "size": "260\u{a0}o",
                "modified": null
            }
        ],
        "first": 0,
        "total": 2,
        "chosen": 0,
        "countLine": "2 résultats",
        "indexLine": "1 lecteur indexé · E: non indexé",
        "building": null,
        "notice": { "kind": "addDrive", "letter": "E", "label": "Indexer E: (clé USB)" },
        "excludedLine": "AppData, node_modules et .git ne sont pas indexés",
        "emptyLine": null,
        "contentToo": null,
        "history": [],
        "footer": [
            ["Entrée", "ouvrir"],
            ["Ctrl Entrée", "autre volet"],
            ["Maj Entrée", "dans un onglet"],
            ["Alt F7", "recherche avancée"],
            ["Tab", "ce dossier"]
        ],
        "scope": { "everywhere": true, "label": "Partout", "path": null }
    });
    assert_eq!(got, want, "{}", serde_json::to_string_pretty(&got).unwrap());
}

#[test]
fn a_modal_window_keeps_the_search_keys() {
    let mut core = home();
    searched(&mut core, "notes", &[r"D:\Projets\notes.txt"]);
    core.act(Action::NewFolder, 20, 1);
    assert!(core.snapshot().dialog.is_some(), "F7 opens its window");
    assert!(core.search_text("autre".into()).search.is_none());
    assert!(core.search_step(1).search_facts.is_empty());
    let before = view(&core).text;
    core.search_open(false);
    assert!(core.snapshot().dialog.is_some());
    assert_eq!(view(&core).text, before, "nothing opened");
}

#[test]
fn results_during_a_first_walk_say_for_now() {
    // the mockup's « 10 résultats pour l'instant », until the walk ends
    let mut core = home();
    let building = vec![(
        PathBuf::from(r"C:\"),
        RootState::Building { percent: Some(62) },
    )];
    core.on_index_state(building);
    let token = core.search_text("f".into()).search.unwrap().token;
    core.on_search(
        token,
        vec![hit("f", r"C:\fa.txt", false), hit("f", r"C:\fb.txt", false)],
    );
    assert_eq!(
        view(&core).count_line.as_deref(),
        Some("2 résultats pour l'instant")
    );
    core.on_index_state(ready("C"));
    assert_eq!(view(&core).count_line.as_deref(), Some("2 résultats"));
}

#[test]
fn a_first_walk_growing_searches_again() {
    let mut core = home();
    let building = vec![(PathBuf::from(r"C:\"), RootState::Building { percent: None })];
    core.on_index_state(building.clone());
    let token = core.search_text("f".into()).search.unwrap().token;
    // not answered yet: the answer comes anyway
    assert!(core.on_index_state(building.clone()).search.is_none());
    core.on_search(token, vec![hit("f", r"C:\fa.txt", false)]);
    let again = core
        .on_index_state(building)
        .search
        .expect("searched again");
    assert_eq!(again.token, token, "the same token: the row chosen stays");
    // the walk ends: once more, then no more
    assert!(core.on_index_state(ready("C")).search.is_some());
    assert!(core.on_index_state(ready("C")).search.is_none());
    // the field closed: nothing
    core.search_leave();
    let building = vec![(PathBuf::from(r"C:\"), RootState::Building { percent: None })];
    assert!(core.on_index_state(building).search.is_none());
}

// ---- the scope: the open folder, or everywhere ----

/// Ctrl F on `D:\Projets`, `text` typed: the search asked for in the folder.
fn here(core: &mut Core, text: &str) -> HereJob {
    core.act(Action::SearchEverywhere, 10, 1);
    let fx = core.search_text(text.into());
    assert!(fx.search.is_none(), "the index alone is not asked");
    fx.here.expect("a search in the folder")
}

const WALKED: HereEnd = HereEnd {
    by_index: false,
    truncated: false,
    unread: false,
};
const INDEXED: HereEnd = HereEnd {
    by_index: true,
    ..WALKED
};
const CUT: HereEnd = HereEnd {
    truncated: true,
    ..WALKED
};

fn folders(paths: &[&str]) -> Places {
    Places::Folders(paths.iter().map(PathBuf::from).collect())
}

#[test]
fn ctrl_f_opens_on_the_active_folder() {
    let mut core = home();
    let job = here(&mut core, "facture");
    assert_eq!(job.rule.places, folders(&[r"D:\Projets"]));
    assert_eq!(job.rule.name, Query::parse("facture"));
    assert!(job.rule.subfolders && job.rule.folders && !job.rule.hidden);
    let scope = view(&core).scope;
    assert_eq!(scope.label, "Projets");
    assert_eq!(scope.path.as_deref(), Some(r"D:\Projets"));
    assert!(!scope.everywhere);
    // after « Partout », it opens on the folder again
    core.act(Action::SearchScope, 10, 1);
    core.search_leave();
    let fx = core.act(Action::SearchEverywhere, 10, 1);
    assert_eq!(fx.here.unwrap().rule.places, folders(&[r"D:\Projets"]));
    // hidden files as the panes show them
    let mut core = home();
    core.act(Action::ToggleHidden, 10, 1);
    assert!(here(&mut core, "x").rule.hidden);
    // a drive's root is named by its letter
    let mut core = listed(r"D:\", vec![]);
    core.act(Action::SearchEverywhere, 10, 1);
    assert_eq!(view(&core).scope.label, "D:");
}

#[test]
fn ctrl_f_while_open_keeps_the_scope() {
    let mut core = home();
    here(&mut core, "facture");
    core.act(Action::SearchScope, 10, 1);
    let fx = core.act(Action::SearchEverywhere, 10, 1);
    assert!(fx.search.is_some() && fx.here.is_none());
}

#[test]
fn tab_switches_the_scope_and_searches_again() {
    let mut core = home();
    let first = here(&mut core, "facture").token;
    let fx = core.act(Action::SearchScope, 10, 1);
    let job = fx.search.expect("the index is asked");
    assert!(fx.here_stop && fx.here.is_none());
    assert!(job.token > first);
    let v = view(&core);
    assert!(v.open && v.scope.everywhere);
    assert_eq!(
        (v.text.as_str(), v.scope.label.as_str()),
        ("facture", "Partout")
    );
    // an answer of the other scope is dropped
    core.on_here_found(
        first,
        vec![hit("facture", r"D:\Projets\facture.pdf", false)],
    );
    core.on_here_done(first, INDEXED);
    let v = view(&core);
    assert!(v.rows.is_empty() && v.empty_line.is_none());
    // and back
    let back = core.act(Action::SearchScope, 10, 1);
    assert_eq!(back.here.unwrap().rule.places, folders(&[r"D:\Projets"]));
    assert!(!view(&core).scope.everywhere);
    core.on_search(job.token, vec![hit("facture", r"C:\facture.pdf", false)]);
    assert!(view(&core).rows.is_empty());
}

#[test]
fn results_in_a_folder_come_in_parts_ranked() {
    let mut core = home();
    let job = here(&mut core, "note");
    assert_eq!(view(&core).index_line, "Recherche en cours…");
    let fx = core.on_here_found(
        job.token,
        vec![hit("note", r"D:\Projets\a note.txt", false)],
    );
    assert_eq!(fx.search_facts.len(), 1);
    core.on_here_found(job.token, vec![hit("note", r"D:\Projets\note", false)]);
    let v = view(&core);
    let names: Vec<_> = v.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["note", "a note.txt"]);
    assert_eq!(v.chosen, Some(0), "the best one, until ↑ ↓ choose");
    assert_eq!(v.count_line.as_deref(), Some("2 résultats pour l'instant"));
    core.on_here_done(job.token, WALKED);
    let v = view(&core);
    assert_eq!(v.count_line.as_deref(), Some("2 résultats"));
    assert_eq!(v.index_line, r"D:\Projets");
    assert_eq!(
        v.footer.unwrap().last().unwrap(),
        &("Tab".to_string(), "partout".to_string())
    );
}

#[test]
fn nothing_found_waits_for_the_end_in_a_folder() {
    let mut core = home();
    let job = here(&mut core, "facture");
    let v = view(&core);
    assert_eq!((v.empty_line, v.count_line), (None, None));
    assert!(core.search_open(false).is_empty(), "Enter waits too");
    core.on_here_done(job.token, INDEXED);
    let v = view(&core);
    assert_eq!(
        v.empty_line.as_deref(),
        Some("Aucun nom ne contient « facture » dans ce dossier.")
    );
    assert_eq!(
        v.footer.unwrap().last().unwrap(),
        &("Tab".to_string(), "partout".to_string())
    );
}

#[test]
fn ten_thousand_results_in_a_folder_say_more() {
    let mut core = home();
    let job = here(&mut core, "n");
    core.on_here_found(job.token, vec![hit("n", r"D:\Projets\n.txt", false)]);
    core.on_here_done(job.token, CUT);
    assert!(view(&core).count_line.unwrap().starts_with("Plus de "));
}

#[test]
fn the_folder_of_an_archive_is_the_one_that_holds_it() {
    use super::archive_tests::{answer, disk, on};
    let mut core = disk();
    on(&mut core, "a.zip");
    let fx = core.act(Action::Open, 10, 1);
    answer(&mut core, &fx, "", vec![file("dedans.txt", 1)]);
    let fx = core.act(Action::SearchEverywhere, 10, 1);
    assert!(fx.is_empty() || fx.here_stop);
    let job = core.search_text("x".into()).here.unwrap();
    assert_eq!(job.rule.places, folders(&[r"E:\arch"]));
}

#[test]
fn the_index_state_shows_everywhere_only() {
    let mut core = home();
    core.set_drives(vec![
        drive('C', DriveKind::Fixed),
        drive('E', DriveKind::Removable),
    ]);
    core.on_index_state(ready("C"));
    here(&mut core, "x");
    let v = view(&core);
    assert!(v.notice.is_none() && v.building.is_none());
    core.act(Action::SearchScope, 10, 1);
    assert!(view(&core).notice.is_some());
    // a first walk growing asks nothing again in the folder
    let mut core = home();
    let job = here(&mut core, "x");
    core.on_here_found(job.token, vec![hit("x", r"D:\Projets\x", false)]);
    let building = vec![(PathBuf::from(r"D:\"), RootState::Building { percent: None })];
    assert!(core.on_index_state(building).is_empty());
    core.on_here_done(job.token, WALKED);
    assert_eq!(view(&core).count_line.as_deref(), Some("1 résultat"));
}

#[test]
fn the_gray_line_is_for_a_folder_the_index_answered() {
    let mut core = home();
    let job = here(&mut core, "x");
    core.on_here_found(job.token, vec![hit("x", r"D:\Projets\x", false)]);
    core.on_here_done(job.token, WALKED);
    assert_eq!(view(&core).excluded_line, None, "walked: nothing left out");
    let job = here(&mut core, "xy");
    core.on_here_done(job.token, INDEXED);
    assert!(view(&core).excluded_line.is_some());
}

#[test]
fn closing_the_field_stops_the_search() {
    for close in [
        (|c| c.search_close()) as fn(&mut Core) -> Effects,
        |c| c.search_leave(),
        |c| c.search_text(String::new()),
        |c| c.search_advanced(false),
    ] {
        let mut core = home();
        here(&mut core, "facture");
        let fx = close(&mut core);
        assert!(fx.here_stop && fx.here.is_none());
    }
    let mut core = home();
    let job = here(&mut core, "facture");
    core.on_here_found(job.token, vec![hit("facture", r"D:\x\facture", false)]);
    assert!(core.search_open(false).here_stop);
}

#[test]
fn alt_f7_keeps_the_scope() {
    let mut core = home();
    here(&mut core, "facture");
    core.act(Action::AdvancedSearch, 10, 1);
    let rule = core.snapshot().advanced.unwrap().rule;
    assert_eq!(rule.places, folders(&[r"D:\Projets"]));
    assert_eq!(rule.text, "facture");
    let mut core = home();
    here(&mut core, "facture");
    core.act(Action::SearchScope, 10, 1);
    core.act(Action::AdvancedSearch, 10, 1);
    assert_eq!(
        core.snapshot().advanced.unwrap().rule.places,
        Places::Indexed
    );
}

#[test]
fn shift_enter_in_a_folder_starts_a_results_tab() {
    let mut core = home();
    here(&mut core, "facture");
    // before the end already: the tab goes on with the whole search
    let fx = core.act(Action::SearchAllToPane, 10, 1);
    assert_eq!(fx.find.len(), 1);
    assert_eq!(fx.find[0].rule.places, folders(&[r"D:\Projets"]));
    assert_eq!(fx.find[0].rule.text, "facture");
    assert!(fx.here_stop);
    let s = core.snapshot();
    assert!(s.search.is_none() && s.advanced.is_none());
    assert_eq!(s.panes[0].tabs.len(), 2);
    // Ctrl F from the results: the folder they were asked from
    core.act(Action::SearchEverywhere, 10, 1);
    assert_eq!(view(&core).scope.path.as_deref(), Some(r"D:\Projets"));
    // nothing found: no tab
    let mut core = home();
    let job = here(&mut core, "rien");
    core.on_here_done(job.token, INDEXED);
    assert!(core.search_all().is_empty());
}

#[test]
fn the_best_result_stays_chosen_and_in_sight_until_the_arrows_choose() {
    let mut core = home();
    let job = here(&mut core, "note");
    core.on_here_found(
        job.token,
        vec![hit("note", r"D:\Projets\zz\vieille note.txt", false)],
    );
    let better = |from: usize| -> Vec<Hit> {
        (from..from + 15)
            .map(|n| hit("note", &format!(r"D:\Projets\note{n}.txt"), false))
            .collect()
    };
    core.on_here_found(job.token, better(10));
    core.on_here_found(job.token, better(30));
    let v = view(&core);
    assert_eq!((v.first, v.chosen), (0, Some(0)));
    assert_eq!(v.rows[0].name, "note10.txt");
    // ↓: that result stays the one chosen, whatever comes before it
    core.search_step(1);
    core.on_here_found(job.token, vec![hit("note", r"D:\Projets\note", false)]);
    let v = view(&core);
    assert_eq!(v.chosen, Some(2));
    assert_eq!(v.rows[2].name, "note11.txt");
}

#[test]
fn a_folder_that_cannot_be_read_is_not_said_empty() {
    let mut core = home();
    let job = here(&mut core, "facture");
    core.on_here_done(
        job.token,
        HereEnd {
            unread: true,
            ..WALKED
        },
    );
    let v = view(&core);
    assert_eq!(
        v.empty_line.as_deref(),
        Some("Ce dossier n'a pas pu être lu.")
    );
    assert_eq!((v.count_line, v.content_too), (None, None));
    assert_eq!(
        v.footer,
        Some(vec![("Tab".to_string(), "partout".to_string())])
    );
    assert!(core.search_open(false).is_empty());
}

#[test]
fn results_come_after_the_field_was_left_are_asked_for_again() {
    let mut core = home();
    let job = here(&mut core, "note");
    core.search_leave();
    let late = vec![hit("note", r"D:\Projets\note.txt", false)];
    assert!(core.on_here_found(job.token, late.clone()).is_empty());
    core.on_here_done(job.token, WALKED);
    let again = core.act(Action::SearchEverywhere, 10, 1).here.unwrap();
    let fx = core.on_here_found(again.token, late);
    assert_eq!(fx.search_facts.len(), 1, "its size and date are read");
}
