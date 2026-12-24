//! The agents' pipe with the real service, over the disk of this PC and a hub without a window.
//! Every wait is bounded by [`LONG`], which no test reaches.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use hold_core::agents::protocol::{
    Frame, Hello, PROTOCOL, Reply, Request, Welcome, read_frame, write_frame,
};
use hold_core::messages::OpenFailure;
use hold_core::settings::Settings;
use hold_core::snapshot::Snapshot;
use hold_core::sort::SortSpec;
use hold_core::state::{AccountJob, ConnectError, Core, Env};
use hold_engine::finder::NoIndex;
use hold_engine::hub::{FRAME, HubConfig, Outside};
use hold_engine::windows::{WinDirs, WinFind, WinSizes};

use super::*;

const LONG: Duration = Duration::from_secs(20);
const SHORT: Duration = Duration::from_millis(200);

#[track_caller]
fn until(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + LONG;
    while !ok() {
        assert!(Instant::now() < end, "never came: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Runs `work`, which must end within [`LONG`].
#[track_caller]
fn soon<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, ended) = mpsc::channel();
    thread::spawn(move || {
        let _ = done.send(work());
    });
    ended.recv_timeout(LONG).expect("ends in time")
}

struct NoWindow;

impl Outside for NoWindow {
    fn publish(&self, _: &Snapshot) {}

    fn open(&self, _: &Path, _: bool) -> Result<(), OpenFailure> {
        Ok(())
    }

    fn quit(&self) {}

    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn launch(&self, _: &str, _: &str, _: &Path) -> Result<(), String> {
        Ok(())
    }

    fn edit(&self, _: Option<&str>, _: &Path) -> Result<(), String> {
        Ok(())
    }

    fn connect(&self, _: &AccountJob) -> Result<bool, ConnectError> {
        Ok(false)
    }

    fn disconnect(&self) {}

    fn log(&self, _: &str) {}
}

struct Rig {
    /// (kept: the service does nothing once it is gone)
    _hub: Hub,
    agents: Arc<Agents>,
    name: String,
}

/// A service, and the name of a pipe of the test `tag` alone.
fn rig(tag: &str) -> Rig {
    let core = Core::new(
        Settings::default(),
        PathBuf::from(r"C:\Windows"),
        Env::plain(),
    );
    let hub = Hub::new(
        core,
        Arc::new(WinDirs),
        Arc::new(NoWindow),
        HubConfig {
            settings: None,
            trace: false,
            started: Instant::now(),
            frame: FRAME,
            icons: None,
            archives: None,
            sizes: Arc::new(WinSizes),
            watch: None,
            ops: None,
            clipboard: None,
            menus: None,
            previews: None,
            kept_sizes: None,
            search: None,
            facts: None,
            finder: None,
            berth: None,
        },
    );
    let sources = AgentSources {
        dirs: Arc::new(WinDirs),
        index: Arc::new(NoIndex),
        find: Arc::new(WinFind),
        front: Arc::new(|| {}),
    };
    Rig {
        agents: Agents::new(hub.handle(), sources),
        _hub: hub,
        name: pipe_name(&format!("hold-app-test-{tag}-{}", std::process::id())),
    }
}

fn quiet() -> Log {
    Arc::new(|_| {})
}

impl Rig {
    fn open(&self, greeting: Duration) -> Listening {
        Listening::open(&self.name, &self.agents, greeting, &quiet()).expect("open")
    }

    fn client(&self) -> PipeStream {
        PipeStream::connect(&self.name, LONG).expect("connected")
    }

    /// A client greeted.
    fn agent(&self) -> (BufReader<PipeStream>, PipeStream) {
        let mut asks = self.client();
        let mut replies = BufReader::new(asks.try_clone().unwrap());
        let hello = Hello {
            protocol: PROTOCOL,
            client: "test".into(),
        };
        write_frame(&mut asks, &hello).unwrap();
        let (welcome, replies) = soon(move || (read_frame::<Welcome>(&mut replies), replies));
        let ready = Welcome::Ready { protocol: PROTOCOL };
        assert_eq!(welcome.unwrap(), Some(ready));
        (replies, asks)
    }
}

fn list(id: u64) -> Frame<Request> {
    Frame {
        id,
        body: Request::ListFolder {
            path: r"C:\Windows\System32".into(),
            offset: 0,
            limit: 1000,
            sort: SortSpec::default(),
        },
    }
}

/// Reads to the end of the stream; how many bytes came.
fn to_the_end(mut stream: impl Read + Send + 'static) -> usize {
    soon(move || stream.read_to_end(&mut Vec::new())).expect("the end, not an error")
}

#[test]
fn turned_off_it_ends_the_sessions_and_back_on_it_answers() {
    let r = rig("off");
    for _ in 0..3 {
        let open = r.open(GREETING);
        let (mut replies, mut asks) = r.agent();
        write_frame(&mut asks, &list(1)).unwrap();
        let (reply, replies) = soon(move || (read_frame::<Frame<Reply>>(&mut replies), replies));
        let Some(Frame {
            id: 1,
            body: Reply::Folder(folder),
        }) = reply.unwrap()
        else {
            panic!("no folder");
        };
        assert_eq!(folder.items.len(), 1000);

        // one that asks and does not read, and one that did not greet
        let (stuck, mut asking) = r.agent();
        for id in 0..8 {
            write_frame(&mut asking, &list(id)).unwrap();
        }
        let silent = r.client();
        until("both sessions", || r.agents.count() == 2);

        soon(move || drop(open));
        // (the sessions' last reads and writes may hold the pipe a moment more: busy, then gone)
        let gone = PipeStream::connect(&r.name, LONG / 4).map(|_| ());
        assert_eq!(gone.expect_err("closed").kind(), ErrorKind::NotFound);
        assert_eq!(to_the_end(replies), 0);
        to_the_end(silent);
        to_the_end(stuck);
        until("the sessions' end", || r.agents.count() == 0);
    }
}

#[test]
fn a_reader_dropped_frees_a_writer_nobody_reads() {
    let name = pipe_name(&format!("hold-app-test-wire-{}", std::process::id()));
    let server = PipeServer::bind(&name).expect("bound");
    let _client = PipeStream::connect(&name, LONG).expect("connected");
    let stream = soon(move || server.accept()).expect("accepted");
    let sessions = Arc::new(Sessions::default());
    let session = sessions.admit(stream, Instant::now() + LONG).unwrap();
    let (reader, mut writer) = Box::new(session).split().unwrap();
    assert_eq!(sessions.open().streams.len(), 1);
    let (done, wrote) = mpsc::channel();
    thread::spawn(move || {
        let _ = done.send(writer.write_all(&vec![7; 1_000_000]));
    });
    assert!(wrote.recv_timeout(SHORT).is_err(), "the pipe is full");
    drop(reader);
    let wrote = wrote.recv_timeout(LONG).expect("ends");
    assert_eq!(wrote.expect_err("shut").kind(), ErrorKind::BrokenPipe);
    assert!(sessions.open().streams.is_empty(), "nothing is kept of it");
}

#[test]
fn a_client_that_does_not_greet_is_let_go() {
    let r = rig("greeting");
    let open = r.open(SHORT);
    let silent = r.client();
    // (a byte now and then does not put it off)
    let mut slow = r.client();
    let trickle = thread::spawn(move || {
        while slow.write_all(b" ").is_ok() {
            thread::sleep(Duration::from_millis(20));
        }
    });
    let (mut replies, mut asks) = r.agent();
    assert_eq!(to_the_end(silent), 0);
    soon(move || trickle.join()).expect("let go");
    until("only the agent left", || {
        open.sessions.open().streams.len() == 1
    });

    // the one that greeted has all its time
    thread::sleep(2 * SHORT);
    write_frame(&mut asks, &list(1)).unwrap();
    let reply = soon(move || read_frame::<Frame<Reply>>(&mut replies));
    assert_eq!(reply.unwrap().map(|r| r.id), Some(1));
}

#[test]
fn a_client_accepted_as_the_pipe_closes_is_turned_away() {
    let name = pipe_name(&format!("hold-app-test-close-{}", std::process::id()));
    let server = PipeServer::bind(&name).expect("bound");
    let client = PipeStream::connect(&name, LONG).expect("connected");
    let stream = soon(move || server.accept()).expect("accepted");
    let sessions = Arc::new(Sessions::default());
    sessions.end();
    assert!(sessions.admit(stream, Instant::now() + LONG).is_err());
    assert_eq!(to_the_end(client), 0);
}

#[test]
fn accepting_goes_on_after_an_error_until_the_server_closes() {
    let answers = RefCell::new(vec![
        Err(ErrorKind::NotConnected.into()),
        Ok('b'),
        Err(io::Error::other("passing")),
        Err(io::Error::other("passing")),
        Ok('a'),
    ]);
    let served = RefCell::new(String::new());
    let said = Arc::new(AtomicUsize::new(0));
    let count = said.clone();
    let log: Log = Arc::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
    });
    let pause = Duration::from_millis(30);
    let start = Instant::now();
    accept_all(
        || answers.borrow_mut().pop().expect("not asked again"),
        |client| served.borrow_mut().push(client),
        pause,
        &log,
    );
    assert_eq!(*served.borrow(), "ab");
    assert_eq!(said.load(Ordering::SeqCst), 1, "said once");
    assert!(start.elapsed() >= 2 * pause);
}

#[test]
fn the_pipe_follows_the_setting_until_the_exit() {
    /// Counted while it lives.
    struct Kept(Arc<AtomicUsize>);
    impl Drop for Kept {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let (kept, on) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(1)));
    let (tell, orders) = mpsc::channel();
    let (opened, wanted) = (kept.clone(), on.clone());
    let following = thread::spawn(move || {
        let wanted = || wanted.load(Ordering::SeqCst) == 1;
        follow(&orders, wanted, || {
            opened.fetch_add(1, Ordering::SeqCst);
            Some(Kept(opened.clone()))
        });
    });
    for (setting, open) in [(1, 1), (1, 1), (0, 0), (0, 0), (1, 1)] {
        on.store(setting, Ordering::SeqCst);
        tell.send(Order::Look).unwrap();
        until("the pipe", || kept.load(Ordering::SeqCst) == open);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(kept.load(Ordering::SeqCst), open);
    }
    let (done, closed) = mpsc::channel();
    tell.send(Order::Stop(done)).unwrap();
    let _ = closed.recv_timeout(LONG);
    assert_eq!(kept.load(Ordering::SeqCst), 0, "closed before it is said");
    following.join().unwrap();
    assert!(tell.send(Order::Look).is_err(), "never open again");
}
