//! Hold started for real by an agent's call, as `hold-mcp` does it: nothing on the screen, the
//! keyboard left where it is, one Hold for all, and its end by itself.
//!
//! A debug build alone, which runs beside the installed Hold under its own name, with settings of the
//! test's. Nothing is typed nor clicked; one test brings a button in the taskbar for a moment.
#![cfg(all(windows, debug_assertions))]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use hold_core::agents::protocol::{Reply, Request};
use hold_core::state::AgentOpState;
use hold_mcp::link::{ClientName, Link, WireLink, to_hold};
use hold_win::instance::{Presence, presence};
use hold_win::window::{Seen, ask_to_close, is_front, top_windows};

/// A debug build's identifier (`startup.rs`).
const HOLD_DEV: &str = "dev.hold.app.dev";
const LONG: Duration = Duration::from_secs(30);

/// Tells this program, run again, which test it carries out, and the test's folder.
const SCENE: &str = "HOLD_TEST_SCENE";
const FOLDER: &str = "HOLD_TEST_FOLDER";

/// Runs the scene `name`, a test of this file, in a process of its own: the Holds it starts get the
/// environment given here, their settings in a folder of the test's and no index (there is no
/// `%LOCALAPPDATA%`), and close by themselves after `idle` seconds.
fn play(name: &str, idle: u32, settings: Option<&str>) {
    static ALONE: Mutex<()> = Mutex::new(());
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    if presence(HOLD_DEV) != Presence::Absent {
        eprintln!("a development Hold is open: {name} is not played");
        return;
    }
    let folder =
        std::env::temp_dir().join(format!("hold-background-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("Hold-dev")).unwrap();
    if let Some(settings) = settings {
        std::fs::write(settings_in(&folder), settings).unwrap();
    }
    let played = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env(SCENE, name)
        .env(FOLDER, &folder)
        .env("APPDATA", &folder)
        .env_remove("LOCALAPPDATA")
        .env("HOLD_TRACE", "1")
        .env("HOLD_IDLE_EXIT", idle.to_string())
        .output()
        .unwrap();
    // (a scene that failed half way leaves its Hold: none ran before)
    for left in holds() {
        let pid = left.pid.to_string();
        let _ = Command::new("taskkill").args(["/F", "/PID", &pid]).output();
    }
    let said = String::from_utf8_lossy(&played.stdout);
    let trace = std::fs::read_to_string(folder.join("Hold-dev").join("trace.log"));
    let trace = trace.unwrap_or_default();
    let errors = String::from_utf8_lossy(&played.stderr);
    assert!(said.contains(" 1 passed"), "{said}\n{errors}\n{trace}");
    assert!(!trace.contains("panicked"), "{trace}");
    let _ = std::fs::remove_dir_all(&folder);
}

/// The folder of the scene `name`, when this program is run for it.
fn scene(name: &str) -> Option<PathBuf> {
    let asked = std::env::var(SCENE).is_ok_and(|s| s == name);
    asked.then(|| PathBuf::from(std::env::var_os(FOLDER).unwrap()))
}

fn settings_in(folder: &Path) -> PathBuf {
    folder.join("Hold-dev").join("settings.json")
}

fn agent() -> WireLink {
    let hold = PathBuf::from(env!("CARGO_BIN_EXE_hold"));
    to_hold(HOLD_DEV, Some(hold), ClientName::default())
}

#[track_caller]
fn until<T>(what: &str, look: impl Fn() -> Option<T>) -> T {
    let end = Instant::now() + LONG;
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < end, "never came: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// The Holds of the test: the window each keeps for the launches that hand over to it.
fn holds() -> Vec<Seen> {
    let name = format!("{HOLD_DEV}-siw");
    top_windows()
        .into_iter()
        .filter(|w| w.title == name)
        .collect()
}

/// Every window of the process `pid` but that one and tao's own, which draws nothing and only takes
/// messages, though it counts as visible.
fn windows(pid: u32) -> Vec<Seen> {
    let name = format!("{HOLD_DEV}-siw");
    let own = "Tao Thread Event Target";
    let its = |w: &Seen| w.pid == pid && w.title != name && w.class != own;
    top_windows().into_iter().filter(its).collect()
}

/// Looks at the screen all along, on a thread of its own, for a window of a Hold of the test that
/// shows or has the keyboard.
struct Watch(Arc<AtomicBool>, thread::JoinHandle<Vec<Seen>>);

impl Watch {
    fn new() -> Self {
        let over = Arc::new(AtomicBool::new(false));
        let ends = over.clone();
        let look = move || {
            let mut shown = Vec::new();
            while !ends.load(Ordering::SeqCst) {
                for hold in holds() {
                    let on = |w: &Seen| w.visible || is_front(w.hwnd);
                    shown.extend(windows(hold.pid).into_iter().filter(on));
                }
                thread::sleep(Duration::from_millis(5));
            }
            shown
        };
        Self(over, thread::spawn(look))
    }

    #[track_caller]
    fn saw_nothing(self) {
        self.0.store(true, Ordering::SeqCst);
        assert_eq!(self.1.join().unwrap(), []);
    }
}

#[track_caller]
fn closes_by_itself() {
    until("Hold closes by itself", || {
        (presence(HOLD_DEV) == Presence::Absent).then_some(())
    });
}

/// A session on a drive that is not there, and a window's place.
const SESSION: &str = r#"{
  "version": 3,
  "window": { "x": 40, "y": 30, "width": 900, "height": 600, "maximized": true },
  "session": {
    "split": false,
    "activePane": 0,
    "panes": [{ "active": 0, "tabs": [{ "path": "B:\\pas branché" }] }]
  }
}"#;

#[test]
fn two_agents_start_one_hold_that_nobody_sees() {
    let name = "two_agents_start_one_hold_that_nobody_sees";
    let Some(folder) = scene(name) else {
        return play(name, 2, Some(SESSION));
    };
    let watch = Watch::new();
    let calls = [(); 2].map(|()| {
        thread::spawn(|| {
            let link = agent();
            (link.call(Request::Status), link)
        })
    });
    let [one, two] = calls.map(|c| c.join().unwrap());
    for (status, _) in [&one, &two] {
        let Ok(Reply::Status(status)) = status else {
            panic!("{status:?}");
        };
        assert!(!status.drives.is_empty(), "the drives are known at once");
        assert_eq!(status.panes[0].folder, r"B:\pas branché");
    }
    let hold = holds();
    assert_eq!(hold.len(), 1, "{hold:?}");
    let main = |w: &Seen| w.title == "Hold" && !w.visible;
    assert!(windows(hold[0].pid).iter().any(main), "its hidden window");

    // it works, and one more launch for an agent shows nothing and ends
    let made = folder.join("fait par l'agent");
    let path = made.to_string_lossy().into_owned();
    let Ok(Reply::Started { id, .. }) = one.1.call(Request::CreateFolder { path }) else {
        panic!("not started");
    };
    let done = one.1.call(Request::Operation { id, wait_s: 20 });
    assert!(matches!(done, Ok(Reply::Operation(o)) if o.state == AgentOpState::Done));
    assert!(made.is_dir());
    let mut again = Command::new(env!("CARGO_BIN_EXE_hold"));
    assert!(again.arg("--background").status().unwrap().success());
    assert_eq!(holds(), hold);

    // it stays while an agent is there, longer than it stays alone
    drop(one.1);
    thread::sleep(Duration::from_secs(5));
    assert!(matches!(two.1.call(Request::Status), Ok(Reply::Status(_))));
    drop(two.1);
    closes_by_itself();
    watch.saw_nothing();
    // the person's next start finds what they left
    let kept = std::fs::read_to_string(settings_in(&folder)).unwrap();
    assert_eq!(kept, SESSION);
}

/// The client that comes as Hold closes is served, by this Hold or by the next one.
#[test]
fn an_agent_that_comes_as_hold_closes_is_served() {
    let name = "an_agent_that_comes_as_hold_closes_is_served";
    if scene(name).is_none() {
        return play(name, 1, None);
    }
    let watch = Watch::new();
    let mut pids = Vec::new();
    for wait in (800..2300).step_by(150) {
        let link = agent();
        let status = link.call(Request::Status);
        assert!(
            matches!(status, Ok(Reply::Status(_))),
            "{wait} ms: {status:?}"
        );
        pids.extend(holds().first().map(|h| h.pid));
        drop(link);
        thread::sleep(Duration::from_millis(wait));
    }
    closes_by_itself();
    watch.saw_nothing();
    pids.dedup();
    println!("{} Holds one after the other", pids.len());
    assert!(pids.len() > 1, "none closed: the test proves nothing");
}

fn kept_out(folder: &Path, settings: &str, why: &str) {
    let start = Instant::now();
    let error = agent().call(Request::Status).unwrap_err();
    assert!(error.contains(why), "{error}");
    assert!(start.elapsed() < Duration::from_secs(10));
    assert_eq!(presence(HOLD_DEV), Presence::Absent, "none stays");
    let file = settings_in(folder);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), settings);
    assert_eq!(
        std::fs::read_dir(file.parent().unwrap()).unwrap().count(),
        1
    );
}

const OFF: &str = r#"{ "version": 3, "agents": false }"#;
const BROKEN: &str = r#"{ "agents": true, "#;

#[test]
fn agents_turned_off_leave_no_hold_behind() {
    let name = "agents_turned_off_leave_no_hold_behind";
    match scene(name) {
        Some(folder) => kept_out(&folder, OFF, "\"agents\" is false"),
        None => play(name, 2, Some(OFF)),
    }
}

#[test]
fn settings_that_cannot_be_used_leave_no_hold_behind_and_stay() {
    let name = "settings_that_cannot_be_used_leave_no_hold_behind_and_stay";
    match scene(name) {
        Some(folder) => kept_out(&folder, BROKEN, "cannot be used"),
        None => play(name, 2, Some(BROKEN)),
    }
}

#[test]
fn a_question_comes_in_the_taskbar_and_hold_stays() {
    let name = "a_question_comes_in_the_taskbar_and_hold_stays";
    let Some(folder) = scene(name) else {
        return play(name, 1, Some(SESSION));
    };
    let doomed = folder.join("à jeter.txt");
    std::fs::write(&doomed, "x").unwrap();
    let link = agent();
    let paths = vec![doomed.to_string_lossy().into_owned()];
    let asked = link.call(Request::DeletePermanently { paths });
    let Ok(Reply::Started { id, .. }) = asked else {
        panic!("{asked:?}");
    };
    let hold = holds()[0].pid;
    let main = until("its window in the taskbar", || {
        windows(hold).into_iter().find(|w| w.visible)
    });
    assert_eq!((main.title.as_str(), main.minimized), ("Hold", true));
    assert!(!is_front(main.hwnd));

    // the agent takes its question back and leaves: the person was called, Hold is theirs from now on
    assert_eq!(link.call(Request::Cancel { id }), Ok(Reply::Done));
    drop(link);
    thread::sleep(Duration::from_secs(4));
    let main = windows(hold).into_iter().find(|w| w.visible).unwrap();
    assert!(main.minimized && !is_front(main.hwnd));
    assert!(doomed.is_file());

    // closed from the taskbar, never opened: the session and the window's place are as they were
    ask_to_close(main.hwnd).unwrap();
    closes_by_itself();
    let kept = std::fs::read_to_string(settings_in(&folder)).unwrap();
    assert_eq!(kept, SESSION);
}
