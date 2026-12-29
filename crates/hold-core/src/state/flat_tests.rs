//! The flat view (Ctrl B; spec `2026-12-26-hold-vue-a-plat-design.md`, plan PR 2). Its rows are
//! handed to the state as a search's are ([`Core::on_found`]); their reading is PR 3's.

use std::path::{Path, PathBuf};

use super::archive_tests::{act, inside};
use super::flat::{NO_NEW_FILE, NO_NEW_FOLDER, NOT_ON_DISK, holder_in};
use super::results_tests::{Served, arrive, folders, found, on, results_open};
use super::tests::{Feed, dir, file, listed, tab_view, under_cursor};
use super::*;
use crate::archive::results_id;
use crate::ctxmenu::{HoldAction, MenuFor, extras_for};
use crate::keymap::Action;

/// The run whose rows the active tab's flat view takes.
fn run_of(core: &Core) -> u64 {
    let (p, t) = core.active();
    core.tab(p, t).results.as_ref().expect("rows").run
}

/// `D:\Projets`, listed, then flat with three files of its own and of its subfolders.
fn flat() -> (Core, Served) {
    let mut core = listed(
        r"D:\Projets",
        vec![dir("2023"), dir("2024"), file("a.pdf", 10)],
    );
    let mut served = Served::default();
    let fx = act(&mut core, Action::FlatView);
    assert!(served.serve(&mut core, &fx).is_empty(), "no folder listed");
    let run = run_of(&core);
    // its rows read by the walk of Alt F7, as a flat view (decision 10): the folder's files,
    // its subfolders' too, hidden ones as Ctrl H says
    let [job] = &fx.find[..] else {
        panic!("one reading: {:?}", fx.find)
    };
    assert!(job.flat && job.run == run);
    assert_eq!(
        job.rule.places,
        crate::search::Places::Folders(vec![PathBuf::from(r"D:\Projets")])
    );
    assert!(job.rule.subfolders && !job.rule.folders);
    arrive(
        &mut core,
        &mut served,
        run,
        vec![
            found(r"D:\Projets\2024\client\b.pdf", 30),
            found(r"D:\Projets\a.pdf", 10),
            found(r"D:\Projets\2023\c.pdf", 20),
        ],
    );
    (core, served)
}

/// The folder listed back, as it was before the flat view.
fn feed_back(core: &mut Core, served: &mut Served, fx: &Effects) {
    let job = served.serve(core, fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Projets"));
    Feed::new(job).batch(
        core,
        vec![dir("2023"), dir("2024"), file("a.pdf", 10)],
        true,
    );
}

#[test]
fn ctrl_b_shows_the_folder_flat_in_its_own_tab() {
    let (core, _) = flat();
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 1, "no tab of its own");
    assert_eq!(s.panes[0].tabs[0].title, "Projets");
    let v = tab_view(&core);
    assert_eq!(
        v.flat.as_ref().map(|f| f.root.as_str()),
        Some(r"D:\Projets")
    );
    assert_eq!(v.path, r"D:\Projets", "the path line keeps the folder");
    assert!(v.results.is_none(), "not a search's results");
    let mut shown = super::tests::names(&core);
    shown.sort();
    assert_eq!(shown, ["a.pdf", "b.pdf", "c.pdf"]);
    // the « Dossier » column, under the folder it started from
    let mut cols: Vec<String> = folders(&core).into_iter().map(|[a, _]| a).collect();
    cols.sort();
    assert_eq!(cols, ["", r"2023", r"2024\client"]);
    // the session keeps the folder, never the flat view
    assert_eq!(core.settings().session.panes[0].tabs[0].path, r"D:\Projets");
}

#[test]
fn ctrl_b_again_comes_back_on_the_entry_that_holds_the_file() {
    let (mut core, mut served) = flat();
    on(&mut core, "b.pdf");
    let fx = act(&mut core, Action::FlatView);
    assert!(
        fx.results.iter().any(|s| s.entries.is_none()),
        "its rows are forgotten"
    );
    feed_back(&mut core, &mut served, &fx);
    assert_eq!(under_cursor(&core), "2024", "the subfolder it is under");
    let v = tab_view(&core);
    assert!(v.flat.is_none() && v.results.is_none());
    // the history keeps no flat view to come back to
    let (p, t) = core.active();
    let h = &core.tab(p, t).history;
    assert!(
        h.back_entries()
            .chain(h.forward_entries())
            .all(|at| results_id(at).is_none())
    );
    // Backspace too, on a file of the folder itself: the file
    let fx = act(&mut core, Action::FlatView);
    served.serve(&mut core, &fx);
    let run = run_of(&core);
    arrive(
        &mut core,
        &mut served,
        run,
        vec![found(r"D:\Projets\a.pdf", 10)],
    );
    on(&mut core, "a.pdf");
    let fx = act(&mut core, Action::Parent);
    feed_back(&mut core, &mut served, &fx);
    assert_eq!(under_cursor(&core), "a.pdf");
    assert!(tab_view(&core).flat.is_none());
}

#[test]
fn ctrl_b_in_a_locked_tab_stays_in_it() {
    let (mut core, mut served) = flat();
    // (locked once flat: Ctrl D works anywhere)
    act(&mut core, Action::TabLock);
    let fx = act(&mut core, Action::FlatView);
    feed_back(&mut core, &mut served, &fx);
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 1, "no tab opened to leave it");
    assert!(s.panes[0].tabs[0].locked);
    assert!(tab_view(&core).flat.is_none());
}

#[test]
fn ctrl_b_is_refused_where_no_folder_of_the_disk_is_shown() {
    // in a results tab
    let mut core = results_open();
    act(&mut core, Action::FlatView);
    assert_eq!(tab_view(&core).alert.unwrap().text(), NOT_ON_DISK);
    assert!(tab_view(&core).flat.is_none());
    // in an archive
    let mut core = listed(r"D:\a.zip", vec![file("x.txt", 1)]);
    let (p, t) = core.active();
    core.tab_mut(p, t).place = inside(r"D:\a.zip", "");
    let fx = act(&mut core, Action::FlatView);
    assert!(fx.list.is_empty() && fx.results.is_empty());
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "La vue à plat marche dans un dossier du disque."
    );
}

#[test]
fn f7_and_shift_f4_are_refused_with_their_text() {
    let (mut core, _) = flat();
    let fx = act(&mut core, Action::NewFolder);
    assert!(core.snapshot().dialog.is_none() && fx.ops.is_empty());
    assert_eq!(tab_view(&core).alert.unwrap().text(), NO_NEW_FOLDER);
    act(&mut core, Action::NewFile);
    assert!(core.snapshot().dialog.is_none());
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "Pas de nouveau fichier dans une vue à plat."
    );
    assert_eq!(NO_NEW_FILE, "Pas de nouveau fichier dans une vue à plat.");
    // Alt F7 opens for the folder, not filled with the flat view
    act(&mut core, Action::AdvancedSearch);
    let w = core.snapshot().advanced.unwrap();
    assert!(!w.filled);
}

#[test]
fn ctrl_left_leaves_for_the_file_s_folder_ctrl_right_opens_it_beside() {
    let (mut core, mut served) = flat();
    // Ctrl →, from the left pane: the right pane goes there, the flat view stays
    on(&mut core, "c.pdf");
    let fx = act(&mut core, Action::OpenRight);
    let job = served.serve(&mut core, &fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Projets\2023"));
    Feed::new(job).batch(&mut core, vec![file("c.pdf", 20)], true);
    let s = core.snapshot();
    assert_eq!(s.active_pane, 0);
    assert!(s.panes[0].tab.flat.is_some());
    assert_eq!(s.panes[1].tab.cursor_name.as_deref(), Some("c.pdf"));
    // Ctrl ←, from the left pane: the tab itself leaves its flat view
    on(&mut core, "b.pdf");
    let fx = act(&mut core, Action::OpenLeft);
    assert!(fx.results.iter().any(|s| s.entries.is_none()));
    let job = served.serve(&mut core, &fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Projets\2024\client"));
    Feed::new(job).batch(&mut core, vec![file("b.pdf", 30)], true);
    assert_eq!(under_cursor(&core), "b.pdf");
    assert!(tab_view(&core).flat.is_none());
    // and Backspace there is the parent, not the flat view again
    let fx = act(&mut core, Action::Parent);
    assert_eq!(fx.list[0].dir, Path::new(r"D:\Projets\2024"));
}

/// The gray line, as it reads.
fn line(f: &crate::snapshot::FlatTab) -> String {
    let skipped = f
        .skipped
        .as_ref()
        .map_or(String::new(), |s| format!(" · {s}"));
    let sep = if f.reading { " " } else { " · " };
    format!("{}{sep}{}{skipped} · {}", f.title, f.status, f.hint)
}

fn flat_view(core: &Core) -> crate::snapshot::FlatTab {
    tab_view(core).flat.expect("a flat view")
}

fn progress(dirs: u64) -> FindProgress {
    FindProgress {
        dirs,
        at: PathBuf::from(r"D:\Projets\2024"),
        ..FindProgress::default()
    }
}

fn done(dirs: u64, unreadable: Vec<(PathBuf, Unreadable)>) -> FindEnd {
    FindEnd {
        dirs,
        unreadable,
        ..FindEnd::default()
    }
}

#[test]
fn the_gray_line_counts_files_and_folders_while_reading() {
    let (mut core, _) = flat();
    let tab = tab_view(&core).id;
    let run = run_of(&core);
    assert!(core.on_find_progress(tab, run, progress(2)));
    let f = flat_view(&core);
    assert!(f.reading);
    assert_eq!(
        line(&f),
        "Lecture… 3 fichiers dans 2 dossiers · Échap arrête"
    );
    assert!(f.skipped.is_none() && f.empty.is_none());
}

#[test]
fn the_gray_line_once_read_with_marks_and_folders_skipped() {
    let (mut core, _) = flat();
    let tab = tab_view(&core).id;
    let run = run_of(&core);
    let refused = PathBuf::from(r"D:\Projets\privé");
    assert!(core.on_find_done(
        tab,
        run,
        done(3, vec![(refused.clone(), Unreadable::Refused)])
    ));
    let f = flat_view(&core);
    assert!(!f.reading);
    assert_eq!(
        line(&f),
        "Vue à plat · 3 fichiers dans 3 dossiers · 1 dossier illisible, sauté · Ctrl B ou Retour arrière pour revenir"
    );
    assert_eq!(f.skipped.as_deref(), Some("1 dossier illisible, sauté"));
    assert_eq!(
        f.skipped_folders,
        vec![crate::snapshot::SkippedFolder {
            path: refused.to_string_lossy().into_owned(),
            reason: "accès refusé".into(),
        }]
    );
    on(&mut core, "a.pdf");
    act(&mut core, Action::Mark);
    assert_eq!(
        line(&flat_view(&core)),
        "Vue à plat · 3 fichiers dans 3 dossiers · 1 marqué · 1 dossier illisible, sauté · Ctrl B ou Retour arrière pour revenir"
    );
    // the plural
    let two = done(
        1,
        vec![
            (refused, Unreadable::Refused),
            (PathBuf::from(r"D:\Projets\nuage"), Unreadable::OnlineOnly),
        ],
    );
    let (mut core, _) = flat();
    let (tab, run) = (tab_view(&core).id, run_of(&core));
    core.on_find_done(tab, run, two);
    let f = flat_view(&core);
    assert_eq!(f.skipped.as_deref(), Some("2 dossiers illisibles, sautés"));
    assert_eq!(f.skipped_folders[1].reason, "en ligne seulement");
    assert!(line(&f).starts_with("Vue à plat · 3 fichiers dans 1 dossier · "));
}

#[test]
fn escape_stops_the_reading_and_keeps_what_was_read() {
    let (mut core, _) = flat();
    let fx = act(&mut core, Action::SearchStop);
    assert_eq!(fx.find_stop, vec![tab_view(&core).id]);
    let f = flat_view(&core);
    assert!(!f.reading);
    assert_eq!(
        line(&f),
        "Vue à plat arrêtée · 3 fichiers lus, la suite n'est pas listée · Ctrl B deux fois relance"
    );
    assert_eq!(tab_view(&core).row_count, 3);
}

#[test]
fn a_folder_without_files_says_so() {
    let skipping = |dirs: u64, skipped: usize| {
        let mut core = listed(r"D:\Vide", vec![dir("a")]);
        let mut served = Served::default();
        let fx = act(&mut core, Action::FlatView);
        served.serve(&mut core, &fx);
        let (tab, run) = (tab_view(&core).id, run_of(&core));
        let unreadable = (0..skipped)
            .map(|i| {
                (
                    PathBuf::from(format!(r"D:\Vide\refusé {i}")),
                    Unreadable::Refused,
                )
            })
            .collect();
        core.on_find_done(tab, run, done(dirs, unreadable));
        flat_view(&core)
    };
    let empty = |dirs: u64| skipping(dirs, 0);
    let f = empty(4);
    assert_eq!(
        line(&f),
        "Vue à plat · aucun fichier · Ctrl B ou Retour arrière pour revenir"
    );
    let e = f.empty.expect("the empty state");
    assert_eq!(e.title, "Aucun fichier");
    assert_eq!(
        e.text,
        "« Vide » et ses 3 sous-dossiers ne contiennent aucun fichier."
    );
    assert_eq!(
        empty(2).empty.unwrap().text,
        "« Vide » et son sous-dossier ne contiennent aucun fichier."
    );
    assert_eq!(
        empty(1).empty.unwrap().text,
        "« Vide » ne contient aucun fichier."
    );
    // folders that could not be read are said (spec, decision 12); the sentence above stays
    assert_eq!(
        skipping(1, 1).empty.unwrap().text,
        "« Vide » ne contient aucun fichier. 1 dossier n'a pas pu être lu."
    );
    assert_eq!(
        skipping(2, 2).empty.unwrap().text,
        "« Vide » et son sous-dossier ne contiennent aucun fichier. 2 dossiers n'ont pas pu être lus."
    );
    // while it reads, no empty state yet
    let mut core = listed(r"D:\Vide", vec![dir("a")]);
    let mut served = Served::default();
    let fx = act(&mut core, Action::FlatView);
    served.serve(&mut core, &fx);
    let f = flat_view(&core);
    assert!(f.empty.is_none());
    assert_eq!(line(&f), "Lecture… 0 fichier dans 0 dossier · Échap arrête");
}

/// 300 000 files, in the walk's batches of 200, one every 10 ms on the test's clock (spec,
/// decision 10): listed again at most every 250 ms while they come, then once at the end;
/// every one listed, the cursor kept on its row, in a time this test prints and bounds.
#[test]
fn three_hundred_thousand_files_come_in_paced_without_the_cursor_moving() {
    const FILES: usize = 300_000;
    const BATCH: usize = 200;
    const EVERY_MS: u64 = 10;
    let mut core = listed(r"D:\Gros", vec![dir("a")]);
    let clock = super::ops_tests::clocked(&mut core);
    let mut served = Served::default();
    let fx = act(&mut core, Action::FlatView);
    served.serve(&mut core, &fx);
    let (tab, run) = (tab_view(&core).id, run_of(&core));
    let started = std::time::Instant::now();
    let (mut slowest, mut last) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
    let mut listings = 0;
    for b in 0..FILES / BATCH {
        super::ops_tests::advance(&clock, EVERY_MS);
        let batch = (0..BATCH)
            .map(|i| {
                let n = b * BATCH + i;
                found(&format!(r"D:\Gros\d{:03}\f{n:06}.txt", n % 997), 1)
            })
            .collect();
        let one = std::time::Instant::now();
        let fx = core.on_found(tab, run, batch);
        served.serve(&mut core, &fx);
        last = one.elapsed();
        slowest = slowest.max(last);
        listings += fx.results.len();
        if b == 0 {
            // the cursor put on a row: it stays on it as the others come
            on(&mut core, "f000150.txt");
        }
    }
    // the walk's progress, every 100 ms, lists what waits once the pace allows it
    let fx = core.find_catch_up(tab, run);
    assert!(fx.results.is_empty(), "not 250 ms since the last listing");
    core.on_find_done(tab, run, done(1, Vec::new()));
    let one = std::time::Instant::now();
    let fx = core.find_catch_up(tab, run);
    served.serve(&mut core, &fx);
    let end = one.elapsed();
    assert_eq!(fx.results.len(), 1, "the end lists what waited");
    let took = started.elapsed();
    println!(
        "300 000 files in {} batches: {took:?} in all, {listings} listings, {slowest:?} for \
         the slowest batch, {last:?} for the last, {end:?} for the end",
        FILES / BATCH
    );
    let v = tab_view(&core);
    assert_eq!(v.row_count as usize, FILES);
    assert_eq!(under_cursor(&core), "f000150.txt");
    // 15 s of reading on the test's clock: one listing per 250 ms at most
    let read_ms = (FILES / BATCH) as u64 * EVERY_MS;
    assert!(
        listings as u64 <= read_ms / 250 + 1,
        "{listings} listings in {read_ms} ms"
    );
    assert!(took.as_secs() < 60, "{took:?}");
}

/// Escape lists the rows held back by the pace, and the end does not list them twice.
#[test]
fn escape_lists_what_the_pace_held_back() {
    let mut core = listed(r"D:\Gros", vec![dir("a")]);
    let clock = super::ops_tests::clocked(&mut core);
    let mut served = Served::default();
    let fx = act(&mut core, Action::FlatView);
    served.serve(&mut core, &fx);
    let (tab, run) = (tab_view(&core).id, run_of(&core));
    arrive(
        &mut core,
        &mut served,
        run,
        vec![found(r"D:\Gros\a.txt", 1)],
    );
    super::ops_tests::advance(&clock, 100);
    let fx = core.on_found(tab, run, vec![found(r"D:\Gros\b.txt", 1)]);
    assert!(fx.results.is_empty(), "held back: 100 ms since the first");
    assert_eq!(tab_view(&core).row_count, 1);
    let fx = act(&mut core, Action::SearchStop);
    assert_eq!(fx.results.len(), 1, "Escape lists them");
    served.serve(&mut core, &fx);
    assert_eq!(tab_view(&core).row_count, 2);
    core.on_find_done(tab, run, done(1, Vec::new()));
    assert!(core.find_catch_up(tab, run).results.is_empty());
}

/// Leaving for a folder that cannot be listed: back on the folder the flat view started from,
/// not on its results (gone with it), Backspace and Ctrl B working from there.
#[test]
fn a_folder_that_fails_from_the_flat_view_comes_back_on_its_folder() {
    let (mut core, mut served) = flat();
    on(&mut core, "b.pdf");
    let id = tab_view(&core).id;
    let fx = core.navigate(id, r"D:\Absent");
    assert!(fx.results.iter().any(|s| s.entries.is_none()));
    let job = served.serve(&mut core, &fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Absent"));
    let fx = Feed::new(job).fail(&mut core, crate::listing::ListError::NotFound);
    feed_back(&mut core, &mut served, &fx);
    let v = tab_view(&core);
    assert_eq!(v.path, r"D:\Projets");
    assert!(v.flat.is_none() && v.results.is_none());
    assert_eq!(
        v.alert.unwrap().text(),
        r"Ce dossier n'existe plus : D:\Absent"
    );
    assert_eq!(core.snapshot().prompt, r"D:\Projets>");
    assert_eq!(
        under_cursor(&core),
        "2024",
        "the subfolder of the file it was on"
    );
    let (p, t) = core.active();
    let h = &core.tab(p, t).history;
    assert!(
        h.back_entries()
            .chain(h.forward_entries())
            .all(|at| results_id(at).is_none())
    );
    // Ctrl B reads it flat again
    let fx = act(&mut core, Action::FlatView);
    served.serve(&mut core, &fx);
    assert!(tab_view(&core).flat.is_some());
    // and Backspace, the flat view left, is the folder; Backspace there, its parent
    let fx = act(&mut core, Action::Parent);
    feed_back(&mut core, &mut served, &fx);
    let fx = act(&mut core, Action::Parent);
    assert_eq!(fx.list[0].dir, Path::new(r"D:\"));
}

#[test]
fn the_prompt_shows_the_file_s_folder() {
    let (mut core, _) = flat();
    on(&mut core, "c.pdf");
    assert_eq!(core.snapshot().prompt, r"D:\Projets\2023>");
    on(&mut core, "a.pdf");
    assert_eq!(core.snapshot().prompt, r"D:\Projets>");
    // with no file, the folder it started from
    let mut core = listed(r"D:\Vide", vec![dir("a")]);
    let mut served = Served::default();
    let fx = act(&mut core, Action::FlatView);
    served.serve(&mut core, &fx);
    assert_eq!(core.snapshot().prompt, r"D:\Vide>");
}

#[test]
fn go_to_the_file_s_folder_from_its_menu() {
    use super::clip::{MenuAt, MenuChoice};
    let (mut core, mut served) = flat();
    let v = tab_view(&core);
    let row = super::tests::names(&core)
        .iter()
        .position(|n| n == "c.pdf")
        .unwrap() as u32;
    let fx = core.context_menu(v.id, v.generation, MenuAt::Row(row), Some((10, 10)));
    let job = &fx.menus[0];
    assert_eq!(job.menu_for, MenuFor::FlatFile);
    let fx = core.on_menu(job.menu, MenuChoice::Hold(HoldAction::GoToFolder));
    let job = served.serve(&mut core, &fx).remove(0);
    assert_eq!(job.dir, Path::new(r"D:\Projets\2023"));
    Feed::new(job).batch(&mut core, vec![file("c.pdf", 20)], true);
    assert_eq!(under_cursor(&core), "c.pdf");
    assert!(tab_view(&core).flat.is_none());
    // a file's own menu has no such row
    let rows = extras_for(MenuFor::File);
    assert!(
        rows.iter()
            .all(|r| r.hold_action() != Some(HoldAction::GoToFolder))
    );
    let rows = extras_for(MenuFor::FlatFile);
    assert_eq!(rows[0].label, "Aller au dossier du fichier");
}

#[test]
fn the_entry_that_holds_a_file() {
    let root = PathBuf::from(r"D:\Projets");
    let holder = |hit: &str| holder_in(&root, Path::new(hit)).map(|s| s.to_string());
    assert_eq!(holder(r"D:\Projets\a.pdf").as_deref(), Some("a.pdf"));
    assert_eq!(
        holder(r"D:\Projets\2024\client\b.pdf").as_deref(),
        Some("2024")
    );
    assert_eq!(holder(r"d:\projets\2024\b.pdf").as_deref(), Some("2024"));
    assert_eq!(holder(r"E:\b.pdf"), None);
}

/// The view is real, and Ctrl M works in it (decision 9): the key does it, in both schemes.
#[test]
fn ctrl_b_shows_the_flat_view() {
    use crate::keymap::{KeyScheme, effective};
    assert!(Action::FlatView.is_coded());
    for scheme in [KeyScheme::Hold, KeyScheme::Explorer] {
        let (matched, _) = effective(scheme, &serde_json::json!([]));
        assert!(
            matched
                .iter()
                .any(|b| b.action == Action::FlatView && b.keys == "Ctrl+B")
        );
    }
}

/// The foot counts files alone, then the marks; hidden files read are neither counted nor said
/// while Ctrl H masks them.
#[test]
fn the_foot_and_the_counts_are_the_files_shown() {
    let (mut core, _) = flat();
    assert_eq!(tab_view(&core).summary, "3 fichiers");
    on(&mut core, "a.pdf");
    act(&mut core, Action::Mark);
    assert_eq!(tab_view(&core).summary, "3 fichiers · 1 marqué, 10\u{a0}o");

    let mut core = listed(r"D:\Vide", vec![dir("a")]);
    let mut served = Served::default();
    let fx = act(&mut core, Action::FlatView);
    served.serve(&mut core, &fx);
    let (tab, run) = (tab_view(&core).id, run_of(&core));
    let hidden = Entry::new(
        "caché.txt",
        crate::entry::EntryKind::File,
        1,
        0,
        crate::entry::attrs::HIDDEN,
    );
    let found = vec![(PathBuf::from(r"D:\Vide\a\caché.txt"), hidden)];
    arrive(&mut core, &mut served, run, found);
    assert!(core.on_find_done(tab, run, done(2, vec![])));
    assert!(flat_view(&core).empty.is_some(), "nothing to show");
    let fx = act(&mut core, Action::ToggleHidden);
    served.serve(&mut core, &fx);
    assert!(flat_view(&core).empty.is_none());
    assert_eq!(flat_view(&core).status, "1 fichier dans 2 dossiers");
}

/// `D:\Factures` flat: two files of one name, a third beside one of them, one of its own; the
/// first three marked.
fn invoices() -> Core {
    let mut core = listed(r"D:\Factures", vec![dir("2025"), dir("2026")]);
    let mut served = Served::default();
    let fx = act(&mut core, Action::FlatView);
    served.serve(&mut core, &fx);
    let run = run_of(&core);
    arrive(
        &mut core,
        &mut served,
        run,
        vec![
            found(r"D:\Factures\2025\Énergie\contrat.pdf", 10),
            found(r"D:\Factures\2026\Garanties\contrat.pdf", 20),
            found(r"D:\Factures\2026\Garanties\lave-linge.pdf", 30),
            found(r"D:\Factures\a.txt", 1),
        ],
    );
    core
}

fn mark_invoices(core: &mut Core) {
    act(core, Action::MarkAll);
    on(core, "a.txt");
    act(core, Action::Mark);
    assert_eq!(tab_view(core).marked, 3);
}

/// The work F5 or F6 starts toward `dest`, « Garder les sous-dossiers » as `keep`.
fn started(core: &mut Core, action: Action, dest: &str, keep: bool) -> crate::ops::Work {
    act(core, action);
    if keep {
        core.dialog_keep(core.dialog_shown(), true);
        assert!(core.snapshot().dialog.unwrap().flat.unwrap().keep);
    }
    let fx = core.dialog_submit(
        dest,
        crate::ops::OnConflict::Ask,
        false,
        core.dialog_shown(),
    );
    let fx = super::ops_tests::looked(core, fx);
    fx.ops.into_iter().next().expect("an operation").work
}

/// Where each source goes, in the order the engine carries them.
fn places(work: &crate::ops::Work) -> Vec<(String, String)> {
    let crate::ops::Work::Transfer {
        sources,
        dest,
        flat: Some(from),
        ..
    } = work
    else {
        panic!("{work:?}")
    };
    (from.parts(sources, dest).into_iter())
        .flat_map(|part| {
            let folder = part.folder;
            part.sources.into_iter().map(move |s| {
                assert!(!s.name.contains('\\'), "its name alone: {}", s.name);
                (folder.to_string_lossy().into_owned(), s.name)
            })
        })
        .collect()
}

#[test]
fn f5_from_a_flat_view_says_where_each_file_goes() {
    let mut core = invoices();
    mark_invoices(&mut core);
    act(&mut core, Action::CopyToOther);
    let d = core.snapshot().dialog.expect("the window");
    assert_eq!(
        (d.title.as_str(), d.text.as_str()),
        ("Copier 3 fichiers", "Vers")
    );
    let flat = d.flat.expect("from a flat view");
    assert!(!flat.keep, "unchecked at each opening");
    let mut files: Vec<(&str, &str)> = (flat.files.iter())
        .map(|f| (f.name.as_str(), f.folder.as_str()))
        .collect();
    files.sort_unstable();
    assert_eq!(
        files,
        [
            ("contrat.pdf", r"2025\Énergie"),
            ("contrat.pdf", r"2026\Garanties"),
            ("lave-linge.pdf", r"2026\Garanties"),
        ]
    );
    assert_eq!(
        flat.help,
        r"Recrée « 2025\Énergie », « 2026\Garanties »… dans le dossier de destination. Décoché, tous les fichiers vont au même endroit."
    );
    assert_eq!(
        flat.twins.as_deref(),
        Some(
            "Deux fichiers s'appellent « contrat.pdf » : la file des copies posera la question habituelle pour le second."
        )
    );
    assert_eq!(
        flat.undo,
        "Les copies passent par la file des copies ; Ctrl Z les défait."
    );
    assert_eq!(flat.more, None);
    // checked, then opened again: unchecked
    core.dialog_keep(d.shown, true);
    core.dialog_cancel(d.shown);
    act(&mut core, Action::MoveToOther);
    let d = core.snapshot().dialog.expect("the window");
    assert_eq!(d.title, "Déplacer 3 fichiers");
    assert!(!d.flat.unwrap().keep);
}

#[test]
fn a_usual_copy_has_no_subfolders_to_keep() {
    let mut core = listed(r"D:\x", vec![file("a.txt", 1)]);
    on(&mut core, "a.txt");
    act(&mut core, Action::CopyToOther);
    let d = core.snapshot().dialog.expect("the window");
    assert_eq!(d.title, "Copier");
    assert!(d.flat.is_none());
    core.dialog_keep(d.shown, true);
    assert!(core.snapshot().dialog.unwrap().flat.is_none());
}

#[test]
fn unchecked_every_file_goes_to_one_folder_checked_to_its_own() {
    let mut core = invoices();
    mark_invoices(&mut core);
    let work = started(&mut core, Action::CopyToOther, r"E:\x", false);
    let to = places(&work);
    assert!(to.iter().all(|(folder, _)| folder == r"E:\x"));
    assert_eq!(to[2].1, "contrat.pdf", "the second of the name comes last");
    assert_eq!(tab_view(&core).marked, 0, "the marks go");

    let mut core = invoices();
    mark_invoices(&mut core);
    let work = started(&mut core, Action::MoveToOther, r"E:\x", true);
    let mut to = places(&work);
    to.sort();
    let to: Vec<(&str, &str)> = to.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert_eq!(
        to,
        [
            (r"E:\x\2025\Énergie", "contrat.pdf"),
            (r"E:\x\2026\Garanties", "contrat.pdf"),
            (r"E:\x\2026\Garanties", "lave-linge.pdf"),
        ]
    );
    // what waits to be deleted for good is looked up at those places
    let items = [PathBuf::from(r"E:\x\2025\Énergie\contrat.pdf")];
    assert!(
        work.touched()
            .hits(&crate::ops::touched::Awaited::new(&items))
            .is_some()
    );
}

#[test]
fn keeping_the_subfolders_in_the_same_folder_copies_beside_and_moves_nothing() {
    let mut core = invoices();
    on(&mut core, "lave-linge.pdf");
    let work = started(&mut core, Action::CopyToOther, r"D:\Factures", true);
    assert!(matches!(work, crate::ops::Work::Duplicate { .. }));
    act(&mut core, Action::MoveToOther);
    let shown = core.dialog_shown();
    core.dialog_keep(shown, true);
    let fx = core.dialog_submit(r"D:\Factures", crate::ops::OnConflict::Ask, false, shown);
    assert!(fx.ops.is_empty());
    assert_eq!(
        core.snapshot().dialog.unwrap().refusal.as_deref(),
        Some("Ces éléments sont déjà dans ce dossier.")
    );
    // (its own subfolder given as destination, checked: made again in it)
    core.dialog_cancel(shown);
    let work = started(
        &mut core,
        Action::CopyToOther,
        r"D:\Factures\2026\Garanties",
        true,
    );
    assert_eq!(
        places(&work)[0].0,
        r"D:\Factures\2026\Garanties\2026\Garanties"
    );
}

#[test]
fn one_ctrl_z_undoes_the_whole_copy_and_the_folders_it_made() {
    use crate::ops::{Done, Outcome, Step, Work};
    let mut core = invoices();
    mark_invoices(&mut core);
    act(&mut core, Action::CopyToOther);
    let shown = core.dialog_shown();
    core.dialog_keep(shown, true);
    let fx = core.dialog_submit(r"E:\x", crate::ops::OnConflict::Ask, false, shown);
    let fx = super::ops_tests::looked(&mut core, fx);
    assert_eq!(fx.ops.len(), 1, "one operation");
    let to = r"E:\x\2025\Énergie\contrat.pdf";
    core.on_op_done(
        fx.ops[0].id,
        Outcome {
            done: vec![
                Done::Unpacked {
                    path: r"E:\x\2025".into(),
                    made: Vec::new().into(),
                },
                Done::Copied {
                    from: r"D:\Factures\2025\Énergie\contrat.pdf".into(),
                    to: to.into(),
                    made: None,
                },
            ],
            ..Outcome::default()
        },
    );
    let fx = act(&mut core, Action::Undo);
    let Work::Steps(steps) = &fx.ops[0].work else {
        panic!("{:?}", fx.ops[0].work)
    };
    assert!(matches!(&steps[0], Step::Recycle(p, _) if p == Path::new(to)));
    assert!(
        matches!(&steps[1], Step::RecycleMade { path, .. } if path == Path::new(r"E:\x\2025")),
        "the folder after what is in it"
    );
}

/// Decision 9: Ctrl M renames files of several folders, each in its own.
#[test]
fn ctrl_m_renames_each_file_in_its_own_folder() {
    use crate::multi_rename::RenameMask;
    use crate::ops::{Done, Outcome, Work};
    let mut core = invoices();
    mark_invoices(&mut core);
    act(&mut core, Action::MultiRename);
    let v = core.snapshot().multi_rename.expect("the window");
    assert_eq!(v.count, 3);
    // the folder's name, then the counter: `[P]` is each file's own folder
    core.multi_rename_set(
        v.id,
        RenameMask {
            name: "[P]-[N]".into(),
            ..RenameMask::default()
        },
    );
    let lines = core.multi_rename_lines(v.id, 0, 10).unwrap().lines;
    let mut to: Vec<&str> = lines.iter().map(|l| l.to.as_str()).collect();
    to.sort_unstable();
    assert_eq!(
        to,
        [
            "Garanties-contrat.pdf",
            "Garanties-lave-linge.pdf",
            "Énergie-contrat.pdf"
        ]
    );
    // one name for all: refused only where a folder would have it twice
    core.multi_rename_set(
        v.id,
        RenameMask {
            name: "x".into(),
            ..RenameMask::default()
        },
    );
    let lines = core.multi_rename_lines(v.id, 0, 10).unwrap().lines;
    assert_eq!(lines.iter().filter(|l| l.refusal.is_some()).count(), 2);
    // swapped names, one operation, and the list follows
    core.multi_rename_set(
        v.id,
        RenameMask {
            find: "contrat".into(),
            replace: "bail".into(),
            ..RenameMask::default()
        },
    );
    let job = core.multi_rename_confirm(v.id).ops.remove(0);
    let Work::MultiRename { dir, mut names } = job.work else {
        panic!("{:?}", job.work)
    };
    assert_eq!(dir, Path::new(r"D:\Factures"));
    names.sort();
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        names,
        [
            pair(r"2025\Énergie\contrat.pdf", r"2025\Énergie\bail.pdf"),
            pair(r"2026\Garanties\contrat.pdf", r"2026\Garanties\bail.pdf"),
        ]
    );
    let done = vec![Done::RenamedAll { dir, names }];
    let fx = core.on_op_done(
        job.id,
        Outcome {
            done,
            ..Outcome::default()
        },
    );
    let rows = fx.results[0].entries.as_ref().expect("its rows");
    let mut now: Vec<&str> = rows.iter().map(|e| &*e.name).collect();
    now.sort_unstable();
    assert_eq!(
        now,
        [
            r"D:\Factures\2025\Énergie\bail.pdf",
            r"D:\Factures\2026\Garanties\bail.pdf",
            r"D:\Factures\2026\Garanties\lave-linge.pdf",
            r"D:\Factures\a.txt",
        ]
    );
}

/// Names swapped at once: each row has its file's new name, not renamed twice.
#[test]
fn names_swapped_are_followed_once() {
    use crate::ops::{Done, Outcome};
    let (mut core, _) = flat();
    on(&mut core, "a.pdf");
    let job = {
        act(&mut core, Action::MultiRename);
        let id = core.snapshot().multi_rename.unwrap().id;
        core.multi_rename_set(
            id,
            crate::multi_rename::RenameMask {
                name: "z".into(),
                ..Default::default()
            },
        );
        core.multi_rename_confirm(id).ops.remove(0)
    };
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    let done = vec![Done::RenamedAll {
        dir: r"D:\Projets".into(),
        names: vec![pair("a.pdf", r"2023\c.pdf"), pair(r"2023\c.pdf", "a.pdf")],
    }];
    let fx = core.on_op_done(
        job.id,
        Outcome {
            done,
            ..Outcome::default()
        },
    );
    let rows = fx.results[0].entries.as_ref().unwrap();
    let mut sized: Vec<(&str, u64)> = rows.iter().map(|e| (&*e.name, e.size)).collect();
    sized.sort_unstable();
    assert_eq!(
        sized[..2],
        [
            (r"D:\Projets\2023\c.pdf", 10),
            (r"D:\Projets\2024\client\b.pdf", 30)
        ]
    );
    assert_eq!(sized[2], (r"D:\Projets\a.pdf", 20));
}

/// One file, the box unchecked: what is typed may be its new name, as from a folder.
#[test]
fn one_file_can_take_the_name_typed() {
    use crate::ops::{FromFlat, Mode, OnConflict, Source, Work, check};
    let one = |keep| {
        let source = Source {
            path: r"D:\Factures\2025\a.pdf".into(),
            name: r"D:\Factures\2025\a.pdf".into(),
            is_dir: false,
        };
        let from = FromFlat {
            root: r"D:\Factures".into(),
            keep,
        };
        let dest = PathBuf::from(r"E:\neuf.pdf");
        match check::from_flat(vec![source], dest, Mode::Copy, OnConflict::Ask, from) {
            Ok(Work::Transfer { flat, .. }) => flat.is_some(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!([one(false), one(true)], [false, true]);
}

/// Ctrl M: a name one of the view's folders has is refused in the window.
#[test]
fn ctrl_m_refuses_the_name_of_a_folder_of_the_view() {
    let (mut core, _) = flat();
    on(&mut core, "a.pdf");
    act(&mut core, Action::MultiRename);
    let id = core.snapshot().multi_rename.unwrap().id;
    core.multi_rename_set(
        id,
        crate::multi_rename::RenameMask {
            name: "2024".into(),
            ext: String::new(),
            ..Default::default()
        },
    );
    let lines = core.multi_rename_lines(id, 0, 10).unwrap().lines;
    assert!(lines[0].refusal.is_some(), "{lines:?}");
}

/// F6 to another folder of the view: the row follows its file; the one it replaced goes.
#[test]
fn a_file_moved_within_the_view_stays_in_it() {
    use crate::ops::{Done, Outcome};
    let names = |done: Vec<Done>| {
        let mut core = invoices();
        mark_invoices(&mut core);
        act(&mut core, Action::MultiRename);
        let id = core.snapshot().multi_rename.unwrap().id;
        core.multi_rename_set(
            id,
            crate::multi_rename::RenameMask {
                find: "contrat".into(),
                replace: "z".into(),
                ..Default::default()
            },
        );
        // (any operation: only what it did is followed)
        let job = core.multi_rename_confirm(id).ops.remove(0);
        let fx = core.on_op_done(
            job.id,
            Outcome {
                done,
                ..Outcome::default()
            },
        );
        let rows = fx.results[0].entries.as_ref().unwrap();
        let mut names: Vec<String> = rows.iter().map(|e| e.name.to_string()).collect();
        names.sort_unstable();
        names
    };
    let moved = |from: &str, to: &str| Done::Moved {
        from: from.into(),
        to: to.into(),
    };
    let tri = r"D:\Factures\Tri\contrat.pdf";
    let one = r"D:\Factures\2025\Énergie\contrat.pdf";
    let two = r"D:\Factures\2026\Garanties\contrat.pdf";
    let rows = names(vec![moved(one, tri)]);
    assert_eq!(rows.len(), 4);
    assert!(rows.contains(&tri.to_string()), "{rows:?}");
    // out of it: gone
    assert_eq!(names(vec![moved(one, r"E:\contrat.pdf")]).len(), 3);
    // the second replaced the first
    let binned = Done::Binned {
        from: tri.into(),
        bin: r"D:\$Recycle.Bin\x".into(),
    };
    let rows = names(vec![moved(one, tri), binned, moved(two, tri)]);
    assert_eq!(rows.iter().filter(|r| *r == tri).count(), 1, "{rows:?}");
    assert_eq!(rows.len(), 3);
}
