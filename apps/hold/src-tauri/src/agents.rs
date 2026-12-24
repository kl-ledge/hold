//! The pipe agents reach this Hold through, by `hold-mcp`: open while `agents` is on in the
//! settings, from the window's creation to the exit.
//!
//! The `hold-agents` thread opens and closes it, and reads the setting itself each time it is
//! told of a change: nothing waits for it, but [`stop`], for a moment. A `hold-agents-accept`
//! thread takes the clients; the engine's service ([`Agents`]) answers each on its own threads.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use hold_engine::agents::{AgentSources, Agents, Wire};
use hold_engine::hub::{Hub, HubHandle};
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

/// The way to the `hold-agents` thread, in Tauri's state.
struct Orders(Sender<Order>);

/// Starts the service over `hub`, and opens its pipe if the settings say so. Returns at once.
pub fn start(app: &AppHandle, hub: HubHandle, sources: AgentSources) {
    let (tell, orders) = mpsc::channel();
    let _ = tell.send(Order::Look);
    // (there before the setting is first read: no change is missed)
    app.manage(Orders(tell));
    let agents = Agents::new(hub, sources);
    let app_log = app.clone();
    let log_line: Log = Arc::new(move |line| log(&app_log, line));
    let said = log_line.clone();
    let app = app.clone();
    let started = thread::Builder::new()
        .name("hold-agents".into())
        .spawn(move || {
            let name = pipe_name(&app.config().identifier);
            let wanted = || app.state::<Hub>().settings().agents;
            follow(&orders, wanted, || {
                match Listening::open(&name, &agents, GREETING, &log_line) {
                    Ok(open) => Some(open),
                    Err(e) => {
                        log_line(&format!("agents: pipe not opened: {e}"));
                        None
                    }
                }
            });
        });
    if let Err(e) = started {
        said(&format!("agents: no thread: {e}"));
    }
}

/// The setting may have changed: the pipe follows it. Returns at once.
pub fn changed(app: &AppHandle) {
    if let Some(orders) = app.try_state::<Orders>() {
        let _ = orders.0.send(Order::Look);
    }
}

/// Closes the pipe and ends the agents' sessions, for good. Waits [`STOP`] at most.
pub fn stop(app: &AppHandle) {
    if let Some(orders) = app.try_state::<Orders>() {
        let (done, closed) = mpsc::channel();
        if orders.0.send(Order::Stop(done)).is_ok() {
            let _ = closed.recv_timeout(STOP);
        }
    }
}

/// Keeps what `open` gives while `wanted`, until told to stop.
fn follow<T>(orders: &Receiver<Order>, wanted: impl Fn() -> bool, open: impl Fn() -> Option<T>) {
    let mut kept = None;
    for order in orders {
        match order {
            Order::Look if !wanted() => kept = None,
            Order::Look => kept = kept.or_else(&open),
            Order::Stop(done) => {
                drop(kept);
                drop(done);
                return;
            }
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
    fn open(name: &str, agents: &Arc<Agents>, greeting: Duration, log: &Log) -> io::Result<Self> {
        let start = Instant::now();
        let server = loop {
            match PipeServer::bind(name) {
                Err(e) if e.kind() == ErrorKind::PermissionDenied && start.elapsed() < RELEASE => {
                    thread::sleep(Duration::from_millis(50));
                }
                bound => break Arc::new(bound?),
            }
        };
        let sessions = Arc::new(Sessions::default());
        let (accepting, admitting) = (server.clone(), sessions.clone());
        let (agents, log) = (agents.clone(), log.clone());
        thread::Builder::new()
            .name("hold-agents-accept".into())
            .spawn(move || {
                let serve = |stream| {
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
