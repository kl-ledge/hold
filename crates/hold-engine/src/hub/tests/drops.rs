//! A drop onto Hold through the hub (lot 8, PR 14): which paths are folders is read off the
//! window's thread, then the copy queue runs it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use hold_core::dnd::{DropEffect, DropKeys};
use hold_core::ops::{Mode, Work};
use hold_core::state::DropHint;

use super::rig;

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn until(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < end, "{what} in time");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_drop_learns_its_folders_off_the_window_s_thread_and_runs_in_the_queue() {
    let r = rig(None);
    let tab = r.ready().panes[0].tab.id;
    // (the fake disk's folders: D:\x\sous is one, D:\x\a.txt is not)
    let paths = vec![p(r"D:\x\sous"), p(r"D:\x\a.txt")];
    let keys = DropKeys::default();
    let hint = r
        .hub
        .drop_hint(tab, Some(p(r"D:\programmes")), &paths, keys);
    assert_eq!(
        hint,
        DropHint::Will {
            effect: DropEffect::Move,
            label: "Déplacer dans programmes".into(),
        }
    );
    r.hub
        .drop_files(tab, Some(p(r"D:\programmes")), paths, keys);
    until("the drop's move", || !r.ops.runs.lock().unwrap().is_empty());
    let runs = r.ops.runs.lock().unwrap().clone();
    let Work::Transfer {
        mode,
        sources,
        dest,
        ..
    } = &runs[0].0
    else {
        panic!("a move: {runs:?}");
    };
    assert_eq!(*mode, Mode::Move);
    assert_eq!(*dest, p(r"D:\programmes"));
    let kinds: Vec<(&str, bool)> = sources
        .iter()
        .map(|s| (s.name.as_str(), s.is_dir))
        .collect();
    assert_eq!(kinds, [("sous", true), ("a.txt", false)]);
    assert_ne!(
        runs[0].1.as_deref(),
        Some("hold-drop"),
        "the copy runs in the queue, not on the drop's thread"
    );
    r.until(|s| {
        s.panes[0].tab.alert.as_ref().map(|a| a.text())
            == Some("Déplacement lancé : il passe par la file des copies. Ctrl Z l'annule.".into())
    });
}
