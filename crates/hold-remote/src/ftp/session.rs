//! An open FTP session (spec, « Ce qui tourne hors du fil de la fenêtre »): its listings in
//! batches, its operations on the server's files, its health.
//!
//! - Two control connections: one lists and asks, the other carries the files, opened at the
//!   first transfer; a server that takes only one connection carries them on the first.
//! - 20 s per request; « répond lentement » after [`SLOW_SECONDS`] without an answer.
//! - Kept alive every 30 s (`NOOP`); closed after 15 min unused, and opened again at the next
//!   request.
//! - Lost (no answer, the connection closed, `421`): tried again after 2 s, 5 s, 15 s
//!   ([`RETRY_SECONDS`]), then left to « Reconnecter ».
//! - Never a resumed transfer (spec, « Reprise d'une copie »: FTP restarts from the start), and
//!   nothing that changes the server is sent twice.
//! - FTP has no exclusive creation: a new file is written only where nothing was found, and
//!   a rename is sent only where nothing was found, unless the server refuses to rename onto a
//!   name taken (probed once per session, spec, « Renommage sans écrasement »). Without
//!   `MLST`, whether a name is there comes from `SIZE`, once a `550` of it is known to mean
//!   « not there » on this server (probed once per session), else from its folder's listing.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use hold_core::entry::Entry;
use hold_core::listing::ListError;
use hold_core::ops::Stamp;
use hold_core::remote::session::{LOST_TRIES, RETRY_SECONDS, SLOW_SECONDS};
use hold_core::remote::{Dates, Health};
use hold_engine::remote::{RemoteError, Session};
use suppaftp::tokio::TransferStream;
use suppaftp::{FtpError, FtpResult, Status};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use super::listing::{self, Item};
use super::way::{Way, said_no};
use super::{ASK_SECONDS, Control, Features, Params, Stream, code, open_new, open_within, says};
use crate::sftp::{join, on_server, safe_name};

/// How long a session may stay unused before it closes (spec, **(R)**).
const IDLE: Duration = Duration::from_secs(15 * 60);
/// How often a session is kept alive (spec, « garde en vie (30 s) »).
const KEEP_ALIVE: Duration = Duration::from_secs(30);
/// One request's time.
const ASK: Duration = Duration::from_secs(ASK_SECONDS);
/// The bytes read or written at once.
const CHUNK: usize = 64 * 1024;
/// How long the links of the last folder listed are trusted, for [`Session::is_link`].
const SEEN: Duration = Duration::from_secs(5);

/// A file's bytes on their way, on their own data connection.
type Data = TransferStream<suppaftp::tokio::AsyncRustlsStream>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// An open FTP session.
pub struct FtpSession {
    inner: Arc<Inner>,
}

struct Inner {
    params: Params,
    /// The connections; `None` closed (unused) or lost.
    link: Mutex<Option<Arc<Link>>>,
    /// `Some(tries)` while lost.
    lost: Mutex<Option<u8>>,
    asks: Mutex<Asks>,
    /// When it was last used.
    used: Mutex<Instant>,
    /// Whether a rename refuses a name taken, once known.
    refuses: Mutex<Option<bool>>,
    /// Whether a `550` to `SIZE` means the name is not there (`false`: this server refuses
    /// `SIZE` with `550` for a file there too), once known; asked without `MLST` only.
    size_trusted: Mutex<Option<bool>>,
    /// The links of the last folder listed, and when.
    seen: Mutex<Option<(String, Instant, HashSet<String>)>>,
}

/// The two control connections of a session.
struct Link {
    /// The connection of the listings and of the small requests.
    list: tokio::sync::Mutex<Stream>,
    /// The connection of the files' bytes, opened at the first transfer; `None` before, or
    /// when the server would not take a second one.
    transfer: tokio::sync::Mutex<Option<Stream>>,
    /// Whether a second connection was tried and refused.
    single: Mutex<bool>,
    features: Features,
    /// The user's home folder on the server.
    home: String,
    /// The way both go by.
    way: Way,
}

/// The requests waiting for an answer.
struct Asks {
    waiting: usize,
    /// Since when nothing answered.
    since: Instant,
}

/// One request waiting for its answer, from its sending to its answer.
struct Ask<'a>(&'a Inner);

impl Drop for Ask<'_> {
    fn drop(&mut self) {
        let mut asks = lock(&self.0.asks);
        asks.waiting = asks.waiting.saturating_sub(1);
        asks.since = Instant::now();
    }
}

/// The connection a transfer runs on: its own, or the listings' one.
enum Carrier<'a> {
    Own(tokio::sync::MutexGuard<'a, Option<Stream>>),
    Shared(tokio::sync::MutexGuard<'a, Stream>),
}

impl Carrier<'_> {
    fn stream(&mut self) -> &mut Stream {
        match self {
            Self::Own(guard) => guard.as_mut().expect("opened before"),
            Self::Shared(guard) => guard,
        }
    }
}

impl Link {
    fn new(control: Control) -> Self {
        Self {
            list: tokio::sync::Mutex::new(control.stream),
            transfer: tokio::sync::Mutex::new(None),
            single: Mutex::new(false),
            features: control.features,
            home: control.home,
            way: control.way,
        }
    }
}

impl FtpSession {
    /// The session of `control`, which keeps itself: kept alive, closed when unused, tried
    /// again when lost.
    pub(super) fn start(params: Params, control: Control) -> Arc<Self> {
        let inner = Arc::new(Inner {
            params,
            link: Mutex::new(Some(Arc::new(Link::new(control)))),
            lost: Mutex::new(None),
            asks: Mutex::new(Asks {
                waiting: 0,
                since: Instant::now(),
            }),
            used: Mutex::new(Instant::now()),
            refuses: Mutex::new(None),
            size_trusted: Mutex::new(None),
            seen: Mutex::new(None),
        });
        crate::runtime().spawn(keep(Arc::downgrade(&inner)));
        Arc::new(Self { inner })
    }
}

/// Keeps the session of `inner` alive every [`KEEP_ALIVE`] (a server closes a silent control
/// connection after a few minutes), and closes it once unused for [`IDLE`]; ends with it.
async fn keep(inner: Weak<Inner>) {
    loop {
        tokio::time::sleep(KEEP_ALIVE).await;
        let Some(inner) = inner.upgrade() else {
            return;
        };
        let Some(link) = lock(&inner.link).clone() else {
            continue;
        };
        let idle = lock(&inner.used).elapsed() >= IDLE && lock(&inner.asks).waiting == 0;
        if idle {
            lock(&inner.link).take();
            continue;
        }
        // (a connection busy answers by itself; a dead one is closed and opened at the next
        // request, without being said lost)
        let mut alive = true;
        if let Ok(mut list) = link.list.try_lock() {
            alive &= matches!(tokio::time::timeout(ASK, list.noop()).await, Ok(Ok(())));
        }
        if let Ok(mut transfer) = link.transfer.try_lock()
            && let Some(stream) = transfer.as_mut()
            && !matches!(tokio::time::timeout(ASK, stream.noop()).await, Ok(Ok(())))
        {
            transfer.take();
        }
        if !alive {
            let mut kept = lock(&inner.link);
            if kept.as_ref().is_some_and(|l| Arc::ptr_eq(l, &link)) {
                kept.take();
            }
        }
    }
}

/// Tries the lost session of `inner` again, after each wait of [`RETRY_SECONDS`].
async fn try_again(inner: Weak<Inner>) {
    for (done, wait) in (1..=LOST_TRIES).zip(RETRY_SECONDS) {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        let Some(strong) = inner.upgrade() else {
            return;
        };
        if let Ok(control) = open_new(&strong.params, None, &mut |_: &str| {}).await {
            *lock(&strong.link) = Some(Arc::new(Link::new(control)));
            *lock(&strong.lost) = None;
            return;
        }
        *lock(&strong.lost) = Some(done);
    }
}

/// The connection lost, as an error of suppaftp: a request that took longer than [`ASK`].
fn timed_out() -> FtpError {
    FtpError::ConnectionError(std::io::Error::new(
        std::io::ErrorKind::TimedOut,
        "no answer",
    ))
}

impl Inner {
    /// The connections, opened again when they were closed unused or by the server.
    fn link(self: &Arc<Self>) -> Result<Arc<Link>, RemoteError> {
        if lock(&self.lost).is_some() {
            return Err(RemoteError::Lost);
        }
        *lock(&self.used) = Instant::now();
        if let Some(link) = lock(&self.link).clone() {
            return Ok(link);
        }
        match crate::runtime().block_on(open_new(&self.params, None, &mut |_: &str| {})) {
            Ok(control) => {
                let link = Arc::new(Link::new(control));
                *lock(&self.link) = Some(link.clone());
                Ok(link)
            }
            Err(_) => {
                self.lose();
                Err(RemoteError::Lost)
            }
        }
    }

    /// The session no longer answers: it is tried again.
    fn lose(self: &Arc<Self>) {
        let mut lost = lock(&self.lost);
        if lost.is_some() {
            return;
        }
        *lost = Some(0);
        lock(&self.link).take();
        crate::runtime().spawn(try_again(Arc::downgrade(self)));
    }

    fn ask(&self) -> Ask<'_> {
        let mut asks = lock(&self.asks);
        if asks.waiting == 0 {
            asks.since = Instant::now();
        }
        asks.waiting += 1;
        Ask(self)
    }

    /// `request`, counted while it waits for its answer, within [`ASK`].
    async fn asked<T>(&self, request: impl Future<Output = FtpResult<T>>) -> FtpResult<T> {
        let _ask = self.ask();
        tokio::time::timeout(ASK, request)
            .await
            .unwrap_or_else(|_| Err(timed_out()))
    }

    /// What an operation's failure is; a lost connection is tried again.
    fn fault(self: &Arc<Self>, e: &FtpError) -> RemoteError {
        // (the way refused this transfer only: the session goes on)
        if let Some(why) = said_no(e) {
            return RemoteError::Other(why);
        }
        match e {
            FtpError::ConnectionError(_) => {
                self.lose();
                RemoteError::Lost
            }
            FtpError::UnexpectedResponse(r) => match code(r) {
                421 => {
                    self.lose();
                    RemoteError::Lost
                }
                450 | 530 | 532 | 550 | 553 => RemoteError::Denied(says(&r.body)),
                _ => RemoteError::Other(says(&r.body)),
            },
            e => RemoteError::Other(e.to_string()),
        }
    }

    /// The transfers' connection: its own, opened now if it is not yet; the listings' one for
    /// a server that takes only one.
    async fn carrier<'a>(&self, link: &'a Link) -> Carrier<'a> {
        let mut own = link.transfer.lock().await;
        if own.is_none() && !*lock(&link.single) {
            match open_within(&self.params, &link.way, false, &mut |_: &str| {}).await {
                Ok(control) => *own = Some(control.stream),
                Err(_) => *lock(&link.single) = true,
            }
        }
        if own.is_some() {
            Carrier::Own(own)
        } else {
            drop(own);
            Carrier::Shared(link.list.lock().await)
        }
    }

    /// What is at `path` (`None`: nothing), on `ftp`: `MLST` when the server has it; else
    /// `CWD` for a folder, `SIZE` and `MDTM` for a file. A link says what it leads to.
    async fn stat_on(
        &self,
        ftp: &mut Stream,
        features: Features,
        path: &str,
    ) -> FtpResult<Option<Stamp>> {
        if path == "/" {
            return Ok(Some(folder_stamp(0)));
        }
        if features.mlst {
            return match self.asked(ftp.mlst(Some(path))).await {
                Ok(line) => match listing::mlsx(&line) {
                    Some(item) if item.link => self.followed(ftp, path, &item).await.map(Some),
                    Some(item) => Ok(Some(stamp(&item))),
                    None => Ok(None),
                },
                Err(FtpError::UnexpectedResponse(r)) if code(&r) == 550 => Ok(None),
                Err(e) => Err(e),
            };
        }
        match self.asked(ftp.cwd(path)).await {
            Ok(()) => return Ok(Some(folder_stamp(0))),
            Err(FtpError::UnexpectedResponse(_)) => {}
            Err(e) => return Err(e),
        }
        // (a server whose SIZE cannot say: its folder's listing does, so that nothing there is
        // taken for absent and replaced, nor every name for taken)
        let trusted = *lock(&self.size_trusted);
        if trusted == Some(false) {
            return self.listed(ftp, features, path).await;
        }
        let size = match self.asked(ftp.size(path)).await {
            Ok(size) => {
                *lock(&self.size_trusted) = Some(true);
                size as u64
            }
            // (what servers answer for a name that is not there, and some for a SIZE refused)
            Err(FtpError::UnexpectedResponse(r)) if code(&r) == 550 => {
                return match trusted {
                    Some(_) => Ok(None),
                    None => self.listed_probing(ftp, features, path).await,
                };
            }
            Err(FtpError::UnexpectedResponse(_)) => return self.listed(ftp, features, path).await,
            Err(e) => return Err(e),
        };
        let modified_ms = self.modified(ftp, path).await?;
        Ok(Some(Stamp {
            dir: false,
            size,
            modified_ms,
            id: None,
        }))
    }

    /// What is at `path` (`None`: nothing) as its folder's listing tells; an error when the
    /// folder cannot be listed.
    async fn listed(
        &self,
        ftp: &mut Stream,
        features: Features,
        path: &str,
    ) -> FtpResult<Option<Stamp>> {
        let items = self.listing(ftp, features, parent(path)).await?;
        self.found(ftp, path, items).await
    }

    /// [`Self::listed`] after a `550` to `SIZE`, while it is not known whether this server
    /// means « not there » by it. The listing tells: `path` there, `SIZE` refused a file there,
    /// not to be trusted for the session; else a file there is asked its size, trusted when
    /// told. Never trusted on the `550` of a name not there, which a server that refuses
    /// `SIZE` everywhere also answers; an empty folder tells nothing yet.
    async fn listed_probing(
        &self,
        ftp: &mut Stream,
        features: Features,
        path: &str,
    ) -> FtpResult<Option<Stamp>> {
        let dir = parent(path);
        let items = self.listing(ftp, features, dir).await?;
        if items.iter().any(|item| item.name == last(path)) {
            *lock(&self.size_trusted) = Some(false);
        } else if let Some(file) = items.iter().find(|item| !item.dir && !item.link) {
            match self.asked(ftp.size(join(dir, &file.name))).await {
                Ok(_) => *lock(&self.size_trusted) = Some(true),
                Err(FtpError::UnexpectedResponse(r)) if code(&r) == 550 => {
                    *lock(&self.size_trusted) = Some(false);
                }
                Err(FtpError::UnexpectedResponse(_)) => {}
                Err(e) => return Err(e),
            }
        }
        self.found(ftp, path, items).await
    }

    /// The items of the folder `dir`; an error when it cannot be listed.
    async fn listing(
        &self,
        ftp: &mut Stream,
        features: Features,
        dir: &str,
    ) -> FtpResult<Vec<Item>> {
        let mut all = Vec::new();
        match self
            .items(ftp, features, dir, &|| false, &mut |items| {
                all.extend(items)
            })
            .await
        {
            Ok(()) => Ok(all),
            Err(Fault::Opening(e) | Fault::Lost(e)) => Err(e),
            Err(Fault::Cancelled) => Err(timed_out()),
        }
    }

    /// What is at `path` among `items`, its folder's.
    async fn found(
        &self,
        ftp: &mut Stream,
        path: &str,
        items: Vec<Item>,
    ) -> FtpResult<Option<Stamp>> {
        match items.into_iter().find(|item| item.name == last(path)) {
            Some(item) if item.link => self.followed(ftp, path, &item).await.map(Some),
            Some(item) => Ok(Some(stamp(&item))),
            None => Ok(None),
        }
    }

    /// The date of the file `path` by `MDTM`; 0 when the server does not say.
    async fn modified(&self, ftp: &mut Stream, path: &str) -> FtpResult<i64> {
        match self
            .asked(ftp.custom_command(format!("MDTM {path}"), &[Status::File]))
            .await
        {
            Ok(r) => Ok(listing::mlsx_time(says(&r.body).trim()).unwrap_or(0)),
            Err(FtpError::UnexpectedResponse(_)) => Ok(0),
            Err(e) => Err(e),
        }
    }

    /// What the link `path` (`item`) leads to: a folder when the server goes into it, else a
    /// file, of the size `SIZE` gives.
    async fn followed(&self, ftp: &mut Stream, path: &str, item: &Item) -> FtpResult<Stamp> {
        match self.asked(ftp.cwd(path)).await {
            Ok(()) => return Ok(folder_stamp(item.modified_ms)),
            Err(FtpError::UnexpectedResponse(_)) => {}
            Err(e) => return Err(e),
        }
        let size = match self.asked(ftp.size(path)).await {
            Ok(size) => size as u64,
            Err(FtpError::UnexpectedResponse(_)) => item.size,
            Err(e) => return Err(e),
        };
        Ok(Stamp {
            dir: false,
            size,
            modified_ms: item.modified_ms,
            id: None,
        })
    }

    /// Whether something is at `path`; a server that cannot say is taken as yes.
    async fn taken(&self, ftp: &mut Stream, features: Features, path: &str) -> bool {
        !matches!(self.stat_on(ftp, features, path).await, Ok(None))
    }

    /// The items of the folder `dir`, as the server lists them (links not followed), told to
    /// `on_items` as they come.
    async fn items(
        &self,
        ftp: &mut Stream,
        features: Features,
        dir: &str,
        cancelled: &dyn Fn() -> bool,
        on_items: &mut dyn FnMut(Vec<Item>),
    ) -> Result<(), Fault> {
        let data = if features.mlsd {
            self.asked(ftp.custom_data_command(
                format!("MLSD {dir}"),
                &[Status::AboutToSend, Status::AlreadyOpen],
            ))
            .await
        } else {
            // (the folder entered, then listed, hidden names included where the server takes
            // « -a »: a path with spaces or a leading « - » stays out of LIST's arguments)
            self.asked(ftp.cwd(dir)).await.map_err(Fault::Opening)?;
            let codes = [Status::AboutToSend, Status::AlreadyOpen];
            match self.asked(ftp.custom_data_command("LIST -a", &codes)).await {
                Err(FtpError::UnexpectedResponse(r)) if (500..=504).contains(&code(&r)) => {
                    self.asked(ftp.custom_data_command("LIST", &codes)).await
                }
                other => other,
            }
        };
        let (_, data) = data.map_err(Fault::Opening)?;
        let parse = if features.mlsd {
            listing::mlsx
        } else {
            listing::list_line
        };
        let mut reader = BufReader::new(data);
        let mut line = Vec::new();
        let mut items = Vec::new();
        loop {
            if cancelled() {
                let data = reader.into_inner();
                let _ = tokio::time::timeout(ASK, ftp.abort(data)).await;
                return Err(Fault::Cancelled);
            }
            line.clear();
            let read = {
                let _ask = self.ask();
                tokio::time::timeout(ASK, reader.read_until(b'\n', &mut line)).await
            };
            match read {
                Ok(Ok(0)) => break,
                Ok(Ok(_)) => {
                    if let Some(item) = parse(&String::from_utf8_lossy(&line))
                        && safe_name(&item.name)
                    {
                        items.push(item);
                        if items.len() >= 256 {
                            on_items(std::mem::take(&mut items));
                        }
                    }
                }
                Ok(Err(e)) => return Err(Fault::Lost(FtpError::ConnectionError(e))),
                Err(_) => return Err(Fault::Lost(timed_out())),
            }
        }
        self.asked(reader.into_inner().finish())
            .await
            .map_err(Fault::Lost)?;
        if !items.is_empty() {
            on_items(items);
        }
        Ok(())
    }

    /// Tells whether this server's rename refuses a name taken: two names of its own in `dir`,
    /// one renamed onto the other, both deleted. `None` when they could not be made there.
    async fn probe(&self, ftp: &mut Stream, dir: &str) -> Option<bool> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let base = join(dir, &format!(".hold-probe-{}-{stamp}", std::process::id()));
        let (a, b) = (format!("{base}-a"), format!("{base}-b"));
        let made = self.empty_file(ftp, &a).await && self.empty_file(ftp, &b).await;
        let refuses = if made {
            Some(
                self.asked(ftp.rename(a.as_str(), b.as_str()))
                    .await
                    .is_err(),
            )
        } else {
            None
        };
        let _ = self.asked(ftp.rm(a.as_str())).await;
        let _ = self.asked(ftp.rm(b.as_str())).await;
        refuses
    }

    /// Makes the empty file `path`; whether it did.
    async fn empty_file(&self, ftp: &mut Stream, path: &str) -> bool {
        let Ok(data) = self.asked(ftp.put_with_stream(path)).await else {
            return false;
        };
        self.asked(data.finish()).await.is_ok()
    }

    /// Whether this server's rename refuses a name taken: known, or probed in `dir` now.
    async fn refuses(&self, ftp: &mut Stream, dir: &str) -> bool {
        if let Some(known) = *lock(&self.refuses) {
            return known;
        }
        let found = self.probe(ftp, dir).await;
        if let Some(found) = found {
            *lock(&self.refuses) = Some(found);
        }
        // (not known: the server is taken as one that renames over a name taken)
        found.unwrap_or(false)
    }

    /// The listing of `dir` changed or is old: links asked again.
    fn forget_links(&self) {
        lock(&self.seen).take();
    }
}

/// Why a listing stopped.
enum Fault {
    /// The listing could not start (the folder refused, or not there).
    Opening(FtpError),
    /// The connection failed during it.
    Lost(FtpError),
    Cancelled,
}

fn folder_stamp(modified_ms: i64) -> Stamp {
    Stamp {
        dir: true,
        size: 0,
        modified_ms,
        id: None,
    }
}

fn stamp(item: &Item) -> Stamp {
    Stamp {
        dir: item.dir,
        size: if item.dir { 0 } else { item.size },
        modified_ms: item.modified_ms,
        id: None,
    }
}

/// The folder of `path` on the server.
fn parent(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &path[..i],
    }
}

/// The last name of `path`.
fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Reads the download `data` into `out`, its first `skip` bytes dropped; the bytes written.
async fn receive(
    inner: &Inner,
    data: &mut Data,
    out: &mut dyn Write,
    mut skip: u64,
    cancelled: &dyn Fn() -> bool,
) -> Result<u64, Ended> {
    let mut buffer = vec![0u8; CHUNK];
    let mut written = 0;
    loop {
        if cancelled() {
            return Err(Ended::Cancelled);
        }
        let read = {
            let _ask = inner.ask();
            tokio::time::timeout(ASK, data.read(&mut buffer)).await
        };
        let n = match read {
            Ok(Ok(n)) => n,
            Ok(Err(e)) => return Err(Ended::Lost(FtpError::ConnectionError(e))),
            Err(_) => return Err(Ended::Lost(timed_out())),
        };
        if n == 0 {
            return Ok(written);
        }
        let dropped = usize::try_from(skip).unwrap_or(usize::MAX).min(n);
        skip -= dropped as u64;
        out.write_all(&buffer[dropped..n])
            .map_err(|e| Ended::Local(e.to_string()))?;
        written += (n - dropped) as u64;
    }
}

/// Writes `data` into the upload `to`; the bytes sent.
async fn send(
    inner: &Inner,
    to: &mut Data,
    data: &mut dyn Read,
    cancelled: &dyn Fn() -> bool,
) -> Result<u64, Ended> {
    let mut buffer = vec![0u8; CHUNK];
    let mut written = 0;
    loop {
        if cancelled() {
            return Err(Ended::Cancelled);
        }
        let n = match data.read(&mut buffer) {
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Ended::Local(e.to_string())),
        };
        if n == 0 {
            return Ok(written);
        }
        let sent = {
            let _ask = inner.ask();
            tokio::time::timeout(ASK, to.write_all(&buffer[..n])).await
        };
        match sent {
            Ok(Ok(())) => written += n as u64,
            Ok(Err(e)) => return Err(Ended::Lost(FtpError::ConnectionError(e))),
            Err(_) => return Err(Ended::Lost(timed_out())),
        }
    }
}

/// Why a transfer stopped before its end.
enum Ended {
    Cancelled,
    Local(String),
    Lost(FtpError),
}

impl Session for FtpSession {
    fn list(
        &self,
        path: &str,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        let inner = &self.inner;
        let link = inner.link().map_err(|_| ListError::ServerSilent)?;
        let dir = on_server(&link.home, path);
        crate::runtime().block_on(async {
            let mut ftp = link.list.lock().await;
            let mut count = 0;
            let mut out = Vec::new();
            let mut links = Vec::new();
            let mut flush = |out: &mut Vec<Entry>, force: bool| {
                if !out.is_empty() && (force || out.len() >= batch.max(1)) {
                    on_batch(std::mem::take(out));
                }
            };
            let listed = inner
                .items(&mut ftp, link.features, &dir, cancelled, &mut |items| {
                    for item in items {
                        if item.link {
                            links.push(item);
                        } else {
                            count += 1;
                            out.push(item.entry());
                            flush(&mut out, false);
                        }
                    }
                })
                .await;
            match listed {
                Ok(()) => {}
                Err(Fault::Cancelled) => return Err(ListError::Cancelled),
                Err(Fault::Lost(e)) => {
                    inner.fault(&e);
                    return Err(ListError::ServerSilent);
                }
                Err(Fault::Opening(e)) => {
                    return Err(match inner.fault(&e) {
                        RemoteError::Lost => ListError::ServerSilent,
                        _ if said_no(&e).is_some() => ListError::ServerSilent,
                        _ => match inner.stat_on(&mut ftp, link.features, &dir).await {
                            Ok(None) => ListError::NotFound,
                            Ok(Some(s)) if !s.dir => ListError::NotADirectory,
                            _ => ListError::AccessDenied,
                        },
                    });
                }
            }
            // a link is listed as what it leads to; one that leads nowhere stays a file
            let names = links.iter().map(|l| l.name.clone()).collect();
            *lock(&inner.seen) = Some((dir.clone(), Instant::now(), names));
            for mut item in links {
                if cancelled() {
                    return Err(ListError::Cancelled);
                }
                if let Ok(s) = inner
                    .followed(&mut ftp, &join(&dir, &item.name), &item)
                    .await
                {
                    item.dir = s.dir;
                    item.size = s.size;
                }
                count += 1;
                out.push(item.entry());
                flush(&mut out, false);
            }
            flush(&mut out, true);
            Ok(count)
        })
    }

    fn dates(&self) -> Dates {
        // (`LIST` gives the minute, or the day for an old file)
        match self.inner.link() {
            Ok(link) if !link.features.mlsd => Dates::Minute,
            _ => Dates::Exact,
        }
    }

    fn health(&self) -> Health {
        if let Some(tries) = *lock(&self.inner.lost) {
            return Health::Lost { tries };
        }
        let asks = lock(&self.inner.asks);
        if asks.waiting > 0 && asks.since.elapsed() >= Duration::from_secs(SLOW_SECONDS) {
            Health::Slow
        } else {
            Health::Open
        }
    }

    fn stat(&self, path: &str) -> Result<Option<Stamp>, RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let path = on_server(&link.home, path);
        crate::runtime().block_on(async {
            let mut ftp = link.list.lock().await;
            inner
                .stat_on(&mut ftp, link.features, &path)
                .await
                .map_err(|e| inner.fault(&e))
        })
    }

    fn is_link(&self, path: &str) -> Result<bool, RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let path = on_server(&link.home, path);
        let (dir, name) = (parent(&path).to_string(), last(&path).to_string());
        if let Some((seen, at, links)) = &*lock(&inner.seen)
            && *seen == dir
            && at.elapsed() < SEEN
        {
            return Ok(links.contains(&name));
        }
        crate::runtime().block_on(async {
            let mut ftp = link.list.lock().await;
            let mut links = HashSet::new();
            let listed = inner
                .items(&mut ftp, link.features, &dir, &|| false, &mut |items| {
                    links.extend(items.into_iter().filter(|i| i.link).map(|i| i.name));
                })
                .await;
            match listed {
                Ok(()) => {
                    let found = links.contains(&name);
                    *lock(&inner.seen) = Some((dir, Instant::now(), links));
                    Ok(found)
                }
                Err(Fault::Opening(e) | Fault::Lost(e)) => Err(inner.fault(&e)),
                Err(Fault::Cancelled) => Err(RemoteError::Cancelled),
            }
        })
    }

    fn read(
        &self,
        path: &str,
        from: u64,
        out: &mut dyn Write,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let path = on_server(&link.home, path);
        crate::runtime().block_on(async {
            let mut carrier = inner.carrier(&link).await;
            let ftp = carrier.stream();
            let mut skip = 0;
            if from > 0 {
                let offset = usize::try_from(from).map_err(|_| RemoteError::Unsupported)?;
                let _ = ftp.resume_transfer(offset).await;
            }
            let mut retr = inner.asked(ftp.retr_as_stream(path.as_str())).await;
            if from > 0
                && let Err(FtpError::UnexpectedResponse(r)) = &retr
                && (500..=504).contains(&code(r))
            {
                // (REST refused, the file was not sent: from its start, its first `from` bytes
                // dropped here, never shown twice)
                skip = from;
                retr = inner.asked(ftp.retr_as_stream(path.as_str())).await;
            }
            let mut data = match retr {
                Ok(data) => data,
                Err(e) => {
                    let fault = inner.fault(&e);
                    if matches!(fault, RemoteError::Denied(_)) {
                        let mut list = link.list.try_lock();
                        if let Ok(list) = list.as_mut()
                            && let Ok(None) = inner.stat_on(list, link.features, &path).await
                        {
                            return Err(RemoteError::NotFound);
                        }
                    }
                    return Err(fault);
                }
            };
            match receive(inner, &mut data, out, skip, cancelled).await {
                Ok(written) => {
                    inner
                        .asked(data.finish())
                        .await
                        .map_err(|e| inner.fault(&e))?;
                    Ok(written)
                }
                Err(ended) => {
                    let _ = tokio::time::timeout(ASK, ftp.abort(data)).await;
                    Err(match ended {
                        Ended::Cancelled => RemoteError::Cancelled,
                        Ended::Local(why) => RemoteError::Local(why),
                        Ended::Lost(e) => inner.fault(&e),
                    })
                }
            }
        })
    }

    fn write(
        &self,
        path: &str,
        from: u64,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        // (never resumed: spec, « Envoi vers FTP … jamais de reprise »)
        if from != 0 {
            return Err(RemoteError::Unsupported);
        }
        let inner = &self.inner;
        let link = inner.link()?;
        let path = on_server(&link.home, path);
        inner.forget_links();
        crate::runtime().block_on(async {
            {
                let mut list = link.list.lock().await;
                if inner.taken(&mut list, link.features, &path).await {
                    return Err(RemoteError::Exists);
                }
            }
            let mut carrier = inner.carrier(&link).await;
            let ftp = carrier.stream();
            let mut to = inner
                .asked(ftp.put_with_stream(path.as_str()))
                .await
                .map_err(|e| inner.fault(&e))?;
            match send(inner, &mut to, data, cancelled).await {
                Ok(written) => {
                    inner
                        .asked(to.finish())
                        .await
                        .map_err(|e| inner.fault(&e))?;
                    Ok(written)
                }
                Err(ended) => {
                    let _ = tokio::time::timeout(ASK, ftp.abort(to)).await;
                    Err(match ended {
                        Ended::Cancelled => RemoteError::Cancelled,
                        Ended::Local(why) => RemoteError::Local(why),
                        Ended::Lost(e) => inner.fault(&e),
                    })
                }
            }
        })
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let (from, to) = (on_server(&link.home, from), on_server(&link.home, to));
        inner.forget_links();
        crate::runtime().block_on(async {
            let mut ftp = link.list.lock().await;
            // (not known yet: asked in the folder renamed in, which the account writes in)
            let refuses = inner.refuses(&mut ftp, parent(&to)).await;
            // (a server that renames over a name taken is asked first: never over it)
            if !refuses && inner.taken(&mut ftp, link.features, &to).await {
                return Err(RemoteError::Exists);
            }
            match inner.asked(ftp.rename(from.as_str(), to.as_str())).await {
                Ok(()) => Ok(()),
                Err(e) => {
                    let fault = inner.fault(&e);
                    if matches!(fault, RemoteError::Lost) {
                        return Err(fault);
                    }
                    if inner.taken(&mut ftp, link.features, &to).await {
                        return Err(RemoteError::Exists);
                    }
                    if let Ok(None) = inner.stat_on(&mut ftp, link.features, &from).await {
                        return Err(RemoteError::NotFound);
                    }
                    Err(fault)
                }
            }
        })
    }

    fn refuses_taken_names(&self) -> bool {
        let inner = &self.inner;
        if let Some(known) = *lock(&inner.refuses) {
            return known;
        }
        let Ok(link) = inner.link() else {
            return false;
        };
        crate::runtime().block_on(async {
            let mut ftp = link.list.lock().await;
            inner.refuses(&mut ftp, &link.home).await
        })
    }

    fn remove_file(&self, path: &str) -> Result<(), RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let path = on_server(&link.home, path);
        inner.forget_links();
        crate::runtime().block_on(async {
            let mut ftp = link.list.lock().await;
            match inner.asked(ftp.rm(path.as_str())).await {
                Ok(()) => Ok(()),
                Err(e) => {
                    let fault = inner.fault(&e);
                    if !matches!(fault, RemoteError::Lost)
                        && let Ok(None) = inner.stat_on(&mut ftp, link.features, &path).await
                    {
                        return Err(RemoteError::NotFound);
                    }
                    Err(fault)
                }
            }
        })
    }

    fn remove_dir(&self, path: &str) -> Result<(), RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let path = on_server(&link.home, path);
        inner.forget_links();
        crate::runtime().block_on(async {
            let mut ftp = link.list.lock().await;
            match inner.asked(ftp.rmdir(path.as_str())).await {
                Ok(()) => Ok(()),
                Err(e) => {
                    let fault = inner.fault(&e);
                    if !matches!(fault, RemoteError::Lost)
                        && let Ok(None) = inner.stat_on(&mut ftp, link.features, &path).await
                    {
                        return Err(RemoteError::NotFound);
                    }
                    Err(fault)
                }
            }
        })
    }

    fn make_dir(&self, path: &str) -> Result<(), RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let path = on_server(&link.home, path);
        inner.forget_links();
        crate::runtime().block_on(async {
            let mut ftp = link.list.lock().await;
            // (a server may answer yes to a folder that is there, as proftpd does)
            if inner.taken(&mut ftp, link.features, &path).await {
                return Err(RemoteError::Exists);
            }
            match inner.asked(ftp.mkdir(path.as_str())).await {
                Ok(()) => Ok(()),
                Err(e) => {
                    let fault = inner.fault(&e);
                    if !matches!(fault, RemoteError::Lost)
                        && inner.taken(&mut ftp, link.features, &path).await
                    {
                        return Err(RemoteError::Exists);
                    }
                    Err(fault)
                }
            }
        })
    }

    fn set_modified(&self, path: &str, modified_ms: i64) -> Result<(), RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        if !link.features.mfmt {
            return Err(RemoteError::Unsupported);
        }
        let path = on_server(&link.home, path);
        let command = format!("MFMT {} {path}", listing::mfmt_time(modified_ms));
        crate::runtime().block_on(async {
            let mut ftp = link.list.lock().await;
            inner
                .asked(ftp.custom_command(command, &[Status::File]))
                .await
                .map(|_| ())
                .map_err(|e| inner.fault(&e))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_s_folder_and_name() {
        assert_eq!(parent("/srv/www/a.txt"), "/srv/www");
        assert_eq!(parent("/a.txt"), "/");
        assert_eq!(last("/srv/www/a.txt"), "a.txt");
        assert_eq!(last("/a.txt"), "a.txt");
    }
}
