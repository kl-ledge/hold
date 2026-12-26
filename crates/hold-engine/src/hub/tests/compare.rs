//! « Comparer les dossiers » through the hub (lot 8): the comparison runs on its own thread
//! over the fake disk, its lines reach the state by batches and come back by slices.

use std::sync::mpsc;

use hold_core::compare::Sign;
use hold_core::keymap::Action;
use hold_core::settings::{PaneSession, Session, Settings, TabSession};

use super::{Rig, rig_on};
use crate::hub::FRAME;

fn pane(path: &str) -> PaneSession {
    PaneSession {
        tabs: vec![TabSession {
            path: path.into(),
            sort: Default::default(),
            view: Default::default(),
            locked: false,
            group_by: Default::default(),
        }],
        active: 0,
    }
}

/// The two panes on `left` and `right`, both listed.
fn two(left: &str, right: &str) -> Rig {
    let settings = Settings {
        session: Session {
            panes: vec![pane(left), pane(right)],
            active_pane: 0,
            split: true,
        },
        ..Settings::default()
    };
    rig_on(settings, None, FRAME, None)
}

#[test]
fn the_comparison_runs_off_the_window_and_its_lines_come_by_slices() {
    let r = two(r"D:\x", r"D:\programmes");
    r.ready();
    r.hub.intent(|core| core.act(Action::CompareFolders, 10, 1));
    let s = r.until(|s| s.compare.as_ref().is_some_and(|c| c.end.is_some()));
    let view = s.compare.unwrap();
    assert_eq!(view.busy, None);
    assert_eq!(view.alert, None);
    let lines = r.hub.compare_lines(view.id, 0, 100).expect("the window");
    assert_eq!(lines.total, 5);
    let names: Vec<(String, Sign)> = lines
        .lines
        .iter()
        .map(|l| {
            let side = l.left.as_ref().or(l.right.as_ref()).unwrap();
            (side.name.clone(), l.base)
        })
        .collect();
    assert_eq!(
        names,
        [
            // (by name, folders first, as the panes: decision 142)
            ("sous".to_string(), Sign::Right),
            ("a.txt".to_string(), Sign::Right),
            ("b.txt".to_string(), Sign::Right),
            ("rapport.xyz".to_string(), Sign::Right),
            ("setup.exe".to_string(), Sign::Left),
        ]
    );
    // a slice further on, and another window's none
    assert_eq!(r.hub.compare_lines(view.id, 4, 10).unwrap().lines.len(), 1);
    assert!(r.hub.compare_lines(view.id + 1, 0, 10).is_none());
}

/// « Comparer deux fichiers » (PR 34): the files are read off the window, on the real disk,
/// where the fake disk's are not: the answer reaches the screen, which stops reading.
#[test]
fn the_two_files_are_read_off_the_window() {
    let r = two(r"D:\x", r"D:\programmes");
    r.ready();
    r.hub.intent(|core| {
        // `a.txt` on the left, `setup.exe` on the right
        let mut fx = core.act(Action::Down, 10, 1);
        fx.merge(core.act(Action::Down, 10, 1));
        fx.merge(core.act(Action::OtherPane, 10, 1));
        fx.merge(core.act(Action::Down, 10, 1));
        fx.merge(core.act(Action::CompareFiles, 10, 1));
        fx
    });
    let s = r.until(|s| {
        s.compare_files
            .as_ref()
            .is_some_and(|c| c.state == hold_core::state::CompareFilesState::Verdict)
    });
    let view = s.compare_files.unwrap();
    assert_eq!(view.title, "Comparer les fichiers : a.txt et setup.exe");
    let verdict = view.verdict.unwrap();
    assert_eq!(verdict.title, None);
    assert_eq!(
        verdict.text,
        "Lecture impossible : « a.txt », à gauche, est introuvable."
    );
    assert!(r.hub.compare_files_lines(view.id, 0, 10).is_none());
    // « Enregistrer » waits for the intents sent before it (dev-front, PR 34b): here the
    // screen's closing, behind an intent that holds the queue
    let id = view.id;
    let left = hold_core::state::FileSide::Left;
    assert_eq!(
        r.hub.compare_files_save(id, left, false),
        hold_core::state::CompareFilesSaved::Refused {
            reason: "« a.txt », à gauche, n'est pas du texte.".into()
        }
    );
    r.hub.intent(|_| {
        std::thread::sleep(std::time::Duration::from_millis(300));
        hold_core::state::Effects::default()
    });
    r.hub.intent(move |core| core.compare_files_close(id));
    assert_eq!(
        r.hub.compare_files_save(id, left, false),
        hold_core::state::CompareFilesSaved::Refused {
            reason: hold_core::state::SAVE_CLOSED.into()
        }
    );
}

#[test]
fn an_unreadable_root_reaches_the_alert_line() {
    let r = two(r"D:\x", r"D:\interdit");
    r.until(|s| s.panes[0].tab.listing == hold_core::snapshot::ListingState::Ready);
    r.hub.intent(|core| core.act(Action::CompareFolders, 10, 1));
    let s = r.until(|s| s.compare.as_ref().is_some_and(|c| c.end.is_some()));
    let view = s.compare.unwrap();
    assert!(view.alert.is_some(), "{view:?}");
    assert_eq!(r.hub.compare_lines(view.id, 0, 10).unwrap().total, 0);
}

#[test]
fn arreter_stops_the_comparison_and_keeps_out_what_it_finds_after() {
    let r = two(r"D:\x", r"D:\programmes");
    r.ready();
    let (open, gate) = mpsc::channel();
    *r.disk.gate.lock().unwrap() = Some(gate);
    // (the left root waits between its two batches)
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(move |core| core.navigate(tab, r"D:\grand"));
    r.until(|s| s.panes[0].tab.received == 300);
    open.send(()).unwrap();
    r.ready();
    r.hub.intent(|core| core.act(Action::CompareFolders, 10, 1));
    let s = r.until(|s| s.compare.as_ref().is_some_and(|c| c.busy.is_some()));
    let id = s.compare.unwrap().id;
    r.hub.intent(move |core| core.compare_stop(id));
    let s = r.until(|s| s.compare.as_ref().is_some_and(|c| c.end.is_some()));
    assert!(s.compare.unwrap().end.unwrap().stopped);
    open.send(()).unwrap();
    r.settle(std::time::Duration::from_millis(300));
    let view = r.hub.snapshot().compare.unwrap();
    assert!(view.end.unwrap().stopped, "the late end is not heard");
    assert_eq!(
        r.hub.compare_lines(id, 0, 10).unwrap().total,
        0,
        "nothing found after « Arrêter »"
    );
}

/// « Synchroniser » through the hub: the confirmation waits for the recycle bin's word, then one
/// operation, one `Work::Sync`, reaches the disk with every copy of the lines, each into its own
/// folder; the window closes.
#[test]
fn synchroniser_sends_one_sync_with_the_lines_copies() {
    use hold_core::ops::{SyncCopy, Work};

    let r = two(r"D:\x", r"D:\programmes");
    r.ready();
    r.hub.intent(|core| core.act(Action::CompareFolders, 10, 1));
    let s = r.until(|s| s.compare.as_ref().is_some_and(|c| c.end.is_some()));
    let id = s.compare.unwrap().id;
    r.hub.intent(move |core| core.compare_sync(id));
    let s = r.until(|s| {
        let confirm = s.compare.as_ref().and_then(|c| c.confirm.as_ref());
        confirm.is_some_and(|c| !c.checking && c.can_go)
    });
    let confirm = s.compare.unwrap().confirm.unwrap();
    assert_eq!(confirm.button, "Synchroniser");
    assert!(confirm.bin.is_none());
    r.hub.intent(move |core| core.compare_sync_go(id));
    r.until(|s| s.compare.is_none());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let syncs = loop {
        let runs = r.ops.runs.lock().unwrap().clone();
        let syncs: Vec<Work> = (runs.into_iter())
            .map(|(w, _)| w)
            .filter(|w| matches!(w, Work::Sync { .. }))
            .collect();
        if !syncs.is_empty() || std::time::Instant::now() > deadline {
            break syncs;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let [Work::Sync { copies, bin, .. }] = syncs.as_slice() else {
        panic!("one synchronisation: {syncs:?}");
    };
    assert!(bin.is_empty());
    let copied: Vec<(String, String)> = (copies.iter())
        .map(|SyncCopy { source, dest }| {
            let source = source.path.to_string_lossy().into_owned();
            (source, dest.to_string_lossy().into_owned())
        })
        .collect();
    let to = |from: &str, dest: &str| (from.to_string(), dest.to_string());
    assert_eq!(
        copied,
        [
            to(r"D:\x\sous", r"D:\programmes"),
            to(r"D:\x\a.txt", r"D:\programmes"),
            to(r"D:\x\b.txt", r"D:\programmes"),
            to(r"D:\x\rapport.xyz", r"D:\programmes"),
            to(r"D:\programmes\setup.exe", r"D:\x"),
        ]
    );
    // (and nothing deleted, for good or not)
    let runs = r.ops.runs.lock().unwrap();
    assert!(
        !runs
            .iter()
            .any(|(w, _)| matches!(w, Work::Delete { .. } | Work::Recycle { .. }))
    );
}
