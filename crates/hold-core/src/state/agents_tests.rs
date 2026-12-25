//! The agents in the state: their names, and what `status` tells them.

use std::path::{Path, PathBuf};

use super::tests::{Feed, dir, file, listed, tab_view};
use super::*;
use crate::agents::protocol::DriveInfo;
use crate::drive::{Drive, DriveKind};
use crate::keymap::Action;
use crate::search::RootState;

fn names(core: &Core) -> Vec<&str> {
    core.agents.joined.iter().map(|a| a.name.as_str()).collect()
}

fn drive(letter: char, kind: DriveKind, total: u64) -> Drive {
    Drive {
        root: format!(r"{letter}:\").into(),
        letter,
        kind,
        total,
        free: total / 4,
        ..Drive::wsl()
    }
}

#[test]
fn two_clients_of_one_name_are_numbered() {
    let mut core = listed(r"D:\x", vec![]);
    let first = core.agent_joined("claude-code");
    let second = core.agent_joined("claude-code");
    core.agent_joined("codex");
    assert_ne!(first, second);
    assert_eq!(names(&core), ["claude-code", "claude-code 2", "codex"]);
    // one that left leaves its name to the next, never its number
    core.agent_left(first);
    let third = core.agent_joined("claude-code");
    assert!(third != first && third != second);
    assert_eq!(names(&core), ["claude-code 2", "codex", "claude-code"]);
}

#[test]
fn status_gives_the_marked_entries_only() {
    let mut core = listed(
        r"D:\x",
        vec![dir("sous"), file("a.txt", 1), file("b.txt", 1)],
    );
    core.act(Action::Down, 10, 1);
    assert_eq!(tab_view(&core).cursor, 1, "the cursor is on an entry");
    assert_eq!(core.agent_status().panes[0].marked, Vec::<String>::new());
    let (p, t) = core.active();
    core.tab_mut(p, t).marks.set(0, true);
    core.tab_mut(p, t).marks.set(2, true);
    assert_eq!(
        core.agent_status().panes[0].marked,
        [r"D:\x\sous", r"D:\x\b.txt"]
    );
}

#[test]
fn status_gives_the_first_marked_and_counts_them_all() {
    let entries = |n: usize| (0..n).map(|i| file(&format!("f{i:04}"), 1)).collect();
    let marked = |n: usize| {
        let mut core = listed(r"D:\x", entries(n));
        core.act(Action::MarkAll, 10, 1);
        core.agent_status().panes.remove(0)
    };
    let pane = marked(1000);
    assert_eq!((pane.marked.len(), pane.marked_total), (1000, 1000));
    let pane = marked(1001);
    assert_eq!((pane.marked.len(), pane.marked_total), (1000, 1001));
    assert_eq!(pane.marked[0], r"D:\x\f0000");
    assert_eq!(pane.marked[999], r"D:\x\f0999");
}

/// Before the drives are read, nothing says what a search leaves out.
#[test]
fn what_the_index_leaves_out_is_not_known_before_the_drives() {
    let mut core = listed(r"D:\x", vec![]);
    assert_eq!(core.agent_not_indexed(None), None);
    let under = Path::new(r"D:\x");
    assert_eq!(
        core.agent_not_indexed(Some(under)),
        Some(vec![r"D:\".into()])
    );
    core.set_drives(vec![drive('D', DriveKind::Fixed, 0)]);
    assert_eq!(core.agent_not_indexed(None), Some(vec![r"D:\".into()]));
    core.on_index_state(vec![(PathBuf::from(r"D:\"), RootState::Ready)]);
    assert_eq!(core.agent_not_indexed(None), Some(vec![]));
}

#[test]
fn status_gives_each_pane_s_folder() {
    let mut core = listed(r"D:\x", vec![]);
    let folders = |core: &Core| -> Vec<(String, bool)> {
        let panes = core.agent_status().panes.into_iter();
        panes.map(|p| (p.folder, p.active)).collect()
    };
    assert_eq!(folders(&core), [(r"D:\x".to_string(), true)]);
    core.act(Action::TwoPanes, 10, 1);
    core.act(Action::OtherPane, 10, 1);
    let tab = tab_view(&core).id;
    let fx = core.navigate(tab, r"E:\photos");
    Feed::of(&fx).batch(&mut core, vec![], true);
    assert_eq!(
        folders(&core),
        [
            (r"D:\x".to_string(), false),
            (r"E:\photos".to_string(), true)
        ]
    );
}

#[test]
fn status_gives_the_drives_and_whether_the_index_covers_them() {
    let mut core = listed(r"D:\x", vec![]);
    core.set_drives(vec![
        drive('C', DriveKind::Fixed, 400),
        drive('D', DriveKind::Fixed, 0),
        drive('E', DriveKind::Removable, 8),
    ]);
    core.on_index_state(vec![
        (PathBuf::from(r"C:\"), RootState::Ready),
        (PathBuf::from(r"D:\"), RootState::Building { percent: None }),
    ]);
    let info = |root: &str, free, total, indexed| DriveInfo {
        root: root.into(),
        free,
        total,
        indexed,
    };
    assert_eq!(
        core.agent_status().drives,
        [
            info(r"C:\", Some(100), Some(400), true),
            info(r"D:\", None, None, false),
            info(r"E:\", Some(2), Some(8), false),
        ]
    );
    // everywhere: the fixed drives; under a folder: its own drive, whatever it is
    assert_eq!(core.agent_not_indexed(None), Some(vec![r"D:\".into()]));
    let under = |path: &str| core.agent_not_indexed(Some(Path::new(path))).unwrap();
    assert_eq!(under(r"C:\a"), Vec::<String>::new());
    assert_eq!(under(r"E:\a"), [r"E:\"]);
    assert_eq!(under(r"\\nas\photos\a"), [r"\\nas\photos"]);
}
