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
        self.call_until(request, &GivenUp::default())
    }

    fn call_until(&self, request: Request, given_up: &GivenUp) -> Receiver<Answer> {
        let (link, given_up) = (self.link.clone(), given_up.clone());
        let (tell, answer) = mpsc::channel();
        thread::spawn(move || tell.send(link.call(request, &given_up)));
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
    let connect = move |_: &Wanted| {
        count.fetch_add(1, Ordering::SeqCst);
        let ((from_hold, writer), (reader, to_hold)) = (pipe().unwrap(), pipe().unwrap());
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

/// A Hold that closes by itself as the call comes: the call goes to the next one.
#[test]
fn a_hold_that_leaves_before_greeting_is_followed_by_the_next() {
    let r = rig("a", |_| {});
    let call = r.call(show("1"));
    // (one that read the greeting, one that did not)
    let mut first = r.hold();
    let _: Hello = read_frame(&mut first.reader).unwrap().unwrap();
    drop(first);
    drop(r.hold());
    let mut next = r.hold();
    next.greet();
    let frame = next.next();
    assert_eq!(frame.body, show("1"));
    next.reply(frame.id, Reply::Done);
    assert_eq!(answer(&call), Ok(Reply::Done));
}

#[test]
fn a_hold_that_always_leaves_before_greeting_is_said() {
    let r = rig("a", |link| link.open = Duration::from_millis(250));
    let call = r.call(Request::Status);
    let mut turned_away = 0;
    let said = loop {
        if let Ok(hold) = r.holds.recv_timeout(Duration::from_millis(20)) {
            turned_away += 1;
            drop(hold);
        }
        if let Ok(said) = call.try_recv() {
            break said;
        }
    };
    assert_eq!(said, Err(TURNED_AWAY.into()));
    assert!((2..=6).contains(&turned_away), "{turned_away}");
}

#[test]
fn why_it_cannot_connect_is_said() {
    let why = |kind: ErrorKind| unreachable(&kind.into());
    assert!(why(ErrorKind::PermissionDenied).contains("account"));
    assert!(why(ErrorKind::TimedOut).contains("busy"));
    assert!(why(ErrorKind::Other).contains("cannot be reached"));
    let link = WireLink::new(Box::new(|_| Err("because".into())), ClientName::default());
    assert_eq!(
        link.call(Request::Status, &GivenUp::default()),
        Err("because".into())
    );
}

/// Every reason a Hold started for an agent has not to serve it, and what the person has to do.
#[test]
fn a_hold_that_serves_nobody_says_why() {
    for (why, words, to_do) in [
        (
            NotServing::Off,
            "\"agents\" is false",
            "« Accès des agents »",
        ),
        (NotServing::Settings, "cannot be used", "must open Hold"),
        (NotServing::Elevated, "administrator", "must open Hold"),
        (NotServing::NoDesktop, "would not see it", "must open Hold"),
    ] {
        let r = rig("a", |_| {});
        let call = r.call(Request::Status);
        let mut hold = r.hold();
        write_frame(&mut hold.writer, &Welcome::NotServing { why }).unwrap();
        let error = answer(&call).unwrap_err();
        assert!(error.contains(words) && error.contains(to_do), "{error}");
    }
}

/// Given up while no Hold is there yet: the Hold that comes is asked nothing of it.
#[test]
fn a_call_given_up_while_it_connects_is_never_sent() {
    let r = rig("a", |_| {});
    let given_up = GivenUp::default();
    let call = r.call_until(show("given up"), &given_up);
    let mut hold = r.hold();
    let waits = r.call(show("waits"));
    given_up.give_up();
    // (it connects all the same: another call may wait for it)
    hold.greet();
    assert_eq!(answer(&call), Err(CANCELLED.into()));
    let frame = hold.next();
    assert_eq!(frame.body, show("waits"));
    hold.reply(frame.id, Reply::Done);
    assert_eq!(answer(&waits), Ok(Reply::Done));
}

/// Given up before Hold is there, it stops looking for one, and the call behind it looks for itself.
#[test]
fn a_call_given_up_does_not_fail_the_one_behind_it() {
    let given_up = GivenUp::default();
    let (look, looked) = mpsc::channel();
    let look = Mutex::new(look);
    let connect = move |wanted: &Wanted| {
        let _ = lock(&look).send(());
        let ways = Ways::<()> {
            connect: &|| Err(ErrorKind::NotFound.into()),
            look: &|| Seen::Closing,
            start: &|| panic!("not started"),
        };
        Err(reach(&ways, WAITS, wanted).unwrap_err())
    };
    let mut link = WireLink::new(Box::new(connect), ClientName::default());
    link.open = Duration::from_secs(1);
    let link = Arc::new(link);
    let call = |given_up: &GivenUp| {
        let (link, given_up) = (link.clone(), given_up.clone());
        let (tell, answer) = mpsc::channel();
        thread::spawn(move || tell.send(link.call(Request::Status, &given_up)));
        answer
    };
    let first = call(&given_up);
    looked.recv_timeout(LONG).unwrap();
    let second = call(&GivenUp::default());
    thread::sleep(Duration::from_millis(50));
    given_up.give_up();
    assert_eq!(answer(&first), Err(CANCELLED.into()));
    assert_eq!(answer(&second), Err(STILL_CLOSING.into()));
}

/// Queued behind one that Hold does not read: given up, or too late, it does not leave.
#[test]
fn a_call_given_up_or_too_old_does_not_leave_the_queue() {
    let r = rig("a", |link| link.send = Duration::from_millis(1500));
    let given_up = GivenUp::default();
    // (longer than a pipe in memory holds: the thread that writes is stuck on it)
    let long = r.call(show(&"l".repeat(1 << 20)));
    let mut hold = r.hold();
    hold.greet();
    let mut some = [0; 1];
    hold.reader.read_exact(&mut some).unwrap();
    let cancelled = r.call_until(show("cancelled"), &given_up);
    let old = r.call(show("old"));
    thread::sleep(Duration::from_millis(200));
    given_up.give_up();
    assert_eq!(answer(&cancelled), Err(CANCELLED.into()));
    let error = answer(&old).unwrap_err();
    assert!(error.contains("was not sent"), "{error}");
    // Hold reads again: the first alone comes, and is still answered
    let mut rest = Vec::new();
    hold.reader.read_until(b'\n', &mut rest).unwrap();
    hold.reply(1, Reply::Done);
    assert_eq!(answer(&long), Ok(Reply::Done));
    assert_eq!(hold.reader.read_until(b'\n', &mut rest).unwrap(), 0);
}

/// Sent, then given up: the others go on over the same connection.
#[test]
fn a_call_given_up_once_sent_leaves_the_connection_to_the_others() {
    let r = rig("a", |_| {});
    let given_up = GivenUp::default();
    let call = r.call_until(show("1"), &given_up);
    let mut hold = r.hold();
    hold.greet();
    let sent = hold.next();
    given_up.give_up();
    assert_eq!(answer(&call), Err(CANCELLED.into()));
    hold.reply(sent.id, said("late"));
    let next = r.call(show("2"));
    let frame = hold.next();
    hold.reply(frame.id, Reply::Done);
    assert_eq!(answer(&next), Ok(Reply::Done));
    assert_eq!(r.opened.load(Ordering::SeqCst), 1);
}

/// A client that stops waiting after a minute never sees done later what it asked.
#[test]
fn everything_before_the_sending_fits_in_a_minute() {
    assert!(OPEN + GREETING * 3 <= SEND);
    assert!(SEND < Duration::from_secs(60));
}

/// The Holds of a PC, as `hold-mcp` sees them.
#[derive(Default)]
struct Pc {
    /// How many were started, and when the last was.
    starts: AtomicUsize,
    last: Mutex<Option<Instant>>,
    /// From when on one closes, and until when.
    closing: Option<(Instant, Instant)>,
    /// One runs, that nobody started here.
    runs: bool,
    /// How long after its start the pipe of one is there; `None`: never.
    opens: Option<Duration>,
    /// How long one that was started runs; `None`: on and on.
    stays: Option<Duration>,
    /// `hold.exe` is not there.
    missing: bool,
}

/// Longer than any test's Hold takes, much shorter than [`LONG`].
const WAITS: Waits = Waits {
    starting: Duration::from_millis(300),
    started: Duration::from_millis(1500),
};

/// How long [`Pc::reach`] tries, more than what it does takes.
const ENOUGH: Duration = Duration::from_millis(4000);

impl Pc {
    fn starts(&self) -> usize {
        self.starts.load(Ordering::SeqCst)
    }

    fn lives(&self) -> bool {
        let last = *lock(&self.last);
        last.is_some_and(|last| self.stays.is_none_or(|stays| last.elapsed() < stays))
    }

    fn reach(&self) -> Result<(), String> {
        let connect = || {
            let last = *lock(&self.last);
            match last.zip(self.opens) {
                Some((last, opens)) if self.lives() && last.elapsed() >= opens => Ok(()),
                _ => Err(ErrorKind::NotFound.into()),
            }
        };
        let look = || {
            let now = Instant::now();
            match self.closing {
                Some((from, until)) if (from..until).contains(&now) => Seen::Closing,
                Some((from, _)) if now < from => Seen::Running,
                _ if self.runs || self.lives() => Seen::Running,
                _ => Seen::Absent,
            }
        };
        let start = || {
            if self.missing {
                return Err("not there".into());
            }
            self.starts.fetch_add(1, Ordering::SeqCst);
            *lock(&self.last) = Some(Instant::now());
            Ok(())
        };
        let ways = Ways {
            connect: &connect,
            look: &look,
            start: &start,
        };
        let wanted = Wanted {
            until: Instant::now() + ENOUGH,
            given_up: &GivenUp::default(),
        };
        reach(&ways, WAITS, &wanted)
    }
}

const SOON: Option<Duration> = Some(Duration::from_millis(400));

/// Two calls of one agent, together.
#[test]
fn starts_hold_once() {
    let pc = Arc::new(Pc {
        opens: SOON,
        ..Pc::default()
    });
    let (come, holds) = mpsc::channel();
    let come = Mutex::new(come);
    let its = pc.clone();
    let connect = move |_: &Wanted| {
        its.reach()?;
        let ((from_hold, writer), (reader, to_hold)) = (pipe().unwrap(), pipe().unwrap());
        let reader = BufReader::new(reader);
        lock(&come).send(Hold { reader, writer }).unwrap();
        Ok(Wire {
            reader: Box::new(from_hold),
            writer: Box::new(to_hold),
            shut: Box::new(|| {}),
        })
    };
    let link = Arc::new(WireLink::new(Box::new(connect), ClientName::default()));
    let calls: Vec<_> = (0..2)
        .map(|_| {
            let (link, (tell, answer)) = (link.clone(), mpsc::channel());
            thread::spawn(move || tell.send(link.call(Request::Status, &GivenUp::default())));
            answer
        })
        .collect();
    let mut hold: Hold = holds.recv_timeout(LONG).unwrap();
    hold.greet();
    for _ in &calls {
        let asked = hold.next();
        hold.reply(asked.id, Reply::Done);
    }
    for call in &calls {
        assert_eq!(answer(call), Ok(Reply::Done));
    }
    assert_eq!(pc.starts(), 1);
}

#[test]
fn gives_up_and_says_so() {
    // it starts, and never opens its pipe
    let pc = Pc::default();
    let start = Instant::now();
    assert_eq!(pc.reach(), Err(NO_PIPE.into()));
    assert!(start.elapsed() >= WAITS.started && start.elapsed() < LONG / 2);
    assert_eq!(pc.starts(), 1);
    // it ends as it starts, and says nothing
    let pc = Pc {
        stays: Some(Duration::ZERO),
        ..Pc::default()
    };
    assert_eq!(pc.reach(), Err(NO_ANSWER.into()));
    assert_eq!(pc.starts(), 1);
    // it cannot be started
    let pc = Pc {
        missing: true,
        ..Pc::default()
    };
    assert_eq!(pc.reach(), Err("not there".into()));
}

/// One that handed over to another, which went: another is started, once.
#[test]
fn one_that_handed_over_to_a_hold_gone_since_is_started_again() {
    let pc = Pc {
        stays: Some(Duration::from_millis(400)),
        ..Pc::default()
    };
    assert_eq!(pc.reach(), Err(NO_ANSWER.into()));
    assert_eq!(pc.starts(), 2);
}

/// A Hold without its pipe: it starts, for the person or for another agent; or it takes no agent,
/// and the one started then says why over the pipe.
#[test]
fn a_hold_without_its_pipe_is_given_time_then_asked_why() {
    let pc = Pc {
        runs: true,
        opens: SOON,
        ..Pc::default()
    };
    let start = Instant::now();
    assert_eq!(pc.reach(), Ok(()));
    assert!(start.elapsed() >= WAITS.starting);
    for missing in [false, true] {
        let pc = Pc {
            runs: true,
            missing,
            ..Pc::default()
        };
        assert_eq!(pc.reach(), Err(NO_PIPE.into()));
        assert_eq!(pc.starts(), usize::from(!missing));
    }
}

#[test]
fn a_hold_that_closes_is_waited_for_then_another_is_started() {
    let now = Instant::now();
    let ms = Duration::from_millis;
    let closing = |from, until| Pc {
        closing: Some((now + ms(from), now + ms(until))),
        opens: SOON,
        ..Pc::default()
    };
    // (it runs without its pipe for a moment, before it says it closes)
    let pc = closing(150, 900);
    assert_eq!(pc.reach(), Ok(()));
    assert!(now.elapsed() >= ms(900 + 400));
    assert_eq!(pc.starts(), 1);
    // one that does not end
    let pc = closing(0, 60_000);
    assert_eq!(pc.reach(), Err(STILL_CLOSING.into()));
    assert_eq!(pc.starts(), 0);
}

#[test]
fn another_error_is_not_about_the_pipe_s_absence() {
    let ways = Ways::<()> {
        connect: &|| Err(ErrorKind::TimedOut.into()),
        look: &|| panic!("not looked at"),
        start: &|| panic!("not started"),
    };
    let wanted = Wanted {
        until: Instant::now() + ENOUGH,
        given_up: &GivenUp::default(),
    };
    let error = reach(&ways, WAITS, &wanted).unwrap_err();
    assert!(error.contains("busy"), "{error}");
}

/// Over the real pipe: a Hold that is not there, then one that answers, then one that left.
#[cfg(windows)]
#[test]
fn the_pipe_of_windows_carries_the_calls() {
    use hold_win::pipe::{PipeServer, pipe_name};

    let id = format!("dev.hold.test.mcp-{}", std::process::id());
    let link = to_hold(&id, None, ClientName::default());
    assert_eq!(
        link.call(Request::Status, &GivenUp::default()),
        Err(ABSENT.into())
    );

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
        assert_eq!(
            link.call(show(r"C:\a"), &GivenUp::default()),
            Ok(said("agent"))
        );
    }
    hold.join().unwrap();
    let gone = link.call(Request::Status, &GivenUp::default()).unwrap_err();
    assert!([CUT, NOT_SENT, ABSENT].contains(&&*gone), "{gone}");
    assert_eq!(
        link.call(Request::Status, &GivenUp::default()),
        Err(ABSENT.into())
    );
}

/// Only the program given is started, and it is said where it was looked for.
#[cfg(windows)]
#[test]
fn a_hold_that_is_not_beside_is_said() {
    let id = format!("dev.hold.test.beside-{}", std::process::id());
    let program = PathBuf::from(r"C:\nowhere\hold.exe");
    let link = to_hold(&id, Some(program), ClientName::default());
    let error = link.call(Request::Status, &GivenUp::default()).unwrap_err();
    assert!(
        error.contains(r"C:\nowhere\hold.exe is not there"),
        "{error}"
    );
}

/// This program's build and the identifier spoken to go together: `hold.exe` is only looked for
/// beside this program.
#[test]
fn the_hold_started_is_the_one_beside_of_the_same_build() {
    let beside = hold_beside(cfg!(debug_assertions)).unwrap();
    assert_eq!(beside.parent(), std::env::current_exe().unwrap().parent());
    assert_eq!(beside.file_name().unwrap(), "hold.exe");
    assert_eq!(hold_beside(!cfg!(debug_assertions)), None);
}
