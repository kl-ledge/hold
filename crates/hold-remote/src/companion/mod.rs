//! A kind Hold carries in a program of its own, beside hold.exe (the owner's choice,
//! 2026-12-27: S3 in hold-s3.exe, which the installer always puts beside hold.exe).
//! [`Companion`] is the [`RemoteSource`] hold.exe uses for it: it starts the program at the
//! first connection, speaks to it on its stdin and stdout ([`wire`]), and starts it again at the
//! next connection if it died. Its sessions are the program's, carried over the wire.
//!
//! The program missing: [`Refusal::ComponentMissing`], nothing started. There but not starting
//! or not answering `Hello` within [`HELLO_SECONDS`]: [`Refusal::ComponentSilent`].

pub mod serve;
pub mod wire;

use std::collections::HashMap;
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hold_core::entry::Entry;
use hold_core::listing::ListError;
use hold_core::ops::Stamp;
use hold_core::remote::session::CONNECT_SECONDS;
use hold_core::remote::{Components, Dates, Health, Refusal, RemoteKind};
use hold_engine::remote::{Access, Conditions, PutWhen, RemoteError, RemoteSource, Session};

pub use serve::serve;
use wire::{Body, CHUNK, VERSION, WINDOW};

/// The program of S3, beside hold.exe.
pub const S3_PROGRAM: &str = "hold-s3.exe";

/// How long a program has to start and answer `Hello`.
pub const HELLO_SECONDS: u64 = 5;

/// How long a request may wait for its next frame before the program is taken for gone: the
/// service's own delays are within (20 s a request, spec « Délais »).
#[cfg(not(test))]
const SILENT_SECONDS: u64 = 60;
#[cfg(test)]
const SILENT_SECONDS: u64 = 3;

/// How often a request waiting for its answer looks whether the person stopped it.
const POLL: Duration = Duration::from_millis(100);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The program's two pipes, and the process when it is one.
pub type Started = (Box<dyn Read + Send>, Box<dyn Write + Send>, Option<Child>);

/// What starts the program.
type Start = dyn Fn() -> io::Result<Started> + Send + Sync;

/// A kind carried by a program of its own.
pub struct Companion {
    /// The program, when it is a file: missing, nothing starts.
    program: Option<PathBuf>,
    start: Box<Start>,
    link: Mutex<Option<Arc<Link>>>,
}

impl std::fmt::Debug for Companion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Companion")
            .field("program", &self.program)
            .finish_non_exhaustive()
    }
}

impl Companion {
    /// The program `program`, started without a window, its errors to nowhere.
    pub fn program(program: PathBuf) -> Self {
        let path = program.clone();
        Self {
            program: Some(program),
            start: Box::new(move || spawn(&path)),
            link: Mutex::default(),
        }
    }

    /// A program `start` gives the pipes of: the tests' server in a thread.
    pub fn started_by(start: impl Fn() -> io::Result<Started> + Send + Sync + 'static) -> Self {
        Self {
            program: None,
            start: Box::new(start),
            link: Mutex::default(),
        }
    }

    /// The link to the program, started now if it is not running.
    fn link(&self) -> Result<Arc<Link>, Refusal> {
        let mut slot = lock(&self.link);
        if let Some(link) = slot.as_ref().filter(|l| l.alive()) {
            return Ok(link.clone());
        }
        *slot = None;
        if self.program.as_ref().is_some_and(|p| !p.is_file()) {
            return Err(Refusal::ComponentMissing);
        }
        let (input, output, child) = (self.start)().map_err(|_| Refusal::ComponentSilent)?;
        let link = Link::start(input, output, child);
        let mut call = link
            .call(&Body::Hello { version: VERSION })
            .ok_or(Refusal::ComponentSilent)?;
        match call.next(Duration::from_secs(HELLO_SECONDS)) {
            Next::Frame(Body::Hi { version }, _) if version == VERSION => {}
            _ => return Err(Refusal::ComponentSilent),
        }
        drop(call);
        *slot = Some(link.clone());
        Ok(link)
    }
}

/// Starts `program` with its two pipes, without a window.
fn spawn(program: &Path) -> io::Result<Started> {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: a console program, never a console shown
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn()?;
    let input = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("stdout"))?;
    let output = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("stdin"))?;
    Ok((Box::new(input), Box::new(output), Some(child)))
}

impl RemoteSource for Companion {
    fn connect(
        &self,
        access: &Access<'_>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal> {
        // (its program is not told of a bastion: it would connect directly)
        access.without_hop()?;
        let Access {
            connection,
            secret,
            trust,
            ..
        } = *access;
        let link = self.link()?;
        let mut call = link
            .call(&Body::Connect {
                connection: connection.write(),
                connection_id: connection.id.to_string(),
                secret: secret.cloned(),
                trust: trust.map(str::to_string),
            })
            .ok_or(Refusal::ComponentSilent)?;
        // (the program gives up within CONNECT_SECONDS itself: past that, it is not answering)
        let within = Duration::from_secs(CONNECT_SECONDS + HELLO_SECONDS);
        loop {
            match call.next(within) {
                Next::Frame(Body::Step { text }, _) => on_step(&text),
                Next::Frame(Body::Connected { session }, _) => {
                    return Ok(Arc::new(Remote {
                        link: link.clone(),
                        session,
                    }));
                }
                Next::Frame(Body::Refused { refusal }, _) => return Err(refusal),
                Next::Frame(..) => {}
                Next::Silent => return Err(Refusal::Unreachable),
                Next::Gone => return Err(Refusal::ComponentSilent),
            }
        }
    }
}

/// Whether the programs of the kinds Hold carries apart are installed: beside hold.exe.
#[derive(Debug, Clone)]
pub struct Beside {
    s3: PathBuf,
}

impl Beside {
    /// The programs in `dir`, hold.exe's folder.
    pub fn in_dir(dir: &Path) -> Self {
        Self {
            s3: dir.join(S3_PROGRAM),
        }
    }

    /// The program of S3.
    pub fn s3(&self) -> &Path {
        &self.s3
    }
}

impl Components for Beside {
    fn installed(&self, kind: RemoteKind) -> bool {
        kind != RemoteKind::S3 || self.s3.is_file()
    }
}

/// A frame that came, with its bytes.
type Frame = (Body, Vec<u8>);

/// The program running, and the requests waiting for it.
struct Link {
    out: Mutex<Box<dyn Write + Send>>,
    calls: Arc<Mutex<HashMap<u64, Sender<Frame>>>>,
    next: AtomicU64,
    alive: Arc<AtomicBool>,
    child: Mutex<Option<Child>>,
}

impl Link {
    /// Reads the program's frames on a thread of their own, each to its request.
    fn start(
        input: Box<dyn Read + Send>,
        output: Box<dyn Write + Send>,
        child: Option<Child>,
    ) -> Arc<Self> {
        let link = Arc::new(Self {
            out: Mutex::new(Box::new(io::BufWriter::new(output))),
            calls: Arc::default(),
            next: AtomicU64::new(1),
            alive: Arc::new(AtomicBool::new(true)),
            child: Mutex::new(child),
        });
        let (calls, alive) = (link.calls.clone(), link.alive.clone());
        let read = move || {
            let mut input = BufReader::new(input);
            while let Ok(Some((header, bytes))) = wire::receive(&mut input) {
                if let Some(call) = lock(&calls).get(&header.id) {
                    let _ = call.send((header.body, bytes));
                }
            }
            // (gone: each request waiting hears it at once)
            alive.store(false, Ordering::Relaxed);
            lock(&calls).clear();
        };
        if std::thread::Builder::new()
            .name("hold-companion-read".into())
            .spawn(read)
            .is_err()
        {
            link.alive.store(false, Ordering::Relaxed);
        }
        link
    }

    fn alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    /// Sends a frame of request `id`; `false` when the program is gone.
    fn send(&self, id: u64, body: &Body, bytes: &[u8]) -> bool {
        self.alive() && wire::send(&mut **lock(&self.out), id, body, bytes).is_ok()
    }

    /// Sends a request; `None` when the program is gone.
    fn call(self: &Arc<Self>, body: &Body) -> Option<Call> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        lock(&self.calls).insert(id, tx);
        let call = Call {
            link: self.clone(),
            id,
            frames: rx,
            answered: false,
        };
        self.send(id, body, &[]).then_some(call)
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // (its pipes close with it, which ends the program; one stuck is ended)
        if let Some(mut child) = lock(&self.child).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// A request under way.
struct Call {
    link: Arc<Link>,
    id: u64,
    frames: Receiver<Frame>,
    /// Its answer came: nothing to stop when it goes.
    answered: bool,
}

/// What came for a request.
enum Next {
    Frame(Body, Vec<u8>),
    /// Nothing within the time given.
    Silent,
    /// The program is gone.
    Gone,
}

impl Call {
    fn next(&mut self, within: Duration) -> Next {
        match self.frames.recv_timeout(within) {
            Ok((body, bytes)) => {
                // (its answer, whichever loop reads it: nothing to stop when it goes)
                if !matches!(
                    body,
                    Body::Data
                        | Body::End
                        | Body::Ack
                        | Body::Cancel
                        | Body::Alive
                        | Body::Step { .. }
                        | Body::Batch { .. }
                ) {
                    self.answered = true;
                }
                Next::Frame(body, bytes)
            }
            Err(RecvTimeoutError::Timeout) => Next::Silent,
            Err(RecvTimeoutError::Disconnected) => Next::Gone,
        }
    }

    fn send(&self, body: &Body, bytes: &[u8]) -> bool {
        self.link.send(self.id, body, bytes)
    }

    /// The answer, waiting for it [`SILENT_SECONDS`] at most, telling the program once if the
    /// person stops it; `None` when the program is gone or silent.
    fn answer(&mut self, cancelled: &dyn Fn() -> bool) -> Option<Body> {
        let mut told = false;
        let mut last = Instant::now();
        loop {
            match self.next(POLL) {
                // (still at work on the service: a long copy, a rename over 5 GiB)
                Next::Frame(Body::Alive, _) => last = Instant::now(),
                Next::Frame(body, _) => return Some(body),
                Next::Gone => return None,
                Next::Silent if last.elapsed() > Duration::from_secs(SILENT_SECONDS) => {
                    return None;
                }
                Next::Silent => {}
            }
            if !told && cancelled() {
                told = self.send(&Body::Cancel, &[]);
                last = Instant::now();
            }
        }
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        lock(&self.link.calls).remove(&self.id);
        // given up without its answer (silent, or the person left): the program stops it
        // rather than finishing it unseen (review M4 of PR 10); one already over drops it
        if !self.answered {
            let _ = self.send(&Body::Cancel, &[]);
        }
    }
}

/// A session of the program, carried over the wire.
struct Remote {
    link: Arc<Link>,
    session: u64,
}

impl Drop for Remote {
    fn drop(&mut self) {
        let id = self.link.next.fetch_add(1, Ordering::Relaxed);
        self.link.send(
            id,
            &Body::Close {
                session: self.session,
            },
            &[],
        );
    }
}

impl Remote {
    /// Asks `body`; its answer, `None` when the program is gone or silent.
    fn ask(&self, body: &Body) -> Option<Body> {
        self.link.call(body)?.answer(&|| false)
    }

    fn did(&self, body: &Body) -> Result<(), RemoteError> {
        match self.ask(body) {
            Some(Body::Did { result }) => result.map_err(Into::into),
            _ => Err(RemoteError::Lost),
        }
    }

    /// Sends `data` in pieces for the request `body` (a `Write` or a `PutOver`); the bytes the
    /// program says it wrote.
    fn upload(
        &self,
        body: &Body,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        let Some(mut call) = self.link.call(body) else {
            return Err(RemoteError::Lost);
        };
        let mut piece = vec![0u8; CHUNK];
        let (mut ahead, mut ended, mut stopped) = (0usize, false, false);
        let mut local: Option<String> = None;
        let mut last = Instant::now();
        loop {
            // (a frame that cannot be sent: the program is gone, never tried again in a loop)
            if !ended && !stopped && ahead < WINDOW {
                let sent = match fill(data, &mut piece) {
                    Ok(0) => {
                        ended = true;
                        call.send(&Body::End, &[])
                    }
                    Ok(n) => {
                        ahead += 1;
                        call.send(&Body::Data, &piece[..n])
                    }
                    Err(e) => {
                        local = Some(e.to_string());
                        stopped = true;
                        call.send(&Body::Cancel, &[])
                    }
                };
                if !sent {
                    return Err(RemoteError::Lost);
                }
                continue;
            }
            match call.next(POLL) {
                Next::Frame(Body::Ack, _) => {
                    ahead = ahead.saturating_sub(1);
                    last = Instant::now();
                }
                // (a piece going up slowly, or the parts joined: still at work)
                Next::Frame(Body::Alive, _) => last = Instant::now(),
                Next::Frame(Body::Moved { result }, _) => {
                    return match local {
                        Some(why) => Err(RemoteError::Local(why)),
                        None => result.map_err(Into::into),
                    };
                }
                Next::Frame(..) => {}
                Next::Gone => return Err(RemoteError::Lost),
                Next::Silent if last.elapsed() > Duration::from_secs(SILENT_SECONDS) => {
                    return Err(RemoteError::Lost);
                }
                Next::Silent => {}
            }
            if !stopped && cancelled() {
                if !call.send(&Body::Cancel, &[]) {
                    return Err(RemoteError::Lost);
                }
                stopped = true;
                last = Instant::now();
            }
        }
    }
}

impl Session for Remote {
    fn list(
        &self,
        path: &str,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        let session = self.session;
        let path = path.to_string();
        let Some(mut call) = self.link.call(&Body::List {
            session,
            path,
            batch,
        }) else {
            return Err(ListError::ServerSilent);
        };
        loop {
            match call.answer(cancelled) {
                Some(Body::Batch { entries }) => {
                    on_batch(entries.into_iter().map(Into::into).collect());
                }
                Some(Body::Listed { result }) => return result.map_err(Into::into),
                Some(_) => {}
                None => return Err(ListError::ServerSilent),
            }
        }
    }

    fn health(&self) -> Health {
        match self.ask(&Body::Health {
            session: self.session,
        }) {
            Some(Body::Healthy { health }) => health,
            _ => Health::Lost { tries: 0 },
        }
    }

    fn stat(&self, path: &str) -> Result<Option<Stamp>, RemoteError> {
        match self.ask(&Body::Stat {
            session: self.session,
            path: path.to_string(),
        }) {
            Some(Body::Stamped { result }) => result.map(|s| s.map(Into::into)).map_err(Into::into),
            _ => Err(RemoteError::Lost),
        }
    }

    fn read(
        &self,
        path: &str,
        from: u64,
        out: &mut dyn Write,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        let Some(mut call) = self.link.call(&Body::Read {
            session: self.session,
            path: path.to_string(),
            from,
        }) else {
            return Err(RemoteError::Lost);
        };
        // (the disk refusing: the program is told to stop, its answer still awaited)
        let mut local: Option<String> = None;
        let (mut told, mut last) = (false, Instant::now());
        loop {
            match call.next(POLL) {
                Next::Frame(Body::Data, bytes) => {
                    last = Instant::now();
                    if !told {
                        match out.write_all(&bytes) {
                            Ok(()) => {
                                call.send(&Body::Ack, &[]);
                            }
                            Err(e) => {
                                local = Some(e.to_string());
                                told = call.send(&Body::Cancel, &[]);
                            }
                        }
                    }
                }
                Next::Frame(Body::Moved { result }, _) => {
                    return match local {
                        Some(why) => Err(RemoteError::Local(why)),
                        None => result.map_err(Into::into),
                    };
                }
                Next::Frame(..) => {}
                Next::Gone => return Err(RemoteError::Lost),
                Next::Silent if last.elapsed() > Duration::from_secs(SILENT_SECONDS) => {
                    return Err(RemoteError::Lost);
                }
                Next::Silent => {}
            }
            if !told && cancelled() {
                told = call.send(&Body::Cancel, &[]);
                last = Instant::now();
            }
        }
    }

    fn write(
        &self,
        path: &str,
        from: u64,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        self.upload(
            &Body::Write {
                session: self.session,
                path: path.to_string(),
                from,
            },
            data,
            cancelled,
        )
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), RemoteError> {
        self.did(&Body::Rename {
            session: self.session,
            from: from.to_string(),
            to: to.to_string(),
        })
    }

    fn duplicate(
        &self,
        from: &str,
        to: &str,
        dir: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), RemoteError> {
        let body = Body::Duplicate {
            session: self.session,
            from: from.to_string(),
            to: to.to_string(),
            dir,
        };
        match self
            .link
            .call(&body)
            .and_then(|mut call| call.answer(cancelled))
        {
            Some(Body::Did { result }) => result.map_err(Into::into),
            _ => Err(RemoteError::Lost),
        }
    }

    fn refuses_taken_names(&self) -> bool {
        matches!(
            self.ask(&Body::RefusesTakenNames {
                session: self.session
            }),
            Some(Body::Answer { result: Ok(true) })
        )
    }

    fn conditions(&self, folder: &str) -> Conditions {
        match self.ask(&Body::Conditions {
            session: self.session,
            path: folder.to_string(),
        }) {
            Some(Body::Guarantees { if_match, versions }) => Conditions { if_match, versions },
            // (a companion that does not know it, or gone: nothing guaranteed)
            _ => Conditions::default(),
        }
    }

    fn publishes_in_place(&self) -> bool {
        matches!(
            self.ask(&Body::PublishesInPlace {
                session: self.session
            }),
            Some(Body::Answer { result: Ok(true) })
        )
    }

    fn tag(&self, path: &str) -> Result<Option<(Stamp, String)>, RemoteError> {
        match self.ask(&Body::Tag {
            session: self.session,
            path: path.to_string(),
        }) {
            Some(Body::Tagged { result }) => result
                .map(|t| t.map(|t| (t.stamp.into(), t.etag)))
                .map_err(Into::into),
            // (a companion that does not know it: no ETag, so nothing conditional)
            Some(Body::Unknown) => Err(RemoteError::Unsupported),
            _ => Err(RemoteError::Lost),
        }
    }

    fn put_over(
        &self,
        path: &str,
        if_match: Option<&str>,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        self.upload(
            &Body::PutOver {
                session: self.session,
                path: path.to_string(),
                if_match: if_match.map(str::to_string),
            },
            data,
            cancelled,
        )
    }

    fn dates(&self) -> Dates {
        match self.ask(&Body::Dates {
            session: self.session,
        }) {
            Some(Body::DatesAre { dates }) => dates,
            _ => Dates::default(),
        }
    }

    fn file_date(&self, path: &str) -> Result<Option<i64>, RemoteError> {
        match self.ask(&Body::FileDate {
            session: self.session,
            path: path.to_string(),
        }) {
            Some(Body::Dated { result }) => result.map_err(Into::into),
            _ => Err(RemoteError::Lost),
        }
    }

    fn reads_resume(&self) -> bool {
        matches!(
            self.ask(&Body::ReadsResume {
                session: self.session
            }),
            Some(Body::Answer { result: Ok(true) })
        )
    }

    fn put_resumable(
        &self,
        path: &str,
        when: &PutWhen,
        key: &str,
        from: u64,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        self.upload(
            &Body::PutResumable {
                session: self.session,
                path: path.to_string(),
                when: when.into(),
                key: key.to_string(),
                from,
            },
            data,
            cancelled,
        )
    }

    fn resumable(&self, path: &str, key: &str) -> Option<u64> {
        match self.ask(&Body::Resumable {
            session: self.session,
            path: path.to_string(),
            key: key.to_string(),
        }) {
            Some(Body::Space { space }) => space,
            // (a companion that does not know it, or gone: from the start)
            _ => None,
        }
    }

    fn remove_file(&self, path: &str) -> Result<(), RemoteError> {
        self.did(&Body::RemoveFile {
            session: self.session,
            path: path.to_string(),
        })
    }

    fn is_link(&self, path: &str) -> Result<bool, RemoteError> {
        match self.ask(&Body::IsLink {
            session: self.session,
            path: path.to_string(),
        }) {
            Some(Body::Answer { result }) => result.map_err(Into::into),
            _ => Err(RemoteError::Lost),
        }
    }

    fn remove_dir(&self, path: &str) -> Result<(), RemoteError> {
        self.did(&Body::RemoveDir {
            session: self.session,
            path: path.to_string(),
        })
    }

    fn make_dir(&self, path: &str) -> Result<(), RemoteError> {
        self.did(&Body::MakeDir {
            session: self.session,
            path: path.to_string(),
        })
    }

    fn free_space(&self, path: &str) -> Option<u64> {
        match self.ask(&Body::FreeSpace {
            session: self.session,
            path: path.to_string(),
        }) {
            Some(Body::Space { space }) => space,
            _ => None,
        }
    }

    fn check_file(&self, path: &str, length: u64) -> Option<[u8; 32]> {
        match self.ask(&Body::CheckFile {
            session: self.session,
            path: path.to_string(),
            length,
        }) {
            Some(Body::Sum { sum }) => sum.as_deref().and_then(wire::unhex),
            _ => None,
        }
    }
}

/// Reads `data` until `buf` is full or it ends; the bytes read.
fn fill(data: &mut dyn Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match data.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests;
