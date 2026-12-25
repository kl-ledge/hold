//! The pipe agents reach this Hold through, by `hold-mcp`: open while `agents` is on in the
//! settings, from the window's creation to the exit.
//!
//! The `hold-agents` thread opens and closes it, and reads the setting itself each time it is
//! told of a change: nothing waits for it, but [`stop`], for a moment. A pipe that could not be
//! opened is tried again now and then. A `hold-agents-accept`
//! thread takes the clients; the engine's service ([`Agents`]) answers each on its own threads.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use hold_core::agents::protocol::{Hello, NotServing, Welcome, read_frame, write_frame};
use hold_engine::agents::{AgentSources, Agents, Wire};
use hold_engine::hub::{Hub, HubHandle};
use hold_win::desktop::Apart;
use hold_win::pipe::{PipeServer, PipeStream, pipe_name};
use tauri::{AppHandle, Manager};

use crate::update::log;

/// How long a client has to greet.
const GREETING: Duration = Duration::from_secs(10);
/// The pause after a client could not be taken.
const PAUSE: Duration = Duration::from_millis(200);
/// How long a pipe just closed has to go before the same one opens again: its sessions, told to
/// end, may still hold it.
const RELEASE: Duration = Duration::from_secs(2);
/// How long until a pipe that could not be opened is tried again.
const AGAIN: Duration = Duration::from_secs(30);
/// How long the exit waits for the pipe to close.
const STOP: Duration = Duration::from_millis(500);

type Log = Arc<dyn Fn(&str) + Send + Sync>;

/// What the `hold-agents` thread is told.
enum Order {
    /// The setting may have changed.
    Look,
    /// Hold exits: close, then drop this.
    Stop(Sender<()>),
}

/// The service, and the way to the `hold-agents` thread, in Tauri's state.
struct Orders {
    agents: Arc<Agents>,
    tell: Sender<Order>,
    /// Hold exits: set before [`Order::Stop`] is sent, for the thread that is opening the pipe.
    stopped: Arc<AtomicBool>,
}

/// Starts the service over `hub`, and opens its pipe if the settings say so. Returns at once.
pub fn start(app: &AppHandle, hub: HubHandle, sources: AgentSources) {
    let (tell, orders) = mpsc::channel();
    let _ = tell.send(Order::Look);
    // (there before the setting is first read: no change is missed)
    let stopped = Arc::<AtomicBool>::default();
    let agents = Agents::new(hub, sources);
    app.manage(Orders {
        agents: agents.clone(),
        tell,
        stopped: stopped.clone(),
    });
    let app_log = app.clone();
    let log_line: Log = Arc::new(move |line| log(&app_log, line));
    let said = log_line.clone();
    let app = app.clone();
    let started = thread::Builder::new()
        .name("hold-agents".into())
        .spawn(move || {
            let name = pipe_name(&app.config().identifier);
            let wanted = || app.state::<Hub>().agents_may_connect();
            let open = || Listening::open(&name, &agents, GREETING, &stopped, &log_line);
            follow(&orders, wanted, open, AGAIN, &log_line);
        });
    if let Err(e) = started {
        said(&format!("agents: no thread: {e}"));
    }
}

/// Why this Hold, started for an agent, has no business where it is; `None` on the person's desktop
/// with the rights of their programs.
pub fn out_of_place() -> Option<NotServing> {
    Some(match hold_win::desktop::apart()? {
        Apart::Elevated => NotServing::Elevated,
        Apart::NoDesktop => NotServing::NoDesktop,
    })
}

/// How long a Hold that serves nobody takes clients, to say why. Those who wait for it look every 100 ms.
const SAYING: Duration = Duration::from_millis(1500);
/// When the last of them has greeted and read, or is let go. The person's own Hold, started meanwhile,
/// tries [`RELEASE`] to have the pipe: past that, it would take no agent for [`AGAIN`].
const SAID: Duration = Duration::from_millis(1800);

/// Tells the agents that wait for this Hold `why` it serves none, then returns, for it to end. When
/// another Hold has the pipe, that one answers them.
pub fn serve_nobody(identifier: &str, why: NotServing) {
    let start = Instant::now();
    let until = start + SAID;
    let name = pipe_name(identifier);
    let server = loop {
        match PipeServer::bind(&name) {
            Ok(server) => break Arc::new(server),
            // (another one that says why, about to end)
            Err(_) if start.elapsed() < SAYING => thread::sleep(Duration::from_millis(50)),
            Err(_) => return,
        }
    };
    let accepting = server.clone();
    let accepted = thread::spawn(move || {
        let mut told = Vec::new();
        while let Ok(client) = accepting.accept() {
            told.push(thread::spawn(move || tell(client, why, until)));
        }
        for client in told {
            let _ = client.join();
        }
    });
    thread::sleep(SAYING.saturating_sub(start.elapsed()));
    server.close();
    let _ = accepted.join();
}

/// Tells one client, once it has greeted; all of it before `until`.
fn tell(mut client: PipeStream, why: NotServing, until: Instant) -> io::Result<()> {
    client.read_until(Some(until));
    let mut writer = client.try_clone()?;
    let mut reader = BufReader::new(client);
    read_frame::<Hello>(&mut reader)?;
    write_frame(&mut writer, &Welcome::NotServing { why })?;
    // (until it has read it and left)
    let _ = reader.read_until(b'\n', &mut Vec::new());
    Ok(())
}

/// The setting may have changed: the pipe follows it. Returns at once.
pub fn changed(app: &AppHandle) {
    if let Some(orders) = app.try_state::<Orders>() {
        let _ = orders.tell.send(Order::Look);
    }
}

/// The service; `None` before [`start`].
pub fn service(app: &AppHandle) -> Option<Arc<Agents>> {
    app.try_state::<Orders>()
        .map(|orders| orders.agents.clone())
}

/// Closes the pipe and ends the agents' sessions, for good: no client is served any more, even if
/// the thread takes longer than the [`STOP`] this waits at most.
pub fn stop(app: &AppHandle) {
    if let Some(orders) = app.try_state::<Orders>() {
        orders.stopped.store(true, Ordering::SeqCst);
        let (done, closed) = mpsc::channel();
        if orders.tell.send(Order::Stop(done)).is_ok() {
            let _ = closed.recv_timeout(STOP);
        }
    }
}

/// Keeps what `open` gives while `wanted`, until told to stop. What does not open is tried `again`
/// after that time; a row of failures is said once.
fn follow<T>(
    orders: &Receiver<Order>,
    wanted: impl Fn() -> bool,
    open: impl Fn() -> io::Result<T>,
    again: Duration,
    log: &Log,
) {
    let mut kept = None;
    let mut failing = false;
    loop {
        let order = if failing {
            orders.recv_timeout(again)
        } else {
            orders.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match order {
            Ok(Order::Look) | Err(RecvTimeoutError::Timeout) => {
                if !wanted() {
                    kept = None;
                    failing = false;
                } else if kept.is_none() {
                    match open() {
                        Ok(opened) => {
                            kept = Some(opened);
                            failing = false;
                        }
                        Err(e) => {
                            if !failing {
                                log(&format!("agents: pipe not opened: {e}"));
                            }
                            failing = true;
                        }
                    }
                }
            }
            Ok(Order::Stop(done)) => {
                drop(kept);
                drop(done);
                return;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// The pipe, open; dropped, nobody connects any more and every session ends.
struct Listening {
    server: Arc<PipeServer>,
    sessions: Arc<Sessions>,
}

impl Listening {
    /// Opens the pipe `name` and hands its clients to `agents`; each has `greeting` to greet.
    /// Once `stopped`, the pipe does not open, and one open serves nobody more.
    fn open(
        name: &str,
        agents: &Arc<Agents>,
        greeting: Duration,
        stopped: &Arc<AtomicBool>,
        log: &Log,
    ) -> io::Result<Self> {
        let start = Instant::now();
        let server = loop {
            if stopped.load(Ordering::SeqCst) {
                return Err(io::Error::other("Hold is closing"));
            }
            match PipeServer::bind(name) {
                Err(e) if e.kind() == ErrorKind::PermissionDenied && start.elapsed() < RELEASE => {
                    thread::sleep(Duration::from_millis(50));
                }
                bound => break Arc::new(bound?),
            }
        };
        let sessions = Arc::new(Sessions::default());
        let (accepting, admitting) = (server.clone(), sessions.clone());
        let (agents, stopped, log) = (agents.clone(), stopped.clone(), log.clone());
        thread::Builder::new()
            .name("hold-agents-accept".into())
            .spawn(move || {
                let serve = |stream| {
                    // (stopped as the pipe opened: the thread that opened it closes it next)
                    if stopped.load(Ordering::SeqCst) {
                        return;
                    }
                    let until = Instant::now() + greeting;
                    match admitting.admit(stream, until) {
                        Ok(session) => agents.serve(Box::new(session)),
                        Err(e) => log(&format!("agents: client turned away: {e}")),
                    }
                };
                accept_all(|| accepting.accept(), serve, PAUSE, &log);
            })?;
        Ok(Self { server, sessions })
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.server.close();
        self.sessions.end();
    }
}

/// Serves each client `accept` gives, until the server is closed. After another error, said once
/// while it lasts, it goes on after a `pause`.
fn accept_all<T>(
    accept: impl Fn() -> io::Result<T>,
    serve: impl Fn(T),
    pause: Duration,
    log: &Log,
) {
    let mut failing = false;
    loop {
        match accept() {
            Ok(client) => {
                failing = false;
                serve(client);
            }
            Err(e) if e.kind() == ErrorKind::NotConnected => return,
            Err(e) => {
                if !failing {
                    log(&format!("agents: client not taken: {e}"));
                }
                failing = true;
                thread::sleep(pause);
            }
        }
    }
}

/// The connections of a pipe, to end them all with it.
#[derive(Default)]
struct Sessions(Mutex<Open>);

#[derive(Default)]
struct Open {
    /// The pipe closed: a client accepted meanwhile is turned away.
    ended: bool,
    last: u64,
    streams: HashMap<u64, PipeStream>,
}

impl Sessions {
    fn open(&self) -> MutexGuard<'_, Open> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The session of a client that has until `greeting` to greet.
    fn admit(self: &Arc<Self>, mut stream: PipeStream, greeting: Instant) -> io::Result<Session> {
        let shut = stream.try_clone()?;
        stream.read_until(Some(greeting));
        let mut open = self.open();
        if open.ended {
            return Err(ErrorKind::NotConnected.into());
        }
        open.last += 1;
        let id = open.last;
        open.streams.insert(id, shut);
        Ok(Session {
            stream,
            greeted: false,
            id,
            sessions: self.clone(),
        })
    }

    fn end(&self) {
        let mut open = self.open();
        open.ended = true;
        for (_, stream) in open.streams.drain() {
            stream.shutdown();
        }
    }
}

/// A client's connection, then the side the service reads. Dropped, it closes both ways, whoever
/// still writes.
struct Session {
    stream: PipeStream,
    /// The client's first line, its greeting, has come: the reads wait for ever.
    greeted: bool,
    id: u64,
    sessions: Arc<Sessions>,
}

impl Wire for Session {
    fn split(self: Box<Self>) -> io::Result<(Box<dyn BufRead + Send>, Box<dyn Write + Send>)> {
        let writer = self.stream.try_clone()?;
        Ok((Box::new(BufReader::new(*self)), Box::new(writer)))
    }
}

impl Read for Session {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.stream.read(buf)?;
        if !self.greeted && buf[..read].contains(&b'\n') {
            self.greeted = true;
            self.stream.read_until(None);
        }
        Ok(read)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stream.shutdown();
        self.sessions.open().streams.remove(&self.id);
    }
}

#[cfg(test)]
mod tests;
