//! The clipboard, the right-click menu and the kept folder sizes through the hub (lot 3,
//! task 8), with a fake clipboard and fake menus.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hold_core::ctxmenu::{HoldAction, MenuFor};
use hold_core::keymap::Action;
use hold_core::ops::{Done, Mode, Outcome, Work};
use hold_core::state::{MenuAt, MenuChoice, MenuJob, MenuTarget, PropertiesJob};

use super::{rig, rig_full};
use crate::clip::ClipSource;
use crate::hub::FRAME;
use crate::menu::MenuSource;

fn thread() -> Option<String> {
    std::thread::current().name().map(String::from)
}

/// What a fake clipboard was asked, with the thread's name.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::hub) enum Asked {
    Files(Vec<PathBuf>, bool),
    Text(String),
    Read,
    Clear,
}

/// Files on the fake clipboard, each with whether it is a folder, and whether cut.
type Held = (Vec<(PathBuf, bool)>, bool);

/// A clipboard that notes what it is asked, and holds `held` for a paste.
#[derive(Default)]
pub(in crate::hub) struct FakeClip {
    asked: Mutex<Vec<(Asked, Option<String>)>>,
    held: Mutex<Option<Held>>,
    /// Another program holds the clipboard: texts are refused.
    busy: AtomicBool,
}

impl FakeClip {
    fn asked(&self) -> Vec<Asked> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .map(|(a, _)| a.clone())
            .collect()
    }

    fn note(&self, a: Asked) {
        self.asked.lock().unwrap().push((a, thread()));
    }
}

impl ClipSource for FakeClip {
    fn set_files(&self, paths: &[PathBuf], cut: bool) -> Result<(), String> {
        self.note(Asked::Files(paths.to_vec(), cut));
        *self.held.lock().unwrap() =
            Some((paths.iter().map(|p| (p.clone(), false)).collect(), cut));
        Ok(())
    }

    fn set_text(&self, text: &str) -> Result<(), String> {
        self.note(Asked::Text(text.to_string()));
        if self.busy.load(Ordering::SeqCst) {
            return Err("busy".into());
        }
        Ok(())
    }

    fn files(&self) -> Option<(Vec<(PathBuf, bool)>, bool)> {
        self.note(Asked::Read);
        self.held.lock().unwrap().clone()
    }

    fn clear(&self) -> Result<(), String> {
        self.note(Asked::Clear);
        *self.held.lock().unwrap() = None;
        Ok(())
    }

    fn can_paste(&self) -> bool {
        self.held.lock().unwrap().is_some()
    }
}

/// Menus that note what they show, with the thread's name, and answer `choice`.
pub(in crate::hub) struct FakeMenus {
    shown: Mutex<Vec<(MenuJob, Option<String>)>>,
    properties: Mutex<Vec<PropertiesJob>>,
    choice: Mutex<MenuChoice>,
}

impl Default for FakeMenus {
    fn default() -> Self {
        Self {
            shown: Mutex::default(),
            properties: Mutex::default(),
            choice: Mutex::new(MenuChoice::Done),
        }
    }
}

impl MenuSource for FakeMenus {
    fn show(&self, job: &MenuJob) -> MenuChoice {
        self.shown.lock().unwrap().push((job.clone(), thread()));
        *self.choice.lock().unwrap()
    }

    fn properties(&self, job: &PropertiesJob) {
        self.properties.lock().unwrap().push(job.clone());
    }
}

/// Waits until `ok`, 10 s at most.
fn until(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < end, "{what} in time");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

/// `D:\x`'s rows: `..`, sous, a.txt, b.txt, rapport.xyz.
const A_TXT: u32 = 2;
const SOUS: u32 = 1;

#[test]
fn copy_and_paste_go_through_the_clipboard_thread() {
    let r = rig(None);
    r.ready();
    r.hub.intent(|core| {
        let mut fx = core.act(Action::Down, 10, 1);
        fx.merge(core.act(Action::Down, 10, 1)); // a.txt
        fx.merge(core.act(Action::ClipCopy, 10, 1));
        fx
    });
    until("the copy", || !r.clip.asked().is_empty());
    assert_eq!(
        r.clip.asked()[0],
        Asked::Files(vec![p(r"D:\x\a.txt")], false)
    );
    assert_eq!(
        r.clip.asked.lock().unwrap()[0].1.as_deref(),
        Some("hold-clip"),
        "on the clipboard's thread"
    );
    // another program's files, pasted: a copy into the folder, off the intents' thread
    *r.clip.held.lock().unwrap() = Some((vec![(p(r"E:\photos\un.jpg"), false)], false));
    r.hub.intent(|core| core.act(Action::ClipPaste, 10, 1));
    until("the paste's copy", || {
        !r.ops.runs.lock().unwrap().is_empty()
    });
    let runs = r.ops.runs.lock().unwrap().clone();
    assert!(
        matches!(&runs[0].0, Work::Transfer { mode: Mode::Copy, dest, .. } if *dest == p(r"D:\x")),
        "{runs:?}"
    );
    // Ctrl Shift C: the text
    r.hub.intent(|core| core.act(Action::CopyPath, 10, 1));
    until("the path", || {
        r.clip.asked().contains(&Asked::Text(r"D:\x\a.txt".into()))
    });
    r.until(|s| s.copied.is_some());
}

#[test]
fn a_path_the_clipboard_refuses_is_said_above_the_list() {
    let r = rig(None);
    r.ready();
    r.clip.busy.store(true, Ordering::SeqCst);
    r.hub.intent(|core| core.act(Action::CopyPath, 10, 1));
    let s = r.until(|s| s.panes[0].tab.alert.is_some());
    assert_eq!(s.copied, None);
}

#[test]
fn a_pasted_cut_empties_the_clipboard_once_done() {
    let r = rig(None);
    r.ready();
    r.ops.behave(|_, _| Outcome {
        done: vec![Done::Moved {
            from: PathBuf::from(r"E:\un.jpg"),
            to: PathBuf::from(r"D:\x\un.jpg"),
        }],
        ..Outcome::default()
    });
    *r.clip.held.lock().unwrap() = Some((vec![(p(r"E:\un.jpg"), false)], true));
    r.hub.intent(|core| core.act(Action::ClipPaste, 10, 1));
    until("the clipboard emptied", || {
        r.clip.asked().contains(&Asked::Clear)
    });
    let runs = r.ops.runs.lock().unwrap().clone();
    assert!(matches!(
        &runs[0].0,
        Work::Transfer {
            mode: Mode::Move,
            ..
        }
    ));
}

#[test]
fn a_menu_is_shown_off_the_intents_thread_and_its_row_does_hold_s_action() {
    let r = rig(None);
    let s = r.ready();
    let (tab, generation) = (s.panes[0].tab.id, s.panes[0].tab.generation);
    *r.menus.choice.lock().unwrap() = MenuChoice::Hold(HoldAction::Copy);
    r.hub
        .intent(move |core| core.context_menu(tab, generation, MenuAt::Row(A_TXT), Some((10, 20))));
    until("the copy chosen", || {
        r.clip
            .asked()
            .contains(&Asked::Files(vec![p(r"D:\x\a.txt")], false))
    });
    let shown = r.menus.shown.lock().unwrap().clone();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].0.menu_for, MenuFor::File);
    assert_eq!(shown[0].0.at, Some((10, 20)));
    assert_eq!(shown[0].1.as_deref(), Some("hold-menu"));
    // the folder's menu: « Coller » as the clipboard says (it holds a.txt now)
    *r.menus.choice.lock().unwrap() = MenuChoice::Done;
    let generation = r.hub.snapshot().panes[0].tab.generation;
    r.hub
        .intent(move |core| core.context_menu(tab, generation, MenuAt::Background, None));
    until("the folder's menu", || {
        r.menus.shown.lock().unwrap().len() == 2
    });
    let job = r.menus.shown.lock().unwrap()[1].0.clone();
    assert_eq!(job.target, MenuTarget::Background(p(r"D:\x")));
    assert!(matches!(
        job.menu_for,
        MenuFor::Background {
            can_paste: true,
            ..
        }
    ));
    // Alt Enter: the properties
    r.hub.intent(|core| core.act(Action::Properties, 10, 1));
    until("the properties", || {
        !r.menus.properties.lock().unwrap().is_empty()
    });
    assert_eq!(
        r.menus.properties.lock().unwrap()[0].target,
        MenuTarget::Items(vec![p(r"D:\x\a.txt")])
    );
}

#[test]
fn kept_sizes_are_read_at_start_shown_checked_and_written_back() {
    let dir = std::env::temp_dir().join(format!("hold-hub-kept-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join("sizes.json");
    let mut table = hold_core::sizes_cache::KeptSizes::default();
    table.keep(&p(r"D:\x\sous"), 5, false, 1);
    table.keep(&p(r"E:\ailleurs"), 7, false, 1);
    hold_core::sizes_cache::save(&file, &table.entries()).unwrap();
    let r = rig_full(None, FRAME, Some(file.clone()));
    let s = r.ready();
    let tab = s.panes[0].tab.id;
    let size_of_sous = || {
        let v = r.hub.snapshot().panes[0].tab.clone();
        r.hub
            .rows(tab, v.generation, SOUS, 1)
            .ok()
            .map(|p| p.rows[0].2.clone())
    };
    // shown, then checked by the walk (1,2 Mo on the fake disk), without « … »
    until("the size checked", || {
        size_of_sous().as_deref() == Some("1,2\u{a0}Mo")
    });
    r.hub.flush();
    let (back, _) = hold_core::sizes_cache::load(&file);
    assert_eq!(back.get(&p(r"D:\x\sous")).map(|k| k.bytes), Some(1_258_291));
    assert_eq!(back.get(&p(r"E:\ailleurs")).map(|k| k.bytes), Some(7));
    let _ = std::fs::remove_dir_all(&dir);
}
