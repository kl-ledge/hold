//! Hold started for real by an agent's call, as `hold-mcp` does it, through the desktop: nothing on the screen, the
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
use hold_mcp::link::{ClientName, GivenUp, Link, WireLink, to_hold};
use hold_win::instance::{Presence, presence};
use hold_win::process::program_of;
use hold_win::window::{Seen, is_front, top_windows};

/// A debug build's identifier (`startup.rs`).
const HOLD_DEV: &str = "dev.hold.app.dev";
const LONG: Duration = Duration::from_secs(30);

/// Tells this program, run again, which test it carries out, and the test's folder.
const SCENE: &str = "HOLD_TEST_SCENE";
const FOLDER: &str = "HOLD_TEST_FOLDER";

/// Variables of the scenes' Holds: one that logs, and closes by itself 1 or 2 seconds after the last
/// agent.
const SOON: &[(&str, &str)] = &[("HOLD_TRACE", "1"), ("HOLD_IDLE_EXIT", "1")];
const LATER: &[(&str, &str)] = &[("HOLD_TRACE", "1"), ("HOLD_IDLE_EXIT", "2")];

/// Runs the scene `name`, a test of this file, in a process of its own, whose environment is the
/// agent's. Its Holds, which the desktop starts, are a copy of this build's in a folder of the test's;
/// they get the variables `vars` there (`test_env.rs`), their settings beside, and no index (there is
/// no `%LOCALAPPDATA%`).
fn play(name: &str, vars: &[(&str, &str)], settings: Option<&str>) {
    static ALONE: Mutex<()> = Mutex::new(());
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    if presence(HOLD_DEV) != Presence::Absent {
        let open = format!("a development Hold is open: {name} is not played");
        assert!(std::env::var_os("CI").is_none(), "{open}");
        eprintln!("{open}");
        return;
    }
    let folder =
        std::env::temp_dir().join(format!("hold-background-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("Hold-dev")).unwrap();
    if let Some(settings) = settings {
        std::fs::write(settings_in(&folder), settings).unwrap();
    }
    std::fs::write(hold_in(&folder), without_console()).unwrap();
    let mut env = format!("APPDATA={}\nLOCALAPPDATA=\n", folder.display());
    for (name, value) in vars {
        env += &format!("{name}={value}\n");
    }
    std::fs::write(folder.join("hold-test.env"), env).unwrap();

    let played = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env(SCENE, name)
        .env(FOLDER, &folder)
        // (the agent's own: were it the Hold's, it would log)
        .env("HOLD_TRACE", "1")
        .output()
        .unwrap();
    let trace = std::fs::read_to_string(trace_in(&folder)).unwrap_or_default();
    // (one that a scene leaves, by its end or its failure: a program of the test's folder, so of
    // the test)
    for left in holds(&folder) {
        let pid = left.pid.to_string();
        let _ = Command::new("taskkill").args(["/F", "/PID", &pid]).output();
    }
    // (one that serves nobody still says why for a moment: not to the next scene. A program that
    // runs cannot be removed)
    let program = hold_in(&folder);
    let removed = || std::fs::remove_file(&program).is_ok() || !program.exists();
    let gone = || (presence(HOLD_DEV) == Presence::Absent && removed()).then_some(());
    until("the scene's Hold ends", gone);
    let said = String::from_utf8_lossy(&played.stdout);
    let errors = String::from_utf8_lossy(&played.stderr);
    assert!(said.contains(" 1 passed"), "{said}\n{errors}\n{trace}");
    assert!(!trace.contains("panicked"), "{trace}");
    let _ = std::fs::remove_dir_all(&folder);
}

/// This build's `hold.exe`, as a program without a console, as a release build is: the desktop would
/// open one for it.
fn without_console() -> Vec<u8> {
    let mut program = std::fs::read(env!("CARGO_BIN_EXE_hold")).unwrap();
    // (the PE header's place, then the subsystem in its optional header: 3 is a console's)
    let header = u32::from_le_bytes(program[0x3C..0x40].try_into().unwrap()) as usize;
    assert_eq!(program[header..header + 4], *b"PE\0\0");
    assert_eq!(program[header + 0x5C], 3);
    program[header + 0x5C] = 2;
    program
}

/// The folder of the scene `name`, when this program is run for it.
fn scene(name: &str) -> Option<PathBuf> {
    let asked = std::env::var(SCENE).is_ok_and(|s| s == name);
    asked.then(|| PathBuf::from(std::env::var_os(FOLDER).unwrap()))
}

fn settings_in(folder: &Path) -> PathBuf {
    folder.join("Hold-dev").join("settings.json")
}

fn trace_in(folder: &Path) -> PathBuf {
    folder.join("Hold-dev").join("trace.log")
}

fn hold_in(folder: &Path) -> PathBuf {
    folder.join("hold.exe")
}

fn agent(folder: &Path) -> WireLink {
    to_hold(HOLD_DEV, Some(hold_in(folder)), ClientName::default())
}

fn ask(link: &WireLink, request: Request) -> Result<Reply, String> {
    link.call(request, &GivenUp::default())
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
fn holds(folder: &Path) -> Vec<Seen> {
    let name = format!("{HOLD_DEV}-siw");
    // (a temporary folder may be given by its short name)
    let whole = |path: PathBuf| std::fs::canonicalize(path).ok();
    let program = whole(hold_in(folder));
    top_windows()
        .into_iter()
        .filter(|w| w.title == name && program_of(w.pid).and_then(whole) == program)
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
    fn new(folder: &Path) -> Self {
        let over = Arc::new(AtomicBool::new(false));
        let ends = over.clone();
        let folder = folder.to_owned();
        let look = move || {
            let mut shown = Vec::new();
            while !ends.load(Ordering::SeqCst) {
                for hold in holds(&folder) {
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
        return play(name, LATER, Some(SESSION));
    };
    let watch = Watch::new(&folder);
    let calls = [(); 2].map(|()| {
        let folder = folder.clone();
        thread::spawn(move || {
            let link = agent(&folder);
            (ask(&link, Request::Status), link)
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
    let hold = holds(&folder);
    assert_eq!(hold.len(), 1, "{hold:?}");
    let main = |w: &Seen| w.title == "Hold" && !w.visible;
    assert!(windows(hold[0].pid).iter().any(main), "its hidden window");

    // it works, and one more launch for an agent shows nothing and ends
    let made = folder.join("fait par l'agent");
    let path = made.to_string_lossy().into_owned();
    let Ok(Reply::Started { id, .. }) = ask(&one.1, Request::CreateFolder { path }) else {
        panic!("not started");
    };
    let done = ask(&one.1, Request::Operation { id, wait_s: 20 });
    assert!(matches!(done, Ok(Reply::Operation(o)) if o.state == AgentOpState::Done));
    assert!(made.is_dir());
    let mut again = Command::new(hold_in(&folder));
    assert!(again.arg("--background").status().unwrap().success());
    assert_eq!(holds(&folder), hold);

    // it stays while an agent is there, longer than it stays alone
    drop(one.1);
    thread::sleep(Duration::from_secs(5));
    assert!(matches!(ask(&two.1, Request::Status), Ok(Reply::Status(_))));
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
    let Some(folder) = scene(name) else {
        return play(name, SOON, None);
    };
    let watch = Watch::new(&folder);
    let mut pids = Vec::new();
    for wait in (800..2300).step_by(150) {
        let link = agent(&folder);
        let status = ask(&link, Request::Status);
        assert!(
            matches!(status, Ok(Reply::Status(_))),
            "{wait} ms: {status:?}"
        );
        pids.extend(holds(&folder).first().map(|h| h.pid));
        drop(link);
        thread::sleep(Duration::from_millis(wait));
    }
    closes_by_itself();
    watch.saw_nothing();
    pids.dedup();
    println!("{} Holds one after the other", pids.len());
    assert!(pids.len() > 1, "none closed: the test proves nothing");
    // a first run: it is still the person's to make
    assert!(!settings_in(&folder).exists(), "a settings file was made");
}

/// Two agents at once: both are told `why`, no Hold stays, and the settings are as they were.
fn kept_out(folder: &Path, settings: Option<&str>, why: &str) {
    let start = Instant::now();
    let calls = [(); 2].map(|()| {
        let folder = folder.to_owned();
        thread::spawn(move || ask(&agent(&folder), Request::Status))
    });
    for call in calls {
        let error = call.join().unwrap().unwrap_err();
        assert!(error.contains(why), "{error}");
    }
    assert!(start.elapsed() < Duration::from_secs(15));
    assert_eq!(presence(HOLD_DEV), Presence::Absent, "none stays");
    let file = settings_in(folder);
    assert_eq!(std::fs::read_to_string(&file).ok().as_deref(), settings);
    let beside = std::fs::read_dir(file.parent().unwrap()).unwrap().count();
    assert_eq!(beside, usize::from(settings.is_some()));
}

const OFF: &str = r#"{ "version": 3, "agents": false }"#;
const BROKEN: &str = r#"{ "agents": true, "#;

#[test]
fn agents_turned_off_leave_no_hold_behind() {
    let name = "agents_turned_off_leave_no_hold_behind";
    match scene(name) {
        Some(folder) => kept_out(&folder, Some(OFF), "\"agents\" is false"),
        None => play(name, LATER, Some(OFF)),
    }
}

#[test]
fn settings_that_cannot_be_used_leave_no_hold_behind_and_stay() {
    let name = "settings_that_cannot_be_used_leave_no_hold_behind_and_stay";
    match scene(name) {
        Some(folder) => kept_out(&folder, Some(BROKEN), "cannot be used"),
        None => play(name, LATER, Some(BROKEN)),
    }
}

/// Without `%APPDATA%` the person's choice is not known: never the defaults, where agents are on.
#[test]
fn without_a_settings_folder_no_hold_stays() {
    let name = "without_a_settings_folder_no_hold_stays";
    match scene(name) {
        Some(folder) => kept_out(&folder, None, "cannot be used"),
        None => play(name, &[("APPDATA", "")], None),
    }
}

/// The agent's has a variable that would make Hold log; the desktop's has not.
#[test]
fn hold_has_the_desktop_s_environment_not_the_agent_s() {
    let name = "hold_has_the_desktop_s_environment_not_the_agent_s";
    let Some(folder) = scene(name) else {
        return play(name, &[], Some(SESSION));
    };
    assert_eq!(std::env::var("HOLD_TRACE").as_deref(), Ok("1"));
    let status = ask(&agent(&folder), Request::Status);
    assert!(matches!(status, Ok(Reply::Status(_))), "{status:?}");
    assert_eq!(holds(&folder).len(), 1);
    assert!(!trace_in(&folder).exists(), "it has the agent's variables");
    // (it would stay five minutes: `play` ends it)
}

#[test]
fn a_question_comes_in_the_taskbar_and_does_not_keep_hold() {
    let name = "a_question_comes_in_the_taskbar_and_does_not_keep_hold";
    let Some(folder) = scene(name) else {
        return play(name, SOON, Some(SESSION));
    };
    let doomed = folder.join("à jeter.txt");
    std::fs::write(&doomed, "x").unwrap();
    let link = agent(&folder);
    let paths = vec![doomed.to_string_lossy().into_owned()];
    let asked = ask(&link, Request::DeletePermanently { paths });
    assert!(matches!(asked, Ok(Reply::Started { .. })), "{asked:?}");
    let hold = holds(&folder)[0].pid;
    let shown = || windows(hold).into_iter().find(|w| w.visible);
    let main = until("its window in the taskbar", shown);
    assert_eq!((main.title.as_str(), main.minimized), ("Hold", true));
    assert!(!is_front(main.hwnd));
    thread::sleep(Duration::from_secs(3));
    assert!(shown().is_some_and(|w| w.minimized && !is_front(w.hwnd)));

    // the agent leaves, its question with it, and nobody opened the window: Hold closes by itself,
    // the session and the window's place as they were
    drop(link);
    closes_by_itself();
    assert!(doomed.is_file());
    let kept = std::fs::read_to_string(settings_in(&folder)).unwrap();
    assert_eq!(kept, SESSION);
}
