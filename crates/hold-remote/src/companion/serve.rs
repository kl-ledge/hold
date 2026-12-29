//! The companion's side: [`serve`] answers hold.exe on stdin and stdout with a
//! [`RemoteSource`] of its own (hold-s3.exe: S3). Each request runs on a thread of its own, so
//! that a long copy never stops a listing; the program ends when hold.exe closes the pipe.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::io::{self, BufReader, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hold_core::remote::{Connection, ConnectionId, Refusal, Secret};
use hold_engine::remote::{Access, HopAccess, RemoteError, RemoteSource, Session};
use serde_json::Value;

use super::wire::{self, Body, CHUNK, VERSION, WINDOW, WireError, WireHop, WireListError, WireTag};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A frame that follows a request: a piece, its end, an ack, a cancellation.
type Follow = (Body, Vec<u8>);

/// What every request's thread shares.
struct Shared {
    source: Arc<dyn RemoteSource>,
    out: Mutex<Box<dyn Write + Send>>,
    sessions: Mutex<HashMap<u64, Arc<dyn Session>>>,
    next_session: AtomicU64,
    /// The frames that follow each request under way.
    follows: Mutex<HashMap<u64, Sender<Follow>>>,
}

impl Shared {
    /// Sends a frame; a closed pipe is hold.exe gone, which ends the reading too.
    fn send(&self, id: u64, body: &Body, bytes: &[u8]) -> io::Result<()> {
        wire::send(&mut **lock(&self.out), id, body, bytes)
    }

    fn session(&self, id: u64) -> Option<Arc<dyn Session>> {
        lock(&self.sessions).get(&id).cloned()
    }
}

/// Answers the requests read from `input` with `source`, on `output`, until `input` ends.
///
/// # Errors
///
/// What came is no frame of the wire.
pub fn serve(
    source: Arc<dyn RemoteSource>,
    input: impl Read + Send + 'static,
    output: impl Write + Send + 'static,
) -> io::Result<()> {
    let shared = Arc::new(Shared {
        source,
        out: Mutex::new(Box::new(io::BufWriter::new(output))),
        sessions: Mutex::default(),
        next_session: AtomicU64::new(1),
        follows: Mutex::default(),
    });
    let mut input = BufReader::new(input);
    while let Some((header, bytes)) = wire::receive(&mut input)? {
        let id = header.id;
        match header.body {
            body @ (Body::Data | Body::End | Body::Ack | Body::Cancel | Body::Alive) => {
                // (a request already over: what still comes for it is dropped)
                if let Some(follow) = lock(&shared.follows).get(&id) {
                    let _ = follow.send((body, bytes));
                }
            }
            Body::Hello { .. } => {
                let _ = shared.send(id, &Body::Hi { version: VERSION }, &[]);
            }
            Body::Close { session } => {
                lock(&shared.sessions).remove(&session);
            }
            body => {
                let (follow, follows) = mpsc::channel();
                lock(&shared.follows).insert(id, follow);
                let mine = shared.clone();
                let started = std::thread::Builder::new()
                    .name("hold-companion".into())
                    .spawn(move || {
                        let long = matches!(
                            body,
                            Body::Rename { .. }
                                | Body::Duplicate { .. }
                                | Body::Write { .. }
                                | Body::PutOver { .. }
                                | Body::PutResumable { .. }
                        );
                        let answer = if long {
                            alive_while(&mine, id, || answer(&mine, id, body, &follows))
                        } else {
                            answer(&mine, id, body, &follows)
                        };
                        lock(&mine.follows).remove(&id);
                        let _ = mine.send(id, &answer, &[]);
                    });
                if started.is_err() {
                    lock(&shared.follows).remove(&id);
                    let _ = shared.send(id, &Body::Unknown, &[]);
                }
            }
        }
    }
    Ok(())
}

/// `work`, the request `id` saying [`Body::Alive`] every [`wire::ALIVE_SECONDS`] meanwhile: a
/// copy on the service may take minutes without a frame of its own (review M4 of PR 10).
fn alive_while(shared: &Shared, id: u64, work: impl FnOnce() -> Body) -> Body {
    let (done, wait) = mpsc::channel::<()>();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let every = std::time::Duration::from_secs(wire::ALIVE_SECONDS);
            while let Err(mpsc::RecvTimeoutError::Timeout) = wait.recv_timeout(every) {
                if shared.send(id, &Body::Alive, &[]).is_err() {
                    break;
                }
            }
        });
        let answer = work();
        drop(done);
        answer
    })
}

/// Carries out one request; its answer.
fn answer(shared: &Shared, id: u64, body: Body, follows: &Receiver<Follow>) -> Body {
    let flow = Flow::new(follows, id);
    if let Body::Connect {
        connection,
        connection_id,
        secret,
        trust,
        hop,
    } = body
    {
        return connect(
            shared,
            connection,
            &connection_id,
            secret,
            trust,
            hop.as_deref(),
            &flow,
        );
    }
    let session_id = match &body {
        Body::List { session, .. }
        | Body::Health { session }
        | Body::Stat { session, .. }
        | Body::Read { session, .. }
        | Body::Write { session, .. }
        | Body::Rename { session, .. }
        | Body::Duplicate { session, .. }
        | Body::RefusesTakenNames { session }
        | Body::Conditions { session, .. }
        | Body::RemoveFile { session, .. }
        | Body::IsLink { session, .. }
        | Body::RemoveDir { session, .. }
        | Body::MakeDir { session, .. }
        | Body::FreeSpace { session, .. }
        | Body::CheckFile { session, .. }
        | Body::PublishesInPlace { session }
        | Body::ReadsResume { session }
        | Body::Dates { session }
        | Body::FileDate { session, .. }
        | Body::Tag { session, .. }
        | Body::PutOver { session, .. }
        | Body::PutResumable { session, .. }
        | Body::Resumable { session, .. } => *session,
        _ => return Body::Unknown,
    };
    let Some(s) = shared.session(session_id) else {
        return lost(&body);
    };
    let wire_err = |e: RemoteError| WireError::from(e);
    match body {
        Body::List { path, batch, .. } => {
            let result = s.list(&path, batch, &|| flow.cancelled(), &mut |entries| {
                let entries = entries.iter().map(Into::into).collect();
                let _ = shared.send(id, &Body::Batch { entries }, &[]);
            });
            Body::Listed {
                result: result.map_err(WireListError::from),
            }
        }
        Body::Health { .. } => Body::Healthy { health: s.health() },
        Body::Stat { path, .. } => Body::Stamped {
            result: s.stat(&path).map(|st| st.map(Into::into)).map_err(wire_err),
        },
        Body::Read { path, from, .. } => {
            let mut out = Pieces {
                shared,
                flow: &flow,
            };
            Body::Moved {
                result: s
                    .read(&path, from, &mut out, &|| flow.cancelled())
                    .map_err(wire_err),
            }
        }
        Body::Write { path, from, .. } => {
            let mut data = Taken {
                shared,
                flow: &flow,
                piece: Vec::new(),
                at: 0,
            };
            Body::Moved {
                result: s
                    .write(&path, from, &mut data, &|| flow.cancelled())
                    .map_err(wire_err),
            }
        }
        Body::Rename { from, to, .. } => Body::Did {
            result: s.rename(&from, &to).map_err(wire_err),
        },
        Body::Duplicate { from, to, dir, .. } => Body::Did {
            result: s
                .duplicate(&from, &to, dir, &|| flow.cancelled())
                .map_err(wire_err),
        },
        Body::RefusesTakenNames { .. } => Body::Answer {
            result: Ok(s.refuses_taken_names()),
        },
        Body::Conditions { path, .. } => {
            let c = s.conditions(&path);
            Body::Guarantees {
                if_match: c.if_match,
                versions: c.versions,
            }
        }
        Body::RemoveFile { path, .. } => Body::Did {
            result: s.remove_file(&path).map_err(wire_err),
        },
        Body::IsLink { path, .. } => Body::Answer {
            result: s.is_link(&path).map_err(wire_err),
        },
        Body::RemoveDir { path, .. } => Body::Did {
            result: s.remove_dir(&path).map_err(wire_err),
        },
        Body::MakeDir { path, .. } => Body::Did {
            result: s.make_dir(&path).map_err(wire_err),
        },
        Body::FreeSpace { path, .. } => Body::Space {
            space: s.free_space(&path),
        },
        Body::CheckFile { path, length, .. } => Body::Sum {
            sum: s.check_file(&path, length).map(|sum| wire::hex(&sum)),
        },
        Body::PublishesInPlace { .. } => Body::Answer {
            result: Ok(s.publishes_in_place()),
        },
        Body::ReadsResume { .. } => Body::Answer {
            result: Ok(s.reads_resume()),
        },
        Body::Dates { .. } => Body::DatesAre { dates: s.dates() },
        Body::FileDate { path, .. } => Body::Dated {
            result: s.file_date(&path).map_err(wire_err),
        },
        Body::Tag { path, .. } => Body::Tagged {
            result: s
                .tag(&path)
                .map(|t| {
                    t.map(|(stamp, etag)| WireTag {
                        stamp: stamp.into(),
                        etag,
                    })
                })
                .map_err(wire_err),
        },
        Body::PutOver { path, if_match, .. } => {
            let mut data = Taken {
                shared,
                flow: &flow,
                piece: Vec::new(),
                at: 0,
            };
            Body::Moved {
                result: s
                    .put_over(&path, if_match.as_deref(), &mut data, &|| flow.cancelled())
                    .map_err(wire_err),
            }
        }
        Body::PutResumable {
            path,
            when,
            key,
            from,
            ..
        } => {
            let mut data = Taken {
                shared,
                flow: &flow,
                piece: Vec::new(),
                at: 0,
            };
            Body::Moved {
                result: s
                    .put_resumable(&path, &when.into(), &key, from, &mut data, &|| {
                        flow.cancelled()
                    })
                    .map_err(wire_err),
            }
        }
        Body::Resumable { path, key, .. } => Body::Space {
            space: s.resumable(&path, &key),
        },
        _ => Body::Unknown,
    }
}

/// The answer of a request whose session is gone: closed, or never opened here.
fn lost(body: &Body) -> Body {
    match body {
        Body::List { .. } => Body::Listed {
            result: Err(WireListError::ServerSilent),
        },
        Body::Health { .. } => Body::Healthy {
            health: hold_core::remote::Health::Lost { tries: 0 },
        },
        Body::Stat { .. } => Body::Stamped {
            result: Err(WireError::Lost),
        },
        Body::Read { .. }
        | Body::Write { .. }
        | Body::PutOver { .. }
        | Body::PutResumable { .. } => Body::Moved {
            result: Err(WireError::Lost),
        },
        Body::RefusesTakenNames { .. }
        | Body::IsLink { .. }
        | Body::PublishesInPlace { .. }
        | Body::ReadsResume { .. } => Body::Answer {
            result: Err(WireError::Lost),
        },
        Body::Tag { .. } => Body::Tagged {
            result: Err(WireError::Lost),
        },
        Body::Dates { .. } => Body::DatesAre {
            dates: Default::default(),
        },
        Body::FileDate { .. } => Body::Dated {
            result: Err(WireError::Lost),
        },
        Body::FreeSpace { .. } | Body::Resumable { .. } => Body::Space { space: None },
        Body::CheckFile { .. } => Body::Sum { sum: None },
        // (in doubt, nothing guaranteed)
        Body::Conditions { .. } => Body::Guarantees {
            if_match: false,
            versions: false,
        },
        _ => Body::Did {
            result: Err(WireError::Lost),
        },
    }
}

/// Opens a session, telling its steps.
fn connect(
    shared: &Shared,
    connection: Value,
    id: &str,
    secret: Option<Secret>,
    trust: Option<String>,
    hop: Option<&WireHop>,
    flow: &Flow<'_>,
) -> Body {
    let Some(connection) = read_connection(connection, id) else {
        return Body::Refused {
            refusal: Refusal::Refused {
                why: "connexion illisible pour le composant".into(),
            },
        };
    };
    let request = flow.id;
    let bastion = hop.map(WireHop::hop);
    let access = Access {
        hop: hop.zip(bastion.as_ref()).map(|(wire, hop)| HopAccess {
            hop,
            secret: wire.secret.as_ref(),
            trust: wire.trust.as_deref(),
        }),
        ..Access::direct(&connection, secret.as_ref(), trust.as_deref())
    };
    let opened = shared.source.connect(&access, &mut |step| {
        let _ = shared.send(
            request,
            &Body::Step {
                text: step.to_string(),
            },
            &[],
        );
    });
    match opened {
        Ok(session) => {
            let n = shared.next_session.fetch_add(1, Ordering::Relaxed);
            lock(&shared.sessions).insert(n, session);
            Body::Connected { session: n }
        }
        Err(refusal) => Body::Refused { refusal },
    }
}

/// The connection `value` as `settings.json` writes it, with its own `id` (a connection of a
/// day has one `settings.json` never takes).
fn read_connection(mut value: Value, id: &str) -> Option<Connection> {
    let id = ConnectionId::parse(id)?;
    value
        .as_object_mut()?
        .insert("id".into(), Value::String("c1".into()));
    let mut connection = Connection::read(&value)?;
    connection.id = id;
    Some(connection)
}

/// The frames that follow a request: its pieces' acks, its cancellation.
struct Flow<'a> {
    follows: &'a Receiver<Follow>,
    /// The request's id.
    id: u64,
    /// The pieces sent and not acked.
    ahead: Cell<usize>,
    cancelled: Cell<bool>,
    /// The pieces (and their end) taken in while looking for a cancellation, kept for the
    /// reader: the session asks whether it is cancelled between its reads.
    kept: RefCell<VecDeque<Follow>>,
}

impl<'a> Flow<'a> {
    fn new(follows: &'a Receiver<Follow>, id: u64) -> Self {
        Self {
            follows,
            id,
            ahead: Cell::new(0),
            cancelled: Cell::new(false),
            kept: RefCell::default(),
        }
    }

    /// Takes in what came (acks, a cancellation, the pipe closed); whether it is cancelled.
    fn cancelled(&self) -> bool {
        while let Ok((body, bytes)) = self.follows.try_recv() {
            match body {
                Body::Data | Body::End => self.kept.borrow_mut().push_back((body, bytes)),
                body => self.take(&body),
            }
        }
        self.cancelled.get()
    }

    fn take(&self, body: &Body) {
        match body {
            Body::Ack => self.ahead.set(self.ahead.get().saturating_sub(1)),
            Body::Cancel => self.cancelled.set(true),
            _ => {}
        }
    }

    /// Waits until a piece may go; `false` when cancelled or hold.exe is gone.
    fn room(&self) -> bool {
        while self.ahead.get() >= WINDOW && !self.cancelled.get() {
            match self.follows.recv() {
                Ok((body, _)) => self.take(&body),
                Err(_) => self.cancelled.set(true),
            }
        }
        !self.cancelled()
    }
}

/// A file read on the server, sent to hold.exe in pieces.
struct Pieces<'a> {
    shared: &'a Shared,
    flow: &'a Flow<'a>,
}

impl Write for Pieces<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let piece = &buf[..buf.len().min(CHUNK)];
        if !self.flow.room() {
            // (not Interrupted: write_all and read loops would try again for ever)
            return Err(io::Error::other("annulé"));
        }
        self.shared.send(self.flow.id, &Body::Data, piece)?;
        self.flow.ahead.set(self.flow.ahead.get() + 1);
        Ok(piece.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A file hold.exe sends in pieces, read by the server's session.
struct Taken<'a> {
    shared: &'a Shared,
    flow: &'a Flow<'a>,
    piece: Vec<u8>,
    at: usize,
}

impl Read for Taken<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.at == self.piece.len() {
            if self.flow.cancelled.get() {
                // (not Interrupted: write_all and read loops would try again for ever)
                return Err(io::Error::other("annulé"));
            }
            let next = self.flow.kept.borrow_mut().pop_front();
            match next.map_or_else(|| self.flow.follows.recv(), Ok) {
                Ok((Body::Data, bytes)) => {
                    self.piece = bytes;
                    self.at = 0;
                    let _ = self.shared.send(self.flow.id, &Body::Ack, &[]);
                }
                Ok((Body::End, _)) => return Ok(0),
                Ok((body, _)) => self.flow.take(&body),
                Err(_) => self.flow.cancelled.set(true),
            }
        }
        let n = buf.len().min(self.piece.len() - self.at);
        buf[..n].copy_from_slice(&self.piece[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
