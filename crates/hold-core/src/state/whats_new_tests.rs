//! « Quoi de neuf » in the state: when the page opens, what closing it keeps, and the
//! version seen in the settings.

use super::agent_ops_tests::copy;
use super::*;
use crate::keymap::Action;
use crate::ops::view::DialogKind;
use crate::whats_new::{Feature, Notes, Origin};

fn notes(version: &str) -> Notes {
    Notes {
        version: version.to_string(),
        features: vec![Feature {
            id: "exemple".to_string(),
            seconds: 10,
            title: "Titre".to_string(),
            text: "Texte.".to_string(),
        }],
    }
}

/// Two panes, the version `seen` kept in the settings.
fn core(seen: Option<&str>) -> Core {
    let settings = Settings {
        session: Session {
            split: true,
            ..Session::default()
        },
        last_seen_version: seen.map(str::to_string),
        ..Settings::default()
    };
    Core::new(settings, r"D:\x".into(), Env::plain())
}

/// A Hold 0.13.0 that reads `seen`, not started yet.
fn updated(seen: Option<&str>, origin: Origin) -> Core {
    let mut core = core(seen);
    core.whats_new_from(&[notes("0.13.0"), notes("0.12.0")], "0.13.0", origin);
    core
}

/// The page open on 0.13.0 over 0.12.0.
fn opened() -> Core {
    let mut core = updated(Some("0.12.0"), Origin::Kept);
    core.start();
    core
}

fn open(core: &Core) -> Option<Vec<String>> {
    let open = core.snapshot().whats_new.open?;
    Some(open.notes.into_iter().map(|n| n.version).collect())
}

fn seen(core: &Core) -> Option<String> {
    core.settings().last_seen_version
}

#[test]
fn nothing_opens_without_the_notes() {
    let mut core = core(Some("0.12.0"));
    core.start();
    assert_eq!(open(&core), None);
    assert_eq!(core.snapshot().whats_new.latest, None);
    assert_eq!(seen(&core).as_deref(), Some("0.12.0"));
}

#[test]
fn nothing_opens_before_the_window() {
    let core = updated(Some("0.12.0"), Origin::Kept);
    assert_eq!(open(&core), None);
    assert_eq!(core.snapshot().whats_new.latest, Some(notes("0.13.0")));
    assert_eq!(seen(&core).as_deref(), Some("0.12.0"));
}

#[test]
fn the_start_opens_it_once() {
    let mut core = opened();
    assert_eq!(open(&core), Some(vec!["0.13.0".to_string()]));
    assert_eq!(core.snapshot().whats_new.open.unwrap().from, None);
    let _ = core.whats_new_close(false);
    core.start();
    assert_eq!(open(&core), None);
}

#[test]
fn an_update_without_notes_is_marked_at_the_start() {
    let mut core = core(Some("0.13.0"));
    core.whats_new_from(&[notes("0.13.0")], "0.13.1", Origin::Kept);
    assert_eq!(seen(&core).as_deref(), Some("0.13.0"));
    core.start();
    assert_eq!(open(&core), None);
    assert_eq!(seen(&core).as_deref(), Some("0.13.1"));
}

/// A hidden Hold reads its file again before its window opens: the start decides from what
/// the file says then.
#[test]
fn the_start_decides_from_the_version_of_that_moment() {
    for installed in ["0.13.0", "0.13.1"] {
        let mut core = core(Some("0.12.0"));
        let all: &[Notes] = if installed == "0.13.0" {
            &[notes("0.13.0")]
        } else {
            &[]
        };
        core.whats_new_from(all, installed, Origin::Kept);
        let mut read = core.settings();
        read.last_seen_version = Some("0.14.0".to_string());
        let _ = core.reload_settings(Some(core.settings()), read, Vec::new());
        core.start();
        assert_eq!(open(&core), None, "{installed}");
        assert_eq!(seen(&core).as_deref(), Some("0.14.0"), "{installed}");
    }
}

#[test]
fn a_run_told_to_wait_opens_and_marks_nothing() {
    for installed in ["0.13.0", "0.13.1"] {
        let mut core = core(Some("0.12.0"));
        let all: &[Notes] = if installed == "0.13.0" {
            &[notes("0.13.0")]
        } else {
            &[]
        };
        core.whats_new_from(all, installed, Origin::Kept);
        core.whats_new_wait();
        core.start();
        assert_eq!(open(&core), None, "{installed}");
        assert_eq!(seen(&core).as_deref(), Some("0.12.0"), "{installed}");
    }
}

#[test]
fn waiting_after_the_start_leaves_the_page_open() {
    let mut core = opened();
    core.whats_new_wait();
    assert_eq!(open(&core), Some(vec!["0.13.0".to_string()]));
}

#[test]
fn a_first_run_is_marked_even_hidden() {
    for origin in [Origin::FirstRun, Origin::SetAside] {
        let core = updated(None, origin);
        assert_eq!(seen(&core).as_deref(), Some("0.13.0"), "{origin:?}");
        assert_eq!(open(&core), None);
    }
}

#[test]
fn settings_not_kept_stay_as_they_are() {
    let mut core = updated(None, Origin::NotKept);
    core.start();
    assert_eq!(open(&core), None);
    assert_eq!(seen(&core), None);
}

#[test]
fn closing_keeps_the_version() {
    let mut core = opened();
    let _ = core.whats_new_close(true);
    assert_eq!(open(&core), None);
    assert_eq!(seen(&core).as_deref(), Some("0.13.0"));
}

#[test]
fn closing_unchecked_shows_it_again() {
    let mut core = opened();
    let _ = core.whats_new_close(false);
    assert_eq!(open(&core), None);
    assert_eq!(seen(&core).as_deref(), Some("0.12.0"));
}

#[test]
fn closing_twice_changes_nothing() {
    let mut core = opened();
    let _ = core.whats_new_close(false);
    let _ = core.whats_new_close(true);
    assert_eq!(seen(&core).as_deref(), Some("0.12.0"));
}

/// The settings file was edited while the page was open: closing never lowers what it says.
#[test]
fn closing_never_lowers_the_version() {
    let mut core = opened();
    let mut read = core.settings();
    read.last_seen_version = Some("0.14.0".to_string());
    let _ = core.reload_settings(Some(core.settings()), read, Vec::new());
    assert_eq!(seen(&core).as_deref(), Some("0.14.0"));
    let _ = core.whats_new_close(true);
    assert_eq!(seen(&core).as_deref(), Some("0.14.0"));
}

/// A file Hold could not read at start and reads later keeps its version at the next save.
#[test]
fn a_file_read_at_last_keeps_its_version() {
    let mut core = updated(None, Origin::NotKept);
    let read = Settings {
        last_seen_version: Some("0.12.0".to_string()),
        ..core.settings()
    };
    let _ = core.reload_settings(None, read, Vec::new());
    assert_eq!(seen(&core).as_deref(), Some("0.12.0"));
}

#[test]
fn no_key_reaches_the_panes() {
    let mut core = opened();
    let before = core.snapshot().active_pane;
    let _ = core.act(Action::OtherPane, 10, 1);
    assert_eq!(core.snapshot().active_pane, before);
    let _ = core.whats_new_close(true);
    let _ = core.act(Action::OtherPane, 10, 1);
    assert_ne!(core.snapshot().active_pane, before);
}

/// Alt F4 on the page, or the taskbar's close: Hold ends, and the page comes back at the next start.
#[test]
fn hold_quits_with_the_page_open() {
    let mut core = opened();
    assert!(core.act(Action::Quit, 0, 1).quit);
    assert_eq!(open(&core), Some(vec!["0.13.0".to_string()]));
    assert_eq!(seen(&core).as_deref(), Some("0.12.0"));
}

#[test]
fn quitting_with_the_page_open_asks_for_the_work_under_way() {
    let mut core = opened();
    let agent = core.agent_joined("claude-code");
    let _ = core.agent_start(agent, copy("a.txt", r"E:\S"), true);
    assert!(!core.act(Action::Quit, 0, 1).quit);
    assert_eq!(core.snapshot().dialog.unwrap().kind, DialogKind::Quit);
    assert_eq!(open(&core), Some(vec!["0.13.0".to_string()]));
    let _ = core.dialog_cancel(core.dialog_shown());
    assert_eq!(core.snapshot().dialog, None);
    assert_eq!(open(&core), Some(vec!["0.13.0".to_string()]));
}
