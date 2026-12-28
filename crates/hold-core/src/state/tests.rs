//! The state's intents, with the listing played by hand: a test hands each listing's
//! batches to the state as the listing service would.

use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::entry::{Entry, EntryKind, attrs};
use crate::keymap::Action;
use crate::listing::ListError;
use crate::messages::OpenFailure;
use crate::open_request::OpenRequest;
use crate::settings::{PaneSession, Session, Settings, TabSession};
use crate::sort::{SortDir, SortKey, SortSpec};

pub(super) fn dir(name: &str) -> Entry {
    Entry::new(name, EntryKind::Dir, 0, 0, 0)
}

pub(super) fn file(name: &str, size: u64) -> Entry {
    Entry::new(name, EntryKind::File, size, 1_766_244_780_000, 0)
}

pub(super) fn hidden(name: &str) -> Entry {
    Entry::new(name, EntryKind::File, 1, 0, attrs::HIDDEN)
}

/// A listing in progress, fed batch by batch as the listing service would: every entry so
/// far, and their order sorted.
pub(super) struct Feed {
    pub job: ListJob,
    entries: Vec<Entry>,
}

impl Feed {
    pub fn new(job: ListJob) -> Self {
        Self {
            job,
            entries: Vec::new(),
        }
    }

    /// The last listing `fx` starts.
    pub fn of(fx: &Effects) -> Self {
        Self::new(fx.list.last().expect("a listing started").clone())
    }

    pub fn batch(&mut self, core: &mut Core, batch: Vec<Entry>, done: bool) -> bool {
        self.entries.extend(batch);
        let entries: Arc<[Entry]> = self.entries.clone().into();
        let mut order: Vec<u32> = (0..entries.len() as u32)
            .filter(|&i| self.job.filter.accepts(&entries[i as usize]))
            .collect();
        self.job.sort.sort_indices(&entries, &mut order);
        core.on_progress(
            self.job.tab,
            self.job.generation,
            entries,
            order.into(),
            done,
        )
    }

    /// The listing takes the new sort or filter `fx` asks for, as the listing service would.
    pub fn resort(&mut self, fx: &Effects) {
        let job = fx.resort.last().expect("a listing sorted again");
        assert_eq!(job.from, self.job.generation);
        self.job.generation = job.generation;
        self.job.sort = job.sort;
        self.job.filter = job.filter.clone();
    }

    pub fn fail(&self, core: &mut Core, error: ListError) -> Effects {
        core.on_failed(self.job.tab, self.job.generation, error)
    }
}

/// Runs the sorts `fx` asks for, as the worker would.
pub(super) fn run_sorts(core: &mut Core, fx: &Effects) {
    for job in &fx.sort {
        core.on_progress(
            job.tab,
            job.generation,
            job.entries.clone(),
            job.order(),
            true,
        );
    }
}

/// A state on `path`, started, its listing not yet answered.
pub(super) fn at(path: &str) -> (Core, Feed) {
    let mut core = Core::new(Settings::default(), PathBuf::from(path), Env::plain());
    let fx = core.start();
    let feed = Feed::of(&fx);
    (core, feed)
}

/// A state on `path`, listed with `entries`.
pub(super) fn listed(path: &str, entries: Vec<Entry>) -> Core {
    let (mut core, mut feed) = at(path);
    feed.batch(&mut core, entries, true);
    core
}

pub(super) fn tab_view(core: &Core) -> crate::snapshot::TabView {
    let s = core.snapshot();
    s.panes[s.active_pane].tab.clone()
}

/// The names of the rows the list shows, `..` included.
pub(super) fn names(core: &Core) -> Vec<String> {
    let v = tab_view(core);
    core.rows(v.id, v.generation, 0, 10_000)
        .unwrap()
        .rows
        .into_iter()
        .map(|r| {
            if r.1.is_empty() {
                r.0
            } else {
                format!("{}.{}", r.0, r.1)
            }
        })
        .collect()
}

/// The name of the row under the cursor.
pub(super) fn under_cursor(core: &Core) -> String {
    names(core)[tab_view(core).cursor as usize].clone()
}

#[test]
fn rows_refuses_stale_generation() {
    let (mut core, mut feed) = at(r"D:\Projets");
    feed.batch(&mut core, vec![file("b.txt", 1), dir("a")], false);
    let v = tab_view(&core);
    let page = core.rows(v.id, v.generation, 0, 10).unwrap();
    assert_eq!(page.rows.len(), 3);
    // a batch comes in: the page asked with the old generation is refused
    feed.batch(&mut core, vec![file("c.txt", 1)], true);
    assert_eq!(core.rows(v.id, v.generation, 0, 10), Err(Refusal::Stale));
    let v2 = tab_view(&core);
    assert_ne!(v2.generation, v.generation);
    assert_eq!(
        core.rows(v2.id, v2.generation, 0, 10).unwrap().rows.len(),
        4
    );
    assert_eq!(
        core.rows(TabId(999), v2.generation, 0, 10),
        Err(Refusal::UnknownTab)
    );
}

#[test]
fn a_late_batch_of_an_abandoned_listing_changes_nothing() {
    let core_entries = vec![dir("sous"), file("a.txt", 1)];
    let mut core = listed(r"D:\Projets", core_entries);
    let fx = core.act(Action::Down, 10, 1);
    assert!(fx.is_empty());
    let first = Feed::of(&core.act(Action::Open, 10, 1));
    // the user goes elsewhere before the first listing answers
    let tab = tab_view(&core).id;
    let mut second = Feed::of(&core.navigate(tab, r"D:\Autre"));
    second.batch(&mut core, vec![file("z.txt", 1)], true);
    let before = tab_view(&core);
    let mut late = first;
    assert!(!late.batch(&mut core, vec![file("tard.txt", 1)], true));
    assert_eq!(tab_view(&core), before);
    assert!(late.fail(&mut core, ListError::AccessDenied).is_empty());
    assert_eq!(tab_view(&core), before);
}

#[test]
fn cursor_follows_entry_across_batches() {
    let (mut core, mut feed) = at(r"D:\Projets");
    feed.batch(&mut core, vec![file("m.txt", 1), file("t.txt", 1)], false);
    let tab = tab_view(&core).id;
    core.cursor_to(tab, tab_view(&core).generation, 2);
    assert_eq!(under_cursor(&core), "t.txt");
    feed.batch(
        &mut core,
        vec![file("a.txt", 1), file("b.txt", 1), dir("z")],
        false,
    );
    assert_eq!(under_cursor(&core), "t.txt");
    assert_eq!(tab_view(&core).cursor, 5);
    // a sort moves it too, the listing going on
    let fx = core.act(Action::SortSize, 10, 1);
    feed.resort(&fx);
    feed.batch(&mut core, vec![file("big.txt", 0)], true);
    assert_eq!(under_cursor(&core), "t.txt");
    assert_eq!(tab_view(&core).cursor, 2, "under z");
}

#[test]
fn the_cursor_is_on_the_parent_row_before_the_first_row() {
    let (core, _feed) = at(r"D:\Projets");
    let v = tab_view(&core);
    assert_eq!(
        (v.cursor, v.row_count, v.listing),
        (0, 1, crate::snapshot::ListingState::Reading)
    );
    assert_eq!(names(&core), [".."]);
}

#[test]
fn parent_selects_folder_we_left() {
    let mut core = listed(r"D:\Projets\berth", vec![file("x.rs", 1)]);
    let mut feed = Feed::of(&core.act(Action::Parent, 10, 1));
    assert_eq!(feed.job.dir, PathBuf::from(r"D:\Projets"));
    feed.batch(
        &mut core,
        (0..5).map(|i| dir(&format!("a{i}"))).collect(),
        false,
    );
    assert_eq!(tab_view(&core).cursor, 0, "waits on .. for berth");
    feed.batch(
        &mut core,
        (0..5).map(|i| dir(&format!("z{i}"))).collect(),
        false,
    );
    assert_eq!(tab_view(&core).cursor, 0);
    feed.batch(&mut core, vec![dir("berth"), file("notes.md", 3)], false);
    assert_eq!(under_cursor(&core), "berth");
    feed.batch(&mut core, vec![dir("b0")], true);
    assert_eq!(under_cursor(&core), "berth");
}

#[test]
fn going_up_from_the_parent_row_selects_the_folder_too() {
    let mut core = listed(r"D:\Projets\berth", vec![file("x.rs", 1)]);
    let mut feed = Feed::of(&core.act(Action::Open, 10, 1));
    feed.batch(&mut core, vec![dir("aa"), dir("berth")], true);
    assert_eq!(under_cursor(&core), "berth");
}

#[test]
fn a_root_has_its_own_row_in_the_place_of_the_parent_s() {
    use crate::rows::RowKind;
    for (root, name, size) in [
        (r"D:\", r"D:\", "<LECTEUR>"),
        (r"\\nas\partage", "partage", "<PARTAGE>"),
        (r"\\wsl.localhost\Ubuntu", "Ubuntu", "<LINUX>"),
    ] {
        let core = listed(root, vec![dir("x"), file("y.txt", 260)]);
        let v = tab_view(&core);
        assert!(!v.parent_row, "{root}");
        // (a share's server lists its shares: ↑ goes there, without a `..` row)
        assert_eq!(v.can_parent, root.starts_with(r"\\"), "{root}");
        assert_eq!(v.row_count, 3);
        assert_eq!(names(&core), [name, "x", "y.txt"]);
        let top = &core.rows(v.id, v.generation, 0, 1).unwrap().rows[0];
        assert_eq!(
            (top.0.as_str(), top.2.as_str(), top.4),
            (name, size, RowKind::Root)
        );
        assert_eq!(under_cursor(&core), "x", "arriving, on the first entry");
    }
    // a server's shares and a remote source's root have none
    let core = listed(r"\\nas", vec![dir("partage")]);
    assert_eq!(names(&core), ["partage"]);
    let core = listed(r"\\nas\partage\x", vec![dir("y")]);
    assert!(tab_view(&core).parent_row);
    let v = tab_view(&core);
    let up = &core.rows(v.id, v.generation, 0, 1).unwrap().rows[0];
    assert_eq!(
        (up.0.as_str(), up.2.as_str(), up.4),
        ("..", "<HAUT>", crate::rows::RowKind::Up)
    );
}

#[test]
fn the_root_s_row_is_gone_to_and_stands_for_no_entry() {
    let mut core = listed(r"D:\", vec![dir("x"), file("y.txt", 260)]);
    core.act(Action::Up, 10, 1);
    assert_eq!(
        (tab_view(&core).cursor, tab_view(&core).cursor_name),
        (0, None)
    );
    // it stays there when the folder is read again
    let mut feed = Feed::of(&core.act(Action::Refresh, 10, 1));
    feed.batch(&mut core, vec![dir("x"), file("y.txt", 260)], true);
    assert_eq!(tab_view(&core).cursor, 0);
    // neither marked, nor deleted, nor renamed, nor counted
    core.act(Action::MarkAll, 10, 1);
    assert_eq!(tab_view(&core).marked, 2);
    core.act(Action::MarkAll, 10, 1);
    core.act(Action::First, 10, 1);
    core.act(Action::Mark, 10, 1);
    let v = tab_view(&core);
    assert_eq!(v.marked, 2, "the marks stay as they were");
    core.act(Action::First, 10, 1);
    core.act(Action::RenameInPlace, 10, 1);
    assert_eq!(tab_view(&core).rename, None);
    // Entrée says it
    core.act(Action::First, 10, 1);
    assert!(core.act(Action::Open, 10, 1).is_empty());
    assert_eq!(
        tab_view(&core).alert.map(|a| a.text()).as_deref(),
        Some(r"D:\ est déjà la racine.")
    );
    // an empty root: the cursor is on it
    let core = listed(r"E:\", vec![]);
    let v = tab_view(&core);
    assert_eq!((v.cursor, v.row_count, v.empty), (0, 1, true));
}

#[test]
fn keys_before_the_first_entry_of_a_root_leave_the_cursor_to_it() {
    let (mut core, mut feed) = at(r"D:\");
    core.act(Action::Up, 10, 1);
    feed.batch(&mut core, vec![dir("x")], true);
    assert_eq!(under_cursor(&core), "x");
}

#[test]
fn rows_are_formatted_in_french() {
    let mut big = file("Rapport.PDF", 151_859);
    big.link = true;
    let core = listed(r"D:\x", vec![dir("v1.2"), big, hidden(".gitignore")]);
    let v = tab_view(&core);
    let rows = core.rows(v.id, v.generation, 1, 5).unwrap();
    assert_eq!(rows.start, 1);
    let r = &rows.rows;
    assert_eq!(r.len(), 2, "the hidden file is not shown");
    assert_eq!(
        (r[0].0.as_str(), r[0].1.as_str(), r[0].2.as_str()),
        ("v1.2", "", "<DOSSIER>")
    );
    assert_eq!(
        (
            r[1].0.as_str(),
            r[1].1.as_str(),
            r[1].2.as_str(),
            r[1].3.as_str()
        ),
        ("Rapport", "PDF", "148,3\u{a0}Ko", "20/12/2025 15:33")
    );
    assert_eq!(r[1].6, crate::rows::LINK);
}

#[test]
fn rows_carry_their_icon_keys_and_the_paths_of_file_keys() {
    let mut core = listed(
        r"D:\x",
        vec![
            dir("src"),
            file("README.md", 3),
            file("setup.exe", 9),
            file("IMG.jpg", 5),
        ],
    );
    let v = tab_view(&core);
    let page = core.rows(v.id, v.generation, 0, 10).unwrap();
    let keys: Vec<Option<&str>> = page.rows.iter().map(|r| r.5.as_deref()).collect();
    assert_eq!(keys[0], Some("t:.folder:16"), "`..` has the shell's folder");
    assert_eq!(keys[1], Some("t:.folder:16"));
    assert_eq!(keys[2], Some("t:jpg:16"), "no thumbnail in Details");
    assert_eq!(keys[3], Some("t:md:16"));
    let exe = keys[4].unwrap();
    assert!(exe.starts_with("f:"), "{exe}");
    // the icon service learns where a file key's file is; a type key has no path
    assert_eq!(
        page.paths,
        vec![(exe.to_string(), PathBuf::from(r"D:\x").join("setup.exe"))]
    );
    // the Icons view asks for thumbnails fitted in the 96 × 80 art box, icons at 72 px
    core.act(Action::ViewIcons, 10, 1);
    let v = tab_view(&core);
    let page = core.rows(v.id, v.generation, 0, 10).unwrap();
    assert_eq!(page.rows[0].5.as_deref(), Some("t:.folder:72"));
    assert!(page.rows[2].5.as_deref().unwrap().starts_with("m:"));
    assert_eq!(page.rows[3].5.as_deref(), Some("t:md:72"));
    assert_eq!(page.paths.len(), 2);
}

/// Lists `D:\Projets`, goes towards `to` (typed), and fails with `error`: the tab is back on
/// `D:\Projets` with its list, and the alert says `text`.
fn failing(to: &str, error: ListError, text: &str) {
    let mut core = listed(r"D:\Projets", vec![dir("berth"), file("a.txt", 3)]);
    core.act(Action::Down, 10, 1);
    let before = tab_view(&core);
    let feed = Feed::of(&core.navigate(before.id, to));
    let shown = crate::path::clean(to).unwrap();
    assert_eq!(tab_view(&core).path, shown.to_string_lossy());
    feed.fail(&mut core, error);
    let after = tab_view(&core);
    assert_eq!(after.path, r"D:\Projets", "{error:?}");
    assert!(
        !after.can_forward && !after.can_back,
        "{error:?}: the failed folder is not in the history"
    );
    assert_eq!(names(&core), ["..", "berth", "a.txt"]);
    assert_eq!(after.cursor, 1, "the cursor where it was");
    assert_eq!(after.listing, crate::snapshot::ListingState::Ready);
    assert_eq!(
        after.alert.as_ref().map(|a| a.text()),
        Some(text.to_string()),
        "{error:?}"
    );
    // until the next action
    core.act(Action::Down, 10, 1);
    assert_eq!(tab_view(&core).alert, None);
}

#[test]
fn failed_listing_keeps_previous_folder_and_alerts_access_denied() {
    failing(
        r"D:\System Volume Information",
        ListError::AccessDenied,
        r"Accès refusé : D:\System Volume Information",
    );
}

#[test]
fn failed_listing_keeps_previous_folder_and_alerts_not_found() {
    failing(
        r"D:\Projets\ancien",
        ListError::NotFound,
        r"Ce dossier n'existe plus : D:\Projets\ancien",
    );
}

#[test]
fn failed_listing_keeps_previous_folder_and_alerts_no_media() {
    failing(r"E:\", ListError::NoMedia, "Le lecteur E: est vide.");
}

#[test]
fn failed_listing_keeps_previous_folder_and_alerts_not_ready() {
    failing(r"E:\", ListError::NotReady, "Le lecteur E: n'est pas prêt.");
}

#[test]
fn failed_listing_keeps_previous_folder_and_alerts_network() {
    failing(
        r"\\NAS\partage",
        ListError::ServerSilent,
        r"\\NAS\partage ne répond pas.",
    );
    failing(
        r"\\NAS\partage",
        ListError::NetworkPath,
        r"\\NAS\partage ne répond pas.",
    );
}

#[test]
fn failed_listing_keeps_previous_folder_and_alerts_other_errors() {
    failing(
        r"D:\x",
        ListError::Os(1392),
        r"Impossible d'ouvrir D:\x : erreur 1392",
    );
}

#[test]
fn failed_listing_keeps_previous_folder_and_alerts_invalid_name() {
    let mut core = listed(r"D:\Projets", vec![dir("berth")]);
    let tab = tab_view(&core).id;
    let fx = core.navigate(tab, "Projets");
    assert!(fx.list.is_empty());
    let v = tab_view(&core);
    assert_eq!(v.path, r"D:\Projets");
    assert_eq!(
        v.alert.unwrap().text(),
        "Ce chemin n'est pas valide : Projets"
    );
}

#[test]
fn failed_listing_keeps_previous_folder_and_alerts_open_failure() {
    let mut core = listed(
        r"D:\Docs",
        vec![file("rapport.pdf", 1), file("rapport.xyz", 1)],
    );
    core.act(Action::Down, 10, 1);
    let fx = core.act(Action::Open, 10, 1);
    assert!(fx.list.is_empty());
    let job = &fx.open[0];
    assert_eq!(
        (job.path.clone(), job.name.as_str()),
        (PathBuf::from(r"D:\Docs\rapport.pdf"), "rapport.pdf")
    );
    core.on_open_failed(job.tab, &job.name, &OpenFailure::Os("Accès refusé.".into()));
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "Impossible d'ouvrir rapport.pdf : Accès refusé."
    );
    core.on_open_failed(job.tab, "rapport.xyz", &OpenFailure::NoAssociation);
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "Impossible d'ouvrir rapport.xyz : aucun programme associé."
    );
}

#[test]
fn a_failure_after_going_on_from_an_unanswered_folder_goes_back_to_the_last_one_shown() {
    let mut core = listed(r"D:\Projets", vec![dir("berth")]);
    let tab = tab_view(&core).id;
    core.navigate(tab, r"\\NAS\lent");
    let feed = Feed::of(&core.navigate(tab, r"D:\Interdit"));
    feed.fail(&mut core, ListError::AccessDenied);
    assert_eq!(tab_view(&core).path, r"D:\Projets");
    assert_eq!(names(&core), ["..", "berth"]);
}

#[test]
fn a_failure_after_leaving_a_folder_half_read_lists_it_again() {
    let (mut core, mut feed) = at(r"D:\Gros");
    feed.batch(&mut core, vec![dir("a"), dir("b")], false);
    let tab = tab_view(&core).id;
    core.cursor_to(tab, tab_view(&core).generation, 2);
    let away = Feed::of(&core.navigate(tab, r"D:\Interdit"));
    let fx = away.fail(&mut core, ListError::AccessDenied);
    let again = Feed::of(&fx);
    assert_eq!(again.job.dir, PathBuf::from(r"D:\Gros"));
    let mut again = again;
    again.batch(&mut core, vec![dir("a"), dir("b"), dir("c")], true);
    assert_eq!(under_cursor(&core), "b");
    assert!(tab_view(&core).alert.is_some());
}

#[test]
fn refresh_keeps_cursor_on_same_name() {
    let mut core = listed(
        r"D:\x",
        vec![file("a.txt", 1), file("b.txt", 1), file("c.txt", 1)],
    );
    let tab = tab_view(&core).id;
    core.cursor_to(tab, tab_view(&core).generation, 2);
    assert_eq!(under_cursor(&core), "b.txt");
    let mut feed = Feed::of(&core.act(Action::Refresh, 10, 1));
    feed.batch(&mut core, vec![file("0.txt", 1), file("c.txt", 1)], false);
    feed.batch(&mut core, vec![file("a.txt", 1), file("b.txt", 1)], true);
    assert_eq!(under_cursor(&core), "b.txt");
    assert_eq!(tab_view(&core).cursor, 3);
    // gone at the next refresh: the cursor stays on its row
    let mut feed = Feed::of(&core.act(Action::Refresh, 10, 1));
    feed.batch(
        &mut core,
        vec![file("0.txt", 1), file("a.txt", 1), file("c.txt", 1)],
        true,
    );
    assert_eq!(tab_view(&core).cursor, 3);
    assert_eq!(under_cursor(&core), "c.txt");
}

#[test]
fn refresh_of_vanished_folder_climbs_to_existing_parent() {
    let mut core = listed(r"D:\a\b\c", vec![file("x", 1)]);
    let feed = Feed::of(&core.act(Action::Refresh, 10, 1));
    let up = Feed::of(&feed.fail(&mut core, ListError::NotFound));
    assert_eq!(up.job.dir, PathBuf::from(r"D:\a\b"));
    let mut up2 = Feed::of(&up.fail(&mut core, ListError::NotFound));
    assert_eq!(up2.job.dir, PathBuf::from(r"D:\a"));
    up2.batch(&mut core, vec![dir("autre")], true);
    let v = tab_view(&core);
    assert_eq!(v.path, r"D:\a");
    assert_eq!(
        v.alert.unwrap().text(),
        r"Ce dossier n'existe plus : D:\a\b\c"
    );
    assert!(
        !v.can_back,
        "the vanished folders are not left in the history"
    );
}

#[test]
fn refresh_of_an_unreadable_folder_keeps_its_list() {
    let mut core = listed(r"D:\a", vec![file("x", 1)]);
    let feed = Feed::of(&core.act(Action::Refresh, 10, 1));
    feed.fail(&mut core, ListError::AccessDenied);
    assert_eq!(names(&core), ["..", "x"]);
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        r"Accès refusé : D:\a"
    );
}

#[test]
fn toggle_hidden_applies_to_all_tabs_and_is_saved() {
    let mut core = listed(r"D:\x", vec![file("a.txt", 1), hidden("h.txt")]);
    core.act(Action::TabNew, 10, 1);
    let fx = core.act(Action::ToggleHidden, 10, 1);
    assert!(core.settings().show_hidden);
    assert_eq!(fx.sort.len(), 2, "the two tabs listed are sorted again");
    assert!(fx.sort.iter().all(|j| j.filter.show_hidden));
    run_sorts(&mut core, &fx);
    for n in 1..=2 {
        core.act(Action::TabGo(n), 10, 1);
        assert_eq!(names(&core), ["..", "a.txt", "h.txt"], "tab {n}");
    }
    core.act(Action::ToggleHidden, 10, 1);
    assert!(!core.settings().show_hidden);
}

#[test]
fn toggle_hidden_filters_a_tab_still_reading_as_it_goes() {
    let (mut core, mut feed) = at(r"D:\x");
    feed.batch(&mut core, vec![hidden("h")], false);
    assert_eq!(names(&core), [".."]);
    let fx = core.act(Action::ToggleHidden, 10, 1);
    assert!(fx.list.is_empty(), "the disk is not read again");
    let late = Feed::new(feed.job.clone());
    feed.resort(&fx);
    assert!(feed.job.filter.show_hidden);
    feed.batch(&mut core, vec![], true);
    assert_eq!(names(&core), ["..", "h"]);
    assert!(late.fail(&mut core, ListError::NotReady).is_empty());
    assert_eq!(
        tab_view(&core).alert,
        None,
        "a failure of the old generation is late"
    );
}

#[test]
fn summary_counts_folders_files_and_bytes() {
    let (mut core, mut feed) = at(r"D:\x");
    feed.batch(
        &mut core,
        vec![dir("a"), file("b", 100), hidden("c")],
        false,
    );
    assert_eq!(tab_view(&core).summary, "Lecture… 3 éléments");
    feed.batch(
        &mut core,
        vec![
            dir("d"),
            file("e", 324_303),
            dir("f"),
            dir("g"),
            dir("h"),
            dir("i"),
        ],
        true,
    );
    let v = tab_view(&core);
    assert_eq!(v.summary, "6 dossiers · 2 fichiers, 316,8\u{a0}Ko");
    assert!(!v.empty);
}

#[test]
fn an_empty_folder_says_so() {
    let core = listed(r"D:\vide", vec![hidden("desktop.ini")]);
    let v = tab_view(&core);
    assert!(v.empty);
    assert_eq!(v.row_count, 1);
    assert_eq!(v.summary, "0 dossier · 0 fichier, 0\u{a0}o");
}

#[test]
fn a_click_on_rows_drawn_before_a_batch_does_nothing() {
    let (mut core, mut feed) = at(r"D:\x");
    feed.batch(&mut core, vec![file("b.txt", 1), dir("sous")], false);
    let drawn = tab_view(&core);
    // a batch re-sorts the list between the drawing and the double click
    feed.batch(&mut core, vec![file("a.txt", 1), dir("autre")], true);
    let fx = core.open_row(drawn.id, drawn.generation, 1);
    assert!(fx.is_empty(), "nothing opens");
    assert_eq!(tab_view(&core).cursor, 0, "the cursor did not move");
    core.cursor_to(drawn.id, drawn.generation, 3);
    assert_eq!(tab_view(&core).cursor, 0);
    let now = tab_view(&core);
    let fx = core.open_row(now.id, now.generation, 2);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\x\sous"));
}

#[test]
fn moving_the_cursor() {
    let mut core = listed(
        r"D:\x",
        (0..30).map(|i| file(&format!("f{i:02}"), 1)).collect(),
    );
    let at = |core: &Core| tab_view(core).cursor;
    core.act(Action::Last, 10, 1);
    assert_eq!(at(&core), 30);
    core.act(Action::Down, 10, 1);
    assert_eq!(at(&core), 30);
    core.act(Action::PageUp, 10, 1);
    assert_eq!(at(&core), 20);
    core.act(Action::First, 10, 1);
    assert_eq!(at(&core), 0);
    core.act(Action::Up, 10, 1);
    assert_eq!(at(&core), 0);
    core.act(Action::PageDown, 12, 1);
    assert_eq!(at(&core), 12);
    let tab = tab_view(&core).id;
    core.cursor_to(tab, tab_view(&core).generation, 999);
    assert_eq!(at(&core), 30);
}

#[test]
fn the_arrows_in_the_icons_view_move_by_line_and_by_tile() {
    // 31 rows (`..` and 30 files), 7 tiles a line: the last line holds rows 28 to 30
    let mut core = listed(
        r"D:\x",
        (0..30).map(|i| file(&format!("f{i:02}"), 1)).collect(),
    );
    let at = |core: &Core| tab_view(core).cursor;
    // Details: ← and → do nothing, ↑ and ↓ move one row whatever the columns
    core.act(Action::Right, 10, 7);
    assert_eq!(at(&core), 0);
    core.act(Action::Down, 10, 7);
    assert_eq!(at(&core), 1);
    core.act(Action::Left, 10, 7);
    assert_eq!(at(&core), 1);
    core.act(Action::Up, 10, 7);
    assert_eq!(at(&core), 0);
    core.act(Action::ViewIcons, 10, 7);
    // Icons: → and ← one tile, ↓ and ↑ one line
    core.act(Action::Right, 10, 7);
    assert_eq!(at(&core), 1);
    core.act(Action::Down, 10, 7);
    assert_eq!(at(&core), 8);
    core.act(Action::Down, 10, 7);
    assert_eq!(at(&core), 15);
    core.act(Action::Up, 10, 7);
    assert_eq!(at(&core), 8);
    core.act(Action::Left, 10, 7);
    assert_eq!(at(&core), 7);
    // the first line: ↑ stays, ← stops at the first tile
    core.act(Action::First, 10, 7);
    core.act(Action::Up, 10, 7);
    assert_eq!(at(&core), 0);
    core.act(Action::Left, 10, 7);
    assert_eq!(at(&core), 0);
    // ↓ above the short last line, no tile below: the last tile
    core.cursor_to(tab_view(&core).id, tab_view(&core).generation, 26);
    core.act(Action::Down, 10, 7);
    assert_eq!(at(&core), 30);
    // the last line: ↓ stays, → stops at the last tile
    core.act(Action::Down, 10, 7);
    assert_eq!(at(&core), 30);
    core.act(Action::Right, 10, 7);
    assert_eq!(at(&core), 30);
    // a page is the rows the view gives, as in Details
    core.act(Action::PageUp, 21, 7);
    assert_eq!(at(&core), 9);
}

#[test]
fn open_enters_a_folder_and_back_and_forward_walk_the_history() {
    let mut core = listed(r"D:\x", vec![dir("sous")]);
    core.act(Action::Down, 10, 1);
    let mut feed = Feed::of(&core.act(Action::Open, 10, 1));
    assert_eq!(feed.job.dir, PathBuf::from(r"D:\x\sous"));
    feed.batch(&mut core, vec![], true);
    assert!(tab_view(&core).can_back);
    let mut back = Feed::of(&core.act(Action::Back, 10, 1));
    back.batch(&mut core, vec![dir("sous")], true);
    assert_eq!(under_cursor(&core), "sous", "back up to the folder left");
    assert!(tab_view(&core).can_forward);
    let fwd = Feed::of(&core.act(Action::Forward, 10, 1));
    assert_eq!(fwd.job.dir, PathBuf::from(r"D:\x\sous"));
    let root = Feed::of(&core.act(Action::DriveRoot, 10, 1));
    assert_eq!(root.job.dir, PathBuf::from(r"D:\"));
}

#[test]
fn sorting_a_listed_folder_happens_off_the_lock() {
    let mut core = listed(r"D:\x", vec![file("a", 1), file("b", 3), file("c", 2)]);
    let fx = core.act(Action::SortSize, 10, 1);
    assert!(fx.list.is_empty(), "no new listing");
    assert_eq!(fx.sort.len(), 1);
    assert_eq!(
        names(&core),
        ["..", "a", "b", "c"],
        "the old order until the sort is back"
    );
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["..", "b", "c", "a"]);
    let v = tab_view(&core);
    assert_eq!(
        v.sort,
        SortSpec {
            key: SortKey::Size,
            dir: SortDir::Desc
        }
    );
    let fx = core.sort_by(v.id, SortKey::Size);
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["..", "a", "c", "b"]);
    let fx = core.act(Action::SortReverse, 10, 1);
    run_sorts(&mut core, &fx);
    assert_eq!(names(&core), ["..", "b", "c", "a"]);
}

#[test]
fn views_and_the_path_field() {
    let mut core = listed(r"D:\x", vec![]);
    core.act(Action::ViewIcons, 10, 1);
    assert_eq!(tab_view(&core).view, View::Icons);
    core.act(Action::ViewDetails, 10, 1);
    assert_eq!(tab_view(&core).view, View::Details);
    core.act(Action::EditPath, 10, 1);
    assert!(tab_view(&core).editing);
    let tab = tab_view(&core).id;
    core.cancel_edit(tab);
    assert!(!tab_view(&core).editing);
    core.act(Action::EditPath, 10, 1);
    core.navigate(tab, r"d:/y/");
    let v = tab_view(&core);
    assert!(!v.editing);
    assert_eq!(v.path, r"D:\y");
}

#[test]
fn quit_is_an_effect() {
    let mut core = listed(r"D:\x", vec![]);
    assert!(core.act(Action::Quit, 10, 1).quit);
}

fn session_settings() -> Settings {
    let tab = |path: &str, key, view, locked| TabSession {
        path: path.into(),
        sort: SortSpec {
            key,
            dir: SortDir::Desc,
        },
        view,
        locked,
        group_by: Default::default(),
    };
    Settings {
        show_hidden: true,
        session: Session {
            panes: vec![PaneSession {
                tabs: vec![
                    tab(r"D:\Projets", SortKey::Size, View::Icons, true),
                    tab(r"C:\", SortKey::Name, View::Details, false),
                    tab(
                        r"\\nas\partage\photos",
                        SortKey::Modified,
                        View::Icons,
                        false,
                    ),
                ],
                active: 1,
            }],
            active_pane: 0,
            split: false,
        },
        ..Settings::default()
    }
}

#[test]
fn session_reopens_its_tabs_sorts_views_and_locks() {
    let settings = session_settings();
    let mut core = Core::new(
        settings.clone(),
        PathBuf::from(r"C:\Users\moi"),
        Env::plain(),
    );
    assert_eq!(core.settings(), settings);
    let fx = core.start();
    assert_eq!(fx.list.len(), 1, "only the tab shown is listed");
    assert_eq!(fx.list[0].dir, PathBuf::from(r"C:\"));
    assert!(fx.list[0].filter.show_hidden);
    let s = core.snapshot();
    let titles: Vec<_> = s.panes[0]
        .tabs
        .iter()
        .map(|t| (t.title.as_str(), t.locked))
        .collect();
    assert_eq!(
        titles,
        [("Projets", true), ("C:", false), ("photos", false)]
    );
    assert_eq!(s.panes[0].active_tab, 1);
    let fx = core.act(Action::TabGo(1), 10, 1);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\Projets"));
    assert_eq!(
        fx.list[0].sort,
        SortSpec {
            key: SortKey::Size,
            dir: SortDir::Desc
        }
    );
    assert_eq!(tab_view(&core).view, View::Icons);
    assert_eq!(core.settings().session.panes[0].active, 0);
}

#[test]
fn a_first_launch_opens_the_personal_folder() {
    let mut core = Core::new(
        Settings::default(),
        PathBuf::from(r"C:\Users\moi"),
        Env::plain(),
    );
    let fx = core.start();
    assert_eq!(fx.list[0].dir, PathBuf::from(r"C:\Users\moi"));
    assert_eq!(core.settings().session.panes[0].tabs.len(), 1);
}

#[test]
fn a_session_folder_gone_opens_its_first_parent_silently() {
    let mut core = Core::new(
        session_settings(),
        PathBuf::from(r"C:\Users\moi"),
        Env::plain(),
    );
    core.start();
    let fx = core.act(Action::TabGo(3), 10, 1);
    let up = Feed::of(&Feed::of(&fx).fail(&mut core, ListError::NotFound));
    assert_eq!(up.job.dir, PathBuf::from(r"\\nas\partage"));
    assert_eq!(tab_view(&core).alert, None);
}

#[test]
fn a_folder_passed_in_opens_in_a_new_tab_where_position_says() {
    let mut core = Core::new(
        session_settings(),
        PathBuf::from(r"C:\Users\moi"),
        Env::plain(),
    );
    let active = core.snapshot().panes[0].active_tab;
    let fx = core.open_request(OpenRequest::Folder(r"e:\photos\".into()));
    assert_eq!(fx.list[0].dir, PathBuf::from(r"E:\photos"));
    let fx = core.start();
    assert!(fx.list.is_empty(), "the tab shown is listed already");
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 4);
    assert_eq!(
        s.panes[0].active_tab,
        active + 1,
        "after the active tab, by default"
    );
    assert_eq!(s.panes[0].tab.path, r"E:\photos");
    // « À la fin »
    let mut settings = session_settings();
    settings.prefs.panes.new_tab_at = crate::settings::NewTabAt::End;
    let mut core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    core.open_request(OpenRequest::Folder(r"e:\photos\".into()));
    let s = core.snapshot();
    assert_eq!(s.panes[0].active_tab, 3);
}

#[test]
fn a_folder_passed_in_that_a_tab_shows_activates_that_tab() {
    let mut core = Core::new(
        session_settings(),
        PathBuf::from(r"C:\Users\moi"),
        Env::plain(),
    );
    let fx = core.open_request(OpenRequest::Folder(r"\\NAS\partage\photos\".into()));
    assert!(fx.list.is_empty());
    let fx = core.start();
    assert_eq!(fx.list[0].dir, PathBuf::from(r"\\nas\partage\photos"));
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 3);
    assert_eq!(s.panes[0].active_tab, 2);
    // a parent or a child of an open folder is another folder
    let mut core = Core::new(
        session_settings(),
        PathBuf::from(r"C:\Users\moi"),
        Env::plain(),
    );
    core.open_request(OpenRequest::Folder(r"D:\Projets\berth".into()));
    assert_eq!(core.snapshot().panes[0].tabs.len(), 4);
}

#[test]
fn a_bad_folder_passed_in_alerts() {
    let mut core = Core::new(
        Settings::default(),
        PathBuf::from(r"C:\Users\moi"),
        Env::plain(),
    );
    let fx = core.open_request(OpenRequest::Folder("relatif".into()));
    assert!(fx.list.is_empty());
    core.start();
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "Ce chemin n'est pas valide : relatif"
    );
}

#[test]
fn drives_show_their_free_space_and_the_current_one() {
    use crate::drive::{Drive, DriveKind};
    let mut core = listed(r"D:\Projets", vec![]);
    let d = |letter: char, label: &str, total, free| Drive {
        root: format!("{letter}:\\").into(),
        letter,
        label: label.into(),
        kind: DriveKind::Fixed,
        total,
        free,
        no_media: false,
        share: None,
    };
    let drives = vec![
        d('C', "Système", 1000, 250),
        d('D', "", 1_979_120_929_996, 657_129_996_288),
    ];
    assert!(core.set_drives(drives.clone()));
    assert!(!core.set_drives(drives));
    let s = core.snapshot();
    assert_eq!(s.drives[1].name, "Disque local (D:)");
    assert!(s.drives[1].current && !s.drives[0].current);
    assert_eq!(
        s.drives[0].free.as_deref(),
        Some("250\u{a0}o libres sur 1000\u{a0}o")
    );
    assert_eq!(
        s.panes[0].tab.free.as_deref(),
        Some("612,0\u{a0}Go libres sur 1,8\u{a0}To")
    );
    let fx = core.drive_open(tab_view(&core).id, r"C:\");
    assert_eq!(fx.list[0].dir, PathBuf::from(r"C:\"));
}

#[test]
fn the_settings_keymap_changes_the_snapshot_s_keys_and_is_saved_as_written() {
    let keymap = serde_json::json!([{"action": "tabNew", "keys": ["Ctrl+N"]}, {"action": "nope"}]);
    let core = Core::new(
        Settings {
            keymap: keymap.clone(),
            ..Settings::default()
        },
        PathBuf::from(r"D:\x"),
        Env::plain(),
    );
    let snap = core.snapshot();
    let new_tab: Vec<&str> = snap
        .keymap
        .iter()
        .filter(|b| b.action == crate::keymap::Action::TabNew)
        .map(|b| b.keys.as_str())
        .collect();
    assert_eq!(new_tab, ["Ctrl+N"]);
    assert_eq!(core.settings().keymap, keymap);
}

#[test]
fn update_state_reaches_the_snapshot() {
    use crate::update::UpdateView;
    let mut core = Core::new(Settings::default(), PathBuf::from(r"D:\x"), Env::plain());
    assert_eq!(core.snapshot().update, UpdateView::Idle);
    let ready = UpdateView::Ready {
        version: "0.2.0".into(),
    };
    core.set_update(ready.clone());
    assert_eq!(core.snapshot().update, ready);
    assert_eq!(core.update(), &ready);
}

#[test]
fn an_update_check_begins_once_at_a_time() {
    use crate::update::UpdateView;
    let mut core = Core::new(Settings::default(), PathBuf::from(r"D:\x"), Env::plain());
    assert!(core.begin_update_check());
    assert_eq!(core.update(), &UpdateView::Checking);
    assert!(!core.begin_update_check());
    core.set_update(UpdateView::UpToDate);
    assert!(core.begin_update_check());
    let ready = UpdateView::Ready {
        version: "0.2.0".into(),
    };
    core.set_update(ready.clone());
    assert!(!core.begin_update_check());
    assert_eq!(core.update(), &ready);
}

#[test]
fn installing_takes_only_a_ready_update() {
    use crate::update::UpdateView;
    let mut core = Core::new(Settings::default(), PathBuf::from(r"D:\x"), Env::plain());
    assert_eq!(core.begin_update_install(), None);
    assert_eq!(core.update(), &UpdateView::Idle);
    core.set_update(UpdateView::Ready {
        version: "0.2.0".into(),
    });
    assert_eq!(core.begin_update_install().as_deref(), Some("0.2.0"));
    assert_eq!(
        core.update(),
        &UpdateView::Installing {
            version: "0.2.0".into()
        }
    );
    // a second click while it installs does nothing
    assert_eq!(core.begin_update_install(), None);
}
