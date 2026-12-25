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
            ("a.txt".to_string(), Sign::Right),
            ("b.txt".to_string(), Sign::Right),
            ("rapport.xyz".to_string(), Sign::Right),
            ("sous".to_string(), Sign::Right),
            ("setup.exe".to_string(), Sign::Left),
        ]
    );
    // a slice further on, and another window's none
    assert_eq!(r.hub.compare_lines(view.id, 4, 10).unwrap().lines.len(), 1);
    assert!(r.hub.compare_lines(view.id + 1, 0, 10).is_none());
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
