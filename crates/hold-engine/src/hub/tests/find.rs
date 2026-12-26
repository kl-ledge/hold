//! Alt F7's search through the hub (lot 5): a real [`Finder`] over a fake index.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hold_core::entry::{Entry, EntryKind, attrs};
use hold_core::keymap::Action;
use hold_core::ops::Work;
use hold_core::search::{Advanced, Hit, Places, Query, Rank};
use hold_core::snapshot::{ListingState, Snapshot};
use hold_core::state::{Effects, Refusal};

use super::{Rig, rig};
use crate::finder::{FindIndex, FindSkip, FindSource, Member};

/// An index that finds `D:\x\rapport.xyz` and `D:\x\sous` for `rapport`, and does not hold
/// the folder where `ailleurs` or `introuvable` is searched; any other name's
/// search waits until it is cancelled, and notes it (the hub's other tests hand their results
/// by hand to a search that runs).
#[derive(Default)]
pub(in crate::hub) struct FakeFindIndex {
    /// How many searches were cancelled.
    pub cancelled: Mutex<usize>,
}

impl FindIndex for FakeFindIndex {
    fn find(
        &self,
        query: &Query,
        _under: Option<&Path>,
        _hidden: bool,
        _folders: bool,
        _max: usize,
        cancel: &AtomicBool,
    ) -> Option<Vec<Hit>> {
        if ["ailleurs", "introuvable"]
            .map(Query::parse)
            .contains(query)
        {
            return None;
        }
        if *query != Query::parse("rapport") {
            let end = Instant::now() + Duration::from_secs(10);
            while !cancel.load(Ordering::Relaxed) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(2));
            }
            *self.cancelled.lock().unwrap() += 1;
            return None;
        }
        let hit = |path: &str, is_dir: bool| Hit {
            rank: Rank::default(),
            path: PathBuf::from(path),
            is_dir,
            attrs: 0,
        };
        Some(vec![
            hit(r"D:\x\rapport.xyz", false),
            hit(r"D:\x\sous", true),
        ])
    }
}

/// A disk where a folder holds `ailleurs 1.txt` and the folder `lent`, that one
/// `ailleurs 2.txt` and the folder `bloque`, which takes 2 s to list and is empty. Under
/// `D:\grand`, every folder holds the folder `plus` and takes 20 ms to list: a walk never ends.
/// `D:\x\sous` holds [`MANY`] files, read in several batches at once, and four folders that do
/// not list: `refusé`, `verrou`, `nuage`, and `parti`, gone meanwhile.
pub(in crate::hub) struct SlowDisk;

/// The files of `D:\x\sous` for the walk: more than two of its batches.
const MANY: u64 = 450;

impl FindSource for SlowDisk {
    fn list(&self, dir: &Path) -> Result<Vec<Entry>, FindSkip> {
        let entries = |file: &str, sub: &str| {
            vec![
                Entry::new(file, EntryKind::File, 1, 1000, 0),
                Entry::new(sub, EntryKind::Dir, 0, 1000, attrs::DIRECTORY),
            ]
        };
        // (Utilisation du disque's tests: under `D:\grand`, a folder in a folder without end)
        if dir.starts_with(r"D:\grand") {
            std::thread::sleep(Duration::from_millis(20));
            return Ok(vec![Entry::new(
                "plus",
                EntryKind::Dir,
                0,
                1000,
                attrs::DIRECTORY,
            )]);
        }
        if dir == Path::new(r"D:\x\sous") {
            let mut all: Vec<Entry> = (0..MANY)
                .map(|i| Entry::new(&format!("n{i:03}.txt"), EntryKind::File, 1, 1000, 0))
                .collect();
            for sub in ["refusé", "verrou", "nuage", "parti"] {
                all.push(Entry::new(sub, EntryKind::Dir, 0, 1000, attrs::DIRECTORY));
            }
            return Ok(all);
        }
        match dir.file_name().and_then(|n| n.to_str()) {
            Some("refusé") => return Err(FindSkip::Refused),
            Some("verrou") => return Err(FindSkip::Locked),
            Some("nuage") => return Err(FindSkip::OnlineOnly),
            Some("parti") => return Err(FindSkip::Gone),
            _ => {}
        }
        if dir.ends_with("bloque") {
            std::thread::sleep(Duration::from_secs(2));
            return Ok(Vec::new());
        }
        Ok(if dir.ends_with("lent") {
            entries("ailleurs 2.txt", "bloque")
        } else {
            entries("ailleurs 1.txt", "lent")
        })
    }

    fn open_read(&self, _file: &Path) -> Result<Box<dyn std::io::Read + Send>, FindSkip> {
        Err(FindSkip::Gone)
    }

    fn members(
        &self,
        _file: &Path,
        _cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<Member>>, FindSkip> {
        Ok(None)
    }
}

fn indexed(text: &str) -> Advanced {
    let mut rule = Advanced::named(text, Places::Indexed);
    rule.folders = true;
    rule
}

impl Rig {
    /// Alt F7's search `rule` started from the active tab.
    fn find(&self, rule: Advanced) {
        self.hub.intent(move |core| {
            let mut fx = core.advanced_open(false);
            fx.merge(core.advanced_start(rule));
            fx
        });
    }

    /// Waits for a results tab, listed, whose status line satisfies `ok`.
    #[track_caller]
    fn results_until(&self, ok: impl Fn(&str) -> bool) -> Snapshot {
        self.until(|s| {
            let tab = &s.panes[0].tab;
            tab.listing == ListingState::Ready
                && tab.results.as_ref().is_some_and(|r| ok(&r.status))
        })
    }

    /// The rows of the active tab: name and size. A snapshot whose listing has since changed (its
    /// sizes read meanwhile) gives way to the snapshots after it, as the window does.
    #[track_caller]
    fn result_rows(&self, s: &Snapshot) -> Vec<(String, String)> {
        let mut newer: Option<Snapshot> = None;
        loop {
            let v = &newer.as_ref().unwrap_or(s).panes[0].tab;
            match self.hub.rows(v.id, v.generation, 0, 50) {
                Ok(page) => return page.rows.into_iter().map(|r| (r.0, r.2)).collect(),
                Err(Refusal::Stale) => newer = Some(self.until(|_| true)),
                Err(e) => panic!("{e:?}"),
            }
        }
    }

    /// Waits for a results tab whose status line satisfies `ok` and whose rows hold `name`: the
    /// line can come before the listing that brings the results (the list is listed again
    /// without being emptied meanwhile).
    #[track_caller]
    fn results_with(&self, ok: impl Fn(&str) -> bool, name: &str) -> Snapshot {
        loop {
            let s = self.results_until(&ok);
            if self.result_rows(&s).iter().any(|(n, _)| n.ends_with(name)) {
                return s;
            }
        }
    }

    fn cancelled(&self) -> usize {
        *self.find_index.cancelled.lock().unwrap()
    }

    /// Waits until the fake index saw `n` searches cancelled.
    fn until_cancelled(&self, n: usize) {
        let end = Instant::now() + Duration::from_secs(10);
        while self.cancelled() < n {
            assert!(Instant::now() < end, "the search was never stopped");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_search_started_fills_its_tab() {
    let r = rig(None);
    r.ready();
    r.find(indexed("rapport"));
    let s = r.results_with(|status| status.contains("trouvés dans l'index"), "rapport");
    let names: Vec<String> = r.result_rows(&s).into_iter().map(|(n, _)| n).collect();
    assert!(names.iter().any(|n| n.ends_with("rapport")), "{names:?}");
    assert!(names.iter().any(|n| n.ends_with("sous")), "{names:?}");
}

/// Ctrl B through the hub: the walk of Alt F7 reads the folder flat, its files and the folders
/// read reaching the gray line (spec of the flat view, decision 10).
#[test]
fn a_flat_view_reads_its_folder_through_the_walk() {
    let r = rig(None);
    r.ready();
    r.hub.intent(|core| core.act(Action::FlatView, 10, 1));
    // (`lent\bloque` takes 2 s: first the reading, then its end)
    let reading = r.until(|s| {
        s.panes[0]
            .tab
            .flat
            .as_ref()
            .is_some_and(|f| f.reading && f.status.starts_with("Lecture… "))
    });
    assert!(reading.panes[0].tab.results.is_none());
    let s = r.until(|s| {
        s.panes[0].tab.flat.as_ref().is_some_and(|f| !f.reading)
            && s.panes[0].tab.listing == ListingState::Ready
    });
    let f = s.panes[0].tab.flat.as_ref().unwrap();
    assert_eq!(
        f.status,
        "Vue à plat · 2 fichiers dans 3 dossiers · Ctrl B ou Retour arrière pour revenir"
    );
    let names: Vec<String> = r.result_rows(&s).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.iter().any(|n| n.ends_with("ailleurs 1")), "{names:?}");
    assert!(names.iter().any(|n| n.ends_with("ailleurs 2")), "{names:?}");
}

/// A flat view whose batches come faster than its pace (250 ms, spec decision 10): its end
/// lists every row, those held back included; and the folders that do not list reach the gray
/// line with their reason, the one gone meanwhile left out (decision 11).
#[test]
fn a_flat_view_lists_every_row_at_its_end_and_names_the_folders_skipped() {
    let r = rig(None);
    r.ready();
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(move |core| core.navigate(tab, r"D:\x\sous"));
    r.until(|s| {
        s.panes[0].tab.path == r"D:\x\sous" && s.panes[0].tab.listing == ListingState::Ready
    });
    r.hub.intent(|core| core.act(Action::FlatView, 10, 1));
    let s = r.until(|s| {
        let tab = &s.panes[0].tab;
        tab.flat.as_ref().is_some_and(|f| !f.reading)
            && tab.listing == ListingState::Ready
            && tab.row_count as u64 == MANY
    });
    let f = s.panes[0].tab.flat.as_ref().unwrap();
    assert_eq!(
        f.status,
        "Vue à plat · 450 fichiers dans 1 dossier · Ctrl B ou Retour arrière pour revenir"
    );
    assert_eq!(f.skipped.as_deref(), Some("3 dossiers illisibles, sautés"));
    let mut skipped: Vec<(String, String)> = f
        .skipped_folders
        .iter()
        .map(|d| {
            let name = Path::new(&d.path).file_name().unwrap().to_string_lossy();
            (name.into_owned(), d.reason.clone())
        })
        .collect();
    skipped.sort();
    assert_eq!(
        skipped,
        [
            ("nuage".to_string(), "en ligne seulement".to_string()),
            ("refusé".to_string(), "accès refusé".to_string()),
            (
                "verrou".to_string(),
                "utilisé par un autre programme".to_string()
            ),
        ]
    );
}

#[test]
fn escape_stops_the_search_with_its_line() {
    let r = rig(None);
    r.ready();
    r.find(indexed("lent"));
    r.results_until(|status| status.starts_with("Recherche"));
    r.hub.intent(|core| core.act(Action::SearchStop, 10, 1));
    r.results_until(|status| status.starts_with("Arrêtée"));
    // the finder was told: the index's search gave up
    r.until_cancelled(1);
}

#[test]
fn a_search_started_again_replaces_the_one_before() {
    let r = rig(None);
    r.ready();
    r.find(indexed("lent"));
    r.results_until(|status| status.starts_with("Recherche"));
    // « Rechercher » again from the results tab, another name
    r.find(indexed("rapport"));
    r.until_cancelled(1);
    // (the new search's results)
    let s = r.results_with(|status| status.contains("trouvés dans l'index"), "rapport");
    assert_eq!(s.panes[0].tabs.len(), 2, "the same results tab");
}

#[test]
fn the_sizes_of_results_from_the_index_are_read() {
    let r = rig(None);
    r.ready();
    r.find(indexed("rapport"));
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let s = r.results_until(|status| status.contains("trouvés dans l'index"));
        let rows = r.result_rows(&s);
        let size = rows
            .iter()
            .find(|(n, _)| n.ends_with("rapport"))
            .map(|(_, size)| size.clone())
            .unwrap_or_default();
        if size == "7\u{a0}o" {
            break;
        }
        assert!(Instant::now() < end, "the size never read: {rows:?}");
        r.hub.intent(|_| hold_core::state::Effects::default());
    }
    assert!(r.facts.reads.load(Ordering::SeqCst) >= 1);
}

#[test]
fn results_found_in_an_archive_reach_the_tab() {
    use std::sync::{Arc, mpsc};

    use hold_core::entry::{Entry, EntryKind};

    use crate::finder::{FindSink, Found};
    use crate::hub::FindTo;

    let r = rig(None);
    r.ready();
    // (a search of the index that runs until it is stopped: the results are handed by hand)
    let (tx, rx) = mpsc::channel();
    r.hub.intent(move |core| {
        let mut fx = core.advanced_open(false);
        fx.merge(core.advanced_start(indexed("attend")));
        tx.send((fx.find[0].tab, fx.find[0].run)).unwrap();
        fx
    });
    let (tab, run) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let sink = FindTo {
        me: Arc::downgrade(&r.hub.inner),
        unknown: Mutex::new(Vec::new()),
    };
    sink.found(
        tab,
        run,
        vec![
            Found {
                path: PathBuf::from(r"D:\x\docs.zip"),
                entry: Entry::new("facture.pdf", EntryKind::File, 42, 1, 0),
                inside: Some("2024/facture.pdf".into()),
            },
            Found {
                path: PathBuf::from(r"D:\x\a.pdf"),
                entry: Entry::new("a.pdf", EntryKind::File, 7, 1, 0),
                inside: None,
            },
        ],
    );
    let s = r.until(|s| {
        let t = &s.panes[0].tab;
        t.id == tab && t.row_count == 2 && t.listing == ListingState::Ready
    });
    let v = &s.panes[0].tab;
    let page = r.hub.rows(v.id, v.generation, 0, 10).unwrap();
    let names: Vec<&str> = page.rows.iter().map(|row| row.0.as_str()).collect();
    let at = names
        .iter()
        .position(|n| *n == "facture")
        .expect("the member's name");
    let folders = page.folders.expect("the Folder column");
    assert_eq!(folders[at][1], r"D:\x\docs.zip\2024");
    // (a member's size and date are the table's: not read again)
    assert_eq!(*sink.unknown.lock().unwrap(), Vec::<PathBuf>::new());
    r.hub.intent(move |core| core.tab_close(tab));
}

/// A rename in a results tab: its name is looked for in the result's folder off the intents
/// thread; taken, the field says so; free, the rename runs.
#[test]
fn a_rename_in_a_results_tab_looks_for_its_name_in_the_folder() {
    let r = rig(None);
    r.ready();
    r.find(indexed("rapport"));
    r.results_with(|status| status.contains("trouvés dans l'index"), "rapport");
    let commit = |name: &'static str| {
        r.hub.intent_wait(move |core| {
            let mut fx = Effects::default();
            if core.snapshot().panes[0].tab.rename.is_none() {
                for _ in 0..5 {
                    let at = core.snapshot().panes[0].tab.cursor_name.clone();
                    if at.is_some_and(|n| n.ends_with("rapport.xyz")) {
                        break;
                    }
                    fx.merge(core.act(Action::Down, 10, 1));
                }
                fx.merge(core.act(Action::RenameInPlace, 10, 1));
            }
            let tab = core.snapshot().panes[0].tab.id;
            fx.merge(core.rename_commit(tab, name, false));
            fx
        });
    };
    // taken: the refusal in the field, with the name found
    commit("PRIS.xyz");
    let s = r.until(|s| {
        s.panes[0]
            .tab
            .rename
            .as_ref()
            .is_some_and(|f| f.refusal.is_some())
    });
    let field = s.panes[0].tab.rename.clone().expect("still open");
    assert_eq!(
        field.refusal.as_deref(),
        Some("« Pris.xyz » existe déjà ici.")
    );
    let asked = r.ops.names_asked.lock().unwrap().clone();
    assert_eq!(
        asked,
        [(
            PathBuf::from(r"D:\x\PRIS.xyz"),
            Some("hold-rename-look".to_string())
        )]
    );
    assert!(r.ops.runs.lock().unwrap().is_empty(), "no rename");
    // free: the rename runs, the field closes
    commit("libre.xyz");
    r.until(|s| s.panes[0].tab.rename.is_none());
    let end = Instant::now() + Duration::from_secs(10);
    while r.ops.runs.lock().unwrap().is_empty() {
        assert!(Instant::now() < end, "the rename in time");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        r.ops.runs.lock().unwrap()[0].0,
        Work::Rename {
            from: PathBuf::from(r"D:\x\rapport.xyz"),
            to: PathBuf::from(r"D:\x\libre.xyz"),
        }
    );
}

#[test]
fn results_a_deletion_may_have_taken_are_looked_for_on_disk() {
    let r = rig(None);
    r.ready();
    let run = std::sync::Arc::new(Mutex::new(0));
    let ran = run.clone();
    r.hub.intent(move |core| {
        let mut fx = core.advanced_open(false);
        let started = core.advanced_start(indexed("rapport"));
        *ran.lock().unwrap() = started.find[0].run;
        fx.merge(started);
        fx
    });
    let s = r.results_until(|status| status.contains("trouvés dans l'index"));
    let tab = s.panes[0].tab.id;
    let run = *run.lock().unwrap();
    // (the fake disk says what had `rapport` in its name is gone, the rest is there)
    r.hub.intent(move |_| {
        let mut fx = Effects::default();
        fx.result_checks.push(hold_core::state::ResultCheckJob {
            tab,
            run,
            paths: vec![
                PathBuf::from(r"D:\x\rapport.xyz"),
                PathBuf::from(r"D:\x\sous"),
            ],
        });
        fx
    });
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let s = r.results_until(|_| true);
        let names: Vec<String> = r.result_rows(&s).into_iter().map(|(n, _)| n).collect();
        if names.len() == 1 {
            assert!(names[0].ends_with("sous"), "{names:?}");
            break;
        }
        assert!(Instant::now() < end, "the gone result left: {names:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

// ---- Ctrl F in the open folder ----

/// The field opened by Ctrl F on the active folder, `text` typed.
fn typed(r: &Rig, text: &str) {
    let text = text.to_string();
    r.hub.intent(move |core| {
        let mut fx = core.act(Action::SearchEverywhere, 10, 1);
        fx.merge(core.search_text(text));
        fx
    });
}

/// The names shown under the field, once its search ended with `n` results.
#[track_caller]
fn field_names(r: &Rig, n: usize) -> Vec<String> {
    let s = r.until(|s| {
        s.search
            .as_ref()
            .is_some_and(|v| v.total == n && v.index_line != "Recherche en cours…")
    });
    s.search.unwrap().rows.into_iter().map(|h| h.name).collect()
}

#[test]
fn a_folder_search_uses_the_index_when_it_covers_it() {
    let r = rig(None);
    r.ready();
    typed(&r, "rapport");
    // (ranked again: the index's own answer to Alt F7 has no rank kept)
    assert_eq!(field_names(&r, 2), ["rapport.xyz", "sous"]);
    assert!(
        r.search
            .told
            .lock()
            .unwrap()
            .iter()
            .all(|t| !matches!(t, super::search::Told::Search(..))),
        "the drives' index is not asked for everywhere"
    );
}

#[test]
fn a_new_letter_leaving_and_everywhere_stop_the_folder_s_search() {
    let r = rig(None);
    r.ready();
    // (the fake index holds any other name's search until it is cancelled)
    typed(&r, "lent");
    typed(&r, "lente");
    r.until_cancelled(1);
    r.hub.intent(|core| core.act(Action::SearchScope, 10, 1));
    r.until_cancelled(2);
    r.hub.intent(|core| core.act(Action::SearchScope, 10, 1));
    r.hub.intent(|core| core.search_leave());
    r.until_cancelled(3);
}

#[test]
fn a_hung_folder_does_not_hold_the_next_search() {
    let r = rig(None);
    r.ready();
    typed(&r, "lent");
    typed(&r, "rapport");
    assert_eq!(field_names(&r, 2).len(), 2);
}

#[test]
fn a_field_search_leaves_a_tab_s_alt_f7_running() {
    let r = rig(None);
    r.ready();
    r.find(indexed("lent"));
    r.until(|s| s.panes[0].tab.results.as_ref().is_some_and(|x| x.running));
    typed(&r, "rapport");
    field_names(&r, 2);
    assert_eq!(r.cancelled(), 0);
}

#[test]
fn a_folder_not_indexed_is_walked_then_says_nothing_was_found() {
    let r = rig(None);
    r.ready();
    typed(&r, "introuvable");
    let s = r.until(|s| s.search.as_ref().is_some_and(|v| v.empty_line.is_some()));
    let v = s.search.unwrap();
    assert_eq!(
        v.empty_line.as_deref(),
        Some("Aucun nom ne contient « introuvable » dans ce dossier.")
    );
    assert_eq!(v.excluded_line, None, "walked, not asked of the index");
}

#[test]
fn what_was_found_shows_while_the_walk_waits_on_a_slow_folder() {
    let r = rig(None);
    r.ready();
    typed(&r, "ailleurs");
    let s = r.until(|s| s.search.as_ref().is_some_and(|v| v.total == 2));
    assert_eq!(s.search.unwrap().index_line, "Recherche en cours…");
}
