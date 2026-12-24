//! The link against a Hold played by the test over pipes in memory. Every wait is bounded by
//! [`LONG`], which no test reaches.

use std::io::{BufRead, PipeReader, PipeWriter, pipe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use hold_core::agents::protocol::StatusReply;

use super::*;

const LONG: Duration = Duration::from_secs(20);

/// Hold's end of a connection.
struct Hold {
    reader: BufReader<PipeReader>,
    writer: PipeWriter,
}

impl Hold {
    /// Reads the greeting, gives the client's name, and greets back.
    fn greet(&mut self) -> String {
        let hello: Hello = read_frame(&mut self.reader).unwrap().unwrap();
        assert_eq!(hello.protocol, PROTOCOL);
        write_frame(&mut self.writer, &Welcome::Ready { protocol: PROTOCOL }).unwrap();
        hello.client
    }

    fn next(&mut self) -> Frame<Request> {
        read_frame(&mut self.reader).unwrap().expect("a request")
    }

    fn reply(&mut self, id: u64, body: Reply) {
        write_frame(&mut self.writer, &Frame { id, body }).unwrap();
    }
}

struct Rig {
    link: Arc<WireLink>,
    /// The connections, as they open.
    holds: Receiver<Hold>,
    opened: Arc<AtomicUsize>,
    /// How many were closed by the link.
    shut: Arc<AtomicUsize>,
}

impl Rig {
    fn hold(&self) -> Hold {
        self.holds.recv_timeout(LONG).expect("no connection came")
    }

    /// Calls on a thread of its own.
    fn call(&self, request: Request) -> Receiver<Answer> {
        let (link, (tell, answer)) = (self.link.clone(), mpsc::channel());
        thread::spawn(move || tell.send(link.call(request)));
        answer
    }
}

fn rig(client: &str, limits: impl FnOnce(&mut WireLink)) -> Rig {
    let (come, holds) = mpsc::channel();
    let come = Mutex::new(come);
    let opened = Arc::new(AtomicUsize::new(0));
    let count = opened.clone();
    let shut = Arc::new(AtomicUsize::new(0));
    let closed = shut.clone();
    let connect = move || {
        count.fetch_add(1, Ordering::SeqCst);
        let ((from_hold, writer), (reader, to_hold)) = (pipe()?, pipe()?);
        let reader = BufReader::new(reader);
        let _ = lock(&come).send(Hold { reader, writer });
        let (once, closed) = (AtomicBool::new(false), closed.clone());
        Ok(Wire {
            reader: Box::new(from_hold),
            writer: Box::new(to_hold),
            // (a pipe in memory ends when the test drops Hold's end)
            shut: Box::new(move || {
                if !once.swap(true, Ordering::SeqCst) {
                    closed.fetch_add(1, Ordering::SeqCst);
                }
            }),
        })
    };
    let name = ClientName::default();
    name.set(client.to_string()).unwrap();
    let mut link = WireLink::new(Box::new(connect), name);
    limits(&mut link);
    Rig {
        link: Arc::new(link),
        holds,
        opened,
        shut,
    }
}

fn show(path: &str) -> Request {
    Request::Show { path: path.into() }
}

fn said(message: &str) -> Reply {
    Reply::Failed {
        message: message.into(),
    }
}

fn answer(call: &Receiver<Answer>) -> Answer {
    call.recv_timeout(LONG).expect("the call never ended")
}

#[test]
fn nothing_connects_before_the_first_call_and_the_next_ones_share_it() {
    let r = rig("claude-code", |_| {});
    assert_eq!(r.opened.load(Ordering::SeqCst), 0);
    let first = r.call(Request::Status);
    let mut hold = r.hold();
    assert_eq!(hold.greet(), "claude-code");
    let status = Reply::Status(StatusReply {
        drives: Vec::new(),
        panes: Vec::new(),
    });
    let frame = hold.next();
    assert_eq!(frame.body, Request::Status);
    hold.reply(frame.id, status.clone());
    assert_eq!(answer(&first), Ok(status));

    let second = r.call(show(r"C:\a"));
    let frame = hold.next();
    hold.reply(frame.id, Reply::Done);
    assert_eq!(answer(&second), Ok(Reply::Done));
    assert_eq!(r.opened.load(Ordering::SeqCst), 1);
}

#[test]
fn a_client_without_a_name_is_agent() {
    let r = rig("  ", |_| {});
    let _call = r.call(Request::Status);
    assert_eq!(r.hold().greet(), "agent");
}

#[test]
fn replies_in_any_order_go_to_their_calls() {
    let r = rig("a", |_| {});
    let calls: Vec<_> = (0..20)
        .map(|i| (i.to_string(), r.call(show(&i.to_string()))))
        .collect();
    let mut hold = r.hold();
    hold.greet();
    let mut asked: Vec<_> = calls.iter().map(|_| hold.next()).collect();
    asked.reverse();
    for Frame { id, body } in asked {
        let Request::Show { path } = body else {
            panic!("{body:?}")
        };
        hold.reply(id, said(&path));
    }
    for (path, call) in calls {
        assert_eq!(answer(&call), Ok(said(&path)));
    }
    assert_eq!(r.opened.load(Ordering::SeqCst), 1);
}

#[test]
fn a_cut_ends_every_call_and_the_next_one_connects_again() {
    let r = rig("a", |_| {});
    let calls = [r.call(show("1")), r.call(show("2"))];
    let mut hold = r.hold();
    hold.greet();
    hold.next();
    hold.next();
    drop(hold);
    for call in &calls {
        assert_eq!(answer(call), Err(CUT.into()));
    }

    let again = r.call(show("3"));
    let mut hold = r.hold();
    hold.greet();
    // what was cut is not sent again
    let frame = hold.next();
    assert_eq!(frame.body, show("3"));
    hold.reply(frame.id, Reply::Done);
    assert_eq!(answer(&again), Ok(Reply::Done));
}

#[test]
fn a_line_that_is_no_reply_cuts_the_connection() {
    let r = rig("a", |_| {});
    let call = r.call(Request::Status);
    let mut hold = r.hold();
    hold.greet();
    hold.next();
    hold.writer.write_all(b"{}\n").unwrap();
    assert_eq!(answer(&call), Err(CUT.into()));
}

#[test]
fn after_a_call_gave_up_new_calls_connect_again_and_the_waiting_ones_stay() {
    let r = rig("a", |link| link.answer = Duration::from_secs(2));
    let late = r.call(show("late"));
    let mut old = r.hold();
    old.greet();
    old.next();
    // (a call that still has time when the first gives up)
    thread::sleep(Duration::from_secs(1));
    let waiting = r.call(show("waiting"));
    let asked = old.next();
    let error = answer(&late).unwrap_err();
    assert!(error.contains("did not answer"), "{error}");
    assert!(error.contains("may still"), "{error}");
    assert_eq!(r.shut.load(Ordering::SeqCst), 0);

    let next = r.call(show("next"));
    let mut new = r.hold();
    new.greet();
    let frame = new.next();
    assert_eq!(frame.body, show("next"));
    new.reply(frame.id, said("next"));
    assert_eq!(answer(&next), Ok(said("next")));

    old.reply(asked.id, said("waiting"));
    assert_eq!(answer(&waiting), Ok(said("waiting")));
    // nobody waits on the first any more: it is closed, and the second is kept
    let end = Instant::now() + LONG;
    while r.shut.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < end, "never closed");
        thread::sleep(Duration::from_millis(5));
    }
    let last = r.call(show("last"));
    let frame = new.next();
    new.reply(frame.id, Reply::Done);
    assert_eq!(answer(&last), Ok(Reply::Done));
    assert_eq!(r.opened.load(Ordering::SeqCst), 2);
}

#[test]
fn a_request_never_sent_is_said_so() {
    let r = rig("a", |_| {});
    // (longer than a pipe in memory holds: the next one waits behind it)
    let long = r.call(show(&"l".repeat(1 << 20)));
    let mut hold = r.hold();
    hold.greet();
    let mut some = [0; 1];
    hold.reader.read_exact(&mut some).unwrap();
    let behind = r.call(show("behind"));
    let end = Instant::now() + LONG;
    let queued = || {
        let current = lock(&r.link.current);
        let open = lock(&current.session.as_ref().unwrap().open);
        open.as_ref().unwrap().calls.len()
    };
    while queued() < 2 {
        assert!(Instant::now() < end, "never queued");
        thread::sleep(Duration::from_millis(5));
    }
    drop(hold);
    assert_eq!(answer(&long), Err(CUT.into()));
    assert_eq!(answer(&behind), Err(NOT_SENT.into()));
}

#[test]
fn a_hold_that_reads_nothing_holds_no_call() {
    let r = rig("a", |link| link.answer = Duration::from_secs(2));
    // (longer than a pipe in memory holds: the thread that writes is stuck on the first)
    let long = r.call(show(&"l".repeat(1 << 20)));
    let mut hold = r.hold();
    hold.greet();
    let mut some = [0; 1];
    hold.reader.read_exact(&mut some).unwrap();
    let behind = r.call(show("behind"));
    let error = answer(&long).unwrap_err();
    assert!(error.contains("may still"), "{error}");
    let error = answer(&behind).unwrap_err();
    assert!(error.contains("was not sent"), "{error}");

    // once Hold reads again, what was given up is not asked of it
    let mut rest = Vec::new();
    hold.reader.read_until(b'\n', &mut rest).unwrap();
    assert_eq!(hold.reader.read_until(b'\n', &mut rest).unwrap(), 0);
}

#[test]
fn a_request_too_long_fails_alone() {
    let r = rig("a", |_| {});
    let long = r.call(show(&"l".repeat(hold_core::agents::protocol::MAX_FRAME)));
    let mut hold = r.hold();
    hold.greet();
    let error = answer(&long).unwrap_err();
    assert!(error.contains("too long"), "{error}");
    let next = r.call(show("next"));
    let frame = hold.next();
    hold.reply(frame.id, Reply::Done);
    assert_eq!(answer(&next), Ok(Reply::Done));
}

#[test]
fn a_refusal_gives_its_message() {
    for (protocol, update) in [
        (PROTOCOL - 1, "update Hold."),
        (PROTOCOL, "Pas maintenant"),
        (PROTOCOL + 1, "update hold-mcp."),
    ] {
        let r = rig("a", |_| {});
        let call = r.call(Request::Status);
        let mut hold = r.hold();
        let refused = Welcome::Refused {
            protocol,
            message: "Pas maintenant".into(),
        };
        write_frame(&mut hold.writer, &refused).unwrap();
        let error = answer(&call).unwrap_err();
        assert!(error.starts_with("Hold refused the connection: Pas maintenant"));
        assert!(error.trim_end_matches(')').ends_with(update), "{error}");
    }
}

#[test]
fn a_hold_that_does_not_greet_is_not_waited_for_by_each_call() {
    let r = rig("a", |link| link.greeting = Duration::from_millis(300));
    let calls: Vec<_> = (0..5).map(|_| r.call(Request::Status)).collect();
    let _silent = r.hold();
    for call in &calls {
        assert_eq!(answer(call), Err(SILENT.into()));
    }
    // (a call that came after the first attempt failed may make its own)
    assert!(r.opened.load(Ordering::SeqCst) < calls.len());
}

#[test]
fn a_hold_that_leaves_before_greeting_is_said() {
    let r = rig("a", |_| {});
    let call = r.call(Request::Status);
    drop(r.hold());
    let error = answer(&call).unwrap_err();
    assert!(error.contains("closed the connection"), "{error}");
}

#[test]
fn why_it_cannot_connect_is_said() {
    let link =
        |kind: ErrorKind| WireLink::new(Box::new(move || Err(kind.into())), ClientName::default());
    let why = |kind| link(kind).call(Request::Status).unwrap_err();
    assert_eq!(
        why(ErrorKind::NotFound),
        "Hold is not running. Start Hold, then try again."
    );
    assert_eq!(
        why(ErrorKind::ConnectionRefused),
        "Hold does not accept agents: \"agents\" is false in its settings.json, or this Hold is too old. It may also be starting, or its pipe could not be opened: try again in a moment."
    );
    assert!(why(ErrorKind::ConnectionAborted).contains("closing"));
    assert!(why(ErrorKind::PermissionDenied).contains("account"));
    assert!(why(ErrorKind::TimedOut).contains("busy"));
    assert!(why(ErrorKind::Other).contains("cannot be reached"));
}

#[test]
fn a_hold_that_starts_is_given_time_to_open_its_pipe() {
    let missing = || Err::<(), _>(ErrorKind::NotFound.into());
    // none runs, or it closes: said at once
    for kind in [ErrorKind::NotFound, ErrorKind::ConnectionAborted] {
        let start = Instant::now();
        assert_eq!(reach(missing, || kind, LONG).unwrap_err().kind(), kind);
        assert!(start.elapsed() < LONG / 2);
    }
    let running = || ErrorKind::ConnectionRefused;
    let limit = Duration::from_millis(150);
    let start = Instant::now();
    let refused = reach(missing, running, limit).unwrap_err();
    assert_eq!(refused.kind(), ErrorKind::ConnectionRefused);
    assert!(start.elapsed() >= limit);

    let tries = AtomicUsize::new(0);
    let third = || match tries.fetch_add(1, Ordering::SeqCst) {
        2 => Ok(()),
        _ => missing(),
    };
    assert!(reach(third, running, LONG).is_ok());
    // another error is not about the pipe's absence
    let busy = || Err::<(), _>(ErrorKind::TimedOut.into());
    let error = reach(busy, running, LONG).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
}

/// Over the real pipe: a Hold that is not there, then one that answers, then one that left.
#[cfg(windows)]
#[test]
fn the_pipe_of_windows_carries_the_calls() {
    use hold_win::pipe::{PipeServer, pipe_name};

    let id = format!("dev.hold.test.mcp-{}", std::process::id());
    let link = to_hold(&id, ClientName::default());
    let absent = "Hold is not running. Start Hold, then try again.";
    assert_eq!(link.call(Request::Status), Err(absent.into()));

    let server = PipeServer::bind(&pipe_name(&id)).unwrap();
    let hold = thread::spawn(move || {
        let mut writer = server.accept().unwrap();
        let mut reader = BufReader::new(writer.try_clone().unwrap());
        let hello: Hello = read_frame(&mut reader).unwrap().unwrap();
        write_frame(&mut writer, &Welcome::Ready { protocol: PROTOCOL }).unwrap();
        for _ in 0..2 {
            let asked: Frame<Request> = read_frame(&mut reader).unwrap().unwrap();
            let body = said(&hello.client);
            write_frame(&mut writer, &Frame { id: asked.id, body }).unwrap();
        }
    });
    for _ in 0..2 {
        assert_eq!(link.call(show(r"C:\a")), Ok(said("agent")));
    }
    hold.join().unwrap();
    let gone = link.call(Request::Status).unwrap_err();
    assert!([CUT, NOT_SENT, absent].contains(&&*gone), "{gone}");
    assert_eq!(link.call(Request::Status), Err(absent.into()));
}
