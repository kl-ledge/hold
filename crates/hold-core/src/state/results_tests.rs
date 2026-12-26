//! A search's results in a tab (lot 5, task 11). The engine is played by hand: the advanced
//! search's results, progress and end are handed to the state, and the listing service serves
//! the results it was given ([`Effects::results`]) as it serves a folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::archive_tests::act;
use super::tests::{Feed, dir, file, listed, names, run_sorts, tab_view, under_cursor};
use super::*;
use crate::archive::{Place, results_id, results_path};
use crate::entry::EntryKind;
use crate::format::NBSP;
use crate::keymap::Action;
use crate::ops::{Done, OnConflict, Outcome, Work};
use crate::search::{Advanced, ContentRule, Places, messages as text};
use crate::sort::SortKey;

/// The listing service's copy of the results, by their number.
#[derive(Default)]
pub(super) struct Served(HashMap<u64, Arc<[Entry]>>);

impl Served {
    /// Takes the results `fx` hands over, then answers its listings of results as the listing
    /// service would; the other listings are left to the test.
    pub(super) fn serve(&mut self, core: &mut Core, fx: &Effects) -> Vec<ListJob> {
        for s in &fx.results {
            match &s.entries {
                Some(e) => self.0.insert(s.id, e.clone()),
                None => self.0.remove(&s.id),
            };
        }
        let mut others = Vec::new();
        for job in &fx.list {
            let Some(id) = results_id(&job.dir) else {
                others.push(job.clone());
                continue;
            };
            let all = self.0.get(&id).cloned().expect("results served");
            let mut order: Vec<u32> = (0..all.len() as u32)
                .filter(|&i| job.filter.accepts(&all[i as usize]))
                .collect();
            job.sort.sort_indices(&all, &mut order);
            core.on_progress(job.tab, job.generation, all, order.into(), true);
        }
        others
    }
}

fn rule(text: &str) -> Advanced {
    Advanced::named(text, Places::Folders(vec![PathBuf::from(r"D:\Projets")]))
}

/// A result: the file `path`, of `size` bytes.
pub(super) fn found(path: &str, size: u64) -> (PathBuf, Entry) {
    let name = path.rsplit('\\').next().unwrap();
    (
        path.into(),
        Entry::new(name, EntryKind::File, size, 1_766_244_780_000, 0),
    )
}

fn found_dir(path: &str) -> (PathBuf, Entry) {
    let name = path.rsplit('\\').next().unwrap();
    (path.into(), Entry::new(name, EntryKind::Dir, 0, 0, 0))
}

/// `D:\Projets`, listed, and Alt F7's search for `*.pdf` in it started: the results tab, active,
/// and its run.
fn started() -> (Core, Served, u64) {
    let mut core = listed(r"D:\Projets", vec![file("notes.txt", 1)]);
    let mut served = Served::default();
    act(&mut core, Action::AdvancedSearch);
    let fx = core.advanced_start(rule("*.pdf"));
    served.serve(&mut core, &fx);
    let run = fx.find[0].run;
    (core, served, run)
}

/// The state of [`started`] alone: a results tab, active.
pub(super) fn results_open() -> Core {
    started().0
}

fn results(core: &Core) -> ResultsTab {
    tab_view(core).results.expect("a results tab")
}

/// `found` handed to the state as run `run`'s, and served.
pub(super) fn arrive(core: &mut Core, served: &mut Served, run: u64, found: Vec<(PathBuf, Entry)>) {
    let tab = tab_view(core).id;
    let fx = core.on_found(tab, run, found);
    served.serve(core, &fx);
}

/// The results tab with four results under `D:\Projets`.
fn four() -> (Core, Served, u64) {
    let (mut core, mut served, run) = started();
    arrive(
        &mut core,
        &mut served,
        run,
        vec![
            found(r"D:\Projets\2024\client\b.pdf", 30),
            found(r"D:\Projets\a.pdf", 10),
            found(r"D:\Projets\2023\c.pdf", 20),
            found_dir(r"D:\Projets\2024\pdf"),
        ],
    );
    (core, served, run)
}

/// The cursor on the row named `name`.
pub(super) fn on(core: &mut Core, name: &str) {
    let v = tab_view(core);
    let row = names(core).iter().position(|n| n == name).expect("a row");
    core.cursor_to(v.id, v.generation, row as u32);
}

pub(super) fn folders(core: &Core) -> Vec<[String; 2]> {
    let v = tab_view(core);
    core.rows(v.id, v.generation, 0, 100)
        .unwrap()
        .folders
        .expect("the Folder column")
}

#[test]
fn results_open_in_a_tab_of_the_active_pane() {
    let mut core = listed(r"D:\Projets", vec![file("notes.txt", 1)]);
    let fx = act(&mut core, Action::AdvancedSearch);
    assert!(fx.is_empty());
    let window = core.snapshot().advanced.expect("the window");
    assert_eq!(
        window.rule.places,
        Places::Folders(vec![PathBuf::from(r"D:\Projets")])
    );
    assert!(!window.filled && !window.content);
    let mut with = rule("*.pdf");
    with.content = Some(ContentRule {
        text: "facture".into(),
        case: false,
        whole_words: false,
        regex: false,
    });
    let fx = core.advanced_start(with.clone());
    assert!(core.snapshot().advanced.is_none(), "the window closes");
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 2);
    assert_eq!(
        s.panes[0].active_tab, 1,
        "a new tab, right of the active one"
    );
    assert_eq!(s.panes[0].tabs[1].title, "Recherche : *.pdf");
    let job = &fx.find[0];
    assert_eq!((job.tab, &job.rule), (tab_view(&core).id, &with));
    let r = results(&core);
    assert_eq!(r.line, "*.pdf · contenu « facture » · dans D:\\Projets");
    assert_eq!(r.status, "Recherche… 0 fichier lu · 0 trouvé");
    assert!(r.running);
    assert_eq!(r.excluded_line, None);
    assert_eq!(tab_view(&core).drive, "");
    // the list is served from memory, under the results' path
    let mut served = Served::default();
    assert!(served.serve(&mut core, &fx).is_empty());
    assert_eq!(names(&core), Vec::<String>::new());
    // « Rechercher » empty is every file; on all the indexed drives, the gray line
    let first = core.snapshot().panes[0].tabs[0].id;
    core.tab_select(first);
    act(&mut core, Action::AdvancedSearch);
    core.advanced_start(Advanced::named("", Places::Indexed));
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 3);
    assert_eq!(s.panes[0].tabs[1].title, "Recherche : tous les fichiers");
    assert_eq!(
        results(&core).excluded_line.as_deref(),
        Some(
            "AppData, node_modules et .git ne sont pas cherchés : choisissez un dossier pour y chercher."
        )
    );
}

#[test]
fn a_search_that_cannot_start_keeps_the_window() {
    let mut core = listed(r"D:\Projets", vec![]);
    act(&mut core, Action::AdvancedSearchContent);
    assert!(core.snapshot().advanced.unwrap().content);
    let fx = core.advanced_start(Advanced::named("x", Places::Folders(Vec::new())));
    assert!(fx.find.is_empty());
    let w = core.snapshot().advanced.expect("still open");
    assert_eq!(w.place_error.as_deref(), Some("Choisissez où chercher."));
    let mut bad = rule("x");
    bad.content = Some(ContentRule {
        text: "(".into(),
        case: false,
        whole_words: false,
        regex: true,
    });
    core.advanced_start(bad);
    let w = core.snapshot().advanced.expect("still open");
    assert!(
        w.content_error
            .unwrap()
            .starts_with("Expression régulière invalide")
    );
    core.advanced_cancel();
    assert!(core.snapshot().advanced.is_none());
    assert_eq!(core.snapshot().panes[0].tabs.len(), 1);
}

#[test]
fn rows_arrive_without_moving_the_cursor() {
    let (mut core, mut served, run) = started();
    arrive(
        &mut core,
        &mut served,
        run,
        vec![found(r"D:\Projets\b.pdf", 1), found(r"D:\Projets\d.pdf", 1)],
    );
    on(&mut core, "d.pdf");
    arrive(
        &mut core,
        &mut served,
        run,
        vec![found(r"D:\Projets\a.pdf", 1), found(r"D:\Projets\c.pdf", 1)],
    );
    assert_eq!(names(&core), ["a.pdf", "b.pdf", "c.pdf", "d.pdf"]);
    assert_eq!(under_cursor(&core), "d.pdf");
    assert!(results(&core).status.contains("4 trouvés"));
    // a late run's results are dropped
    arrive(
        &mut core,
        &mut served,
        run + 1000,
        vec![found(r"D:\Projets\e.pdf", 1)],
    );
    assert_eq!(names(&core).len(), 4);
}

#[test]
fn sort_by_every_column_folder_included() {
    let (mut core, _, _) = four();
    // folders first, then by name
    assert_eq!(names(&core), ["pdf", "a.pdf", "b.pdf", "c.pdf"]);
    assert_eq!(
        folders(&core),
        [
            ["2024".to_string(), r"D:\Projets\2024".to_string()],
            [String::new(), r"D:\Projets".to_string()],
            [
                r"2024\client".to_string(),
                r"D:\Projets\2024\client".to_string()
            ],
            ["2023".to_string(), r"D:\Projets\2023".to_string()],
        ]
    );
    let tab = tab_view(&core).id;
    let fx = core.sort_by(tab, SortKey::Folder);
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["pdf", "a.pdf", "c.pdf", "b.pdf"]);
    let fx = core.sort_by(tab, SortKey::Size);
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["pdf", "b.pdf", "c.pdf", "a.pdf"]);
    let fx = core.sort_by(tab, SortKey::Name);
    run_sorts(&mut core, &fx);
    let fx = core.sort_by(tab, SortKey::Name);
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["pdf", "c.pdf", "b.pdf", "a.pdf"]);
    // Ctrl S filters on the names, not on their folders
    let fx = core.quick_filter(tab, "20");
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), Vec::<String>::new());
    let fx = core.quick_filter(tab, "b");
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["b.pdf"]);
}

#[test]
fn the_results_tab_keeps_its_folder_column_whatever_the_columns() {
    use crate::settings::{Column, ColumnId};
    let (mut core, _, _) = four();
    let before = folders(&core);
    core.apply_setting(SettingChange::Columns(vec![Column {
        id: ColumnId::Name,
        width: None,
    }]));
    assert_eq!(core.prefs().display.columns.len(), 1);
    assert_eq!(folders(&core), before);
    let tab = tab_view(&core).id;
    let fx = core.sort_by(tab, SortKey::Folder);
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["pdf", "a.pdf", "c.pdf", "b.pdf"]);
}

#[test]
fn a_search_in_several_folders_shows_whole_folders() {
    let mut core = listed(r"D:\Projets", vec![]);
    let mut served = Served::default();
    let fx = core.advanced_start(Advanced::named(
        "*.pdf",
        Places::folders(r"D:\Projets; E:\Archives"),
    ));
    served.serve(&mut core, &fx);
    arrive(
        &mut core,
        &mut served,
        fx.find[0].run,
        vec![found(r"E:\Archives\x.pdf", 1), found(r"D:\y.pdf", 1)],
    );
    assert_eq!(
        folders(&core),
        [
            [r"E:\Archives".to_string(), r"E:\Archives".to_string()],
            [r"D:\".to_string(), r"D:\".to_string()],
        ]
    );
}

#[test]
fn enter_enters_a_folder_or_opens_a_file() {
    let (mut core, _, _) = four();
    on(&mut core, "b.pdf");
    let fx = act(&mut core, Action::Open);
    assert_eq!(fx.open[0].path, Path::new(r"D:\Projets\2024\client\b.pdf"));
    on(&mut core, "pdf");
    let fx = act(&mut core, Action::Open);
    assert_eq!(fx.list[0].dir, Path::new(r"D:\Projets\2024\pdf"));
    assert!(
        tab_view(&core).results.is_none(),
        "a folder, in the same tab"
    );
}

#[test]
fn ctrl_pgup_goes_to_the_hit_backspace_comes_back() {
    let (mut core, mut served, _) = four();
    on(&mut core, "b.pdf");
    let fx = act(&mut core, Action::Parent);
    let job = served.serve(&mut core, &fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Projets\2024\client"));
    Feed::new(job).batch(
        &mut core,
        vec![file("a.txt", 1), dir("sub"), file("b.pdf", 30)],
        true,
    );
    assert_eq!(under_cursor(&core), "b.pdf");
    assert!(tab_view(&core).results.is_none());
    // Backspace (the same action) comes back to the results, the cursor on the result
    let fx = act(&mut core, Action::Parent);
    assert!(served.serve(&mut core, &fx).is_empty());
    assert!(tab_view(&core).results.is_some());
    assert_eq!(under_cursor(&core), "b.pdf");
    // once the folder reached is left, Backspace is the parent again
    let fx = act(&mut core, Action::Parent);
    let job = served.serve(&mut core, &fx).remove(0);
    Feed::new(job).batch(&mut core, vec![dir("sub"), file("b.pdf", 30)], true);
    on(&mut core, "sub");
    let fx = act(&mut core, Action::Open);
    let job = served.serve(&mut core, &fx).remove(0);
    Feed::new(job).batch(&mut core, vec![], true);
    let fx = act(&mut core, Action::Parent);
    let job = served.serve(&mut core, &fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Projets\2024\client"));
    Feed::new(job).batch(&mut core, vec![dir("sub"), file("b.pdf", 30)], true);
    let fx = act(&mut core, Action::Parent);
    assert_eq!(fx.list[0].dir, Path::new(r"D:\Projets\2024"));
    // Alt ← goes on, to the folder before the search
    let tab = tab_view(&core);
    assert!(tab.can_back);
}

#[test]
fn ctrl_left_right_open_the_hit_in_the_left_or_right_pane() {
    let (mut core, mut served, _) = four();
    on(&mut core, "c.pdf");
    let fx = act(&mut core, Action::OpenRight);
    let job = served.serve(&mut core, &fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Projets\2023"));
    Feed::new(job).batch(&mut core, vec![file("c.pdf", 20), file("a.txt", 1)], true);
    let s = core.snapshot();
    assert_eq!(s.active_pane, 0, "the results keep the keyboard");
    assert!(s.panes[0].tab.results.is_some());
    assert_eq!(s.panes[1].tab.cursor_name.as_deref(), Some("c.pdf"));
    // Ctrl ←, from the results in the left pane: the results tab goes there itself
    on(&mut core, "a.pdf");
    let fx = act(&mut core, Action::OpenLeft);
    let job = served.serve(&mut core, &fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Projets"));
    Feed::new(job).batch(&mut core, vec![file("a.pdf", 10)], true);
    assert_eq!(under_cursor(&core), "a.pdf");
    let fx = act(&mut core, Action::Parent);
    assert!(
        served.serve(&mut core, &fx).is_empty(),
        "back to the results"
    );
    assert!(tab_view(&core).results.is_some());
}

#[test]
fn escape_stops_with_its_line() {
    let (mut core, mut served, run) = four();
    let tab = tab_view(&core).id;
    let fx = act(&mut core, Action::SearchStop);
    assert_eq!(fx.find_stop, [tab]);
    let r = results(&core);
    assert_eq!(r.status, "Arrêtée : 4 trouvés");
    assert!(!r.running);
    // what comes after is dropped: the line stays
    arrive(
        &mut core,
        &mut served,
        run,
        vec![found(r"D:\Projets\z.pdf", 1)],
    );
    assert!(!core.on_find_done(tab, run, FindEnd::default()));
    assert_eq!(results(&core).status, "Arrêtée : 4 trouvés");
    assert_eq!(names(&core).len(), 4);
    // a second Escape does nothing
    assert!(act(&mut core, Action::SearchStop).find_stop.is_empty());
    assert_eq!(text::stopped(1), "Arrêtée : 1 trouvé");
}

#[test]
fn progress_says_what_is_read() {
    let (mut core, _, run) = four();
    let tab = tab_view(&core).id;
    assert!(core.on_find_progress(
        tab,
        run,
        FindProgress {
            read: 12_430,
            found: 4,
            online: 0,
            refused: 0,
            at: PathBuf::from(r"D:\Projets\2024"),
            dirs: 0,
        }
    ));
    assert_eq!(
        results(&core).status,
        format!("Recherche… 12{NBSP}430 fichiers lus · 4 trouvés · D:\\Projets\\2024\\…")
    );
    assert!(!core.on_find_progress(tab, run + 1000, FindProgress::default()));
}

#[test]
fn end_line_counts_online_and_refused() {
    let (mut core, _, run) = four();
    let tab = tab_view(&core).id;
    let end = FindEnd {
        read: 12_430,
        found: 37,
        online: 12,
        refused: 3,
        elapsed_ms: 4_200,
        by_index: false,
        slow: Vec::new(),
        truncated: false,
        ..FindEnd::default()
    };
    assert!(core.on_find_done(tab, run, end));
    let r = results(&core);
    assert!(!r.running);
    assert_eq!(
        r.status,
        format!(
            "37 trouvés dans 12{NBSP}430 fichiers, en 4,2{NBSP}s · 12 en ligne non lus · 3 refusés"
        )
    );
}

#[test]
fn a_search_past_the_most_results_says_to_narrow_it() {
    for by_index in [false, true] {
        let (mut core, _, run) = four();
        let tab = tab_view(&core).id;
        let end = FindEnd {
            read: 12_430,
            found: MAX_HITS as u64,
            elapsed_ms: 4_200,
            by_index,
            truncated: true,
            ..FindEnd::default()
        };
        assert!(core.on_find_done(tab, run, end));
        let r = results(&core);
        assert!(!r.running);
        assert_eq!(
            r.status,
            "Les 10 000 premiers résultats : précisez la recherche."
        );
    }
}

#[test]
fn escape_keeps_its_line_over_a_search_past_the_most_results() {
    let (mut core, _, run) = four();
    let tab = tab_view(&core).id;
    act(&mut core, Action::SearchStop);
    let end = FindEnd {
        found: MAX_HITS as u64,
        truncated: true,
        ..FindEnd::default()
    };
    assert!(!core.on_find_done(tab, run, end));
    assert_eq!(results(&core).status, "Arrêtée : 4 trouvés");
}

#[test]
fn status_texts_word_for_word() {
    let s = format!("{NBSP}s");
    assert_eq!(
        text::running(12_430, 37, r"D:\Projets\2024"),
        format!("Recherche… 12{NBSP}430 fichiers lus · 37 trouvés · D:\\Projets\\2024\\…")
    );
    assert_eq!(
        text::running(1, 1, ""),
        "Recherche… 1 fichier lu · 1 trouvé"
    );
    assert_eq!(text::stopped(37), "Arrêtée : 37 trouvés");
    assert_eq!(text::stopped(1), "Arrêtée : 1 trouvé");
    assert_eq!(
        text::finished(37, 12_430, 4_200, 0, 0),
        format!("37 trouvés dans 12{NBSP}430 fichiers, en 4,2{s}")
    );
    assert_eq!(
        text::finished(37, 12_430, 4_200, 12, 3),
        format!(
            "37 trouvés dans 12{NBSP}430 fichiers, en 4,2{s} · 12 en ligne non lus · 3 refusés"
        )
    );
    assert_eq!(
        text::finished(1, 1, 120, 1, 1),
        format!("1 trouvé dans 1 fichier, en 0,1{s} · 1 en ligne non lu · 1 refusé")
    );
    assert_eq!(
        text::finished(0, 12_430, 4_200, 0, 0),
        format!("Aucun trouvé dans 12{NBSP}430 fichiers, en 4,2{s}")
    );
    assert_eq!(
        text::finished_by_index(37, 100),
        format!("37 trouvés dans l'index, en 0,1{s}")
    );
    assert_eq!(
        text::finished_by_index(0, 100),
        format!("Aucun trouvé dans l'index, en 0,1{s}")
    );
    assert_eq!(text::results_title("*.pdf"), "Recherche : *.pdf");
    assert_eq!(text::results_title(" "), "Recherche : tous les fichiers");
    assert_eq!(
        text::FIRST_RESULTS,
        "Les 10 000 premiers résultats : précisez la recherche."
    );
}

#[test]
fn file_keys_work() {
    let (mut core, _, _) = four();
    on(&mut core, "b.pdf");
    let b = PathBuf::from(r"D:\Projets\2024\client\b.pdf");
    // F4, Ctrl Q, F3
    let fx = act(&mut core, Action::Edit);
    assert_eq!(fx.edit[0].path, b);
    let fx = act(&mut core, Action::QuickView);
    assert_eq!(fx.preview.flatten().expect("a preview").path, b);
    act(&mut core, Action::QuickView);
    act(&mut core, Action::View);
    assert!(core.snapshot().viewer.is_some());
    act(&mut core, Action::ViewerClose);
    // F5, F6, F8: on the result's own path
    let sources = |work: &Work| -> Vec<PathBuf> {
        match work {
            Work::Transfer { sources, .. } => sources.iter().map(|s| s.path.clone()).collect(),
            other => panic!("{other:?}"),
        }
    };
    let copy = super::ops_tests::copy_to(&mut core, r"E:\x");
    assert_eq!(sources(&copy.work), std::slice::from_ref(&b));
    act(&mut core, Action::MoveToOther);
    let fx = core.dialog_submit(r"E:\x", OnConflict::Ask, false, core.dialog_shown());
    let fx = super::ops_tests::looked(&mut core, fx);
    assert_eq!(sources(&fx.ops[0].work), std::slice::from_ref(&b));
    let fx = act(&mut core, Action::Delete);
    assert_eq!(fx.bin_checks[0].paths, std::slice::from_ref(&b));
    core.dialog_cancel(core.dialog_shown());
    // the menu
    let fx = act(&mut core, Action::ContextMenu);
    match &fx.menus[0].target {
        MenuTarget::Items(paths) => assert_eq!(paths, std::slice::from_ref(&b)),
        other => panic!("{other:?}"),
    }
    // Shift F6: the name alone in the field, renamed in its own folder
    act(&mut core, Action::RenameInPlace);
    let rename = tab_view(&core).rename.expect("the field");
    assert_eq!(rename.value, "b.pdf");
    let tab = tab_view(&core).id;
    let fx = renamed(&mut core, tab, "c.pdf");
    match &fx.ops[0].work {
        Work::Rename { from, to } => {
            assert_eq!(from, &b);
            assert_eq!(to, Path::new(r"D:\Projets\2024\client\c.pdf"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn f2_renames_a_result_and_does_not_search_again() {
    // (Ctrl R, which F2 did before, searches again in a results tab)
    let (mut core, _, _) = four();
    let press = crate::keymap::KeyPress {
        key: "r".into(),
        code: "KeyR".into(),
        ctrl: true,
        ..crate::keymap::KeyPress::default()
    };
    let action = crate::keymap::match_key(
        &crate::keymap::default_keymap(crate::keymap::KeyScheme::Hold),
        &press,
    );
    assert_eq!(action, Some(Action::Refresh));
    assert!(!act(&mut core, Action::Refresh).find.is_empty());
    let (mut core, _, _) = four();
    on(&mut core, "b.pdf");
    let fx = super::ops_tests::f2(&mut core);
    assert!(
        fx.list.is_empty() && fx.find.is_empty(),
        "neither a listing nor a new search"
    );
    let rename = tab_view(&core).rename.expect("the field");
    assert_eq!(rename.value, "b.pdf");
}

#[test]
fn done_ops_update_the_results() {
    let (mut core, mut served, _) = four();
    let tab = tab_view(&core).id;
    // Shift F6 renames b.pdf: the row follows, the cursor on it
    on(&mut core, "b.pdf");
    act(&mut core, Action::RenameInPlace);
    let job = renamed(&mut core, tab, "e.pdf").ops.remove(0);
    let renamed = Outcome {
        done: vec![Done::Renamed {
            from: r"D:\Projets\2024\client\b.pdf".into(),
            to: r"D:\Projets\2024\client\e.pdf".into(),
        }],
        ..Outcome::default()
    };
    let fx = core.on_op_done(job.id, renamed);
    assert!(fx.list.iter().all(|j| results_id(&j.dir).is_some()));
    served.serve(&mut core, &fx);
    assert_eq!(names(&core), ["pdf", "a.pdf", "c.pdf", "e.pdf"]);
    assert_eq!(under_cursor(&core), "e.pdf");
    // F6 moves c.pdf away, F8 bins a.pdf: their rows leave, the search does not run again
    on(&mut core, "c.pdf");
    let job = super::ops_tests::copy_to(&mut core, r"E:\ailleurs");
    let moved = Outcome {
        done: vec![
            Done::Moved {
                from: r"D:\Projets\2023\c.pdf".into(),
                to: r"E:\ailleurs\c.pdf".into(),
            },
            Done::Binned {
                from: r"D:\Projets\a.pdf".into(),
                bin: r"C:\$Recycle.Bin\a.pdf".into(),
            },
        ],
        ..Outcome::default()
    };
    let fx = core.on_op_done(job.id, moved);
    assert!(fx.find.is_empty());
    served.serve(&mut core, &fx);
    assert_eq!(names(&core), ["pdf", "e.pdf"]);
    // a folder deleted takes its results with it
    on(&mut core, "pdf");
    act(&mut core, Action::DeletePermanent);
    let fx = core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown());
    let job = fx.ops.into_iter().next().expect("the deletion");
    let fx = core.on_op_done(job.id, Outcome::default());
    served.serve(&mut core, &fx);
    assert_eq!(names(&core), ["e.pdf"]);
}

#[test]
fn f7_and_shift_f4_are_refused_with_their_text() {
    let (mut core, _, _) = four();
    let fx = act(&mut core, Action::NewFolder);
    assert!(core.snapshot().dialog.is_none() && fx.ops.is_empty());
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "Pas de nouveau dossier dans des résultats de recherche."
    );
    act(&mut core, Action::NewFile);
    assert!(core.snapshot().dialog.is_none());
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "Pas de nouveau fichier dans des résultats de recherche."
    );
    // in the folder a result led to, F7 is F7
    on(&mut core, "pdf");
    let fx = act(&mut core, Action::Open);
    Feed::of(&fx).batch(&mut core, vec![], true);
    act(&mut core, Action::NewFolder);
    assert!(core.snapshot().dialog.is_some());
}

#[test]
fn ctrl_v_reads_the_clipboard_but_pastes_nothing_into_results() {
    let (mut core, _, _) = four();
    let tab = tab_view(&core).id;
    let fx = act(&mut core, Action::ClipPaste);
    assert_eq!(fx.clip, [ClipJob::Paste { tab }]);
    // files: nothing, without a word, as before
    let fx = core.on_paste(tab, vec![(PathBuf::from(r"E:\un.jpg"), false)], false);
    assert!(fx.ops.is_empty() && tab_view(&core).alert.is_none());
    // a text or a picture: « Pas de collage ici. »
    let text = crate::paste::Pasted::Text("bonjour".into());
    let fx = core.on_clipped(tab, crate::paste::Clipped::Content(text), 0);
    assert!(fx.ops.is_empty() && !core.has_ops());
    assert_eq!(tab_view(&core).alert.unwrap().text(), "Pas de collage ici.");
}

#[test]
fn alt_f7_reopens_filled_ctrl_r_runs_again() {
    let (mut core, mut served, run) = four();
    let tab = tab_view(&core).id;
    act(&mut core, Action::AdvancedSearch);
    let w = core.snapshot().advanced.expect("the window");
    assert!(w.filled);
    assert_eq!(w.rule, rule("*.pdf"));
    // « Rechercher » again from there: the same tab, the search changed
    let fx = core.advanced_start(rule("*.docx"));
    assert_eq!(fx.find_stop, [tab], "the search under way stops");
    assert_eq!(fx.find[0].tab, tab);
    served.serve(&mut core, &fx);
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 2);
    assert_eq!(s.panes[0].tabs[1].title, "Recherche : *.docx");
    assert_eq!(names(&core), Vec::<String>::new());
    let run2 = fx.find[0].run;
    assert_ne!(run2, run);
    arrive(
        &mut core,
        &mut served,
        run2,
        vec![found(r"D:\Projets\a.docx", 1)],
    );
    core.on_find_done(tab, run2, FindEnd::default());
    // Ctrl R: from nothing, under a new run
    let fx = act(&mut core, Action::Refresh);
    assert!(fx.find_stop.is_empty(), "nothing ran");
    let job = &fx.find[0];
    assert_eq!((job.tab, &job.rule), (tab, &rule("*.docx")));
    served.serve(&mut core, &fx);
    assert_eq!(names(&core), Vec::<String>::new());
    assert!(results(&core).running);
    // elsewhere, Alt F7 and Alt Shift F7 open it empty
    core.advanced_cancel();
    let first = core.snapshot().panes[0].tabs[0].id;
    core.tab_select(first);
    act(&mut core, Action::AdvancedSearchContent);
    let w = core.snapshot().advanced.unwrap();
    assert!(!w.filled && w.content);
    assert_eq!(w.rule.text, "");
}

#[test]
fn results_tab_is_not_saved_in_the_session() {
    let (mut core, _, _) = four();
    let tabs = &core.settings().session.panes[0].tabs;
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[1].path, r"D:\Projets", "the folder it was on before");
    // closed, its results are forgotten and its search stopped; Ctrl Shift T opens the folder
    let tab = tab_view(&core).id;
    let fx = core.tab_close(tab);
    assert_eq!(fx.find_stop, [tab]);
    assert!(fx.results.iter().any(|s| s.entries.is_none()));
    let fx = act(&mut core, Action::TabReopen);
    assert_eq!(fx.list[0].dir, Path::new(r"D:\Projets"));
    // the path keeps no folder's
    assert_eq!(results_id(&results_path(7)), Some(7));
    assert_eq!(results_id(Path::new(r"D:\Projets")), None);
}

#[test]
fn maj_enter_from_ctrl_f_puts_all_hits_in_a_tab() {
    use crate::search::{Hit, Query, is_system, rank};
    let mut core = listed(r"D:\Projets", vec![]);
    let hit = |path: &str| Hit {
        path: path.into(),
        is_dir: false,
        rank: rank(
            &Query::parse("fac"),
            path.rsplit('\\').next().unwrap(),
            false,
            path.len(),
            is_system(Path::new(path)),
        ),
        attrs: 0,
    };
    let token = core.search_text("fac".into()).search.unwrap().token;
    core.on_search(token, vec![hit(r"D:\a\facture.pdf"), hit(r"E:\b\fac.txt")]);
    let fx = core.act(Action::SearchAllToPane, 10, 1);
    let mut served = Served::default();
    served.serve(&mut core, &fx);
    assert!(core.snapshot().search.is_none(), "the field closes");
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs[1].title, "Recherche : fac");
    assert_eq!(names(&core), ["fac.txt", "facture.pdf"]);
    assert_eq!(
        folders(&core),
        [
            [r"E:\b".to_string(), r"E:\b".to_string()],
            [r"D:\a".to_string(), r"D:\a".to_string()],
        ]
    );
    let r = results(&core);
    assert_eq!(r.status, "2 trouvés dans l'index");
    assert!(!r.running && r.excluded_line.is_some());
    assert!(fx.find.is_empty(), "nothing is searched again");
    // past 10 000, the first ones and the line
    let token = core.search_text("f".into()).search.unwrap().token;
    let many: Vec<Hit> = (0..=MAX_HITS)
        .map(|i| hit(&format!(r"D:\m\f{i}.txt")))
        .collect();
    core.on_search(token, many);
    let fx = core.act(Action::SearchAllToPane, 10, 1);
    served.serve(&mut core, &fx);
    assert_eq!(tab_view(&core).row_count as usize, MAX_HITS);
    assert_eq!(
        results(&core).status,
        "Les 10 000 premiers résultats : précisez la recherche."
    );
}

#[test]
fn a_hidden_rule_colours_a_result_of_the_index() {
    use crate::entry::attrs;
    use crate::search::{Hit, Query, is_system, rank};
    use crate::settings::{ColorAttribute, ColorRule, ColorRules};
    let mut core = listed(r"D:\Projets", vec![]);
    let fx = core.act(Action::ToggleHidden, 10, 1);
    run_sorts(&mut core, &fx);
    core.apply_setting(SettingChange::ColorRules(ColorRules {
        enabled: true,
        rules: vec![ColorRule {
            name: "Cachés".into(),
            masks: None,
            attribute: Some(ColorAttribute::Hidden),
            color: "#B36A5E".into(),
        }],
    }));
    let hit = |path: &str, a: u32| Hit {
        path: path.into(),
        is_dir: false,
        rank: rank(
            &Query::parse("fac"),
            path.rsplit('\\').next().unwrap(),
            false,
            path.len(),
            is_system(Path::new(path)),
        ),
        attrs: a,
    };
    // Ctrl F, then Shift Enter: the index's results in a results tab
    let token = core.search_text("fac".into()).search.unwrap().token;
    core.on_search(
        token,
        vec![
            hit(r"D:\a\facture.pdf", attrs::HIDDEN),
            hit(r"D:\a\fac.txt", 0),
        ],
    );
    let fx = core.act(Action::SearchAllToPane, 10, 1);
    Served::default().serve(&mut core, &fx);
    let v = tab_view(&core);
    let page = core.rows(v.id, v.generation, 0, 10).unwrap();
    let colour = |name: &str| {
        page.rows
            .iter()
            .find(|r| r.0 == name)
            .unwrap_or_else(|| panic!("{name} in {:?}", page.rows))
            .8
    };
    assert_eq!(colour("facture"), Some(0), "hidden: coloured");
    assert_eq!(colour("fac"), None);
}

#[test]
fn shift_enter_reads_the_size_and_date_of_its_results() {
    use crate::search::{Hit, Query, is_system, rank};
    let mut core = listed(r"D:\Projets", vec![]);
    let hit = |path: &str, is_dir: bool| Hit {
        path: path.into(),
        is_dir,
        rank: rank(
            &Query::parse("fac"),
            path.rsplit('\\').next().unwrap(),
            is_dir,
            path.len(),
            is_system(Path::new(path)),
        ),
        attrs: 0,
    };
    let token = core.search_text("fac".into()).search.unwrap().token;
    core.on_search(
        token,
        vec![hit(r"D:\a\facture.pdf", false), hit(r"E:\factures", true)],
    );
    let fx = core.act(Action::SearchAllToPane, 10, 1);
    let mut served = Served::default();
    served.serve(&mut core, &fx);
    let tab = tab_view(&core).id;
    // read as Alt F7's results of the index are: every result, on the same thread
    assert_eq!(fx.result_facts.len(), 1);
    let job = &fx.result_facts[0];
    assert_eq!(job.tab, tab);
    let mut paths = job.paths.clone();
    paths.sort();
    assert_eq!(
        paths,
        [
            PathBuf::from(r"D:\a\facture.pdf"),
            PathBuf::from(r"E:\factures")
        ]
    );
    let fx = core.on_result_facts(
        tab,
        job.run,
        vec![
            (PathBuf::from(r"D:\a\facture.pdf"), Some(500), Some(42)),
            (PathBuf::from(r"E:\factures"), Some(0), Some(7)),
        ],
    );
    served.serve(&mut core, &fx);
    let all = served.0.values().last().expect("results served").clone();
    let facts = |name: &str| {
        let e = all.iter().find(|e| &*e.name == name).expect("a result");
        (e.size, e.modified_ms)
    };
    assert_eq!(facts(r"D:\a\facture.pdf"), (500, 42));
    assert_eq!(facts(r"E:\factures"), (0, 7));
    // the tab closed: its reading stops
    let fx = core.act(Action::TabClose, 10, 1);
    assert_eq!(fx.find_stop, [tab]);
}

#[test]
fn shift_enter_is_a_key_of_ctrl_f_s_list() {
    use crate::keymap::{KeyContext, default_keymap};
    let keys = |a: Action| -> Vec<(String, KeyContext)> {
        default_keymap(crate::keymap::KeyScheme::Hold)
            .into_iter()
            .filter(|b| b.action == a)
            .map(|b| (b.keys, b.context))
            .collect()
    };
    assert_eq!(
        keys(Action::SearchAllToPane),
        [("Shift+Enter".to_string(), KeyContext::Search)]
    );
    assert_eq!(
        keys(Action::SearchStop),
        [("Escape".to_string(), KeyContext::List)]
    );
    assert_eq!(
        keys(Action::AdvancedSearch),
        [
            ("Alt+F7".to_string(), KeyContext::List),
            ("Alt+F7".to_string(), KeyContext::Search)
        ]
    );
    assert_eq!(
        keys(Action::AdvancedSearchContent),
        [
            ("Alt+Shift+F7".to_string(), KeyContext::List),
            ("Alt+Shift+F7".to_string(), KeyContext::Search)
        ]
    );
    // Escape outside a results tab does nothing
    let mut core = listed(r"D:\Projets", vec![file("a", 1)]);
    assert!(act(&mut core, Action::SearchStop).is_empty());
}

#[test]
fn facts_read_for_results_of_the_index_update_them() {
    let (mut core, mut served, run) = started();
    let tab = tab_view(&core).id;
    let unknown = |path: &str| {
        let name = path.rsplit('\\').next().unwrap();
        (
            PathBuf::from(path),
            Entry::new(name, EntryKind::File, 0, 0, 0),
        )
    };
    arrive(
        &mut core,
        &mut served,
        run,
        vec![unknown(r"D:\Projets\a.pdf"), unknown(r"D:\Projets\b.pdf")],
    );
    let fx = core.on_result_facts(
        tab,
        run,
        vec![
            (PathBuf::from(r"D:\Projets\a.pdf"), Some(500), Some(42)),
            (PathBuf::from(r"D:\Projets\b.pdf"), None, None),
        ],
    );
    served.serve(&mut core, &fx);
    let all = served.0.values().next().expect("results served").clone();
    let facts = |name: &str| {
        let e = all.iter().find(|e| &*e.name == name).expect("a result");
        (e.size, e.modified_ms)
    };
    assert_eq!(facts(r"D:\Projets\a.pdf"), (500, 42));
    assert_eq!(facts(r"D:\Projets\b.pdf"), (0, 0));
    // another run's facts are late
    let late = core.on_result_facts(
        tab,
        run + 1_000,
        vec![(PathBuf::from(r"D:\Projets\b.pdf"), Some(9), Some(9))],
    );
    assert!(late.results.is_empty());
}

#[test]
fn a_file_skipped_for_a_slow_expression_is_said_in_the_alert_line() {
    let (mut core, _, run) = four();
    let tab = tab_view(&core).id;
    let end = FindEnd {
        found: 4,
        slow: vec![
            PathBuf::from(r"D:\Projets\facture.pdf"),
            PathBuf::from(r"D:\Projets\autre.pdf"),
        ],
        ..FindEnd::default()
    };
    assert!(core.on_find_done(tab, run, end));
    assert_eq!(
        tab_view(&core).alert.as_ref().map(|a| a.text()),
        Some("Expression trop lente sur facture.pdf et 1 autre : sautés.".to_string())
    );
}

#[test]
fn a_slow_expression_names_the_first_file_and_counts_the_others() {
    let said = |slow: &[&str]| {
        let (mut core, _, run) = four();
        let tab = tab_view(&core).id;
        let end = FindEnd {
            found: 4,
            slow: slow.iter().map(PathBuf::from).collect(),
            ..FindEnd::default()
        };
        assert!(core.on_find_done(tab, run, end));
        tab_view(&core).alert.as_ref().map(|a| a.text())
    };
    assert_eq!(
        said(&[r"D:\Projets\facture.pdf"]).as_deref(),
        Some("Expression trop lente sur facture.pdf : sautée.")
    );
    assert_eq!(
        said(&[
            r"D:\Projets\facture.pdf",
            r"D:\Projets\a.pdf",
            r"D:\Projets\b.pdf",
            r"D:\Projets\c.pdf",
        ])
        .as_deref(),
        Some("Expression trop lente sur facture.pdf et 3 autres : sautés.")
    );
    assert_eq!(said(&[]), None);
}

#[test]
fn escape_on_a_search_that_found_nothing_says_none_found() {
    assert_eq!(text::stopped(0), "Arrêtée : aucun trouvé");
    assert_eq!(text::stopped(1), "Arrêtée : 1 trouvé");
}

#[test]
fn ctrl_r_clears_the_quick_filter_as_a_new_search_does() {
    let (mut core, _, _) = four();
    let tab = tab_view(&core).id;
    let fx = core.quick_filter(tab, "b");
    run_sorts(&mut core, &fx);
    assert_eq!(tab_view(&core).filter.as_deref(), Some("b"));
    act(&mut core, Action::Refresh);
    assert_eq!(tab_view(&core).filter, None);
}

// ---- results in an archive -------------------------------------------------------------------

const ZIP: &str = r"D:\Projets\docs.zip";

/// A result found in the archive `ZIP`: its member `inner` (`/` separated), a file of `size`
/// bytes, or a folder.
fn in_zip(inner: &str, size: Option<u64>) -> (PathBuf, String, Entry) {
    let name = inner.rsplit('/').next().unwrap();
    let entry = match size {
        Some(size) => Entry::new(name, EntryKind::File, size, 1_766_244_780_000, 0),
        None => Entry::new(name, EntryKind::Dir, 0, 0, 0),
    };
    (ZIP.into(), inner.into(), entry)
}

/// The place of the folder `inner` of `ZIP`, as the state knows it before its listing says.
fn zip_at(inner: &str) -> Place {
    Place::Archive(crate::archive::ArchivePlace {
        file: ZIP.into(),
        inner: inner.into(),
        kind: String::new(),
        editable: false,
    })
}

/// The results tab with `a.pdf` on the disk, and in `ZIP` the file `2024/facture.pdf` and the
/// folder `2024/scans`.
fn zipped() -> (Core, Served, u64) {
    let (mut core, mut served, run) = started();
    arrive(
        &mut core,
        &mut served,
        run,
        vec![found(r"D:\Projets\a.pdf", 10)],
    );
    let tab = tab_view(&core).id;
    let fx = core.on_found_members(
        tab,
        run,
        vec![
            in_zip("2024/facture.pdf", Some(42)),
            in_zip("2024/scans", None),
        ],
    );
    served.serve(&mut core, &fx);
    (core, served, run)
}

/// The active tab's place.
fn place(core: &Core) -> Place {
    let (p, t) = core.active();
    core.tab(p, t).place.clone()
}

#[test]
fn a_result_in_an_archive_shows_its_member_and_the_archive_s_folder() {
    let (core, _, _) = zipped();
    let mut shown = names(&core);
    shown.sort();
    assert_eq!(shown, ["a.pdf", "facture.pdf", "scans"]);
    let rows = names(&core);
    let at = rows.iter().position(|n| n == "facture.pdf").unwrap();
    assert_eq!(
        folders(&core)[at],
        [
            r"docs.zip\2024".to_string(),
            r"D:\Projets\docs.zip\2024".to_string()
        ]
    );
}

#[test]
fn enter_on_a_result_in_an_archive_opens_its_folder_of_the_archive() {
    let (mut core, mut served, _) = zipped();
    on(&mut core, "facture.pdf");
    let fx = act(&mut core, Action::Open);
    assert!(fx.open.is_empty(), "no path of an archive goes to Windows");
    let job = served.serve(&mut core, &fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Projets\docs.zip\2024"));
    assert_eq!(place(&core), zip_at("2024"));
    // the listing says where it is, then its entries come
    let mut told = zip_at("2024");
    if let Place::Archive(a) = &mut told {
        a.kind = "zip".into();
    }
    core.on_place(job.tab, job.generation, told);
    Feed::new(job).batch(
        &mut core,
        vec![dir("scans"), file("facture.pdf", 42), file("z.txt", 1)],
        true,
    );
    assert_eq!(under_cursor(&core), "facture.pdf");
    assert!(core.in_archives());
    // Backspace comes back to the results, the cursor on the result
    let fx = act(&mut core, Action::Parent);
    assert!(served.serve(&mut core, &fx).is_empty());
    assert!(tab_view(&core).results.is_some());
    assert_eq!(under_cursor(&core), "facture.pdf");
    // a folder of the archive: Enter goes into it
    on(&mut core, "scans");
    let fx = act(&mut core, Action::Open);
    let job = served.serve(&mut core, &fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Projets\docs.zip\2024\scans"));
    assert_eq!(place(&core), zip_at("2024/scans"));
}

#[test]
fn ctrl_pgup_and_ctrl_arrows_on_a_result_in_an_archive() {
    let (mut core, mut served, _) = zipped();
    on(&mut core, "scans");
    let fx = act(&mut core, Action::Parent);
    let job = served.serve(&mut core, &fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Projets\docs.zip\2024"));
    assert_eq!(place(&core), zip_at("2024"));
    Feed::new(job).batch(&mut core, vec![dir("scans"), file("facture.pdf", 42)], true);
    assert_eq!(under_cursor(&core), "scans");
    let fx = act(&mut core, Action::Parent);
    assert!(
        served.serve(&mut core, &fx).is_empty(),
        "back to the results"
    );
    // Ctrl →: the right pane
    on(&mut core, "facture.pdf");
    let fx = act(&mut core, Action::OpenRight);
    let job = served.serve(&mut core, &fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Projets\docs.zip\2024"));
    let right = core.panes[1].active;
    assert_eq!(core.tab(1, right).place, zip_at("2024"));
    Feed::new(job).batch(&mut core, vec![file("facture.pdf", 42)], true);
    let s = core.snapshot();
    assert_eq!(s.panes[1].tab.cursor_name.as_deref(), Some("facture.pdf"));
    assert!(s.panes[0].tab.results.is_some());
}

#[test]
fn file_keys_on_a_result_in_an_archive_act_as_in_an_archive() {
    use super::archive_tests::said;
    use crate::ops::Member;
    const READ_ONLY: &str = "Cette archive est en lecture seule.";
    let (mut core, _, _) = zipped();
    on(&mut core, "facture.pdf");
    let facture = Member {
        path: "2024/facture.pdf".into(),
        is_dir: false,
        size: 42,
    };
    // Ctrl Q, F3: read from the archive
    let fx = act(&mut core, Action::QuickView);
    let job = fx.preview.flatten().expect("a preview");
    assert_eq!(job.member, Some((PathBuf::from(ZIP), facture.clone())));
    act(&mut core, Action::QuickView);
    act(&mut core, Action::View);
    let viewer = core.snapshot().viewer.expect("the viewer");
    assert_eq!(viewer.open_label, crate::messages::EXTRACT_AND_OPEN);
    // its button: a temporary copy, opened
    let fx = act(&mut core, Action::ViewerOpen);
    assert!(fx.open.is_empty());
    assert!(
        matches!(&fx.ops[0].work, Work::OpenMember { member, archive }
            if *member == facture && archive == Path::new(ZIP)),
        "{:?}",
        fx.ops
    );
    act(&mut core, Action::ViewerClose);
    // F4: refused, as in an archive
    let fx = act(&mut core, Action::Edit);
    assert!(fx.edit.is_empty());
    assert_eq!(said(&core).as_deref(), Some(READ_ONLY));
    // F5: extracted
    let copy = super::ops_tests::copy_to(&mut core, r"E:\x");
    match &copy.work {
        Work::Extract {
            archive,
            members,
            base,
            ..
        } => {
            assert_eq!(archive, Path::new(ZIP));
            assert_eq!(members, std::slice::from_ref(&facture));
            assert_eq!(base, "2024");
        }
        other => panic!("{other:?}"),
    }
    // F6, F8, Shift F6, Ctrl C: refused with the archive's texts
    for action in [Action::MoveToOther, Action::Delete, Action::RenameInPlace] {
        let fx = act(&mut core, action);
        assert!(core.snapshot().dialog.is_none(), "{action:?}");
        assert!(fx.bin_checks.is_empty(), "{action:?}");
        assert!(tab_view(&core).rename.is_none(), "{action:?}");
        assert_eq!(said(&core).as_deref(), Some(READ_ONLY), "{action:?}");
    }
    act(&mut core, Action::ClipCopy);
    assert_eq!(
        said(&core).as_deref(),
        Some(crate::messages::COPY_OUT_INSTEAD)
    );
    // the menu: Hold's own, no path of the archive goes to the shell
    let fx = act(&mut core, Action::ContextMenu);
    assert!(matches!(fx.menus[0].target, MenuTarget::Own));
}

#[test]
fn a_selection_mixing_the_disk_and_an_archive_is_refused_as_in_an_archive() {
    use super::archive_tests::said;
    const READ_ONLY: &str = "Cette archive est en lecture seule.";
    let (mut core, _, _) = zipped();
    act(&mut core, Action::MarkAll);
    on(&mut core, "a.pdf");
    let fx = act(&mut core, Action::Delete);
    assert!(fx.bin_checks.is_empty());
    assert_eq!(said(&core).as_deref(), Some(READ_ONLY));
    act(&mut core, Action::MoveToOther);
    assert!(core.snapshot().dialog.is_none());
    // F5 takes nothing out of two places at once
    act(&mut core, Action::CopyToOther);
    assert!(core.snapshot().dialog.is_none());
    assert_eq!(said(&core).as_deref(), Some(text::ONE_ARCHIVE_AT_A_TIME));
    // the disk alone still is the disk
    act(&mut core, Action::UnmarkAll);
    on(&mut core, "a.pdf");
    let fx = act(&mut core, Action::Delete);
    assert_eq!(fx.bin_checks[0].paths, [PathBuf::from(r"D:\Projets\a.pdf")]);
}

#[test]
fn ctrl_r_forgets_the_results_in_archives() {
    let (mut core, mut served, run) = zipped();
    let fx = act(&mut core, Action::Refresh);
    served.serve(&mut core, &fx);
    let run2 = fx.find[0].run;
    assert_ne!(run, run2);
    // a disk result of the new run under a name an archive's member had: the disk's
    arrive(
        &mut core,
        &mut served,
        run2,
        vec![found(r"D:\Projets\docs.zip\2024\facture.pdf", 1)],
    );
    on(&mut core, "facture.pdf");
    let fx = act(&mut core, Action::Edit);
    assert_eq!(
        fx.edit[0].path,
        Path::new(r"D:\Projets\docs.zip\2024\facture.pdf")
    );
}

#[test]
fn results_in_an_archive_renamed_follow_it() {
    let (mut core, mut served, _) = zipped();
    let tab = tab_view(&core).id;
    // (any operation's end says it: here a rename begun on a.pdf)
    on(&mut core, "a.pdf");
    act(&mut core, Action::RenameInPlace);
    let job = renamed(&mut core, tab, "b.pdf").ops.remove(0);
    let renamed = Outcome {
        done: vec![Done::Renamed {
            from: ZIP.into(),
            to: r"D:\Projets\vieux.zip".into(),
        }],
        ..Outcome::default()
    };
    let fx = core.on_op_done(job.id, renamed);
    served.serve(&mut core, &fx);
    on(&mut core, "facture.pdf");
    let fx = act(&mut core, Action::QuickView);
    let job = fx.preview.flatten().expect("a preview");
    let (archive, member) = job.member.expect("read from the archive");
    assert_eq!(archive, Path::new(r"D:\Projets\vieux.zip"));
    assert_eq!(member.path, "2024/facture.pdf");
}

#[test]
fn the_prompt_shows_the_folder_of_the_result_under_the_cursor() {
    let (mut core, _served, _) = four();
    on(&mut core, "b.pdf");
    assert_eq!(core.snapshot().prompt, r"D:\Projets\2024\client>");
    on(&mut core, "a.pdf");
    assert_eq!(core.snapshot().prompt, r"D:\Projets>");
    // a command runs there, not in the results' own path
    let fx = core.run_command("notepad a.pdf");
    assert_eq!(fx.commands[0].dir, Path::new(r"D:\Projets"));
}

#[test]
fn the_viewer_shows_the_result_s_name_and_folder() {
    let (mut core, _served, _) = four();
    on(&mut core, "b.pdf");
    act(&mut core, Action::QuickView);
    let preview = core.snapshot().preview.expect("the quick view");
    assert_eq!(preview.name, "b.pdf");
    assert_eq!(preview.folder, r"D:\Projets\2024\client");
}

#[test]
fn the_history_keeps_no_results_to_come_back_to() {
    let (mut core, mut served, _) = four();
    // in the results: the open place is named by the tab's title and the search in words
    let here = tab_view(&core).history;
    let now = here.iter().find(|h| h.step == 0).expect("the open place");
    assert_eq!(now.name, "Recherche : *.pdf");
    assert_eq!(now.path, results(&core).line);
    assert!(here.iter().all(|h| !h.path.starts_with('<')));
    // a result's folder: the results are no place of the history any more
    on(&mut core, "b.pdf");
    let fx = act(&mut core, Action::Parent);
    let job = served.serve(&mut core, &fx).remove(0);
    Feed::new(job).batch(&mut core, vec![file("b.pdf", 30)], true);
    let history = tab_view(&core).history;
    assert!(
        history
            .iter()
            .all(|h| results_id(Path::new(&h.path)).is_none()),
        "{history:?}"
    );
    // Alt ← goes to the folder before the search
    let fx = act(&mut core, Action::Back);
    assert_eq!(fx.list[0].dir, Path::new(r"D:\Projets"));
}

#[test]
fn the_other_pane_s_results_propose_the_folder_before_the_search() {
    let (mut core, mut served, _) = four();
    // the results in the left pane, the keyboard in the right one, on `E:\x`
    act(&mut core, Action::TwoPanes);
    act(&mut core, Action::OtherPane);
    let s = core.snapshot();
    assert_eq!(s.active_pane, 1);
    assert!(s.panes[0].tab.results.is_some(), "the results on the left");
    let fx = core.navigate(s.panes[1].tab.id, r"E:\x");
    let job = served.serve(&mut core, &fx).remove(0);
    Feed::new(job).batch(&mut core, vec![file("a.txt", 1), file("b.zip", 2)], true);
    on(&mut core, "a.txt");
    let folder = |core: &Core| {
        core.snapshot()
            .dialog
            .expect("a window")
            .field
            .unwrap()
            .value
    };
    // F5, F6: the folder the results tab was on before the search
    for action in [Action::CopyToOther, Action::MoveToOther] {
        act(&mut core, action);
        assert_eq!(folder(&core), r"D:\Projets\", "{action:?}");
        core.dialog_cancel(core.dialog_shown());
    }
    // Alt F5: the new archive there
    act(&mut core, Action::Compress);
    let value = folder(&core);
    assert!(value.starts_with(r"D:\Projets\a."), "{value}");
    core.dialog_cancel(core.dialog_shown());
    // Alt F9: extracted there
    on(&mut core, "b.zip");
    act(&mut core, Action::Unpack);
    assert_eq!(folder(&core), r"D:\Projets\");
    core.dialog_cancel(core.dialog_shown());
}

#[test]
fn f5_on_results_of_two_archives_is_refused_with_its_text() {
    use super::archive_tests::said;
    let (mut core, mut served, run) = zipped();
    let tab = tab_view(&core).id;
    // `x.pdf` in another archive
    let (_, inner, entry) = in_zip("x.pdf", Some(7));
    let fx = core.on_found_members(
        tab,
        run,
        vec![(r"D:\Projets\autre.zip".into(), inner, entry)],
    );
    served.serve(&mut core, &fx);
    // (the disk's `a.pdf` left out: two archives alone)
    act(&mut core, Action::MarkAll);
    on(&mut core, "a.pdf");
    act(&mut core, Action::Mark);
    act(&mut core, Action::CopyToOther);
    assert!(core.snapshot().dialog.is_none());
    assert_eq!(said(&core).as_deref(), Some(text::ONE_ARCHIVE_AT_A_TIME));
    assert_eq!(
        text::ONE_ARCHIVE_AT_A_TIME,
        "Copiez les résultats d'une archive à la fois."
    );
}

#[test]
fn back_from_a_hit_s_folder_the_results_keep_the_folder_before_the_search() {
    let (mut core, mut served, _) = four();
    // to the result's folder, and back with Backspace
    on(&mut core, "b.pdf");
    let fx = act(&mut core, Action::Parent);
    let job = served.serve(&mut core, &fx).remove(0);
    Feed::new(job).batch(&mut core, vec![file("b.pdf", 30)], true);
    let fx = act(&mut core, Action::Parent);
    served.serve(&mut core, &fx);
    assert!(tab_view(&core).results.is_some());
    // the session keeps the folder before the search, not the result's
    let tabs = &core.settings().session.panes[0].tabs;
    assert_eq!(tabs[1].path, r"D:\Projets");
    // and F5 from the other pane proposes it
    act(&mut core, Action::TwoPanes);
    act(&mut core, Action::OtherPane);
    let s = core.snapshot();
    let fx = core.navigate(s.panes[1].tab.id, r"E:\x");
    let job = served.serve(&mut core, &fx).remove(0);
    Feed::new(job).batch(&mut core, vec![file("a.txt", 1)], true);
    on(&mut core, "a.txt");
    act(&mut core, Action::CopyToOther);
    let value = core
        .snapshot()
        .dialog
        .expect("a window")
        .field
        .unwrap()
        .value;
    assert_eq!(value, r"D:\Projets\");
}

#[test]
fn f5_on_results_of_two_folders_of_one_archive_is_refused_with_its_text() {
    use super::archive_tests::said;
    let (mut core, mut served, run) = zipped();
    let tab = tab_view(&core).id;
    // `x.jpg` in another folder of the same archive
    let fx = core.on_found_members(tab, run, vec![in_zip("photos/x.jpg", Some(7))]);
    served.serve(&mut core, &fx);
    on(&mut core, "facture.pdf");
    act(&mut core, Action::Mark);
    on(&mut core, "x.jpg");
    act(&mut core, Action::Mark);
    act(&mut core, Action::CopyToOther);
    assert!(core.snapshot().dialog.is_none());
    assert_eq!(
        said(&core).as_deref(),
        Some("Copiez les résultats d'un dossier de l'archive à la fois.")
    );
}

#[test]
fn the_menu_on_a_result_in_an_archive_acts_as_in_an_archive() {
    use super::clip::MenuChoice;
    use crate::ctxmenu::HoldAction;
    let (mut core, _, _) = zipped();
    on(&mut core, "facture.pdf");
    let fx = act(&mut core, Action::ContextMenu);
    assert_eq!(fx.menus.len(), 1, "one menu");
    let menu = fx.menus[0].menu;
    // « Voir »: the viewer, read from the archive
    core.on_menu(menu, MenuChoice::Hold(HoldAction::View));
    assert!(core.snapshot().viewer.is_some(), "the viewer");
}

#[test]
fn while_alt_f7_s_window_is_open_the_pane_s_keys_do_nothing() {
    let (mut core, _, _) = four();
    on(&mut core, "b.pdf");
    core.advanced_open(false);
    // F8 under the veil: no deleting window over the pane
    let fx = act(&mut core, Action::Delete);
    assert!(fx.is_empty(), "{fx:?}");
    let s = core.snapshot();
    assert!(s.dialog.is_none());
    assert!(s.advanced.is_some(), "the window stays");
    // closed, the keys act again
    core.advanced_cancel();
    act(&mut core, Action::Delete);
    assert!(core.snapshot().dialog.is_some());
}

#[test]
fn a_search_is_sent_with_the_local_time_zone_for_its_last_days_and_months() {
    let mut core = listed(r"D:\Projets", vec![]);
    core.env.tz = Arc::new(crate::format::FixedOffset(3600));
    let fx = core.advanced_start(rule("*.pdf"));
    assert_eq!(fx.find[0].tz.offset_seconds(0), 3600);
    let fx = act(&mut core, Action::Refresh);
    assert_eq!(fx.find[0].tz.offset_seconds(0), 3600);
}

#[test]
fn the_last_zero_days_keeps_the_window_with_the_line_under_modified() {
    use crate::search::{DateRule, Unit};
    let mut core = listed(r"D:\Projets", vec![]);
    act(&mut core, Action::AdvancedSearch);
    let mut bad = rule("x");
    bad.modified = Some(DateRule::Last {
        count: 0,
        unit: Unit::Days,
    });
    let fx = core.advanced_start(bad);
    assert!(fx.find.is_empty());
    let w = core.snapshot().advanced.expect("still open");
    assert_eq!(
        w.date_error.as_deref(),
        Some("Nombre invalide : écrivez un nombre de jours ou de mois.")
    );
    assert_eq!(w.place_error, None);
    // written right, the search starts and the window closes
    let fx = core.advanced_start(rule("x"));
    assert_eq!(fx.find.len(), 1);
    assert!(core.snapshot().advanced.is_none());
}

#[test]
fn the_texts_of_a_size_or_a_date_badly_written_are_the_spec_s() {
    assert_eq!(
        text::SIZE_INVALID,
        "Taille invalide : écrivez un nombre, par exemple 1,5."
    );
    assert_eq!(text::DATE_INVALID, "Date invalide : choisissez une date.");
    assert_eq!(
        text::COUNT_INVALID,
        "Nombre invalide : écrivez un nombre de jours ou de mois."
    );
}

/// The rename field of `tab` committed with `name`, its result's folder holding no such name:
/// what the rename starts.
fn renamed(core: &mut Core, tab: TabId, name: &str) -> Effects {
    let mut fx = core.rename_commit(tab, name, false);
    let job = fx.rename_checks.pop().expect("the name looked for");
    fx.merge(core.on_rename_check(job.tab, job.check, None));
    fx
}

#[test]
fn a_result_renamed_to_a_name_taken_in_its_folder_is_refused_in_the_field() {
    let (mut core, _, _) = four();
    let tab = tab_view(&core).id;
    on(&mut core, "b.pdf");
    act(&mut core, Action::RenameInPlace);
    // (its folder is not listed: the name is looked for there, the field open meanwhile)
    let fx = core.rename_commit(tab, "c.pdf", false);
    assert!(fx.ops.is_empty(), "no rename yet");
    assert_eq!(fx.rename_checks.len(), 1);
    let job = &fx.rename_checks[0];
    assert_eq!(job.tab, tab);
    assert_eq!(job.to, Path::new(r"D:\Projets\2024\client\c.pdf"));
    let field = tab_view(&core).rename.expect("still open");
    assert_eq!(field.refusal, None);
    // taken: the refusal in the field, which stays open
    let fx = core.on_rename_check(tab, job.check, Some("c.pdf".into()));
    assert!(fx.ops.is_empty());
    let field = tab_view(&core).rename.expect("still open");
    let exists = crate::ops::names::NameRefusal::Exists("c.pdf".into()).text();
    assert_eq!(exists, "« c.pdf » existe déjà ici.");
    assert_eq!(field.refusal.as_deref(), Some(exists.as_str()));
    assert_eq!(field.value, "b.pdf");
    // free: the rename starts as in a folder, the field closes
    let fx = core.rename_commit(tab, "d.pdf", false);
    let job = fx.rename_checks[0].clone();
    let fx = core.on_rename_check(tab, job.check, None);
    match &fx.ops[..] {
        [op] => assert_eq!(
            op.work,
            Work::Rename {
                from: r"D:\Projets\2024\client\b.pdf".into(),
                to: r"D:\Projets\2024\client\d.pdf".into(),
            }
        ),
        other => panic!("{other:?}"),
    }
    assert!(tab_view(&core).rename.is_none(), "closed");
    // the same answer again: late
    assert!(core.on_rename_check(tab, job.check, None).is_empty());
}

#[test]
fn a_result_renamed_with_tab_goes_on_to_the_next_row_once_its_name_is_free() {
    let (mut core, _, _) = four();
    let tab = tab_view(&core).id;
    on(&mut core, "b.pdf");
    act(&mut core, Action::RenameInPlace);
    let job = core
        .rename_commit(tab, "e.pdf", true)
        .rename_checks
        .remove(0);
    assert_eq!(tab_view(&core).rename.expect("open").value, "b.pdf");
    let fx = core.on_rename_check(tab, job.check, None);
    assert_eq!(fx.ops.len(), 1);
    assert_eq!(tab_view(&core).rename.expect("the next row").value, "c.pdf");
}

#[test]
fn a_late_answer_about_a_rename_name_does_nothing() {
    let (mut core, _, _) = four();
    let tab = tab_view(&core).id;
    on(&mut core, "b.pdf");
    // Escape: the field closed, its answer late
    act(&mut core, Action::RenameInPlace);
    let job = core
        .rename_commit(tab, "c.pdf", false)
        .rename_checks
        .remove(0);
    core.rename_cancel(tab);
    assert!(core.on_rename_check(tab, job.check, None).is_empty());
    assert!(tab_view(&core).rename.is_none());
    // a second commit: the first answer is late, the second counts
    act(&mut core, Action::RenameInPlace);
    let first = core
        .rename_commit(tab, "c.pdf", false)
        .rename_checks
        .remove(0);
    let second = core
        .rename_commit(tab, "d.pdf", false)
        .rename_checks
        .remove(0);
    assert_ne!(first.check, second.check);
    assert!(core.on_rename_check(tab, first.check, None).is_empty());
    assert!(
        core.on_rename_check(tab, first.check, Some("c.pdf".into()))
            .is_empty()
    );
    let field = tab_view(&core).rename.expect("still open");
    assert_eq!(field.refusal, None);
    // a name refused at once: the look under way is late too
    assert!(
        core.rename_commit(tab, "d:e", false)
            .rename_checks
            .is_empty()
    );
    assert!(core.on_rename_check(tab, second.check, None).is_empty());
    assert!(tab_view(&core).rename.expect("open").refusal.is_some());
    // the field closed by another action: late
    let third = core
        .rename_commit(tab, "d.pdf", false)
        .rename_checks
        .remove(0);
    act(&mut core, Action::Down);
    assert!(core.on_rename_check(tab, third.check, None).is_empty());
}

#[test]
fn a_result_renamed_in_its_case_only_is_not_refused() {
    let (mut core, _, _) = four();
    let tab = tab_view(&core).id;
    on(&mut core, "b.pdf");
    act(&mut core, Action::RenameInPlace);
    // (the same file for Windows: nothing to look for)
    let fx = core.rename_commit(tab, "B.pdf", false);
    assert!(fx.rename_checks.is_empty());
    assert_eq!(
        fx.ops[0].work,
        Work::Rename {
            from: r"D:\Projets\2024\client\b.pdf".into(),
            to: r"D:\Projets\2024\client\B.pdf".into(),
        }
    );
    assert!(tab_view(&core).rename.is_none());
}

/// Two README.md in two folders and a third result, both README.md marked and
/// deleted for good with Shift Delete (F8 says what it binned, path by path).
fn two_readmes_deleted(core: &mut Core, served: &mut Served, run: u64) -> OpJob {
    arrive(
        core,
        served,
        run,
        vec![
            found(r"D:\Projets\a\README.md", 1),
            found(r"D:\Projets\b\README.md", 2),
            found(r"D:\Projets\c.pdf", 3),
        ],
    );
    for row in 0..2 {
        let v = tab_view(core);
        let at = core
            .rows(v.id, v.generation, 0, 100)
            .unwrap()
            .folders
            .unwrap()
            .iter()
            .position(|f| f[1].ends_with(["a", "b"][row]))
            .expect("a README.md row");
        core.cursor_to(v.id, v.generation, at as u32);
        act(core, Action::Mark);
    }
    act(core, Action::DeletePermanent);
    let fx = core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown());
    let job = fx.ops.into_iter().next().expect("the deletion");
    let Work::Delete { sources, .. } = &job.work else {
        panic!("a deletion");
    };
    assert_eq!(sources.len(), 2);
    job
}

#[test]
fn a_deletion_partly_done_takes_away_only_the_results_the_disk_no_longer_has() {
    let (mut core, mut served, run) = started();
    let tab = tab_view(&core).id;
    let job = two_readmes_deleted(&mut core, &mut served, run);
    // one README.md failed: its name alone does not say which; the disk is asked
    let failed = Outcome {
        failed: vec![crate::ops::Failure {
            name: "README.md".into(),
            message: "Accès refusé.".into(),
            check: None,
        }],
        ..Outcome::default()
    };
    let fx = core.on_op_done(job.id, failed);
    served.serve(&mut core, &fx);
    assert_eq!(names(&core).len(), 3);
    assert!(fx.result_facts.is_empty());
    assert_eq!(fx.result_checks.len(), 1);
    let ask = &fx.result_checks[0];
    assert_eq!(ask.tab, tab);
    let mut paths = ask.paths.clone();
    paths.sort();
    assert_eq!(
        paths,
        [
            PathBuf::from(r"D:\Projets\a\README.md"),
            PathBuf::from(r"D:\Projets\b\README.md")
        ]
    );
    // a late answer (another run) does nothing
    let late = core.on_results_gone(tab, ask.run + 1, vec![ask.paths[0].clone()]);
    assert!(late.is_empty());
    // a's went (the disk said so, in its own case), b's stayed or could not be told
    let fx = core.on_results_gone(tab, ask.run, vec![PathBuf::from(r"d:\projets\A\readme.md")]);
    served.serve(&mut core, &fx);
    let left: Vec<String> = folders(&core).iter().map(|f| f.join("|")).collect();
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.iter().any(|f| f.contains(r"\b")), "{left:?}");
    assert!(!left.iter().any(|f| f.ends_with(r"\a")), "{left:?}");
}

#[test]
fn a_deletion_cancelled_asks_the_disk_one_done_whole_takes_all_its_results() {
    let (mut core, mut served, run) = started();
    let job = two_readmes_deleted(&mut core, &mut served, run);
    let fx = core.on_op_done(
        job.id,
        Outcome {
            cancelled: true,
            ..Outcome::default()
        },
    );
    assert_eq!(fx.result_checks.len(), 1);
    assert_eq!(fx.result_checks[0].paths.len(), 2);
    // the disk could tell of neither (too slow): both stay
    served.serve(&mut core, &fx);
    let fx = core.on_results_gone(tab_view(&core).id, run, vec![]);
    assert!(fx.is_empty());
    assert_eq!(names(&core).len(), 3);
    // done whole: both leave at once, nothing to ask
    let (mut core, mut served, run) = started();
    let job = two_readmes_deleted(&mut core, &mut served, run);
    let fx = core.on_op_done(job.id, Outcome::default());
    assert!(fx.result_checks.is_empty());
    served.serve(&mut core, &fx);
    assert_eq!(names(&core), ["c.pdf"]);
}

#[test]
fn a_deletion_cancelled_asks_about_an_archive_not_its_members() {
    let (mut core, mut served, run) = zipped();
    let tab = tab_view(&core).id;
    let mut fx = Effects::default();
    let delete = Work::Delete {
        sources: vec![crate::ops::Source::new(Path::new(r"D:\"), "Projets", true)],
        seen: Vec::new(),
    };
    let cancelled = Outcome {
        cancelled: true,
        ..Outcome::default()
    };
    core.results_follow(&delete, &cancelled, &mut fx);
    // the archive once for its two members, never a member's path the disk cannot tell about
    let mut paths = fx.result_checks[0].paths.clone();
    paths.sort();
    assert_eq!(
        paths,
        [PathBuf::from(r"D:\Projets\a.pdf"), PathBuf::from(ZIP)]
    );
    assert_eq!(names(&core).len(), 3);
    // the archive gone, its members leave with it; a.pdf stays
    let fx = core.on_results_gone(tab, run, vec![PathBuf::from(ZIP)]);
    served.serve(&mut core, &fx);
    assert_eq!(names(&core), ["a.pdf"]);
}

#[test]
fn f2_on_a_result_in_an_archive_is_refused_even_with_files_of_the_disk_marked() {
    let (mut core, _, _) = zipped();
    on(&mut core, "a.pdf");
    act(&mut core, Action::Mark);
    on(&mut core, "facture.pdf");
    super::ops_tests::f2(&mut core);
    assert!(tab_view(&core).rename.is_none());
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        crate::messages::sentence(crate::messages::ARCHIVE_READ_ONLY).text()
    );
}
